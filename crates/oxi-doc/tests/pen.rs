use kurbo::{PathEl, Point, Vec2};
use oxi_doc::pen::*;

fn pt(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

#[test]
fn corner_anchors_make_straight_lines() {
    let mut p = PenPath::new();
    p.push(pt(0.0, 0.0));
    p.push(pt(10.0, 0.0));
    p.push(pt(10.0, 10.0));
    let els = p.to_bezpath().elements().to_vec();
    assert_eq!(
        els,
        [
            PathEl::MoveTo(pt(0.0, 0.0)),
            PathEl::LineTo(pt(10.0, 0.0)),
            PathEl::LineTo(pt(10.0, 10.0)),
        ]
    );
}

#[test]
fn dragging_makes_a_smooth_anchor_with_mirrored_handles() {
    let mut p = PenPath::new();
    p.push(pt(0.0, 0.0));
    let i = p.push(pt(100.0, 0.0));
    p.set_drag(i, Vec2::new(30.0, 40.0));
    let a = p.anchors[i];
    assert_eq!(a.handle_out, Vec2::new(30.0, 40.0));
    assert_eq!(a.handle_in, Vec2::new(-30.0, -40.0));
    assert_eq!(
        (a.control_in(), a.control_out()),
        (pt(70.0, -40.0), pt(130.0, 40.0))
    );
    // The segment arriving at the smooth anchor is a cubic using its incoming handle.
    let els = p.to_bezpath().elements().to_vec();
    assert_eq!(
        els[1],
        PathEl::CurveTo(pt(0.0, 0.0), pt(70.0, -40.0), pt(100.0, 0.0)),
        "the first anchor is a corner, so its outgoing control sits on it"
    );
}

#[test]
fn a_tiny_drag_stays_a_corner() {
    let mut p = PenPath::new();
    let i = p.push(pt(5.0, 5.0));
    p.set_drag(i, Vec2::new(0.0, 0.0));
    assert_eq!(p.anchors[i], Anchor::corner(pt(5.0, 5.0)));
    // Dragging and then returning to the start removes the handles again.
    p.set_drag(i, Vec2::new(10.0, 0.0));
    p.set_drag(i, Vec2::ZERO);
    assert_eq!(p.anchors[i], Anchor::corner(pt(5.0, 5.0)));
}

#[test]
fn outgoing_handle_shapes_the_next_segment() {
    let mut p = PenPath::new();
    let a = p.push(pt(0.0, 0.0));
    p.set_drag(a, Vec2::new(20.0, 0.0));
    p.push(pt(100.0, 0.0));
    let els = p.to_bezpath().elements().to_vec();
    assert_eq!(
        els[1],
        PathEl::CurveTo(pt(20.0, 0.0), pt(100.0, 0.0), pt(100.0, 0.0))
    );
}

#[test]
fn closing_needs_three_anchors_and_adds_the_closing_segment() {
    let mut p = PenPath::new();
    p.push(pt(0.0, 0.0));
    p.push(pt(10.0, 0.0));
    assert!(!p.close(), "two points cannot be closed");
    assert!(!p.closed);
    p.push(pt(10.0, 10.0));
    assert!(p.close());
    let els = p.to_bezpath().elements().to_vec();
    assert_eq!(els.last(), Some(&PathEl::ClosePath));
    assert!(p.is_valid());
    // A smooth first anchor shapes the closing segment through its incoming handle.
    p.set_drag(0, Vec2::new(0.0, -5.0));
    let els = p.to_bezpath().elements().to_vec();
    let closing = els[els.len() - 2];
    assert_eq!(
        closing,
        PathEl::CurveTo(pt(10.0, 10.0), pt(0.0, 5.0), pt(0.0, 0.0))
    );
}

#[test]
fn hits_start_only_for_a_closable_open_path() {
    let mut p = PenPath::new();
    p.push(pt(0.0, 0.0));
    p.push(pt(50.0, 0.0));
    assert!(!p.hits_start(pt(1.0, 1.0), 5.0), "too short to close");
    p.push(pt(50.0, 50.0));
    assert!(p.hits_start(pt(3.0, 3.0), 5.0));
    assert!(!p.hits_start(pt(8.0, 8.0), 5.0), "outside the tolerance");
    assert!(
        !p.hits_start(pt(50.0, 0.0), 5.0),
        "only the first anchor closes"
    );
    p.close();
    assert!(!p.hits_start(pt(0.0, 0.0), 5.0), "already closed");
}

#[test]
fn preview_adds_a_rubber_band_segment_to_the_cursor() {
    let mut p = PenPath::new();
    assert!(
        p.preview(pt(1.0, 1.0)).elements().is_empty(),
        "no anchors, nothing to preview"
    );
    p.push(pt(0.0, 0.0));
    let els = p.preview(pt(30.0, 40.0)).elements().to_vec();
    assert_eq!(
        els,
        [PathEl::MoveTo(pt(0.0, 0.0)), PathEl::LineTo(pt(30.0, 40.0))]
    );
    // After a drag the rubber band leaves along the outgoing handle.
    p.set_drag(0, Vec2::new(10.0, 0.0));
    let els = p.preview(pt(30.0, 40.0)).elements().to_vec();
    assert_eq!(
        els[1],
        PathEl::CurveTo(pt(10.0, 0.0), pt(30.0, 40.0), pt(30.0, 40.0))
    );
    // The real path ignores the cursor.
    assert_eq!(p.to_bezpath().elements().len(), 1);
}

#[test]
fn pop_removes_the_last_anchor_and_reopens_a_closed_path() {
    let mut p = PenPath::new();
    for (x, y) in [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)] {
        p.push(pt(x, y));
    }
    p.close();
    assert_eq!(p.pop().unwrap().pos, pt(10.0, 10.0));
    assert!(!p.closed);
    assert!(p.is_valid());
    p.pop();
    assert!(!p.is_valid(), "one anchor is not a path");
    p.pop();
    assert!(p.is_empty() && p.pop().is_none());
}

