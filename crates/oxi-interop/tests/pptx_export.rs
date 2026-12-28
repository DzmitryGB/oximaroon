//! `.pptx` export: package structure and content checks against a document built directly
//! (not imported), so these do not depend on any third-party template file.

use std::io::Cursor;

use oxi_doc::kurbo::Affine;
use oxi_doc::{Command, Editor, ImageData, Kind, Node, Page, Style, SubTree};
use oxi_interop::{export_pptx, PptxExportError};
use roxmltree::Document as XmlDoc;
use zip::ZipArchive;

fn add(ed: &mut Editor, kind: Kind, transform: Affine, style: Style) -> oxi_doc::ObjId {
    let layer = ed.doc.roots()[0];
    let id = ed.doc.alloc_id();
    let mut n = Node::new(id, kind);
    n.transform = transform;
    n.style = style;
    let index = ed.doc.node(layer).unwrap().kind.children().len();
    ed.exec(Command::Add {
        parent: Some(layer),
        index,
        subtree: SubTree::single(n),
    })
    .unwrap();
    id
}

/// Read back `pptx` as a zip and return (names, slide1.xml's text, slide1's rels text).
fn unpack(pptx: &[u8]) -> (Vec<String>, String, String) {
    let mut zip = ZipArchive::new(Cursor::new(pptx)).expect("a valid zip");
    let names: Vec<String> = zip.file_names().map(str::to_string).collect();
    let mut read = |name: &str| -> String {
        let mut f = zip.by_name(name).unwrap();
        let mut s = String::new();
        std::io::Read::read_to_string(&mut f, &mut s).unwrap();
        s
    };
    let slide1 = read("ppt/slides/slide1.xml");
    let rels1 = read("ppt/slides/_rels/slide1.xml.rels");
    (names, slide1, rels1)
}

#[test]
fn an_empty_document_has_nothing_to_export() {
    let ed = Editor::new();
    let err = export_pptx(&ed.doc).unwrap_err();
    assert!(matches!(err, PptxExportError::Empty));
}

#[test]
fn a_filled_rect_becomes_a_shape_with_custom_geometry_and_a_solid_fill() {
    let mut ed = Editor::new();
    add(
        &mut ed,
        Kind::Rect {
            w: 80.0,
            h: 40.0,
            radius: 0.0,
        },
        Affine::translate((10.0, 20.0)),
        Style::fill([200, 50, 50, 255]),
    );
    let (bytes, report) = export_pptx(&ed.doc).unwrap();
    assert_eq!(report.slides, 1);
    let (names, slide1, _) = unpack(&bytes);
    assert!(names.contains(&"ppt/presentation.xml".to_string()));
    assert!(names.contains(&"ppt/slideMasters/slideMaster1.xml".to_string()));
    assert!(slide1.contains("<a:custGeom>"));
    assert!(slide1.contains("srgbClr val=\"C83232\""));
    // Well-formed XML (roxmltree parses it without error).
    XmlDoc::parse(&slide1).expect("slide XML parses");
}

#[test]
fn a_rotated_rect_keeps_its_outline_by_baking_the_rotation_into_the_geometry() {
    let mut ed = Editor::new();
    add(
        &mut ed,
        Kind::Rect {
            w: 80.0,
            h: 40.0,
            radius: 0.0,
        },
        Affine::translate((100.0, 100.0)) * Affine::rotate(0.4),
        Style::fill([0, 128, 0, 255]),
    );
    let (bytes, report) = export_pptx(&ed.doc).unwrap();
    assert!(!report
        .notes
        .iter()
        .any(|n| n.contains("rotated or skewed picture") || n.contains("text")));
    let (_, slide1, _) = unpack(&bytes);
    // A plain xfrm (no rotation attribute): the shape's own outline carries the rotation.
    assert!(!slide1.contains(" rot="));
    assert!(slide1.contains("<a:custGeom>"));
}

