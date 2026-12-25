//! A text tied to a shape (its label): placed in the shape's frame, carried along by everything
//! done to the shape, picked as the shape, copied with it, and left as plain text when the
//! shape is deleted.

use kurbo::{Affine, Point, Rect, Vec2};
use oxi_doc::textsession::TextSession;
use oxi_doc::*;
use oxi_text::edit::Key;
use oxi_text::TextStyle;

fn square(ed: &mut Editor, parent: ObjId, x: f64, y: f64, w: f64, h: f64) -> ObjId {
    let id = ed.doc.alloc_id();
    let node = Node::new(id, Kind::Rect { w, h, radius: 0.0 })
        .with_transform(Affine::translate((x, y)))
        .with_style(Style::fill([200, 40, 40, 255]));
    let index = ed.doc.node(parent).unwrap().kind.children().len();
    ed.exec(Command::Add {
        parent: Some(parent),
        index,
        subtree: SubTree::single(node),
    })
    .unwrap();
    id
}

fn label(ed: &mut Editor, layer: ObjId, target: ObjId, text: &str) -> ObjId {
    let mut s = TextSession::start_label(ed, target, TextStyle::default()).expect("a label");
    let mut made = None;
    for ch in text.chars() {
        let r = s
            .key(ed, layer, Key::Insert(ch.to_string()), false)
            .unwrap();
        made = made.or(r.created);
    }
    made.expect("typing made the text")
}

fn centre(r: Rect) -> Point {
    r.center()
}

fn near(a: Point, b: Point) -> bool {
    (a - b).hypot() < 0.5
}

fn setup() -> (Editor, ObjId, ObjId) {
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let r = square(&mut ed, layer, 100.0, 50.0, 200.0, 100.0);
    (ed, layer, r)
}

#[test]
fn a_label_sits_centred_in_its_shape_right_above_it() {
    let (mut ed, layer, r) = setup();
    let t = label(&mut ed, layer, r, "Hello");
    assert_eq!(ed.doc.label_of(r), Some(t));
    assert_eq!(ed.doc.label_target(t), Some(r));
    let b = ed.doc.bounds_of(t).unwrap();
    assert!(near(centre(b), Point::new(200.0, 100.0)), "{b:?}");
    // Wraps at the frame (the shape less its margin).
    let Kind::Text { width, .. } = &ed.doc.node(t).unwrap().kind else {
        panic!()
    };
    assert_eq!(*width, Some(200.0 - 2.0 * LABEL_PAD));
    let kids = ed.doc.node(layer).unwrap().kind.children().to_vec();
    assert_eq!(kids, vec![r, t]);
    // Dark text on a light shape, light on a dark one is covered by the colour test below.
    ed.doc.check_invariants().unwrap();
}

#[test]
fn text_on_a_dark_shape_is_light() {
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let r = square(&mut ed, layer, 0.0, 0.0, 100.0, 100.0);
    ed.exec(
        ed.doc
            .restyle_command(&[r], |s| s.fill = Some(Paint::Solid([10, 20, 60, 255]))),
    )
    .unwrap();
    let t = label(&mut ed, layer, r, "x");
    assert_eq!(
        ed.doc.node(t).unwrap().style.fill,
        Some(Paint::Solid([255, 255, 255, 255]))
    );
}

#[test]
fn creating_the_label_is_one_undo_step() {
    let (mut ed, layer, r) = setup();
    let before = ed.doc.len();
    let t = label(&mut ed, layer, r, "Hi there");
    ed.undo().unwrap();
    assert_eq!(ed.doc.len(), before);
    assert!(ed.doc.node(t).is_none() && ed.doc.label_of(r).is_none());
    ed.redo().unwrap();
    assert_eq!(ed.doc.label_of(r), Some(t));
}