#[test]
fn control_bounds_include_the_handles() {
    let mut p = PenPath::new();
    assert!(p.control_bounds().is_none());
    let i = p.push(pt(50.0, 50.0));
    p.set_drag(i, Vec2::new(30.0, -20.0));
    let b = p.control_bounds().unwrap();
    assert_eq!((b.x0, b.y0, b.x1, b.y1), (20.0, 30.0, 80.0, 70.0));
}

#[test]
fn a_finished_path_becomes_an_object_placed_at_its_first_anchor() {
    use oxi_doc::tools::shape_from_pen;
    use oxi_doc::{Editor, Kind, Paint};
    let mut p = PenPath::new();
    assert!(shape_from_pen(&p).is_none());
    p.push(pt(100.0, 50.0));
    assert!(shape_from_pen(&p).is_none(), "one anchor is not a path");
    p.push(pt(140.0, 50.0));
    let open = shape_from_pen(&p).unwrap();
    assert!(
        open.style.fill.is_none() && open.style.stroke.is_some(),
        "open paths are stroked only"
    );
    p.push(pt(140.0, 90.0));
    p.close();
    let closed = shape_from_pen(&p).unwrap();
    assert!(matches!(closed.style.fill, Some(Paint::Solid(_))));

    // Added to a document, the world-space outline is where it was drawn.
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let (id, _) = ed.add_shape(layer, closed).unwrap();
    assert!(matches!(ed.doc.node(id).unwrap().kind, Kind::Path(_)));
    let b = ed.doc.bounds_of(id).unwrap();
    assert!(
        (b.x0 - 99.5).abs() < 1e-6 && (b.x1 - 140.5).abs() < 1e-6,
        "{b:?}"
    );
    assert_eq!(
        ed.doc.hit_test(pt(135.0, 60.0), 0.0),
        Some(id),
        "the interior is filled"
    );
    assert_eq!(
        ed.doc.hit_test(pt(100.0, 90.0), 0.0),
        None,
        "outside the triangle"
    );
}

fn curved(points: &[(f64, f64)]) -> PenPath {
    let mut p = PenPath::new();
    p.curves = true;
    for &(x, y) in points {
        p.push(pt(x, y));
    }
    p
}

