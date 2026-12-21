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
    std::io::Read::read_to_string(
        &mut zip.by_name("ppt/slides/slide1.xml").unwrap(),
        &mut slide,
    )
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

/// `synthetic_pptx` plus the package plumbing a real file has: content types, relationships
/// from the presentation to its master and from master/layouts onwards, a theme and a picture.
fn packaged_pptx() -> Vec<u8> {
    packaged_pptx_with(None)
}

fn packaged_pptx_with(layout1: Option<&str>) -> Vec<u8> {
    let base = synthetic_pptx();
    let mut zin = zip::ZipArchive::new(std::io::Cursor::new(base)).unwrap();
    let mut buf = Vec::new();
    {
        let mut zip = ZipWriter::new(std::io::Cursor::new(&mut buf));
        let opts = SimpleFileOptions::default();
        for i in 0..zin.len() {
            let mut f = zin.by_index(i).unwrap();
            let name = f.name().to_string();
            let mut data = Vec::new();
            std::io::Read::read_to_end(&mut f, &mut data).unwrap();
            if name == "ppt/presentation.xml" {
                data = br#"<?xml version="1.0"?><p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:sldMasterIdLst><p:sldMasterId id="2147483700" r:id="rId1"/></p:sldMasterIdLst><p:sldSz cx="12192000" cy="6858000"/></p:presentation>"#.to_vec();
            }
            if let (Some(xml), "ppt/slideLayouts/slideLayout1.xml") = (layout1, name.as_str()) {
                data = xml.as_bytes().to_vec();
            }
            zip.start_file(name, opts).unwrap();
            zip.write_all(&data).unwrap();
        }
        let rel = |t: &str, target: &str| {
            format!(
                r#"<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/{t}" Target="{target}"/>"#
            )
        };
        let rels = |body: String| {
            format!(
                r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{body}</Relationships>"#
            )
        };
        for (path, body) in [
            (
                "[Content_Types].xml",
                r#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/></Types>"#.to_string(),
            ),
            ("ppt/_rels/presentation.xml.rels", rels(rel("slideMaster", "slideMasters/slideMaster1.xml"))),
            ("ppt/slideMasters/_rels/slideMaster1.xml.rels", rels(rel("theme", "../theme/theme1.xml"))),
            ("ppt/slideLayouts/_rels/slideLayout2.xml.rels", rels(rel("image", "../media/logo.png"))),
            ("ppt/theme/theme1.xml", "<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"/>".to_string()),
            ("ppt/media/logo.png", "PNGDATA".to_string()),
        ] {
            zip.start_file(path, opts).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }
    buf
}

#[test]
fn the_templates_slide_designs_are_exported_and_the_slide_uses_the_layout_it_came_from() {
    let data = packaged_pptx();
    let info = pptx_info(&data).unwrap();
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    // Layout order is 1, 2, 10; import the second.
    import_pptx_layout_preview(&mut ed, layer, &data, &info, 1).unwrap();
    let tpl = ed.doc.template().expect("template kept");
    assert_eq!(tpl.masters.len(), 1);
    assert_eq!(tpl.masters[0].id, 2147483700);
    assert_eq!(tpl.layouts.len(), 3);

    let (bytes, _) = oxi_interop::export_pptx(&ed.doc).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut read = |name: &str| {
        let mut s = String::new();
        std::io::Read::read_to_string(&mut zip.by_name(name).unwrap(), &mut s).unwrap();
        s
    };
    for n in ["1", "2", "10"] {
        read(&format!("ppt/slideLayouts/slideLayout{n}.xml"));
    }
    read("ppt/theme/theme1.xml");
    read("ppt/media/logo.png");
    assert!(read("ppt/slides/_rels/slide1.xml.rels").contains("../slideLayouts/slideLayout2.xml"));
    let pres = read("ppt/presentation.xml");
    assert!(pres.contains("id=\"2147483700\""), "{pres}");
    let ct = read("[Content_Types].xml");
    assert!(ct.contains("/ppt/slideLayouts/slideLayout10.xml"), "{ct}");
    assert!(ct.contains("/ppt/theme/theme1.xml"));
    // The built-in blank master/layout/theme are not written next to the template's.
    assert_eq!(ct.matches("/ppt/theme/theme1.xml").count(), 1);

    // And the template survives a save and reload.
    let mut saved = Vec::new();
    ed.doc.save(&mut saved).unwrap();
    let back = oxi_doc::Document::load(&saved[..]).unwrap();
    assert_eq!(back.template(), ed.doc.template());
}

const LAYOUT_WITH_FOOTER_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<p:sldLayout xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
             xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld name="With footer">
    <p:spTree>
      <p:sp>
        <p:nvSpPr><p:cNvPr id="2" name="Tagline"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="457200" y="5500000"/><a:ext cx="4000000" cy="300000"/></a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
        <p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr sz="1200"/><a:t>FIXEDTAGLINE</a:t></a:r></a:p></p:txBody>
      </p:sp>
      <p:sp>
        <p:nvSpPr><p:cNvPr id="3" name="Footer"/><p:cNvSpPr/><p:nvPr><p:ph type="ftr" idx="11"/></p:nvPr></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="457200" y="6400000"/><a:ext cx="4000000" cy="300000"/></a:xfrm></p:spPr>
        <p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr sz="1000"/><a:t>FOOTERTEXT</a:t></a:r></a:p></p:txBody>
      </p:sp>
    </p:spTree>
  </p:cSld>
</p:sldLayout>"#;

#[test]
fn footer_text_joins_the_template_group_and_is_the_only_template_text_exported() {
    let data = packaged_pptx_with(Some(LAYOUT_WITH_FOOTER_XML));
    let info = pptx_info(&data).unwrap();
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let preview = import_pptx_layout_preview(&mut ed, layer, &data, &info, 0).unwrap();

    let texts_in_group: Vec<String> = ed
        .doc
        .node(preview.root)
        .unwrap()
        .kind
        .children()
        .iter()
        .filter_map(|c| match &ed.doc.node(*c).unwrap().kind {
            oxi_doc::Kind::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert!(texts_in_group.contains(&"FOOTERTEXT".to_string()));
    assert!(texts_in_group.contains(&"FIXEDTAGLINE".to_string()));

    let (bytes, _) = oxi_interop::export_pptx(&ed.doc).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut slide = String::new();
    std::io::Read::read_to_string(
        &mut zip.by_name("ppt/slides/slide1.xml").unwrap(),
        &mut slide,
    )
    .unwrap();
    // The footer is written for the slide; the layout draws the fixed tagline itself, and the
    // flattened template shapes are not repeated.
    assert!(slide.contains("FOOTERTEXT"), "{slide}");
    assert!(!slide.contains("FIXEDTAGLINE"), "{slide}");
    assert!(
        !slide.contains("<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"16\""),
        "no template group"
    );
    assert!(!slide.contains("name=\"Background\""), "{slide}");
}

const LAYOUT_WITH_TITLE_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<p:sldLayout xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
             xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld name="With title">
    <p:spTree>
      <p:sp>
        <p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="457200" y="274638"/><a:ext cx="8229600" cy="1143000"/></a:xfrm></p:spPr>
        <p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr sz="3200"/><a:t>Click to edit title</a:t></a:r></a:p></p:txBody>
      </p:sp>
    </p:spTree>
  </p:cSld>
</p:sldLayout>"#;

#[test]
fn a_layouts_title_prompt_becomes_a_real_placeholder_in_oxi_and_in_the_export() {
    let data = packaged_pptx_with(Some(LAYOUT_WITH_TITLE_XML));
    let info = pptx_info(&data).unwrap();
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let preview = import_pptx_layout_preview(&mut ed, layer, &data, &info, 0).unwrap();

    // The template group is locked; the title box is outside it, empty, with the prompt.
    assert!(ed.doc.node(preview.root).unwrap().locked);
    let title = ed
        .doc
        .node(layer)
        .unwrap()
        .kind
        .children()
        .iter()
        .filter_map(|c| ed.doc.node(*c))
        .find(|n| n.placeholder.as_ref().is_some_and(|p| p.kind == "title"))
        .expect("a title placeholder box");
    let ph = title.placeholder.as_ref().unwrap();
    assert_eq!((ph.kind.as_str(), ph.idx), ("title", None));
    assert_eq!(ph.prompt, "Click to edit title");
    assert!(matches!(&title.kind, oxi_doc::Kind::Text { text, .. } if text.is_empty()));

    let (bytes, _) = oxi_interop::export_pptx(&ed.doc).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut slide = String::new();
    std::io::Read::read_to_string(
        &mut zip.by_name("ppt/slides/slide1.xml").unwrap(),
        &mut slide,
    )
    .unwrap();
    assert!(slide.contains("<p:ph type=\"title\"/>"), "{slide}");
    // The prompt itself is the layout's to show, not slide text.
    assert!(!slide.contains("Click to edit title"), "{slide}");
}

#[test]
fn a_vertically_centred_template_field_is_placed_in_the_middle_of_its_box() {
    let centred = LAYOUT_WITH_TITLE_XML.replace("<a:bodyPr/>", "<a:bodyPr anchor=\"ctr\"/>");
    let top = LAYOUT_WITH_TITLE_XML;
    let y_in_box = |xml: &str| {
        let data = packaged_pptx_with(Some(xml));
        let info = pptx_info(&data).unwrap();
        let mut ed = Editor::new();
        let layer = ed.doc.roots()[0];
        let preview = import_pptx_layout_preview(&mut ed, layer, &data, &info, 0).unwrap();
        let origin_y = ed.doc.node(preview.root).unwrap().transform.translation().y;
        let title = ed
            .doc
            .node(layer)
            .unwrap()
            .kind
            .children()
            .iter()
            .filter_map(|c| ed.doc.node(*c))
            .find(|n| n.placeholder.as_ref().is_some_and(|p| p.kind == "title"))
            .unwrap();
        title.transform.translation().y - origin_y - 274638.0 / 9525.0
    };
    assert!(
        y_in_box(top).abs() < 0.01,
        "top-anchored starts at the box top"
    );
    let dy = y_in_box(&centred);
    // The box is 120 px high and one 32 pt line about 50 px: the text sits about 35 px down.
    assert!(dy > 20.0 && dy < 60.0, "dy = {dy}");
}

#[test]
fn a_new_page_takes_the_previous_pages_design_and_the_design_can_be_switched() {
    use oxi_doc::{Command, Kind};
    let data = packaged_pptx_with(Some(LAYOUT_WITH_TITLE_XML));
    let info = pptx_info(&data).unwrap();
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    import_pptx_layout_preview(&mut ed, layer, &data, &info, 0).unwrap();

    ed.add_page(1).unwrap();
    assert!(oxi_interop::design_for_new_page(&mut ed, 1).unwrap());
    let tpl = ed.doc.template().unwrap().clone();
    let on_page_1 = || ed.doc.page_items().remove(1);
    let groups: Vec<_> = on_page_1()
        .into_iter()
        .filter(|g| tpl.layout_of(*g).is_some())
        .collect();
    assert_eq!(
        groups.len(),
        1,
        "the new page has its own linked design group"
    );
    assert_eq!(tpl.layout_of(groups[0]), Some(tpl.layouts[0].as_str()));
    assert!(ed.doc.node(groups[0]).unwrap().locked);
    let title = |ed: &Editor| {
        ed.doc.page_items()[1]
            .iter()
            .copied()
            .find(|i| {
                ed.doc
                    .node(*i)
                    .and_then(|n| n.placeholder.as_ref())
                    .is_some_and(|p| p.kind == "title" || p.kind == "ctrTitle")
            })
            .expect("a title placeholder on page 2")
    };
    let t = title(&ed);
    let style = match &ed.doc.node(t).unwrap().kind {
        Kind::Text { style, width, .. } => (style.clone(), *width),
        _ => unreachable!(),
    };
    ed.exec(Command::SetKind {
        id: t,
        kind: Kind::Text {
            text: "Hello".into(),
            style: style.0,
            width: style.1,
        },
    })
    .unwrap();

    // Switch page 2 to the template's third design (it has a title placeholder too).
    let depth = ed.undo_depth();
    oxi_interop::set_page_design(&mut ed, 1, 2).unwrap();
    assert_eq!(ed.undo_depth(), depth + 1, "one undo step");
    let tpl = ed.doc.template().unwrap().clone();
    let groups: Vec<_> = ed.doc.page_items()[1]
        .iter()
        .copied()
        .filter(|g| tpl.layout_of(*g).is_some())
        .collect();
    assert_eq!(groups.len(), 1, "the old design group is gone");
    assert_eq!(tpl.layout_of(groups[0]), Some(tpl.layouts[2].as_str()));
    let t = title(&ed);
    assert!(
        matches!(&ed.doc.node(t).unwrap().kind, Kind::Text { text, .. } if text == "Hello"),
        "typed text carries over to the new design's title"
    );
    // Page 1 is untouched.
    assert_eq!(oxi_interop::template_design_names(&ed.doc).len(), 3);
    ed.undo().unwrap();
    let tpl = ed.doc.template().unwrap();
    assert!(ed.doc.page_items()[1]
        .iter()
        .any(|g| tpl.layout_of(*g) == Some(tpl.layouts[0].as_str())));
}

#[test]
fn every_template_design_has_a_png_preview() {
    let data = packaged_pptx_with(Some(LAYOUT_WITH_FOOTER_XML));
    let info = pptx_info(&data).unwrap();
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    import_pptx_layout_preview(&mut ed, layer, &data, &info, 0).unwrap();
    let previews = oxi_interop::template_design_previews(&ed.doc, 240);
    assert_eq!(previews.len(), 3);
    for (name, png) in &previews {
        assert!(!name.is_empty());
        assert!(
            png.starts_with(&[0x89, b'P', b'N', b'G']),
            "{name}: not a PNG"
        );
    }
    // The pictures are real renders at the requested width.
    let img = image_dims(&previews[0].1);
    assert_eq!(img.0, 240);
    assert_ne!(
        previews[0].1, previews[1].1,
        "different designs look different"
    );
}

/// Width and height from a PNG's IHDR.
fn image_dims(png: &[u8]) -> (u32, u32) {
    (
        u32::from_be_bytes(png[16..20].try_into().unwrap()),
        u32::from_be_bytes(png[20..24].try_into().unwrap()),
    )
}

#[test]
fn designs_of_a_pptx_file_get_previews_before_it_is_imported() {
    let data = packaged_pptx();
    let previews = oxi_interop::pptx_design_previews(&data, 200).unwrap();
    assert_eq!(previews.len(), 3);
    assert!(previews
        .iter()
        .all(|(_, png)| png.starts_with(&[0x89, b'P', b'N', b'G'])));
    assert!(oxi_interop::pptx_design_previews(b"not a zip", 200).is_err());
}

#[test]
fn a_layout_shows_only_its_own_placeholders_not_the_masters() {
    // The master has a title and a body placeholder; this layout has only a title.
    let data = packaged_pptx_with(Some(LAYOUT_WITH_TITLE_XML));
    let info = pptx_info(&data).unwrap();
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    import_pptx_layout_preview(&mut ed, layer, &data, &info, 0).unwrap();
    let kinds: Vec<String> = ed
        .doc
        .page_items()
        .remove(0)
        .into_iter()
        .filter_map(|i| ed.doc.node(i).and_then(|n| n.placeholder.clone()))
        .map(|p| p.kind)
        .collect();
    assert_eq!(kinds, vec!["title".to_string()], "{kinds:?}");
}

#[test]
fn a_layout_placeholder_without_a_position_sits_where_the_master_puts_it() {
    // Layout 2 (caption only) has a body placeholder with no position of its own.
    let data = packaged_pptx();
    let info = pptx_info(&data).unwrap();
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    import_pptx_layout_preview(&mut ed, layer, &data, &info, 1).unwrap();
    let body = ed
        .doc
        .page_items()
        .remove(0)
        .into_iter()
        .find(|i| {
            ed.doc
                .node(*i)
                .and_then(|n| n.placeholder.as_ref())
                .is_some_and(|p| p.kind == "body")
        })
        .expect("the layout's body placeholder is drawn");
    let b = ed.doc.subtree_bounds(body).unwrap();
    // The master's body is at x = 457200 EMU = 48 px.
    assert!((b.x0 - 48.0).abs() < 1.0, "x = {}", b.x0);
}
