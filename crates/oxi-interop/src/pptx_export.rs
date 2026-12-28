//! `.pptx` export: the document as a real, editable OOXML package, one slide per page.
//!
//! This writes a complete, self-contained presentation (its own minimal theme, slide master
//! and slide layout), not a copy of any template the document's layouts were imported from —
//! the result opens and edits like any other PowerPoint file, with live vector shapes and
//! text, not a picture of the page.
//!
//! What each [`oxi_doc::Kind`] becomes:
//!
//! * `Rect`, `Ellipse` and `Path` keep their exact outline (including any rotation, skew or
//!   non-uniform scale) by baking the shape's full transform into a custom geometry
//!   (`<a:custGeom>`); fills and strokes carry over (solid and gradient paints, dashes, caps,
//!   joins);
//! * `Group` and `Layer` become `<p:grpSp>`, wrapping their children;
//! * `Text` becomes a real text box (`<p:txBody>`) with one paragraph per line and one run per
//!   stretch of formatting (font, size, weight, italic, underline, strikethrough, colour);
//! * `Image` becomes a picture (`<p:pic>`) with the bitmap embedded in the package.
//!
//! What is not reproduced, reported through [`ExportReport::notes`] rather than dropped
//! silently: a shape's own rotation/skew (baked into its outline instead, so it still looks
//! right, but PowerPoint will not show it as a native rotation), text and pictures placed with
//! anything beyond a plain move/scale (same reason), gradient transparency (approximated as
//! one flat value), arbitrary clip paths (no DrawingML equivalent; dropped).

use std::fmt::{self, Write as _};
use std::io::{Cursor, Write as _};

use oxi_doc::kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape};
use oxi_doc::{
    resolve_transparency, Document, GradientStop, Kind, Node, ObjId, Paint, Style, Template,
};
use oxi_render::Alpha;
use oxi_text::runs::{Baseline, RunStyle};
use oxi_text::TextStyle;
use zip::write::{SimpleFileOptions, ZipWriter};
use zip::CompressionMethod;

/// OOXML lengths are in EMU (914,400 per inch); the document works in pixels (96 per inch).
fn emu(px: f64) -> i64 {
    (px * 9525.0).round() as i64
}

#[derive(Debug)]
pub enum PptxExportError {
    /// There is nothing visible to export.
    Empty,
    Write(String),
}

impl fmt::Display for PptxExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PptxExportError::Empty => write!(f, "There is nothing visible to export"),
            PptxExportError::Write(e) => write!(f, "Could not create the PPTX: {e}"),
        }
    }
}

impl std::error::Error for PptxExportError {}

/// What was exported and what was not reproduced exactly.
#[derive(Clone, Debug, Default)]
pub struct ExportReport {
    pub slides: usize,
    pub notes: Vec<String>,
}

/// One slide: its shape XML and the images it embeds (name is just a per-slide index
/// placeholder; the real, package-unique file name is decided when writing the zip).
type Slide = (String, Vec<(String, Vec<u8>)>);

fn note(notes: &mut Vec<String>, msg: &str) {
    if !notes.iter().any(|n| n == msg) {
        notes.push(msg.to_string());
    }
}

