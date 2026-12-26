//! Editing text on the canvas: a caret and selection over one text object (or over text that
//! will exist as soon as the first character is typed), driven by keys and mouse positions.
//!
//! Typing, deleting and pasting merge into one undo step per run; moving the caret or
//! clicking ends the run. A new text object is created by the first character typed, in the
//! same undo step as that run, so clicking with the text tool and leaving again changes
//! nothing.

use kurbo::{Affine, BezPath, Line, Point, Rect, Shape};
use oxi_text::edit::{self, Key, Selection as TextSel};
use oxi_text::{layout, Align, Baseline, Prop, RunStyle, TextStyle};

use crate::tools::{text_shape, NewShape};
use crate::{Attach, AttachMode, Command, DocError, Editor, Kind, Node, ObjId, Paint, SubTree};

/// Merge key of the typing runs (no other edit uses it).
const TEXT_RUN: u64 = 0x5445_5854;

/// What editing text has put on the canvas: SVG path data in world space.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overlay {
    /// The text box.
    pub frame: String,
    /// The selected characters (empty when nothing is selected).
    pub selection: String,
    /// The caret, a line.
    pub caret: String,
}

/// The outcome of a key.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyResult {
    /// The text changed (so the document did).
    pub changed: bool,
    /// The area to repaint.
    pub dirty: Option<Rect>,
    /// The text object this key created, when it was the first character typed.
    pub created: Option<ObjId>,
}

pub struct TextSession {
    obj: Option<ObjId>,
    /// Where a not-yet-created text will go (top-left, world) and its wrap width.
    pending: Option<(Point, Option<f64>)>,
    /// The style of a not-yet-created text.
    style: TextStyle,
    /// The shape a not-yet-created text will be the label of.
    label: Option<(ObjId, AttachMode)>,
    pub sel: TextSel,
    /// Formatting chosen at a caret, for the next characters typed there. It lasts until the
    /// caret moves or something is typed.
    typing: RunStyle,
    /// Was the object made by this session (so an empty ending leaves no trace at all)?
    created: bool,
    /// The undo depth right after the object was made: while it is unchanged, the typing since
    /// is still part of the one undo step that made it.
    created_depth: usize,
}

impl TextSession {
    /// Edit the existing text object `id`, caret at its end.
    pub fn edit(ed: &mut Editor, id: ObjId) -> Option<Self> {
        let Kind::Text { text, style, .. } = &ed.doc.node(id)?.kind else {
            return None;
        };
        let end = text.len();
        let style = style.clone();
        ed.seal();
        Some(Self {
            obj: Some(id),
            pending: None,
            style,
            label: None,
            sel: TextSel::at(end),
            typing: RunStyle::default(),
            created: false,
            created_depth: 0,
        })
    }

    /// Start text that will appear at `at` (top-left, world) once something is typed. With
    /// `width` it is area text that wraps there.
    pub fn start_new(ed: &mut Editor, at: Point, width: Option<f64>, style: TextStyle) -> Self {
        ed.seal();
        Self {
            obj: None,
            pending: Some((at, width)),
            style,
            label: None,
            sel: TextSel::default(),
            typing: RunStyle::default(),
            created: false,
            created_depth: 0,
        }
    }

    /// Start a label for shape `target`: centred in its frame, made as soon as something is
    /// typed. `None` if the shape cannot carry one or already has one (edit that instead).
    pub fn start_label(
        ed: &mut Editor,
        target: ObjId,
        style: TextStyle,
        mode: AttachMode,
    ) -> Option<Self> {
        ed.doc.label_box(target)?;
        if ed.doc.label_of(target).is_some() {
            return None;
        }
        let mut style = style;
        style.align = match mode {
            AttachMode::Inside { .. } => Align::Center,
            AttachMode::Along { .. } => Align::Start,
        };
        ed.seal();
        Some(Self {
            obj: None,
            pending: Some((Point::ZERO, None)),
            style,
            label: Some((target, mode)),
            sel: TextSel::default(),
            typing: RunStyle::default(),
            created: false,
            created_depth: 0,
        })
    }

