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

    /// The line the text's baseline runs on: the path moved sideways by `dist`. Its distances are the
    /// ones letters are spaced by, so they stay apart where the path turns (see [`Track`]); `body` is
    /// how tall the letters stand above it.
    pub fn track(&self, body: f64) -> Track<'_> {
        Track::new(self, body)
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

/// What the baseline does at one corner of the path.
#[derive(Clone, Copy, Debug)]
enum Corner {
    /// The baseline is on the inside of the turn: it is cut short here (the two offset sides meet at
    /// a mitre) by `t` on each side of the corner.
    Inner { t: f64 },
    /// On the outside of the turn: it goes round the corner in an arc of length `w`, turning from
    /// the direction `a0` by `da`.
    Outer { w: f64, a0: f64, da: f64 },
}

#[derive(Clone, Copy, Debug)]
struct Event {
    /// Where the corner is along the path.
    s: f64,
    /// Where the baseline reaches the corner (the start of the cut or of the arc) along itself.
    u: f64,
    /// Baseline length minus path length, after the corner.
    shift_after: f64,
    corner: Corner,
}

/// The baseline of text laid along a path: the path moved sideways by `dist`, measured along itself.
/// On the inside of a bend that line is shorter than the path and on the outside longer, so letters
/// spaced by their own widths along it keep their distance from each other (spaced along the path
/// itself they pile up on the inside of a corner and spread on the outside). Corners are mitred on
/// the inside and rounded on the outside; a path with no corners and no distance is its own baseline.
pub struct Track<'a> {
    along: &'a Along,
    events: Vec<Event>,
    /// Baseline length minus path length, before the first corner.
    shift0: f64,
    total: f64,
}

fn wrap_pi(a: f64) -> f64 {
    let mut a = a;
    while a > std::f64::consts::PI {
        a -= std::f64::consts::TAU;
    }
    while a <= -std::f64::consts::PI {
        a += std::f64::consts::TAU;
    }
    a
}

impl<'a> Track<'a> {
    fn new(along: &'a Along, body: f64) -> Self {
        let d = along.dist;
        let pts = &along.points;
        let n = pts.len();
        let len = along.length();
        let plain = Track {
            along,
            events: Vec::new(),
            shift0: 0.0,
            total: len,
        };
        if n < 3 {
            return plain;
        }
        let seg_len = |i: usize| along.cum[i + 1] - along.cum[i];
        let angle = |i: usize| {
            let v = pts[i + 1] - pts[i];
            v.y.atan2(v.x)
        };
        // The corner between segment `prev` and segment `next`, at path distance `s`.
        let corner = |prev: usize, next: usize| -> Option<(f64, Corner, f64)> {
            let (a0, a1) = (angle(prev), angle(next));
            let da = wrap_pi(a1 - a0);
            if da.abs() < 1e-6 {
                return None;
            }
            // A turn clockwise on the screen (`da` positive) is to the right of the way the path runs, and
            // the letters stand on its left. Where the baseline is on the inside of the turn it is cut
            // short; where the letters' tops are (a left turn) it is the tops that are closest, so that
            // is where it is measured. Where the baseline is on the outside it goes round in an arc.
            let inner = if da > 0.0 {
                (d < 0.0).then_some(-d)
            } else {
                (d + body > 0.0 && d >= 0.0).then_some(d + body)
            };
            if let Some(m) = inner {
                let t = (m * (da.abs() / 2.0).tan())
                    .min(0.5 * seg_len(prev))
                    .min(0.5 * seg_len(next));
                Some((0.0, Corner::Inner { t }, -2.0 * t))
            } else {
                let w = d.abs() * da.abs();
                (w > 1e-9).then_some((0.0, Corner::Outer { w, a0, da }, w))
            }
        };
        let mut events = Vec::new();
        let mut shift = 0.0;
        let mut shift0 = 0.0;
        let mut close_cut = 0.0;
        if along.closed {
            // The corner where the path comes back to its start comes first.
            if let Some((_, c, change)) = corner(n - 2, 0) {
                match c {
                    Corner::Inner { t } => {
                        shift0 = -t;
                        shift = -t;
                        close_cut = t;
                    }
                    Corner::Outer { .. } => {
                        events.push(Event {
                            s: 0.0,
                            u: 0.0,
                            shift_after: change,
                            corner: c,
                        });
                        shift = change;
                    }
                }
            }
        }
        for i in 1..n - 1 {
            let Some((_, c, change)) = corner(i - 1, i) else {
                continue;
            };
            let s = along.cum[i];
            let u = match c {
                Corner::Inner { t } => s - t + shift,
                Corner::Outer { .. } => s + shift,
            };
            shift += change;
            events.push(Event {
                s,
                u,
                shift_after: shift,
                corner: c,
            });
        }
        Track {
            along,
            events,
            shift0,
            total: len + shift - close_cut,
        }
    }

    /// The baseline's length (the path's own when nothing bends it).
    pub fn len(&self) -> f64 {
        self.total
    }

    /// How far along the baseline the path distance `s` is.
    pub fn u_of(&self, s: f64) -> f64 {
        let len = self.along.length();
        let s = if self.along.closed {
            s.rem_euclid(len)
        } else {
            s.clamp(0.0, len)
        };
        let mut shift = self.shift0;
        for e in &self.events {
            match e.corner {
                Corner::Inner { t } => {
                    if s < e.s - t {
                        break;
                    }
                    if s < e.s + t {
                        return e.u;
                    }
                }
                Corner::Outer { .. } => {
                    if s <= e.s {
                        break;
                    }
                }
            }
            shift = e.shift_after;
        }
        s + shift
    }

    /// The point of the path and the direction the text runs in where the baseline is `u` along. A
    /// closed path wraps; an open one has nothing outside its ends. Round an outside corner the
    /// point stays at the corner and the direction turns, which with the offset applied after is
    /// the arc the baseline makes.
    pub fn at(&self, u: f64) -> Option<(Point, f64)> {
        let total = self.total;
        let u = if self.along.closed {
            u.rem_euclid(total)
        } else if (0.0..=total).contains(&u) {
            u
        } else {
            return None;
        };
        let mut shift = self.shift0;
        for e in &self.events {
            if u < e.u {
                break;
            }
            if let Corner::Outer { w, a0, da } = e.corner {
                if u < e.u + w {
                    let (p, _) = self.along.at(e.s)?;
                    return Some((p, a0 + da * (u - e.u) / w));
                }
            }
            shift = e.shift_after;
        }
        let s = (u - shift).clamp(0.0, self.along.length());
        self.along.at(s)
    }

    /// Where a letter goes: like [`Along::place`], with `u` along the baseline.
    pub fn place(&self, u: f64, adv: f64, drop: f64) -> Option<Affine> {
        let (p, angle) = self.at(u)?;
        Some(
            Affine::translate(p.to_vec2())
                * Affine::rotate(angle)
                * Affine::translate((-adv / 2.0, drop - self.along.dist)),
        )
    }

    /// Like [`Along::map`], with `u` along the baseline.
    pub fn map(&self, u: f64, rise: f64) -> Option<Point> {
        let (p, angle) = self.at(u)?;
        let down = Vec2::new(-angle.sin(), angle.cos());
        Some(p + down * (rise - self.along.dist))
    }
}
