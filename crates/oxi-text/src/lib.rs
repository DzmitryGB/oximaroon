//! Text layout for Oximaroon: shaping, line breaking, carets and glyph outlines.
//!
//! parley does the layout (HarfRust shaping, so ligatures and kerning come for free, plus
//! bidi and line breaking) and system fonts come from fontique; skrifa turns glyphs into
//! outlines. Nothing here knows about documents: a [`TextStyle`], the text and an optional
//! wrap width go in; outlines, metrics and caret geometry come out.
//!
//! Layout is cached per (text, style, width), so asking again for an unchanged object is cheap.

pub mod along;
pub mod edit;
pub mod fonts;
pub mod runs;

pub use along::Along;
pub use runs::{Baseline, Prop, Run, RunStyle, SCRIPT_SCALE};

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use kurbo::{Affine, BezPath, Rect, Shape};
use parley::fontique::Blob;
use parley::style::{FontFamily, FontStyle, FontWeight, LineHeight, StyleProperty, VerticalAlign};
use parley::{
    Affinity, Alignment, AlignmentOptions, Cursor, FontContext, Layout, LayoutContext,
    PositionedLayoutItem, Selection,
};
use serde::{Deserialize, Serialize};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::types::F2Dot14;
use skrifa::raw::FontRef;
use skrifa::{GlyphId, MetadataProvider};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
    Justify,
}

/// How a piece of text looks. One style covers a whole text object.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextStyle {
    /// A font family name ("" = the system's default sans-serif). Names that are not installed
    /// fall back to the default.
    pub family: String,
    /// Font size in document units.
    pub size: f64,
    /// 100 (thin) to 900 (black); 400 is regular, 700 bold.
    pub weight: f32,
    pub italic: bool,
    /// Line height as a multiple of the font size.
    pub line_height: f64,
    /// Extra space after every character, in document units.
    pub letter_spacing: f64,
    pub align: Align,
    /// Underline and strikethrough for the whole text (runs can switch them on and off).
    #[serde(default)]
    pub underline: bool,
    #[serde(default)]
    pub strike: bool,
    /// Stretches of the text that override the properties above (see [`runs`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<Run>,
    /// Set while the text runs along a path: the letters are placed on it one by one. Whoever
    /// owns the text works it out from the path; it is saved so that text keeps its curve when
    /// the path it followed is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub along: Option<Along>,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            family: String::new(),
            size: 24.0,
            weight: 400.0,
            italic: false,
            line_height: 1.2,
            letter_spacing: 0.0,
            align: Align::Start,
            underline: false,
            strike: false,
            runs: Vec::new(),
            along: None,
        }
    }
}

impl TextStyle {
    fn hash_into<H: Hasher>(&self, h: &mut H) {
        self.family.hash(h);
        self.size.to_bits().hash(h);
        self.weight.to_bits().hash(h);
        self.italic.hash(h);
        self.line_height.to_bits().hash(h);
        self.letter_spacing.to_bits().hash(h);
        self.align.hash_discriminant(h);
        self.underline.hash(h);
        self.strike.hash(h);
        if let Some(a) = &self.along {
            a.hash_into(h);
        }
        for r in self.runs.iter().take(runs::MAX_RUNS) {
            r.start.hash(h);
            r.end.hash(h);
            r.style.family.hash(h);
            r.style.size.map(f64::to_bits).hash(h);
            r.style.weight.map(f32::to_bits).hash(h);
            r.style.italic.hash(h);
            r.style.letter_spacing.map(f64::to_bits).hash(h);
            r.style.underline.hash(h);
            r.style.strike.hash(h);
            r.style.color.hash(h);
            r.style.baseline.hash(h);
        }
    }
}

impl Align {
    fn hash_discriminant<H: Hasher>(self, h: &mut H) {
        (self as u8).hash(h);
    }
}

/// What a stretch is drawn in when it has a colour of its own (the layout's brush).
type Ink = Option<[u8; 4]>;

struct Engine {
    fonts: FontContext,
    layouts: LayoutContext<Ink>,
    cache: HashMap<u64, Arc<TextLayout>>,
}

thread_local! {
    static ENGINE: RefCell<Engine> = RefCell::new(Engine {
        fonts: font_context(),
        layouts: LayoutContext::new(),
        cache: HashMap::new(),
    });
}

/// A font context that has the bundled fonts, and uses them for the generic families: the
/// same sans-serif, serif and monospace everywhere, not whatever the system picks.
fn font_context() -> FontContext {
    use parley::fontique::GenericFamily;
    let mut fonts = FontContext::new();
    for data in fonts::BUNDLED {
        fonts
            .collection
            .register_fonts(Blob::new(Arc::new(*data)), None);
    }
    for (generic, family) in [
        (GenericFamily::SansSerif, fonts::DEFAULT_FAMILY),
        (GenericFamily::SystemUi, fonts::DEFAULT_FAMILY),
        (GenericFamily::Serif, "Tinos"),
        (GenericFamily::Monospace, "Liberation Mono"),
    ] {
        if let Some(id) = fonts.collection.family_id(family) {
            fonts
                .collection
                .set_generic_families(generic, std::iter::once(id));
        }
    }
    fonts
}

pub use fonts::SHIPPED_FAMILIES;