#[test]
fn in_curve_mode_plain_clicks_make_smooth_anchors() {
    let p = curved(&[(0.0, 0.0), (100.0, 100.0), (200.0, 0.0)]);
    // The middle anchor's handles lie along the line from its neighbours, a third of the way each.
    let m = p.anchors[1];
    assert!(m.handle_in.hypot() > 0.0 && m.handle_out.hypot() > 0.0);
    assert!(
        m.handle_in.cross(m.handle_out).abs() < 1e-9,
        "the handles are in line"
    );
    assert!(
        m.handle_in.dot(m.handle_out) < 0.0,
        "and point opposite ways"
    );
    // Here that line is horizontal, so the path flows through the peak.
    assert!(m.handle_out.y.abs() < 1e-9 && m.handle_out.x > 0.0);
    // The ends point at their one neighbour: the path starts straight at the next anchor.
    assert_eq!(p.anchors[0].handle_in, Vec2::ZERO);
    assert!((p.anchors[0].handle_out - Vec2::new(100.0, 100.0) / 3.0).hypot() < 1e-9);
    // Every segment is a curve, not a line.
    let els = p.to_bezpath().elements().to_vec();
    assert!(
        els[1..].iter().all(|e| matches!(e, PathEl::CurveTo(..))),
        "{els:?}"
    );
}

#[test]
fn curve_mode_off_still_makes_corners() {
    let mut p = PenPath::new();
    for (x, y) in [(0.0, 0.0), (100.0, 100.0), (200.0, 0.0)] {
        p.push(pt(x, y));
    }
    assert!(p
        .anchors
        .iter()
        .all(|a| a.handle_in == Vec2::ZERO && a.handle_out == Vec2::ZERO));
}

#[test]
fn the_handles_follow_the_neighbours_as_points_are_added_and_removed() {
    let mut p = curved(&[(0.0, 0.0), (100.0, 0.0)]);
    let before = p.anchors[1];
    assert_eq!(
        before.handle_out,
        Vec2::ZERO,
        "the last point has nothing after it yet"
    );
    p.push(pt(200.0, 100.0));
    assert!(
        p.anchors[1].handle_out.hypot() > 0.0,
        "adding a point bends the one before it"
    );
    p.pop();
    assert_eq!(
        p.anchors[1], before,
        "taking it away restores the old shape"
    );
}

#[test]
fn dragging_a_point_in_curve_mode_wins_over_the_computed_handles() {
    let mut p = curved(&[(0.0, 0.0), (100.0, 100.0)]);
    p.set_drag(1, Vec2::new(0.0, 40.0));
    p.push(pt(200.0, 0.0));
    p.push(pt(300.0, 100.0));
    // The hand-pulled anchor keeps its mirrored vertical handles, whatever its neighbours do.
    assert_eq!(p.anchors[1].handle_out, Vec2::new(0.0, 40.0));
    assert_eq!(p.anchors[1].handle_in, Vec2::new(0.0, -40.0));
    // The others are still computed.
    assert!(p.anchors[2].handle_out.hypot() > 0.0);
    // A click without a drag on a computed anchor leaves it as computed.
    let h = p.anchors[3].handle_in;
    p.set_drag(3, Vec2::ZERO);
    assert_eq!(p.anchors[3].handle_in, h);
}

#[test]
fn a_closed_curve_is_smooth_all_the_way_round() {
    let mut p = curved(&[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)]);
    assert!(p.close());
    // Every anchor, the first and last included, now has handles in line.
    for a in &p.anchors {
        assert!(a.handle_in.hypot() > 0.0 && a.handle_out.hypot() > 0.0);
        assert!(a.handle_in.cross(a.handle_out).abs() < 1e-6);
    }
    let els = p.to_bezpath().elements().to_vec();
    assert_eq!(
        els.iter()
            .filter(|e| matches!(e, PathEl::CurveTo(..)))
            .count(),
        4
    );
    assert!(matches!(els.last(), Some(PathEl::ClosePath)));
}

