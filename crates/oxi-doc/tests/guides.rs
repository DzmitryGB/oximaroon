//! Guide lines: kept in the document, saved, undoable, and snapped to.

use std::collections::HashSet;

use oxi_doc::kurbo::{Point, Rect};
use oxi_doc::snap::{snap_box, snap_point, SnapConfig};
use oxi_doc::{Command, Document, Editor, Guide, MAX_GUIDES};

fn v(pos: f64) -> Guide {
    Guide {
        vertical: true,
        pos,
    }
}
fn h(pos: f64) -> Guide {
    Guide {
        vertical: false,
        pos,
    }
}

fn guides_only(tol: f64) -> SnapConfig {
    SnapConfig {
        grid: None,
        objects: false,
        guides: true,
        tol,
        region: None,
    }
}

#[test]
fn a_new_document_has_no_guides() {
    assert!(Document::new().guides().is_empty());
    assert!(Editor::new().doc.guides().is_empty());
}

#[test]
fn set_guides_is_one_undo_step_and_redoes() {
    let mut ed = Editor::new();
    ed.exec(Command::SetGuides(vec![v(100.0), h(50.0)]))
        .unwrap();
    assert_eq!(ed.doc.guides(), &[v(100.0), h(50.0)]);
    ed.seal();
    ed.exec(Command::SetGuides(vec![v(100.0)])).unwrap();
    assert_eq!(ed.doc.guides(), &[v(100.0)]);
    ed.undo().unwrap();
    assert_eq!(ed.doc.guides(), &[v(100.0), h(50.0)]);
    ed.undo().unwrap();
    assert!(ed.doc.guides().is_empty());
    ed.redo().unwrap();
    ed.redo().unwrap();
    assert_eq!(ed.doc.guides(), &[v(100.0)]);
}

#[test]
fn dragging_a_guide_merges_into_one_step() {
    let mut ed = Editor::new();
    ed.exec(Command::SetGuides(vec![v(10.0)])).unwrap();
    ed.seal();
    for x in [20.0, 30.0, 40.0, 55.0] {
        ed.exec_merging(Command::SetGuides(vec![v(x)]), 7).unwrap();
    }
    assert_eq!(ed.doc.guides(), &[v(55.0)]);
    ed.undo().unwrap();
    assert_eq!(ed.doc.guides(), &[v(10.0)], "the whole drag is one step");
}

#[test]
fn guides_are_saved_and_loaded() {
    let mut ed = Editor::new();
    ed.exec(Command::SetGuides(vec![v(12.5), h(-40.0), v(300.0)]))
        .unwrap();
    let mut bytes = Vec::new();
    ed.doc.save(&mut bytes).unwrap();
    let back = Document::load(&bytes[..]).unwrap();
    assert_eq!(back.guides(), ed.doc.guides());
    // Saving again gives the same bytes.
    let mut again = Vec::new();
    back.save(&mut again).unwrap();
    assert_eq!(bytes, again);
}

#[test]
fn a_loaded_file_cannot_smuggle_in_bad_guides() {
    let ed = Editor::new();
    let mut bytes = Vec::new();
    ed.doc.save(&mut bytes).unwrap();
    let mut json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let too_many: Vec<serde_json::Value> = (0..MAX_GUIDES + 50)
        .map(|i| serde_json::json!({"vertical": true, "pos": i as f64}))
        .collect();
    json["guides"] = serde_json::Value::Array(too_many);
    let doc = Document::load(&serde_json::to_vec(&json).unwrap()[..]).unwrap();
    assert_eq!(doc.guides().len(), MAX_GUIDES);
    json["guides"] = serde_json::json!([
        {"vertical": true, "pos": 1e300},
        {"vertical": false, "pos": 5.0},
        {"vertical": false, "pos": 5.0}
    ]);
    let doc = Document::load(&serde_json::to_vec(&json).unwrap()[..]).unwrap();
    assert_eq!(
        doc.guides(),
        &[h(5.0)],
        "a huge position and a repeat are dropped"
    );
}

#[test]
fn cleaning_drops_non_finite_and_repeats_and_keeps_order() {
    let c = oxi_doc::guide::cleaned(&[
        v(3.0),
        Guide {
            vertical: true,
            pos: f64::NAN,
        },
        h(3.0),
        v(3.0),
        v(3.0 + 1e-9),
        Guide {
            vertical: false,
            pos: f64::INFINITY,
        },
        v(-1.0),
    ]);
    assert_eq!(c, vec![v(3.0), h(3.0), v(-1.0)]);
    let ed_cmd = Command::SetGuides(vec![v(f64::NAN), v(2.0)]);
    let mut ed = Editor::new();
    ed.exec(ed_cmd).unwrap();
    assert_eq!(ed.doc.guides(), &[v(2.0)], "the command cleans too");
}

