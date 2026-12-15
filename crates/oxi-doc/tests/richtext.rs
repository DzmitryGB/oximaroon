//! Formatting that changes inside a text: runs stay with their characters while typing,
//! deleting and pasting, and formatting a selection or a caret behaves like a text editor.

use kurbo::{Point, Shape};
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

// ---- colour and superscripts ----

use oxi_text::Baseline;

const RED: [u8; 4] = [200, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 220, 255];

#[test]
fn colouring_some_letters_makes_a_run_a_caret_remembers_it_and_all_of_it_is_the_fill() {
    let (mut ed, layer, mut s, id) = hello();
    // Some letters: a run, and the panel shows the colour there and none elsewhere.
    select(&mut s, 0, 5);
    let r = s.set_color(&mut ed, RED).unwrap();
    assert!(matches!(r, Some(Some(_))), "{r:?}");
    assert_eq!(runs(&ed, id), vec![(0, 5)]);
    assert_eq!(s.marks(&ed).0, Some(RED));
    select(&mut s, 6, 11);
    assert_eq!(s.marks(&ed).0, None);
    // A caret: remembered for what is typed next, no document change yet.
    let depth = ed.undo_depth();
    select(&mut s, 11, 11);
    assert_eq!(s.set_color(&mut ed, BLUE).unwrap(), Some(None));
    assert_eq!(ed.undo_depth(), depth);
    assert_eq!(s.marks(&ed).0, Some(BLUE));
    type_str(&mut s, &mut ed, layer, "!!");
    assert_eq!(runs(&ed, id), vec![(0, 5), (11, 13)]);
    assert_eq!(style_of(&ed, id).runs[1].style.color, Some(BLUE));
    // All of the text selected: the caller sets the object's fill, so nothing is done here.
    select(&mut s, 0, 13);
    assert_eq!(s.set_color(&mut ed, RED).unwrap(), None);
}

#[test]
fn giving_all_of_a_text_a_colour_takes_the_stretches_own_colours_away_in_one_step() {
    let (mut ed, _, mut s, id) = hello();
    select(&mut s, 0, 5);
    s.set_color(&mut ed, RED).unwrap();
    select(&mut s, 6, 11);
    s.set_prop(&mut ed, &Prop::Weight(900.0)).unwrap();
    assert_eq!(runs(&ed, id).len(), 2);
    let cmd = ed
        .clear_text_colours_command(&[id])
        .expect("a colour to clear");
    ed.exec(cmd).unwrap();
    let st = style_of(&ed, id);
    assert!(st.runs.iter().all(|r| r.style.color.is_none()));
    assert_eq!(runs(&ed, id), vec![(6, 11)], "the bold stretch stays");
    assert!(
        ed.clear_text_colours_command(&[id]).is_none(),
        "nothing left to clear"
    );
}

#[test]
fn script_baselines_are_a_property_of_the_selection_or_the_caret() {
    let (mut ed, layer, mut s, id) = hello();
    select(&mut s, 6, 11);
    s.set_prop(&mut ed, &Prop::Baseline(Baseline::Super))
        .unwrap();
    assert_eq!(runs(&ed, id), vec![(6, 11)]);
    assert_eq!(s.marks(&ed).1, Baseline::Super);
    select(&mut s, 0, 5);
    assert_eq!(s.marks(&ed).1, Baseline::Normal);
    // A caret after the superscript shows (and types) superscript, until it is switched off.
    select(&mut s, 11, 11);
    assert_eq!(s.marks(&ed).1, Baseline::Super);
    s.set_prop(&mut ed, &Prop::Baseline(Baseline::Normal))
        .unwrap();
    assert_eq!(s.marks(&ed).1, Baseline::Normal);
    type_str(&mut s, &mut ed, layer, "n");
    assert_eq!(runs(&ed, id), vec![(6, 11)], "the new letter is not raised");
    // Raised text is taller than the line it sits in and the box follows.
    let b = ed.doc.bounds_of(id).unwrap();
    assert!(b.height() > 0.0);
}

fn colour_text_doc() -> (Editor, ObjId) {
    let (mut ed, layer, mut s, id) = hello();
    select(&mut s, 0, 5);
    s.set_color(&mut ed, RED).unwrap();
    s.set_prop(&mut ed, &Prop::Underline(true)).unwrap();
    let _ = layer;
    (ed, id)
}