/// Export every page of `doc` as a slide.
pub fn export_pptx(doc: &Document) -> Result<(Vec<u8>, ExportReport), PptxExportError> {
    let page = doc.page();
    let items_by_page = doc.page_items();
    let mut report = ExportReport::default();
    let mut slides: Vec<Slide> = Vec::new();
    // The template the document's slides came from, if it has any layouts to write back.
    let template = doc.template().filter(|t| !t.layouts.is_empty());
    let mut slide_layouts: Vec<Option<String>> = Vec::new();
    for i in 0..page.count as usize {
        let area = page.rect_of(i);
        let items = items_by_page.get(i).cloned().unwrap_or_default();
        // The layout this slide was imported with (found through any object on it), else the
        // template's first.
        slide_layouts.push(template.map(|t| {
            items
                .iter()
                .find_map(|id| t.layout_of(*id))
                .filter(|p| t.layouts.iter().any(|l| l == p))
                .unwrap_or(&t.layouts[0])
                .to_string()
        }));
        let mut media = Vec::new();
        let mut next_id = 2u32;
        let mut body = String::new();
        for id in items {
            if let Some((xml, _)) = walk(
                doc,
                id,
                Point::new(area.x0, area.y0),
                &mut next_id,
                &mut media,
                &mut report.notes,
            ) {
                body.push_str(&xml);
            }
        }
        // The page-number token (`‹#›`, as PowerPoint shows it, or a typed `<#>`) becomes this
        // slide's number; the document itself keeps the token.
        let number = (i + 1).to_string();
        let body = body
            .replace("\u{2039}#\u{203a}", &number)
            .replace("&lt;#&gt;", &number);
        slides.push((body, media));
    }
    if slides.iter().all(|(body, _)| body.is_empty()) {
        return Err(PptxExportError::Empty);
    }
    report.slides = slides.len();
    let w_emu = emu(page.width).max(1);
    let h_emu = emu(page.height).max(1);
    let bytes = write_package(&slides, &slide_layouts, template, w_emu, h_emu)
        .map_err(PptxExportError::Write)?;
    Ok((bytes, report))
}

/// One node, recursively: its XML (a `<p:sp>`, `<p:pic>` or `<p:grpSp>`) and its bounding box
/// in the slide's own space (pixels, top-left at the page's origin), or `None` if it is
/// invisible or has nothing visible in it.
fn walk(
    doc: &Document,
    id: ObjId,
    origin: Point,
    next_id: &mut u32,
    media: &mut Vec<(String, Vec<u8>)>,
    notes: &mut Vec<String>,
) -> Option<(String, Rect)> {
    let n = doc.node(id)?;
    if !n.visible {
        return None;
    }
    match &n.kind {
        Kind::Group { children }
            if doc
                .template()
                .is_some_and(|t| !t.layouts.is_empty() && t.layout_of(id).is_some()) =>
        {
            // The imported template group: the slide's layout draws its shapes, so only the
            // footer, date and slide-number text, which a slide has to carry itself, is
            // written (as plain text boxes, outside any group).
            let mut xml = String::new();
            let mut bbox: Option<Rect> = None;
            for &c in children {
                let is_footer = doc.node(c).is_some_and(|k| {
                    matches!(k.kind, Kind::Text { .. })
                        && k.name
                            .as_deref()
                            .is_some_and(|nm| nm.ends_with(crate::pptx_import::FOOTER_TEXT_MARK))
                });
                if !is_footer {
                    continue;
                }
                if let Some((x, b)) = walk(doc, c, origin, next_id, media, notes) {
                    xml.push_str(&x);
                    bbox = Some(bbox.map_or(b, |a| a.union(b)));
                }
            }
            Some((xml, bbox?))
        }
        Kind::Layer { children } | Kind::Group { children } => {
            let mut inner = String::new();
            let mut bbox: Option<Rect> = None;
            for &c in children {
                if let Some((xml, b)) = walk(doc, c, origin, next_id, media, notes) {
                    inner.push_str(&xml);
                    bbox = Some(bbox.map_or(b, |a| a.union(b)));
                }
            }
            let bbox = bbox?;
            let sid = *next_id;
            *next_id += 1;
            Some((group_xml(sid, n.name.as_deref(), bbox, &inner), bbox))
        }
        _ => leaf(doc, id, n, origin, next_id, media, notes),
    }
}

