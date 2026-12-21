//! PowerPoint template preview: read a `.pptx`'s built-in slide layouts and import an
//! editable preview of one of them, close to how it actually looks.
//!
//! A `.pptx` is a zip of OOXML/DrawingML XML parts. [`pptx_info`] reads just enough of it to
//! answer "which of this template's built-in designs is this?" without a full OOXML renderer:
//! each slide layout's name (`ppt/slideLayouts/slideLayoutN.xml`'s `<p:cSld name="...">`) and
//! its placeholders' kind (title, body/caption, picture, footer, date, slide number) and
//! position.
//!
//! [`import_pptx_layout_preview`] goes further: it reads every shape the chosen layout and its
//! slide master draw (not just named placeholders) — geometry (preset shapes and
//! `<a:custGeom>` paths), solid and gradient fills and strokes (resolving `<a:schemeClr>`
//! against the template's own theme), and real text runs (family, size, weight, colour) —
//! and turns each into a real, editable document object. This is what makes a logo, a divider
//! line or static footer text in the master show up at all: those are ordinary shapes, not
//! placeholders, and were invisible to this importer before. A placeholder with no fill or
//! text of its own (the common case: an empty "click to add title" box) still falls back to a
//! flat, kind-coloured rectangle, exactly as before, so an empty layout is still easy to read.
//!
//! What is not reproduced: effects (shadows, reflections, 3D), pattern fills, picture fills
//! used as a shape's own fill (as opposed to a `<p:pic>`), tables/charts/SmartArt
//! (`<p:graphicFrame>`), and a shape's own flip. Gradients and theme colour modifiers
//! (`lumMod`/`lumOff`) are approximated. None of this is an attempt to byte-for-byte match the
//! template; it is meant to look like the design at a glance, close enough to build the
//! slide's real content on top of correctly positioned.
//!
//! Out of scope: reading actual slide content (not just layouts), writing `.pptx`, and
//! resolving placeholders through more than one slide master (templates with several masters
//! resolve every layout against the first one found).

use std::collections::HashMap;
use std::io::{Cursor, Read};

use oxi_doc::kurbo::{Affine, BezPath, PathEl, Point, Rect};
use oxi_doc::{
    Cap, Command, Dash, DocError, Editor, GradientStop, Join, Kind, Node, ObjId, Page, Paint,
    Placeholder, Stroke, Style, SubTree, Template, TemplateMaster, TemplatePart,
};
use oxi_text::runs::{Run, RunStyle};
use oxi_text::TextStyle;
use roxmltree::{Document as XmlDoc, Node as XmlNode};
use zip::ZipArchive;

/// OOXML lengths are in EMU (914,400 per inch); the document works in pixels (96 per inch).
fn emu_to_px(emu: f64) -> f64 {
    emu / 9525.0
}

/// What kind of content a placeholder holds, grouped into the few kinds a preview tells apart
/// by colour. See ECMA-376 `ST_PlaceholderType` for the full list of OOXML placeholder types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceholderKind {
    Title,
    /// Body text, subtitle, or a caption (a caption is just a body placeholder positioned and
    /// sized differently by its layout).
    Body,
    Picture,
    SlideNumber,
    Footer,
    Date,
    Other,
}

impl PlaceholderKind {
    fn from_ph_type(t: Option<&str>) -> Self {
        match t {
            Some("title") | Some("ctrTitle") => Self::Title,
            // An untyped `<p:ph>` (no `type` attribute) defaults to a body placeholder, per
            // ECMA-376.
            Some("body") | Some("subTitle") | None => Self::Body,
            Some("pic") => Self::Picture,
            Some("sldNum") => Self::SlideNumber,
            Some("ftr") => Self::Footer,
            Some("dt") => Self::Date,
            Some(_) => Self::Other,
        }
    }
}

/// One placeholder a layout (or the master it falls back to) defines.
#[derive(Clone, Debug)]
pub struct PlaceholderInfo {
    pub kind: PlaceholderKind,
    pub idx: Option<u32>,
    /// Position and size in document pixels (x, y, w, h), if the layout or its master sets
    /// one. `None` if nothing in the package positions it.
    pub rect: Option<(f64, f64, f64, f64)>,
}

/// One of the template's built-in slide designs.
#[derive(Clone, Debug)]
pub struct LayoutInfo {
    /// The layout's own name, e.g. "Title Slide" or "Caption and right aligned image".
    pub name: String,
    pub placeholders: Vec<PlaceholderInfo>,
}

/// What a `.pptx` template contains, read without importing any slide content.
#[derive(Clone, Debug)]
pub struct PptxInfo {
    /// The slide size in document pixels; one size applies to every slide in the file.
    pub slide_size: (f64, f64),
    /// Layouts in the package's own numbering (`slideLayout1.xml`, `slideLayout2.xml`, ...).
    pub layouts: Vec<LayoutInfo>,
}

#[derive(Debug)]
pub enum PptxImportError {
    /// Not a zip, or a required part is missing or unreadable (wraps the part's path).
    Zip(String),
    /// A part's XML could not be parsed.
    Xml(String),
    /// A required element or attribute is missing (its name).
    Missing(&'static str),
    /// The package has no slide layouts.
    NoLayouts,
    /// A requested layout index does not exist (index, layout count).
    NoSuchLayout(usize, usize),
    /// The document has no presentation template (nothing was imported from a `.pptx`).
    NoTemplate,
    Doc(DocError),
}

impl std::fmt::Display for PptxImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Zip(e) => write!(f, "Not a readable .pptx: {e}"),
            Self::Xml(e) => write!(f, "Not a readable .pptx: {e}"),
            Self::Missing(what) => write!(f, "The .pptx is missing {what}"),
            Self::NoLayouts => write!(f, "The .pptx has no slide layouts"),
            Self::NoSuchLayout(i, n) => write!(f, "The .pptx has {n} layouts, not {i}"),
            Self::NoTemplate => write!(f, "The document has no presentation template"),
            Self::Doc(e) => write!(f, "{e:?}"),
        }
    }
}

impl std::error::Error for PptxImportError {}

impl From<DocError> for PptxImportError {
    fn from(e: DocError) -> Self {
        Self::Doc(e)
    }
}

type Pptx = ZipArchive<Cursor<Vec<u8>>>;

fn open(data: &[u8]) -> Result<Pptx, PptxImportError> {
    ZipArchive::new(Cursor::new(data.to_vec())).map_err(|e| PptxImportError::Zip(e.to_string()))
}

fn read_part(zip: &mut Pptx, path: &str) -> Result<String, PptxImportError> {
    let mut f = zip
        .by_name(path)
        .map_err(|e| PptxImportError::Zip(format!("{path}: {e}")))?;
    let mut s = String::new();
    f.read_to_string(&mut s)
        .map_err(|e| PptxImportError::Zip(format!("{path}: {e}")))?;
    Ok(s)
}

/// The numeric suffix of a `.../slideLayoutN.xml` path, so layouts sort in the package's own
/// numbering (`slideLayout2` before `slideLayout10`) rather than lexically.
fn layout_number(path: &str) -> u32 {
    path.rsplit('/')
        .next()
        .unwrap_or(path)
        .trim_start_matches("slideLayout")
        .trim_end_matches(".xml")
        .parse()
        .unwrap_or(u32::MAX)
}

/// The shape element (`sp`, `pic`, `graphicFrame` or `cxnSp`) that owns a `<p:ph>`.
fn owning_shape<'a, 'i>(ph: XmlNode<'a, 'i>) -> Option<XmlNode<'a, 'i>> {
    ph.ancestors()
        .find(|n| matches!(n.tag_name().name(), "sp" | "pic" | "graphicFrame" | "cxnSp"))
}

/// A shape's position and size from its `<a:xfrm><a:off/><a:ext/></a:xfrm>`, if it has one.
fn xfrm_rect(shape: XmlNode) -> Option<(f64, f64, f64, f64)> {
    let xfrm = shape
        .descendants()
        .find(|n| n.tag_name().name() == "xfrm")?;
    let off = xfrm.children().find(|n| n.tag_name().name() == "off")?;
    let ext = xfrm.children().find(|n| n.tag_name().name() == "ext")?;
    let x: f64 = off.attribute("x")?.parse().ok()?;
    let y: f64 = off.attribute("y")?.parse().ok()?;
    let cx: f64 = ext.attribute("cx")?.parse().ok()?;
    let cy: f64 = ext.attribute("cy")?.parse().ok()?;
    Some((emu_to_px(x), emu_to_px(y), emu_to_px(cx), emu_to_px(cy)))
}

/// Every placeholder a document (a layout or the master) defines, with its own position if it
/// has one.
fn placeholders_in(doc: &XmlDoc) -> Vec<PlaceholderInfo> {
    doc.descendants()
        .filter(|n| n.tag_name().name() == "ph")
        .map(|ph| {
            let kind = PlaceholderKind::from_ph_type(ph.attribute("type"));
            let idx = ph.attribute("idx").and_then(|v| v.parse().ok());
            let rect = owning_shape(ph).and_then(xfrm_rect);
            PlaceholderInfo { kind, idx, rect }
        })
        .collect()
}

/// Placeholders a slide master defines, for layouts to fall back to. Returns an empty list
/// (not an error) if the master is missing or unreadable, so a malformed master never blocks
/// reading the layouts that do not need it.
fn master_placeholders(zip: &mut Pptx) -> Vec<PlaceholderInfo> {
    let Ok(xml) = read_part(zip, "ppt/slideMasters/slideMaster1.xml") else {
        return Vec::new();
    };
    let Ok(doc) = XmlDoc::parse(&xml) else {
        return Vec::new();
    };
    placeholders_in(&doc)
}

fn parse_layout(xml: &str, master: &[PlaceholderInfo]) -> Result<LayoutInfo, PptxImportError> {
    let doc = XmlDoc::parse(xml).map_err(|e| PptxImportError::Xml(e.to_string()))?;
    let name = doc
        .descendants()
        .find(|n| n.tag_name().name() == "cSld")
        .and_then(|n| n.attribute("name"))
        .filter(|n| !n.is_empty())
        .unwrap_or("Untitled layout")
        .to_string();

    let placeholders = placeholders_in(&doc)
        .into_iter()
        .map(|p| {
            if p.rect.is_some() {
                return p;
            }
            // No position of its own: inherit the master's placeholder of the same type and
            // index (or just type, for the common case of a layout's one title/body).
            let rect = master
                .iter()
                .find(|m| m.kind == p.kind && m.idx == p.idx)
                .or_else(|| master.iter().find(|m| m.kind == p.kind))
                .and_then(|m| m.rect);
            PlaceholderInfo { rect, ..p }
        })
        .collect();

    Ok(LayoutInfo { name, placeholders })
}