/// Names of the installed font families, sorted.
pub fn font_families() -> Vec<String> {
    ENGINE.with(|e| {
        let mut e = e.borrow_mut();
        let mut names: Vec<String> = e
            .fonts
            .collection
            .family_names()
            .map(str::to_string)
            .collect();
        names.sort_by_key(|n| n.to_lowercase());
        names.dedup();
        names
    })
}

/// A laid-out piece of text.
pub struct TextLayout {
    layout: Layout<Ink>,
    text: String,
    /// All glyph outlines, in the object's local space (y down, origin at the top-left of the
    /// first line's box).
    pub outline: BezPath,
    /// The outline cut by colour, in layout order: the colour of each stretch (`None` where the
    /// object's own fill applies) and its letters. Empty when no stretch has a colour of its own.
    pub parts: Vec<(Option<[u8; 4]>, BezPath)>,
    /// The size of the laid-out text.
    pub width: f64,
    pub height: f64,
    pub lines: usize,
    /// How far the first line's baseline is below the top of the text's box (0 for no text).
    pub baseline: f64,
}

/// Lay out `text`. With `wrap_width` the lines break to fit it (area text); without, only at
/// explicit newlines (point text).
pub fn layout(text: &str, style: &TextStyle, wrap_width: Option<f64>) -> Arc<TextLayout> {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    style.hash_into(&mut hasher);
    wrap_width.map(f64::to_bits).hash(&mut hasher);
    let key = hasher.finish();
    ENGINE.with(|e| {
        let mut e = e.borrow_mut();
        if let Some(hit) = e.cache.get(&key) {
            return hit.clone();
        }
        if e.cache.len() > 2000 {
            e.cache.clear();
        }
        let made = Arc::new(build(&mut e, text, style, wrap_width));
        e.cache.insert(key, made.clone());
        made
    })
}

fn build(e: &mut Engine, text: &str, style: &TextStyle, wrap_width: Option<f64>) -> TextLayout {
    let Engine { fonts, layouts, .. } = e;
    let mut b = layouts.ranged_builder(fonts, text, 1.0, true);
    b.push_default(StyleProperty::FontSize(style.size.max(0.1) as f32));
    b.push_default(StyleProperty::FontWeight(FontWeight::new(style.weight)));
    b.push_default(StyleProperty::FontStyle(if style.italic {
        FontStyle::Italic
    } else {
        FontStyle::Normal
    }));
    b.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(
        style.line_height.max(0.1) as f32,
    )));
    b.push_default(StyleProperty::LetterSpacing(style.letter_spacing as f32));
    let base = if style.family.is_empty() {
        fonts::DEFAULT_FAMILY
    } else {
        &style.family
    };
    b.push_default(StyleProperty::FontFamily(family_of(base)));
    b.push_default(StyleProperty::Underline(style.underline));
    b.push_default(StyleProperty::Strikethrough(style.strike));
    // The stretches that differ from the rest (later ones win where they overlap).
    for r in style.valid_runs(text) {
        let range = r.start..r.end;
        let st = &r.style;
        if let Some(f) = &st.family {
            let family = family_of(if f.is_empty() {
                fonts::DEFAULT_FAMILY
            } else {
                f
            });
            b.push(StyleProperty::FontFamily(family), range.clone());
        }
        // Superscripts and subscripts are smaller and sit off the baseline.
        let script = st.baseline.unwrap_or_default();
        if script != Baseline::Normal {
            let size = st.size.unwrap_or(style.size) * SCRIPT_SCALE;
            b.push(StyleProperty::FontSize(size.max(0.1) as f32), range.clone());
            let align = if script == Baseline::Super {
                VerticalAlign::SUPER
            } else {
                VerticalAlign::SUB
            };
            b.push(StyleProperty::VerticalAlign(align), range.clone());
        } else if let Some(v) = st.size {
            b.push(StyleProperty::FontSize(v.max(0.1) as f32), range.clone());
        }
        if let Some(c) = st.color {
            b.push(StyleProperty::Brush(Some(c)), range.clone());
        }
        if let Some(v) = st.weight {
            b.push(StyleProperty::FontWeight(FontWeight::new(v)), range.clone());
        }
        if let Some(v) = st.italic {
            let slant = if v {
                FontStyle::Italic
            } else {
                FontStyle::Normal
            };
            b.push(StyleProperty::FontStyle(slant), range.clone());
        }
        if let Some(v) = st.letter_spacing {
            b.push(StyleProperty::LetterSpacing(v as f32), range.clone());
        }
        if let Some(v) = st.underline {
            b.push(StyleProperty::Underline(v), range.clone());
        }
        if let Some(v) = st.strike {
            b.push(StyleProperty::Strikethrough(v), range.clone());
        }
    }
    let mut layout: Layout<Ink> = b.build(text);
    let align = match style.align {
        Align::Start => Alignment::Start,
        Align::Center => Alignment::Center,
        Align::End => Alignment::End,
        Align::Justify => Alignment::Justify,
    };
    // Point text has no box to align in; the widest line stands in for it.
    layout.set_alignment(align, AlignmentOptions::default());
    layout.break_all_lines(wrap_width.map(|w| w.max(1.0) as f32));

    let (outline, parts) = outline_of(&layout, along_of(style, &layout), style.size * BODY);
    let baseline = layout
        .lines()
        .next()
        .map_or(0.0, |l| f64::from(l.metrics().baseline));
    TextLayout {
        width: f64::from(layout.full_width()),
        height: f64::from(layout.height()),
        lines: layout.len(),
        baseline,
        text: text.to_string(),
        outline,
        parts,
        layout,
    }
}

