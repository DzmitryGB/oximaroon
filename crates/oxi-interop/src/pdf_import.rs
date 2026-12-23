//! PDF import through hayro.
//!
//! hayro parses the file and runs each page's content stream; this module implements its
//! `Device` trait so that what the page draws becomes document objects:
//!
//! * paths with solid, axial-gradient and radial-gradient fills and strokes (width, joins,
//!   caps, miter limit, dashes); even-odd fills become the equivalent non-zero outline;
//! * clipping, as clip outlines on groups (the same data an SVG clip path imports to);
//! * transforms: every object keeps the geometry it was drawn with and carries the page
//!   transform, so stroke widths and gradients stay exact;
//! * text, as text objects where the PDF says what the characters are (in the default font, at the
//!   size that keeps the line widths; lines that make a paragraph in one object), and otherwise as one outline object per run of glyphs (embedded
//!   and standard fonts, Type 3 fonts through their own drawing operations);
//! * raster images (and image masks painted in their colour) as image objects;
//! * transparency groups, by fading each shape inside (exact unless shapes overlap).
//!
//! What is not imported is reported, never dropped silently: soft masks, blend modes, tiling
//! patterns and mesh shadings.
//!
//! Each page becomes a page of the document: a group named "Page N", clipped to its crop box,
//! in pixels (96 per inch), placed on a document page of its own. A document with nothing in it
//! takes its page size from the PDF (the largest, if they differ) and ends up with exactly the
//! imported pages; otherwise the pages are added after the last one, at the document's size.

use std::collections::BTreeMap;

use hayro_interpret::font::{Glyph, GlyphRun};
use hayro_interpret::pattern::Pattern;
use hayro_interpret::shading::ShadingType;
use hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, FillRule, Image, ImageData,
    ImageDrawProps, InterpreterCache, InterpreterSettings, MaskType, Paint as PdfPaint, SoftMask,
};
use hayro_syntax::Pdf;
use oxi_doc::fillrule::even_odd_to_non_zero;
use oxi_doc::kurbo::{Affine, BezPath, Cap as KCap, Join as KJoin, Point, Rect, Shape};
use oxi_doc::{
    Cap, Command, Dash, DocError, Editor, GradientStop, ImageData as DocImage, Join, Kind, Node,
    ObjId, Page, Paint, Stroke, Style, SubTree,
};

use crate::pdf_text;
use crate::svg_import::ImportReport;

/// PDF points to document pixels.
const PX_PER_PT: f64 = 96.0 / 72.0;
/// Colour stops sampled from a shading's function.
const SHADING_STOPS: usize = 24;
/// Most pages one import will take.
pub const MAX_PAGES: usize = 500;
/// How many words the first pass over the pages reads to learn the fonts' letter widths.
const SURVEY_WORDS: usize = 1000;

/// Which pages to import, and how.
#[derive(Clone, Debug)]
pub struct PdfImportOptions {
    /// The pages to import, 0-based, in the order they are added (a page may be listed twice).
    /// Empty means the first.
    pub pages: Vec<usize>,
    /// Make text into text objects (in the default font, at the size that sets it as wide as the
    /// PDF's font did) where
    /// the PDF names the characters, with lines that sit like a paragraph (same font, size and
    /// colour, one left edge, right edge or centre, an even line spacing, each line full) joined
    /// into one wrapping text; anything else, and everything with this off, becomes outlines that
    /// match the page exactly.
    pub text: bool,
}

impl Default for PdfImportOptions {
    fn default() -> Self {
        Self {
            pages: Vec::new(),
            text: true,
        }
    }
}

#[derive(Debug)]
pub enum PdfImportError {
    /// Not a PDF, damaged beyond repair, or encrypted with a password we do not have.
    Parse(String),
    /// The document has no pages.
    NoPages,
    /// A requested page does not exist (1-based number, page count).
    NoSuchPage(usize, usize),
    /// Too many pages in one go.
    TooManyPages,
    /// The chosen pages draw nothing we can import.
    Empty,
    Doc(DocError),
}

impl std::fmt::Display for PdfImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PdfImportError::Parse(e) => write!(f, "Not a readable PDF: {e}"),
            PdfImportError::NoPages => write!(f, "The PDF has no pages"),
            PdfImportError::NoSuchPage(p, n) => write!(f, "The PDF has {n} pages, not {p}"),
            PdfImportError::TooManyPages => {
                write!(f, "At most {MAX_PAGES} pages can be imported at once")
            }
            PdfImportError::Empty => write!(f, "The chosen pages have nothing to import"),
            PdfImportError::Doc(e) => write!(f, "{e:?}"),
        }
    }
}

impl std::error::Error for PdfImportError {}

impl From<DocError> for PdfImportError {
    fn from(e: DocError) -> Self {
        PdfImportError::Doc(e)
    }
}

/// What a PDF contains, for choosing pages.
#[derive(Clone, Debug)]
pub struct PdfInfo {
    /// Page sizes in document pixels (width, height), in page order.
    pub pages: Vec<(f64, f64)>,
}

fn open(data: &[u8]) -> Result<Pdf, PdfImportError> {
    Pdf::new(data.to_vec()).map_err(|e| PdfImportError::Parse(e.to_string()))
}

/// Read the page count and sizes without importing anything.
pub fn pdf_info(data: &[u8]) -> Result<PdfInfo, PdfImportError> {
    let pdf = open(data)?;
    let pages: Vec<(f64, f64)> = pdf
        .pages()
        .iter()
        .map(|p| {
            let (w, h) = p.render_dimensions();
            (f64::from(w) * PX_PER_PT, f64::from(h) * PX_PER_PT)
        })
        .collect();
    if pages.is_empty() {
        return Err(PdfImportError::NoPages);
    }
    Ok(PdfInfo { pages })
}

/// A finished import.
#[derive(Debug)]
pub struct PdfImport {
    /// The group of each imported page, in order.
    pub pages: Vec<ObjId>,
    /// The index of the first document page the import made.
    pub first_page: usize,
    pub report: ImportReport,
    /// The area that needs repainting.
    pub dirty: Option<Rect>,
}

