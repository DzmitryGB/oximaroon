//! Formatting that changes inside a text: runs stay with their characters while typing,
//! deleting and pasting, and formatting a selection or a caret behaves like a text editor.

use kurbo::Point;
use oxi_doc::textsession::TextSession;
use oxi_doc::*;
use oxi_text::edit::Key;
use oxi_text::{Prop, TextStyle};

fn setup() -> (Editor, ObjId) {
    let ed = Editor::new();
    let layer = ed.doc.roots()[0];
    (ed, layer)
}

fn type_str(s: &mut TextSession, ed: &mut Editor, layer: ObjId, text: &str) {
    for ch in text.chars() {
        s.key(ed, layer, Key::Insert(ch.to_string()), false)
            .unwrap();
    }
}

fn style_of(ed: &Editor, id: ObjId) -> TextStyle {
    match &ed.doc.node(id).unwrap().kind {
        Kind::Text { style, .. } => style.clone(),
        k => panic!("{k:?}"),
    }
}

fn text_of(ed: &Editor, id: ObjId) -> String {
    match &ed.doc.node(id).unwrap().kind {
        Kind::Text { text, .. } => text.clone(),
        k => panic!("{k:?}"),
    }
}

fn runs(ed: &Editor, id: ObjId) -> Vec<(usize, usize)> {
    style_of(ed, id)
        .runs
        .iter()
        .map(|r| (r.start, r.end))
        .collect()
}

/// A session over "Hello world" with the caret at the end.
fn hello() -> (Editor, ObjId, TextSession, ObjId) {
    let (mut ed, layer) = setup();
    let mut s = TextSession::start_new(&mut ed, Point::ZERO, None, TextStyle::default());
    type_str(&mut s, &mut ed, layer, "Hello world");
    let id = s.object().unwrap();
    (ed, layer, s, id)
}

fn select(s: &mut TextSession, a: usize, b: usize) {
    s.sel.anchor = a;
    s.sel.caret = b;
}

#[test]
fn formatting_a_selection_makes_a_run_and_one_undo_step() {
    let (mut ed, _, mut s, id) = hello();
    select(&mut s, 0, 5);
    let before = ed.undo_depth();
    let dirty = s.set_prop(&mut ed, &Prop::Weight(700.0)).unwrap();
    assert!(dirty.is_some());
    assert_eq!(runs(&ed, id), vec![(0, 5)]);
    assert_eq!(ed.undo_depth(), before + 1);
    ed.undo().unwrap();
    assert!(runs(&ed, id).is_empty());
    ed.redo().unwrap();
    assert_eq!(runs(&ed, id), vec![(0, 5)]);
    ed.doc.check_invariants().unwrap();
}

#[test]
fn the_panel_shows_the_formatting_of_the_selection_or_the_caret() {
    let (mut ed, _, mut s, _) = hello();
    select(&mut s, 0, 5);
    s.set_prop(&mut ed, &Prop::Weight(700.0)).unwrap();
    assert_eq!(s.style(&ed).weight, 700.0);
    select(&mut s, 6, 11);
    assert_eq!(s.style(&ed).weight, 400.0);
    // A caret shows the character before it.
    select(&mut s, 5, 5);
    assert_eq!(s.style(&ed).weight, 700.0);
    select(&mut s, 0, 0);
    assert_eq!(
        s.style(&ed).weight,
        700.0,
        "at the very start: the first character's"
    );
}

#[test]
fn typing_inside_and_after_a_formatted_stretch_keeps_the_formatting() {
    let (mut ed, layer, mut s, id) = hello();
    select(&mut s, 0, 5);
    s.set_prop(&mut ed, &Prop::Italic(true)).unwrap();
    select(&mut s, 2, 2);
    type_str(&mut s, &mut ed, layer, "XY");
    assert_eq!(text_of(&ed, id), "HeXYllo world");
    assert_eq!(runs(&ed, id), vec![(0, 7)]);
    // Right after the stretch.
    select(&mut s, 7, 7);
    type_str(&mut s, &mut ed, layer, "!");
    assert_eq!(runs(&ed, id), vec![(0, 8)]);
    // After a space past it: plain again.
    select(&mut s, 9, 9);
    type_str(&mut s, &mut ed, layer, "?");
    assert_eq!(runs(&ed, id), vec![(0, 8)]);
}

#[test]
fn a_choice_at_a_caret_applies_to_what_is_typed_next_and_then_sticks() {
    let (mut ed, layer, mut s, id) = hello();
    select(&mut s, 5, 5);
    let before = ed.undo_depth();
    assert!(s
        .set_prop(&mut ed, &Prop::Underline(true))
        .unwrap()
        .is_none());
    assert_eq!(ed.undo_depth(), before, "nothing to undo yet");
    assert!(s.style(&ed).underline, "the panel already shows it");
    type_str(&mut s, &mut ed, layer, "abc");
    assert_eq!(text_of(&ed, id), "Helloabc world");
    assert_eq!(runs(&ed, id), vec![(5, 8)]);
    // Typing on carries the formatting without choosing it again.
    type_str(&mut s, &mut ed, layer, "d");
    assert_eq!(runs(&ed, id), vec![(5, 9)]);
}