#[test]
fn a_coloured_text_is_drawn_in_pieces_and_a_plain_one_is_not() {
    let (ed, id) = colour_text_doc();
    let obj = oxi_doc::scene_object(&ed.doc, id).expect("painted");
    let parts = obj.parts.as_ref().expect("cut by colour");
    assert_eq!(parts.len(), 2);
    let paints: Vec<_> = parts.iter().map(|(p, _)| p.is_some()).collect();
    assert_eq!(
        paints,
        vec![true, true],
        "red letters, and the object's own fill"
    );
    // Without a colour of its own the text is one fill, as before.
    let (ed2, id2, ..) = {
        let (ed, _, _, id) = hello();
        (ed, id)
    };
    assert!(oxi_doc::scene_object(&ed2.doc, id2)
        .unwrap()
        .parts
        .is_none());
}

#[test]
fn coloured_letters_show_even_when_the_object_has_no_fill() {
    let (mut ed, id) = colour_text_doc();
    let mut st = ed.doc.node(id).unwrap().style.clone();
    st.fill = None;
    st.stroke = None;
    ed.exec(Command::SetStyle {
        id,
        style: Box::new(st),
    })
    .unwrap();
    let obj = oxi_doc::scene_object(&ed.doc, id).expect("the red letters are still painted");
    let parts = obj.parts.unwrap();
    assert!(parts.iter().any(|(p, _)| p.is_some()));
    assert!(
        parts.iter().any(|(p, _)| p.is_none()),
        "the plain letters have nothing to draw"
    );
}

#[test]
fn converting_a_coloured_text_makes_a_group_with_a_path_per_colour_in_one_undo_step() {
    let (mut ed, id) = colour_text_doc();
    let parent = ed.doc.node(id).unwrap().parent.unwrap();
    let before = ed.doc.bounds_of(id).unwrap();
    let steps = ed.undo_depth();
    let (selection, dirty) = ed.objects_to_paths_ex(&[id]).unwrap();
    assert!(dirty.is_some());
    assert_eq!(ed.undo_depth(), steps + 1, "one undo step");
    assert_eq!(selection.len(), 1);
    let group = ed.doc.node(selection[0]).unwrap();
    assert!(matches!(group.kind, Kind::Group { .. }));
    assert_eq!(group.parent, Some(parent));
    let kids = group.kind.children().to_vec();
    assert_eq!(kids.len(), 2);
    let fills: Vec<_> = kids
        .iter()
        .map(|k| ed.doc.node(*k).unwrap().style.fill.clone())
        .collect();
    assert!(fills.contains(&Some(Paint::Solid(RED))), "{fills:?}");
    assert!(kids
        .iter()
        .all(|k| matches!(ed.doc.node(*k).unwrap().kind, Kind::Path(_))));
    // It looks where it was: the pieces together are the letters' own outline, in the same place
    // (a text's box is its layout box, a path's is its ink).
    let after = kids
        .iter()
        .map(|k| ed.doc.bounds_of(*k).unwrap())
        .reduce(|a, b| a.union(b))
        .unwrap();
    let (text, style) = match &ed.doc.node(kids[0]).unwrap().kind {
        Kind::Path(_) => ("Hello world", colour_style()),
        k => panic!("{k:?}"),
    };
    let ink = oxi_text::layout(text, &style, None).outline.bounding_box();
    assert!(
        (after.x0 - ink.x0).abs() < 0.5
            && (after.x1 - ink.x1).abs() < 0.5
            && (after.y0 - ink.y0).abs() < 0.5
            && (after.y1 - ink.y1).abs() < 0.5,
        "pieces {after:?} letters {ink:?} (text box was {before:?})"
    );
    ed.doc.check_invariants().unwrap();
    ed.undo().unwrap();
    assert!(matches!(ed.doc.node(id).unwrap().kind, Kind::Text { .. }));
    assert!(ed.doc.node(selection[0]).is_none());
    ed.redo().unwrap();
    assert!(ed.doc.node(selection[0]).is_some());
    ed.doc.check_invariants().unwrap();
}

#[test]
fn converting_a_plain_text_still_makes_one_path_in_place() {
    let (mut ed, _, _, id) = hello();
    let (selection, _) = ed.objects_to_paths_ex(&[id]).unwrap();
    assert_eq!(selection, vec![id]);
    assert!(matches!(ed.doc.node(id).unwrap().kind, Kind::Path(_)));
}

/// The style `colour_text_doc` gives "Hello world".
fn colour_style() -> TextStyle {
    let mut st = TextStyle::default();
    st.set_range("Hello world", 0, 5, &Prop::Color(Some(RED)));
    st.set_range("Hello world", 0, 5, &Prop::Underline(true));
    st
}
