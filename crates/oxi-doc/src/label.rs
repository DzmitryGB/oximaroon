//! Labels: a text tied to a shape (see [`Attach`]) and kept inside the shape's frame.
//!
//! The text's place and wrap width are worked out from the shape, never stored by commands: after
//! every command that can change the shape (or the label itself) [`Document::sync_labels`] puts the
//! label back where it belongs. So moving, turning, resizing, hiding, locking, reordering,
//! undoing and redoing the shape all carry the label along, and no command has to know about
//! labels.

use std::collections::HashSet;

use kurbo::{Affine, Point, Rect, Vec2};
use oxi_text::{layout, Along};

use crate::textsession::readable_on;
use crate::{Attach, AttachMode, Command, Document, Kind, ObjId, Paint};

/// Where a label goes, in world space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelBox {
    /// Centre of the frame.
    pub centre: Point,
    /// Turn of the frame (radians).
    pub angle: f64,
    /// Width and height of the frame as drawn (the shape's scale applied).
    pub w: f64,
    pub h: f64,
}

impl LabelBox {
    /// The text's local-to-world transform: the frame's top-left corner, turned with the frame,
    /// with the text box `text_h` tall placed `valign` of the way down the room left over.
    pub fn text_transform(&self, text_h: f64, valign: f64) -> Affine {
        let dy = (self.h - text_h) * valign;
        Affine::translate(self.centre.to_vec2())
            * Affine::rotate(self.angle)
            * Affine::translate(Vec2::new(-self.w / 2.0, -self.h / 2.0 + dy))
    }
}

impl Document {
    /// The command that gives text `label` the attachment `attach` (or none). A label keeps the
    /// colour it was given by itself: white on a dark shape turns back to the usual text colour
    /// when it moves out of the shape and runs along its outline over the page, and back again.
    /// A colour the person chose is left alone.
    pub fn set_attach_command(&self, label: ObjId, attach: Option<Attach>) -> Command {
        let set = Command::SetAttach {
            id: label,
            attach: attach.clone(),
        };
        let Some(node) = self.node(label) else {
            return set;
        };
        let by_itself = |a: &Attach| match (a.mode, self.node(a.target)) {
            (AttachMode::Inside { .. }, Some(t)) => readable_on(&t.style),
            _ => crate::tools::DEFAULT_TEXT,
        };
        let old = node
            .attach
            .as_ref()
            .filter(|_| self.label_target(label).is_some());
        let (Some(old), Some(new)) = (old, attach.as_ref()) else {
            return set;
        };
        let (was, now) = (by_itself(old), by_itself(new));
        if was == now || node.style.fill != Some(Paint::Solid(was)) {
            return set;
        }
        let mut style = node.style.clone();
        style.fill = Some(Paint::Solid(now));
        Command::Batch(vec![
            set,
            Command::SetStyle {
                id: label,
                style: Box::new(style),
            },
        ])
    }

    /// The shape that text `id` is the label of, while that shape exists and can carry one.
    pub fn label_target(&self, id: ObjId) -> Option<ObjId> {
        let a = self.nodes.get(&id)?.attach.as_ref()?;
        let t = self.nodes.get(&a.target)?;
        t.kind.label_frame()?;
        matches!(self.nodes.get(&id)?.kind, Kind::Text { .. }).then_some(a.target)
    }

    /// The label of shape `target`, if it has one.
    pub fn label_of(&self, target: ObjId) -> Option<ObjId> {
        self.attached
            .iter()
            .copied()
            .find(|t| self.label_target(*t) == Some(target))
    }

    /// The frame that shape `target` offers a label, in world space.
    pub fn label_box(&self, target: ObjId) -> Option<LabelBox> {
        let frame = self.nodes.get(&target)?.kind.label_frame()?;
        let world = self.world_transform(target)?;
        let c = world.as_coeffs();
        let (sx, sy) = (c[0].hypot(c[1]), c[2].hypot(c[3]));
        if sx < 1e-9 || sy < 1e-9 {
            return None;
        }
        Some(LabelBox {
            centre: world * frame.center(),
            angle: c[1].atan2(c[0]),
            w: frame.width() * sx,
            h: frame.height() * sy,
        })
    }