/// Import pages of `data` as pages of the document, their groups at the top of `parent`, as
/// one undo step.
pub fn import_pdf(
    ed: &mut Editor,
    parent: ObjId,
    data: &[u8],
    opts: &PdfImportOptions,
) -> Result<PdfImport, PdfImportError> {
    let pdf = open(data)?;
    let pages = pdf.pages();
    if pages.is_empty() {
        return Err(PdfImportError::NoPages);
    }
    let wanted: Vec<usize> = if opts.pages.is_empty() {
        vec![0]
    } else {
        opts.pages.clone()
    };
    if wanted.len() > MAX_PAGES {
        return Err(PdfImportError::TooManyPages);
    }
    if let Some(&bad) = wanted.iter().find(|&&p| p >= pages.len()) {
        return Err(PdfImportError::NoSuchPage(bad + 1, pages.len()));
    }

    // A document with nothing in it becomes the PDF; any other gets the pages after its last.
    let old = ed.doc.page();
    let blank = ed
        .doc
        .roots()
        .iter()
        .all(|r| ed.doc.node(*r).is_none_or(|n| n.kind.children().is_empty()));
    let sizes: Vec<(f64, f64)> = wanted
        .iter()
        .map(|&i| {
            let (w, h) = pages[i].render_dimensions();
            (f64::from(w) * PX_PER_PT, f64::from(h) * PX_PER_PT)
        })
        .collect();
    let n = wanted.len() as u32;
    let (layout, first_page) = if blank {
        let (w, h) = sizes
            .iter()
            .fold((0.0_f64, 0.0_f64), |(w, h), s| (w.max(s.0), h.max(s.1)));
        (
            Page {
                width: w,
                height: h,
                count: n,
                ..old
            },
            0,
        )
    } else {
        (
            Page {
                count: old.count + n,
                ..old
            },
            old.count as usize,
        )
    };

    // A first pass over the text, so that monospaced fonts are known from the first line: a
    // gap means several spaces there, and that is decided as the text is read.
    let cache = InterpreterCache::new();
    let mut survey = LetterSurvey::default();
    if opts.text {
        for (k, &index) in wanted.iter().enumerate() {
            if survey.words >= SURVEY_WORDS {
                break;
            }
            let page = &pages[index];
            let (w, h) = sizes[k];
            let initial = Affine::scale(PX_PER_PT) * to_affine(page.initial_transform(true));
            let bbox = Rect::new(0.0, 0.0, w, h);
            let mut ctx = Context::new(initial, bbox, &cache, pdf.xref(), quiet_settings());
            hayro_interpret::interpret_page(page, &mut ctx, &mut survey);
        }
    }

    let mut imp = Importer {
        ed,
        nodes: Vec::new(),
        stack: vec![0],
        opacity: vec![1.0],
        opened_at: vec![0],
        shapes: 0,
        groups: 0,
        notes: BTreeMap::new(),
        keep_text: opts.text,
        pending: None,
        lines: Vec::new(),
        letter_widths: survey.widths,
        fixes: Vec::new(),
    };

    let mut trees = Vec::new();
    let mut ids = Vec::new();
    for (k, &index) in wanted.iter().enumerate() {
        let page = &pages[index];
        let (w, h) = sizes[k];
        let initial = Affine::scale(PX_PER_PT) * to_affine(page.initial_transform(true));
        let bbox = Rect::new(0.0, 0.0, w, h);

        // One group per page, moved to its document page and cut to the PDF page's box.
        let at = layout.rect_of(first_page + k);
        let gid = imp.ed.doc.alloc_id();
        let mut g = Node::new(gid, Kind::Group { children: vec![] })
            .with_transform(Affine::translate((at.x0, at.y0)))
            .with_clip(bbox.to_path(0.1));
        g.name = Some(format!("Page {}", index + 1));
        let before = imp.shapes;
        imp.nodes = vec![g];
        imp.groups += 1;

        let mut ctx = Context::new(initial, bbox, &cache, pdf.xref(), quiet_settings());
        hayro_interpret::interpret_page(page, &mut ctx, &mut imp);
        imp.flush_text();
        imp.size_text();
        // Whatever the page left open (unbalanced content streams) is closed here.
        imp.stack.truncate(1);
        imp.opacity.truncate(1);
        imp.opened_at.truncate(1);

        if imp.shapes == before && wanted.len() > 1 {
            imp.note("page with nothing to import left empty");
        }
        ids.push(gid);
        trees.push(SubTree {
            nodes: std::mem::take(&mut imp.nodes),
        });
    }

    if imp.shapes == 0 {
        return Err(PdfImportError::Empty);
    }
    let report = imp.report();
    let count = ed
        .doc
        .node(parent)
        .ok_or(DocError::NoSuchNode(parent))?
        .kind
        .children()
        .len();
    let mut cmds = vec![Command::SetPage(layout)];
    cmds.extend(
        trees
            .into_iter()
            .enumerate()
            .map(|(k, subtree)| Command::Add {
                parent: Some(parent),
                index: count + k,
                subtree,
            }),
    );
    let dirty = ed.exec(Command::Batch(cmds))?;
    Ok(PdfImport {
        pages: ids,
        first_page,
        report,
        dirty: dirty.map(|d| d.union(ed.doc.page().span())),
    })
}

fn quiet_settings() -> InterpreterSettings {
    InterpreterSettings {
        warning_sink: std::sync::Arc::new(|_| {}),
        ..InterpreterSettings::default()
    }
}

/// Per font: how wide a narrow and a wide letter are, in thousandths of an em.
type LetterWidths = BTreeMap<String, (Option<f64>, Option<f64>)>;

/// Remember how wide `glyph` (the text `s`, `width` thousandths of an em) is, if it is one of
/// the narrow or wide letters that tell a monospaced font (see `is_monospaced`).
fn note_letter(widths: &mut LetterWidths, font: u128, s: &str, width: f64) {
    let mut it = s.chars();
    let (Some(c), None) = (it.next(), it.next()) else {
        return;
    };
    let slot = widths.entry(format!("{font:032x}")).or_default();
    if "il.,;:'!|I".contains(c) {
        slot.0.get_or_insert(width);
    } else if "mwMW@".contains(c) {
        slot.1.get_or_insert(width);
    }
}

/// The first pass: reads glyphs only, for the fonts' letter widths, until it has seen
/// [`SURVEY_WORDS`] words.
#[derive(Default)]
struct LetterSurvey {
    widths: LetterWidths,
    words: usize,
    /// The baseline of the last glyph and where it ended, to tell where a word starts.
    last: Option<(pdf_text::Baseline, Point)>,
    in_word: bool,
}

impl<'a> Device<'a> for LetterSurvey {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        use hayro_interpret::hayro_cmap::BfString;
        for g in run.glyphs() {
            if self.words >= SURVEY_WORDS {
                return;
            }
            let Glyph::Outline(o) = &**g else {
                continue;
            };
            let s = match o.as_unicode() {
                Some(BfString::Char(c)) => c.to_string(),
                Some(BfString::String(s)) => s,
                None => continue,
            };
            let advance = o.advance_width().map_or(0.5, |w| f64::from(w) / 1000.0);
            note_letter(
                &mut self.widths,
                o.identifier().font_key(),
                &s,
                advance * 1000.0,
            );
            // A word starts after a space, a gap or a new line.
            let to_page = props.transform * g.transform();
            let Some(b) = pdf_text::baseline_of(to_page) else {
                continue;
            };
            let origin = to_page * Point::ZERO;
            let apart = self.last.as_ref().is_none_or(|(prev, end)| {
                pdf_text::along(prev, *end, origin).abs() > 0.2 * prev.size
                    || pdf_text::across(prev, *end, origin).abs() > 0.5 * prev.size
            });
            let blank = s.trim().is_empty();
            if !blank && (apart || !self.in_word) {
                self.words += 1;
            }
            self.in_word = !blank;
            let end = origin + b.dir * (advance * b.size);
            self.last = Some((b, end));
        }
    }

    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'a>>,
        _: BlendMode,
        _: bool,
        _: bool,
    ) {
    }
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