/// A family string as parley wants it: a plain name, or (when it holds a comma or is a generic
/// word such as `serif` or `monospace`) a CSS-style list like `Times New Roman, Liberation Serif,
/// serif`, where the first installed family wins.
fn family_of(name: &str) -> FontFamily<'static> {
    use parley::style::FontFamilyName;
    let name = fonts::with_fallback(name);
    let generic = matches!(
        FontFamilyName::parse(name),
        Some(FontFamilyName::Generic(_))
    );
    // Whatever is asked for, a family that is not installed falls back to the default one.
    if generic {
        FontFamily::Source(name.to_string().into())
    } else if name.contains(',') {
        FontFamily::Source(format!("{name}, {}", fonts::DEFAULT_FAMILY).into())
    } else {
        FontFamily::List(
            vec![
                FontFamilyName::Named(name.to_string().into()),
                FontFamilyName::Named(fonts::DEFAULT_FAMILY.into()),
            ]
            .into(),
        )
    }
}

struct Pen<'a>(&'a mut BezPath);

impl OutlinePen for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to((f64::from(x), f64::from(y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to((f64::from(x), f64::from(y)));
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.0.quad_to(
            (f64::from(cx0), f64::from(cy0)),
            (f64::from(x), f64::from(y)),
        );
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.curve_to(
            (f64::from(cx0), f64::from(cy0)),
            (f64::from(cx1), f64::from(cy1)),
            (f64::from(x), f64::from(y)),
        );
    }
    fn close(&mut self) {
        self.0.close_path();
    }
}

/// A rectangle whose signed area has the sign of `winding`.
fn bar(x0: f64, y0: f64, x1: f64, y1: f64, winding: f64) -> BezPath {
    let mut p = BezPath::new();
    p.move_to((x0, y0));
    p.line_to((x1, y0));
    p.line_to((x1, y1));
    p.line_to((x0, y1));
    p.close_path();
    if p.area().signum() != winding.signum() {
        let mut q = BezPath::new();
        q.move_to((x0, y0));
        q.line_to((x0, y1));
        q.line_to((x1, y1));
        q.line_to((x1, y0));
        q.close_path();
        return q;
    }
    p
}

/// How tall letters stand, as a part of the text size: what text along a path is spaced round.
pub const BODY: f64 = 0.72;

fn outline_of(
    layout: &Layout<Ink>,
    along: Option<(&Along, f64)>,
    body: f64,
) -> (BezPath, Vec<(Ink, BezPath)>) {
    let mut all = BezPath::new();
    let mut parts: Vec<(Ink, BezPath)> = Vec::new();
    let mut winding = 1.0;
    let baseline0 = layout
        .lines()
        .next()
        .map_or(0.0, |l| f64::from(l.metrics().baseline));
    // Along a path the letters are spaced along the baseline, not along the path itself.
    let track = along.map(|(a, shift)| {
        let t = a.track(body);
        let u0 = t.u_of(a.start) + shift;
        (t, u0)
    });
    for line in layout.lines() {
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(run) = item else {
                continue;
            };
            let r = run.run();
            let font = r.font();
            let data: &Blob<u8> = &font.data;
            let Ok(font_ref) = FontRef::from_index(data.as_ref(), font.index) else {
                continue;
            };
            let outlines = font_ref.outline_glyphs();
            let coords: Vec<F2Dot14> = r
                .normalized_coords()
                .iter()
                .map(|c| F2Dot14::from_bits(c.to_bits()))
                .collect();
            let location = LocationRef::new(&coords);
            let size = r.font_size();
            let mut run_area: f64 = 0.0;
            let mut mine = BezPath::new();
            for g in run.positioned_glyphs() {
                let Some(glyph) = outlines.get(GlyphId::new(g.id)) else {
                    continue;
                };
                let mut path = BezPath::new();
                let settings = DrawSettings::unhinted(Size::new(size), location);
                if glyph.draw(settings, &mut Pen(&mut path)).is_err() {
                    continue;
                }
                // Font units run y-up; the layout runs y-down, with the baseline at `g.y`.
                let flip = Affine::scale_non_uniform(1.0, -1.0);
                let t = match &track {
                    None => Affine::translate((f64::from(g.x), f64::from(g.y))) * flip,
                    Some((tr, u0)) => {
                        // The whole letter goes where the baseline is under its middle; letters
                        // past the end of an open path are left out.
                        let adv = f64::from(g.advance);
                        let u = u0 + f64::from(g.x) + adv / 2.0;
                        match tr.place(u, adv, f64::from(g.y) - baseline0) {
                            Some(place) => place * flip,
                            None => continue,
                        }
                    }
                };
                let placed = t * path;
                run_area += placed.area();
                mine.extend(placed.elements().iter().copied());
            }
            // Underline and strikethrough: a bar along the run, wound the way this font's glyphs are
            // so that it fills together with them (a font's outer contours turn one way, and a bar
            // turning the other would cut a hole where it crosses a letter).
            let style = run.style();
            if along.is_none() && (style.underline.is_some() || style.strikethrough.is_some()) {
                if run_area.abs() > 1e-6 {
                    winding = run_area.signum();
                }
                let fm = r.font_metrics();
                let fs = f64::from(size);
                let x0 = f64::from(run.offset());
                let x1 = x0 + f64::from(run.advance());
                let base = f64::from(run.baseline());
                for (deco, offset, thick, fallback_offset) in [
                    (
                        style.underline.as_ref(),
                        fm.underline_offset,
                        fm.underline_size,
                        -0.12 * fs,
                    ),
                    (
                        style.strikethrough.as_ref(),
                        fm.strikethrough_offset,
                        fm.strikethrough_size,
                        0.3 * fs,
                    ),
                ] {
                    let Some(d) = deco else { continue };
                    let mut off = f64::from(d.offset.unwrap_or(offset));
                    let mut th = f64::from(d.size.unwrap_or(thick));
                    if th < fs / 40.0 {
                        th = fs / 16.0;
                    }
                    if off == 0.0 {
                        off = fallback_offset;
                    }
                    let top = base - off;
                    mine.extend(
                        bar(x0, top, x1, top + th, winding)
                            .elements()
                            .iter()
                            .copied(),
                    );
                }
            }
            // This run's letters and bars go with the other runs of the same colour.
            all.extend(mine.elements().iter().copied());
            match parts.iter_mut().find(|(c, _)| *c == style.brush) {
                Some((_, p)) => p.extend(mine.elements().iter().copied()),
                None => parts.push((style.brush, mine)),
            }
        }
    }
    // Only a text with a colour of its own needs the cut.
    if parts.iter().all(|(c, _)| c.is_none()) {
        parts.clear();
    }
    (all, parts)
}