fn leaf(
    doc: &Document,
    id: ObjId,
    n: &Node,
    origin: Point,
    next_id: &mut u32,
    media: &mut Vec<(String, Vec<u8>)>,
    notes: &mut Vec<String>,
) -> Option<(String, Rect)> {
    let t = Affine::translate((-origin.x, -origin.y)) * doc.world_transform(id)?;
    match &n.kind {
        Kind::Image { image, .. } => {
            let local = n.kind.local_bounds()?;
            let bbox = (t * local.to_path(0.1)).bounding_box();
            if n.style.shadow.is_some() {
                note(notes, "a shadow on a picture or text was left out");
            }
            if !is_rigid(t) {
                note(
                    notes,
                    "a rotated or skewed picture was placed upright (rotation is not reproduced)",
                );
            }
            if bbox.width() < 1.0 / 9525.0 || bbox.height() < 1.0 / 9525.0 {
                return None;
            }
            let idx = media.len() + 1;
            let name = format!("image{idx}.png");
            media.push((name, image.png_bytes().to_vec()));
            let sid = *next_id;
            *next_id += 1;
            Some((picture_xml(sid, n.name.as_deref(), bbox, idx as u32), bbox))
        }
        Kind::Text { text, style, .. } => {
            if style.along.is_some() {
                note(
                    notes,
                    "text on a path was written as a straight text box (PowerPoint has no text on arbitrary paths; use Convert to Path first to keep the look)",
                );
            }
            let local = n.kind.local_bounds()?;
            let bbox = (t * local.to_path(0.1)).bounding_box();
            if n.style.shadow.is_some() {
                note(notes, "a shadow on a picture or text was left out");
            }
            if !is_rigid(t) {
                note(
                    notes,
                    "a rotated or skewed text box was placed upright (rotation is not reproduced)",
                );
            }
            if bbox.width() < 1.0 / 9525.0 || bbox.height() < 1.0 / 9525.0 {
                return None;
            }
            let fill = n.style.fill.as_ref().and_then(Paint::primary_color);
            let sid = *next_id;
            *next_id += 1;
            // A placeholder box is written as a real placeholder when the slide has a template
            // layout to inherit from.
            let ph = n
                .placeholder
                .as_ref()
                .filter(|_| doc.template().is_some_and(|t| !t.layouts.is_empty()));
            Some((
                text_xml(sid, n.name.as_deref(), bbox, text, style, fill, ph),
                bbox,
            ))
        }
        _ => {
            let local = n.kind.local_path()?;
            let path = t * local;
            let bbox = path.bounding_box();
            if bbox.width() < 1.0 / 9525.0 && bbox.height() < 1.0 / 9525.0 {
                return None;
            }
            if n.style.transparency.mode() != oxi_doc::TransparencyMode::None
                && !matches!(n.style.transparency.mode(), oxi_doc::TransparencyMode::Flat)
            {
                note(
                    notes,
                    "a gradient transparency was approximated as one flat value",
                );
            }
            if n.clip.is_some() {
                note(notes, "a clip outline was not reproduced");
            }
            let sid = *next_id;
            *next_id += 1;
            Some((
                shape_xml(sid, n.name.as_deref(), bbox, &path, &n.style),
                bbox,
            ))
        }
    }
}