// --- Relationships: resolving `r:embed`/`r:id` references to the part they point at ---------

/// The directory a package part lives in, e.g. `ppt/slideLayouts` for
/// `ppt/slideLayouts/slideLayout3.xml`.
fn part_dir(path: &str) -> &str {
    path.rsplit_once('/').map(|(d, _)| d).unwrap_or("")
}

/// Resolve a relationship's `Target` (usually relative, e.g. `../media/image1.png`) against
/// the directory of the part whose `.rels` file it came from.
fn resolve_target(dir: &str, target: &str) -> String {
    if let Some(stripped) = target.strip_prefix('/') {
        return stripped.to_string();
    }
    let mut parts: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    for seg in target.split('/') {
        match seg {
            "." | "" => {}
            ".." => {
                parts.pop();
            }
            seg => parts.push(seg),
        }
    }
    parts.join("/")
}

/// Every relationship id (`rId1`, ...) a part's `.rels` file maps to a resolved package path.
/// Returns an empty map (not an error) if the part has no relationships.
fn rels_for(zip: &mut Pptx, part_path: &str) -> HashMap<String, String> {
    let dir = part_dir(part_path);
    let file = part_path.rsplit('/').next().unwrap_or(part_path);
    let rels_path = if dir.is_empty() {
        format!("_rels/{file}.rels")
    } else {
        format!("{dir}/_rels/{file}.rels")
    };
    let Ok(xml) = read_part(zip, &rels_path) else {
        return HashMap::new();
    };
    let Ok(doc) = XmlDoc::parse(&xml) else {
        return HashMap::new();
    };
    doc.descendants()
        .filter(|n| n.tag_name().name() == "Relationship")
        .filter_map(|n| {
            let id = n.attribute("Id")?.to_string();
            let target = n.attribute("Target")?;
            Some((id, resolve_target(dir, target)))
        })
        .collect()
}

// --- The template package, kept verbatim for export ----------------------------------------

/// Every package part reachable from the presentation's slide masters (layouts, themes, media
/// and their relationships), plus the master list, as an [`oxi_doc::Template`], so a `.pptx`
/// export can write the template's own slide designs back. `None` if the file lists no
/// readable master.
fn capture_template(zip: &mut Pptx) -> Option<Template> {
    use std::collections::{HashSet, VecDeque};
    const REL_CT: &str = "application/vnd.openxmlformats-package.relationships+xml";

    // Content types: an explicit `Override` for the part, else the `Default` for its extension.
    let ct_xml = read_part(zip, "[Content_Types].xml").unwrap_or_default();
    let ct_doc = XmlDoc::parse(if ct_xml.is_empty() {
        "<Types/>"
    } else {
        &ct_xml
    })
    .ok()?;
    let mut overrides: HashMap<String, String> = HashMap::new();
    let mut defaults: HashMap<String, String> = HashMap::new();
    for n in ct_doc.descendants() {
        match n.tag_name().name() {
            "Override" => {
                if let (Some(p), Some(c)) = (n.attribute("PartName"), n.attribute("ContentType")) {
                    overrides.insert(p.trim_start_matches('/').to_string(), c.to_string());
                }
            }
            "Default" => {
                if let (Some(e), Some(c)) = (n.attribute("Extension"), n.attribute("ContentType")) {
                    defaults.insert(e.to_ascii_lowercase(), c.to_string());
                }
            }
            _ => {}
        }
    }
    let content_type = |path: &str| -> String {
        overrides
            .get(path)
            .or_else(|| {
                path.rsplit_once('.')
                    .and_then(|(_, e)| defaults.get(&e.to_ascii_lowercase()))
            })
            .cloned()
            .unwrap_or_else(|| {
                let ml = "application/vnd.openxmlformats-officedocument";
                match path {
                    p if p.starts_with("ppt/slideMasters/") && p.ends_with(".xml") => {
                        format!("{ml}.presentationml.slideMaster+xml")
                    }
                    p if p.starts_with("ppt/slideLayouts/") && p.ends_with(".xml") => {
                        format!("{ml}.presentationml.slideLayout+xml")
                    }
                    p if p.starts_with("ppt/theme/") && p.ends_with(".xml") => {
                        format!("{ml}.theme+xml")
                    }
                    p if p.ends_with(".png") => "image/png".to_string(),
                    p if p.ends_with(".jpg") || p.ends_with(".jpeg") => "image/jpeg".to_string(),
                    _ => "application/octet-stream".to_string(),
                }
            })
    };

    // The masters, in the presentation's own order and with its ids.
    let pres_rels = rels_for(zip, "ppt/presentation.xml");
    let pres_xml = read_part(zip, "ppt/presentation.xml").ok()?;
    let pres = XmlDoc::parse(&pres_xml).ok()?;
    let rel_ns = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let mut masters: Vec<TemplateMaster> = pres
        .descendants()
        .filter(|n| n.tag_name().name() == "sldMasterId")
        .filter_map(|n| {
            let id = n.attribute("id")?.parse().ok()?;
            let rid = n.attribute((rel_ns, "id"))?;
            Some(TemplateMaster {
                id,
                path: pres_rels.get(rid)?.clone(),
            })
        })
        .collect();
    let names: Vec<String> = (0..zip.len())
        .filter_map(|i| zip.by_index(i).ok().map(|f| f.name().to_string()))
        .collect();
    if masters.is_empty() {
        // A presentation that does not list its masters properly: take the master files.
        let mut found: Vec<&String> = names
            .iter()
            .filter(|n| n.starts_with("ppt/slideMasters/slideMaster") && n.ends_with(".xml"))
            .collect();
        found.sort();
        masters = found
            .into_iter()
            .enumerate()
            .map(|(i, p)| TemplateMaster {
                id: 2147483648 + 1000 * i as u64,
                path: p.clone(),
            })
            .collect();
    }
    if masters.is_empty() {
        return None;
    }

    let mut parts: Vec<TemplatePart> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut queue: VecDeque<String> = masters.iter().map(|m| m.path.clone()).collect();
    // Layouts and themes too, so ones a damaged relationship list does not reach still come along.
    queue.extend(
        names
            .iter()
            .filter(|n| {
                n.ends_with(".xml")
                    && (n.starts_with("ppt/slideLayouts/slideLayout")
                        || n.starts_with("ppt/theme/theme"))
            })
            .cloned(),
    );
    while let Some(path) = queue.pop_front() {
        if !seen.insert(path.clone()) {
            continue;
        }
        // Slides and the presentation itself are not part of the template.
        if path.starts_with("ppt/slides/") || path == "ppt/presentation.xml" {
            continue;
        }
        let mut data = Vec::new();
        if zip.by_name(&path).ok()?.read_to_end(&mut data).is_err() {
            return None;
        }
        parts.push(TemplatePart {
            content_type: content_type(&path),
            path: path.clone(),
            data,
        });
        let dir = part_dir(&path);
        let file = path.rsplit('/').next().unwrap_or(&path);
        let rels_path = format!("{dir}/_rels/{file}.rels");
        let mut rels_data = Vec::new();
        if let Ok(mut f) = zip.by_name(&rels_path) {
            if f.read_to_end(&mut rels_data).is_ok() {
                drop(f);
                if let Some(doc) = std::str::from_utf8(&rels_data)
                    .ok()
                    .and_then(|x| XmlDoc::parse(x).ok())
                {
                    for n in doc
                        .descendants()
                        .filter(|n| n.tag_name().name() == "Relationship")
                    {
                        if n.attribute("TargetMode") == Some("External") {
                            continue;
                        }
                        if let Some(t) = n.attribute("Target") {
                            queue.push_back(resolve_target(dir, t));
                        }
                    }
                }
                parts.push(TemplatePart {
                    path: rels_path,
                    content_type: REL_CT.to_string(),
                    data: rels_data,
                });
            }
        }
    }
    let mut layouts: Vec<String> = parts
        .iter()
        .map(|p| p.path.clone())
        .filter(|p| p.starts_with("ppt/slideLayouts/slideLayout") && p.ends_with(".xml"))
        .collect();
    layouts.sort_by_key(|p| layout_number(p));
    Some(Template {
        parts,
        masters,
        layouts,
        links: Vec::new(),
    })
}

// --- Theme: colours and fonts, so `<a:schemeClr>` fills and text look close to the original --

/// A shape's position: x, y, width, height (pixels) and rotation (degrees).
type Xfrm = (f64, f64, f64, f64, f64);

/// Colours and fonts a template's theme defines, enough to resolve `<a:schemeClr>` fills and
/// give text a face close to the template's own.
#[derive(Clone, Debug, Default)]
struct Theme {
    colors: HashMap<String, [u8; 4]>,
    major_font: String,
    minor_font: String,
    /// Text style the slide master gives each placeholder (its own `<a:lstStyle>`), by kind
    /// and idx.
    master_ph: Vec<(PlaceholderKind, Option<u32>, RunStyle)>,
    /// Vertical text anchor (`<a:bodyPr anchor>`: t, ctr, b) the master gives each placeholder.
    master_anchor: Vec<(PlaceholderKind, Option<u32>, String)>,
    /// Where the master puts each placeholder, for layout placeholders with no position of their
    /// own (x, y, w, h, rotation).
    master_xfrm: Vec<(PlaceholderKind, Option<u32>, Xfrm)>,
    /// The master's `<p:txStyles>` level-1 styles: title, body, other.
    tx_styles: [RunStyle; 3],
}

/// An `<a:srgbClr val="RRGGBB">` or `<a:sysClr .../ lastClr="RRGGBB">`'s colour, with its own
/// `<a:alpha>` child if it has one (255 otherwise). `None` for anything else (a `<a:schemeClr>`
/// needs the theme, resolved separately by `scheme_color`).
fn color_from_node(n: XmlNode) -> Option<[u8; 4]> {
    let hex = match n.tag_name().name() {
        "srgbClr" => n.attribute("val")?,
        "sysClr" => n.attribute("lastClr")?,
        _ => return None,
    };
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some([r, g, b, alpha_child(n)])
}