#[test]
fn moving_the_caret_forgets_a_choice_made_at_it() {
    let (mut ed, layer, mut s, id) = hello();
    select(&mut s, 5, 5);
    s.set_prop(&mut ed, &Prop::Weight(900.0)).unwrap();
    s.key(&mut ed, layer, Key::Left, false).unwrap();
    s.key(&mut ed, layer, Key::Right, false).unwrap();
    type_str(&mut s, &mut ed, layer, "x");
    assert!(runs(&ed, id).is_empty(), "{:?}", style_of(&ed, id).runs);
}

#[test]
fn deleting_and_replacing_keep_the_runs_with_their_characters() {
    let (mut ed, layer, mut s, id) = hello();
    select(&mut s, 6, 11);
    s.set_prop(&mut ed, &Prop::Size(40.0)).unwrap();
    assert_eq!(runs(&ed, id), vec![(6, 11)]);
    // Delete "Hello " from the front: the run moves to the start.
    select(&mut s, 0, 6);
    s.key(&mut ed, layer, Key::Backspace, false).unwrap();
    assert_eq!(text_of(&ed, id), "world");
    assert_eq!(runs(&ed, id), vec![(0, 5)]);
    // Backspace inside it shrinks it.
    select(&mut s, 5, 5);
    s.key(&mut ed, layer, Key::Backspace, false).unwrap();
    assert_eq!(text_of(&ed, id), "worl");
    assert_eq!(runs(&ed, id), vec![(0, 4)]);
    // Delete everything: no run is left behind.
    select(&mut s, 0, 4);
    s.key(&mut ed, layer, Key::Delete, false).unwrap();
    assert!(runs(&ed, id).is_empty());
}

#[test]
fn a_paste_over_a_selection_takes_the_formatting_of_what_it_replaced() {
    let (mut ed, layer, mut s, id) = hello();
    select(&mut s, 0, 5);
    s.set_prop(&mut ed, &Prop::Weight(900.0)).unwrap();
    select(&mut s, 1, 4);
    s.key(&mut ed, layer, Key::Insert("ZZZZ".into()), false)
        .unwrap();
    assert_eq!(text_of(&ed, id), "HZZZZo world");
    assert_eq!(runs(&ed, id), vec![(0, 6)]);
}

#[test]
fn a_new_line_inside_a_run_stays_in_it() {
    let (mut ed, layer, mut s, id) = hello();
    select(&mut s, 0, 11);
    s.set_prop(&mut ed, &Prop::Italic(true)).unwrap();
    select(&mut s, 5, 5);
    s.key(&mut ed, layer, Key::Enter, false).unwrap();
    assert_eq!(text_of(&ed, id), "Hello\n world");
    assert_eq!(runs(&ed, id), vec![(0, 12)]);
}

#[test]
fn the_text_gets_wider_when_a_stretch_is_made_bold_and_the_box_follows() {
    let (mut ed, _, mut s, id) = hello();
    let w0 = ed.doc.bounds_of(id).unwrap().width();
    select(&mut s, 0, 5);
    s.set_prop(&mut ed, &Prop::Weight(900.0)).unwrap();
    s.set_prop(&mut ed, &Prop::Size(60.0)).unwrap();
    let b = ed.doc.bounds_of(id).unwrap();
    assert!(b.width() > w0 + 20.0, "{} vs {w0}", b.width());
}

#[test]
fn text_not_yet_created_takes_a_choice_for_all_of_it() {
    let (mut ed, layer) = setup();
    let mut s = TextSession::start_new(&mut ed, Point::ZERO, None, TextStyle::default());
    s.set_prop(&mut ed, &Prop::Underline(true)).unwrap();
    s.set_prop(&mut ed, &Prop::Size(50.0)).unwrap();
    type_str(&mut s, &mut ed, layer, "abc");
    let st = style_of(&ed, s.object().unwrap());
    assert!(st.underline && st.size == 50.0 && st.runs.is_empty());
}

#[test]
fn restyling_a_whole_text_drops_the_stretches_that_disagreed() {
    let (mut ed, _, mut s, id) = hello();
    select(&mut s, 0, 5);
    s.set_prop(&mut ed, &Prop::Size(60.0)).unwrap();
    s.set_prop(&mut ed, &Prop::Italic(true)).unwrap();
    ed.restyle_text(&[id], |st| st.set_all(&Prop::Size(30.0)))
        .unwrap();
    let st = style_of(&ed, id);
    assert_eq!(st.size, 30.0);
    assert!(st.runs.iter().all(|r| r.style.size.is_none()));
    assert_eq!(runs(&ed, id), vec![(0, 5)], "the italic stretch stays");
}

#[test]
fn runs_are_saved_and_loaded() {
    let (mut ed, _, mut s, id) = hello();
    select(&mut s, 0, 5);
    s.set_prop(&mut ed, &Prop::Weight(900.0)).unwrap();
    s.set_prop(&mut ed, &Prop::Strike(true)).unwrap();
    let mut bytes = Vec::new();
    ed.doc.save(&mut bytes).expect("save");
    let back = Document::load(bytes.as_slice()).expect("load");
    match &back.node(id).unwrap().kind {
        Kind::Text { style, .. } => assert_eq!(style, &style_of(&ed, id)),
        k => panic!("{k:?}"),
    }
}
