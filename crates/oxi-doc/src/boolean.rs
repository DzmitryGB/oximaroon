//! Boolean path operations: union, subtract, intersect, exclude.
//!
//! The operands are flattened to polygons, combined with `i_overlay`, and the result is
//! refitted to Bézier curves so a circle minus a circle is still made of curves rather
//! than thousands of line segments.

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;
use kurbo::simplify::{simplify_bezpath, SimplifyOptLevel, SimplifyOptions};
use kurbo::{BezPath, Ellipse, PathEl, Point, Rect, RoundedRect, Shape as _};

use crate::{DocError, Document, Editor, Kind, ObjId};

/// The four operations. With several operands, `Subtract` removes every other operand
/// from the bottom-most one; the rest combine all operands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoolOp {
    Union,
    Subtract,
    Intersect,
    Exclude,
}

impl BoolOp {
    /// 0 union, 1 subtract, 2 intersect, 3 exclude (the numbering the UI uses).
    pub fn from_index(i: i32) -> Option<BoolOp> {
        match i {
            0 => Some(BoolOp::Union),
            1 => Some(BoolOp::Subtract),
            2 => Some(BoolOp::Intersect),
            3 => Some(BoolOp::Exclude),
            _ => None,
        }
    }

    fn rule(self) -> OverlayRule {
        match self {
            BoolOp::Union => OverlayRule::Union,
            BoolOp::Subtract => OverlayRule::Difference,
            BoolOp::Intersect => OverlayRule::Intersect,
            BoolOp::Exclude => OverlayRule::Xor,
        }
    }
}

type Contour = Vec<[f64; 2]>;

/// How much looser the curve refit is than the flattening. It has to be well above it:
/// the curve is fitted to the polygon's edges, not to the original curve, and a tighter
/// fit just chases the facets (a circle comes out as a hundred curves instead of a few).
const REFIT_FACTOR: f64 = 5.0;

/// Corners sharper than this (as a tangent) stay corners when refitting; anything
/// smoother is fitted with a curve. About 15 degrees of turn.
const CORNER_TANGENT: f64 = 0.27;

/// How far a fitted curve may stray from its polygon, as a multiple of the refit
/// accuracy, before the fit is rejected. The fitter's own bound is the accuracy itself;
/// this leaves room for its estimate being loose but catches overshooting handles.
const VERIFY_FACTOR: f64 = 3.0;

/// How many outlines of a result get the slow, compact curve fitter.
const OPTIMIZED_CONTOURS: usize = 8;

/// How far (as a share of the refit tolerance) a point may lie off the line through its
/// neighbours and still be dropped before fitting.
const THIN_FACTOR: f64 = 0.1;

/// Flatten each subpath of `path` to a polygon. Open subpaths close implicitly (they are
/// filled that way). Degenerate subpaths with fewer than three points are dropped.
pub fn flatten_contours(path: &BezPath, tol: f64) -> Vec<Contour> {
    let mut out: Vec<Contour> = Vec::new();
    let mut cur: Contour = Vec::new();
    kurbo::flatten(path.elements().iter().copied(), tol, |el| match el {
        PathEl::MoveTo(p) => {
            finish(&mut out, std::mem::take(&mut cur));
            cur.push([p.x, p.y]);
        }
        PathEl::LineTo(p) => cur.push([p.x, p.y]),
        PathEl::ClosePath => finish(&mut out, std::mem::take(&mut cur)),
        _ => {}
    });
    finish(&mut out, cur);
    out
}

fn finish(out: &mut Vec<Contour>, mut c: Contour) {
    if c.len() > 1 && c.first() == c.last() {
        c.pop();
    }
    if c.len() >= 3 {
        out.push(c);
    }
}

/// Combine `operands` (bottom to top, in one coordinate space). The result may have
/// several subpaths, including holes (wound opposite to their outlines). It is empty if
/// nothing is left. `tol` is the flattening tolerance; the curve refit may deviate by up
/// to `REFIT_FACTOR` times that.
pub fn combine(operands: &[BezPath], op: BoolOp, tol: f64) -> BezPath {
    refit(&combine_polygons(operands, op, tol), tol * REFIT_FACTOR)
}