/// The alpha (0..255) an `<a:alpha val="..."/>` child sets, 255 if there is none.
fn alpha_child(n: XmlNode) -> u8 {
    n.children()
        .find(|c| c.tag_name().name() == "alpha")
        .and_then(|a| a.attribute("val"))
        .and_then(|v| v.parse::<f64>().ok())
        .map(|v| (v / 100_000.0 * 255.0).round().clamp(0.0, 255.0) as u8)
        .unwrap_or(255)
}

fn parse_theme(xml: &str) -> Theme {
    let mut theme = Theme::default();
    let Ok(doc) = XmlDoc::parse(xml) else {
        return theme;
    };
    if let Some(scheme) = doc
        .descendants()
        .find(|n| n.tag_name().name() == "clrScheme")
    {
        for child in scheme.children().filter(|c| c.is_element()) {
            let key = child.tag_name().name().to_string();
            if let Some(c) = child
                .children()
                .find(|c| c.is_element())
                .and_then(color_from_node)
            {
                theme.colors.insert(key, c);
            }
        }
    }
    if let Some(fonts) = doc
        .descendants()
        .find(|n| n.tag_name().name() == "fontScheme")
    {
        let latin_of = |tag: &str| {
            fonts
                .children()
                .find(|c| c.tag_name().name() == tag)
                .and_then(|f| f.children().find(|c| c.tag_name().name() == "latin"))
                .and_then(|l| l.attribute("typeface"))
                .filter(|t| !t.is_empty() && *t != "+mn-lt" && *t != "+mj-lt")
                .unwrap_or("")
                .to_string()
        };
        theme.major_font = latin_of("majorFont");
        theme.minor_font = latin_of("minorFont");
    }
    theme
}

/// An `<a:schemeClr val="..."/>`'s colour, resolving the usual `tx1`/`bg1`/`tx2`/`bg2` aliases
/// to `dk1`/`lt1`/`dk2`/`lt2`, and approximating `lumMod`/`lumOff` (brightness scale and
/// offset) as a flat per-channel adjustment, which is close for the common tint/shade case.
fn scheme_color(theme: &Theme, n: XmlNode) -> Option<[u8; 4]> {
    let val = n.attribute("val")?;
    let key = match val {
        "tx1" => "dk1",
        "bg1" => "lt1",
        "tx2" => "dk2",
        "bg2" => "lt2",
        other => other,
    };
    let base = *theme.colors.get(key)?;
    let mut c = [base[0], base[1], base[2], alpha_child(n)];
    let pct = |tag: &str| {
        n.children()
            .find(|c| c.tag_name().name() == tag)
            .and_then(|m| m.attribute("val"))
            .and_then(|v| v.parse::<f64>().ok())
            .map(|v| v / 100_000.0)
    };
    if let Some(f) = pct("lumMod") {
        for ch in c.iter_mut().take(3) {
            *ch = (*ch as f64 * f).round().clamp(0.0, 255.0) as u8;
        }
    }
    if let Some(f) = pct("lumOff") {
        let add = f * 255.0;
        for ch in c.iter_mut().take(3) {
            *ch = (*ch as f64 + add).round().clamp(0.0, 255.0) as u8;
        }
    }
    Some(c)
}

/// A colour container's (`<a:solidFill>`, `<a:bgRef>`, a gradient stop, ...) own colour: its
/// first element child, dispatched to `<a:srgbClr>`/`<a:sysClr>` directly or `<a:schemeClr>`
/// through the theme.
fn resolve_color_container(container: XmlNode, theme: &Theme) -> Option<[u8; 4]> {
    let c = container.children().find(|c| c.is_element())?;
    match c.tag_name().name() {
        "schemeClr" => scheme_color(theme, c),
        _ => color_from_node(c),
    }
}

