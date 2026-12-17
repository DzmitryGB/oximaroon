use kurbo::{BezPath, PathEl, Point, Shape};
use oxi_doc::tools::{drag_box, shape_from_drag, Preset, ShapeOpts, ShapeTool};
use oxi_doc::*;

fn path_of(s: &oxi_doc::tools::NewShape) -> &BezPath {
    match &s.kind {
        Kind::Path(p) => p,
        other => panic!("a path was expected, not {other:?}"),
    }
}

fn drag(p: Preset, a: (f64, f64), b: (f64, f64), o: ShapeOpts) -> Option<oxi_doc::tools::NewShape> {
    shape_from_drag(
        ShapeTool::Preset(p),
        Point::new(a.0, a.1),
        Point::new(b.0, b.1),
        o,
    )
}

/// The corner points of a closed straight-sided path.
fn corners(p: &BezPath) -> Vec<Point> {
    p.elements()
        .iter()
        .filter_map(|e| match e {
            PathEl::MoveTo(q) | PathEl::LineTo(q) => Some(*q),
            _ => None,
        })
        .collect()
}

#[test]
fn tool_numbers_ten_and_up_are_the_presets() {
    assert_eq!(ShapeTool::from_index(0), Some(ShapeTool::Rect));
    assert_eq!(ShapeTool::from_index(1), Some(ShapeTool::Ellipse));
    assert_eq!(ShapeTool::from_index(2), Some(ShapeTool::Line));
    assert_eq!(
        ShapeTool::from_index(10),
        Some(ShapeTool::Preset(Preset::Triangle))
    );
    assert_eq!(
        ShapeTool::from_index(21),
        Some(ShapeTool::Preset(Preset::Cross))
    );
    for i in [-1, 3, 5, 9, 22, 1000] {
        assert_eq!(ShapeTool::from_index(i), None, "{i}");
    }
    for (k, p) in Preset::ALL.iter().enumerate() {
        assert_eq!(Preset::from_index(10 + k as i32), Some(*p));
        assert!(!p.name().is_empty());
    }
}

#[test]
fn every_preset_is_a_closed_path_that_fills_the_dragged_box() {
    for p in Preset::ALL {
        for (w, h) in [(200.0, 120.0), (50.0, 300.0), (80.0, 80.0)] {
            let s = drag(p, (30.0, 40.0), (30.0 + w, 40.0 + h), ShapeOpts::default()).unwrap();
            let path = path_of(&s);
            assert!(
                matches!(path.elements().last(), Some(PathEl::ClosePath)),
                "{p:?}"
            );
            let b = path.bounding_box();
            let tol = 1e-9;
            assert!(
                b.x0.abs() < tol
                    && b.y0.abs() < tol
                    && (b.x1 - w).abs() < 1e-6
                    && (b.y1 - h).abs() < 1e-6,
                "{p:?} {w}x{h}: {b:?}"
            );
            // Placed at the drag's corner, with the default fill and outline.
            assert_eq!(
                s.transform.translation(),
                kurbo::Vec2::new(30.0, 40.0),
                "{p:?}"
            );
            assert!(s.style.fill.is_some() && s.style.stroke.is_some());
        }
    }
}

#[test]
fn a_drag_in_any_direction_gives_the_same_box() {
    let a = drag(
        Preset::Star5,
        (10.0, 10.0),
        (110.0, 90.0),
        ShapeOpts::default(),
    )
    .unwrap();
    let b = drag(
        Preset::Star5,
        (110.0, 90.0),
        (10.0, 10.0),
        ShapeOpts::default(),
    )
    .unwrap();
    assert_eq!(a.transform.translation(), b.transform.translation());
    assert_eq!(path_of(&a).bounding_box(), path_of(&b).bounding_box());
}