/// The same operation, but returning the exact polygon result of the overlay (outlines
/// counterclockwise, holes clockwise) before it is refitted to curves.
pub fn combine_polygons(operands: &[BezPath], op: BoolOp, tol: f64) -> Vec<Vec<[f64; 2]>> {
    let mut it = operands.iter();
    let Some(first) = it.next() else {
        return Vec::new();
    };
    let mut acc: Vec<Contour> = flatten_contours(first, tol);
    for next in it {
        let clip = flatten_contours(next, tol);
        let shapes = acc.overlay(&clip, op.rule(), FillRule::NonZero);
        // Outlines come out counterclockwise and holes clockwise, which is what the
        // non-zero fill rule needs to keep holes empty.
        acc = shapes.into_iter().flatten().collect();
    }
    acc
}

/// The region `path` fills under the even-odd rule, as outlines and holes wound so that the
/// non-zero rule fills the same region. The result is refitted to curves like a boolean
/// result, so it is only used when contours cross; see [`crate::fillrule`].
pub fn resolve_even_odd(path: &BezPath, tol: f64) -> BezPath {
    let subject = flatten_contours(path, tol);
    let clip: Vec<Contour> = Vec::new();
    let shapes = subject.overlay(&clip, OverlayRule::Subject, FillRule::EvenOdd);
    let polygons: Vec<Contour> = shapes.into_iter().flatten().collect();
    refit(&polygons, tol * REFIT_FACTOR)
}

/// One edge of a polygon, for nearest-edge queries.
struct Edge {
    a: [f64; 2],
    b: [f64; 2],
}

impl rstar::RTreeObject for Edge {
    type Envelope = rstar::AABB<[f64; 2]>;
    fn envelope(&self) -> Self::Envelope {
        rstar::AABB::from_corners(self.a, self.b)
    }
}

impl rstar::PointDistance for Edge {
    fn distance_2(&self, p: &[f64; 2]) -> f64 {
        let line = kurbo::Line::new(
            Point::new(self.a[0], self.a[1]),
            Point::new(self.b[0], self.b[1]),
        );
        kurbo::ParamCurveNearest::nearest(&line, Point::new(p[0], p[1]), 1e-9).distance_sq
    }
}

/// Is every sampled point of `fitted` within `limit` of some edge of the polygon?
fn stays_near(fitted: &BezPath, tree: &rstar::RTree<Edge>, limit: f64) -> bool {
    use kurbo::ParamCurve;
    use rstar::PointDistance;
    fitted.segments().all(|seg| {
        (0..=8).all(|k| {
            let p = seg.eval(k as f64 / 8.0);
            tree.nearest_neighbor([p.x, p.y])
                .is_some_and(|e| e.distance_2(&[p.x, p.y]) <= limit * limit)
        })
    })
}