/// A gradient's stops, in the `w`/`h` (pixel) local space of the shape or background they
/// paint, approximating a `<a:lin>` angle as a line through the full diagonal and a
/// `<a:path path="circle">` as a circle centred on the box (OOXML gradients are too varied to
/// reproduce exactly without a renderer; this is close enough to read as "a gradient").
fn resolve_grad_fill(grad: XmlNode, theme: &Theme, w: f64, h: f64) -> Option<Paint> {
    let gs_lst = grad.children().find(|c| c.tag_name().name() == "gsLst")?;
    let mut stops: Vec<GradientStop> = gs_lst
        .children()
        .filter(|c| c.tag_name().name() == "gs")
        .filter_map(|gs| {
            let pos = gs.attribute("pos")?.parse::<f64>().ok()? as f32 / 100_000.0;
            let color = resolve_color_container(gs, theme)?;
            Some(GradientStop {
                offset: pos.clamp(0.0, 1.0),
                color,
            })
        })
        .collect();
    if stops.is_empty() {
        return None;
    }
    stops.sort_by(|a, b| {
        a.offset
            .partial_cmp(&b.offset)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let (cx, cy) = (w / 2.0, h / 2.0);
    if grad.children().any(|c| c.tag_name().name() == "path") {
        return Some(Paint::Radial {
            center: Point::new(cx, cy),
            radius: (w.max(h) / 2.0).max(0.5),
            transform: Affine::IDENTITY,
            stops,
        });
    }
    let ang = grad
        .children()
        .find(|c| c.tag_name().name() == "lin")
        .and_then(|n| n.attribute("ang"))
        .and_then(|v| v.parse::<f64>().ok())
        .map(|v| v / 60_000.0_f64.to_radians())
        .unwrap_or(0.0);
    let half = (w.hypot(h) / 2.0).max(0.5);
    let (dx, dy) = (ang.cos() * half, ang.sin() * half);
    Some(Paint::Linear {
        p0: Point::new(cx - dx, cy - dy),
        p1: Point::new(cx + dx, cy + dy),
        transform: Affine::IDENTITY,
        stops,
    })
}

/// A fill (`<a:solidFill>`/`<a:gradFill>`/`<a:noFill>`) among `container`'s own children (a
/// `<p:spPr>`, `<p:bgPr>` or `<a:ln>`): the paint, and whether a fill was named at all
/// (`<a:noFill>` counts, so the caller does not fall back to a style reference or a default
/// colour for a shape explicitly told to have none).
fn fill_in(container: XmlNode, theme: &Theme, w: f64, h: f64) -> (Option<Paint>, bool) {
    for c in container.children().filter(|c| c.is_element()) {
        match c.tag_name().name() {
            "noFill" => return (None, true),
            "solidFill" => return (resolve_color_container(c, theme).map(Paint::Solid), true),
            "gradFill" => return (resolve_grad_fill(c, theme, w, h), true),
            "blipFill" | "pattFill" => return (None, true),
            _ => {}
        }
    }
    (None, false)
}

/// A colour named by `<p:style><a:{tag}><a:schemeClr .../></a:{tag}></p:style>`, the usual way
/// a shape that sets no fill/line of its own still gets one from the theme.
fn style_ref_color(shape: XmlNode, theme: &Theme, tag: &str) -> Option<[u8; 4]> {
    let style = shape.children().find(|c| c.tag_name().name() == "style")?;
    let ref_el = style.children().find(|c| c.tag_name().name() == tag)?;
    resolve_color_container(ref_el, theme)
}

/// A shape's own `<a:ln>` stroke, if it draws one.
fn stroke_in(ln: XmlNode, theme: &Theme, w: f64, h: f64) -> Option<Stroke> {
    if ln.children().any(|c| c.tag_name().name() == "noFill") {
        return None;
    }
    let width = ln
        .attribute("w")
        .and_then(|v| v.parse::<f64>().ok())
        .map(emu_to_px)
        .unwrap_or(1.0)
        .max(0.1);
    let (paint, _) = fill_in(ln, theme, w, h);
    let paint = paint?;
    let cap = match ln.attribute("cap") {
        Some("rnd") => Cap::Round,
        Some("sq") => Cap::Square,
        _ => Cap::Butt,
    };
    let join = if ln.children().any(|c| c.tag_name().name() == "round") {
        Join::Round
    } else if ln.children().any(|c| c.tag_name().name() == "bevel") {
        Join::Bevel
    } else {
        Join::Miter
    };
    let dash = ln
        .children()
        .find(|c| c.tag_name().name() == "prstDash")
        .and_then(|d| d.attribute("val"))
        .filter(|v| *v != "solid")
        .map(|_| Dash {
            pattern: vec![width * 3.0, width * 2.0],
            offset: 0.0,
        });
    Some(Stroke {
        paint,
        width,
        join,
        cap,
        miter_limit: 4.0,
        dash,
    })
}

/// Background fill for a `<p:cSld>` (layout or master), from its own `<p:bg>` if it has one.
fn background_fill(csld: XmlNode, theme: &Theme, w: f64, h: f64) -> Option<Paint> {
    let bg = csld.children().find(|c| c.tag_name().name() == "bg")?;
    if let Some(bg_pr) = bg.children().find(|c| c.tag_name().name() == "bgPr") {
        return fill_in(bg_pr, theme, w, h).0;
    }
    if let Some(bg_ref) = bg.children().find(|c| c.tag_name().name() == "bgRef") {
        return resolve_color_container(bg_ref, theme).map(Paint::Solid);
    }
    None
}

// --- Geometry: preset shapes and `<a:custGeom>` paths, in the shape's own w x h local space --

/// A `<a:custGeom>`'s path, scaled from its own declared `w`/`h` coordinate space to the
/// shape's real size.
fn cust_geom_path(geom: XmlNode, w: f64, h: f64) -> Option<BezPath> {
    let path_el = geom
        .children()
        .find(|c| c.tag_name().name() == "pathLst")?
        .children()
        .find(|c| c.tag_name().name() == "path")?;
    let gw: f64 = path_el
        .attribute("w")
        .and_then(|v| v.parse().ok())
        .unwrap_or(w)
        .max(1.0);
    let gh: f64 = path_el
        .attribute("h")
        .and_then(|v| v.parse().ok())
        .unwrap_or(h)
        .max(1.0);
    let (sx, sy) = (w / gw, h / gh);
    let pt = |n: XmlNode| -> Option<Point> {
        let p = n.children().find(|c| c.tag_name().name() == "pt")?;
        let x: f64 = p.attribute("x")?.parse().ok()?;
        let y: f64 = p.attribute("y")?.parse().ok()?;
        Some(Point::new(x * sx, y * sy))
    };
    let mut path = BezPath::new();
    for el in path_el.children().filter(|c| c.is_element()) {
        match el.tag_name().name() {
            "moveTo" => {
                if let Some(p) = pt(el) {
                    path.push(PathEl::MoveTo(p));
                }
            }
            "lnTo" => {
                if let Some(p) = pt(el) {
                    path.push(PathEl::LineTo(p));
                }
            }
            "quadBezTo" => {
                let pts: Vec<Point> = el
                    .children()
                    .filter(|c| c.tag_name().name() == "pt")
                    .filter_map(|p| {
                        let x: f64 = p.attribute("x")?.parse().ok()?;
                        let y: f64 = p.attribute("y")?.parse().ok()?;
                        Some(Point::new(x * sx, y * sy))
                    })
                    .collect();
                if let [c, p] = pts[..] {
                    path.push(PathEl::QuadTo(c, p));
                }
            }
            "cubicBezTo" => {
                let pts: Vec<Point> = el
                    .children()
                    .filter(|c| c.tag_name().name() == "pt")
                    .filter_map(|p| {
                        let x: f64 = p.attribute("x")?.parse().ok()?;
                        let y: f64 = p.attribute("y")?.parse().ok()?;
                        Some(Point::new(x * sx, y * sy))
                    })
                    .collect();
                if let [c1, c2, p] = pts[..] {
                    path.push(PathEl::CurveTo(c1, c2, p));
                }
            }
            "close" => path.push(PathEl::ClosePath),
            _ => {}
        }
    }
    if path.is_empty() {
        None
    } else {
        Some(path)
    }
}

/// A shape's geometry (from its `<p:spPr>`'s `<a:custGeom>` or `<a:prstGeom>`) as an
/// [`Kind`], in its own `0,0` to `w,h` local space. `None` if `spPr` names neither (the shape
/// draws nothing of its own, e.g. a placeholder relying entirely on its inherited style).
fn shape_kind(sp_pr: XmlNode, w: f64, h: f64) -> Option<Kind> {
    if let Some(geom) = sp_pr.children().find(|c| c.tag_name().name() == "custGeom") {
        if let Some(path) = cust_geom_path(geom, w, h) {
            return Some(Kind::Path(path));
        }
    }
    let prst = sp_pr
        .children()
        .find(|c| c.tag_name().name() == "prstGeom")
        .and_then(|g| g.attribute("prst"))?;
    match prst {
        "rect" => Some(Kind::Rect { w, h, radius: 0.0 }),
        "roundRect" => Some(Kind::Rect {
            w,
            h,
            radius: (w.min(h) * 0.08).max(1.0),
        }),
        "ellipse" => Some(Kind::Ellipse {
            rx: w / 2.0,
            ry: h / 2.0,
        }),
        "line" | "straightConnector1" | "bentConnector2" | "curvedConnector2" => {
            let mut p = BezPath::new();
            p.move_to((0.0, 0.0));
            p.line_to((w, h));
            Some(Kind::Path(p))
        }
        _ => Some(Kind::Rect { w, h, radius: 0.0 }),
    }
}

/// Name suffix of text the template draws itself and a slide still needs written out
/// (footer, date, slide number: PowerPoint shows a layout's copies only on slides that have
/// their own). It is part of the non-editable template group.
pub const FOOTER_TEXT_MARK: &str = " [footer]";
/// Name suffix of the template's other fixed text (not a placeholder): part of the
/// non-editable group, and drawn by the layout itself in an exported `.pptx`.
pub const STATIC_TEXT_MARK: &str = " [fixed]";

// --- Text: real runs where the shape has them, a flat kind label where it does not ----------

/// The plain text and formatting of every paragraph in a `<p:txBody>`: the joined text (one
/// line per paragraph) and the [`Run`]s whose style differs from the first run found (which
/// becomes the whole text's own style).
fn text_body(
    tx_body: XmlNode,
    theme: &Theme,
    inh: &RunStyle,
) -> Option<(String, TextStyle, Option<[u8; 4]>)> {
    let mut lines: Vec<String> = Vec::new();
    let mut runs: Vec<(usize, usize, RunStyle)> = Vec::new();
    let mut base: Option<RunStyle> = None;
    let mut offset = 0usize;
    for p in tx_body.children().filter(|c| c.tag_name().name() == "p") {
        let mut line = String::new();
        for r in p
            .children()
            .filter(|c| matches!(c.tag_name().name(), "r" | "fld"))
        {
            let t = r
                .children()
                .find(|c| c.tag_name().name() == "t")
                .and_then(|t| t.text())
                .unwrap_or("");
            let style = merge_style(run_style(r, theme), inh);
            let start = offset + line.len();
            line.push_str(t);
            let end = offset + line.len();
            if base.is_none() {
                base = Some(style.clone());
            }
            if Some(&style) != base.as_ref() {
                runs.push((start, end, style));
            }
        }
        offset += line.len() + 1;
        lines.push(line);
    }
    let text = lines.join("\n");
    if text.trim().is_empty() {
        return None;
    }
    let base = base.unwrap_or_else(|| inh.clone());
    let color = base.color;
    let mut style = TextStyle {
        family: base.family.unwrap_or_default(),
        size: base.size.unwrap_or(18.0),
        weight: base.weight.unwrap_or(400.0),
        italic: base.italic.unwrap_or(false),
        underline: base.underline.unwrap_or(false),
        strike: base.strike.unwrap_or(false),
        ..Default::default()
    };
    style.runs = runs
        .into_iter()
        .map(|(start, end, rs)| Run {
            start,
            end,
            style: rs,
        })
        .collect();
    Some((text, style, color))
}

/// A run (`<a:r>`/`<a:fld>`)'s own formatting, from its `<a:rPr>`.
fn run_style(r: XmlNode, theme: &Theme) -> RunStyle {
    let Some(pr) = r
        .children()
        .find(|c| c.tag_name().name() == "rPr" || c.tag_name().name() == "defRPr")
    else {
        return RunStyle::default();
    };
    let size = pr
        .attribute("sz")
        .and_then(|v| v.parse::<f64>().ok())
        .map(|sz| sz / 100.0 * 96.0 / 72.0);
    let weight = pr.attribute("b").filter(|v| *v == "1").map(|_| 700.0);
    let italic = pr.attribute("i").map(|v| v == "1");
    let underline = pr.attribute("u").map(|v| v != "none");
    let strike = pr.attribute("strike").map(|v| v != "noStrike");
    let color = pr
        .children()
        .find(|c| c.tag_name().name() == "solidFill")
        .and_then(|f| resolve_color_container(f, theme));
    let family = pr
        .children()
        .find(|c| c.tag_name().name() == "latin")
        .and_then(|l| l.attribute("typeface"))
        .filter(|t| !t.is_empty())
        .map(|t| t.to_string());
    RunStyle {
        family,
        size,
        weight,
        italic,
        letter_spacing: None,
        underline,
        strike,
        color,
        baseline: None,
    }
}

/// `base`, with every field it leaves unset taken from `fallback`.
fn merge_style(base: RunStyle, fallback: &RunStyle) -> RunStyle {
    RunStyle {
        family: base.family.or_else(|| fallback.family.clone()),
        size: base.size.or(fallback.size),
        weight: base.weight.or(fallback.weight),
        italic: base.italic.or(fallback.italic),
        letter_spacing: base.letter_spacing.or(fallback.letter_spacing),
        underline: base.underline.or(fallback.underline),
        strike: base.strike.or(fallback.strike),
        color: base.color.or(fallback.color),
        baseline: base.baseline.or(fallback.baseline),
    }
}

/// The level-1 default run style a `<a:lstStyle>`-like container (a text body's `lstStyle`, or
/// a `txStyles` entry such as `titleStyle`) declares.
fn lvl1_style(container: XmlNode, theme: &Theme) -> RunStyle {
    container
        .children()
        .find(|c| c.tag_name().name() == "lvl1pPr")
        .map(|l| run_style(l, theme))
        .unwrap_or_default()
}

fn own_list_style(shape: XmlNode, theme: &Theme) -> RunStyle {
    shape
        .children()
        .find(|c| c.tag_name().name() == "txBody")
        .and_then(|t| t.children().find(|c| c.tag_name().name() == "lstStyle"))
        .map(|l| lvl1_style(l, theme))
        .unwrap_or_default()
}

/// Fill in `theme`'s master text styles from the slide master's XML.
fn load_master_styles(theme: &mut Theme, master: &XmlDoc) {
    let tx = |name: &str, theme: &Theme| {
        master
            .descendants()
            .find(|n| n.tag_name().name() == name)
            .map(|n| lvl1_style(n, theme))
            .unwrap_or_default()
    };
    theme.tx_styles = [
        tx("titleStyle", theme),
        tx("bodyStyle", theme),
        tx("otherStyle", theme),
    ];
    let mut found = Vec::new();
    let mut anchors = Vec::new();
    let mut xfrms = Vec::new();
    for sp in master.descendants().filter(|n| n.tag_name().name() == "sp") {
        if let Some((kind, idx)) = ph_key(sp) {
            found.push((kind, idx, own_list_style(sp, theme)));
            if let Some(a) = own_anchor(sp) {
                anchors.push((kind, idx, a));
            }
            if let Some(x) = own_xfrm(sp) {
                xfrms.push((kind, idx, x));
            }
        }
    }
    theme.master_ph = found;
    theme.master_anchor = anchors;
    theme.master_xfrm = xfrms;
}

/// The vertical anchor (`t`, `ctr`, `b`, ...) a shape's own `<a:bodyPr>` sets.
fn own_anchor(shape: XmlNode) -> Option<String> {
    shape
        .children()
        .find(|c| c.tag_name().name() == "txBody")?
        .children()
        .find(|c| c.tag_name().name() == "bodyPr")?
        .attribute("anchor")
        .map(|a| a.to_string())
}

/// A shape's vertical anchor: its own, else the master's for a placeholder of the same kind.
fn text_anchor(
    shape: XmlNode,
    ph: Option<(PlaceholderKind, Option<u32>)>,
    theme: &Theme,
) -> Option<String> {
    own_anchor(shape).or_else(|| {
        let (k, i) = ph?;
        theme
            .master_anchor
            .iter()
            .find(|(mk, mi, _)| *mk == k && *mi == i)
            .or_else(|| theme.master_anchor.iter().find(|(mk, _, _)| *mk == k))
            .map(|(_, _, a)| a.clone())
    })
}

/// How far down inside a box `h` high a text `text_h` high starts, for a vertical `anchor`
/// (the template centres or bottom-aligns many fields; a text node itself is top-aligned).
fn anchor_offset(anchor: Option<&str>, h: f64, text_h: f64) -> f64 {
    let room = (h - text_h).max(0.0);
    match anchor {
        Some("ctr") => room / 2.0,
        Some("b") => room,
        _ => 0.0,
    }
}

/// The text style a placeholder inherits: its own list style, then the master's placeholder of
/// the same kind, then the master's text styles for that kind.
fn inherited_style(shape: XmlNode, ph: (PlaceholderKind, Option<u32>), theme: &Theme) -> RunStyle {
    let mut st = own_list_style(shape, theme);
    let m = theme
        .master_ph
        .iter()
        .find(|(k, i, _)| *k == ph.0 && *i == ph.1)
        .or_else(|| theme.master_ph.iter().find(|(k, _, _)| *k == ph.0));
    if let Some((_, _, ms)) = m {
        st = merge_style(st, ms);
    }
    let tx = match ph.0 {
        PlaceholderKind::Title => &theme.tx_styles[0],
        PlaceholderKind::Body => &theme.tx_styles[1],
        _ => &theme.tx_styles[2],
    };
    merge_style(st, tx)
}

// --- Shapes: every `<p:sp>`/`<p:pic>`/`<p:grpSp>` a layout or master's `<p:spTree>` draws ----

/// One shape a `<p:spTree>` draws directly (not a group's grandchildren; `grp_shapes` flattens
/// those by recursing with an accumulated transform).
#[derive(Clone, Copy)]
struct SpTreeShape<'a, 'i> {
    node: XmlNode<'a, 'i>,
    tag: &'static str,
}

/// The `<p:sp>`, `<p:pic>`, `<p:cxnSp>` and `<p:grpSp>` children a `<p:spTree>` draws directly,
/// in document order (the order they are painted in).
fn sp_tree_shapes<'a, 'i>(sp_tree: XmlNode<'a, 'i>) -> Vec<SpTreeShape<'a, 'i>> {
    sp_tree
        .children()
        .filter_map(|c| {
            let tag = match c.tag_name().name() {
                "sp" => "sp",
                "pic" => "pic",
                "cxnSp" => "sp",
                "grpSp" => "grpSp",
                _ => return None,
            };
            Some(SpTreeShape { node: c, tag })
        })
        .collect()
}

/// `<p:ph>`'s (kind, idx) if `shape` is a placeholder, so the master's copy of one the layout
/// also defines can be skipped (the layout's own position and content win).
/// The `<p:ph type idx>` of `shape` as written, for a [`Placeholder`] (type empty when
/// untyped).
fn ph_raw(shape: XmlNode) -> Option<(String, Option<u32>)> {
    let ph = shape.descendants().find(|n| n.tag_name().name() == "ph")?;
    Some((
        ph.attribute("type").unwrap_or("").to_string(),
        ph.attribute("idx").and_then(|v| v.parse().ok()),
    ))
}

fn ph_key(shape: XmlNode) -> Option<(PlaceholderKind, Option<u32>)> {
    let ph = shape.descendants().find(|n| n.tag_name().name() == "ph")?;
    Some((
        PlaceholderKind::from_ph_type(ph.attribute("type")),
        ph.attribute("idx").and_then(|v| v.parse().ok()),
    ))
}

/// A shape's own `<a:xfrm>` (direct child of its `<p:spPr>`/`<p:grpSpPr>`, not any descendant's
/// — important for a group, whose children have their own): position, size and clockwise
/// rotation in degrees.
fn own_xfrm(shape: XmlNode) -> Option<Xfrm> {
    let pr = shape
        .children()
        .find(|c| matches!(c.tag_name().name(), "spPr" | "grpSpPr"))?;
    let xfrm = pr.children().find(|c| c.tag_name().name() == "xfrm")?;
    let off = xfrm.children().find(|c| c.tag_name().name() == "off")?;
    let ext = xfrm.children().find(|c| c.tag_name().name() == "ext")?;
    let x: f64 = off.attribute("x")?.parse().ok()?;
    let y: f64 = off.attribute("y")?.parse().ok()?;
    let cx: f64 = ext.attribute("cx")?.parse().ok()?;
    let cy: f64 = ext.attribute("cy")?.parse().ok()?;
    let rot = xfrm
        .attribute("rot")
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(0.0)
        / 60_000.0;
    Some((
        emu_to_px(x),
        emu_to_px(y),
        emu_to_px(cx),
        emu_to_px(cy),
        rot,
    ))
}

/// What a shape resolves to render as: its own fill/stroke if it names one, else the theme
/// colour its style reference points at, else (for a placeholder with nothing of its own) a
/// flat colour by kind, so an empty placeholder is still legible.
fn shape_style(shape: XmlNode, theme: &Theme, w: f64, h: f64) -> Style {
    let sp_pr = shape.children().find(|c| c.tag_name().name() == "spPr");
    let (fill, fill_named) = sp_pr
        .map(|p| fill_in(p, theme, w, h))
        .unwrap_or((None, false));
    let fill = fill.or_else(|| {
        if fill_named {
            None
        } else {
            style_ref_color(shape, theme, "fillRef").map(Paint::Solid)
        }
    });
    let ln = sp_pr.and_then(|p| p.children().find(|c| c.tag_name().name() == "ln"));
    let mut stroke = ln.and_then(|ln| stroke_in(ln, theme, w, h));
    if stroke.is_none()
        && !ln.is_some_and(|l| l.children().any(|c| c.tag_name().name() == "noFill"))
    {
        // No colour of its own: the one its style reference (`<a:lnRef>`) names, at the
        // line's own width if it gives one.
        if let Some(color) = style_ref_color(shape, theme, "lnRef") {
            let width = ln
                .and_then(|l| l.attribute("w"))
                .and_then(|v| v.parse::<f64>().ok())
                .map(emu_to_px)
                .unwrap_or(1.0)
                .max(0.5);
            stroke = Some(Stroke {
                paint: Paint::Solid(color),
                width,
                join: Join::Miter,
                cap: Cap::Butt,
                miter_limit: 4.0,
                dash: None,
            });
        }
    }
    match (fill, stroke) {
        (None, None) => Style::default(),
        (fill, stroke) => Style {
            fill,
            stroke,
            ..Default::default()
        },
    }
}

/// Render one shape (and, if it is a group, its children, flattened with their transforms
/// baked in) onto `nodes[0]`, the preview's root group.
#[allow(clippy::too_many_arguments)]
fn render_shape(
    s: SpTreeShape,
    accum: Affine,
    zip: &mut Pptx,
    part_rels: &HashMap<String, String>,
    theme: &Theme,
    ed: &mut Editor,
    nodes: &mut Vec<Node>,
    root_id: ObjId,
    skip: &[(PlaceholderKind, Option<u32>)],
) {
    let name = s
        .node
        .descendants()
        .find(|n| n.tag_name().name() == "cNvPr")
        .and_then(|n| n.attribute("name"))
        .filter(|n| !n.is_empty())
        .unwrap_or("Shape")
        .to_string();

    if s.tag == "grpSp" {
        // A group's own xfrm maps its children's coordinate space (chOff/chExt) into its
        // parent's (off/ext); apply that, then recurse flattened (children land directly
        // under the preview's root, their own transform already carrying the group's).
        let pr = s.node.children().find(|c| c.tag_name().name() == "grpSpPr");
        let xfrm = pr.and_then(|p| p.children().find(|c| c.tag_name().name() == "xfrm"));
        let Some(xfrm) = xfrm else { return };
        let get = |tag: &str, attr: &str| -> Option<f64> {
            xfrm.children()
                .find(|c| c.tag_name().name() == tag)?
                .attribute(attr)?
                .parse()
                .ok()
        };
        let (Some(ox), Some(oy), Some(ex), Some(ey)) = (
            get("off", "x"),
            get("off", "y"),
            get("ext", "cx"),
            get("ext", "cy"),
        ) else {
            return;
        };
        let (cox, coy, cex, cey) = (
            get("chOff", "x").unwrap_or(0.0),
            get("chOff", "y").unwrap_or(0.0),
            get("chExt", "cx").unwrap_or(ex),
            get("chExt", "cy").unwrap_or(ey),
        );
        let (sx, sy) = (
            if cex.abs() > 1e-6 { ex / cex } else { 1.0 },
            if cey.abs() > 1e-6 { ey / cey } else { 1.0 },
        );
        let t = Affine::translate((emu_to_px(ox), emu_to_px(oy)))
            * Affine::scale_non_uniform(sx, sy)
            * Affine::translate((-emu_to_px(cox), -emu_to_px(coy)));
        let child_accum = accum * t;
        for child in sp_tree_shapes(s.node) {
            render_shape(
                child,
                child_accum,
                zip,
                part_rels,
                theme,
                ed,
                nodes,
                root_id,
                skip,
            );
        }
        return;
    }

    // A placeholder with no position of its own sits where the master puts it.
    let own = own_xfrm(s.node).or_else(|| {
        let (k, i) = ph_key(s.node)?;
        theme
            .master_xfrm
            .iter()
            .find(|(mk, mi, _)| *mk == k && *mi == i)
            .or_else(|| theme.master_xfrm.iter().find(|(mk, _, _)| *mk == k))
            .map(|(_, _, x)| *x)
    });
    let Some((x, y, w, h, rot)) = own else {
        return;
    };
    // A straight line has no thickness on one axis (a horizontal rule is `cy="0"`); only a
    // shape with no extent at all, or a negative one, is skipped.
    let is_line = s.node.tag_name().name() == "cxnSp"
        || s.node
            .descendants()
            .any(|n| n.tag_name().name() == "prstGeom" && n.attribute("prst") == Some("line"));
    if w < 0.0 || h < 0.0 || (w == 0.0 && h == 0.0) || ((w == 0.0 || h == 0.0) && !is_line) {
        return;
    }
    let ph = ph_key(s.node);
    if let Some(k) = ph {
        if skip.contains(&k) {
            return;
        }
    }
    let local = Affine::translate((x + w / 2.0, y + h / 2.0))
        * Affine::rotate(rot.to_radians())
        * Affine::translate((-w / 2.0, -h / 2.0));
    let transform = accum * local;

    if s.tag == "pic" {
        let rid = s
            .node
            .descendants()
            .find(|n| n.tag_name().name() == "blip")
            .and_then(|b| {
                b.attribute((
                    "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
                    "embed",
                ))
                .or_else(|| b.attribute("embed"))
            });
        let image = rid
            .and_then(|r| part_rels.get(r))
            .and_then(|path| {
                zip.by_name(path).ok().map(|mut f| {
                    let mut buf = Vec::new();
                    let _ = f.read_to_end(&mut buf);
                    buf
                })
            })
            .and_then(|bytes| crate::image_import::decode_image(&bytes).ok());
        if let Some(image) = image {
            add_child(
                nodes,
                root_id,
                Node::new(ed.doc.alloc_id(), Kind::Image { w, h, image }).with_transform(transform),
                &name,
            );
        }
        return;
    }

    let style = shape_style(s.node, theme, w, h);
    let sp_pr = s.node.children().find(|c| c.tag_name().name() == "spPr");
    let kind = sp_pr.and_then(|p| shape_kind(p, w, h));
    let has_shape = kind.is_some() || style.fill.is_some() || style.stroke.is_some();
    if has_shape {
        let kind = kind.unwrap_or(Kind::Rect { w, h, radius: 0.0 });
        add_child(
            nodes,
            root_id,
            Node::new(ed.doc.alloc_id(), kind)
                .with_transform(transform)
                .with_style(style),
            &name,
        );
    }

    let tx_body = s.node.children().find(|c| c.tag_name().name() == "txBody");
    let inh = ph
        .map(|k| inherited_style(s.node, k, theme))
        .unwrap_or_default();
    let text = tx_body.and_then(|t| text_body(t, theme, &inh));
    match text {
        Some((text, mut style, color)) => {
            if style.family.is_empty() {
                style.family = theme.minor_font.clone();
            }
            // A title/body placeholder's text on a layout is its prompt ("Click to edit ..."):
            // the box starts empty and shows the prompt greyed until something is typed.
            let editable_ph = matches!(
                ph,
                Some((PlaceholderKind::Title | PlaceholderKind::Body, _))
            );
            let marker = match ph {
                Some((
                    PlaceholderKind::Footer | PlaceholderKind::Date | PlaceholderKind::SlideNumber,
                    _,
                )) => FOOTER_TEXT_MARK,
                None => STATIC_TEXT_MARK,
                _ => "",
            };
            let text_h = oxi_text::layout(&text, &style, Some(w)).height;
            let dy = anchor_offset(text_anchor(s.node, ph, theme).as_deref(), h, text_h);
            let mut node = Node::new(
                ed.doc.alloc_id(),
                Kind::Text {
                    text: if editable_ph {
                        String::new()
                    } else {
                        text.clone()
                    },
                    style,
                    width: Some(w),
                },
            )
            .with_transform(transform * Affine::translate((0.0, dy)))
            .with_style(Style::fill(color.unwrap_or([30, 30, 30, 255])));
            if editable_ph {
                let (kind, idx) = ph_raw(s.node).unwrap_or_default();
                node.placeholder = Some(Placeholder {
                    kind,
                    idx,
                    prompt: text.lines().next().unwrap_or("").to_string(),
                });
            }
            add_child(nodes, root_id, node, &format!("{name} text{marker}"));
        }
        None if !has_shape
            && matches!(
                ph,
                Some((PlaceholderKind::Title | PlaceholderKind::Body, _))
            ) =>
        {
            // An empty title/body placeholder: no visible shape, but an empty text box that
            // carries the template's text style, so text typed into it (and the exported
            // pptx's box) takes that style.
            let mut style = TextStyle {
                family: inh.family.clone().unwrap_or_default(),
                size: inh.size.unwrap_or(18.0),
                weight: inh.weight.unwrap_or(400.0),
                italic: inh.italic.unwrap_or(false),
                underline: inh.underline.unwrap_or(false),
                strike: inh.strike.unwrap_or(false),
                ..Default::default()
            };
            if style.family.is_empty() {
                style.family = theme.minor_font.clone();
            }
            let prompt = match ph {
                Some((PlaceholderKind::Title, _)) => "Click to add title",
                _ => "Click to add text",
            };
            let text_h = oxi_text::layout(prompt, &style, Some(w)).height;
            let dy = anchor_offset(text_anchor(s.node, ph, theme).as_deref(), h, text_h);
            let mut node = Node::new(
                ed.doc.alloc_id(),
                Kind::Text {
                    text: String::new(),
                    style,
                    width: Some(w),
                },
            )
            .with_transform(transform * Affine::translate((0.0, dy)))
            .with_style(Style::fill(inh.color.unwrap_or([30, 30, 30, 255])));
            let (kind, idx) = ph_raw(s.node).unwrap_or_default();
            node.placeholder = Some(Placeholder {
                kind,
                idx,
                prompt: prompt.to_string(),
            });
            add_child(nodes, root_id, node, &format!("{name} text"));
        }
        None => {}
    }
}

/// Read the slide size and every built-in layout's name and placeholders, without importing
/// any slide content.
pub fn pptx_info(data: &[u8]) -> Result<PptxInfo, PptxImportError> {
    let mut zip = open(data)?;

    let pres_xml = read_part(&mut zip, "ppt/presentation.xml")?;
    let pres_doc = XmlDoc::parse(&pres_xml).map_err(|e| PptxImportError::Xml(e.to_string()))?;
    let sld_sz = pres_doc
        .descendants()
        .find(|n| n.tag_name().name() == "sldSz")
        .ok_or(PptxImportError::Missing("a slide size"))?;
    let cx: f64 = sld_sz
        .attribute("cx")
        .and_then(|v| v.parse().ok())
        .ok_or(PptxImportError::Missing("a slide size"))?;
    let cy: f64 = sld_sz
        .attribute("cy")
        .and_then(|v| v.parse().ok())
        .ok_or(PptxImportError::Missing("a slide size"))?;
    let slide_size = (emu_to_px(cx), emu_to_px(cy));

    let master = master_placeholders(&mut zip);

    let mut layout_paths: Vec<String> = (0..zip.len())
        .filter_map(|i| zip.by_index(i).ok().map(|f| f.name().to_string()))
        .filter(|n| n.starts_with("ppt/slideLayouts/slideLayout") && n.ends_with(".xml"))
        .collect();
    layout_paths.sort_by_key(|p| layout_number(p));

    let layouts = layout_paths
        .iter()
        .map(|p| parse_layout(&read_part(&mut zip, p)?, &master))
        .collect::<Result<Vec<_>, _>>()?;
    if layouts.is_empty() {
        return Err(PptxImportError::NoLayouts);
    }

    Ok(PptxInfo {
        slide_size,
        layouts,
    })
}

/// A finished preview import.
#[derive(Debug)]
pub struct PptxLayoutPreview {
    /// The group holding the preview.
    pub root: ObjId,
    /// The slide size in document units.
    pub size: (f64, f64),
    /// The document page the preview landed on.
    pub page: usize,
    /// What to repaint.
    pub dirty: Option<Rect>,
}

/// Import an editable preview of `info.layouts[layout_index]`, as close to how it actually
/// looks as this module can manage: every shape the layout and its slide master draw (see the
/// module docs), as a new group at the top of `parent`, on a document page of its own. An
/// empty document takes the slide's size as its page size; any other document gets the
/// preview as a new page after its last one, at the document's own page size.
pub fn import_pptx_layout_preview(
    ed: &mut Editor,
    parent: ObjId,
    data: &[u8],
    info: &PptxInfo,
    layout_index: usize,
) -> Result<PptxLayoutPreview, PptxImportError> {
    import_layout(ed, parent, data, info, layout_index, Mode::New)
}

/// Where an imported layout goes.
enum Mode {
    /// A page of its own (the document's first, if it is empty).
    New,
    /// Like `New`, in a scratch document: the template package is not captured.
    Scratch,
    /// An existing page, replacing the design on it (see [`set_page_design`]).
    Replace {
        page: usize,
        /// The old design's objects to remove.
        remove: Vec<ObjId>,
        /// Text typed into the old design's placeholders (type, idx, text), carried over to
        /// the new design's placeholders of the same kind.
        texts: Vec<(String, Option<u32>, String)>,
    },
}

fn import_layout(
    ed: &mut Editor,
    parent: ObjId,
    data: &[u8],
    info: &PptxInfo,
    layout_index: usize,
    mode: Mode,
) -> Result<PptxLayoutPreview, PptxImportError> {
    let layout = info
        .layouts
        .get(layout_index)
        .ok_or(PptxImportError::NoSuchLayout(
            layout_index,
            info.layouts.len(),
        ))?;

    let mut zip = open(data)?;
    let mut layout_paths: Vec<String> = (0..zip.len())
        .filter_map(|i| zip.by_index(i).ok().map(|f| f.name().to_string()))
        .filter(|n| n.starts_with("ppt/slideLayouts/slideLayout") && n.ends_with(".xml"))
        .collect();
    layout_paths.sort_by_key(|p| layout_number(p));
    let layout_path = layout_paths.get(layout_index).cloned();

    let template = if matches!(mode, Mode::New) {
        capture_template(&mut zip)
    } else {
        None
    };
    // The master the layout belongs to (its own relationship), else the first.
    let master_path_owned = layout_path
        .as_deref()
        .and_then(|p| {
            rels_for(&mut zip, p)
                .into_values()
                .find(|t| t.starts_with("ppt/slideMasters/"))
        })
        .unwrap_or_else(|| "ppt/slideMasters/slideMaster1.xml".to_string());
    let master_path = master_path_owned.as_str();
    let theme = rels_for(&mut zip, master_path)
        .values()
        .find(|p| p.contains("theme"))
        .cloned()
        .or_else(|| Some("ppt/theme/theme1.xml".to_string()))
        .and_then(|p| read_part(&mut zip, &p).ok())
        .map(|xml| parse_theme(&xml))
        .unwrap_or_default();

    let master_xml = read_part(&mut zip, master_path).ok();
    let master_doc = master_xml
        .as_deref()
        .and_then(|xml| XmlDoc::parse(xml).ok());
    let layout_xml = layout_path
        .as_deref()
        .and_then(|p| read_part(&mut zip, p).ok());
    let layout_doc = layout_xml
        .as_deref()
        .and_then(|xml| XmlDoc::parse(xml).ok());
    let mut theme = theme;
    if let Some(m) = master_doc.as_ref() {
        load_master_styles(&mut theme, m);
    }
    let master_rels = rels_for(&mut zip, master_path);
    let layout_rels = layout_path
        .as_deref()
        .map(|p| rels_for(&mut zip, p))
        .unwrap_or_default();

    let old = ed.doc.page();
    let blank = ed
        .doc
        .roots()
        .iter()
        .all(|r| ed.doc.node(*r).is_none_or(|n| n.kind.children().is_empty()));
    let (sw, sh) = info.slide_size;
    let (page, index) = match &mode {
        Mode::Replace { page, .. } => (old, *page),
        Mode::New | Mode::Scratch if blank => (
            Page {
                width: sw,
                height: sh,
                count: 1,
                ..old
            },
            0,
        ),
        Mode::New | Mode::Scratch => (
            Page {
                count: old.count + 1,
                ..old
            },
            old.count as usize,
        ),
    };
    let at = page.rect_of(index);
    let origin = at.origin();

    let root_id = ed.doc.alloc_id();
    let mut root = Node::new(root_id, Kind::Group { children: vec![] })
        .with_transform(Affine::translate((origin.x, origin.y)));
    root.name = Some(layout.name.clone());
    let mut nodes = vec![root];

    let (w, h) = info.slide_size;
    let layout_csld = layout_doc
        .as_ref()
        .and_then(|d| d.descendants().find(|n| n.tag_name().name() == "cSld"));
    let master_csld = master_doc
        .as_ref()
        .and_then(|d| d.descendants().find(|n| n.tag_name().name() == "cSld"));
    let bg = layout_csld
        .and_then(|c| background_fill(c, &theme, w, h))
        .or_else(|| master_csld.and_then(|c| background_fill(c, &theme, w, h)));
    add_child(
        &mut nodes,
        root_id,
        Node::new(ed.doc.alloc_id(), Kind::Rect { w, h, radius: 0.0 }).with_style(match bg {
            Some(paint) => Style {
                fill: Some(paint),
                ..Default::default()
            },
            None => Style::fill([245, 245, 245, 255]),
        }),
        "Background",
    );

    // A layout shows its own placeholders only: the master's placeholders define defaults
    // (position, text style) for them but are not drawn on a layout themselves.
    let layout_sp_tree =
        layout_csld.and_then(|c| c.children().find(|n| n.tag_name().name() == "spTree"));
    let master_sp_tree =
        master_csld.and_then(|c| c.children().find(|n| n.tag_name().name() == "spTree"));
    let master_ph_keys: Vec<_> = master_sp_tree
        .map(|t| sp_tree_shapes(t))
        .unwrap_or_default()
        .iter()
        .filter_map(|s| ph_key(s.node))
        .collect();

    if let Some(tree) = master_sp_tree {
        for shape in sp_tree_shapes(tree) {
            render_shape(
                shape,
                Affine::IDENTITY,
                &mut zip,
                &master_rels,
                &theme,
                ed,
                &mut nodes,
                root_id,
                &master_ph_keys,
            );
        }
    }
    if let Some(tree) = layout_sp_tree {
        for shape in sp_tree_shapes(tree) {
            render_shape(
                shape,
                Affine::IDENTITY,
                &mut zip,
                &layout_rels,
                &theme,
                ed,
                &mut nodes,
                root_id,
                &[],
            );
        }
    }

    let count = ed
        .doc
        .node(parent)
        .ok_or(DocError::NoSuchNode(parent))?
        .kind
        .children()
        .len();
    // Everything the template draws goes in one group, to be treated as non-editable, including
    // its fixed text and the footer, date and slide-number text; the text fields (title, body,
    // ...) stay outside it, each its own object at the page's own position, so they are edited
    // (and exported) as ordinary text boxes.
    let mut texts: Vec<Node> = Vec::new();
    let mut kept: Vec<Node> = Vec::with_capacity(nodes.len());
    for n in nodes {
        let fixed = n
            .name
            .as_deref()
            .is_some_and(|nm| nm.ends_with(FOOTER_TEXT_MARK) || nm.ends_with(STATIC_TEXT_MARK));
        if matches!(n.kind, Kind::Text { .. }) && !fixed {
            texts.push(n);
        } else {
            kept.push(n);
        }
    }
    if let Kind::Group { children } = &mut kept[0].kind {
        children.retain(|c| !texts.iter().any(|t| t.id == *c));
    }
    kept[0].name = Some(format!("{} (template, non-editable)", layout.name));
    kept[0].locked = true;
    let mut cmds = Vec::new();
    // The group goes at the bottom when it replaces a design (the page's own objects stay above
    // it), at the top of a new page.
    let (group_index, mut text_index) = match &mode {
        Mode::New | Mode::Scratch => {
            cmds.push(Command::SetPage(page));
            (count, count + 1)
        }
        Mode::Replace {
            remove,
            texts: old_texts,
            ..
        } => {
            // Typed text moves into the new design's placeholders of the same kind.
            let mut unused: Vec<&(String, Option<u32>, String)> = old_texts.iter().collect();
            for t in texts.iter_mut() {
                let Some(ph) = t.placeholder.clone() else {
                    continue;
                };
                let pos = unused
                    .iter()
                    .position(|(k, i, _)| kind_of(k) == kind_of(&ph.kind) && *i == ph.idx)
                    .or_else(|| {
                        unused
                            .iter()
                            .position(|(k, _, _)| kind_of(k) == kind_of(&ph.kind))
                    });
                if let (Some(pos), Kind::Text { text, .. }) = (pos, &mut t.kind) {
                    *text = unused.remove(pos).2.clone();
                }
            }
            let removed_here = remove
                .iter()
                .filter(|r| ed.doc.node(**r).is_some_and(|n| n.parent == Some(parent)))
                .count();
            cmds.extend(remove.iter().map(|id| Command::Remove { id: *id }));
            (0, count - removed_here + 1)
        }
    };
    cmds.push(Command::Add {
        parent: Some(parent),
        index: group_index,
        subtree: SubTree { nodes: kept },
    });
    for mut t in texts {
        t.parent = None;
        t.transform = Affine::translate((origin.x, origin.y)) * t.transform;
        cmds.push(Command::Add {
            parent: Some(parent),
            index: text_index,
            subtree: SubTree::single(t),
        });
        text_index += 1;
    }
    let dirty = ed.exec(Command::Batch(cmds))?;

    // The new group links to the layout it came from. The old design's links stay: undo
    // brings that group back, and a link to an id that is gone is harmless.
    if let (Mode::Replace { .. }, Some(path), Some(existing)) =
        (&mode, layout_path.clone(), ed.doc.template())
    {
        let mut tpl = existing.clone();
        tpl.links.push((root_id, path));
        ed.doc.set_template(Some(tpl));
    }

    // Keep the template's own slide designs with the document, and note which one this slide
    // came from. The same template imported again just adds a link; a different one replaces
    // the old (its earlier slides then fall back to its first layout on export).
    if let Some(mut tpl) = template {
        if let Some(path) = layout_path.clone() {
            let link = (root_id, path);
            match ed.doc.template() {
                Some(existing) if existing.same_package(&tpl) => {
                    let mut merged = existing.clone();
                    merged.links.push(link);
                    ed.doc.set_template(Some(merged));
                }
                _ => {
                    tpl.links.push(link);
                    ed.doc.set_template(Some(tpl));
                }
            }
        }
    }

    Ok(PptxLayoutPreview {
        root: root_id,
        size: info.slide_size,
        page: index,
        dirty: dirty.map(|d| d.union(ed.doc.page().span())),
    })
}

// --- Designs for more pages: the kept template package, used again -------------------------

/// A readable `.pptx` holding only the document's template package (its masters, layouts,
/// themes and media) and no slides, at slide size `size` (pixels), so the layout importer can
/// run on it exactly as it does on a file from disk.
fn template_package_bytes(tpl: &Template, size: (f64, f64)) -> Option<Vec<u8>> {
    use std::fmt::Write as _;
    use std::io::Write as _;
    let emu = |px: f64| (px * 9525.0).round() as i64;
    let mut ct = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>",
    );
    for p in tpl.parts.iter().filter(|p| !p.path.ends_with(".rels")) {
        let _ = write!(
            ct,
            "<Override PartName=\"/{}\" ContentType=\"{}\"/>",
            p.path, p.content_type
        );
    }
    ct.push_str("</Types>");
    let mut ids = String::new();
    let mut rels = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
    );
    for (i, m) in tpl.masters.iter().enumerate() {
        let _ = write!(ids, "<p:sldMasterId id=\"{}\" r:id=\"rIdM{i}\"/>", m.id);
        let _ = write!(
            rels,
            "<Relationship Id=\"rIdM{i}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster\" Target=\"{}\"/>",
            m.path.strip_prefix("ppt/").unwrap_or(&m.path)
        );
    }
    rels.push_str("</Relationships>");
    let pres = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><p:presentation xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"><p:sldMasterIdLst>{ids}</p:sldMasterIdLst><p:sldSz cx=\"{}\" cy=\"{}\"/></p:presentation>",
        emu(size.0).max(1),
        emu(size.1).max(1)
    );
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    // An in-memory package that is only read straight back: no compression (the images in it
    // are compressed already, and squeezing them again is where the time would go).
    let opts =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut put = |name: &str, data: &[u8]| -> Option<()> {
        zip.start_file(name, opts).ok()?;
        zip.write_all(data).ok()
    };
    put("[Content_Types].xml", ct.as_bytes())?;
    put("ppt/presentation.xml", pres.as_bytes())?;
    put("ppt/_rels/presentation.xml.rels", rels.as_bytes())?;
    for p in &tpl.parts {
        put(&p.path, &p.data)?;
    }
    zip.finish().ok().map(|c| c.into_inner())
}