/// hayro's own transform type to a kurbo one (they share the six coefficients).
fn to_affine(t: hayro_syntax::transform::Transform) -> Affine {
    Affine::new(t.as_coeffs())
}

struct Importer<'e> {
    ed: &'e mut Editor,
    /// Pre-order, root first; every node's `parent` is set, and children lists are filled
    /// in as they are created.
    nodes: Vec<Node>,
    /// Indices of the open groups, innermost last (clips and pages).
    stack: Vec<usize>,
    /// Fade factors of the open transparency groups, innermost last, and how many shapes had
    /// been imported when each opened.
    opacity: Vec<f32>,
    opened_at: Vec<usize>,
    shapes: usize,
    groups: usize,
    notes: BTreeMap<&'static str, usize>,
    /// Whether text becomes text objects (else always outlines).
    keep_text: bool,
    /// A line of text still being gathered.
    pending: Option<PendingText>,
    /// The lines finished since anything but text was last drawn; anything else drawn first sends
    /// them to the page, as paragraphs where they are.
    lines: Vec<PendingText>,
    /// Per font: how wide a narrow letter (i, l, ...) and a wide one (m, w, ...) were set, in
    /// thousandths of an em. A font that sets both alike is monospaced.
    letter_widths: LetterWidths,
    /// The texts of the page waiting for their size.
    fixes: Vec<TextFix>,
}

/// A line of text on its way to becoming a text object: runs that continue each other on one
/// baseline, in one font, size and colour, are joined.
struct PendingText {
    /// The group that holds it (an index into `Importer::nodes`).
    parent: usize,
    text: String,
    /// Which of the PDF's fonts it is set in (its name, weight and slant): only so that text in
    /// different fonts is not joined; the text itself is set in the default font.
    font: String,
    base: pdf_text::Baseline,
    /// The baseline's left end, and the right end of the last glyph, in page pixels.
    origin: Point,
    end: Point,
    style: Style,
    /// Set in a monospaced font, so imported in the monospace one (known when the page's text
    /// is put down, once enough of the font's letters have been seen).
    mono: bool,
    /// How much wider the line was on the page than the text says: gaps far wider than a space
    /// (the dots of a leader, a tab) were written as one space, so they say nothing about how
    /// the default font's size relates to the PDF's.
    slack: f64,
    /// The gaps written as a single space, to work `slack` out once it is known whether the
    /// font is monospaced (whose spaces are not slack).
    gaps: Vec<f64>,
}

/// A text object waiting for its size: once the page is read, the size at which the default font
/// sets each of the PDF's fonts as wide as it was is known, and the texts are sized with it.
struct TextFix {
    /// Its place in `Importer::nodes`.
    node: usize,
    font: String,
    /// The PDF's font size, where the baseline starts and its angle.
    size: f64,
    origin: Point,
    angle: f64,
    /// How wide the text was on the page and how wide the default font sets it at that size: for a
    /// paragraph, its lines that wrapped.
    target: f64,
    laid: f64,
    /// The distance between the lines of a paragraph.
    pitch: Option<f64>,
}

/// The most a single line's width may be corrected by spacing its letters, as a share of the
/// width it had on the page; a bigger gap means the default font is a poor stand-in, not that
/// the spacing needs a nudge.
const MAX_RESPACE: f64 = 0.15;

/// The style of a line of text: the default font (the monospace one for code) at the PDF's size.
fn line_style(p: &PendingText) -> oxi_text::TextStyle {
    oxi_text::TextStyle {
        size: p.base.size,
        line_height: 1.2,
        family: if p.mono {
            "monospace".into()
        } else {
            String::new()
        },
        ..oxi_text::TextStyle::default()
    }
}

/// How much to scale the font size so that text the default font sets `laid` wide comes out
/// `target` wide, as the PDF's was; this keeps the words where they were, and so the line breaks.
fn fit(target: f64, laid: f64) -> f64 {
    if target > 0.0 && laid > 0.0 {
        (target / laid).clamp(0.5, 1.5)
    } else {
        1.0
    }
}

/// How much of a gap written as a single space is more than a space is: nothing for the
/// stretched spaces of justified text, but the distance of a leader's dots or a tab is.
fn wide_gap(gap: f64, size: f64) -> f64 {
    if gap > 0.4 * size {
        gap - 0.3 * size
    } else {
        0.0
    }
}

/// How wide a line was on the page, as far as its text says.
fn width_on_page(p: &PendingText) -> f64 {
    pdf_text::along(&p.base, p.origin, p.end) - p.slack
}

/// Which of the runs sit side by side with a run in another font or size on one baseline: the
/// pieces of a line that changes font part-way. Neighbours in the drawing order are enough, as
/// the pieces of a line are drawn one after the other.
fn mixed_lines(lines: &[PendingText]) -> Vec<bool> {
    const WINDOW: usize = 8;
    let mut mixed = vec![false; lines.len()];
    for i in 0..lines.len() {
        for j in i + 1..(i + 1 + WINDOW).min(lines.len()) {
            let (a, b) = (&lines[i], &lines[j]);
            if a.parent != b.parent || (a.base.angle - b.base.angle).abs() > 0.01 {
                continue;
            }
            let same = a.font == b.font && (a.base.size / b.base.size - 1.0).abs() < 0.01;
            if same {
                continue;
            }
            let size = a.base.size.max(b.base.size);
            // On one baseline, give or take the raising of a superscript or a logo's letters.
            if pdf_text::across(&a.base, a.origin, b.origin).abs() > 0.5 * size {
                continue;
            }
            // Touching: one starts about where the other ends.
            let gap_ab = pdf_text::along(&a.base, a.end, b.origin);
            let gap_ba = pdf_text::along(&b.base, b.end, a.origin);
            let near = |g: f64| (-0.5 * size..size).contains(&g);
            if near(gap_ab) || near(gap_ba) {
                mixed[i] = true;
                mixed[j] = true;
            }
        }
    }
    mixed
}