    /// Put every label whose shape (or the label itself) lies inside one of `roots` back in its
    /// frame, right above its shape. Returns the area to repaint.
    pub(crate) fn sync_labels(&mut self, roots: &[ObjId]) -> Option<Rect> {
        if self.attached.is_empty() || roots.is_empty() {
            return None;
        }
        let todo: Vec<ObjId> = self
            .attached
            .iter()
            .copied()
            .filter(|t| {
                let Some(target) = self.label_target(*t) else {
                    return false;
                };
                roots
                    .iter()
                    .any(|r| self.is_in_subtree(target, *r) || self.is_in_subtree(*t, *r))
            })
            .collect();
        let mut dirty: Option<Rect> = None;
        for t in todo {
            if let Some(d) = self.place_label(t) {
                dirty = Some(dirty.map_or(d, |x| x.union(d)));
            }
        }
        dirty
    }

    fn place_label(&mut self, t: ObjId) -> Option<Rect> {
        let target = self.label_target(t)?;
        let mode = self.nodes.get(&t)?.attach.as_ref()?.mode;
        let tn = self.nodes.get(&target)?;
        let (parent, visible, locked) = (tn.parent?, tn.visible, tn.locked);
        let parent_world = self.world_transform(parent)?;
        // Whether the text's sizes changed with the shape's.
        let mut rescaled = false;
        // The text's transform, wrap width and path, from the shape.
        let (transform, new_width, new_along) = match mode {
            AttachMode::Inside { valign } => {
                let lb = self.label_box(target)?;
                rescaled = self.follow_frame(t, lb.w, lb.h);
                let Kind::Text { text, style, .. } = &self.nodes.get(&t)?.kind else {
                    return None;
                };
                let height = layout(text, style, Some(lb.w)).height;
                let world_text = lb.text_transform(height, valign.factor());
                (parent_world.inverse() * world_text, Some(lb.w), None)
            }
            AttachMode::Along {
                start,
                dist,
                reverse,
            } => {
                // Letters are placed on the outline as it is drawn in the world, at their own size.
                let (start, dist) = self.follow_outline(t, target, start, dist)?;
                let a = self.label_path(target, start, dist, reverse)?;
                (parent_world.inverse(), None, Some(a))
            }
        };

        // Directly above the shape in the same container.
        let mut moved = false;
        let right_place = {
            let sibs = self.nodes.get(&parent)?.kind.children();
            let at = sibs.iter().position(|s| *s == target)?;
            self.nodes.get(&t)?.parent == Some(parent) && sibs.get(at + 1) == Some(&t)
        };
        if !right_place {
            if let Some(old) = self.nodes.get(&t)?.parent {
                if let Some(ch) = self.nodes.get_mut(&old).and_then(|n| n.kind.children_mut()) {
                    ch.retain(|c| *c != t);
                }
            }
            let ch = self.nodes.get_mut(&parent)?.kind.children_mut()?;
            let at = ch
                .iter()
                .position(|s| *s == target)
                .map_or(ch.len(), |i| i + 1);
            ch.insert(at, t);
            self.nodes.get_mut(&t)?.parent = Some(parent);
            moved = true;
        }
        let n = self.nodes.get_mut(&t)?;
        let mut changed = moved || rescaled;
        if n.transform != transform {
            n.transform = transform;
            changed = true;
        }
        if let Kind::Text { width, style, .. } = &mut n.kind {
            if *width != new_width {
                *width = new_width;
                changed = true;
            }
            if style.along != new_along {
                style.along = new_along;
                changed = true;
            }
        }
        if n.visible != visible || n.locked != locked {
            n.visible = visible;
            n.locked = locked;
            changed = true;
        }
        if !changed {
            return None;
        }
        if moved {
            self.structure_epoch += 1;
        }
        self.refresh_bounds(t)
    }