    /// The text object being edited (`None` while nothing has been typed into a new one).
    pub fn object(&self) -> Option<ObjId> {
        self.obj
    }

    /// The shape and mode of a label that has no text yet (nothing typed, so nothing made).
    pub fn pending_label(&self) -> Option<(ObjId, AttachMode)> {
        self.label.filter(|_| self.obj.is_none())
    }

    /// Change how a label with no text yet will be tied to its shape.
    pub fn set_pending_mode(&mut self, mode: AttachMode) {
        if let (Some((_, m)), None) = (&mut self.label, self.obj) {
            *m = mode;
        }
    }

    pub fn is_pending(&self) -> bool {
        self.obj.is_none()
    }

    /// Text, style, wrap width and the local-to-world transform of what is being edited.
    fn parts(&self, ed: &Editor) -> Option<(String, TextStyle, Option<f64>, Affine)> {
        if let Some(id) = self.obj {
            let Kind::Text { text, style, width } = &ed.doc.node(id)?.kind else {
                return None;
            };
            return Some((
                text.clone(),
                style.clone(),
                *width,
                ed.doc.world_transform(id)?,
            ));
        }
        let (at, width) = self.pending?;
        if let Some((target, mode)) = self.label {
            match mode {
                AttachMode::Inside { valign } => {
                    // Where the label will be: centred in its shape's frame, upright with it.
                    let lb = ed.doc.label_box(target)?;
                    let line = layout("", &self.style, Some(lb.w)).height;
                    let line = if line > 1.0 {
                        line
                    } else {
                        self.style.size * 1.2
                    };
                    return Some((
                        String::new(),
                        self.style.clone(),
                        Some(lb.w),
                        lb.text_transform(line, valign.factor()),
                    ));
                }
                AttachMode::Along {
                    start,
                    dist,
                    reverse,
                } => {
                    let mut style = self.style.clone();
                    style.along = Some(ed.doc.label_path(target, start, dist, reverse)?);
                    return Some((String::new(), style, None, Affine::IDENTITY));
                }
            }
        }
        Some((
            String::new(),
            self.style.clone(),
            width,
            Affine::translate(at.to_vec2()),
        ))
    }

    /// Is the session still valid? False once its object is gone or is no longer text (after
    /// an undo, say). Also pulls the selection back inside the text.
    pub fn refresh(&mut self, ed: &Editor) -> bool {
        let Some((text, ..)) = self.parts(ed) else {
            return false;
        };
        self.sel.anchor = self.sel.anchor.min(text.len());
        self.sel.caret = self.sel.caret.min(text.len());
        true
    }

    /// Put the caret where a click at world point `p` lands; `extend` keeps the anchor (a
    /// drag or Shift-click).
    pub fn place_caret(&mut self, ed: &mut Editor, p: Point, extend: bool) {
        let Some((text, style, width, world)) = self.parts(ed) else {
            return;
        };
        let l = layout(&text, &style, width);
        let (x, y) = layout_point(&l, &style, world, p);
        self.sel.move_to(l.hit(x, y), extend);
        self.typing = RunStyle::default();
        ed.seal();
    }

    /// Select the word at world point `p` (a double click), without the space after it.
    pub fn select_word_at(&mut self, ed: &mut Editor, p: Point) {
        let Some((text, style, width, world)) = self.parts(ed) else {
            return;
        };
        let l = layout(&text, &style, width);
        let (x, y) = layout_point(&l, &style, world, p);
        let (a, b) = l.word_at(x, y);
        self.sel.anchor = a;
        self.sel.caret = b;
        self.typing = RunStyle::default();
        ed.seal();
    }

    /// Select all of the text (a triple click).
    pub fn select_all(&mut self, ed: &mut Editor) {
        let Some((text, ..)) = self.parts(ed) else {
            return;
        };
        self.sel.anchor = 0;
        self.sel.caret = text.len();
        self.typing = RunStyle::default();
        ed.seal();
    }