/// How wide the first word of a line was on the page: its width in the default font, scaled by
/// how much longer the original line was than the default font's.
fn first_word_width(p: &PendingText) -> f64 {
    let style = line_style(p);
    let word = p.text.split(' ').next().unwrap_or("");
    let whole = oxi_text::layout(&p.text, &style, None).width;
    let target = width_on_page(p);
    let scale = if whole > 0.0 && target > 0.0 {
        target / whole
    } else {
        1.0
    };
    oxi_text::layout(word, &style, None).width * scale
}

impl Importer<'_> {
    fn note(&mut self, what: &'static str) {
        *self.notes.entry(what).or_insert(0) += 1;
    }

    fn report(&self) -> ImportReport {
        ImportReport {
            shapes: self.shapes,
            groups: self.groups,
            notes: self
                .notes
                .iter()
                .map(|(what, n)| {
                    if *n == 1 {
                        format!("1 time: {what}")
                    } else {
                        format!("{n} times: {what}")
                    }
                })
                .collect(),
        }
    }

    fn push(&mut self, parent: usize, mut node: Node) -> usize {
        let pid = self.nodes[parent].id;
        node.parent = Some(pid);
        let id = node.id;
        let idx = self.nodes.len();
        self.nodes.push(node);
        if let Kind::Group { children } = &mut self.nodes[parent].kind {
            children.push(id);
        }
        idx
    }

    fn fade(&self) -> f32 {
        self.opacity.iter().product()
    }

    fn top(&self) -> usize {
        *self.stack.last().unwrap_or(&0)
    }

    /// Check what a draw call asks for that we cannot do, and say so.
    fn check(&mut self, soft_mask: &Option<SoftMask<'_>>, blend: BlendMode) {
        if soft_mask.is_some() {
            self.note("soft mask ignored");
        }
        if blend != BlendMode::Normal {
            self.note("blend mode ignored (drawn normally)");
        }
    }

    /// A document paint for a PDF paint drawn on a node with transform `t`; `None` when the
    /// paint cannot be reproduced (it is then reported and the shape is not filled with it).
    fn paint(&mut self, p: &PdfPaint<'_>, t: Affine) -> Option<Paint> {
        let fade = self.fade();
        self.paint_faded(p, t, fade)
    }

    fn paint_faded(&mut self, p: &PdfPaint<'_>, t: Affine, fade: f32) -> Option<Paint> {
        match p {
            PdfPaint::Color(c) => Some(Paint::Solid(faded(c.to_rgba().to_rgba8(), fade))),
            PdfPaint::Pattern(pat) => match pat.as_ref() {
                Pattern::Shading(sp) => {
                    let ShadingType::RadialAxial {
                        coords,
                        domain,
                        function,
                        extend,
                        axial,
                    } = sp.shading.shading_type.as_ref()
                    else {
                        self.note("mesh or function shading skipped");
                        return None;
                    };
                    // The pattern matrix maps pattern space to the page; the gradient lives in
                    // the object's own space.
                    if t.determinant().abs() < 1e-12 {
                        return None;
                    }
                    let to_local = t.inverse() * sp.matrix;
                    let n = function.num_outputs().max(1);
                    let mut stops = Vec::with_capacity(SHADING_STOPS);
                    let mut comps = vec![0.0_f32; n];
                    for i in 0..SHADING_STOPS {
                        let f = i as f32 / (SHADING_STOPS - 1) as f32;
                        let tt = domain[0] + (domain[1] - domain[0]) * f;
                        comps.iter_mut().for_each(|c| *c = 0.0);
                        function.eval(&[tt], &mut comps)?;
                        let c = sp.shading.color_space.to_rgba(&comps, sp.opacity * fade);
                        stops.push(GradientStop {
                            offset: f,
                            color: c.to_rgba8(),
                        });
                    }
                    if !(extend[0] && extend[1]) {
                        self.note("shading that does not extend is drawn extended");
                    }
                    let pt = |x: f32, y: f32| Point::new(f64::from(x), f64::from(y));
                    Some(if *axial {
                        Paint::Linear {
                            p0: pt(coords[0], coords[1]),
                            p1: pt(coords[2], coords[3]),
                            transform: to_local,
                            stops,
                        }
                    } else {
                        if coords[2] > 1e-6 || (coords[0], coords[1]) != (coords[3], coords[4]) {
                            self.note(
                                "radial shading with an offset or inner circle drawn centred",
                            );
                        }
                        Paint::Radial {
                            center: pt(coords[3], coords[4]),
                            radius: f64::from(coords[5]),
                            transform: to_local,
                            stops,
                        }
                    })
                }
                Pattern::Tiling(_) => {
                    self.note("tiling pattern skipped");
                    None
                }
            },
        }
    }

    fn style<'a>(&mut self, props: &DrawProps<'a>, mode: &DrawMode, t: Affine) -> Option<Style> {
        let mut style = Style::default();
        let (fill, stroke) = match mode {
            DrawMode::Fill(_) => (true, None),
            DrawMode::Stroke(s) => (false, Some(s)),
            DrawMode::FillAndStroke(_, s) => (true, Some(s)),
            DrawMode::Invisible => return None,
        };
        let mask = props.soft_mask.as_ref().map(|m| self.mask_effect(m, t));
        let mut unmasked = false;
        let mut with_mask = |paint: Paint| match &mask {
            None => Some(paint),
            Some(m) => match m.as_ref().and_then(|m| masked(&paint, m)) {
                Some(p) => Some(p),
                None => {
                    unmasked = true;
                    Some(paint)
                }
            },
        };
        if fill {
            style.fill = self.paint(&props.paint, t).and_then(&mut with_mask);
        }
        if let Some(s) = stroke {
            if let Some(paint) = self.paint(&props.paint, t).and_then(&mut with_mask) {
                style.stroke = Some(Stroke {
                    paint,
                    width: f64::from(s.line_width),
                    join: match s.line_join {
                        KJoin::Bevel => Join::Bevel,
                        KJoin::Round => Join::Round,
                        KJoin::Miter => Join::Miter,
                    },
                    cap: match s.line_cap {
                        KCap::Butt => Cap::Butt,
                        KCap::Round => Cap::Round,
                        KCap::Square => Cap::Square,
                    },
                    miter_limit: f64::from(s.miter_limit),
                    dash: (s.dash_array.iter().any(|d| *d > 0.0)).then(|| Dash {
                        pattern: s.dash_array.iter().map(|d| f64::from(*d)).collect(),
                        offset: f64::from(s.dash_offset),
                    }),
                });
            }
        }
        if unmasked {
            self.note("soft mask ignored");
        }
        (style.fill.is_some() || style.stroke.is_some()).then_some(style)
    }

    /// What a soft mask does to a shape, if that is simple: a single flat colour or a single
    /// gradient (how design tools write gradients with transparency). `None` for anything else.
    fn mask_effect<'a>(&mut self, mask: &SoftMask<'a>, t: Affine) -> Option<MaskEffect> {
        let mut probe = MaskProbe::default();
        mask.interpret(&mut probe);
        if probe.complex || probe.paints.len() != 1 {
            return None;
        }
        let luminosity = mask.mask_type() == MaskType::Luminosity;
        let value = |c: [u8; 4]| -> u8 {
            let a = f32::from(c[3]) / 255.0;
            let v = if luminosity {
                (0.3 * f32::from(c[0]) + 0.59 * f32::from(c[1]) + 0.11 * f32::from(c[2])) / 255.0
            } else {
                1.0
            };
            (v * a * 255.0 + 0.5) as u8
        };
        let as_alpha = |stops: &[GradientStop]| -> Vec<GradientStop> {
            stops
                .iter()
                .map(|s| GradientStop {
                    offset: s.offset,
                    color: [255, 255, 255, value(s.color)],
                })
                .collect()
        };
        Some(match self.paint_faded(&probe.paints[0], t, 1.0)? {
            Paint::Solid(c) => MaskEffect::Uniform(f32::from(value(c)) / 255.0),
            Paint::Linear {
                p0,
                p1,
                transform,
                stops,
            } => MaskEffect::Gradient(Paint::Linear {
                p0,
                p1,
                transform,
                stops: as_alpha(&stops),
            }),
            Paint::Radial {
                center,
                radius,
                transform,
                stops,
            } => MaskEffect::Gradient(Paint::Radial {
                center,
                radius,
                transform,
                stops: as_alpha(&stops),
            }),
        })
    }

    fn add_path(&mut self, path: BezPath, t: Affine, style: Style, name: Option<&str>) {
        let id = self.ed.doc.alloc_id();
        let mut n = Node::new(id, Kind::Path(path))
            .with_transform(t)
            .with_style(style);
        n.name = name.map(str::to_string);
        let top = self.top();
        self.push(top, n);
        self.shapes += 1;
    }

    /// Text of this run as a text object (or part of the pending line). False if the run cannot
    /// be told as text, in which case nothing has been done and it must be drawn as outlines.
    fn text_run<'a>(
        &mut self,
        run: &GlyphRun<'_, 'a>,
        props: &DrawProps<'a>,
        mode: &DrawMode,
    ) -> bool {
        use hayro_interpret::hayro_cmap::BfString;
        if !self.keep_text || !matches!(mode, DrawMode::Fill(_)) || run.glyphs().is_empty() {
            return false;
        }
        let mut text = String::new();
        let mut placed: Vec<pdf_text::Placed> = Vec::new();
        let mut base: Option<pdf_text::Baseline> = None;
        // Which font program the glyphs come from: told apart even when the font has no name
        // (Type 1 fonts), so that bold, italic and roman text are not taken for one font.
        let mut font_key: Option<u128> = None;
        let mut run_gaps: Vec<f64> = Vec::new();
        for g in run.glyphs() {
            let Glyph::Outline(o) = &**g else {
                return false;
            };
            let Some(u) = o.as_unicode() else {
                return false;
            };
            let s = match u {
                BfString::Char(c) => c.to_string(),
                BfString::String(s) => s,
            };
            if s.is_empty() || !s.chars().all(pdf_text::is_plain) {
                return false;
            }
            let to_page = props.transform * g.transform();
            let Some(b) = pdf_text::baseline_of(to_page) else {
                return false;
            };
            let origin = to_page * Point::ZERO;
            match &base {
                None => base = Some(b),
                Some(first) => {
                    // Every glyph on one straight baseline, in one size and direction.
                    let o0 = placed[0].origin;
                    if (b.size / first.size - 1.0).abs() > 0.01
                        || (b.angle - first.angle).abs() > 0.01
                        || pdf_text::across(first, o0, origin).abs() > 0.15 * first.size
                    {
                        return false;
                    }
                }
            }
            if font_key.is_none() {
                font_key = Some(o.identifier().font_key());
            }
            // The advance is in thousandths of the em; without one the glyph counts as half an em.
            let advance = o.advance_width().map_or(0.5, |w| f64::from(w) / 1000.0);
            // Fonts that first appear after the first pass stopped are still learnt here.
            if let Some(key) = font_key {
                note_letter(&mut self.letter_widths, key, &s, advance * 1000.0);
            }
            // A gap the PDF made by moving the pen, with no space character, is a space.
            if let (Some(prev), Some(b)) = (placed.last(), base.as_ref()) {
                let gap = pdf_text::along(b, prev.origin, origin) - prev.advance * b.size;
                if gap > 0.2 * b.size {
                    let key = font_key.map_or_else(String::new, |k| format!("{k:032x}"));
                    let n = self.spaces_in(&key, gap, b.size);
                    text.push_str(&" ".repeat(n));
                    if n == 1 {
                        run_gaps.push(gap);
                    }
                }
            }
            text.push_str(&s);
            placed.push(pdf_text::Placed { origin, advance });
        }
        let (Some(base), Some(first), Some(last)) = (base, placed.first(), placed.last()) else {
            return false;
        };
        let end = last.origin + base.dir * (last.advance * base.size);
        // `None` only if there were no glyphs, which returned above.
        let font = font_key.map_or_else(String::new, |k| format!("{k:032x}"));
        self.check(&None, props.blend_mode);
        let Some(style) = self.style(props, mode, props.transform) else {
            return true;
        };
        let origin = first.origin;
        // The next run of the line: same font, size, angle and colour, starting about where
        // the last one ended.
        if let Some(p) = &self.pending {
            let same = p.parent == self.top()
                && p.font == font
                && p.style == style
                && (p.base.size / base.size - 1.0).abs() < 0.01
                && (p.base.angle - base.angle).abs() < 0.01
                && pdf_text::across(&p.base, p.origin, origin).abs() < 0.15 * base.size;
            let gap = pdf_text::along(&base, p.end, origin);
            if same && (-0.2 * base.size..4.0 * base.size).contains(&gap) {
                let mut gaps = run_gaps;
                if gap > 0.2 * base.size && !text.starts_with(' ') {
                    let n = self.spaces_in(&font, gap, base.size);
                    if let Some(p) = self.pending.as_mut() {
                        p.text.push_str(&" ".repeat(n));
                    }
                    if n == 1 {
                        gaps.push(gap);
                    }
                }
                let p = self.pending.as_mut().unwrap_or_else(|| unreachable!());
                p.gaps.append(&mut gaps);
                p.text.push_str(&text);
                p.end = end;
                return true;
            }
        }
        self.end_line();
        self.pending = Some(PendingText {
            parent: self.top(),
            text,
            font,
            base,
            origin,
            end,
            style,
            mono: false,
            slack: 0.0,
            gaps: run_gaps,
        });
        true
    }

    /// The line being gathered is done; it waits with the others for the next thing that is not
    /// text.
    fn end_line(&mut self) {
        if let Some(p) = self.pending.take() {
            self.lines.push(p);
        }
    }

    /// Put the text gathered so far on the page, in the order it was drawn: lines that make up a
    /// paragraph as one text object, the rest one object per line.
    fn flush_text(&mut self) {
        self.end_line();
        let mut lines = std::mem::take(&mut self.lines);
        for l in &mut lines {
            l.mono = self.is_monospaced(&l.font);
            l.slack = if l.mono {
                0.0
            } else {
                l.gaps.iter().map(|g| wide_gap(*g, l.base.size)).sum()
            };
        }
        let mixed = mixed_lines(&lines);
        let mut group: Vec<PendingText> = Vec::new();
        for (line, mixed) in lines.into_iter().zip(mixed) {
            // A line that changes font part-way (a word in code, an italic, a logo) is several
            // runs side by side; its pieces are not lines of a paragraph (a tail that starts
            // mid-line would be taken for a right-aligned line), so each stays where it was.
            if mixed {
                self.emit_paragraph(std::mem::take(&mut group));
                self.emit_paragraph(vec![line]);
                continue;
            }
            if !group.is_empty() && !self.continues(&group, &line) {
                self.emit_paragraph(std::mem::take(&mut group));
            }
            group.push(line);
        }
        self.emit_paragraph(group);
    }

    /// How many spaces a gap of `gap` pixels is: one in a proportional font, but in a monospaced
    /// one an indent is several, and counts towards the width the text must keep.
    fn spaces_in(&self, font: &str, gap: f64, size: f64) -> usize {
        match self.letter_widths.get(font) {
            Some((Some(narrow), Some(wide))) if (narrow - wide).abs() < 1.0 && *narrow > 0.0 => {
                ((gap / (narrow / 1000.0 * size)).round() as usize).clamp(1, 200)
            }
            _ => 1,
        }
    }

    /// Whether a font sets a narrow and a wide letter equally wide.
    fn is_monospaced(&self, font: &str) -> bool {
        matches!(self.letter_widths.get(font),
            Some((Some(narrow), Some(wide))) if (narrow - wide).abs() < 1.0)
    }

    /// Whether `next` is one more line of the paragraph `group`.
    fn continues(&self, group: &[PendingText], next: &PendingText) -> bool {
        let first = &group[0];
        // Code and other monospaced text breaks its lines where the author did, not where the
        // width runs out, so its lines are never one wrapping paragraph.
        if self.is_monospaced(&first.font) {
            return false;
        }
        if first.parent != next.parent
            || first.font != next.font
            || first.style != next.style
            || (first.base.size / next.base.size - 1.0).abs() > 0.01
            || (first.base.angle - next.base.angle).abs() > 0.01
        {
            return false;
        }
        let spans: Vec<pdf_text::Span> = group.iter().map(|p| (p.origin, p.end)).collect();
        pdf_text::continues(
            &first.base,
            &spans,
            (next.origin, next.end),
            first_word_width(next),
        )
    }

    /// One paragraph: its lines become one text object that wraps at the width of the widest of
    /// them (a single line is just a line).
    fn emit_paragraph(&mut self, mut group: Vec<PendingText>) {
        if group.len() <= 1 {
            if let Some(line) = group.pop() {
                self.emit_line(line);
            }
            return;
        }
        let base = group[0].base;
        let size = base.size;
        let spans: Vec<pdf_text::Span> = group.iter().map(|p| (p.origin, p.end)).collect();
        let align = pdf_text::align_of(&base, &spans).unwrap_or(oxi_text::Align::Start);
        let mut style = line_style(&group[0]);
        style.align = align;
        // The lines that wrapped (all but the last, which stops wherever the text ended) tell how
        // wide the default font sets this text, as they are the ones that decide where the words
        // break.
        let (mut target, mut laid) = (0.0, 0.0);
        for p in &group[..group.len() - 1] {
            target += width_on_page(p);
            laid += oxi_text::layout(&p.text, &style, None).width;
        }
        // The lines run together; a hyphen that ends a line and a lower-case start of the next
        // is a word broken in two.
        let mut text = String::new();
        for p in &group {
            let line = p.text.trim();
            if !text.is_empty() {
                let broken =
                    text.ends_with('-') && line.chars().next().is_some_and(char::is_lowercase);
                if !broken {
                    text.push(' ');
                }
            }
            text.push_str(line);
        }
        // Where the box is, along the first baseline: the lines' left ends, right ends or centres.
        let first = group[0].origin;
        let ends: Vec<(f64, f64)> = group
            .iter()
            .map(|p| {
                (
                    pdf_text::along(&base, first, p.origin),
                    pdf_text::along(&base, first, p.end),
                )
            })
            .collect();
        let widest = ends.iter().map(|e| e.1 - e.0).fold(0.0_f64, f64::max);
        // A little room, so that a line that comes out a hair wider in the default font does not
        // wrap, but not so much that a word of the next line moves up.
        let width = (widest * 1.005).max(size);
        let left = match align {
            oxi_text::Align::End => ends.iter().map(|e| e.1).fold(f64::MIN, f64::max) - width,
            oxi_text::Align::Center => {
                ends.iter().map(|e| (e.0 + e.1) / 2.0).sum::<f64>() / ends.len() as f64
                    - width / 2.0
            }
            _ => ends.iter().map(|e| e.0).fold(f64::MAX, f64::min),
        };
        let pitch = (1..group.len())
            .map(|i| pdf_text::across(&base, group[i - 1].origin, group[i].origin))
            .sum::<f64>()
            / (group.len() - 1) as f64;
        let origin = first + base.dir * left;
        let parent = group[0].parent;
        let font = group[0].font.clone();
        let paint = group.swap_remove(0).style;
        let id = self.ed.doc.alloc_id();
        let n = Node::new(
            id,
            Kind::Text {
                text,
                style,
                width: Some(width),
            },
        )
        .with_style(paint);
        let node = self.push(parent, n);
        self.shapes += 1;
        self.fixes.push(TextFix {
            node,
            font,
            size,
            origin,
            angle: base.angle,
            target,
            laid,
            pitch: Some(pitch),
        });
    }

    /// Give the texts of the page their size and place: the size at which the default font sets
    /// text in a PDF font as wide as it was (the same for every text in that font, so the sizes
    /// look alike and the words, and so the line breaks, stay about where they were).
    fn size_text(&mut self) {
        let fixes = std::mem::take(&mut self.fixes);
        let mut sums: BTreeMap<&str, (f64, f64)> = BTreeMap::new();
        for f in &fixes {
            let e = sums.entry(f.font.as_str()).or_default();
            e.0 += f.target;
            e.1 += f.laid;
        }
        for f in &fixes {
            let (target, laid) = sums.get(f.font.as_str()).copied().unwrap_or_default();
            let size = f.size * fit(target, laid);
            let node = &mut self.nodes[f.node];
            let Kind::Text { text, style, width } = &mut node.kind else {
                continue;
            };
            style.size = size;
            if let Some(pitch) = f.pitch {
                style.line_height = (pitch / size).clamp(0.9, 2.0);
            }
            // The size is the one that suits the font as a whole; a single line is set a little
            // wider or narrower than the PDF's (a justified line has stretched spaces, say), so
            // its letters are spaced to take just the room the line took on the page.
            if width.is_none() && f.target > 0.0 {
                style.letter_spacing = 0.0;
                let laid = oxi_text::layout(text, style, None).width;
                let off = f.target - laid;
                if laid > 0.0 && off.abs() <= MAX_RESPACE * f.target {
                    style.letter_spacing = off / text.chars().count().max(1) as f64;
                }
            }
            let made = oxi_text::layout(text, style, *width);
            // A text's origin is the top-left of its first line, so the baseline is `ascent` lower.
            let ascent = if made.baseline > 0.0 {
                made.baseline
            } else {
                0.8 * size
            };
            node.transform = Affine::translate(f.origin.to_vec2())
                * Affine::rotate(f.angle)
                * Affine::translate((0.0, -ascent));
        }
    }

    fn emit_line(&mut self, p: PendingText) {
        let style = line_style(&p);
        let target = width_on_page(&p);
        let laid = oxi_text::layout(&p.text, &style, None).width;
        let id = self.ed.doc.alloc_id();
        let n = Node::new(
            id,
            Kind::Text {
                text: p.text,
                style,
                width: None,
            },
        )
        .with_style(p.style);
        let node = self.push(p.parent, n);
        self.shapes += 1;
        self.fixes.push(TextFix {
            node,
            font: p.font,
            size: p.base.size,
            origin: p.origin,
            angle: p.base.angle,
            target,
            laid,
            pitch: None,
        });
    }

    fn glyph_run<'a>(&mut self, run: &GlyphRun<'_, 'a>, props: &DrawProps<'a>, mode: &DrawMode) {
        if self.text_run(run, props, mode) {
            return;
        }
        self.flush_text();
        let mut combined = BezPath::new();
        for g in run.glyphs() {
            match &**g {
                Glyph::Outline(o) => {
                    let outline = o.outline();
                    if !outline.elements().is_empty() {
                        combined.extend((g.transform() * outline).elements().iter().copied());
                    }
                }
                Glyph::Type3(t3) => {
                    t3.interpret(self, props.transform, g.transform(), &props.paint);
                }
            }
        }
        if combined.elements().is_empty() {
            return;
        }
        self.check(&None, props.blend_mode);
        if let Some(style) = self.style(props, mode, props.transform) {
            self.add_path(combined, props.transform, style, Some("Text"));
        }
    }

    /// Straight-alpha RGBA pixels of an image, with the current fade applied.
    fn rgba_of(&self, image: &hayro_interpret::RasterImage<'_>) -> Option<(u32, u32, Vec<u8>)> {
        let fade = self.fade();
        let mut out = None;
        image.with_rgba(
            |data, alpha| {
                let (w, h) = (data.width() as usize, data.height() as usize);
                let mut rgba = Vec::with_capacity(w * h * 4);
                match &data {
                    ImageData::Rgb(d) => {
                        for px in d.data.as_chunks::<3>().0 {
                            rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
                        }
                    }
                    ImageData::Luma(d) => {
                        for &g in &d.data {
                            rgba.extend_from_slice(&[g, g, g, 255]);
                        }
                    }
                }
                if rgba.len() != w * h * 4 {
                    return;
                }
                if let Some(a) = alpha {
                    // The alpha channel can have its own resolution; sample it to ours.
                    let (aw, ah) = (a.width as usize, a.height as usize);
                    if aw > 0 && ah > 0 && a.data.len() >= aw * ah {
                        for y in 0..h {
                            for x in 0..w {
                                let v = a.data[(y * ah / h) * aw + x * aw / w];
                                rgba[(y * w + x) * 4 + 3] = v;
                            }
                        }
                    }
                }
                if fade < 1.0 {
                    for px in rgba.as_chunks_mut::<4>().0 {
                        px[3] = (f32::from(px[3]) * fade + 0.5) as u8;
                    }
                }
                out = Some((w as u32, h as u32, rgba));
            },
            None,
        );
        out
    }
}

