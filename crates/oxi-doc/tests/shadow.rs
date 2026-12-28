use oxi_doc::*;

fn rect(ed: &mut Editor, shadow: Option<Shadow>) -> ObjId {
    let layer = ed.doc.roots()[0];
    let id = ed.doc.alloc_id();
    let style = Style {
        shadow,
        ..Style::fill([200, 30, 30, 255])
    };
    let n = Node::new(
        id,
        Kind::Rect {
            w: 100.0,
            h: 50.0,
            radius: 0.0,
        },
    )
    .with_style(style);
    ed.exec(Command::Add {
        parent: Some(layer),
        index: 0,
        subtree: SubTree::single(n),
    })
    .unwrap();
    id
}

fn sh(ed: &Editor, id: ObjId) -> Option<Shadow> {
    ed.doc.node(id).unwrap().style.shadow
}

const SHADOW: Shadow = Shadow {
    color: [10, 20, 30, 200],
    dx: -7.0,
    dy: 11.0,
    blur: 9.0,
};

#[test]
fn a_style_without_a_shadow_writes_nothing() {
    let mut ed = Editor::new();
    rect(&mut ed, None);
    let mut bytes = Vec::new();
    ed.doc.save(&mut bytes).unwrap();
    assert!(
        !String::from_utf8(bytes).unwrap().contains("shadow"),
        "a file without shadows has no mention of them"
    );
}

#[test]
fn a_shadow_survives_saving_and_loading() {
    let mut ed = Editor::new();
    let id = rect(&mut ed, Some(SHADOW));
    let mut bytes = Vec::new();
    ed.doc.save(&mut bytes).unwrap();
    let doc = Document::load(&bytes[..]).unwrap();
    assert_eq!(doc.node(id).unwrap().style.shadow, Some(SHADOW));
}

#[test]
fn setting_a_shadow_can_be_undone_and_redone() {
    let mut ed = Editor::new();
    let id = rect(&mut ed, None);
    let cmd = ed.doc.restyle_command(&[id], |s| s.shadow = Some(SHADOW));
    ed.exec(cmd).unwrap();
    assert_eq!(sh(&ed, id), Some(SHADOW));
    ed.undo().unwrap();
    assert_eq!(sh(&ed, id), None);
    ed.redo().unwrap();
    assert_eq!(sh(&ed, id), Some(SHADOW));
}

#[test]
fn the_scene_object_carries_the_shadow_and_makes_room_for_it() {
    let mut ed = Editor::new();
    let id = rect(&mut ed, Some(SHADOW));
    let obj = scene_object(&ed.doc, id).unwrap();
    let s = obj.shadow.unwrap();
    assert_eq!(
        (s.dx, s.dy, s.blur, s.color),
        (-7.0, 11.0, 9.0, [10, 20, 30, 200])
    );
    // 100 x 50 at the origin, so the shadow reaches 7 left and 11 down, and the blur 13.5 more.
    assert!(obj.bounds.x0 <= -7.0 - 13.5 + 0.01, "{:?}", obj.bounds);
    assert!(
        obj.bounds.y1 >= 50.0 + 11.0 + 13.5 - 0.01,
        "{:?}",
        obj.bounds
    );
}

#[test]
fn picking_and_the_box_ignore_the_shadow_but_the_ink_box_has_it() {
    let mut ed = Editor::new();
    let id = rect(&mut ed, Some(SHADOW));
    let b = ed.doc.bounds_of(id).unwrap();
    assert_eq!((b.x0, b.y0, b.x1, b.y1), (0.0, 0.0, 100.0, 50.0));
    let ink = ed.doc.ink_bounds_of(id).unwrap();
    assert!(ink.x0 < -7.0 && ink.y1 > 61.0, "{ink:?}");
    assert_eq!(ed.doc.subtree_ink_bounds(id), Some(ink));
}