    /// End the session. Text with nothing in it (or only spaces and line breaks) is invisible
    /// and cannot be clicked, so the object is removed rather than left behind. When this
    /// session made it and no caret move has split the typing, the whole run is taken back
    /// as if the text had never been started; otherwise the removal is one undo step of its
    /// own. Returns the area to repaint when the document changed.
    pub fn finish(&mut self, ed: &mut Editor) -> Option<Rect> {
        let id = self.obj.take()?;
        let empty = match ed.doc.node(id).map(|n| &n.kind) {
            Some(Kind::Text { text, .. }) => text.trim().is_empty(),
            _ => false,
        };
        if !empty {
            return None;
        }
        if self.created && ed.undo_depth() == self.created_depth {
            if let Ok(Some(dirty)) = ed.discard_run(TEXT_RUN) {
                return dirty;
            }
        }
        ed.exec_merging(Command::Remove { id }, TEXT_RUN)
            .ok()
            .flatten()
    }

    /// Apply a key. Typing creates the text object when this is the first character.
    pub fn key(
        &mut self,
        ed: &mut Editor,
        parent: ObjId,
        key: Key,
        extend: bool,
    ) -> Result<KeyResult, DocError> {
        let Some((text, style, width, _)) = self.parts(ed) else {
            return Ok(KeyResult::default());
        };
        let l = layout(&text, &style, width);
        let before = self.sel;
        let Some(new_text) = edit::apply(&mut self.sel, &text, &l, key, extend) else {
            self.typing = RunStyle::default();
            ed.seal(); // moving the caret ends the typing run
            return Ok(KeyResult::default());
        };
        if new_text == text {
            return Ok(KeyResult::default());
        }
        // Which characters went and how many came, so the formatting stays with the right text.
        let (from, to, inserted) =
            replaced_span(&before, text.len(), new_text.len(), self.sel.caret);
        let mut new_style = style.clone();
        new_style.splice(&text, from, to, inserted, &new_text, &self.typing);
        self.typing = RunStyle::default();
        let mut out = KeyResult {
            changed: true,
            ..Default::default()
        };
        if let Some(id) = self.obj {
            let moved = ed.doc.node(id).and_then(|n| {
                reanchored((&text, &style), (&new_text, &new_style), width, n.transform)
            });
            let set = Command::SetKind {
                id,
                kind: Kind::Text {
                    text: new_text,
                    style: new_style,
                    width,
                },
            };
            let cmd = match moved {
                Some(transform) => {
                    Command::Batch(vec![set, Command::SetTransform { id, transform }])
                }
                None => set,
            };
            out.dirty = ed.exec_merging(cmd, TEXT_RUN)?;
        } else {
            let (at, width) = self.pending.take().expect("pending without object");
            let NewShape {
                kind,
                transform,
                style: paint,
            } = text_shape(at, &new_text, new_style.clone(), width);
            // The click point is the anchor: centred text starts half its width to the left of it.
            let transform = reanchored(("", &style), (&new_text, &new_style), width, transform)
                .unwrap_or(transform);
            let id = ed.doc.alloc_id();
            let mut node = Node::new(id, kind)
                .with_transform(transform)
                .with_style(paint);
            let (parent, index) = match self.label {
                Some((target, mode)) => {
                    // A label sits right above its shape, in the shape's container; inside the
                    // shape in a colour that can be read on it. The document puts it in place
                    // (see `Attach`).
                    node.attach = Some(Attach::new(target, mode));
                    let tn = ed.doc.node(target).ok_or(DocError::NoSuchNode(target))?;
                    if matches!(mode, AttachMode::Inside { .. }) {
                        node.style.fill = Some(Paint::Solid(readable_on(&tn.style)));
                    }
                    let p = tn.parent.ok_or(DocError::WrongKind(target))?;
                    let at = ed
                        .doc
                        .node(p)
                        .and_then(|n| n.kind.children().iter().position(|c| *c == target))
                        .map_or(0, |i| i + 1);
                    (p, at)
                }
                None => (
                    parent,
                    ed.doc.node(parent).map_or(0, |n| n.kind.children().len()),
                ),
            };
            ed.seal();
            out.dirty = ed.exec_merging(
                Command::Add {
                    parent: Some(parent),
                    index,
                    subtree: SubTree::single(node),
                },
                TEXT_RUN,
            )?;
            self.obj = Some(id);
            self.created = true;
            self.created_depth = ed.undo_depth();
            out.created = Some(id);
        }
        Ok(out)
    }

