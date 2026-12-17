//! PowerPoint template preview: read a `.pptx`'s built-in slide layouts and import a
//! low-fidelity, editable preview of one of them.
//!
//! A `.pptx` is a zip of OOXML/DrawingML XML parts. This module reads just enough of it to
//! answer "which of this template's built-in designs is this?" without a full OOXML renderer:
//! each slide layout's name (`ppt/slideLayouts/slideLayoutN.xml`'s `<p:cSld name="...">`) and
//! its placeholders' kind (title, body/caption, picture, footer, date, slide number) and
//! position. A placeholder's position comes from the layout itself if it sets one, otherwise
//! from the slide master's placeholder of the same type and index (the usual OOXML
//! inheritance for the parts this preview cares about).
//!
//! `import_pptx_layout_preview` turns that into real, editable document objects: a
//! page-sized background rectangle plus one flat-coloured rectangle per placeholder, coloured
//! by kind. This is deliberately not an attempt to reproduce the template's fonts, theme
//! colours or branding — the layout's name (read by the caller from `PptxInfo`) plus the
//! placeholder outlines are enough to tell a template's designs apart, which is the bar this
//! was built to meet.
//!
//! Out of scope: reading actual slide content (not just layouts), writing `.pptx`, and
//! resolving placeholders through more than one slide master (templates with several masters
//! resolve every layout against the first one found).

use std::io::{Cursor, Read};

use oxi_doc::kurbo::{Affine, Rect};
use oxi_doc::{Command, DocError, Editor, Kind, Node, ObjId, Page, Style, SubTree};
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

    fn label(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Body => "Body / caption",
            Self::Picture => "Picture",
            Self::SlideNumber => "Slide number",
            Self::Footer => "Footer",
            Self::Date => "Date",
            Self::Other => "Placeholder",
        }
    }

    /// A flat colour used to tell placeholder kinds apart in the preview; not the template's
    /// own styling.
    fn preview_color(self) -> [u8; 4] {
        match self {
            Self::Title => [66, 133, 244, 255],
            Self::Body => [52, 168, 83, 255],
            Self::Picture => [251, 140, 0, 255],
            Self::SlideNumber | Self::Footer | Self::Date => [158, 158, 158, 255],
            Self::Other => [171, 71, 188, 255],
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

/// Import a low-fidelity, editable preview of `info.layouts[layout_index]`: a page-sized
/// background rectangle plus one flat-coloured rectangle per placeholder the layout defines
/// (see the module docs for why), as a new group at the top of `parent`, on a document page of
/// its own. An empty document takes the slide's size as its page size; any other document gets
/// the preview as a new page after its last one, at the document's own page size.
pub fn import_pptx_layout_preview(
    ed: &mut Editor,
    parent: ObjId,
    info: &PptxInfo,
    layout_index: usize,
) -> Result<PptxLayoutPreview, PptxImportError> {
    let layout = info
        .layouts
        .get(layout_index)
        .ok_or(PptxImportError::NoSuchLayout(
            layout_index,
            info.layouts.len(),
        ))?;

    let old = ed.doc.page();
    let blank = ed
        .doc
        .roots()
        .iter()
        .all(|r| ed.doc.node(*r).is_none_or(|n| n.kind.children().is_empty()));
    let (sw, sh) = info.slide_size;
    let (page, index) = if blank {
        (
            Page {
                width: sw,
                height: sh,
                count: 1,
                ..old
            },
            0,
        )
    } else {
        (
            Page {
                count: old.count + 1,
                ..old
            },
            old.count as usize,
        )
    };
    let at = page.rect_of(index);
    let origin = at.origin();

    let root_id = ed.doc.alloc_id();
    let mut root = Node::new(root_id, Kind::Group { children: vec![] })
        .with_transform(Affine::translate((origin.x, origin.y)));
    root.name = Some(layout.name.clone());
    let mut nodes = vec![root];

    let (w, h) = info.slide_size;
    add_child(
        &mut nodes,
        root_id,
        Node::new(ed.doc.alloc_id(), Kind::Rect { w, h, radius: 0.0 })
            .with_style(Style::fill([245, 245, 245, 255])),
        "Background",
    );

    for (i, ph) in layout.placeholders.iter().enumerate() {
        let Some((x, y, w, h)) = ph.rect else {
            continue;
        };
        let name = match ph.idx {
            Some(idx) => format!("{} {idx}", ph.kind.label()),
            None => ph.kind.label().to_string(),
        };
        add_child(
            &mut nodes,
            root_id,
            Node::new(ed.doc.alloc_id(), Kind::Rect { w, h, radius: 0.0 })
                .with_transform(Affine::translate((x, y)))
                .with_style(Style::fill(ph.kind.preview_color())),
            &format!("{name} ({})", i + 1),
        );
    }

    let count = ed
        .doc
        .node(parent)
        .ok_or(DocError::NoSuchNode(parent))?
        .kind
        .children()
        .len();
    let cmds = vec![
        Command::SetPage(page),
        Command::Add {
            parent: Some(parent),
            index: count,
            subtree: SubTree { nodes },
        },
    ];
    let dirty = ed.exec(Command::Batch(cmds))?;

    Ok(PptxLayoutPreview {
        root: root_id,
        size: info.slide_size,
        page: index,
        dirty: dirty.map(|d| d.union(ed.doc.page().span())),
    })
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