#[test]
fn a_vertical_guide_snaps_x_only_and_a_horizontal_one_y_only() {
    let mut ed = Editor::new();
    ed.exec(Command::SetGuides(vec![v(100.0), h(200.0)]))
        .unwrap();
    let cfg = guides_only(5.0);
    let none = HashSet::new();
    let s = snap_point(&ed.doc, Point::new(103.0, 150.0), &cfg, &none);
    assert!((s.dx + 3.0).abs() < 1e-9 && s.dy == 0.0, "{s:?}");
    assert_eq!(s.guide_x, Some(100.0));
    assert_eq!(s.guide_y, None);
    let s = snap_point(&ed.doc, Point::new(50.0, 197.0), &cfg, &none);
    assert!(s.dx == 0.0 && (s.dy - 3.0).abs() < 1e-9, "{s:?}");
    assert_eq!(s.guide_y, Some(200.0));
    // Out of reach on both axes.
    let s = snap_point(&ed.doc, Point::new(110.0, 210.0), &cfg, &none);
    assert_eq!((s.dx, s.dy, s.guide_x, s.guide_y), (0.0, 0.0, None, None));
}

#[test]
fn the_nearest_guide_wins_and_a_box_snaps_by_any_of_its_edges() {
    let mut ed = Editor::new();
    ed.exec(Command::SetGuides(vec![v(100.0), v(104.0), v(250.0)]))
        .unwrap();
    let cfg = guides_only(6.0);
    let none = HashSet::new();
    let s = snap_point(&ed.doc, Point::new(103.0, 0.0), &cfg, &none);
    assert_eq!(s.guide_x, Some(104.0));
    // A box 100 wide whose right edge is near 250 and whose left edge is far from any guide.
    let s = snap_box(&ed.doc, Rect::new(147.0, 0.0, 247.0, 10.0), &cfg, &none);
    assert!(
        (s.dx - 3.0).abs() < 1e-9 && s.guide_x == Some(250.0),
        "{s:?}"
    );
    // Its centre (at 197) is no good, but the left edge at 100 + 2 is.
    let s = snap_box(&ed.doc, Rect::new(98.0, 0.0, 198.0, 10.0), &cfg, &none);
    assert!(
        (s.dx - 2.0).abs() < 1e-9 && s.guide_x == Some(100.0),
        "{s:?}"
    );
}

#[test]
fn guides_attract_only_when_asked_and_alone_count_as_snapping() {
    let mut ed = Editor::new();
    ed.exec(Command::SetGuides(vec![v(100.0)])).unwrap();
    let none = HashSet::new();
    let mut cfg = guides_only(5.0);
    assert!(!cfg.is_off());
    cfg.guides = false;
    assert!(cfg.is_off());
    let s = snap_point(&ed.doc, Point::new(101.0, 0.0), &cfg, &none);
    assert_eq!(s.guide_x, None);
    assert!(SnapConfig::OFF.is_off());
}

#[test]
fn guides_and_the_grid_work_together_taking_the_closer() {
    let mut ed = Editor::new();
    ed.exec(Command::SetGuides(vec![v(103.0)])).unwrap();
    let cfg = SnapConfig {
        grid: Some(10.0),
        objects: false,
        guides: true,
        tol: 6.0,
        region: None,
    };
    let none = HashSet::new();
    // 102 is 2 from the guide at 103 and 2 from the grid line at 100: the first found stays.
    let s = snap_point(&ed.doc, Point::new(104.0, 0.0), &cfg, &none);
    assert_eq!(
        s.guide_x,
        Some(103.0),
        "1 from the guide against 4 from the grid"
    );
    let s = snap_point(&ed.doc, Point::new(98.0, 0.0), &cfg, &none);
    assert_eq!(
        s.guide_x,
        Some(100.0),
        "2 from the grid against 5 from the guide"
    );
}

// The box around everything is what the canvas keeps the view near; it is free to ask for.
#[test]
fn the_extent_is_the_box_around_every_shape_and_follows_edits() {
    use kurbo::Point;
    use oxi_doc::tools::{shape_from_drag, ShapeOpts, ShapeTool};
    let mut ed = Editor::new();
    assert_eq!(ed.doc.extent(), None);
    let layer = ed.doc.roots()[0];
    let mut add = |a: (f64, f64), b: (f64, f64)| {
        let s = shape_from_drag(
            ShapeTool::Rect,
            Point::new(a.0, a.1),
            Point::new(b.0, b.1),
            ShapeOpts::default(),
        )
        .unwrap();
        ed.add_shape(layer, s).unwrap()
    };
    add((10.0, 20.0), (50.0, 60.0));
    add((300.0, -40.0), (400.0, 10.0));
    // The same box as walking the shapes (their outlines include half the stroke).
    let walked = ed.doc.subtree_bounds(layer).unwrap();
    assert_eq!(ed.doc.extent(), Some(walked));
    assert!(walked.x0 < 10.0 && walked.x1 > 400.0 && walked.y0 < -40.0 && walked.y1 > 60.0);
    // Undoing the second shape shrinks it again.
    ed.undo().unwrap();
    let walked = ed.doc.subtree_bounds(layer).unwrap();
    assert_eq!(ed.doc.extent(), Some(walked));
    assert!(walked.x1 < 100.0);
    ed.undo().unwrap();
    assert_eq!(ed.doc.extent(), None);
}