    /// The selected characters, for copying.
    pub fn selected_text(&self, ed: &Editor) -> String {
        let Some((text, ..)) = self.parts(ed) else {
            return String::new();
        };
        let (a, b) = self.sel.range();
        text.get(a..b).unwrap_or("").to_string()
    }

    /// Whether the selection covers all of the text (always so before the text is made).
    pub fn all_selected(&self, ed: &Editor) -> bool {
        let Some((text, ..)) = self.parts(ed) else {
            return true;
        };
        self.sel.range() == (0, text.len())
    }

    /// The formatting to show: the text's own, with the properties that vary inside it taken
    /// from the selection (or, at a caret, the character before it, with what was chosen for
    /// the next characters laid over that).
    pub fn style(&self, ed: &Editor) -> TextStyle {
        let Some((text, style, ..)) = self.parts(ed) else {
            return self.style.clone();
        };
        let (a, b) = self.sel.range();
        let mut shown = style.resolved_over(&text, a, b);
        if a == b {
            shown.apply_run(&self.typing);
        }
        shown
    }

    /// The colour of the letters and the baseline to show: of the selection (the first character's
    /// when it varies), at a caret of the character before it, with what was chosen for the next
    /// characters laid over that. A colour of `None` is the object's own fill.
    pub fn marks(&self, ed: &Editor) -> (Option<[u8; 4]>, Baseline) {
        let Some((text, style, ..)) = self.parts(ed) else {
            return (None, Baseline::Normal);
        };
        let (a, b) = self.sel.range();
        let (mut color, mut baseline) = style.marks_over(&text, a, b);
        if a == b {
            color = self.typing.color.or(color);
            baseline = self.typing.baseline.unwrap_or(baseline);
        }
        (color, baseline)
    }

    /// Colour letters: the selected ones, or at a caret the ones typed next. Returns `None` when
    /// the object's own fill is what to set instead (no text made yet, or all of the text is
    /// selected: then its stretches' own colours should give way, see
    /// [`Editor::clear_text_colours_command`]); otherwise the area to repaint.
    pub fn set_color(
        &mut self,
        ed: &mut Editor,
        color: [u8; 4],
    ) -> Result<Option<Option<Rect>>, DocError> {
        let Some(id) = self.obj else {
            // A label with nothing typed yet: the colour goes onto the first letters, since the
            // shape it will belong to is not what is being coloured.
            if self.label.is_some() {
                self.typing.color = Some(color);
                return Ok(Some(None));
            }
            return Ok(None);
        };
        let (a, b) = self.sel.range();
        if a == b {
            self.typing.color = Some(color);
            return Ok(Some(None));
        }
        let len = match ed.doc.node(id).map(|n| &n.kind) {
            Some(Kind::Text { text, .. }) => text.len(),
            _ => return Ok(None),
        };
        if a == 0 && b == len {
            return Ok(None);
        }
        Ok(Some(self.set_prop(ed, &Prop::Color(Some(color)))?))
    }

    /// Change one formatting property: of the selected characters, or at a caret of what is
    /// typed next; for text that has not been created yet, of all of it.
    pub fn set_prop(&mut self, ed: &mut Editor, p: &Prop) -> Result<Option<Rect>, DocError> {
        let Some(id) = self.obj else {
            self.style.set_all(p);
            return Ok(None);
        };
        let (a, b) = self.sel.range();
        if a == b {
            self.typing.set(&p.clone().sanitized());
            return Ok(None);
        }
        let dirty = ed.restyle_text_range(id, a, b, p)?;
        if let Some(Kind::Text { style, .. }) = ed.doc.node(id).map(|n| &n.kind) {
            self.style = style.clone();
        }
        Ok(dirty)
    }

    /// Change the style of the text being edited.
    pub fn set_style(
        &mut self,
        ed: &mut Editor,
        change: impl Fn(&mut TextStyle),
    ) -> Result<Option<Rect>, DocError> {
        match self.obj {
            Some(id) => {
                let dirty = ed.restyle_text(&[id], change)?;
                if let Some(Kind::Text { style, .. }) = ed.doc.node(id).map(|n| &n.kind) {
                    self.style = style.clone();
                }
                Ok(dirty)
            }
            None => {
                change(&mut self.style);
                Ok(None)
            }
        }
    }

