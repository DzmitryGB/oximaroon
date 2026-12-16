use kurbo::{Affine, Point, Rect};
use oxi_doc::align::{Align, AlignTo, Distribute};
use oxi_doc::tools::{shape_from_drag, ShapeOpts, ShapeTool};
use oxi_doc::*;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn layer(ed: &Editor) -> ObjId {
    ed.doc.roots()[0]
}

fn rect(ed: &mut Editor, x0: f64, y0: f64, x1: f64, y1: f64) -> ObjId {
    let l = layer(ed);
    let s = shape_from_drag(
        ShapeTool::Rect,
        Point::new(x0, y0),
        Point::new(x1, y1),
        ShapeOpts::default(),
    )
    .unwrap();
    ed.add_shape(l, s).unwrap().0
}

fn bb(ed: &Editor, id: ObjId) -> Rect {
    ed.doc.subtree_bounds(id).unwrap()
}

fn all(ed: &Editor, ids: &[ObjId]) -> Vec<Rect> {
    ids.iter().map(|&i| bb(ed, i)).collect()
}

/// Three boxes of different sizes and places.
fn trio(ed: &mut Editor) -> Vec<ObjId> {
    vec![
        rect(ed, 10.0, 20.0, 50.0, 40.0),
        rect(ed, 100.0, 70.0, 130.0, 160.0),
        rect(ed, 300.0, 5.0, 380.0, 25.0),
    ]
}

#[test]
fn aligning_to_the_selection_lines_up_each_edge_and_centre() {
    for how in [
        Align::Left,
        Align::CenterH,
        Align::Right,
        Align::Top,
        Align::CenterV,
        Align::Bottom,
    ] {
        let mut ed = Editor::new();
        let ids = trio(&mut ed);
        let before = all(&ed, &ids);
        let extent = before.iter().copied().reduce(|a, b| a.union(b)).unwrap();
        ed.align(&ids, how, AlignTo::Selection).unwrap();
        let after = all(&ed, &ids);
        for (b, a) in before.iter().zip(&after) {
            // Sizes never change.
            assert!(
                close(b.width(), a.width()) && close(b.height(), a.height()),
                "{how:?}"
            );
            match how {
                Align::Left => assert!(close(a.x0, extent.x0) && close(a.y0, b.y0), "{how:?}"),
                Align::Right => assert!(close(a.x1, extent.x1) && close(a.y0, b.y0), "{how:?}"),
                Align::CenterH => {
                    assert!(
                        close(a.center().x, extent.center().x) && close(a.y0, b.y0),
                        "{how:?}"
                    )
                }
                Align::Top => assert!(close(a.y0, extent.y0) && close(a.x0, b.x0), "{how:?}"),
                Align::Bottom => assert!(close(a.y1, extent.y1) && close(a.x0, b.x0), "{how:?}"),
                Align::CenterV => {
                    assert!(
                        close(a.center().y, extent.center().y) && close(a.x0, b.x0),
                        "{how:?}"
                    )
                }
            }
        }
        // The selection's own extent is unchanged on the aligned axis for edges.
        let now = after.iter().copied().reduce(|a, b| a.union(b)).unwrap();
        match how {
            Align::Left => assert!(close(now.x0, extent.x0)),
            Align::Right => assert!(close(now.x1, extent.x1)),
            Align::Top => assert!(close(now.y0, extent.y0)),
            Align::Bottom => assert!(close(now.y1, extent.y1)),
            _ => {}
        }
    }
}

#[test]
fn aligning_to_the_page() {
    let mut ed = Editor::new();
    let page = ed.doc.page().rect_of(0);
    let ids = trio(&mut ed);
    ed.align(&ids, Align::Right, AlignTo::Page).unwrap();
    for r in all(&ed, &ids) {
        assert!(close(r.x1, page.x1));
    }
    ed.align(&ids, Align::CenterV, AlignTo::Page).unwrap();
    for r in all(&ed, &ids) {
        assert!(close(r.center().y, page.center().y));
    }
}

#[test]
fn one_object_aligns_to_the_page_whatever_is_asked() {
    let mut ed = Editor::new();
    let page = ed.doc.page().rect_of(0);
    let a = rect(&mut ed, 40.0, 40.0, 90.0, 70.0);
    // Against its own extent there would be nothing to do; it goes to the page instead.
    ed.align(&[a], Align::Left, AlignTo::Selection).unwrap();
    assert!(close(bb(&ed, a).x0, page.x0));
    ed.align(&[a], Align::CenterH, AlignTo::Selection).unwrap();
    assert!(close(bb(&ed, a).center().x, page.center().x));
}

