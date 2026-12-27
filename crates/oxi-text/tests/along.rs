use kurbo::{BezPath, Circle, Shape};
use oxi_text::{layout, Along, TextStyle};

fn line(x0: f64, x1: f64, y: f64) -> BezPath {
    let mut p = BezPath::new();
    p.move_to((x0, y));
    p.line_to((x1, y));
    p
}

fn style_along(a: Along) -> TextStyle {
    TextStyle {
        size: 40.0,
        along: Some(a),
        ..TextStyle::default()
    }
}

#[test]
fn text_on_a_straight_line_sits_on_it() {
    let a = Along::new(&line(0.0, 800.0, 100.0), 0.1, 10.0, 0.0).unwrap();
    let l = layout("Hello", &style_along(a), None);
    let b = l.outline.bounding_box();
    // Starts where asked, stands on the line (no descenders in "Hello"), reaches up a cap height.
    assert!(b.x0 >= 10.0 && b.x0 < 16.0, "{b:?}");
    assert!((b.y1 - 100.0).abs() < 1.5, "{b:?}");
    assert!(b.y0 < 100.0 - 20.0, "{b:?}");
}

#[test]
fn a_distance_lifts_the_text_off_the_line() {
    let on = Along::new(&line(0.0, 800.0, 100.0), 0.1, 0.0, 0.0).unwrap();
    let lifted = on.with(0.0, 25.0);
    let a = layout("Hello", &style_along(on), None)
        .outline
        .bounding_box();
    let b = layout("Hello", &style_along(lifted), None)
        .outline
        .bounding_box();
    assert!((a.y1 - b.y1 - 25.0).abs() < 1e-6, "{a:?} {b:?}");
}

#[test]
fn reversing_runs_the_text_the_other_way() {
    let fwd = Along::new(&line(0.0, 800.0, 100.0), 0.1, 0.0, 0.0).unwrap();
    let back = fwd.reversed();
    let b = layout("Hi", &style_along(back), None)
        .outline
        .bounding_box();
    // Upside down, starting at the right end and running left, hanging below the line.
    assert!(b.x1 > 780.0, "{b:?}");
    assert!(b.y0 >= 99.0, "{b:?}");
}

#[test]
fn letters_past_the_end_of_an_open_path_are_left_out() {
    let a = Along::new(&line(0.0, 100.0, 0.0), 0.1, 0.0, 0.0).unwrap();
    let all = layout("Hello world, this is long", &style_along(a), None);
    let b = all.outline.bounding_box();
    assert!(b.x1 <= 100.0 + 40.0, "{b:?}");
    assert!(b.x1 > 60.0, "{b:?}");
}

#[test]
fn centred_text_is_centred_on_its_start() {
    let a = Along::new(&line(0.0, 800.0, 100.0), 0.1, 400.0, 0.0).unwrap();
    let mut s = style_along(a);
    s.align = oxi_text::Align::Center;
    let b = layout("Hello", &s, None).outline.bounding_box();
    assert!((b.center().x - 400.0).abs() < 6.0, "{b:?}");
}

#[test]
fn text_on_a_circle_goes_round_it_outside() {
    let circle = Circle::new((200.0, 200.0), 100.0).to_path(0.1);
    let a = Along::new(&circle, 0.1, 0.0, 0.0).unwrap();
    assert!(a.closed && a.length() > 600.0);
    let a = if a.signed_area() > 0.0 {
        a
    } else {
        a.reversed()
    };
    // The path starts at the right and runs clockwise; start three quarters round (the left),
    // so the text climbs over the top.
    let a = a.with(a.length() * 0.75, 0.0);
    let l = layout("ROUND AND ROUND", &style_along(a), None);
    let c = kurbo::Point::new(200.0, 200.0);
    let mut seen_top = false;
    for el in l.outline.elements() {
        if let Some(p) = el.end_point() {
            let r = (p - c).hypot();
            // On or just outside the circle (a cap height at most).
            assert!(r > 98.0 && r < 100.0 + 45.0, "{r}");
            seen_top |= p.y < 120.0;
        }
    }
    assert!(seen_top);
}