/// True if `t` has no shear: it maps a square to a rectangle, not a parallelogram (a plain
/// move, scale, flip or rotation by a multiple of 90 degrees).
fn is_rigid(t: Affine) -> bool {
    let c = t.as_coeffs();
    let (a, b, cc, d) = (c[0], c[1], c[2], c[3]);
    (a.abs() < 1e-6 && d.abs() < 1e-6) || (b.abs() < 1e-6 && cc.abs() < 1e-6)
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn xfrm(bbox: Rect) -> String {
    format!(
        "<a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm>",
        emu(bbox.x0),
        emu(bbox.y0),
        emu(bbox.width()).max(1),
        emu(bbox.height()).max(1)
    )
}

fn group_xml(id: u32, name: Option<&str>, bbox: Rect, children: &str) -> String {
    let (x, y) = (emu(bbox.x0), emu(bbox.y0));
    let (cx, cy) = (emu(bbox.width()).max(1), emu(bbox.height()).max(1));
    // Child space equals slide space, so the group's children keep their own coordinates.
    // The element order (off, ext, chOff, chExt) is schema-strict: PowerPoint rejects the
    // file otherwise, though LibreOffice does not.
    let off_ext = format!(
        "<a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/>\
         <a:chOff x=\"{x}\" y=\"{y}\"/><a:chExt cx=\"{cx}\" cy=\"{cy}\"/>"
    );
    format!(
        "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"{id}\" name=\"{}\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>\
         <p:grpSpPr><a:xfrm>{off_ext}</a:xfrm></p:grpSpPr>{children}</p:grpSp>",
        esc(name.unwrap_or("Group"))
    )
}

fn picture_xml(id: u32, name: Option<&str>, bbox: Rect, media_index: u32) -> String {
    format!(
        "<p:pic><p:nvPicPr><p:cNvPr id=\"{id}\" name=\"{}\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>\
         <p:blipFill><a:blip r:embed=\"rIdImg{media_index}\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill>\
         <p:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>",
        esc(name.unwrap_or("Picture")),
        xfrm(bbox)
    )
}

fn shape_xml(id: u32, name: Option<&str>, bbox: Rect, path: &BezPath, style: &Style) -> String {
    let mut pts = String::new();
    for el in path.elements() {
        let rel = |p: Point| (emu(p.x - bbox.x0), emu(p.y - bbox.y0));
        match *el {
            PathEl::MoveTo(p) => {
                let (x, y) = rel(p);
                let _ = write!(pts, "<a:moveTo><a:pt x=\"{x}\" y=\"{y}\"/></a:moveTo>");
            }
            PathEl::LineTo(p) => {
                let (x, y) = rel(p);
                let _ = write!(pts, "<a:lnTo><a:pt x=\"{x}\" y=\"{y}\"/></a:lnTo>");
            }
            PathEl::QuadTo(c, p) => {
                let (cx, cy) = rel(c);
                let (x, y) = rel(p);
                let _ = write!(
                    pts,
                    "<a:quadBezTo><a:pt x=\"{cx}\" y=\"{cy}\"/><a:pt x=\"{x}\" y=\"{y}\"/></a:quadBezTo>"
                );
            }
            PathEl::CurveTo(c1, c2, p) => {
                let (x1, y1) = rel(c1);
                let (x2, y2) = rel(c2);
                let (x, y) = rel(p);
                let _ = write!(
                    pts,
                    "<a:cubicBezTo><a:pt x=\"{x1}\" y=\"{y1}\"/><a:pt x=\"{x2}\" y=\"{y2}\"/><a:pt x=\"{x}\" y=\"{y}\"/></a:cubicBezTo>"
                );
            }
            PathEl::ClosePath => pts.push_str("<a:close/>"),
        }
    }
    let w = emu(bbox.width()).max(1);
    let h = emu(bbox.height()).max(1);
    let geom = format!(
        "<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l=\"0\" t=\"0\" r=\"0\" b=\"0\"/>\
         <a:pathLst><a:path w=\"{w}\" h=\"{h}\">{pts}</a:path></a:pathLst></a:custGeom>"
    );
    let alpha = resolve_transparency(style.transparency, path.control_box());
    let fill = style
        .fill
        .as_ref()
        .map(|p| fill_xml(p, alpha_of(&alpha)))
        .unwrap_or_else(|| "<a:noFill/>".to_string());
    let ln = style
        .stroke
        .as_ref()
        .map(|s| {
            let cap = match s.cap {
                oxi_doc::Cap::Butt => "flat",
                oxi_doc::Cap::Round => "rnd",
                oxi_doc::Cap::Square => "sq",
            };
            let join = match s.join {
                oxi_doc::Join::Miter => format!(
                    "<a:miter lim=\"{}\"/>",
                    (s.miter_limit * 1000.0).round() as i64
                ),
                oxi_doc::Join::Round => "<a:round/>".to_string(),
                oxi_doc::Join::Bevel => "<a:bevel/>".to_string(),
            };
            let dash = if s.dash.is_some() {
                "<a:prstDash val=\"dash\"/>"
            } else {
                "<a:prstDash val=\"solid\"/>"
            };
            format!(
                "<a:ln w=\"{}\" cap=\"{cap}\">{}{dash}{join}</a:ln>",
                emu(s.width).max(1),
                fill_xml(&s.paint, alpha_of(&alpha))
            )
        })
        .unwrap_or_default();
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{}\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>\
         <p:spPr>{}{geom}{fill}{ln}{}</p:spPr>\
         <p:txBody><a:bodyPr/><a:lstStyle/><a:p/></p:txBody></p:sp>",
        esc(name.unwrap_or("Shape")),
        xfrm(bbox),
        shadow_xml(style)
    )
}

