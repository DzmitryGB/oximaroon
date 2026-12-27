//! Text that runs along a path: the line of text is laid out as usual, and every letter is then
//! placed on the path as a whole, turned to the way the path runs there (as SVG's `textPath`
//! does), so the letters keep their shape.

use std::hash::{Hash, Hasher};
use std::sync::Arc;

use kurbo::{Affine, BezPath, PathEl, Point, Vec2};
use serde::{Deserialize, Serialize};

/// A path for text to run along, with where the text starts on it and how far off it sits.
/// The path is flattened to a polyline (in the text's own coordinates) with its running length,
/// so finding the point at a distance is a search, not a curve walk.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "AlongSaved", into = "AlongSaved")]
pub struct Along {
    points: Arc<[Point]>,
    /// Length from the start to each point.
    cum: Arc<[f64]>,
    /// The path comes back to its start (a letter that runs past the end continues at the start).
    pub closed: bool,
    /// Distance along the path where the text starts, centres or ends (by its alignment).
    pub start: f64,
    /// How far the baseline sits off the path, to the left of the way the path runs (so above a
    /// path that runs left to right): positive lifts the text off the path, negative sinks it.
    pub dist: f64,
}

/// What is written to a file: the polyline (the running lengths are worked out again).
#[derive(Serialize, Deserialize)]
struct AlongSaved {
    points: Vec<[f64; 2]>,
    closed: bool,
    start: f64,
    dist: f64,
}

impl From<Along> for AlongSaved {
    fn from(a: Along) -> Self {
        AlongSaved {
            points: a.points.iter().map(|p| [p.x, p.y]).collect(),
            closed: a.closed,
            start: a.start,
            dist: a.dist,
        }
    }
}

impl TryFrom<AlongSaved> for Along {
    type Error = &'static str;
    fn try_from(s: AlongSaved) -> Result<Self, Self::Error> {
        let pts = s
            .points
            .into_iter()
            .filter(|p| p[0].is_finite() && p[1].is_finite())
            .map(|p| Point::new(p[0], p[1]))
            .collect();
        Along::from_points(pts, s.closed, s.start, s.dist).ok_or("a path with no length")
    }
}

impl Along {
    /// Flatten `path` (its first subpath) to within `tolerance`. Runs the way the path is drawn;
    /// `None` if the path has no length.
    pub fn new(path: &BezPath, tolerance: f64, start: f64, dist: f64) -> Option<Along> {
        let mut pts: Vec<Point> = Vec::new();
        let mut closed = false;
        let mut done = false;
        kurbo::flatten(path.elements().iter().copied(), tolerance, |el| {
            if done {
                return;
            }
            match el {
                PathEl::MoveTo(p) if pts.is_empty() => pts.push(p),
                PathEl::MoveTo(_) => done = true,
                PathEl::LineTo(p) => pts.push(p),
                PathEl::ClosePath => {
                    closed = true;
                    done = true;
                }
                _ => {}
            }
        });
        Self::from_points(pts, closed, start, dist)
    }

    /// A polyline directly. A closed one gets its first point again at the end.
    pub fn from_points(mut pts: Vec<Point>, closed: bool, start: f64, dist: f64) -> Option<Along> {
        pts.dedup_by(|a, b| (*a - *b).hypot() < 1e-9);
        // A path that comes back to where it started is a closed one, drawn or not with a closing
        // segment (a shape's outline often just ends on its first point).
        let closed = closed
            || (pts.len() > 2
                && pts
                    .first()
                    .zip(pts.last())
                    .is_some_and(|(f, l)| (*f - *l).hypot() < 1e-6));
        if closed && pts.len() > 1 && pts.first() != pts.last() {
            pts.push(pts[0]);
        }
        if pts.len() < 2 {
            return None;
        }
        let mut cum = Vec::with_capacity(pts.len());
        let mut len = 0.0;
        cum.push(0.0);
        for w in pts.windows(2) {
            len += (w[1] - w[0]).hypot();
            cum.push(len);
        }
        if len < 1e-9 {
            return None;
        }
        Some(Along {
            points: pts.into(),
            cum: cum.into(),
            closed,
            start,
            dist,
        })
    }

    /// The same path, run the other way.
    pub fn reversed(&self) -> Along {
        let pts: Vec<Point> = self.points.iter().rev().copied().collect();
        Self::from_points(pts, self.closed, self.start, self.dist).expect("a path with length")
    }

    /// The same path with another start and distance.
    pub fn with(&self, start: f64, dist: f64) -> Along {
        Along {
            start,
            dist,
            ..self.clone()
        }
    }

    /// The flattened path.
    pub fn points(&self) -> &[Point] {
        &self.points
    }