#[test]
fn already_aligned_is_nothing_to_do() {
    let mut ed = Editor::new();
    let a = rect(&mut ed, 10.0, 10.0, 30.0, 30.0);
    let b = rect(&mut ed, 10.0, 50.0, 60.0, 90.0);
    assert!(matches!(
        ed.align(&[a, b], Align::Left, AlignTo::Selection),
        Err(DocError::NothingToDo)
    ));
    let n = ed.can_undo();
    assert!(matches!(
        ed.align(&[a, b], Align::Left, AlignTo::Selection),
        Err(DocError::NothingToDo)
    ));
    assert_eq!(n, ed.can_undo());
}

#[test]
fn an_alignment_is_one_undo_step() {
    let mut ed = Editor::new();
    let ids = trio(&mut ed);
    ed.seal();
    let before = all(&ed, &ids);
    ed.align(&ids, Align::CenterH, AlignTo::Selection).unwrap();
    assert_ne!(before, all(&ed, &ids));
    ed.undo().unwrap();
    assert_eq!(before, all(&ed, &ids));
    ed.redo().unwrap();
    for r in all(&ed, &ids) {
        assert!(close(r.center().x, all(&ed, &ids)[0].center().x));
    }
}

fn five(ed: &mut Editor) -> Vec<ObjId> {
    // Different widths and heights, listed out of order, with uneven gaps.
    vec![
        rect(ed, 300.0, 100.0, 340.0, 120.0),
        rect(ed, 0.0, 0.0, 20.0, 50.0),
        rect(ed, 90.0, 30.0, 150.0, 40.0),
        rect(ed, 160.0, 200.0, 170.0, 260.0),
        rect(ed, 500.0, 10.0, 560.0, 90.0),
    ]
}

fn sorted_by_centre_x(rs: &[Rect]) -> Vec<Rect> {
    let mut v = rs.to_vec();
    v.sort_by(|a, b| a.center().x.total_cmp(&b.center().x));
    v
}

fn sorted_by_centre_y(rs: &[Rect]) -> Vec<Rect> {
    let mut v = rs.to_vec();
    v.sort_by(|a, b| a.center().y.total_cmp(&b.center().y));
    v
}

#[test]
fn equal_distance_between_centres() {
    let mut ed = Editor::new();
    let ids = five(&mut ed);
    let before = sorted_by_centre_x(&all(&ed, &ids));
    ed.distribute(&ids, Distribute::CentersH).unwrap();
    let after = sorted_by_centre_x(&all(&ed, &ids));
    // The outer two stay where they were.
    assert!(close(after[0].x0, before[0].x0) && close(after[4].x0, before[4].x0));
    let step = after[1].center().x - after[0].center().x;
    for w in after.windows(2) {
        assert!(close(w[1].center().x - w[0].center().x, step));
    }
    // Only horizontal movement, and no size changes.
    let now = all(&ed, &ids);
    for (b, a) in all_before(&before, &ed, &ids).iter().zip(&now) {
        assert!(close(b.y0, a.y0) && close(b.width(), a.width()));
    }
}

/// The boxes in `ids` order before the change, recovered from the sorted copy.
fn all_before(sorted: &[Rect], ed: &Editor, ids: &[ObjId]) -> Vec<Rect> {
    // Sizes and y never change in a horizontal distribute, so match by (width, y0).
    ids.iter()
        .map(|&i| {
            let now = bb(ed, i);
            *sorted
                .iter()
                .find(|r| close(r.width(), now.width()) && close(r.y0, now.y0))
                .expect("the same object")
        })
        .collect()
}

#[test]
fn equal_space_between_neighbours() {
    let mut ed = Editor::new();
    let ids = five(&mut ed);
    let before = sorted_by_centre_x(&all(&ed, &ids));
    ed.distribute(&ids, Distribute::GapsH).unwrap();
    let after = sorted_by_centre_x(&all(&ed, &ids));
    assert!(close(after[0].x0, before[0].x0));
    assert!(close(after[4].x1, before[4].x1));
    let gap = after[1].x0 - after[0].x1;
    for w in after.windows(2) {
        assert!(close(w[1].x0 - w[0].x1, gap), "{:?}", after);
    }
    // The sizes survive.
    for (b, a) in before.iter().zip(&after) {
        assert!(close(b.width(), a.width()));
    }
}