/// What a soft mask does to the shape it covers.
enum MaskEffect {
    /// The same factor everywhere.
    Uniform(f32),
    /// A gradient whose stops' alpha is the factor along it.
    Gradient(Paint),
}

/// Records what a soft mask's group paints, to see whether it is simple enough to fold.
#[derive(Default)]
struct MaskProbe<'a> {
    paints: Vec<PdfPaint<'a>>,
    /// Text or images: more than a colour or gradient.
    complex: bool,
}

impl<'a> Device<'a> for MaskProbe<'a> {
    fn draw_path(&mut self, _: &BezPath, props: DrawProps<'a>, mode: &DrawMode) {
        if !matches!(mode, DrawMode::Invisible) {
            self.paints.push(props.paint);
        }
    }
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'a>>,
        _: BlendMode,
        _: bool,
        _: bool,
    ) {
    }
    fn draw_glyph_run(&mut self, _: &GlyphRun<'_, 'a>, _: DrawProps<'a>, _: &DrawMode) {
        self.complex = true;
    }
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {
        self.complex = true;
    }
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

fn close(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() < 1e-3 && (a.y - b.y).abs() < 1e-3
}

fn same_map(a: &Affine, b: &Affine) -> bool {
    a.as_coeffs()
        .iter()
        .zip(b.as_coeffs())
        .all(|(x, y)| (x - y).abs() < 1e-3)
}