    /// The frame, selection and caret to draw, in world space.
    pub fn overlay(&self, ed: &Editor) -> Overlay {
        let Some((text, style, width, world)) = self.parts(ed) else {
            return Overlay::default();
        };
        let l = layout(&text, &style, width);
        let mut frame = Rect::new(0.0, 0.0, width.unwrap_or(l.width).max(2.0), l.height);
        if let Some(w) = width {
            frame.x1 = w;
        }
        // Some air between the letters and the outline, in step with the type size.
        let pad = frame_padding(style.size);
        frame = frame.inflate(pad, pad);
        // Boxes follow the path when the text runs along one.
        let rects_path = |rects: &[Rect]| {
            let mut p = BezPath::new();
            for r in rects {
                p.extend(l.bend_rect(&style, *r).elements().iter().copied());
            }
            (world * p).to_svg()
        };
        let (a, b) = self.sel.range();
        let selection = if a == b {
            String::new()
        } else {
            rects_path(&l.selection_rects(a, b))
        };
        let c = l.caret(self.sel.caret);
        let caret = match (l.bend(&style, c.x0, c.y0), l.bend(&style, c.x0, c.y1)) {
            (Some(a), Some(b)) => (world * Line::new(a, b).to_path(0.1)).to_svg(),
            _ if style.along.is_some() => String::new(),
            _ => (world * Line::new((c.x0, c.y0), (c.x0, c.y1)).to_path(0.1)).to_svg(),
        };
        Overlay {
            frame: rects_path(&[frame]),
            selection,
            caret,
        }
    }
}

/// The point of the layout under world point `p`: straight through the text's transform, or, for
/// text on a path, back through the bend.
fn layout_point(
    l: &oxi_text::TextLayout,
    style: &TextStyle,
    world: Affine,
    p: Point,
) -> (f64, f64) {
    let local = world.inverse() * p;
    l.unbend(style, local).unwrap_or((local.x, local.y))
}

/// The air between a text's letters and the outline drawn around it (the editing frame, and the
/// selection box in Select mode), in the text's own units, for a type size.
pub fn frame_padding(size: f64) -> f64 {
    (size * 0.15).max(2.0)
}

/// The bytes of the old text that an edit replaced (`from..to`) and how many bytes came in their
/// place, from the selection before the key, the lengths and where the caret ended up.
fn replaced_span(
    before: &TextSel,
    old_len: usize,
    new_len: usize,
    caret_after: usize,
) -> (usize, usize, usize) {
    let (a, b) = before.range();
    if a == b && new_len < old_len {
        // A deletion at a caret (Backspace, Delete, word or line): it ends with the caret at the
        // start of what went.
        let gone = old_len - new_len;
        return (caret_after, (caret_after + gone).min(old_len), 0);
    }
    (a, b, (new_len + (b - a)).saturating_sub(old_len))
}

/// How far along its own width the anchor of point text sits: the left edge, the middle or the
/// right edge. Justified text has no box to spread in, so it anchors left.
fn anchor_factor(a: Align) -> f64 {
    match a {
        Align::Start | Align::Justify => 0.0,
        Align::Center => 0.5,
        Align::End => 1.0,
    }
}

/// Point text keeps its aligned anchor where it was while it changes width: centred text grows
/// both ways around its middle and right-aligned text grows to the left. This is the transform
/// that does it (area text has a fixed box and needs none).
/// Black or white text, whichever reads better on a shape painted with `style`: the darker the
/// fill, the lighter the text. Shapes with no plain colour of their own get the usual text colour.
pub(crate) fn readable_on(style: &crate::Style) -> [u8; 4] {
    match &style.fill {
        Some(Paint::Solid([r, g, b, a])) if *a > 127 => {
            let lum = 0.299 * f64::from(*r) + 0.587 * f64::from(*g) + 0.114 * f64::from(*b);
            if lum < 140.0 {
                [255, 255, 255, 255]
            } else {
                crate::tools::DEFAULT_TEXT
            }
        }
        _ => crate::tools::DEFAULT_TEXT,
    }
}

