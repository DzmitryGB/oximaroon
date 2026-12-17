use kurbo::{Point, Rect};
use oxi_doc::align::{Align, AlignTo};
use oxi_doc::tools::{shape_from_drag, ShapeOpts, ShapeTool};
use oxi_doc::*;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn layer(ed: &Editor) -> ObjId {
    ed.doc.roots()[0]
}

/// A rectangle `w` by `h` with its top-left corner at (`x`, `y`) of page `page`.
fn on_page(ed: &mut Editor, page: usize, x: f64, y: f64, w: f64, h: f64) -> ObjId {
    let l = layer(ed);
    let y = ed.doc.page().rect_of(page).y0 + y;
    let s = shape_from_drag(
        ShapeTool::Rect,
        Point::new(x, y),
        Point::new(x + w, y + h),
        ShapeOpts::default(),
    )
    .unwrap();
    ed.add_shape(l, s).unwrap().0
}

fn bb(ed: &Editor, id: ObjId) -> Rect {
    ed.doc.subtree_bounds(id).unwrap()
}

/// A document of `n` pages with one rectangle at the same place on each.
fn pages(n: u32) -> (Editor, Vec<ObjId>) {
    let mut ed = Editor::new();
    let mut ids = vec![on_page(&mut ed, 0, 100.0, 100.0, 50.0, 40.0)];
    for _ in 1..n {
        ed.add_page(ed.doc.page().count as usize).unwrap();
        let k = ed.doc.page().count as usize - 1;
        ids.push(on_page(&mut ed, k, 100.0, 100.0, 50.0, 40.0));
    }
    ed.seal();
    (ed, ids)
}

/// Where each object is on its page, as (page, x, y).
fn places(ed: &Editor, ids: &[ObjId]) -> Vec<(usize, f64, f64)> {
    ids.iter()
        .map(|&id| {
            let b = bb(ed, id);
            let p = ed.doc.page_of(b);
            let o = ed.doc.page().rect_of(p);
            // The box includes half the stroke: whole units are what is meant.
            (p, (b.x0 - o.x0).round(), (b.y0 - o.y0).round())
        })
        .collect()
}

#[test]
fn the_pages_are_a_stack_with_a_gap() {
    let p = Page {
        count: 3,
        ..Page::a4()
    };
    let r1 = p.rect_of(1);
    assert!(close(r1.y0, p.height + PAGE_GAP) && close(r1.height(), p.height) && close(r1.x0, 0.0));
    assert!(close(p.step(), p.height + PAGE_GAP));
    assert_eq!(p.rects().count(), 3);
    assert!(close(p.span().y1, p.rect_of(2).y1) && close(p.span().width(), p.width));
    // A point is on a page, in the gap (on none) or off the stack.
    assert_eq!(p.index_at(Point::new(10.0, 10.0)), Some(0));
    assert_eq!(p.index_at(Point::new(50.0, r1.y0 + 5.0)), Some(1));
    assert_eq!(p.index_at(Point::new(50.0, p.height + 10.0)), None);
    assert_eq!(p.index_at(Point::new(-5.0, 10.0)), None);
    // The nearest page is also defined for those.
    assert_eq!(p.nearest(Point::new(50.0, p.height + 10.0)), 0);
    assert_eq!(p.nearest(Point::new(50.0, r1.y0 - 5.0)), 1);
    assert_eq!(p.nearest(Point::new(50.0, -9000.0)), 0);
    assert_eq!(p.nearest(Point::new(50.0, 9e6)), 2);
}

#[test]
fn objects_belong_to_the_page_their_middle_is_on() {
    let (mut ed, ids) = pages(2);
    // Off the pages entirely, in the gap and straddling the first page's bottom edge.
    let beside = on_page(&mut ed, 0, 5000.0, 100.0, 50.0, 40.0);
    let height = ed.doc.page().height;
    let gap = on_page(&mut ed, 0, 100.0, height + 5.0, 30.0, 30.0);
    let edge = on_page(&mut ed, 0, 100.0, height - 90.0, 30.0, 100.0);
    let items = ed.doc.page_items();
    assert_eq!(items.len(), 2);
    assert!(items[0].contains(&ids[0]) && items[1].contains(&ids[1]));
    assert!(
        items[0].contains(&edge),
        "its middle is above the bottom edge, on the page"
    );
    assert!(!items.concat().contains(&beside));
    assert!(!items.concat().contains(&gap));
}

