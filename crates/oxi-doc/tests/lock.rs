use kurbo::{Point, Rect};
use oxi_doc::*;

fn rect(ed: &mut Editor, x: f64, y: f64) -> ObjId {
    let layer = ed.doc.roots()[0];
    let id = ed.doc.alloc_id();
    let n = Node::new(
        id,
        Kind::Rect {
            w: 40.0,
            h: 40.0,
            radius: 0.0,
        },
    )
    .with_transform(kurbo::Affine::translate((x, y)))
    .with_style(Style::fill([200, 0, 0, 255]));
    let index = ed.doc.node(layer).unwrap().kind.children().len();
    ed.exec(Command::Add {
        parent: Some(layer),
        index,
        subtree: SubTree::single(n),
    })
    .unwrap();
    id
}

#[test]
fn a_locked_group_cannot_be_picked_selected_or_band_selected() {
    let mut ed = Editor::new();
    let a = rect(&mut ed, 0.0, 0.0);
    let b = rect(&mut ed, 100.0, 0.0);
    let (g, _) = ed.lock_as_group(&[a, b]).unwrap();
    assert!(ed.doc.node(g).unwrap().locked);
    assert!(
        ed.doc.is_locked(a),
        "members are locked through their group"
    );

    assert_eq!(ed.doc.hit_test(Point::new(10.0, 10.0), 1.0), None);
    let mut sel = Selection::new();
    sel.select_all(&ed.doc);
    assert!(sel.is_empty());
    sel.select_rect(
        &ed.doc,
        Rect::new(-10.0, -10.0, 300.0, 100.0),
        RectMode::Touch,
        false,
    );
    assert!(sel.is_empty());
}

#[test]
fn unlock_all_on_a_page_opens_every_locked_group_and_is_one_undo_step() {
    let mut ed = Editor::new();
    let a = rect(&mut ed, 0.0, 0.0);
    let b = rect(&mut ed, 100.0, 0.0);
    let c = rect(&mut ed, 200.0, 0.0);
    let d = rect(&mut ed, 300.0, 0.0);
    ed.lock_as_group(&[a, b]).unwrap();
    ed.lock_as_group(&[c, d]).unwrap();
    let depth = ed.undo_depth();
    ed.unlock_page(0).unwrap();
    assert_eq!(ed.undo_depth(), depth + 1);
    assert!(!ed.doc.is_locked(a) && !ed.doc.is_locked(c));
    assert!(ed.doc.hit_test(Point::new(10.0, 10.0), 1.0).is_some());
    assert!(matches!(ed.unlock_page(0), Err(DocError::NothingToDo)));
    ed.undo().unwrap();
    assert!(ed.doc.is_locked(a));
}

#[test]
fn locking_survives_save_and_load() {
    let mut ed = Editor::new();
    let a = rect(&mut ed, 0.0, 0.0);
    let b = rect(&mut ed, 100.0, 0.0);
    let (g, _) = ed.lock_as_group(&[a, b]).unwrap();
    let mut saved = Vec::new();
    ed.doc.save(&mut saved).unwrap();
    assert!(String::from_utf8_lossy(&saved).contains("\"version\":1"));
    let back = Document::load(&saved[..]).unwrap();
    assert!(back.node(g).unwrap().locked);
}

#[test]
fn an_empty_placeholder_shows_its_prompt_greyed_and_typed_text_replaces_it() {
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let id = ed.doc.alloc_id();
    let mut n = Node::new(
        id,
        Kind::Text {
            text: String::new(),
            style: oxi_text::TextStyle {
                size: 24.0,
                ..Default::default()
            },
            width: Some(300.0),
        },
    )
    .with_style(Style::fill([0, 0, 0, 255]));
    n.placeholder = Some(Placeholder {
        kind: "title".into(),
        idx: None,
        prompt: "Click to add title".into(),
    });
    ed.exec(Command::Add {
        parent: Some(layer),
        index: 0,
        subtree: SubTree::single(n),
    })
    .unwrap();
    let obj = scene_object(&ed.doc, id).expect("the prompt is drawn");
    assert!(!obj.path.as_ref().unwrap().elements().is_empty());
    assert!(
        matches!(obj.fill, Some(oxi_render::Paint::Solid(c)) if c[0] == c[1] && c[1] == c[2] && c[0] > 100)
    );

    ed.exec(Command::SetKind {
        id,
        kind: Kind::Text {
            text: "Hello".into(),
            style: oxi_text::TextStyle {
                size: 24.0,
                ..Default::default()
            },
            width: Some(300.0),
        },
    })
    .unwrap();
    let obj = scene_object(&ed.doc, id).unwrap();
    assert!(matches!(obj.fill, Some(oxi_render::Paint::Solid(c)) if c == [0, 0, 0, 255]));
}
