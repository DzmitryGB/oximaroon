use oxi_doc::{Command, Document, Editor, Page, Unit, PRESETS};

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn a_new_document_is_a4_in_millimetres() {
    let p = Document::new().page();
    assert_eq!(p.unit, Unit::Mm);
    // 210 x 297 mm at 96 px per inch.
    assert!(close(p.width, 210.0 * 96.0 / 25.4));
    assert!(close(p.height, 297.0 * 96.0 / 25.4));
    assert_eq!(p.rect().x0, 0.0);
    assert_eq!(p.rect().y0, 0.0);
}

#[test]
fn units_convert_both_ways() {
    for u in Unit::ALL {
        let p = Page::sized(10.0, 20.0, u);
        assert!(close(p.width / u.px_per_unit(), 10.0), "{}", u.label());
        assert!(close(p.height / u.px_per_unit(), 20.0), "{}", u.label());
        assert_eq!(Unit::from_index(u.index()), u);
    }
    assert!(close(Unit::In.px_per_unit(), 96.0));
    assert!(close(Unit::Pt.px_per_unit() * 72.0, 96.0));
    assert_eq!(Unit::from_index(99), Unit::Mm);
    assert_eq!(Unit::from_index(-3), Unit::Px);
}

#[test]
fn presets_are_portrait_and_a4_matches_the_default() {
    for (name, w, h) in PRESETS {
        assert!(w < h, "{name} should be listed portrait");
    }
    let a4 = PRESETS.iter().find(|p| p.0 == "A4").unwrap();
    assert_eq!(Page::sized(a4.1, a4.2, Unit::Mm), Page::default());
}

#[test]
fn changing_the_page_is_one_undo_step() {
    let mut ed = Editor::new();
    let before = ed.doc.page();
    let letter = Page::sized(8.5, 11.0, Unit::In);
    ed.exec(Command::SetPage(letter)).unwrap();
    assert_eq!(ed.doc.page(), letter);
    ed.undo().unwrap();
    assert_eq!(ed.doc.page(), before);
    ed.redo().unwrap();
    assert_eq!(ed.doc.page(), letter);
}

#[test]
fn the_page_survives_save_and_load() {
    let mut ed = Editor::new();
    let page = Page::sized(1920.0, 1080.0, Unit::Px);
    ed.exec(Command::SetPage(page)).unwrap();
    let mut bytes = Vec::new();
    ed.doc.save(&mut bytes).unwrap();
    let back = Document::load(&bytes[..]).unwrap();
    assert_eq!(back.page(), page);
    // Saving again gives the same bytes.
    assert_eq!(back.snapshot(), ed.doc.snapshot());
}

#[test]
fn a_file_without_a_page_opens_as_a4() {
    let mut bytes = Vec::new();
    Document::new().save(&mut bytes).unwrap();
    let mut v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    v.as_object_mut().unwrap().remove("page");
    let back = Document::load(serde_json::to_vec(&v).unwrap().as_slice()).unwrap();
    assert_eq!(back.page(), Page::a4());
}