/// A picture of each of the document's template designs (name and PNG, `width` pixels wide),
/// each as a new page of that design would start: the template's shapes and its placeholder
/// prompts. Empty without a template.
pub fn template_design_previews(doc: &oxi_doc::Document, width: u32) -> Vec<(String, Vec<u8>)> {
    let Some(tpl) = doc.template() else {
        return Vec::new();
    };
    let pg = doc.page();
    template_package_bytes(tpl, (pg.width, pg.height))
        .and_then(|bytes| pptx_design_previews(&bytes, width).ok())
        .unwrap_or_default()
}

/// The same pictures for the designs of a `.pptx` file (a template about to be imported).
pub fn pptx_design_previews(
    data: &[u8],
    width: u32,
) -> Result<Vec<(String, Vec<u8>)>, PptxImportError> {
    let info = pptx_info(data)?;
    let dpi = 96.0 * f64::from(width.max(16)) / info.slide_size.0.max(1.0);
    let render = |i: usize| -> Vec<u8> {
        let mut scratch = Editor::new();
        let layer = scratch.doc.roots()[0];
        let mut png = Vec::new();
        if import_layout(&mut scratch, layer, data, &info, i, Mode::Scratch).is_ok() {
            let opts = crate::png_export::PngOptions {
                dpi,
                background: crate::png_export::Background::White,
                area: Some(scratch.doc.page().rect_of(0)),
            };
            if crate::png_export::export_png(&scratch.doc, &opts, &mut png).is_err() {
                png.clear();
            }
        }
        png
    };
    // Each design is drawn in a document of its own, so they can be drawn side by side.
    let n = info.layouts.len();
    let threads = std::thread::available_parallelism()
        .map_or(1, |t| t.get())
        .min(n)
        .max(1);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut pngs: Vec<(usize, Vec<u8>)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if i >= n {
                            break;
                        }
                        done.push((i, render(i)));
                    }
                    done
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap_or_default())
            .collect()
    });
    pngs.sort_by_key(|(i, _)| *i);
    Ok(info
        .layouts
        .iter()
        .zip(pngs)
        .map(|(l, (_, png))| (l.name.clone(), png))
        .collect())
}