/// The path to run along and how far its text starts left of where the box's own left edge
/// goes: none for left-aligned text, half the widest line for centred, all of it for right-aligned.
fn along_of<'a>(style: &'a TextStyle, layout: &Layout<Ink>) -> Option<(&'a Along, f64)> {
    let a = style.along.as_ref()?;
    let w = f64::from(layout.full_width());
    let shift = match style.align {
        Align::Start | Align::Justify => 0.0,
        Align::Center => -w / 2.0,
        Align::End => -w,
    };
    Some((a, shift))
}

impl TextLayout {
    /// How far left of the box's own left edge a text laid along a path starts: nothing for
    /// left-aligned text, half the widest line for centred, all of it for right-aligned.
    fn along_shift(&self, style: &TextStyle) -> f64 {
        match style.align {
            Align::Start | Align::Justify => 0.0,
            Align::Center => -self.width / 2.0,
            Align::End => -self.width,
        }
    }

    /// Where the layout's point (x, y) ends up when the text runs along a path (see
    /// [`TextStyle::along`]); `None` for ordinary text or a point off the end of an open path.
    pub fn bend(&self, style: &TextStyle, x: f64, y: f64) -> Option<kurbo::Point> {
        let a = style.along.as_ref()?;
        let t = a.track(style.size * BODY);
        t.map(
            t.u_of(a.start) + self.along_shift(style) + x,
            y - self.baseline,
        )
    }

    /// The reverse of [`TextLayout::bend`]: the point of the layout that world point `p` is
    /// nearest to, for placing a caret from a click.
    pub fn unbend(&self, style: &TextStyle, p: kurbo::Point) -> Option<(f64, f64)> {
        let a = style.along.as_ref()?;
        let (s, rise) = a.unmap(p);
        let t = a.track(style.size * BODY);
        let len = t.len();
        let mut x = t.u_of(s) - t.u_of(a.start) - self.along_shift(style);
        if a.closed {
            // A closed path wraps: take the way round that lands nearest the text.
            x = x.rem_euclid(len);
            if x > self.width + (len - self.width) / 2.0 {
                x -= len;
            }
        }
        Some((x, rise + self.baseline))
    }

    /// The outline of the layout rectangle `r`, followed along the path (sides cut into short
    /// steps so it curves with it). Straight, as given, for ordinary text.
    pub fn bend_rect(&self, style: &TextStyle, r: Rect) -> BezPath {
        let mut out = BezPath::new();
        if style.along.is_none() {
            out.extend(r.to_path(0.1).elements().iter().copied());
            return out;
        }
        let n = ((r.width() / 8.0).ceil() as usize).clamp(1, 400);
        let at = |x: f64, y: f64| self.bend(style, x, y);
        let mut pts: Vec<kurbo::Point> = Vec::new();
        for i in 0..=n {
            pts.extend(at(r.x0 + r.width() * i as f64 / n as f64, r.y0));
        }
        for i in (0..=n).rev() {
            pts.extend(at(r.x0 + r.width() * i as f64 / n as f64, r.y1));
        }
        if let Some((first, rest)) = pts.split_first() {
            out.move_to(*first);
            for p in rest {
                out.line_to(*p);
            }
            out.close_path();
        }
        out
    }
}

/// Where one line of a layout sits.
#[derive(Clone, Debug, PartialEq)]
pub struct LineInfo {
    /// The line's text, without its trailing newline.
    pub text: String,
    /// Left edge of the line's text, after alignment.
    pub x: f64,
    /// The baseline's y.
    pub baseline: f64,
    /// Where the line starts in the text (a byte offset).
    pub start: usize,
}