/// The shape's shadow as PowerPoint's outer shadow: the offset as a distance and a direction
/// (angles in 60000ths of a degree, from the right, clockwise), and the blur radius.
fn shadow_xml(style: &Style) -> String {
    let Some(sh) = style.shadow else {
        return String::new();
    };
    let dist = emu(sh.dx.hypot(sh.dy)).max(0);
    let dir = (sh.dy.atan2(sh.dx).to_degrees().rem_euclid(360.0) * 60000.0).round() as i64;
    format!(
        "<a:effectLst><a:outerShdw blurRad=\"{}\" dist=\"{dist}\" dir=\"{dir}\" algn=\"ctr\" \
         rotWithShape=\"0\">{}</a:outerShdw></a:effectLst>",
        emu(sh.blur.max(0.0)),
        color_xml(
            [sh.color[0], sh.color[1], sh.color[2], 255],
            Some(u32::from(sh.color[3]) * 100_000 / 255)
        )
    )
}

/// The flat alpha (0..=100000, OOXML's thousandths of a percent) of a resolved transparency, if
/// any (gradients are averaged into one value; see the module notes).
fn alpha_of(a: &Option<Alpha>) -> Option<u32> {
    match a {
        None => None,
        Some(Alpha::Flat(v)) => Some(((*v as f64) * 100000.0).round() as u32),
        Some(Alpha::Linear { a0, a1, .. }) => {
            Some((((*a0 + *a1) as f64 * 0.5) * 100000.0).round() as u32)
        }
        Some(Alpha::Radial { a0, a1, .. }) => {
            Some((((*a0 + *a1) as f64 * 0.5) * 100000.0).round() as u32)
        }
    }
}

fn color_xml(c: [u8; 4], extra_alpha: Option<u32>) -> String {
    let hex = format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
    let a = (c[3] as f64 / 255.0 * 100000.0).round() as u32;
    let a = match extra_alpha {
        Some(e) => ((a as f64) * (e as f64) / 100000.0).round() as u32,
        None => a,
    };
    if a >= 100000 {
        format!("<a:srgbClr val=\"{hex}\"/>")
    } else {
        format!("<a:srgbClr val=\"{hex}\"><a:alpha val=\"{a}\"/></a:srgbClr>")
    }
}

fn gradient_stops(stops: &[GradientStop], extra_alpha: Option<u32>) -> String {
    let mut out = String::from("<a:gsLst>");
    for s in stops {
        let pos = (s.offset as f64 * 100000.0).round().clamp(0.0, 100000.0) as u32;
        let _ = write!(
            out,
            "<a:gs pos=\"{pos}\">{}</a:gs>",
            color_xml(s.color, extra_alpha)
        );
    }
    out.push_str("</a:gsLst>");
    out
}

fn fill_xml(p: &Paint, extra_alpha: Option<u32>) -> String {
    match p {
        Paint::Solid(c) => format!("<a:solidFill>{}</a:solidFill>", color_xml(*c, extra_alpha)),
        Paint::Linear { p0, p1, stops, .. } => {
            let angle = (p1.y - p0.y).atan2(p1.x - p0.x).to_degrees();
            let deg60000 = ((angle.rem_euclid(360.0)) * 60000.0).round() as i64;
            format!(
                "<a:gradFill><a:gsLst>{}</a:gsLst><a:lin ang=\"{deg60000}\" scaled=\"1\"/></a:gradFill>",
                gradient_stops(stops, extra_alpha).trim_start_matches("<a:gsLst>").trim_end_matches("</a:gsLst>")
            )
        }
        Paint::Radial { stops, .. } => format!(
            "<a:gradFill>{}<a:path path=\"circle\"><a:fillToRect l=\"50000\" t=\"50000\" r=\"50000\" b=\"50000\"/></a:path></a:gradFill>",
            gradient_stops(stops, extra_alpha)
        ),
    }
}

/// `style`, resolved with `over`'s non-`None` fields in force.
fn resolved(style: &TextStyle, over: &RunStyle) -> (String, f64, f32, bool, bool, bool, Baseline) {
    (
        over.family.clone().unwrap_or_else(|| style.family.clone()),
        over.size.unwrap_or(style.size),
        over.weight.unwrap_or(style.weight),
        over.italic.unwrap_or(style.italic),
        over.underline.unwrap_or(style.underline),
        over.strike.unwrap_or(style.strike),
        over.baseline.unwrap_or_default(),
    )
}