#[test]
fn the_rubber_band_bends_the_way_the_next_click_will() {
    let p = curved(&[(0.0, 0.0), (100.0, 100.0)]);
    let cursor = pt(200.0, 0.0);
    let band = p.preview(cursor);
    let mut after = p.clone();
    after.push(cursor);
    assert_eq!(band.elements(), after.to_bezpath().elements());
    // Without curve mode the band is a straight line, as before.
    let mut q = PenPath::new();
    q.push(pt(0.0, 0.0));
    q.push(pt(100.0, 100.0));
    assert!(matches!(
        q.preview(cursor).elements().last(),
        Some(PathEl::LineTo(_))
    ));
}

#[test]
fn coincident_neighbours_do_not_blow_up() {
    let p = curved(&[(0.0, 0.0), (50.0, 50.0), (0.0, 0.0)]);
    for a in &p.anchors {
        assert!(a.handle_in.x.is_finite() && a.handle_out.x.is_finite());
    }
}

#[test]
fn a_curved_paths_box_is_what_is_drawn_not_its_control_points() {
    use kurbo::Shape;
    use oxi_doc::tools::shape_from_pen;
    use oxi_doc::Editor;
    // A closed curve whose handles reach far outside the curve itself.
    let mut p = PenPath::new();
    p.push(pt(100.0, 100.0));
    p.set_drag(0, Vec2::new(0.0, 400.0));
    p.push(pt(300.0, 100.0));
    p.set_drag(1, Vec2::new(0.0, -400.0));
    p.push(pt(200.0, 300.0));
    p.close();
    let path = p.to_bezpath();
    let drawn = path.bounding_box();
    assert!(
        path.control_box().height() > drawn.height() + 100.0,
        "the test needs handles well outside the curve"
    );

    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let (id, _) = ed.add_shape(layer, shape_from_pen(&p).unwrap()).unwrap();
    // The object's box (with half the 1 px outline) hugs the curve.
    let b = ed.doc.bounds_of(id).unwrap();
    assert!(
        (b.x0 - (drawn.x0 - 0.5)).abs() < 1e-6 && (b.x1 - (drawn.x1 + 0.5)).abs() < 1e-6,
        "{b:?} {drawn:?}"
    );
    assert!(
        (b.y0 - (drawn.y0 - 0.5)).abs() < 1e-6 && (b.y1 - (drawn.y1 + 0.5)).abs() < 1e-6,
        "{b:?} {drawn:?}"
    );
    // And so does the size a typed width and height refer to.
    let g = ed.doc.geometry_bounds(&[id]).unwrap();
    assert!(
        (g.height() - drawn.height()).abs() < 1e-6,
        "{g:?} {drawn:?}"
    );
    // A click on empty canvas beside the curve, inside the old control box, no longer picks it.
    assert!(ed.doc.hit_test(pt(100.0, 450.0), 3.0).is_none());
}

#[test]
fn a_single_point_can_be_smooth_or_a_corner_whatever_the_mode() {
    // Mode off: a corner, a smooth point, a corner.
    let mut p = PenPath::new();
    p.push(pt(0.0, 0.0));
    p.push_with(pt(100.0, 100.0), true);
    p.push(pt(200.0, 0.0));
    assert_eq!(p.anchors[0].handle_out, Vec2::ZERO);
    assert!(p.anchors[1].handle_in.hypot() > 0.0 && p.anchors[1].handle_out.hypot() > 0.0);
    assert_eq!(p.anchors[2].handle_in, Vec2::ZERO);
    // Mode on: smooth, a corner, smooth.
    let mut q = PenPath::new();
    q.curves = true;
    q.push(pt(0.0, 0.0));
    q.push_with(pt(100.0, 100.0), false);
    q.push(pt(200.0, 0.0));
    assert_eq!(q.anchors[1].handle_in, Vec2::ZERO);
    assert_eq!(q.anchors[1].handle_out, Vec2::ZERO);
    assert!(q.anchors[0].handle_out.hypot() > 0.0 && q.anchors[2].handle_in.hypot() > 0.0);
}