impl TextLayout {
    /// How far the text at byte `index` sits above the baseline of its line (negative: below):
    /// what a superscript or subscript is shifted by. Zero for ordinary text.
    pub fn rise_at(&self, index: usize) -> f64 {
        for line in self.layout.lines() {
            let base = line.metrics().baseline;
            for item in line.items() {
                if let PositionedLayoutItem::GlyphRun(run) = item {
                    let range = run.run().text_range();
                    if range.start <= index && index < range.end {
                        return f64::from(base - run.baseline());
                    }
                }
            }
        }
        0.0
    }

    /// The lines with the position each starts at, for writers that emit live text.
    pub fn line_infos(&self) -> Vec<LineInfo> {
        self.layout
            .lines()
            .map(|line| {
                let m = line.metrics();
                let range = line.text_range();
                let text = self.text.get(range.clone()).unwrap_or("");
                LineInfo {
                    text: text.trim_end_matches(['\n', '\r']).to_string(),
                    x: f64::from(m.offset),
                    baseline: f64::from(m.baseline),
                    start: range.start,
                }
            })
            .collect()
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// The caret at byte offset `index`: a thin box as tall as its line.
    pub fn caret(&self, index: usize) -> Rect {
        let c = Cursor::from_byte_index(
            &self.layout,
            index.min(self.text.len()),
            Affinity::Downstream,
        );
        let b = c.geometry(&self.layout, 1.5);
        Rect::new(b.x0, b.y0, b.x1, b.y1)
    }

    /// The byte offset nearest the point (x, y) in layout space.
    pub fn hit(&self, x: f64, y: f64) -> usize {
        Cursor::from_point(&self.layout, x as f32, y as f32).index()
    }

    /// The boxes covering the text between byte offsets `a` and `b`, one per line.
    pub fn selection_rects(&self, a: usize, b: usize) -> Vec<Rect> {
        let len = self.text.len();
        let anchor = Cursor::from_byte_index(&self.layout, a.min(len), Affinity::Downstream);
        let focus = Cursor::from_byte_index(&self.layout, b.min(len), Affinity::Downstream);
        Selection::new(anchor, focus)
            .geometry(&self.layout)
            .into_iter()
            .map(|(r, _)| Rect::new(r.x0, r.y0, r.x1, r.y1))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Shape;

    fn lay(text: &str) -> Arc<TextLayout> {
        layout(text, &TextStyle::default(), None)
    }

    fn contours(p: &BezPath) -> usize {
        p.elements()
            .iter()
            .filter(|e| matches!(e, kurbo::PathEl::MoveTo(_)))
            .count()
    }

    #[test]
    fn text_has_size_and_outlines() {
        let t = lay("Hello");
        assert!(t.width > 30.0 && t.width < 200.0, "{}", t.width);
        assert!(t.height > 20.0 && t.height < 40.0, "{}", t.height);
        assert_eq!(t.lines, 1);
        // H, e, l, l, o: five glyphs, the e and o with holes.
        assert!(contours(&t.outline) >= 7, "{}", contours(&t.outline));
        let b = t.outline.bounding_box();
        assert!(
            b.x0 >= -1.0 && b.y0 >= 0.0 && b.y1 <= t.height + 1.0,
            "{b:?}"
        );
    }

    #[test]
    fn size_scales_the_text() {
        let small = layout(
            "Hello",
            &TextStyle {
                size: 12.0,
                ..Default::default()
            },
            None,
        );
        let big = layout(
            "Hello",
            &TextStyle {
                size: 48.0,
                ..Default::default()
            },
            None,
        );
        assert!(
            (big.width / small.width - 4.0).abs() < 0.05,
            "{} {}",
            big.width,
            small.width
        );
    }

    #[test]
    fn newlines_and_wrapping_make_lines() {
        assert_eq!(lay("one\ntwo\nthree").lines, 3);
        let long = "the quick brown fox jumps over the lazy dog";
        let wide = layout(long, &TextStyle::default(), None);
        assert_eq!(wide.lines, 1);
        let narrow = layout(long, &TextStyle::default(), Some(150.0));
        assert!(narrow.lines >= 3, "{}", narrow.lines);
        assert!(narrow.width <= 150.5, "{}", narrow.width);
        assert!(narrow.height > wide.height * 2.5);
    }

    #[test]
    fn line_height_and_letter_spacing_apply() {
        let base = lay("a\nb");
        let tall = layout(
            "a\nb",
            &TextStyle {
                line_height: 2.4,
                ..Default::default()
            },
            None,
        );
        assert!(
            tall.height > base.height * 1.7,
            "{} {}",
            tall.height,
            base.height
        );
        let plain = lay("iiii");
        let spaced = layout(
            "iiii",
            &TextStyle {
                letter_spacing: 5.0,
                ..Default::default()
            },
            None,
        );
        assert!(
            (spaced.width - plain.width - 20.0).abs() < 1.0,
            "{} {}",
            spaced.width,
            plain.width
        );
    }

    #[test]
    fn kerning_pulls_pairs_together() {
        // With kerning AV is narrower than A and V set separately.
        let (a, v, av) = (lay("A").width, lay("V").width, lay("AV").width);
        assert!(av < a + v - 0.5, "AV {av} vs A+V {}", a + v);
    }

    #[test]
    fn weight_italic_and_family_change_the_glyphs() {
        let plain = lay("Hamburgefonstiv");
        let bold = layout(
            "Hamburgefonstiv",
            &TextStyle {
                weight: 700.0,
                ..Default::default()
            },
            None,
        );
        let italic = layout(
            "Hamburgefonstiv",
            &TextStyle {
                italic: true,
                ..Default::default()
            },
            None,
        );
        assert!(
            bold.width > plain.width + 1.0,
            "bold {} plain {}",
            bold.width,
            plain.width
        );
        assert_ne!(italic.outline.to_svg(), plain.outline.to_svg());
        // A family that does not exist falls back instead of failing.
        let missing = layout(
            "Hamburgefonstiv",
            &TextStyle {
                family: "No Such Font 123".into(),
                ..Default::default()
            },
            None,
        );
        assert!((missing.width - plain.width).abs() < 1.0);
        assert!(contours(&missing.outline) > 5);
    }

    #[test]
    fn bundled_fonts_are_always_there_and_stand_in_for_calibri_and_arial() {
        let names = font_families();
        for f in SHIPPED_FAMILIES {
            assert!(names.iter().any(|n| n == *f), "{f} missing from {names:?}");
        }
        let width = |family: &str| {
            layout(
                "Hamburgefonstiv 0123",
                &TextStyle {
                    family: family.into(),
                    ..Default::default()
                },
                None,
            )
            .width
        };
        let (roboto, carlito, liberation) =
            (width("Roboto"), width("Carlito"), width("Liberation Sans"));
        assert!((carlito - roboto).abs() > 1.0, "the fonts should differ");
        // No family means the default, and so does the generic sans-serif.
        assert_eq!(width(""), roboto);
        assert_eq!(width("sans-serif"), roboto);
        // Without the real fonts (the test machine may have them), Calibri and Arial are
        // measured like their metric-compatible stand-ins.
        let installed = |n: &str| names.iter().any(|x| x == n);
        if !installed("Calibri") {
            assert_eq!(width("Calibri"), carlito);
        }
        if !installed("Arial") {
            assert_eq!(width("Arial"), liberation);
            assert_eq!(width("Helvetica"), liberation);
        }
        // A family nobody has falls back to the default.
        assert_eq!(width("No Such Font 123"), roboto);
    }

    #[test]
    fn installed_families_can_be_listed_and_chosen() {
        let names = font_families();
        if names.is_empty() {
            println!("no fonts installed; skipping");
            return;
        }
        println!(
            "{} families, e.g. {:?}",
            names.len(),
            &names[..names.len().min(5)]
        );
        let other = names
            .iter()
            .find(|n| n.contains("Mono"))
            .or(names.first())
            .unwrap();
        let t = layout(
            "Hamburgefonstiv",
            &TextStyle {
                family: other.clone(),
                ..Default::default()
            },
            None,
        );
        assert!(t.width > 10.0 && contours(&t.outline) > 5);
    }

    #[test]
    fn carets_and_hit_testing_agree() {
        let t = lay("Hello world");
        let start = t.caret(0);
        let end = t.caret(11);
        assert!(start.x0.abs() < 2.0, "{start:?}");
        assert!((end.x0 - t.width).abs() < 2.0, "{end:?} vs {}", t.width);
        assert!(end.height() > 10.0);
        for i in 0..=11 {
            let c = t.caret(i);
            assert_eq!(t.hit(c.x0 + 0.2, c.center().y), i, "caret {i} at {c:?}");
        }
        // Past the right end and below the text clamp to the last position.
        assert_eq!(t.hit(10_000.0, 5.0), 11);
        // Below the text, the position is on the last line, at the clicked x.
        assert_eq!(t.hit(5.0, 10_000.0), 0);
        let two = lay("ab\ncd");
        assert_eq!(two.hit(5.0, 10_000.0), 3, "start of the last line");
        assert_eq!(two.hit(10_000.0, 10_000.0), 5, "end of the last line");
        // Carets on different lines sit at different heights.
        let two = lay("ab\ncd");
        assert!(two.caret(4).y0 > two.caret(0).y0 + 10.0);
    }

    #[test]
    fn selections_cover_the_selected_characters() {
        let t = lay("Hello world");
        let r = t.selection_rects(0, 5);
        assert_eq!(r.len(), 1);
        assert!(
            (r[0].x0 - t.caret(0).x0).abs() < 2.0 && (r[0].x1 - t.caret(5).x0).abs() < 2.0,
            "{r:?}"
        );
        // Backwards gives the same box; empty gives none.
        assert_eq!(t.selection_rects(5, 0), r);
        assert!(t.selection_rects(3, 3).is_empty());
        // Across lines: one box per line.
        let two = layout("one two three four", &TextStyle::default(), Some(70.0));
        assert!(two.selection_rects(0, 18).len() >= 2);
    }

    #[test]
    fn alignment_moves_short_lines_inside_the_box() {
        let text = "long first line\nhi";
        let left = layout(text, &TextStyle::default(), Some(300.0));
        let centre = layout(
            text,
            &TextStyle {
                align: Align::Center,
                ..Default::default()
            },
            Some(300.0),
        );
        let right = layout(
            text,
            &TextStyle {
                align: Align::End,
                ..Default::default()
            },
            Some(300.0),
        );
        let x = |t: &TextLayout| t.caret(17).x0; // after "hi"... position of the short line
        assert!(x(&centre) > x(&left) + 20.0, "{} {}", x(&centre), x(&left));
        assert!(
            x(&right) > x(&centre) + 20.0,
            "{} {}",
            x(&right),
            x(&centre)
        );
    }

    #[test]
    fn empty_text_and_odd_input_are_fine() {
        let e = lay("");
        assert_eq!(e.outline.elements().len(), 0);
        assert!(
            e.height > 0.0,
            "an empty line still has a height for the caret"
        );
        assert!(e.caret(0).height() > 10.0);
        let weird = lay("a\u{0}b\r\n\u{202e}x\u{1F600}\t");
        assert!(weird.lines >= 2);
        assert!(!lay("日本語 text العربية").outline.elements().is_empty());
    }

    #[test]
    fn line_infos_give_text_and_baselines() {
        let t = lay("first\nsecond line");
        let l = t.line_infos();
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].text, "first");
        assert_eq!(l[1].text, "second line");
        assert!(l[1].baseline > l[0].baseline + 15.0, "{l:?}");
        assert!(l[0].baseline > 10.0 && l[0].baseline < t.height);
        let centred = layout(
            "long first line\nhi",
            &TextStyle {
                align: Align::Center,
                ..Default::default()
            },
            Some(300.0),
        );
        let c = centred.line_infos();
        assert!(c[1].x > c[0].x + 20.0, "{c:?}");
    }

