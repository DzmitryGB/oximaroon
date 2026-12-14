use kurbo::{Point, Rect};
use oxi_doc::gradient::*;
use oxi_doc::tools::{shape_from_drag, ShapeOpts, ShapeTool};
use oxi_doc::*;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn stop(o: f32, c: [u8; 4]) -> GradientStop {
    GradientStop {
        offset: o,
        color: c,
    }
}

fn red_blue() -> Vec<GradientStop> {
    vec![stop(0.0, [255, 0, 0, 255]), stop(1.0, [0, 0, 255, 255])]
}

fn add(ed: &mut Editor, tool: ShapeTool, x0: f64, y0: f64, x1: f64, y1: f64) -> ObjId {
    let l = ed.doc.roots()[0];
    let s = shape_from_drag(
        tool,
        Point::new(x0, y0),
        Point::new(x1, y1),
        ShapeOpts::default(),
    )
    .unwrap();
    ed.add_shape(l, s).unwrap().0
}

fn fill_of(ed: &Editor, id: ObjId) -> Paint {
    ed.doc.node(id).unwrap().style.fill.clone().unwrap()
}

#[test]
fn linear_runs_corner_to_corner_at_zero_and_ninety_degrees() {
    let b = Rect::new(10.0, 20.0, 110.0, 60.0);
    let Paint::Linear {
        p0, p1, transform, ..
    } = make_paint(GradientKind::Linear, 0.0, &red_blue(), b)
    else {
        panic!()
    };
    assert_eq!(transform, kurbo::Affine::IDENTITY);
    assert!(close(p0.x, 10.0) && close(p0.y, 40.0), "{p0:?}");
    assert!(close(p1.x, 110.0) && close(p1.y, 40.0), "{p1:?}");
    let Paint::Linear { p0, p1, .. } = make_paint(GradientKind::Linear, 90.0, &red_blue(), b)
    else {
        panic!()
    };
    assert!(close(p0.x, 60.0) && close(p0.y, 20.0), "{p0:?}");
    assert!(close(p1.x, 60.0) && close(p1.y, 60.0), "{p1:?}");
}

#[test]
fn diagonal_reaches_the_corners_of_the_box() {
    let b = Rect::new(0.0, 0.0, 100.0, 100.0);
    let Paint::Linear { p0, p1, .. } = make_paint(GradientKind::Linear, 45.0, &red_blue(), b)
    else {
        panic!()
    };
    // At 45 degrees the line is the box's diagonal, so its ends are the opposite corners.
    assert!(close(p0.x, 0.0) && close(p0.y, 0.0), "{p0:?}");
    assert!(close(p1.x, 100.0) && close(p1.y, 100.0), "{p1:?}");
    let mid = Point::new((p0.x + p1.x) / 2.0, (p0.y + p1.y) / 2.0);
    assert!(close(mid.x, 50.0) && close(mid.y, 50.0));
}

#[test]
fn radial_follows_the_shape_of_the_box() {
    let b = Rect::new(0.0, 0.0, 200.0, 100.0);
    let Paint::Radial {
        center,
        radius,
        transform,
        ..
    } = make_paint(GradientKind::Radial, 0.0, &red_blue(), b)
    else {
        panic!()
    };
    assert_eq!(center, Point::ZERO);
    assert!(close(radius, 1.0));
    // Gradient space (1, 0) is the right edge midpoint, (0, 1) the bottom one.
    let r = transform * Point::new(1.0, 0.0);
    let d = transform * Point::new(0.0, 1.0);
    assert!(close(r.x, 200.0) && close(r.y, 50.0), "{r:?}");
    assert!(close(d.x, 100.0) && close(d.y, 100.0), "{d:?}");
}

#[test]
fn stops_are_sorted_clamped_and_never_fewer_than_two() {
    let s = clean_stops(&[
        stop(1.5, [1, 1, 1, 255]),
        stop(-1.0, [2, 2, 2, 255]),
        stop(0.5, [3, 3, 3, 255]),
    ]);
    let o: Vec<f32> = s.iter().map(|x| x.offset).collect();
    assert_eq!(o, vec![0.0, 0.5, 1.0]);
    assert_eq!(s[0].color[0], 2);
    assert_eq!(clean_stops(&[]).len(), 2);
    let one = clean_stops(&[stop(0.3, [9, 9, 9, 255])]);
    assert_eq!(one.len(), 2);
    assert_eq!(one[0].color, one[1].color);
    assert!(
        clean_stops(&[stop(f32::NAN, [0, 0, 0, 255]), stop(1.0, [1, 1, 1, 255])])[0].offset == 0.0
    );
}

#[test]
fn a_degenerate_box_still_makes_a_usable_paint() {
    let line = Rect::new(5.0, 5.0, 105.0, 5.0);
    for kind in [GradientKind::Linear, GradientKind::Radial] {
        let p = make_paint(kind, 90.0, &red_blue(), line);
        let info = describe(&p).unwrap();
        assert_eq!(info.stops.len(), 2);
    }
    let dot = Rect::new(1.0, 1.0, 1.0, 1.0);
    let Paint::Linear { p0, p1, .. } = make_paint(GradientKind::Linear, 0.0, &red_blue(), dot)
    else {
        panic!()
    };
    assert!((p1 - p0).hypot() > 0.0);
}

