//! PPTX template preview checks, against a small synthetic `.pptx` built in-memory (not a
//! real-world file, to keep the repository free of third-party template content).

mod common;

use std::io::Write;

use common::*;
use oxi_doc::kurbo::Vec2;
use oxi_doc::Editor;
use oxi_interop::{import_pptx_layout_preview, pptx_info, PlaceholderKind, PptxImportError};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

const PRESENTATION_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="12192000" cy="6858000"/>
</p:presentation>
"#;

const MASTER_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
             xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:sp>
        <p:nvSpPr><p:cNvPr id="1" name="Decoration"/></p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="0" y="6400800"/><a:ext cx="12192000" cy="457200"/></a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
          <a:solidFill><a:srgbClr val="1A2B3C"/></a:solidFill>
        </p:spPr>
      </p:sp>
      <p:sp>
        <p:nvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="457200" y="274638"/><a:ext cx="8229600" cy="1143000"/></a:xfrm>
        </p:spPr>
      </p:sp>
      <p:sp>
        <p:nvSpPr><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="457200" y="1600200"/><a:ext cx="8229600" cy="4525963"/></a:xfrm>
        </p:spPr>
      </p:sp>
    </p:spTree>
  </p:cSld>
</p:sldMaster>
"#;

/// A "Title Slide" layout with its own title and subtitle positions.
const LAYOUT_1_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<p:sldLayout xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
             xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld name="Title Slide">
    <p:spTree>
      <p:sp>
        <p:nvSpPr><p:nvPr><p:ph type="ctrTitle"/></p:nvPr></p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="685800" y="2130425"/><a:ext cx="10515600" cy="1470025"/></a:xfrm>
        </p:spPr>
      </p:sp>
      <p:sp>
        <p:nvSpPr><p:nvPr><p:ph type="subTitle" idx="1"/></p:nvPr></p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="1371600" y="3886200"/><a:ext cx="9144000" cy="1752600"/></a:xfrm>
        </p:spPr>
      </p:sp>
    </p:spTree>
  </p:cSld>
</p:sldLayout>
"#;

/// A "Caption Only" layout whose body placeholder has no position of its own, so it must
/// fall back to the master's body placeholder.
const LAYOUT_2_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<p:sldLayout xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
             xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld name="Caption Only">
    <p:spTree>
      <p:sp>
        <p:nvSpPr><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr>
        <p:spPr/>
      </p:sp>
    </p:spTree>
  </p:cSld>
</p:sldLayout>
"#;

/// A minimal in-memory `.pptx`: presentation, one master, and the two layouts above (plus a
/// tenth, to check layouts sort numerically, not lexically).
fn synthetic_pptx() -> Vec<u8> {
    let mut buf = Vec::new();
    {
        let mut zip = ZipWriter::new(std::io::Cursor::new(&mut buf));
        let opts = SimpleFileOptions::default();
        for (path, xml) in [
            ("ppt/presentation.xml", PRESENTATION_XML),
            ("ppt/slideMasters/slideMaster1.xml", MASTER_XML),
            ("ppt/slideLayouts/slideLayout1.xml", LAYOUT_1_XML),
            ("ppt/slideLayouts/slideLayout2.xml", LAYOUT_2_XML),
            ("ppt/slideLayouts/slideLayout10.xml", LAYOUT_1_XML),
        ] {
            zip.start_file(path, opts).unwrap();
            zip.write_all(xml.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }
    buf
}

#[test]
fn reads_slide_size_in_pixels() {
    let data = synthetic_pptx();
    let info = pptx_info(&data).unwrap();
    // 12,192,000 x 6,858,000 EMU at 9525 EMU/px is PowerPoint's default 16:9 slide, 1280x720.
    assert!((info.slide_size.0 - 1280.0).abs() < 0.5);
    assert!((info.slide_size.1 - 720.0).abs() < 0.5);
}

#[test]
fn layouts_are_read_in_package_numeric_order_with_their_names() {
    let data = synthetic_pptx();
    let info = pptx_info(&data).unwrap();
    let names: Vec<&str> = info.layouts.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, vec!["Title Slide", "Caption Only", "Title Slide"]);
}

#[test]
fn layout_with_its_own_position_uses_it() {
    let data = synthetic_pptx();
    let info = pptx_info(&data).unwrap();
    let title_slide = &info.layouts[0];
    assert_eq!(title_slide.placeholders.len(), 2);

    let title = title_slide
        .placeholders
        .iter()
        .find(|p| p.kind == PlaceholderKind::Title)
        .expect("a title placeholder");
    let (x, y, w, h) = title.rect.expect("the layout gives it a position");
    assert!((x - emu_px(685800.0)).abs() < 0.5);
    assert!((y - emu_px(2130425.0)).abs() < 0.5);
    assert!((w - emu_px(10515600.0)).abs() < 0.5);
    assert!((h - emu_px(1470025.0)).abs() < 0.5);
}

#[test]
fn layout_without_a_position_falls_back_to_the_master() {
    let data = synthetic_pptx();
    let info = pptx_info(&data).unwrap();
    let caption_only = &info.layouts[1];
    assert_eq!(caption_only.placeholders.len(), 1);

    let body = &caption_only.placeholders[0];
    assert_eq!(body.kind, PlaceholderKind::Body);
    // The master's body placeholder, not any position of the layout's own (it has none).
    let (x, y, w, h) = body.rect.expect("inherited from the master");
    assert!((x - emu_px(457200.0)).abs() < 0.5);
    assert!((y - emu_px(1600200.0)).abs() < 0.5);
    assert!((w - emu_px(8229600.0)).abs() < 0.5);
    assert!((h - emu_px(4525963.0)).abs() < 0.5);
}

#[test]
fn importing_an_out_of_range_layout_is_an_error() {
    let data = synthetic_pptx();
    let info = pptx_info(&data).unwrap();
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let err = import_pptx_layout_preview(&mut ed, layer, &data, &info, 99).unwrap_err();
    assert!(matches!(err, PptxImportError::NoSuchLayout(99, 3)));
}

#[test]
fn empty_placeholders_draw_no_coloured_box_and_survive_export_as_styled_text_boxes() {
    let data = synthetic_pptx();
    let info = pptx_info(&data).unwrap();
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let preview = import_pptx_layout_preview(&mut ed, layer, &data, &info, 0).unwrap();
    assert_eq!(preview.size, info.slide_size);

    let (w, h) = (info.slide_size.0 as u32, info.slide_size.1 as u32);
    let pixels = render_doc(&ed, w, h, 1.0);
    // Inside the title and body placeholder rects: just the plain background, no flat
    // placeholder-kind colour.
    assert_eq!(pixel_at(&pixels, w, 800, 300), [245, 245, 245, 255]);
    assert_eq!(pixel_at(&pixels, w, 800, 500), [245, 245, 245, 255]);

    // The placeholders are still there as empty text boxes, and export keeps them as real
    // `<p:sp>` text boxes with an end-of-paragraph run style.
    let (bytes, _) = oxi_interop::export_pptx(&ed.doc).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut slide = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("ppt/slides/slide1.xml").unwrap(), &mut slide)
        .unwrap();
    assert!(slide.contains("<a:endParaRPr sz="), "{slide}");
}