#[test]
fn a_different_start_is_a_different_layout() {
    let p = line(0.0, 800.0, 100.0);
    let a = layout(
        "Hi",
        &style_along(Along::new(&p, 0.1, 0.0, 0.0).unwrap()),
        None,
    );
    let b = layout(
        "Hi",
        &style_along(Along::new(&p, 0.1, 50.0, 0.0).unwrap()),
        None,
    );
    assert!(b.outline.bounding_box().x0 > a.outline.bounding_box().x0 + 40.0);
}

#[test]
fn right_aligned_text_ends_at_its_start_and_runs_back_from_it() {
    use oxi_text::Align;
    let a = Along::new(&line(0.0, 800.0, 100.0), 0.1, 500.0, 0.0).unwrap();
    let mut st = style_along(a.clone());
    st.align = Align::End;
    let b = layout("Hello", &st, None).outline.bounding_box();
    assert!(b.x1 <= 506.0 && b.x1 > 480.0, "ends at the start: {b:?}");
    assert!(b.x0 < 450.0 && b.width() > 60.0, "runs back from it: {b:?}");
    // and on a closed outline too
    let circle = Circle::new((300.0, 300.0), 100.0).to_path(0.1);
    let c = Along::new(&circle, 0.1, 150.0, 0.0).unwrap();
    let mut st = style_along(c);
    st.align = Align::End;
    let b = layout("Hello", &st, None).outline.bounding_box();
    assert!(
        b.width() > 40.0 && b.height() > 10.0,
        "text on a circle: {b:?}"
    );
}

#[test]
fn an_outline_that_ends_where_it_began_is_closed_so_text_can_run_across_the_join() {
    use kurbo::Ellipse;
    use oxi_text::Align;
    // No closing segment, but it comes back to its first point.
    let e = Ellipse::new((289.0, 494.0), (323.0, 269.0), 0.0).to_path(0.1);
    let a = Along::new(&e, 0.1, 0.0, 0.0).unwrap();
    assert!(a.closed);
    // Right-aligned at the join: the letters run back over the end of the outline.
    let mut st = style_along(a.with(0.0, 0.0));
    st.size = 24.0;
    st.align = Align::End;
    let b = layout("Text around the shape", &st, None)
        .outline
        .bounding_box();
    assert!(b.width() > 100.0 && b.height() > 100.0, "{b:?}");
}

#[test]
fn the_top_at_a_vertical_line_is_the_middle_of_a_flat_top_not_its_corner() {
    // A 100 by 50 rectangle, clockwise from the top left corner.
    let mut p = BezPath::new();
    p.move_to((0.0, 0.0));
    p.line_to((100.0, 0.0));
    p.line_to((100.0, 50.0));
    p.line_to((0.0, 50.0));
    p.close_path();
    let a = Along::new(&p, 0.1, 0.0, 0.0).unwrap();
    let s = a.arc_of_top_at(50.0).unwrap();
    assert!((s - 50.0).abs() < 1e-6, "{s}");
    // Off the shape there is nothing.
    assert!(a.arc_of_top_at(500.0).is_none());
    // On a circle it is the topmost point, a quarter of the way round from the rightmost.
    let c = Circle::new((0.0, 0.0), 100.0).to_path(0.1);
    let a = Along::new(&c, 0.1, 0.0, 0.0).unwrap();
    let top = a.at(a.arc_of_top_at(0.0).unwrap()).unwrap().0;
    assert!(
        (top.x).abs() < 1.0 && (top.y + 100.0).abs() < 0.5,
        "{top:?}"
    );
}

fn rectangle(w: f64, h: f64) -> BezPath {
    let mut p = BezPath::new();
    p.move_to((0.0, 0.0));
    p.line_to((w, 0.0));
    p.line_to((w, h));
    p.line_to((0.0, h));
    p.close_path();
    p
}