#[test]
fn moving_and_undoing_carry_the_label() {
    let (mut ed, layer, r) = setup();
    let t = label(&mut ed, layer, r, "Hello");
    let c0 = centre(ed.doc.bounds_of(t).unwrap());
    ed.exec(
        ed.doc
            .transform_command(&[r], Affine::translate((40.0, -10.0))),
    )
    .unwrap();
    let c1 = centre(ed.doc.bounds_of(t).unwrap());
    assert!(near(c1, c0 + Vec2::new(40.0, -10.0)), "{c0:?} {c1:?}");
    ed.undo().unwrap();
    assert!(near(centre(ed.doc.bounds_of(t).unwrap()), c0));
    ed.redo().unwrap();
    assert!(near(centre(ed.doc.bounds_of(t).unwrap()), c1));
}

#[test]
fn resizing_the_shape_rewraps_the_label_at_its_new_width() {
    let (mut ed, layer, r) = setup();
    let t = label(&mut ed, layer, r, "Hello");
    // Twice as wide, the same height: a resize in place changes the rectangle itself.
    ed.exec(ed.doc.transform_command(
        &[r],
        Affine::translate((100.0, 50.0))
            * Affine::scale_non_uniform(2.0, 1.0)
            * Affine::translate((-100.0, -50.0)),
    ))
    .unwrap();
    let Kind::Rect { w, .. } = ed.doc.node(r).unwrap().kind else {
        panic!()
    };
    assert_eq!(w, 400.0);
    let Kind::Text { width, .. } = &ed.doc.node(t).unwrap().kind else {
        panic!()
    };
    assert_eq!(*width, Some(400.0 - 2.0 * LABEL_PAD));
    assert!(near(
        centre(ed.doc.bounds_of(t).unwrap()),
        Point::new(300.0, 100.0)
    ));
}

#[test]
fn a_turned_shape_turns_its_label() {
    let (mut ed, layer, r) = setup();
    let t = label(&mut ed, layer, r, "Hello");
    let pivot = Point::new(200.0, 100.0);
    ed.exec(ed.doc.transform_command(
        &[r],
        Affine::rotate_about(std::f64::consts::FRAC_PI_2, pivot),
    ))
    .unwrap();
    // A quarter turn about the shape's centre: the label stays centred, now running downwards.
    let b = ed.doc.bounds_of(t).unwrap();
    assert!(near(centre(b), pivot), "{b:?}");
    assert!(b.height() > b.width(), "{b:?}");
}

#[test]
fn hiding_the_shape_hides_the_label() {
    let (mut ed, layer, r) = setup();
    let t = label(&mut ed, layer, r, "Hello");
    ed.exec(Command::SetVisible {
        id: r,
        visible: false,
    })
    .unwrap();
    assert!(!ed.doc.is_visible(t));
    ed.undo().unwrap();
    assert!(ed.doc.is_visible(t));
}

#[test]
fn clicking_the_label_picks_the_shape() {
    let (mut ed, layer, r) = setup();
    let t = label(&mut ed, layer, r, "HHHHHHHH");
    let on_letters = centre(ed.doc.bounds_of(t).unwrap());
    let mut sel = Selection::new();
    sel.press(&ed.doc, on_letters, 2.0, false);
    assert_eq!(sel.ids(), &[r]);
    // And so does the rubber band: the shape, never the label alone.
    let mut sel = Selection::new();
    sel.select_rect(
        &ed.doc,
        Rect::new(0.0, 0.0, 400.0, 300.0),
        RectMode::Touch,
        false,
    );
    assert_eq!(sel.ids(), &[r]);
}

#[test]
fn deleting_the_shape_leaves_plain_text_and_undo_ties_it_back() {
    let (mut ed, layer, r) = setup();
    let t = label(&mut ed, layer, r, "Hello");
    let b = ed.doc.bounds_of(t).unwrap();
    ed.exec(ed.doc.delete_command(&[r])).unwrap();
    assert!(ed.doc.node(r).is_none());
    assert_eq!(ed.doc.label_target(t), None);
    assert_eq!(ed.doc.bounds_of(t), Some(b));
    // Plain text now: a click on it picks it.
    let mut sel = Selection::new();
    sel.press(&ed.doc, centre(b), 2.0, false);
    assert_eq!(sel.ids(), &[t]);
    ed.undo().unwrap();
    assert_eq!(ed.doc.label_target(t), Some(r));
}

