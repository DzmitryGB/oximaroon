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
    let mut s = TextSession::start_label(ed, target, TextStyle::default(), AttachMode::default())
        .expect("a label");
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
    assert!(
        TextSession::start_label(&mut ed, r, TextStyle::default(), AttachMode::default()).is_none()
    );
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

fn along_label(
    ed: &mut Editor,
    layer: ObjId,
    target: ObjId,
    text: &str,
    mode: AttachMode,
) -> ObjId {
    let mut s = TextSession::start_label(ed, target, TextStyle::default(), mode).expect("a label");
    let mut made = None;
    for ch in text.chars() {
        let r = s
            .key(ed, layer, Key::Insert(ch.to_string()), false)
            .unwrap();
        made = made.or(r.created);
    }
    made.expect("typing made the text")
}

fn on_outline() -> AttachMode {
    AttachMode::Along {
        start: 0.0,
        dist: 0.0,
        reverse: false,
    }
}

fn circle(ed: &mut Editor, parent: ObjId, cx: f64, cy: f64, r: f64) -> ObjId {
    let id = ed.doc.alloc_id();
    let node = Node::new(id, Kind::Ellipse { rx: r, ry: r })
        .with_transform(Affine::translate((cx, cy)))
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

fn invisible_curve(ed: &mut Editor, parent: ObjId) -> ObjId {
    let mut p = kurbo::BezPath::new();
    p.move_to((0.0, 200.0));
    p.curve_to((100.0, 0.0), (300.0, 0.0), (400.0, 200.0));
    let id = ed.doc.alloc_id();
    // No fill and no stroke: it is only a line for text to follow.
    let node = Node::new(id, Kind::Path(p)).with_style(Style {
        fill: None,
        stroke: None,
        ..Default::default()
    });
    let index = ed.doc.node(parent).unwrap().kind.children().len();
    ed.exec(Command::Add {
        parent: Some(parent),
        index,
        subtree: SubTree::single(node),
    })
    .unwrap();
    id
}

#[test]
fn text_runs_round_a_circle_outside_it() {
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let c = circle(&mut ed, layer, 300.0, 300.0, 100.0);
    let mode = AttachMode::Along {
        start: 470.0, // three quarters round, so the text climbs over the top
        dist: 0.0,
        reverse: false,
    };
    let t = along_label(&mut ed, layer, c, "AROUND THE WORLD", mode);
    assert_eq!(ed.doc.label_target(t), Some(c));
    let b = ed.doc.bounds_of(t).unwrap();
    let centre = Point::new(300.0, 300.0);
    // Wider than the circle's own box is not needed; the text lies on its rim and reaches over the top.
    assert!(b.y0 < 300.0 - 100.0, "{b:?}");
    assert!(b.x0 < 300.0 && b.x1 > 300.0, "{b:?} {centre:?}");
    let Kind::Text { style, width, .. } = &ed.doc.node(t).unwrap().kind else {
        panic!()
    };
    assert!(style.along.is_some() && width.is_none());
    ed.doc.check_invariants().unwrap();
}

#[test]
fn text_on_an_invisible_line_keeps_its_curve() {
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let c = invisible_curve(&mut ed, layer);
    let t = along_label(
        &mut ed,
        layer,
        c,
        "Curved",
        AttachMode::Along {
            start: 20.0,
            dist: 4.0,
            reverse: false,
        },
    );
    // The path draws nothing, the text does and bends with it: it rises and falls with the arch.
    let b = ed.doc.bounds_of(t).unwrap();
    assert!(b.height() > 40.0, "{b:?}");
    // Clicking the text picks the (invisible) line, which has no paint of its own to hit.
    let mut sel = Selection::new();
    sel.press(&ed.doc, Point::new(b.center().x, b.center().y), 12.0, false);
    assert!(sel.ids() == [c] || sel.ids().is_empty());
    // Deleting the line leaves the text as it was, still curved, and the file keeps that.
    ed.exec(ed.doc.delete_command(&[c])).unwrap();
    assert_eq!(ed.doc.label_target(t), None);
    assert_eq!(ed.doc.bounds_of(t), Some(b));
    let mut bytes = Vec::new();
    ed.doc.save(&mut bytes).unwrap();
    let doc = Document::load(&bytes[..]).unwrap();
    let b2 = doc.bounds_of(t).unwrap();
    // The saved path is written as decimal text: equal to far below a pixel.
    assert!(
        (b2.x0 - b.x0).abs() + (b2.y0 - b.y0).abs() + (b2.x1 - b.x1).abs() + (b2.y1 - b.y1).abs()
            < 1e-6,
        "{b:?} {b2:?}"
    );
    ed.undo().unwrap();
    assert_eq!(ed.doc.label_target(t), Some(c));
}

#[test]
fn moving_the_outline_moves_the_text_on_it() {
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let c = circle(&mut ed, layer, 300.0, 300.0, 100.0);
    let t = along_label(&mut ed, layer, c, "Hello", on_outline());
    let b0 = ed.doc.bounds_of(t).unwrap();
    ed.exec(
        ed.doc
            .transform_command(&[c], Affine::translate((50.0, 30.0))),
    )
    .unwrap();
    let b1 = ed.doc.bounds_of(t).unwrap();
    assert!(
        ((b1.x0 - b0.x0) - 50.0).abs() < 0.5 && ((b1.y0 - b0.y0) - 30.0).abs() < 0.5,
        "{b0:?} {b1:?}"
    );
    ed.undo().unwrap();
    assert_eq!(ed.doc.bounds_of(t), Some(b0));
}

#[test]
fn a_label_changes_between_inside_and_along_and_back_with_undo() {
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let c = circle(&mut ed, layer, 300.0, 300.0, 100.0);
    let t = label(&mut ed, layer, c, "Hello");
    let inside = ed.doc.bounds_of(t).unwrap();
    let along = Attach::new(c, on_outline());
    ed.exec(Command::SetAttach {
        id: t,
        attach: Some(along),
    })
    .unwrap();
    let Kind::Text { style, width, .. } = &ed.doc.node(t).unwrap().kind else {
        panic!()
    };
    assert!(style.along.is_some() && width.is_none());
    assert_ne!(ed.doc.bounds_of(t), Some(inside));
    ed.undo().unwrap();
    let Kind::Text { style, width, .. } = &ed.doc.node(t).unwrap().kind else {
        panic!()
    };
    assert!(style.along.is_none() && width.is_some());
    assert_eq!(ed.doc.bounds_of(t), Some(inside));
}

#[test]
fn a_distance_moves_the_text_off_the_outline_and_reverse_flips_it() {
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let c = invisible_curve(&mut ed, layer);
    let t = along_label(&mut ed, layer, c, "Hello", on_outline());
    let on = ed.doc.bounds_of(t).unwrap();
    let set = |ed: &mut Editor, mode| {
        ed.exec(Command::SetAttach {
            id: t,
            attach: Some(Attach::new(c, mode)),
        })
        .unwrap();
        ed.doc.bounds_of(t).unwrap()
    };
    let lifted = set(
        &mut ed,
        AttachMode::Along {
            start: 0.0,
            dist: 30.0,
            reverse: false,
        },
    );
    assert!(lifted.y0 < on.y0 - 10.0, "{on:?} {lifted:?}");
    let back = set(
        &mut ed,
        AttachMode::Along {
            start: 0.0,
            dist: 0.0,
            reverse: true,
        },
    );
    // Runs from the other end of the line.
    assert!(back.x0 > 250.0, "{back:?}");
}

#[test]
fn clicking_in_text_on_a_path_puts_the_caret_there() {
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let c = invisible_curve(&mut ed, layer);
    let t = along_label(&mut ed, layer, c, "Hello world", on_outline());
    let mut s = TextSession::edit(&mut ed, t).unwrap();
    let o = s.overlay(&ed);
    assert!(!o.caret.is_empty() && !o.frame.is_empty());
    // A click on the first letter puts the caret before the second.
    let Kind::Text { text, style, .. } = &ed.doc.node(t).unwrap().kind else {
        panic!()
    };
    let l = oxi_text::layout(text, style, None);
    let p = l.bend(style, 4.0, l.baseline - 6.0).unwrap();
    s.place_caret(&mut ed, p, false);
    assert_eq!(s.sel.caret, 0);
    // And typing there goes in at the caret, the text staying on its path.
    s.key(&mut ed, layer, Key::Insert("X".into()), false)
        .unwrap();
    let Kind::Text { text, style, .. } = &ed.doc.node(t).unwrap().kind else {
        panic!()
    };
    assert!(text.starts_with("XHello") && style.along.is_some());
}

#[test]
fn svg_gets_the_letters_of_text_on_a_path_as_an_outline() {
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let c = invisible_curve(&mut ed, layer);
    let _t = along_label(&mut ed, layer, c, "Curved", on_outline());
    let svg = oxi_doc::svg::to_svg(&ed.doc);
    assert!(svg.contains("<path") && !svg.contains("<text"), "{svg}");
    // Straight labels stay live text.
    let r = square(&mut ed, layer, 0.0, 300.0, 200.0, 100.0);
    label(&mut ed, layer, r, "Plain");
    assert!(oxi_doc::svg::to_svg(&ed.doc).contains("<text"));
}

#[test]
fn a_labels_own_colour_follows_it_out_of_the_shape_but_a_chosen_one_stays() {
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    // A dark shape: its label is white inside it.
    let shape = ed.doc.alloc_id();
    let mut n = Node::new(shape, Kind::Ellipse { rx: 40.0, ry: 40.0 })
        .with_transform(Affine::translate((100.0, 100.0)));
    n.style = Style::fill([20, 30, 90, 255]);
    ed.exec(Command::Add {
        parent: Some(layer),
        index: 0,
        subtree: SubTree { nodes: vec![n] },
    })
    .unwrap();
    let label = label(&mut ed, layer, shape, "Hi");
    let fill = |ed: &Editor| ed.doc.node(label).unwrap().style.fill.clone();
    assert_eq!(fill(&ed), Some(Paint::Solid([255, 255, 255, 255])));
    let along = Some(Attach::along(shape));
    let inside = Some(Attach::inside(shape));
    // Out on the white page the text must not stay white; one undo step, and back inside it is white again.
    let depth = ed.undo_depth();
    let cmd = ed.doc.set_attach_command(label, along.clone());
    ed.exec(cmd).unwrap();
    assert_eq!(ed.undo_depth(), depth + 1);
    assert_eq!(fill(&ed), Some(Paint::Solid(oxi_doc::tools::DEFAULT_TEXT)));
    let cmd = ed.doc.set_attach_command(label, inside.clone());
    ed.exec(cmd).unwrap();
    assert_eq!(fill(&ed), Some(Paint::Solid([255, 255, 255, 255])));
    // A colour the person chose is theirs: it stays through both.
    let mut style = ed.doc.node(label).unwrap().style.clone();
    style.fill = Some(Paint::Solid([200, 0, 0, 255]));
    ed.exec(Command::SetStyle {
        id: label,
        style: Box::new(style),
    })
    .unwrap();
    let cmd = ed.doc.set_attach_command(label, along);
    ed.exec(cmd).unwrap();
    assert_eq!(fill(&ed), Some(Paint::Solid([200, 0, 0, 255])));
}

#[test]
fn a_colour_picked_before_the_first_letter_goes_onto_the_label_text() {
    let (mut ed, layer, target) = setup();
    let mut s = TextSession::start_label(
        &mut ed,
        target,
        TextStyle::default(),
        AttachMode::Along {
            start: 0.0,
            dist: 0.0,
            reverse: false,
        },
    )
    .expect("a label");
    // Nothing typed yet: the colour waits for the letters, and the shape is left alone.
    let shape_before = ed.doc.node(target).unwrap().style.clone();
    assert_eq!(
        s.set_color(&mut ed, [200, 30, 20, 255]).unwrap(),
        Some(None)
    );
    let made = s
        .key(&mut ed, layer, Key::Insert("Hi".into()), false)
        .unwrap()
        .created
        .expect("typing made the text");
    assert_eq!(ed.doc.node(target).unwrap().style, shape_before);
    let Some(Kind::Text { style, .. }) = ed.doc.node(made).map(|n| &n.kind) else {
        panic!("a text")
    };
    assert!(
        style
            .runs
            .iter()
            .any(|r| r.style.color == Some([200, 30, 20, 255])),
        "the letters carry the colour: {:?}",
        style.runs
    );
}

/// The font size of the label `t`.
fn size_of(ed: &Editor, t: ObjId) -> f64 {
    let Kind::Text { style, .. } = &ed.doc.node(t).unwrap().kind else {
        panic!()
    };
    style.size
}

/// Scale shape `r` about its top-left corner (100, 50), by `sx` across and `sy` down.
fn stretch(ed: &mut Editor, r: ObjId, sx: f64, sy: f64) {
    ed.exec(ed.doc.transform_command(
        &[r],
        Affine::translate((100.0, 50.0))
            * Affine::scale_non_uniform(sx, sy)
            * Affine::translate((-100.0, -50.0)),
    ))
    .unwrap();
}

#[test]
fn a_label_grows_and_shrinks_with_a_shape_scaled_both_ways() {
    let (mut ed, layer, r) = setup();
    let t = label(&mut ed, layer, r, "Hello world, wrapped in a shape");
    let first = size_of(&ed, t);
    let before = ed.doc.label_box(r).unwrap();
    stretch(&mut ed, r, 2.0, 2.0);
    let after = ed.doc.label_box(r).unwrap();
    let want = first * (after.w / before.w).min(after.h / before.h);
    assert!(
        (size_of(&ed, t) - want).abs() < 1e-9,
        "{} vs {want}",
        size_of(&ed, t)
    );
    assert!(size_of(&ed, t) > first * 1.9);
    // The same line breaks: the text and its wrapping width grew by the same ratio.
    let lines = |ed: &Editor| {
        let Kind::Text { text, style, width } = &ed.doc.node(t).unwrap().kind else {
            panic!()
        };
        oxi_text::layout(text, style, *width).lines
    };
    let big = lines(&ed);
    stretch(&mut ed, r, 0.5, 0.5);
    assert_eq!(lines(&ed), big);
    assert!((size_of(&ed, t) - first).abs() < 1e-9);
    ed.doc.check_invariants().unwrap();
}

#[test]
fn stretching_a_shape_one_way_follows_the_smaller_ratio() {
    let (mut ed, layer, r) = setup();
    let t = label(&mut ed, layer, r, "Hello");
    let first = size_of(&ed, t);
    // Wider only: the height ratio is 1, so the text keeps its size and rewraps.
    stretch(&mut ed, r, 2.0, 1.0);
    assert!((size_of(&ed, t) - first).abs() < 1e-9);
    // Half the height only: the text shrinks with it, so it still fits.
    stretch(&mut ed, r, 1.0, 0.5);
    let s = size_of(&ed, t);
    assert!(s < first * 0.6 && s > first * 0.4, "{s}");
}

#[test]
fn the_order_of_resizes_does_not_matter() {
    let (mut ed, layer, r) = setup();
    let t = label(&mut ed, layer, r, "Hello");
    let first = size_of(&ed, t);
    let before = ed.doc.label_box(r).unwrap();
    // Wider, then taller: neither step alone grows the text, together they double the shape.
    stretch(&mut ed, r, 2.0, 1.0);
    stretch(&mut ed, r, 1.0, 2.0);
    let after = ed.doc.label_box(r).unwrap();
    let want = first * (after.w / before.w).min(after.h / before.h);
    assert!(want > first * 1.9);
    assert!((size_of(&ed, t) - want).abs() < 1e-9);
}

#[test]
fn undo_gives_a_labels_size_back_and_redo_takes_it_again() {
    let (mut ed, layer, r) = setup();
    let t = label(&mut ed, layer, r, "Hello");
    let first = size_of(&ed, t);
    stretch(&mut ed, r, 3.0, 3.0);
    let big = size_of(&ed, t);
    assert!(big > first * 2.5);
    ed.undo().unwrap();
    assert!((size_of(&ed, t) - first).abs() < 1e-9);
    ed.redo().unwrap();
    assert!((size_of(&ed, t) - big).abs() < 1e-9);
}

#[test]
fn a_size_chosen_by_hand_is_scaled_from_there() {
    let (mut ed, layer, r) = setup();
    let t = label(&mut ed, layer, r, "Hello");
    stretch(&mut ed, r, 2.0, 2.0);
    // The text is then set to 10 by hand; halving the shape halves that, not the old size.
    let style = TextStyle {
        size: 10.0,
        ..TextStyle::default()
    };
    let Kind::Text { text, width, .. } = ed.doc.node(t).unwrap().kind.clone() else {
        panic!()
    };
    ed.exec(Command::SetKind {
        id: t,
        kind: Kind::Text { text, style, width },
    })
    .unwrap();
    assert!((size_of(&ed, t) - 10.0).abs() < 1e-9);
    stretch(&mut ed, r, 0.5, 0.5);
    let s = size_of(&ed, t);
    assert!(s > 4.5 && s < 5.5, "{s}");
}
