//! Gradients made in the editor (not imported) are drawn on the canvas the way an independent
//! reader draws the SVG we export for them.

mod common;
use common::*;
use oxi_doc::gradient::GradientKind;
use oxi_doc::kurbo::{Affine, Point};
use oxi_doc::tools::{shape_from_drag, ShapeOpts, ShapeTool};
use oxi_doc::{Command, Editor, GradientStop, ObjId};

fn stop(o: f32, c: [u8; 4]) -> GradientStop {
    GradientStop {
        offset: o,
        color: c,
    }
}

fn three() -> Vec<GradientStop> {
    vec![
        stop(0.0, [220, 30, 30, 255]),
        stop(0.45, [250, 220, 40, 255]),
        stop(1.0, [20, 60, 200, 255]),
    ]
}

fn shape(ed: &mut Editor, tool: ShapeTool, a: (f64, f64), b: (f64, f64)) -> ObjId {
    let l = ed.doc.roots()[0];
    let s = shape_from_drag(
        tool,
        Point::new(a.0, a.1),
        Point::new(b.0, b.1),
        ShapeOpts::default(),
    )
    .unwrap();
    ed.add_shape(l, s).unwrap().0
}

fn fill(ed: &mut Editor, id: ObjId, kind: GradientKind, angle: f64) {
    let cmd = ed.doc.gradient_fill_command(&[id], kind, angle, &three());
    ed.exec(cmd).unwrap();
}

/// Drop the outlines (an outline widens the exported viewBox) and move everything so the drawing's
/// top-left corner is at the origin, where our render starts; returns the size to compare at.
fn tidy(ed: &mut Editor, ids: &[ObjId]) -> (f64, f64) {
    let cmd = ed.doc.restyle_command(ids, |s| s.stroke = None);
    ed.exec(cmd).unwrap();
    let mut u: Option<oxi_doc::kurbo::Rect> = None;
    for id in ids {
        let b = ed.doc.bounds_of(*id).unwrap();
        u = Some(u.map_or(b, |x| x.union(b)));
    }
    let u = u.unwrap();
    for id in ids {
        let t = ed.doc.node(*id).unwrap().transform;
        ed.exec(Command::SetTransform {
            id: *id,
            transform: Affine::translate((-u.x0, -u.y0)) * t,
        })
        .unwrap();
    }
    (u.width(), u.height())
}

/// Our render of `ed` against resvg's render of the SVG we export for it.
fn against_svg(ed: &Editor, size: (f64, f64)) -> Diff {
    let svg = oxi_doc::svg::to_svg(&ed.doc);
    let (scale, w, h) = fit(size, 400.0);
    let ours = render_doc(ed, w, h, scale);
    let theirs = render_svg(svg.as_bytes(), w, h, scale).expect("resvg renders our export");
    diff(&ours, &theirs, 48)
}

#[test]
fn linear_gradients_at_several_angles_match() {
    for angle in [0.0, 90.0, 35.0, -60.0, 180.0] {
        let mut ed = Editor::new();
        let r = shape(&mut ed, ShapeTool::Rect, (20.0, 30.0), (220.0, 130.0));
        fill(&mut ed, r, GradientKind::Linear, angle);
        let size = tidy(&mut ed, &[r]);
        let d = against_svg(&ed, size);
        assert!(d.ink > 5000, "angle {angle}: nothing drawn ({})", d.ink);
        assert!(
            d.differ * 100 <= d.ink,
            "angle {angle}: {} of {} drawn pixels differ (worst {})",
            d.differ,
            d.ink,
            d.worst
        );
    }
}

#[test]
fn radial_gradient_follows_a_wide_ellipse() {
    let mut ed = Editor::new();
    let e = shape(&mut ed, ShapeTool::Ellipse, (20.0, 40.0), (260.0, 120.0));
    fill(&mut ed, e, GradientKind::Radial, 0.0);
    let size = tidy(&mut ed, &[e]);
    let d = against_svg(&ed, size);
    assert!(d.ink > 5000, "{}", d.ink);
    assert!(
        d.differ * 100 <= d.ink,
        "{} of {} drawn pixels differ (worst {})",
        d.differ,
        d.ink,
        d.worst
    );
}

#[test]
fn a_rotated_and_scaled_object_carries_its_gradient_along() {
    let mut ed = Editor::new();
    let r = shape(&mut ed, ShapeTool::Rect, (0.0, 0.0), (160.0, 60.0));
    fill(&mut ed, r, GradientKind::Linear, 20.0);
    let e = shape(&mut ed, ShapeTool::Ellipse, (0.0, 0.0), (100.0, 100.0));
    fill(&mut ed, e, GradientKind::Radial, 0.0);
    let t = Affine::translate((150.0, 120.0))
        * Affine::rotate(0.6)
        * Affine::scale_non_uniform(1.4, 0.8);
    ed.exec(Command::SetTransform {
        id: r,
        transform: t,
    })
    .unwrap();
    let size = tidy(&mut ed, &[r, e]);
    let d = against_svg(&ed, size);
    assert!(d.ink > 5000, "{}", d.ink);
    assert!(
        d.differ * 100 <= d.ink,
        "{} of {} drawn pixels differ (worst {})",
        d.differ,
        d.ink,
        d.worst
    );
}

#[test]
fn gradients_with_see_through_stops_export_to_pdf() {
    let mut ed = Editor::new();
    let r = shape(&mut ed, ShapeTool::Rect, (0.0, 0.0), (200.0, 100.0));
    let stops = vec![stop(0.0, [200, 0, 0, 255]), stop(1.0, [200, 0, 0, 0])];
    let cmd = ed
        .doc
        .gradient_fill_command(&[r], GradientKind::Linear, 0.0, &stops);
    ed.exec(cmd).unwrap();
    let pdf = oxi_interop::export_pdf(&ed.doc, &oxi_interop::PdfOptions::default()).unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    assert!(pdf.len() > 500);
}