    #[test]
    fn identical_requests_share_one_layout() {
        let a = lay("cache me");
        let b = lay("cache me");
        assert!(Arc::ptr_eq(&a, &b));
        let c = layout(
            "cache me",
            &TextStyle {
                size: 25.0,
                ..Default::default()
            },
            None,
        );
        assert!(!Arc::ptr_eq(&a, &c));
    }

    fn styled(text: &str, f: impl Fn(&mut TextStyle)) -> Arc<TextLayout> {
        let mut st = TextStyle::default();
        f(&mut st);
        layout(text, &st, None)
    }

    #[test]
    fn a_bold_stretch_makes_the_text_wider() {
        let plain = styled("Hello world", |_| {});
        let bold = styled("Hello world", |s| {
            s.set_range("Hello world", 0, 5, &Prop::Weight(900.0))
        });
        assert!(
            bold.width > plain.width + 1.0,
            "{} vs {}",
            bold.width,
            plain.width
        );
    }

    #[test]
    fn a_larger_stretch_makes_the_line_taller() {
        let plain = styled("Hello world", |_| {});
        let big = styled("Hello world", |s| {
            s.set_range("Hello world", 6, 11, &Prop::Size(60.0))
        });
        assert!(
            big.height > plain.height + 10.0,
            "{} vs {}",
            big.height,
            plain.height
        );
    }

