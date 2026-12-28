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

/// What a redraw has to cover when `before` becomes `after`: the rectangle an edit reports.
fn covers(dirty: Option<kurbo::Rect>, r: kurbo::Rect) -> bool {
    dirty.is_some_and(|d| d.x0 <= r.x0 && d.y0 <= r.y0 && d.x1 >= r.x1 && d.y1 >= r.y1)
}

/// The box a shape of 100 x 50 at (x, y) draws with `SHADOW` (7 left, 11 down, blur reach 13.5).
fn ink_at(x: f64, y: f64) -> kurbo::Rect {
    kurbo::Rect::new(x - 7.0 - 13.5, y, x + 100.0, y + 50.0 + 11.0 + 13.5)
}

#[test]
fn moving_a_shadowed_shape_redraws_where_its_shadow_was_and_where_it_goes() {
    let mut ed = Editor::new();
    let id = rect(&mut ed, Some(SHADOW));
    let dirty = ed
        .exec(Command::SetTransform {
            id,
            transform: kurbo::Affine::translate((400.0, 300.0)),
        })
        .unwrap();
    assert!(
        covers(dirty, ink_at(0.0, 0.0)),
        "the old shadow is redrawn: {dirty:?}"
    );
    assert!(
        covers(dirty, ink_at(400.0, 300.0)),
        "and the new one: {dirty:?}"
    );
}

#[test]
fn changing_or_removing_a_shadow_redraws_where_it_was() {
    let mut ed = Editor::new();
    let id = rect(&mut ed, Some(SHADOW));
    // The shadow goes: the place it was in still has to be redrawn.
    let cmd = ed.doc.restyle_command(&[id], |s| s.shadow = None);
    let dirty = ed.exec(cmd).unwrap();
    assert!(covers(dirty, ink_at(0.0, 0.0)), "{dirty:?}");
    // And one that moves leaves the old place and takes the new.
    let cmd = ed.doc.restyle_command(&[id], |s| s.shadow = Some(SHADOW));
    ed.exec(cmd).unwrap();
    let far = Shadow {
        dx: 90.0,
        dy: 70.0,
        ..SHADOW
    };
    let cmd = ed.doc.restyle_command(&[id], |s| s.shadow = Some(far));
    let dirty = ed.exec(cmd).unwrap();
    assert!(covers(dirty, ink_at(0.0, 0.0)), "the old one: {dirty:?}");
    assert!(
        covers(dirty, kurbo::Rect::new(90.0, 70.0, 190.0, 120.0)),
        "the new one: {dirty:?}"
    );
}

#[test]
fn deleting_or_hiding_a_shadowed_shape_redraws_its_shadow() {
    let mut ed = Editor::new();
    let id = rect(&mut ed, Some(SHADOW));
    let dirty = ed.exec(Command::SetVisible { id, visible: false }).unwrap();
    assert!(covers(dirty, ink_at(0.0, 0.0)), "hidden: {dirty:?}");
    ed.exec(Command::SetVisible { id, visible: true }).unwrap();
    let dirty = ed.exec(Command::Remove { id }).unwrap();
    assert!(covers(dirty, ink_at(0.0, 0.0)), "removed: {dirty:?}");
}

#[test]
fn moving_a_group_redraws_the_shadows_of_its_members() {
    let mut ed = Editor::new();
    let a = rect(&mut ed, Some(SHADOW));
    let b = rect(&mut ed, None);
    let (g, _) = ed.group(&[a, b]).unwrap();
    let dirty = ed
        .exec(Command::SetTransform {
            id: g,
            transform: kurbo::Affine::translate((200.0, 0.0)),
        })
        .unwrap();
    assert!(covers(dirty, ink_at(0.0, 0.0)), "{dirty:?}");
    assert!(covers(dirty, ink_at(200.0, 0.0)), "{dirty:?}");
}