    /// The distance along the path of the corner or point of its flattened polyline where `key`
    /// is smallest (the leftmost point is where `key` is the x coordinate, and so on).
    pub fn arc_of_min(&self, key: impl Fn(Point) -> f64) -> f64 {
        let mut best = (f64::INFINITY, 0.0);
        for (p, c) in self.points.iter().zip(self.cum.iter()) {
            let k = key(*p);
            if k < best.0 {
                best = (k, *c);
            }
        }
        best.1
    }

    /// The distance along the path of its highest point on the vertical line `x` (the top of the
    /// outline where it crosses that line), found where the line cuts the flattened path, so the
    /// flat top of a rectangle gives the middle of the edge and not its corner. `None` if the
    /// path does not reach that line.
    pub fn arc_of_top_at(&self, x: f64) -> Option<f64> {
        let mut best: Option<(f64, f64)> = None;
        let mut take = |y: f64, arc: f64| {
            if best.is_none_or(|(by, _)| y < by) {
                best = Some((y, arc));
            }
        };
        for (i, w) in self.points.windows(2).enumerate() {
            let (p0, p1) = (w[0], w[1]);
            let (c0, c1) = (self.cum[i], self.cum[i + 1]);
            if (p0.x - x) * (p1.x - x) > 0.0 {
                continue;
            }
            if (p1.x - p0.x).abs() < 1e-12 {
                // A segment straight along the line: its higher end.
                take(p0.y, c0);
                take(p1.y, c1);
            } else {
                let t = (x - p0.x) / (p1.x - p0.x);
                take(p0.y + t * (p1.y - p0.y), c0 + t * (c1 - c0));
            }
        }
        best.map(|(_, arc)| arc)
    }

    pub fn length(&self) -> f64 {
        *self.cum.last().expect("at least two points")
    }

    /// Twice the area the path encloses, positive when it runs clockwise on the screen (y down).
    pub fn signed_area(&self) -> f64 {
        self.points
            .windows(2)
            .map(|w| w[0].x * w[1].y - w[1].x * w[0].y)
            .sum()
    }

    /// The point at distance `s` and the direction the path runs there (radians). A closed path
    /// wraps around; an open one has no point outside its ends.
    pub fn at(&self, s: f64) -> Option<(Point, f64)> {
        let len = self.length();
        let s = if self.closed {
            s.rem_euclid(len)
        } else if (0.0..=len).contains(&s) {
            s
        } else {
            return None;
        };
        let i = self
            .cum
            .partition_point(|c| *c <= s)
            .clamp(1, self.points.len() - 1);
        let (a, b) = (self.points[i - 1], self.points[i]);
        let seg = self.cum[i] - self.cum[i - 1];
        let t = if seg > 0.0 {
            (s - self.cum[i - 1]) / seg
        } else {
            0.0
        };
        let d: Vec2 = b - a;
        Some((a + d * t, d.y.atan2(d.x)))
    }

    /// Where a letter goes: its origin (left end of its baseline) and advance `adv` placed so
    /// that its middle is at distance `s`, with `drop` further below the baseline (a later
    /// line). The letter's own coordinates run along the baseline (x) and down (y).
    pub fn place(&self, s: f64, adv: f64, drop: f64) -> Option<Affine> {
        let (p, angle) = self.at(s)?;
        Some(
            Affine::translate(p.to_vec2())
                * Affine::rotate(angle)
                * Affine::translate((-adv / 2.0, drop - self.dist)),
        )
    }

    /// The point at distance `s` along the path and `rise` below the baseline (a later line, or
    /// the underside of a letter), on the line the path's own direction gives there.
    pub fn map(&self, s: f64, rise: f64) -> Option<Point> {
        let (p, angle) = self.at(s)?;
        let down = Vec2::new(-angle.sin(), angle.cos());
        Some(p + down * (rise - self.dist))
    }

    /// The reverse of [`Along::map`]: for a point near the path, how far along it (`s`, from the
    /// start of the text's own measure) and how far below the baseline.
    pub fn unmap(&self, p: Point) -> (f64, f64) {
        let mut best = (f64::MAX, 0.0, 0.0);
        for (i, w) in self.points.windows(2).enumerate() {
            let d: Vec2 = w[1] - w[0];
            let l2 = d.hypot2();
            let t = if l2 > 0.0 {
                ((p - w[0]).dot(d) / l2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let q = w[0] + d * t;
            let dist = (p - q).hypot2();
            if dist < best.0 {
                let down = Vec2::new(-d.y, d.x).normalize();
                best = (dist, self.cum[i] + t * l2.sqrt(), (p - q).dot(down));
            }
        }
        (best.1, best.2 + self.dist)
    }

    pub(crate) fn hash_into<H: Hasher>(&self, h: &mut H) {
        for p in self.points.iter() {
            p.x.to_bits().hash(h);
            p.y.to_bits().hash(h);
        }
        self.closed.hash(h);
        self.start.to_bits().hash(h);
        self.dist.to_bits().hash(h);
    }
}