#[test]
fn text_becomes_a_real_editable_text_box_with_its_two_lines_as_paragraphs() {
    let mut ed = Editor::new();
    add(
        &mut ed,
        Kind::Text {
            text: "First line\nSecond line".to_string(),
            style: oxi_text::TextStyle {
                size: 32.0,
                ..Default::default()
            },
            width: Some(300.0),
        },
        Affine::translate((10.0, 10.0)),
        Style::fill([10, 10, 10, 255]),
    );
    let (bytes, _) = export_pptx(&ed.doc).unwrap();
    let (_, slide1, _) = unpack(&bytes);
    assert!(slide1.contains("<p:txBody>"));
    assert_eq!(slide1.matches("<a:p>").count(), 2);
    assert!(slide1.contains("<a:t>First line</a:t>"));
    assert!(slide1.contains("<a:t>Second line</a:t>"));
}

#[test]
fn an_image_is_embedded_as_media_and_referenced_from_the_slide() {
    let mut ed = Editor::new();
    let image = ImageData::from_rgba(
        2,
        2,
        &[
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255,
        ],
    )
    .unwrap();
    add(
        &mut ed,
        Kind::Image {
            w: 50.0,
            h: 50.0,
            image,
        },
        Affine::translate((5.0, 5.0)),
        Style::default(),
    );
    let (bytes, _) = export_pptx(&ed.doc).unwrap();
    let (names, slide1, rels1) = unpack(&bytes);
    assert!(names
        .iter()
        .any(|n| n.starts_with("ppt/media/slide1-image1")));
    assert!(slide1.contains("<p:pic>"));
    assert!(slide1.contains("r:embed=\"rIdImg1\""));
    assert!(rels1.contains("rIdImg1"));
}

#[test]
fn a_group_wraps_its_children_in_a_grpsp() {
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let group_id = ed.doc.alloc_id();
    let group = Node::new(group_id, Kind::Group { children: vec![] });
    ed.exec(Command::Add {
        parent: Some(layer),
        index: 0,
        subtree: SubTree::single(group),
    })
    .unwrap();
    let child_id = ed.doc.alloc_id();
    let mut child = Node::new(
        child_id,
        Kind::Rect {
            w: 20.0,
            h: 20.0,
            radius: 0.0,
        },
    );
    child.style = Style::fill([0, 0, 200, 255]);
    ed.exec(Command::Add {
        parent: Some(group_id),
        index: 0,
        subtree: SubTree::single(child),
    })
    .unwrap();
    let (bytes, _) = export_pptx(&ed.doc).unwrap();
    let (_, slide1, _) = unpack(&bytes);
    assert!(slide1.contains("<p:grpSp>"));
    // PowerPoint is schema-strict: a group's xfrm is exactly off, ext, chOff, chExt.
    assert_eq!(slide1.matches("<a:chOff ").count(), 2); // root group + this one
    assert!(
        !slide1.contains("/><a:off "),
        "duplicate <a:off> in a group xfrm"
    );
}

#[test]
fn every_document_page_becomes_its_own_slide() {
    let mut ed = Editor::new();
    ed.set_page_size(Page::sized(400.0, 300.0, oxi_doc::Unit::Px))
        .unwrap();
    ed.add_page(1).unwrap();
    let layer = ed.doc.roots()[0];
    // One shape on each of the two pages.
    for (i, y) in [(0usize, 10.0), (1, 348.0)] {
        let id = ed.doc.alloc_id();
        let mut n = Node::new(
            id,
            Kind::Rect {
                w: 30.0,
                h: 30.0,
                radius: 0.0,
            },
        );
        n.transform = Affine::translate((10.0, y));
        n.style = Style::fill([100, 100, 100, 255]);
        let index = ed.doc.node(layer).unwrap().kind.children().len();
        ed.exec(Command::Add {
            parent: Some(layer),
            index,
            subtree: SubTree::single(n),
        })
        .unwrap();
        let _ = i;
    }
    let (bytes, report) = export_pptx(&ed.doc).unwrap();
    assert_eq!(report.slides, ed.doc.page().count as usize);
    let (names, _, _) = unpack(&bytes);
    for i in 1..=report.slides {
        assert!(names.contains(&format!("ppt/slides/slide{i}.xml")));
    }
}