/// The `<a:rPr>`/`<a:endParaRPr>` attributes and children for `style` with `over` in force.
fn rpr_parts(style: &TextStyle, over: &RunStyle, fill: Option<[u8; 4]>) -> (String, String) {
    let (family, size, weight, italic, underline, strike, baseline) = resolved(style, over);
    let color = over.color.or(fill);
    let sz = ((size * 72.0 / 96.0) * 100.0)
        .round()
        .clamp(100.0, 400000.0) as i64;
    let mut attrs = format!(
        " sz=\"{sz}\" b=\"{}\" i=\"{}\" u=\"{}\" strike=\"{}\"",
        if weight >= 600.0 { "1" } else { "0" },
        if italic { "1" } else { "0" },
        if underline { "sngl" } else { "none" },
        if strike { "sglStrike" } else { "noStrike" },
    );
    match baseline {
        Baseline::Super => attrs.push_str(" baseline=\"30000\""),
        Baseline::Sub => attrs.push_str(" baseline=\"-25000\""),
        Baseline::Normal => {}
    }
    let fill_el = color
        .map(|c| color_xml(c, None))
        .map(|c| format!("<a:solidFill>{c}</a:solidFill>"))
        .unwrap_or_default();
    // Text that names no font is set in the bundled default, so say so.
    let family = if family.is_empty() {
        oxi_text::fonts::DEFAULT_FAMILY
    } else {
        &family
    };
    let font = format!("<a:latin typeface=\"{}\"/>", esc(family));
    (attrs, format!("{fill_el}{font}"))
}

fn run_xml(text: &str, style: &TextStyle, over: &RunStyle, fill: Option<[u8; 4]>) -> String {
    let (attrs, inner) = rpr_parts(style, over, fill);
    format!(
        "<a:r><a:rPr{attrs} dirty=\"0\">{inner}</a:rPr><a:t>{}</a:t></a:r>",
        esc(text)
    )
}

fn text_xml(
    id: u32,
    name: Option<&str>,
    bbox: Rect,
    text: &str,
    style: &TextStyle,
    fill: Option<[u8; 4]>,
    ph: Option<&oxi_doc::Placeholder>,
) -> String {
    let mut body = String::new();
    let align = match style.align {
        oxi_text::Align::Start => "l",
        oxi_text::Align::Center => "ctr",
        oxi_text::Align::End => "r",
        oxi_text::Align::Justify => "just",
    };
    let mut offset = 0usize;
    for line in text.split('\n') {
        let end = offset + line.len();
        let mut runs = String::new();
        for (s, e, over) in style.segments_in(text, offset, end) {
            runs.push_str(&run_xml(&text[s..e], style, &over, fill));
        }
        if runs.is_empty() {
            // An empty line keeps the box's style, so text typed into it in PowerPoint
            // takes the template's font and size.
            let (attrs, inner) = rpr_parts(style, &RunStyle::default(), fill);
            runs = format!("<a:endParaRPr{attrs} dirty=\"0\">{inner}</a:endParaRPr>");
        }
        let _ = write!(body, "<a:p><a:pPr algn=\"{align}\"/>{runs}</a:p>");
        offset = end + 1; // past the '\n'
    }
    if body.is_empty() {
        body = "<a:p/>".to_string();
    }
    let c_nv_sp_pr = match ph {
        Some(p) => {
            let mut attrs = String::new();
            if !p.kind.is_empty() {
                let _ = write!(attrs, " type=\"{}\"", esc(&p.kind));
            }
            if let Some(i) = p.idx {
                let _ = write!(attrs, " idx=\"{i}\"");
            }
            format!(
                "<p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph{attrs}/></p:nvPr>"
            )
        }
        None => "<p:cNvSpPr txBox=\"1\"/><p:nvPr/>".to_string(),
    };
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{}\"/>{c_nv_sp_pr}</p:nvSpPr>\
         <p:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/></p:spPr>\
         <p:txBody><a:bodyPr wrap=\"square\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"><a:noAutofit/></a:bodyPr><a:lstStyle/>{body}</p:txBody></p:sp>",
        esc(name.unwrap_or("Text")),
        xfrm(bbox)
    )
}

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Default Extension="png" ContentType="image/png"/>
<Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
<Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
<Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
<Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
{slides}</Types>"#;