/// `paint` with the mask's factor applied to its alpha; `None` if the two gradients do not line
/// up (different geometry), in which case the mask cannot be folded in.
fn masked(paint: &Paint, mask: &MaskEffect) -> Option<Paint> {
    let scale = |c: [u8; 4], f: f32| [c[0], c[1], c[2], (f32::from(c[3]) * f + 0.5) as u8];
    let with_stops = |p: &Paint, f: &dyn Fn(usize, [u8; 4]) -> [u8; 4]| -> Paint {
        let map = |stops: &[GradientStop]| -> Vec<GradientStop> {
            stops
                .iter()
                .enumerate()
                .map(|(i, s)| GradientStop {
                    offset: s.offset,
                    color: f(i, s.color),
                })
                .collect()
        };
        match p {
            Paint::Solid(c) => Paint::Solid(f(0, *c)),
            Paint::Linear {
                p0,
                p1,
                transform,
                stops,
            } => Paint::Linear {
                p0: *p0,
                p1: *p1,
                transform: *transform,
                stops: map(stops),
            },
            Paint::Radial {
                center,
                radius,
                transform,
                stops,
            } => Paint::Radial {
                center: *center,
                radius: *radius,
                transform: *transform,
                stops: map(stops),
            },
        }
    };
    match (paint, mask) {
        (_, MaskEffect::Uniform(u)) => Some(with_stops(paint, &|_, c| scale(c, *u))),
        (Paint::Solid(c), MaskEffect::Gradient(g)) => {
            // A flat colour under a gradient mask is a gradient of that colour's alpha.
            Some(with_stops(g, &|_, m| scale(*c, f32::from(m[3]) / 255.0)))
        }
        (
            Paint::Linear {
                p0,
                p1,
                transform,
                stops,
            },
            MaskEffect::Gradient(Paint::Linear {
                p0: q0,
                p1: q1,
                transform: qt,
                stops: ms,
            }),
        ) if close(*p0, *q0)
            && close(*p1, *q1)
            && same_map(transform, qt)
            && stops.len() == ms.len() =>
        {
            Some(with_stops(paint, &|i, c| {
                scale(c, f32::from(ms[i].color[3]) / 255.0)
            }))
        }
        (
            Paint::Radial {
                center,
                radius,
                transform,
                stops,
            },
            MaskEffect::Gradient(Paint::Radial {
                center: qc,
                radius: qr,
                transform: qt,
                stops: ms,
            }),
        ) if close(*center, *qc)
            && (radius - qr).abs() < 1e-3
            && same_map(transform, qt)
            && stops.len() == ms.len() =>
        {
            Some(with_stops(paint, &|i, c| {
                scale(c, f32::from(ms[i].color[3]) / 255.0)
            }))
        }
        _ => None,
    }
}