#[test]
fn vertical_distribution() {
    let mut ed = Editor::new();
    let ids = five(&mut ed);
    let before = sorted_by_centre_y(&all(&ed, &ids));
    ed.distribute(&ids, Distribute::GapsV).unwrap();
    let after = sorted_by_centre_y(&all(&ed, &ids));
    assert!(close(after[0].y0, before[0].y0) && close(after[4].y1, before[4].y1));
    let gap = after[1].y0 - after[0].y1;
    for w in after.windows(2) {
        assert!(close(w[1].y0 - w[0].y1, gap));
    }
    let mut ed = Editor::new();
    let ids = five(&mut ed);
    ed.distribute(&ids, Distribute::CentersV).unwrap();
    let after = sorted_by_centre_y(&all(&ed, &ids));
    let step = after[1].center().y - after[0].center().y;
    for w in after.windows(2) {
        assert!(close(w[1].center().y - w[0].center().y, step));
    }
}

#[test]
fn distributing_needs_three_and_skips_an_even_spread() {
    let mut ed = Editor::new();
    let a = rect(&mut ed, 0.0, 0.0, 10.0, 10.0);
    let b = rect(&mut ed, 100.0, 0.0, 110.0, 10.0);
    assert!(matches!(
        ed.distribute(&[a, b], Distribute::GapsH),
        Err(DocError::NothingToDo)
    ));
    let c = rect(&mut ed, 50.0, 0.0, 60.0, 10.0);
    // Already evenly spread (equal widths, centres 5, 55, 105).
    assert!(matches!(
        ed.distribute(&[a, b, c], Distribute::GapsH),
        Err(DocError::NothingToDo)
    ));
    assert!(matches!(
        ed.distribute(&[a, b, c], Distribute::CentersH),
        Err(DocError::NothingToDo)
    ));
}

#[test]
fn a_distribution_is_one_undo_step() {
    let mut ed = Editor::new();
    let ids = five(&mut ed);
    ed.seal();
    let before = all(&ed, &ids);
    ed.distribute(&ids, Distribute::GapsH).unwrap();
    ed.undo().unwrap();
    assert_eq!(before, all(&ed, &ids));
}

#[test]
fn objects_inside_a_transformed_group_line_up_as_seen() {
    let mut ed = Editor::new();
    let a = rect(&mut ed, 0.0, 0.0, 40.0, 20.0);
    let b = rect(&mut ed, 60.0, 0.0, 80.0, 30.0);
    let (g, _) = ed.group(&[a, b]).unwrap();
    // Rotate and scale the whole group, so local and world directions differ.
    let t = ed.doc.node(g).unwrap().transform;
    let xf = Affine::translate((200.0, 100.0))
        * Affine::rotate(0.5)
        * Affine::scale_non_uniform(1.5, 0.8)
        * t;
    ed.exec(Command::SetTransform {
        id: g,
        transform: xf,
    })
    .unwrap();
    let loose = rect(&mut ed, 10.0, 300.0, 70.0, 340.0);
    ed.align(&[g, loose], Align::Left, AlignTo::Selection)
        .unwrap();
    assert!(close(bb(&ed, g).x0, bb(&ed, loose).x0));
    ed.align(&[g, loose], Align::Bottom, AlignTo::Selection)
        .unwrap();
    assert!(close(bb(&ed, g).y1, bb(&ed, loose).y1));
}

#[test]
fn nothing_selected_is_nothing_to_do() {
    let mut ed = Editor::new();
    assert!(matches!(
        ed.align(&[], Align::Left, AlignTo::Page),
        Err(DocError::NothingToDo)
    ));
}

#[test]
fn the_pure_functions_follow_the_numbering_the_ui_uses() {
    assert_eq!(Align::from_index(0), Some(Align::Left));
    assert_eq!(Align::from_index(5), Some(Align::Bottom));
    assert_eq!(Align::from_index(6), None);
    assert_eq!(Distribute::from_index(2), Some(Distribute::GapsH));
    assert_eq!(Distribute::from_index(-1), None);
}