#[test]
fn copying_a_shape_copies_its_label_and_ties_it_to_the_copy() {
    let (mut ed, layer, r) = setup();
    let t = label(&mut ed, layer, r, "Hello");
    let clip = Clip::copy(&ed.doc, &[r]).expect("copied");
    assert_eq!(clip.len(), 2);
    let (roots, _) = ed.paste_clip(&clip, layer, Vec2::new(0.0, 150.0)).unwrap();
    // What is selected afterwards is the shape, not its label.
    assert_eq!(roots.len(), 1);
    let r2 = roots[0];
    let t2 = ed.doc.label_of(r2).expect("the copy has a label");
    assert_ne!(t2, t);
    assert_eq!(ed.doc.label_of(r), Some(t));
    let (b, b2) = (ed.doc.bounds_of(t).unwrap(), ed.doc.bounds_of(t2).unwrap());
    assert!(near(centre(b2), centre(b) + Vec2::new(0.0, 150.0)));
}

#[test]
fn copying_the_label_text_alone_makes_plain_text() {
    let (mut ed, layer, r) = setup();
    let t = label(&mut ed, layer, r, "Hello");
    let clip = Clip::copy(&ed.doc, &[t]).expect("copied");
    let (roots, _) = ed.paste_clip(&clip, layer, Vec2::new(0.0, 150.0)).unwrap();
    assert_eq!(roots.len(), 1);
    assert_eq!(ed.doc.label_target(roots[0]), None);
    assert_eq!(ed.doc.node(roots[0]).unwrap().attach, None);
}

#[test]
fn the_link_survives_saving() {
    let (mut ed, layer, r) = setup();
    let t = label(&mut ed, layer, r, "Hello");
    let mut bytes = Vec::new();
    ed.doc.save(&mut bytes).unwrap();
    let doc = Document::load(&bytes[..]).unwrap();
    assert_eq!(doc.label_of(r), Some(t));
    assert_eq!(doc.bounds_of(t), ed.doc.bounds_of(t));
    doc.check_invariants().unwrap();
}

#[test]
fn a_shape_has_one_label_and_editing_it_keeps_it_centred() {
    let (mut ed, layer, r) = setup();
    let t = label(&mut ed, layer, r, "Hello");
    assert!(TextSession::start_label(&mut ed, r, TextStyle::default()).is_none());
    // More lines: the label grows around the middle of the frame.
    let mut s = TextSession::edit(&mut ed, t).unwrap();
    s.key(&mut ed, layer, Key::Enter, false).unwrap();
    for ch in "second line".chars() {
        s.key(&mut ed, layer, Key::Insert(ch.to_string()), false)
            .unwrap();
    }
    let b = ed.doc.bounds_of(t).unwrap();
    assert!(near(centre(b), Point::new(200.0, 100.0)), "{b:?}");
}

#[test]
fn a_label_stays_with_its_shape_inside_a_group_that_moves() {
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let a = square(&mut ed, layer, 0.0, 0.0, 100.0, 100.0);
    let b = square(&mut ed, layer, 200.0, 0.0, 100.0, 100.0);
    let t = label(&mut ed, layer, a, "A");
    let g = ed.doc.alloc_id();
    let cmd = ed.doc.group_command(&[a, b], g).unwrap();
    ed.exec(cmd).unwrap();
    let c0 = centre(ed.doc.bounds_of(t).unwrap());
    ed.exec(
        ed.doc
            .transform_command(&[g], Affine::translate((0.0, 70.0))),
    )
    .unwrap();
    assert!(near(
        centre(ed.doc.bounds_of(t).unwrap()),
        c0 + Vec2::new(0.0, 70.0)
    ));
    assert_eq!(
        ed.doc.node(t).unwrap().parent,
        ed.doc.node(a).unwrap().parent
    );
    ed.doc.check_invariants().unwrap();
}