#[test]
fn the_baseline_inside_a_rectangle_is_shorter_and_outside_longer_than_the_outline() {
    // 200 by 100, so 600 round. A baseline 20 inside is the 160 by 60 rectangle: 440 round (each
    // corner is cut by two lengths of the distance); 20 outside it is the outline with a quarter
    // circle of radius 20 at each corner: 600 plus a full circle.
    let inside = Along::new(&rectangle(200.0, 100.0), 0.1, 0.0, -20.0).unwrap();
    assert!(
        (inside.track(0.0).len() - 440.0).abs() < 1e-6,
        "{}",
        inside.track(0.0).len()
    );
    let outside = Along::new(&rectangle(200.0, 100.0), 0.1, 0.0, 20.0).unwrap();
    let want = 600.0 + std::f64::consts::TAU * 20.0;
    assert!(
        (outside.track(0.0).len() - want).abs() < 1e-6,
        "{}",
        outside.track(0.0).len()
    );
    // With no distance there is nothing to correct.
    let on = Along::new(&rectangle(200.0, 100.0), 0.1, 0.0, 0.0).unwrap();
    assert!((on.track(0.0).len() - 600.0).abs() < 1e-9);
}

/// How many sample points of the letter box placed by `a` lie inside the one placed by `b` (boxes are
/// `w` wide and `h` tall, standing on their baseline).
fn overlap(a: kurbo::Affine, b: kurbo::Affine, w: f64, h: f64) -> usize {
    let inv = b.inverse();
    let mut n = 0;
    for i in 0..=10 {
        for j in 0..=14 {
            let p = a * kurbo::Point::new(w * f64::from(i) / 10.0, -h * f64::from(j) / 14.0);
            let q = inv * p;
            if q.x > 0.01 && q.x < w - 0.01 && q.y < -0.01 && q.y > -h + 0.01 {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn letters_do_not_pile_up_round_an_inside_corner() {
    // Text 20 inside a 200 by 100 rectangle, going clockwise along the top and down the right side. Letters
    // 10 wide and 28 tall, one after the other, along the baseline: none of them touches the next.
    // Spaced along the outline itself instead, the ones either side of the corner run into each other.
    let a = Along::new(&rectangle(200.0, 100.0), 0.1, 0.0, -20.0).unwrap();
    let t = a.track(28.0);
    let mut new = 0;
    let mut old = 0;
    let mut u = t.u_of(100.0);
    while u < t.u_of(300.0) {
        new += overlap(
            t.place(u, 10.0, 0.0).unwrap(),
            t.place(u + 10.0, 10.0, 0.0).unwrap(),
            10.0,
            28.0,
        );
        u += 10.0;
    }
    let mut s = 100.0;
    while s < 300.0 {
        old += overlap(
            a.place(s, 10.0, 0.0).unwrap(),
            a.place(s + 10.0, 10.0, 0.0).unwrap(),
            10.0,
            28.0,
        );
        s += 10.0;
    }
    assert_eq!(new, 0, "letters along the baseline touch");
    assert!(old > 0, "the old spacing was expected to pile up");
}

#[test]
fn letters_standing_inside_a_bend_do_not_run_into_each_other() {
    // A rectangle drawn anticlockwise on the screen, text right on it: the letters stand on its inside.
    // Letters 10 wide and 28 tall: with the baseline measured round the tops (where they are closest) none
    // touches the next across a corner; along the outline itself the ones either side of it do.
    let mut p = BezPath::new();
    p.move_to((0.0, 0.0));
    p.line_to((0.0, 100.0));
    p.line_to((200.0, 100.0));
    p.line_to((200.0, 0.0));
    p.close_path();
    let a = Along::new(&p, 0.1, 0.0, 0.0).unwrap();
    let t = a.track(28.0);
    let (mut new, mut old) = (0, 0);
    let mut u = t.u_of(60.0);
    while u < t.u_of(240.0) {
        new += overlap(
            t.place(u, 10.0, 0.0).unwrap(),
            t.place(u + 10.0, 10.0, 0.0).unwrap(),
            10.0,
            28.0,
        );
        u += 10.0;
    }
    let mut s = 60.0;
    while s < 240.0 {
        old += overlap(
            a.place(s, 10.0, 0.0).unwrap(),
            a.place(s + 10.0, 10.0, 0.0).unwrap(),
            10.0,
            28.0,
        );
        s += 10.0;
    }
    assert_eq!(new, 0, "letters along the track touch");
    assert!(old > 0, "the old spacing was expected to pile up");
}