fn reanchored(
    old: (&str, &TextStyle),
    new: (&str, &TextStyle),
    width: Option<f64>,
    transform: Affine,
) -> Option<Affine> {
    if width.is_some() {
        return None;
    }
    let f = anchor_factor(new.1.align);
    if f == 0.0 {
        return None;
    }
    let before = layout(old.0, old.1, None).width;
    let after = layout(new.0, new.1, None).width;
    let dx = -(after - before) * f;
    (dx.abs() > 1e-9).then(|| transform * Affine::translate((dx, 0.0)))
}

impl Editor {
    /// The command that takes away the colours that stretches of the texts among `ids` have of
    /// their own (so the text's fill shows all through), or `None` when there are none. Used when
    /// the whole text is given a colour: it should not keep patches of the old ones.
    pub fn clear_text_colours_command(&self, ids: &[ObjId]) -> Option<Command> {
        let (_, leaves) = crate::pathops::selected_shapes(&self.doc, ids).ok()?;
        let cmds: Vec<Command> = leaves
            .iter()
            .filter_map(|id| match &self.doc.node(*id)?.kind {
                Kind::Text { text, style, width }
                    if style.runs.iter().any(|r| r.style.color.is_some()) =>
                {
                    let mut s = style.clone();
                    s.set_all(&Prop::Color(None));
                    Some(Command::SetKind {
                        id: *id,
                        kind: Kind::Text {
                            text: text.clone(),
                            style: s,
                            width: *width,
                        },
                    })
                }
                _ => None,
            })
            .collect();
        (!cmds.is_empty()).then(|| Command::Batch(cmds))
    }

    /// Set one formatting property for the characters `a..b` of the text object `id`, as one
    /// undo step. Returns the area to repaint, or `None` when nothing changed.
    pub fn restyle_text_range(
        &mut self,
        id: ObjId,
        a: usize,
        b: usize,
        p: &Prop,
    ) -> Result<Option<Rect>, DocError> {
        let Some(Node {
            kind: Kind::Text { text, style, width },
            transform,
            ..
        }) = self.doc.node(id)
        else {
            return Ok(None);
        };
        let mut s = style.clone();
        s.set_range(text, a, b, p);
        if &s == style {
            return Ok(None);
        }
        let mut cmds = Vec::new();
        if let Some(transform) = reanchored((text, style), (text, &s), *width, *transform) {
            cmds.push(Command::SetTransform { id, transform });
        }
        cmds.push(Command::SetKind {
            id,
            kind: Kind::Text {
                text: text.clone(),
                style: s,
                width: *width,
            },
        });
        match cmds.len() {
            1 => self.exec(cmds.pop().expect("one command")),
            _ => self.exec(Command::Batch(cmds)),
        }
    }

    /// Change the style of each text object in `ids` (others are skipped) as one undo step.
    /// Returns the area to repaint, or `None` when nothing was text.
    pub fn restyle_text(
        &mut self,
        ids: &[ObjId],
        change: impl Fn(&mut TextStyle),
    ) -> Result<Option<Rect>, DocError> {
        let mut cmds = Vec::new();
        for &id in ids {
            if let Some(Node {
                kind: Kind::Text { text, style, width },
                transform,
                ..
            }) = self.doc.node(id)
            {
                let mut s = style.clone();
                change(&mut s);
                if &s != style {
                    // A new size or weight changes the width: keep the aligned anchor in place.
                    if let Some(transform) =
                        reanchored((text, style), (text, &s), *width, *transform)
                    {
                        cmds.push(Command::SetTransform { id, transform });
                    }
                    cmds.push(Command::SetKind {
                        id,
                        kind: Kind::Text {
                            text: text.clone(),
                            style: s,
                            width: *width,
                        },
                    });
                }
            }
        }
        match cmds.len() {
            0 => Ok(None),
            1 => self.exec(cmds.pop().expect("one command")),
            _ => self.exec(Command::Batch(cmds)),
        }
    }
}