/// Turn polygons into a path of lines and curves within `accuracy` of them.
///
/// Each outline is fitted on its own and the fit is checked against the polygon. If it
/// strays (curve fitting can overshoot on long nearly straight runs), other settings are
/// tried, and in the worst case the polygon itself is kept: bigger, but always right.
fn refit(contours: &[Contour], accuracy: f64) -> BezPath {
    let mut out = BezPath::new();
    for (n, c) in contours.iter().enumerate() {
        // The fitter is fed a thinned copy: an outline flattened from a curve is dense with
        // near-duplicate and near-collinear points, and the optimising fitter can spin for
        // minutes on those. Dropping points that lie within a tenth of the tolerance of the
        // line changes nothing visible, and the result is still checked against the full outline.
        let thin = thin_polyline(c, accuracy * THIN_FACTOR);
        let mut poly = BezPath::new();
        poly.move_to(Point::new(thin[0][0], thin[0][1]));
        for p in &thin[1..] {
            poly.line_to(Point::new(p[0], p[1]));
        }
        // The closing edge is explicit so the fit sees it like any other.
        poly.line_to(Point::new(c[0][0], c[0][1]));
        poly.close_path();

        let tree = rstar::RTree::bulk_load(
            (0..c.len())
                .map(|i| Edge {
                    a: c[i],
                    b: c[(i + 1) % c.len()],
                })
                .collect(),
        );
        // The optimising fitter makes much more compact results but costs tens of
        // milliseconds per outline, so only the first few outlines get it; a union of
        // hundreds of shapes must not stall the UI.
        let attempts = if n < OPTIMIZED_CONTOURS {
            vec![
                (SimplifyOptLevel::Optimize, CORNER_TANGENT),
                (SimplifyOptLevel::Subdivide, CORNER_TANGENT),
                (SimplifyOptLevel::Optimize, CORNER_TANGENT * 0.4),
            ]
        } else {
            vec![
                (SimplifyOptLevel::Subdivide, CORNER_TANGENT),
                (SimplifyOptLevel::Subdivide, CORNER_TANGENT * 0.4),
            ]
        };
        let fitted = attempts.into_iter().find_map(|(level, thresh)| {
            let opts = SimplifyOptions::default()
                .angle_thresh(thresh)
                .opt_level(level);
            let f = straighten(
                &simplify_bezpath(poly.elements().iter().copied(), accuracy, &opts),
                accuracy,
            );
            stays_near(&f, &tree, accuracy * VERIFY_FACTOR).then_some(f)
        });
        out.extend(fitted.unwrap_or(poly).elements().iter().copied());
    }
    out
}

/// Douglas-Peucker thinning of a closed outline's points: every dropped point is within `eps`
/// of the kept polyline. Iterative, so a huge outline cannot overflow the stack.
fn thin_polyline(c: &[[f64; 2]], eps: f64) -> Vec<[f64; 2]> {
    if c.len() < 4 {
        return c.to_vec();
    }
    let mut keep = vec![false; c.len()];
    keep[0] = true;
    keep[c.len() - 1] = true;
    let mut todo = vec![(0usize, c.len() - 1)];
    while let Some((lo, hi)) = todo.pop() {
        if hi <= lo + 1 {
            continue;
        }
        let (a, b) = (c[lo], c[hi]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dy);
        let mut far = (0.0, lo);
        for (i, p) in c.iter().enumerate().take(hi).skip(lo + 1) {
            let d = if len > 0.0 {
                ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs() / len
            } else {
                (p[0] - a[0]).hypot(p[1] - a[1])
            };
            if d > far.0 {
                far = (d, i);
            }
        }
        if far.0 > eps {
            keep[far.1] = true;
            todo.push((lo, far.1));
            todo.push((far.1, hi));
        }
    }
    c.iter()
        .zip(keep)
        .filter_map(|(p, k)| k.then_some(*p))
        .collect()
}

/// Replace cubics whose control points hug the chord by lines, so straight edges stay
/// straight.
fn straighten(path: &BezPath, tol: f64) -> BezPath {
    let mut out = BezPath::new();
    let mut last = Point::ZERO;
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                out.move_to(p);
                last = p;
            }
            PathEl::LineTo(p) => {
                out.line_to(p);
                last = p;
            }
            PathEl::CurveTo(a, b, p) => {
                // Perpendicular distance to the chord's *line*: a nearly straight run can
                // be fitted with a control point that overshoots the end along the line,
                // which would poke past the corner if kept as a curve.
                let d = p - last;
                let len = d.hypot();
                let off = |q: Point| ((q - last).cross(d) / len).abs();
                if len > 0.0 && off(a) <= tol * 0.5 && off(b) <= tol * 0.5 {
                    out.line_to(p);
                } else {
                    out.curve_to(a, b, p);
                }
                last = p;
            }
            PathEl::QuadTo(a, p) => {
                out.quad_to(a, p);
                last = p;
            }
            PathEl::ClosePath => out.close_path(),
        }
    }
    out
}