const ROOT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

const THEME: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Oximaroon">
<a:themeElements>
<a:clrScheme name="Oximaroon">
<a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
<a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
<a:dk2><a:srgbClr val="44546A"/></a:dk2>
<a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
<a:accent1><a:srgbClr val="4472C4"/></a:accent1>
<a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
<a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
<a:accent4><a:srgbClr val="FFC000"/></a:accent4>
<a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
<a:accent6><a:srgbClr val="70AD47"/></a:accent6>
<a:hlink><a:srgbClr val="0563C1"/></a:hlink>
<a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
</a:clrScheme>
<a:fontScheme name="Oximaroon">
<a:majorFont><a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont>
<a:minorFont><a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont>
</a:fontScheme>
<a:fmtScheme name="Oximaroon">
<a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst>
<a:lnStyleLst><a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="12700"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="19050"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst>
<a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst>
<a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:bgFillStyleLst>
</a:fmtScheme>
</a:themeElements>
</a:theme>"#;

fn slide_master() -> String {
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
<p:cSld><p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg><p:spTree>
<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
<p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>
</p:spTree></p:cSld>
<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
<p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst>
</p:sldMaster>"#
        .to_string()
}

fn slide_master_rels() -> String {
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/>
</Relationships>"#
        .to_string()
}

fn slide_layout() -> String {
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" type="blank">
<p:cSld name="Blank"><p:spTree>
<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
<p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>
</p:spTree></p:cSld>
<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sldLayout>"#
        .to_string()
}

fn slide_layout_rels() -> String {
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>"#
        .to_string()
}

fn slide_xml(body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
<p:cSld><p:spTree>
<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
<p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>
{body}</p:spTree></p:cSld>
<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>"#
    )
}

fn slide_rels(
    media: &[(String, Vec<u8>)],
    slide_no: usize,
    layout: &str,
    media_prefix: &str,
) -> String {
    let mut rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rIdLayout" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../{layout}"/>
"#
    );
    for (i, _) in media.iter().enumerate() {
        let idx = i + 1;
        let _ = writeln!(
            rels,
            "<Relationship Id=\"rIdImg{idx}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"../media/{media_prefix}{slide_no}-image{idx}.png\"/>"
        );
    }
    rels.push_str("</Relationships>");
    rels
}

fn presentation_xml(count: usize, w: i64, h: i64, masters: &[(u64, String)]) -> String {
    let mut master_ids = String::new();
    for (i, (id, _)) in masters.iter().enumerate() {
        let _ = write!(
            master_ids,
            "<p:sldMasterId id=\"{id}\" r:id=\"rIdMaster{}\"/>",
            i + 1
        );
    }
    let mut ids = String::new();
    for i in 0..count {
        let _ = write!(
            ids,
            "<p:sldId id=\"{}\" r:id=\"rIdSlide{}\"/>",
            256 + i,
            i + 1
        );
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
<p:sldMasterIdLst>{master_ids}</p:sldMasterIdLst>
<p:sldIdLst>{ids}</p:sldIdLst>
<p:sldSz cx="{w}" cy="{h}"/>
<p:notesSz cx="{h}" cy="{w}"/>
</p:presentation>"#
    )
}

fn presentation_rels(count: usize, masters: &[(u64, String)]) -> String {
    let mut rels = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
"#,
    );
    for (i, (_, path)) in masters.iter().enumerate() {
        let _ = writeln!(
            rels,
            "<Relationship Id=\"rIdMaster{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster\" Target=\"{}\"/>",
            i + 1,
            esc(path.strip_prefix("ppt/").unwrap_or(path))
        );
    }
    for i in 0..count {
        let _ = writeln!(
            rels,
            "<Relationship Id=\"rIdSlide{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide\" Target=\"slides/slide{}.xml\"/>",
            i + 1,
            i + 1
        );
    }
    rels.push_str("</Relationships>");
    rels
}