#[test]
fn a_decorative_master_shape_with_no_placeholder_still_renders() {
    // The master's bottom-bar shape is not a placeholder at all (no `<p:ph>`) — it used to be
    // completely invisible to the importer; it must now show up with its own real fill.
    let data = synthetic_pptx();
    let info = pptx_info(&data).unwrap();
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    import_pptx_layout_preview(&mut ed, layer, &data, &info, 0).unwrap();

    let (w, h) = (info.slide_size.0 as u32, info.slide_size.1 as u32);
    let pixels = render_doc(&ed, w, h, 1.0);
    // Inside the bar (y ~ 672..720px), away from either placeholder's own rect.
    let bar_px = pixel_at(&pixels, w, 100, 700);
    assert_eq!(bar_px, [0x1A, 0x2B, 0x3C, 255]);
}

#[test]
fn an_empty_document_takes_the_slide_size_as_its_one_page() {
    let data = synthetic_pptx();
    let info = pptx_info(&data).unwrap();
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let preview = import_pptx_layout_preview(&mut ed, layer, &data, &info, 0).unwrap();

    assert_eq!(preview.page, 0);
    let page = ed.doc.page();
    assert_eq!(page.count, 1);
    assert_eq!((page.width, page.height), info.slide_size);
}

#[test]
fn a_second_import_lands_on_a_new_page_after_the_first() {
    let data = synthetic_pptx();
    let info = pptx_info(&data).unwrap();
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let first = import_pptx_layout_preview(&mut ed, layer, &data, &info, 0).unwrap();
    let second = import_pptx_layout_preview(&mut ed, layer, &data, &info, 1).unwrap();

    assert_eq!(first.page, 0);
    assert_eq!(second.page, 1);
    assert_eq!(ed.doc.page().count, 2);
    // The second preview's group sits on its own page, not on top of the first's.
    let at = ed.doc.page().rect_of(1);
    let g = ed.doc.node(second.root).unwrap();
    assert_eq!(g.transform.translation(), Vec2::new(at.x0, at.y0));
}

fn emu_px(emu: f64) -> f64 {
    emu / 9525.0
}

fn pixel_at(buf: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
}

#[test]
fn text_fields_stay_outside_the_non_editable_template_group() {
    let data = synthetic_pptx();
    let info = pptx_info(&data).unwrap();
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let preview = import_pptx_layout_preview(&mut ed, layer, &data, &info, 0).unwrap();
    let group = ed.doc.node(preview.root).unwrap();
    for c in group.kind.children() {
        assert!(!matches!(
            ed.doc.node(*c).unwrap().kind,
            oxi_doc::Kind::Text { .. }
        ));
    }
    let top_level_text = ed
        .doc
        .node(layer)
        .unwrap()
        .kind
        .children()
        .iter()
        .filter(|c| matches!(ed.doc.node(**c).unwrap().kind, oxi_doc::Kind::Text { .. }))
        .count();
    assert!(top_level_text >= 1);
}