/// A flattening tolerance suited to shapes of this size: fine enough that the result is
/// indistinguishable at high zoom (the refit adds up to `REFIT_FACTOR` times as much),
/// loose enough to stay fast.
pub fn tolerance_for(bounds: Rect) -> f64 {
    let diag = bounds.width().hypot(bounds.height());
    (diag * 5e-6).clamp(1e-5, 0.005)
}

/// An operand's outline in world space.
fn world_outline(doc: &Document, id: ObjId, tol: f64) -> Option<BezPath> {
    let n = doc.node(id)?;
    let local = match &n.kind {
        Kind::Path(p) => p.clone(),
        Kind::Rect { w, h, radius } if *radius > 0.0 => {
            RoundedRect::new(0.0, 0.0, *w, *h, *radius).to_path(tol)
        }
        Kind::Rect { w, h, .. } => Rect::new(0.0, 0.0, *w, *h).to_path(tol),
        Kind::Ellipse { rx, ry } => Ellipse::new((0.0, 0.0), (*rx, *ry), 0.0).to_path(tol),
        _ => return None,
    };
    Some(doc.world_transform(id)? * local)
}

impl Editor {
    /// Combine the selected shapes (and everything inside selected groups) into one path
    /// that replaces them, as a single undo step. The result takes the style of the
    /// bottom-most operand and sits where that operand was.
    ///
    /// Errors, leaving the document untouched: fewer than two shapes, or an empty result
    /// (for example subtracting something that covers the whole shape).
    pub fn boolean_op(
        &mut self,
        ids: &[ObjId],
        op: BoolOp,
    ) -> Result<(ObjId, Option<Rect>), DocError> {
        let (roots, leaves) = crate::pathops::selected_shapes(&self.doc, ids)?;
        if leaves.len() < 2 {
            return Err(DocError::TooFewShapes);
        }
        let bounds = leaves
            .iter()
            .filter_map(|l| self.doc.bounds_of(*l))
            .reduce(|a, b| a.union(b))
            .ok_or(DocError::TooFewShapes)?;
        let tol = tolerance_for(bounds);
        let outlines: Vec<BezPath> = leaves
            .iter()
            .filter_map(|l| world_outline(&self.doc, *l, tol))
            .collect();
        let world = combine(&outlines, op, tol);
        if world.elements().is_empty() {
            return Err(DocError::EmptyResult);
        }
        self.replace_with_path(&roots, &leaves, world)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An icon's outline (1,215 points, many nearly coincident) that the optimising fitter used
    /// to spin on for minutes, which hung the SVG corpus test.
    fn dense_contour() -> Contour {
        include_str!("../tests/data/refit_dense_contour.txt")
            .lines()
            .map(|l| {
                let mut w = l.split(' ').map(|x| x.parse::<f64>().unwrap());
                [w.next().unwrap(), w.next().unwrap()]
            })
            .collect()
    }

    #[test]
    fn a_dense_flattened_outline_is_refitted_in_bounded_time() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let c = dense_contour();
            let t = std::time::Instant::now();
            let path = refit(std::slice::from_ref(&c), 0.00092353);
            let _ = tx.send((t.elapsed(), path.elements().len(), c.len()));
        });
        let (took, segs, points) = rx
            .recv_timeout(std::time::Duration::from_secs(60))
            .expect("refit did not finish within a minute");
        assert!(segs < points, "{segs} elements for {points} points");
        assert!(took.as_secs() < 30, "took {took:?}");
    }

    #[test]
    fn thinning_keeps_corners_and_drops_collinear_points() {
        let square: Contour = vec![
            [0.0, 0.0],
            [1.0, 0.0],
            [2.0, 0.0],
            [3.0, 0.0],
            [3.0, 1.0],
            [3.0, 2.0],
            [0.0, 2.0],
        ];
        let t = thin_polyline(&square, 0.01);
        assert_eq!(t, vec![[0.0, 0.0], [3.0, 0.0], [3.0, 2.0], [0.0, 2.0]]);
    }
}