    #[test]
    fn letter_spacing_in_a_stretch_only_widens_that_stretch() {
        let plain = styled("abcdef", |_| {});
        let spaced = styled("abcdef", |s| {
            s.set_range("abcdef", 0, 3, &Prop::LetterSpacing(10.0))
        });
        let all = styled("abcdef", |s| s.letter_spacing = 10.0);
        assert!(spaced.width > plain.width + 20.0);
        assert!(all.width > spaced.width + 20.0);
    }

    #[test]
    fn underline_and_strikethrough_add_bars_to_the_outline() {
        let plain = styled("Hello", |_| {});
        let under = styled("Hello", |s| s.underline = true);
        let strike = styled("Hello", |s| s.strike = true);
        let both = styled("Hello", |s| {
            s.underline = true;
            s.strike = true;
        });
        let n = |l: &TextLayout| l.outline.elements().len();
        assert_eq!(n(&under), n(&plain) + 5, "one closed rectangle");
        assert_eq!(n(&strike), n(&plain) + 5);
        assert_eq!(n(&both), n(&plain) + 10);
        // The underline sits under the baseline, the strikethrough above it.
        let base = plain.line_infos()[0].baseline;
        let bar = |l: &TextLayout| {
            let els = l.outline.elements();
            let tail: BezPath = els[els.len() - 5..].iter().copied().collect();
            tail.bounding_box()
        };
        let u = bar(&under);
        assert!(
            u.y0 >= base - 0.5 && u.y1 > base,
            "underline {u:?} baseline {base}"
        );
        assert!(
            u.width() >= plain.width - 1.0,
            "spans the text: {} vs {}",
            u.width(),
            plain.width
        );
        let k = bar(&strike);
        assert!(k.y1 < base, "strikethrough {k:?} baseline {base}");
        assert!(k.y0 > base - 24.0);
    }

    #[test]
    fn a_decorated_stretch_covers_only_its_own_width() {
        let whole = styled("Hello world", |s| s.underline = true);
        let part = styled("Hello world", |s| {
            s.set_range("Hello world", 6, 11, &Prop::Underline(true))
        });
        let bar = |l: &TextLayout| {
            let els = l.outline.elements();
            let tail: BezPath = els[els.len() - 5..].iter().copied().collect();
            tail.bounding_box()
        };
        // "world" is the last stretch, so its bar is the last thing in the outline.
        assert!(bar(&part).width() < bar(&whole).width() * 0.7);
        assert!(bar(&part).x0 > whole.width * 0.4, "starts under the w");
    }