    /// A label inside a shape grows and shrinks with it: its sizes follow the smaller of the frame's
    /// width and height ratios to the frame it was first placed in (see [`crate::Attach`]), so a
    /// uniform resize keeps the line breaks and a stretch one way never makes the text outgrow the
    /// shape. Returns whether the sizes changed.
    fn follow_frame(&mut self, label: ObjId, w: f64, h: f64) -> bool {
        /// How small the text may get, as a share of its first size (so it can always come back).
        const SMALLEST: f64 = 0.01;
        let Some(n) = self.nodes.get_mut(&label) else {
            return false;
        };
        let Some(at) = n.attach.as_mut() else {
            return false;
        };
        if at.ref_w <= 0.0 || at.ref_h <= 0.0 || at.ref_scale <= 0.0 {
            at.ref_w = w;
            at.ref_h = h;
            at.ref_scale = 1.0;
            return false;
        }
        let s = (w / at.ref_w).min(h / at.ref_h).max(SMALLEST);
        let k = s / at.ref_scale;
        if (k - 1.0).abs() < 1e-9 {
            return false;
        }
        at.ref_scale = s;
        if let Kind::Text { style, .. } = &mut n.kind {
            style.size *= k;
            style.letter_spacing *= k;
            for r in &mut style.runs {
                if let Some(sz) = &mut r.style.size {
                    *sz *= k;
                }
                if let Some(ls) = &mut r.style.letter_spacing {
                    *ls *= k;
                }
            }
        }
        true
    }

    /// A text along a shape grows and shrinks with the shape: when the outline is longer or shorter
    /// than when the text was set on it, the start, the distance and the letters' size change by
    /// the same ratio (so it keeps its place along the line). Returns the start and distance now.
    fn follow_outline(
        &mut self,
        label: ObjId,
        target: ObjId,
        start: f64,
        dist: f64,
    ) -> Option<(f64, f64)> {
        let len = self.label_path(target, 0.0, 0.0, false)?.length();
        let n = self.nodes.get_mut(&label)?;
        let at = n.attach.as_mut()?;
        if len <= 0.0 {
            return Some((start, dist));
        }
        if at.ref_len <= 0.0 {
            at.ref_len = len;
            return Some((start, dist));
        }
        let k = len / at.ref_len;
        if (k - 1.0).abs() < 1e-9 {
            return Some((start, dist));
        }
        at.ref_len = len;
        let (start, dist) = (start * k, dist * k);
        if let AttachMode::Along {
            start: s, dist: d, ..
        } = &mut at.mode
        {
            *s = start;
            *d = dist;
        }
        if let Kind::Text { style, .. } = &mut n.kind {
            style.size *= k;
            for r in &mut style.runs {
                if let Some(sz) = &mut r.style.size {
                    *sz *= k;
                }
            }
        }
        Some((start, dist))
    }

    /// The path a label along `target`'s outline runs on, in world space, as the document
    /// lays it: closed shapes clockwise (so the text stands outside, upright at the top) unless
    /// `reverse`.
    pub fn label_path(&self, target: ObjId, start: f64, dist: f64, reverse: bool) -> Option<Along> {
        let world = self.world_transform(target)?;
        let path = world * self.nodes.get(&target)?.kind.local_path()?;
        let a = Along::new(&path, 0.1, 0.0, 0.0)?;
        let a = if a.closed && a.signed_area() < 0.0 {
            a.reversed()
        } else {
            a
        };
        let a = if reverse { a.reversed() } else { a };
        Some(a.with(start, dist))
    }

    /// Where the text of a label along `target`'s outline starts, in world space (a
    /// not-yet-typed label shows its caret there).
    pub fn outline_start(&self, target: ObjId) -> Option<Point> {
        let world = self.world_transform(target)?;
        let path = world * self.nodes.get(&target)?.kind.local_path()?;
        match path.elements().first()? {
            kurbo::PathEl::MoveTo(p) => Some(*p),
            _ => None,
        }
    }

    /// The label texts among `ids` (so callers can leave them out of a selection).
    pub fn labels_among(&self, ids: &[ObjId]) -> HashSet<ObjId> {
        ids.iter()
            .copied()
            .filter(|i| self.label_target(*i).is_some())
            .collect()
    }
}