#[test]
fn the_page_number_token_is_replaced_with_each_slides_number_on_export() {
    let mut ed = Editor::new();
    ed.exec(Command::SetPage(Page {
        count: 2,
        ..ed.doc.page()
    }))
    .unwrap();
    let page = ed.doc.page();
    for (i, token) in ["\u{2039}#\u{203a}", "<#>"].into_iter().enumerate() {
        let at = page.rect_of(i);
        add(
            &mut ed,
            Kind::Text {
                text: token.to_string(),
                style: oxi_text::TextStyle::default(),
                width: Some(100.0),
            },
            Affine::translate((at.x0 + 10.0, at.y0 + 10.0)),
            Style::fill([0, 0, 0, 255]),
        );
    }
    let (bytes, _) = export_pptx(&ed.doc).unwrap();
    let mut zip = ZipArchive::new(Cursor::new(bytes)).unwrap();
    for (n, want) in [(1, "<a:t>1</a:t>"), (2, "<a:t>2</a:t>")] {
        let mut xml = String::new();
        std::io::Read::read_to_string(
            &mut zip.by_name(&format!("ppt/slides/slide{n}.xml")).unwrap(),
            &mut xml,
        )
        .unwrap();
        assert!(xml.contains(want), "slide {n}: {xml}");
    }
}

#[test]
fn a_shadow_becomes_an_outer_shadow_with_its_distance_direction_and_blur() {
    let mut ed = Editor::new();
    add(
        &mut ed,
        Kind::Rect {
            w: 80.0,
            h: 40.0,
            radius: 0.0,
        },
        Affine::translate((10.0, 20.0)),
        Style {
            shadow: Some(oxi_doc::Shadow {
                color: [10, 20, 30, 128],
                dx: 0.0,
                dy: 10.0,
                blur: 6.0,
            }),
            ..Style::fill([200, 0, 0, 255])
        },
    );
    let (bytes, report) = export_pptx(&ed.doc).unwrap();
    let (_, slide, _) = unpack(&bytes);
    let xml = XmlDoc::parse(&slide).unwrap();
    let sh = xml
        .descendants()
        .find(|n| n.has_tag_name("outerShdw"))
        .expect("an outer shadow");
    // 10 px is 95250 EMU; straight down is 90 degrees, in 60000ths.
    assert_eq!(sh.attribute("dist"), Some("95250"));
    assert_eq!(sh.attribute("dir"), Some("5400000"));
    assert_eq!(sh.attribute("blurRad"), Some("57150"));
    let c = sh.children().find(|n| n.is_element()).unwrap();
    assert_eq!(c.attribute("val"), Some("0A141E"));
    let alpha = c.children().find(|n| n.has_tag_name("alpha")).unwrap();
    assert_eq!(alpha.attribute("val"), Some("50196"));
    assert!(report.notes.is_empty(), "{:?}", report.notes);
    // It sits after the outline, where the schema wants effects.
    assert!(slide.find("<a:effectLst>").unwrap() > slide.find("<a:custGeom>").unwrap());
}

#[test]
fn a_shadow_on_text_is_left_out_and_said_so() {
    let mut ed = Editor::new();
    add(
        &mut ed,
        Kind::Text {
            text: "Hello".into(),
            style: Default::default(),
            width: None,
        },
        Affine::IDENTITY,
        Style {
            shadow: Some(oxi_doc::Shadow::soft()),
            ..Style::fill([0, 0, 0, 255])
        },
    );
    let (_, report) = export_pptx(&ed.doc).unwrap();
    assert!(
        report.notes.iter().any(|n| n.contains("shadow")),
        "{:?}",
        report.notes
    );
}