fn write_package(
    slides: &[Slide],
    slide_layouts: &[Option<String>],
    template: Option<&Template>,
    w: i64,
    h: i64,
) -> Result<Vec<u8>, String> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    // XML squeezes well; pictures (and the template's) are compressed already, so storing them
    // as they are saves the time of compressing them again.
    let deflate = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let store = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let mut write = |name: &str, data: &[u8]| -> Result<(), String> {
        let opts = if name.ends_with(".xml") || name.ends_with(".rels") {
            deflate
        } else {
            store
        };
        zip.start_file(name, opts).map_err(|e| e.to_string())?;
        zip.write_all(data).map_err(|e| e.to_string())
    };

    let mut slide_overrides = String::new();
    for i in 1..=slides.len() {
        let _ = writeln!(
            slide_overrides,
            "<Override PartName=\"/ppt/slides/slide{i}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slide+xml\"/>"
        );
    }
    // A template's own parts replace the built-in master, layout and theme; a name the template
    // already uses for a picture is never reused for a slide's own.
    let media_prefix = if template.is_some_and(|t| {
        t.parts
            .iter()
            .any(|p| p.path.starts_with("ppt/media/slide"))
    }) {
        "oxislide"
    } else {
        "slide"
    };
    let masters: Vec<(u64, String)> = match template {
        Some(t) => t.masters.iter().map(|m| (m.id, m.path.clone())).collect(),
        None => vec![(2147483648, "ppt/slideMasters/slideMaster1.xml".to_string())],
    };
    let mut content_types = CONTENT_TYPES.to_string();
    if let Some(t) = template {
        // Replace the three built-in part declarations by the template's own parts.
        content_types = content_types
            .lines()
            .filter(|l| {
                !(l.contains("/ppt/slideMasters/")
                    || l.contains("/ppt/slideLayouts/")
                    || l.contains("/ppt/theme/"))
            })
            .collect::<Vec<_>>()
            .join("\n");
        for p in t.parts.iter().filter(|p| !p.path.ends_with(".rels")) {
            let _ = writeln!(
                slide_overrides,
                "<Override PartName=\"/{}\" ContentType=\"{}\"/>",
                esc(&p.path),
                esc(&p.content_type)
            );
        }
    }
    write(
        "[Content_Types].xml",
        content_types
            .replace("{slides}", &slide_overrides)
            .as_bytes(),
    )?;
    write("_rels/.rels", ROOT_RELS.as_bytes())?;
    write(
        "ppt/presentation.xml",
        presentation_xml(slides.len(), w, h, &masters).as_bytes(),
    )?;
    write(
        "ppt/_rels/presentation.xml.rels",
        presentation_rels(slides.len(), &masters).as_bytes(),
    )?;
    match template {
        Some(t) => {
            for p in &t.parts {
                write(&p.path, &p.data)?;
            }
        }
        None => {
            write("ppt/theme/theme1.xml", THEME.as_bytes())?;
            write(
                "ppt/slideMasters/slideMaster1.xml",
                slide_master().as_bytes(),
            )?;
            write(
                "ppt/slideMasters/_rels/slideMaster1.xml.rels",
                slide_master_rels().as_bytes(),
            )?;
            write(
                "ppt/slideLayouts/slideLayout1.xml",
                slide_layout().as_bytes(),
            )?;
            write(
                "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
                slide_layout_rels().as_bytes(),
            )?;
        }
    }
    for (i, (body, media)) in slides.iter().enumerate() {
        let n = i + 1;
        let layout = slide_layouts
            .get(i)
            .and_then(|l| l.as_deref())
            .map(|l| l.strip_prefix("ppt/").unwrap_or(l).to_string())
            .unwrap_or_else(|| "slideLayouts/slideLayout1.xml".to_string());
        write(
            &format!("ppt/slides/slide{n}.xml"),
            slide_xml(body).as_bytes(),
        )?;
        write(
            &format!("ppt/slides/_rels/slide{n}.xml.rels"),
            slide_rels(media, n, &layout, media_prefix).as_bytes(),
        )?;
        for (i, (_, bytes)) in media.iter().enumerate() {
            write(
                &format!("ppt/media/{media_prefix}{n}-image{}.png", i + 1),
                bytes,
            )?;
        }
    }
    zip.finish()
        .map_err(|e| e.to_string())
        .map(|c| c.into_inner())
}