#[test]
fn adding_a_page_moves_the_later_ones_along_in_one_undo_step() {
    let (mut ed, ids) = pages(3);
    let before = places(&ed, &ids);
    assert_eq!(
        before,
        vec![(0, 100.0, 100.0), (1, 100.0, 100.0), (2, 100.0, 100.0)]
    );
    let depth = ed.undo_depth();
    ed.add_page(1).unwrap();
    assert_eq!(ed.undo_depth(), depth + 1);
    assert_eq!(ed.doc.page().count, 4);
    // The new page 1 is empty; the old pages 1 and 2 are now 2 and 3, and page 0 did not move.
    assert_eq!(
        places(&ed, &ids),
        vec![(0, 100.0, 100.0), (2, 100.0, 100.0), (3, 100.0, 100.0)]
    );
    assert!(ed.doc.page_items()[1].is_empty());
    ed.doc.check_invariants().unwrap();
    ed.undo().unwrap();
    assert_eq!(ed.doc.page().count, 3);
    assert_eq!(places(&ed, &ids), before);
    ed.redo().unwrap();
    assert_eq!(ed.doc.page().count, 4);
    // After the last page, and past it (taken as the end).
    ed.add_page(4).unwrap();
    ed.add_page(99).unwrap();
    assert_eq!(ed.doc.page().count, 6);
    assert_eq!(places(&ed, &ids)[2], (3, 100.0, 100.0));
}

#[test]
fn duplicating_a_page_copies_its_objects_into_their_own_layers() {
    let (mut ed, ids) = pages(3);
    // A second layer with something on page 1, and a group.
    let l2 = ed.add_layer().unwrap();
    let s = shape_from_drag(
        ShapeTool::Ellipse,
        Point::new(300.0, ed.doc.page().rect_of(1).y0 + 300.0),
        Point::new(360.0, ed.doc.page().rect_of(1).y0 + 340.0),
        ShapeOpts::default(),
    )
    .unwrap();
    let on_l2 = ed.add_shape(l2, s).unwrap().0;
    ed.seal();
    let nodes_before = ed.doc.len();
    let depth = ed.undo_depth();
    let (fresh, dirty) = ed.duplicate_page(1).unwrap();
    assert!(dirty.is_some());
    assert_eq!(ed.undo_depth(), depth + 1);
    assert_eq!(ed.doc.page().count, 4);
    assert_eq!(ed.doc.len(), nodes_before + 2);
    assert_eq!(fresh.len(), 2);
    // The copies are on the new page 2, in the layers of their originals, at the same place.
    let items = ed.doc.page_items();
    assert_eq!(items[2].len(), 2);
    for (copy, original) in [(fresh[0], ids[1]), (fresh[1], on_l2)] {
        let a = ed.doc.node(copy).unwrap();
        let b = ed.doc.node(original).unwrap();
        assert_eq!(a.parent, b.parent);
        assert_ne!(copy, original);
        let (ca, cb) = (bb(&ed, copy), bb(&ed, original));
        assert!(close(ca.y0 - cb.y0, ed.doc.page().step()) && close(ca.x0, cb.x0));
        assert!(close(ca.width(), cb.width()));
    }
    // The old page 2 moved to 3 with its object, and the original page is untouched.
    assert_eq!(
        places(&ed, &[ids[0], ids[1], ids[2]]),
        vec![(0, 100.0, 100.0), (1, 100.0, 100.0), (3, 100.0, 100.0)]
    );
    ed.doc.check_invariants().unwrap();
    ed.undo().unwrap();
    assert_eq!(ed.doc.len(), nodes_before);
    assert_eq!(ed.doc.page().count, 3);
    assert_eq!(places(&ed, &ids)[2], (2, 100.0, 100.0));
    assert!(ed.duplicate_page(7).is_err());
}

#[test]
fn deleting_a_page_removes_its_objects_and_moves_the_later_ones_up() {
    let (mut ed, ids) = pages(3);
    let depth = ed.undo_depth();
    ed.delete_page(1).unwrap();
    assert_eq!(ed.undo_depth(), depth + 1);
    assert_eq!(ed.doc.page().count, 2);
    assert!(ed.doc.node(ids[1]).is_none());
    assert_eq!(
        places(&ed, &[ids[0], ids[2]]),
        vec![(0, 100.0, 100.0), (1, 100.0, 100.0)]
    );
    ed.doc.check_invariants().unwrap();
    ed.undo().unwrap();
    assert_eq!(ed.doc.page().count, 3);
    assert_eq!(
        places(&ed, &ids),
        vec![(0, 100.0, 100.0), (1, 100.0, 100.0), (2, 100.0, 100.0)]
    );
    ed.doc.check_invariants().unwrap();
    // The last remaining page stays.
    ed.delete_page(0).unwrap();
    ed.delete_page(0).unwrap();
    assert_eq!(ed.delete_page(0), Err(DocError::NothingToDo));
    assert_eq!(ed.doc.page().count, 1);
    assert!(ed.delete_page(5).is_err());
}