/// The names of the document's template designs, in the template's own order (empty without a
/// template).
pub fn template_design_names(doc: &oxi_doc::Document) -> Vec<String> {
    let Some(tpl) = doc.template() else {
        return Vec::new();
    };
    let page = doc.page();
    template_package_bytes(tpl, (page.width, page.height))
        .and_then(|b| pptx_info(&b).ok())
        .map(|i| i.layouts.into_iter().map(|l| l.name).collect())
        .unwrap_or_default()
}

/// The layout (index into the template's layouts) and the objects of the design a page carries:
/// its linked template groups.
fn page_design(doc: &oxi_doc::Document, page: usize) -> (Option<usize>, Vec<ObjId>) {
    let Some(tpl) = doc.template() else {
        return (None, Vec::new());
    };
    let items = doc.page_items().into_iter().nth(page).unwrap_or_default();
    let groups: Vec<ObjId> = items
        .into_iter()
        .filter(|id| tpl.layout_of(*id).is_some())
        .collect();
    let layout = groups
        .iter()
        .find_map(|g| tpl.layout_of(*g))
        .and_then(|p| tpl.layouts.iter().position(|l| l == p));
    (layout, groups)
}

/// Which of the template's designs page `page` carries (index into [`template_design_names`]).
pub fn page_design_index(doc: &oxi_doc::Document, page: usize) -> Option<usize> {
    page_design(doc, page).0
}