    #[test]
    fn a_bar_does_not_cut_a_hole_in_the_letters() {
        // Fill rule: everything in the outline winds the same way, so a point inside both a
        // glyph and the bar is still inside the shape.
        let l = styled("l", |s| {
            s.underline = true;
            s.size = 100.0;
        });
        let els = l.outline.elements();
        let tail: BezPath = els[els.len() - 5..].iter().copied().collect();
        let head: BezPath = els[..els.len() - 5].iter().copied().collect();
        assert_eq!(
            tail.area().signum(),
            head.area().signum(),
            "bar {} glyphs {}",
            tail.area(),
            head.area()
        );
    }

    #[test]
    fn a_coloured_stretch_gets_its_own_part_of_the_outline() {
        let plain = styled("Hello world", |_| {});
        assert!(plain.parts.is_empty(), "no colours, no cut");
        let red = [200, 0, 0, 255];
        let l = styled("Hello world", |s| {
            s.set_range("Hello world", 0, 5, &Prop::Color(Some(red)))
        });
        assert_eq!(
            l.parts.len(),
            2,
            "{:?}",
            l.parts.iter().map(|p| p.0).collect::<Vec<_>>()
        );
        let coloured = l.parts.iter().find(|p| p.0 == Some(red)).unwrap();
        let rest = l.parts.iter().find(|p| p.0.is_none()).unwrap();
        // "Hello" is on the left, " world" on the right.
        assert!(coloured.1.bounding_box().x1 <= rest.1.bounding_box().x1);
        assert!(rest.1.bounding_box().x0 > coloured.1.bounding_box().x0);
        // The parts are exactly the whole outline, and the layout's size is unchanged.
        let n: usize = l.parts.iter().map(|p| p.1.elements().len()).sum();
        assert_eq!(n, l.outline.elements().len());
        assert_eq!(l.outline.elements().len(), plain.outline.elements().len());
        assert!((l.width - plain.width).abs() < 1e-6);
    }

    #[test]
    fn a_colour_change_in_the_middle_makes_three_parts_where_colours_differ() {
        let a = [10, 20, 30, 255];
        let b = [200, 100, 0, 128];
        let t = "abcdefghij";
        let l = styled(t, |s| {
            s.set_range(t, 2, 4, &Prop::Color(Some(a)));
            s.set_range(t, 6, 8, &Prop::Color(Some(b)));
            s.set_range(t, 8, 10, &Prop::Color(Some(a)));
        });
        let colours: Vec<_> = l.parts.iter().map(|p| p.0).collect();
        assert_eq!(l.parts.len(), 3, "{colours:?}");
        assert!(
            colours.contains(&Some(a)) && colours.contains(&Some(b)) && colours.contains(&None)
        );
    }

    #[test]
    fn superscript_is_smaller_and_raised_subscript_lowered() {
        let t = "x2";
        let plain = styled(t, |_| {});
        let sup = styled(t, |s| {
            s.set_range(t, 1, 2, &Prop::Baseline(Baseline::Super))
        });
        let sub = styled(t, |s| s.set_range(t, 1, 2, &Prop::Baseline(Baseline::Sub)));
        let top = |l: &TextLayout| l.outline.bounding_box().y0;
        let bottom = |l: &TextLayout| l.outline.bounding_box().y1;
        // The "2" in each layout, by its own bounding box: its contours start right of the "x".
        let xw = styled("x", |_| {}).width;
        let glyph2 = |l: &TextLayout| {
            let mut p = BezPath::new();
            let mut cur = BezPath::new();
            let mut keep = false;
            for e in l.outline.elements() {
                if let kurbo::PathEl::MoveTo(pt) = e {
                    if keep {
                        p.extend(cur.elements().iter().copied());
                    }
                    cur = BezPath::new();
                    keep = pt.x > xw;
                }
                cur.push(*e);
            }
            if keep {
                p.extend(cur.elements().iter().copied());
            }
            p.bounding_box()
        };
        let (g, gu, gd) = (glyph2(&plain), glyph2(&sup), glyph2(&sub));
        assert!(
            gu.height() < g.height() * 0.8,
            "smaller: {} vs {}",
            gu.height(),
            g.height()
        );
        assert!(gu.y1 < g.y1 - 3.0, "raised: bottom {} vs {}", gu.y1, g.y1);
        assert!(gd.y1 > g.y1 + 1.0, "lowered: bottom {} vs {}", gd.y1, g.y1);
        let _ = (top(&plain), bottom(&plain));
    }

    #[test]
    fn a_script_does_not_make_the_text_narrower_than_its_smaller_size() {
        let t = "H2O";
        let plain = styled(t, |_| {});
        let sub = styled(t, |s| s.set_range(t, 1, 2, &Prop::Baseline(Baseline::Sub)));
        assert!(sub.width < plain.width, "{} vs {}", sub.width, plain.width);
        assert!(sub.width > plain.width * 0.7);
    }
}