#[test]
fn moving_a_page_takes_its_objects_and_shifts_the_ones_between() {
    // Distinguish the pages by the place of the object on each.
    let (mut ed, ids) = pages(4);
    // Page 2's object is made a different size to follow it around.
    let big = on_page(&mut ed, 2, 400.0, 400.0, 200.0, 100.0);
    let depth = ed.undo_depth();
    ed.move_page(2, 0).unwrap();
    assert_eq!(ed.undo_depth(), depth + 1);
    assert_eq!(
        places(&ed, &[ids[0], ids[1], ids[2], ids[3], big]),
        vec![
            (1, 100.0, 100.0),
            (2, 100.0, 100.0),
            (0, 100.0, 100.0),
            (3, 100.0, 100.0),
            (0, 400.0, 400.0)
        ]
    );
    ed.undo().unwrap();
    assert_eq!(places(&ed, &[big]), vec![(2, 400.0, 400.0)]);
    ed.redo().unwrap();
    // The other direction: the first page (now holding the third's objects) goes to the end.
    ed.move_page(0, 3).unwrap();
    assert_eq!(
        places(&ed, &[ids[0], ids[1], ids[2], ids[3], big])
            .iter()
            .map(|p| p.0)
            .collect::<Vec<_>>(),
        vec![0, 1, 3, 2, 3]
    );
    assert_eq!(ed.move_page(1, 1).unwrap(), None);
    assert!(ed.move_page(0, 9).is_err());
    ed.doc.check_invariants().unwrap();
}

#[test]
fn resizing_the_pages_keeps_each_object_where_it_is_on_its_page() {
    let (mut ed, ids) = pages(3);
    let depth = ed.undo_depth();
    let wide = Page {
        width: 1000.0,
        height: 600.0,
        ..ed.doc.page()
    };
    ed.set_page_size(wide).unwrap();
    assert_eq!(ed.undo_depth(), depth + 1);
    assert_eq!(ed.doc.page().count, 3);
    assert!(close(ed.doc.page().width, 1000.0));
    assert_eq!(
        places(&ed, &ids),
        vec![(0, 100.0, 100.0), (1, 100.0, 100.0), (2, 100.0, 100.0)]
    );
    ed.undo().unwrap();
    assert!(close(ed.doc.page().width, Page::a4().width));
    assert_eq!(
        places(&ed, &ids),
        vec![(0, 100.0, 100.0), (1, 100.0, 100.0), (2, 100.0, 100.0)]
    );
    // Setting what is already set is nothing; the count in the argument is ignored.
    let same = Page {
        count: 9,
        ..ed.doc.page()
    };
    assert_eq!(ed.set_page_size(same).unwrap(), None);
    assert_eq!(ed.doc.page().count, 3);
}

#[test]
fn aligning_to_the_page_uses_the_page_the_objects_are_on() {
    let (mut ed, ids) = pages(3);
    ed.align(&[ids[2]], Align::Left, AlignTo::Page).unwrap();
    assert!(close(bb(&ed, ids[2]).x0, ed.doc.page().rect_of(2).x0));
    ed.align(&[ids[1]], Align::CenterH, AlignTo::Page).unwrap();
    let r = ed.doc.page().rect_of(1);
    assert!(close(bb(&ed, ids[1]).center().x, r.center().x));
    // Two objects on different pages align to the one the middle of both is nearest.
    ed.align(&[ids[0], ids[1]], Align::Top, AlignTo::Page)
        .unwrap();
    assert!(close(bb(&ed, ids[0]).y0, 0.0) && close(bb(&ed, ids[1]).y0, 0.0));
}

#[test]
fn the_number_of_pages_is_saved_and_loaded() {
    let (ed, ids) = pages(3);
    let mut bytes = Vec::new();
    ed.doc.save(&mut bytes).unwrap();
    let back = Document::load(&bytes[..]).unwrap();
    assert_eq!(back.page().count, 3);
    assert_eq!(back.page(), ed.doc.page());
    assert_eq!(
        back.page_items().iter().map(Vec::len).collect::<Vec<_>>(),
        vec![1, 1, 1]
    );
    assert!(back.node(ids[2]).is_some());
}