fn kind_of(raw: &str) -> PlaceholderKind {
    PlaceholderKind::from_ph_type(if raw.is_empty() { None } else { Some(raw) })
}

/// Put template design `layout_index` on page `page`: the page's old design (its locked template
/// group, and its placeholders, with any text typed into them carried over to the new design's
/// placeholders of the same kind) is replaced; anything else on the page stays, above the new
/// design. One undo step.
pub fn set_page_design(
    ed: &mut Editor,
    page: usize,
    layout_index: usize,
) -> Result<Option<Rect>, PptxImportError> {
    let (_, groups) = page_design(&ed.doc, page);
    let parent = groups
        .first()
        .and_then(|g| ed.doc.node(*g).and_then(|n| n.parent))
        .or_else(|| ed.doc.roots().first().copied());
    apply_design(ed, page, layout_index, groups, parent)
}

fn apply_design(
    ed: &mut Editor,
    page: usize,
    layout_index: usize,
    groups: Vec<ObjId>,
    parent: Option<ObjId>,
) -> Result<Option<Rect>, PptxImportError> {
    let tpl = ed
        .doc
        .template()
        .ok_or(PptxImportError::NoTemplate)?
        .clone();
    let parent = parent.ok_or(DocError::NoSuchNode(ObjId(0)))?;
    let pg = ed.doc.page();
    let bytes = template_package_bytes(&tpl, (pg.width, pg.height))
        .ok_or_else(|| PptxImportError::Zip("template package".into()))?;
    let info = pptx_info(&bytes)?;
    let new_kinds: Vec<PlaceholderKind> = info
        .layouts
        .get(layout_index)
        .ok_or(PptxImportError::NoSuchLayout(
            layout_index,
            info.layouts.len(),
        ))?
        .placeholders
        .iter()
        .map(|p| p.kind)
        .collect();

    // The page's own placeholder boxes: empty ones go (the new design brings its own); ones
    // with text go only if the new design has a placeholder of that kind to take the text.
    let items = ed
        .doc
        .page_items()
        .into_iter()
        .nth(page)
        .unwrap_or_default();
    let mut remove = groups;
    let mut texts = Vec::new();
    for id in items {
        let Some(n) = ed.doc.node(id) else { continue };
        let (Some(ph), Kind::Text { text, .. }) = (&n.placeholder, &n.kind) else {
            continue;
        };
        if text.is_empty() {
            remove.push(id);
        } else if new_kinds.contains(&kind_of(&ph.kind)) {
            texts.push((ph.kind.clone(), ph.idx, text.clone()));
            remove.push(id);
        }
    }
    let r = import_layout(
        ed,
        parent,
        &bytes,
        &info,
        layout_index,
        Mode::Replace {
            page,
            remove,
            texts,
        },
    )?;
    Ok(r.dirty)
}