#[test]
fn corner_counts() {
    let n = |p: Preset| {
        corners(path_of(
            &drag(p, (0.0, 0.0), (100.0, 100.0), ShapeOpts::default()).unwrap(),
        ))
        .len()
    };
    assert_eq!(n(Preset::Triangle), 3);
    assert_eq!(n(Preset::RightTriangle), 3);
    assert_eq!(n(Preset::Diamond), 4);
    assert_eq!(n(Preset::Pentagon), 5);
    assert_eq!(n(Preset::Hexagon), 6);
    assert_eq!(n(Preset::Octagon), 8);
    assert_eq!(n(Preset::Star4), 8);
    assert_eq!(n(Preset::Star5), 10);
    assert_eq!(n(Preset::Star6), 12);
    assert_eq!(n(Preset::Arrow), 7);
    assert_eq!(n(Preset::Cross), 12);
}

#[test]
fn shift_makes_the_regular_shape() {
    let shift = ShapeOpts {
        constrain: true,
        ..Default::default()
    };
    for p in [
        Preset::Triangle,
        Preset::Pentagon,
        Preset::Hexagon,
        Preset::Octagon,
    ] {
        // A wide, flat drag: the regular shape still comes out regular, however it was dragged.
        for end in [(400.0, 100.0), (60.0, 300.0), (-250.0, -90.0)] {
            let s = drag(p, (0.0, 0.0), end, shift).unwrap();
            let pts = corners(path_of(&s));
            let side = |i: usize| (pts[(i + 1) % pts.len()] - pts[i]).hypot();
            let first = side(0);
            for i in 1..pts.len() {
                assert!(
                    (side(i) - first).abs() < 1e-6 * first.max(1.0),
                    "{p:?} {end:?}: side {i}"
                );
            }
        }
    }
    // The box holds the drag and has the shape's proportions.
    let r = drag_box(
        ShapeTool::Preset(Preset::Hexagon),
        Point::new(0.0, 0.0),
        Point::new(300.0, 100.0),
        shift,
    );
    assert!((r.width() / r.height() - Preset::Hexagon.aspect()).abs() < 1e-9);
    assert!(r.width() >= 300.0 - 1e-9 && r.x0 == 0.0 && r.y0 == 0.0);
    // Without Shift the drag's own box is used; with Alt it grows from the start point.
    let free = drag_box(
        ShapeTool::Preset(Preset::Hexagon),
        Point::new(0.0, 0.0),
        Point::new(300.0, 100.0),
        ShapeOpts::default(),
    );
    assert_eq!((free.width(), free.height()), (300.0, 100.0));
    let centred = drag_box(
        ShapeTool::Preset(Preset::Star5),
        Point::new(100.0, 100.0),
        Point::new(150.0, 130.0),
        ShapeOpts {
            from_center: true,
            ..Default::default()
        },
    );
    assert_eq!((centred.center().x, centred.center().y), (100.0, 100.0));
}

#[test]
fn an_empty_drag_makes_nothing() {
    for p in Preset::ALL {
        assert!(
            drag(p, (5.0, 5.0), (5.0, 80.0), ShapeOpts::default()).is_none(),
            "{p:?}"
        );
        assert!(
            drag(p, (5.0, 5.0), (5.0, 5.0), ShapeOpts::default()).is_none(),
            "{p:?}"
        );
    }
}

#[test]
fn a_preset_is_added_edited_and_undone_like_any_shape() {
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let s = drag(
        Preset::Heart,
        (10.0, 10.0),
        (110.0, 100.0),
        ShapeOpts::default(),
    )
    .unwrap();
    let (id, _) = ed.add_shape(layer, s).unwrap();
    let b = ed.doc.subtree_bounds(id).unwrap();
    // The outline plus half the 1 px stroke.
    assert!(
        (b.width() - 101.0).abs() < 1.0 && (b.height() - 91.0).abs() < 1.0,
        "{b:?}"
    );
    ed.undo().unwrap();
    assert!(ed.doc.subtree_bounds(layer).is_none());
}