/// `color` with its alpha scaled by `fade`.
fn faded(mut color: [u8; 4], fade: f32) -> [u8; 4] {
    if fade < 1.0 {
        color[3] = (f32::from(color[3]) * fade + 0.5) as u8;
    }
    color
}

impl<'a> Device<'a> for Importer<'_> {
    fn draw_path(&mut self, path: &BezPath, props: DrawProps<'a>, mode: &DrawMode) {
        self.flush_text();
        if path.elements().is_empty() {
            return;
        }
        self.check(&None, props.blend_mode);
        let Some(style) = self.style(&props, mode, props.transform) else {
            return;
        };
        let local = match mode {
            DrawMode::Fill(FillRule::EvenOdd) | DrawMode::FillAndStroke(FillRule::EvenOdd, _) => {
                even_odd_to_non_zero(path).path
            }
            _ => path.clone(),
        };
        self.add_path(local, props.transform, style, None);
    }

    fn push_clip_path(&mut self, clip: &ClipPath) {
        self.flush_text();
        // The clip is in page space; the group that holds it sits at the page's origin, so
        // it is also the group's local space.
        let outline = if clip.fill == FillRule::EvenOdd {
            even_odd_to_non_zero(&clip.path).path
        } else {
            clip.path.clone()
        };
        let id = self.ed.doc.alloc_id();
        let n = Node::new(id, Kind::Group { children: vec![] }).with_clip(outline);
        let top = self.top();
        let idx = self.push(top, n);
        self.stack.push(idx);
        self.groups += 1;
    }

    fn pop_clip(&mut self) {
        self.flush_text();
        if self.stack.len() <= 1 {
            // Never close the page group; the stream is unbalanced.
            return;
        }
        let idx = self.stack.pop().unwrap_or(0);
        // A clip that ended up holding nothing is dropped, keeping the tree free of noise.
        // It is the last node created, because its children would have come after it.
        let empty =
            matches!(&self.nodes[idx].kind, Kind::Group { children } if children.is_empty());
        if empty && idx == self.nodes.len() - 1 {
            let id = self.nodes[idx].id;
            self.nodes.pop();
            let parent = self.top();
            if let Kind::Group { children } = &mut self.nodes[parent].kind {
                children.retain(|c| *c != id);
            }
            self.groups -= 1;
        }
    }

    fn push_transparency_group(
        &mut self,
        opacity: f32,
        mask: Option<SoftMask<'a>>,
        blend: BlendMode,
        _isolated: bool,
        _knockout: bool,
    ) {
        self.flush_text();
        self.check(&mask, blend);
        self.opacity.push(opacity.clamp(0.0, 1.0));
        self.opened_at.push(self.shapes);
    }

    fn pop_transparency_group(&mut self) {
        self.flush_text();
        if self.opacity.len() > 1 {
            let faded = self.opacity.pop().unwrap_or(1.0) < 1.0;
            let from = self.opened_at.pop().unwrap_or(0);
            // One shape faded alone is exact; several may overlap.
            if faded && self.shapes > from + 1 {
                self.note(
                    "group opacity applied to each shape separately (differs where shapes overlap)",
                );
            }
        }
    }

    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, mode: &DrawMode) {
        self.glyph_run(run, &props, mode);
    }

    fn draw_image(&mut self, image: Image<'a, '_>, props: ImageDrawProps<'a>) {
        self.flush_text();
        self.check(&props.soft_mask, props.blend_mode);
        let decoded = match &image {
            Image::Raster(r) => self.rgba_of(r),
            Image::Stencil(s) => {
                // An image mask: the current fill colour, shaped by the mask.
                let fade = self.fade();
                let mut out = None;
                s.with_stencil(
                    |mask, paint| {
                        let colour = match paint {
                            PdfPaint::Color(c) => faded(c.to_rgba().to_rgba8(), fade),
                            PdfPaint::Pattern(_) => [0, 0, 0, (255.0 * fade) as u8],
                        };
                        let mut rgba = Vec::with_capacity(mask.data.len() * 4);
                        for &m in &mask.data {
                            let a = (u16::from(m) * u16::from(colour[3]) / 255) as u8;
                            rgba.extend_from_slice(&[colour[0], colour[1], colour[2], a]);
                        }
                        out = Some((mask.width, mask.height, rgba));
                    },
                    None,
                );
                out
            }
        };
        let Some((w, h, rgba)) = decoded else {
            self.note("image that could not be decoded skipped");
            return;
        };
        let Ok(data) = DocImage::from_rgba(w, h, &rgba) else {
            self.note("image that is too large skipped");
            return;
        };
        // hayro's image transform already maps image pixels (first row at the top, y down)
        // to the page, which is exactly the space of an image object.
        let id = self.ed.doc.alloc_id();
        let n = Node::new(
            id,
            Kind::Image {
                w: f64::from(w),
                h: f64::from(h),
                image: data,
            },
        )
        .with_transform(props.transform);
        let top = self.top();
        self.push(top, n);
        self.shapes += 1;
    }
}