/// A new page `page` gets the design of the page before it, when that one has a template design.
/// Returns whether it did.
pub fn design_for_new_page(ed: &mut Editor, page: usize) -> Result<bool, PptxImportError> {
    let Some(prev) = page.checked_sub(1) else {
        return Ok(false);
    };
    let (layout, groups) = page_design(&ed.doc, prev);
    let Some(layout) = layout else {
        return Ok(false);
    };
    let parent = groups
        .first()
        .and_then(|g| ed.doc.node(*g).and_then(|n| n.parent));
    apply_design(ed, page, layout, Vec::new(), parent)?;
    Ok(true)
}

/// After page `from` was copied to page `to`: the copy's template group links to the same
/// layout as the original (found by the group's name, as the copy has new ids).
pub fn copy_page_design(ed: &mut Editor, from: usize, to: usize) {
    let Some(tpl) = ed.doc.template().cloned() else {
        return;
    };
    let (_, original) = page_design(&ed.doc, from);
    let items = ed.doc.page_items().into_iter().nth(to).unwrap_or_default();
    let mut tpl = tpl;
    for id in items {
        let Some(n) = ed.doc.node(id) else { continue };
        if !n.locked || tpl.layout_of(id).is_some() {
            continue;
        }
        let path = original
            .iter()
            .filter(|o| ed.doc.node(**o).map(|x| &x.name) == Some(&n.name))
            .find_map(|o| tpl.layout_of(*o))
            .map(str::to_string);
        if let Some(path) = path {
            tpl.links.push((id, path));
        }
    }
    ed.doc.set_template(Some(tpl));
}

/// Append `child` under `nodes[0]` (the root being built) and give it its name.
fn add_child(nodes: &mut Vec<Node>, root_id: ObjId, mut child: Node, name: &str) {
    child.parent = Some(root_id);
    child.name = Some(name.to_string());
    if let Kind::Group { children } = &mut nodes[0].kind {
        children.push(child.id);
    }
    nodes.push(child);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emu_px_round_trip_on_a_standard_16_9_slide() {
        // 13.333in x 7.5in at 914,400 EMU/in, PowerPoint's default 16:9 slide size.
        assert!((emu_to_px(12_192_000.0) - 1280.0).abs() < 0.5);
        assert!((emu_to_px(6_858_000.0) - 720.0).abs() < 0.5);
    }

    #[test]
    fn placeholder_type_mapping_matches_ecma_376() {
        assert_eq!(
            PlaceholderKind::from_ph_type(Some("title")),
            PlaceholderKind::Title
        );
        assert_eq!(
            PlaceholderKind::from_ph_type(Some("ctrTitle")),
            PlaceholderKind::Title
        );
        assert_eq!(
            PlaceholderKind::from_ph_type(Some("body")),
            PlaceholderKind::Body
        );
        assert_eq!(PlaceholderKind::from_ph_type(None), PlaceholderKind::Body);
        assert_eq!(
            PlaceholderKind::from_ph_type(Some("pic")),
            PlaceholderKind::Picture
        );
        assert_eq!(
            PlaceholderKind::from_ph_type(Some("sldNum")),
            PlaceholderKind::SlideNumber
        );
        assert_eq!(
            PlaceholderKind::from_ph_type(Some("ftr")),
            PlaceholderKind::Footer
        );
        assert_eq!(
            PlaceholderKind::from_ph_type(Some("dt")),
            PlaceholderKind::Date
        );
        assert_eq!(
            PlaceholderKind::from_ph_type(Some("chart")),
            PlaceholderKind::Other
        );
    }

    #[test]
    fn layouts_sort_numerically_not_lexically() {
        let mut paths = vec![
            "ppt/slideLayouts/slideLayout10.xml".to_string(),
            "ppt/slideLayouts/slideLayout2.xml".to_string(),
            "ppt/slideLayouts/slideLayout1.xml".to_string(),
        ];
        paths.sort_by_key(|p| layout_number(p));
        assert_eq!(
            paths,
            vec![
                "ppt/slideLayouts/slideLayout1.xml",
                "ppt/slideLayouts/slideLayout2.xml",
                "ppt/slideLayouts/slideLayout10.xml",
            ]
        );
    }
}