#[test]
fn describe_reads_back_what_make_paint_built() {
    let b = Rect::new(0.0, 0.0, 80.0, 50.0);
    for angle in [0.0, 30.0, 90.0, -45.0, 180.0] {
        let p = make_paint(GradientKind::Linear, angle, &red_blue(), b);
        let info = describe(&p).unwrap();
        assert_eq!(info.kind, GradientKind::Linear);
        assert!(close(info.angle, angle), "{angle} -> {}", info.angle);
        assert_eq!(info.stops, red_blue());
    }
    let info = describe(&make_paint(GradientKind::Radial, 0.0, &red_blue(), b)).unwrap();
    assert_eq!(info.kind, GradientKind::Radial);
    assert!(describe(&Paint::Solid([1, 2, 3, 255])).is_none());
}

#[test]
fn describe_follows_an_imported_gradients_transform() {
    // A bounding-box gradient from SVG: p0 -> p1 is (0,0) -> (1,0) in box units, scaled to 100 x 50.
    let p = Paint::Linear {
        p0: Point::new(0.0, 0.0),
        p1: Point::new(0.0, 1.0),
        transform: kurbo::Affine::scale_non_uniform(100.0, 50.0),
        stops: red_blue(),
    };
    assert!(close(describe(&p).unwrap().angle, 90.0));
}

#[test]
fn default_stops_fade_to_white_or_black() {
    let d = default_stops([30, 60, 200, 255]);
    assert_eq!(d[0].color, [30, 60, 200, 255]);
    assert_eq!(d[1].color, [255, 255, 255, 255]);
    let l = default_stops([250, 250, 240, 255]);
    assert_eq!(l[1].color, [0, 0, 0, 255]);
    assert_eq!(default_stops([10, 10, 10, 128])[1].color[3], 128);
}

#[test]
fn each_shape_gets_a_gradient_sized_to_itself_in_one_undo_step() {
    let mut ed = Editor::new();
    let a = add(&mut ed, ShapeTool::Rect, 0.0, 0.0, 100.0, 40.0);
    let b = add(&mut ed, ShapeTool::Ellipse, 300.0, 300.0, 400.0, 500.0);
    let before_a = fill_of(&ed, a);
    let cmd = ed
        .doc
        .gradient_fill_command(&[a, b], GradientKind::Linear, 0.0, &red_blue());
    ed.exec(cmd).unwrap();
    let Paint::Linear { p0, p1, .. } = fill_of(&ed, a) else {
        panic!()
    };
    assert!(close(p0.x, 0.0) && close(p1.x, 100.0), "{p0:?} {p1:?}");
    // The ellipse is centred on its own origin: its local box runs from -rx to rx.
    let Paint::Linear { p0, p1, .. } = fill_of(&ed, b) else {
        panic!()
    };
    assert!(close(p0.x, -50.0) && close(p1.x, 50.0), "{p0:?} {p1:?}");
    ed.undo().unwrap();
    assert_eq!(fill_of(&ed, a), before_a);
    assert!(matches!(fill_of(&ed, b), Paint::Solid(_)));
    ed.redo().unwrap();
    assert!(matches!(fill_of(&ed, b), Paint::Linear { .. }));
}

#[test]
fn a_group_passes_the_gradient_to_each_member() {
    let mut ed = Editor::new();
    let a = add(&mut ed, ShapeTool::Rect, 0.0, 0.0, 10.0, 10.0);
    let b = add(&mut ed, ShapeTool::Rect, 50.0, 0.0, 90.0, 20.0);
    let g = ed.group(&[a, b]).unwrap().0;
    let cmd = ed
        .doc
        .gradient_fill_command(&[g], GradientKind::Radial, 0.0, &red_blue());
    ed.exec(cmd).unwrap();
    assert!(matches!(fill_of(&ed, a), Paint::Radial { .. }));
    assert!(matches!(fill_of(&ed, b), Paint::Radial { .. }));
}

#[test]
fn an_unchanged_gradient_does_nothing() {
    let mut ed = Editor::new();
    let a = add(&mut ed, ShapeTool::Rect, 0.0, 0.0, 100.0, 40.0);
    let cmd = ed
        .doc
        .gradient_fill_command(&[a], GradientKind::Linear, 0.0, &red_blue());
    ed.exec(cmd).unwrap();
    let cmd = ed
        .doc
        .gradient_fill_command(&[a], GradientKind::Linear, 0.0, &red_blue());
    assert!(matches!(&cmd, Command::Batch(c) if c.is_empty()));
}

#[test]
fn a_gradient_fill_survives_save_and_load() {
    let mut ed = Editor::new();
    let a = add(&mut ed, ShapeTool::Ellipse, 0.0, 0.0, 120.0, 60.0);
    let cmd = ed
        .doc
        .gradient_fill_command(&[a], GradientKind::Radial, 0.0, &red_blue());
    ed.exec(cmd).unwrap();
    let want = fill_of(&ed, a);
    let mut bytes = Vec::new();
    ed.doc.save(&mut bytes).unwrap();
    let back = Document::load(&bytes[..]).unwrap();
    assert_eq!(back.node(a).unwrap().style.fill.clone().unwrap(), want);
}
