//! Gradient fills made in the editor.
//!
//! A gradient is described by its kind, an angle (linear only) and its colour stops; the geometry
//! follows the object it is applied to, so a wide rectangle gets a wide radial gradient and a
//! linear one runs corner to corner at any angle. The result is an ordinary [`Paint`] in the
//! object's local space with an identity transform (radial ones scale the unit circle), the same
//! data an imported SVG gradient uses, so rendering and every export already handle it.

use kurbo::{Affine, Point, Rect, Vec2};

use crate::command::Command;
use crate::doc::Document;
use crate::model::{GradientStop, ObjId, Paint, Style};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GradientKind {
    Linear,
    Radial,
}

/// What a panel shows for a gradient fill.
#[derive(Clone, Debug, PartialEq)]
pub struct GradientInfo {
    pub kind: GradientKind,
    /// Degrees: 0 runs left to right, 90 top to bottom. Always 0 for radial.
    pub angle: f64,
    pub stops: Vec<GradientStop>,
}

/// Stops ready to use: sorted by offset, offsets clamped to 0..=1, at least two of them.
pub fn clean_stops(stops: &[GradientStop]) -> Vec<GradientStop> {
    let mut v: Vec<GradientStop> = stops
        .iter()
        .map(|s| GradientStop {
            offset: if s.offset.is_finite() {
                s.offset.clamp(0.0, 1.0)
            } else {
                0.0
            },
            color: s.color,
        })
        .collect();
    v.sort_by(|a, b| a.offset.total_cmp(&b.offset));
    match v.len() {
        0 => vec![
            GradientStop {
                offset: 0.0,
                color: [0, 0, 0, 255],
            },
            GradientStop {
                offset: 1.0,
                color: [255, 255, 255, 255],
            },
        ],
        1 => {
            let c = v[0].color;
            vec![
                GradientStop {
                    offset: 0.0,
                    color: c,
                },
                GradientStop {
                    offset: 1.0,
                    color: c,
                },
            ]
        }
        _ => v,
    }
}

/// Two stops for turning a solid colour into a gradient: the colour, fading to white (or to black
/// when the colour is already light).
pub fn default_stops(color: [u8; 4]) -> Vec<GradientStop> {
    let lum =
        0.299 * f32::from(color[0]) + 0.587 * f32::from(color[1]) + 0.114 * f32::from(color[2]);
    let end = if lum > 200.0 {
        [0, 0, 0, color[3]]
    } else {
        [255, 255, 255, color[3]]
    };
    vec![
        GradientStop { offset: 0.0, color },
        GradientStop {
            offset: 1.0,
            color: end,
        },
    ]
}

/// The paint for `kind` over an object whose fill box (in its local space) is `bounds`.
pub fn make_paint(kind: GradientKind, angle: f64, stops: &[GradientStop], bounds: Rect) -> Paint {
    let stops = clean_stops(stops);
    let c = bounds.center();
    match kind {
        GradientKind::Linear => {
            let a = angle.to_radians();
            let d = Vec2::new(a.cos(), a.sin());
            // Half the box's extent along the direction, so the first and last stops land on the
            // box's corners.
            let half = (bounds.width() * d.x.abs() + bounds.height() * d.y.abs()) / 2.0;
            let half = if half > 1e-9 { half } else { 0.5 };
            Paint::Linear {
                p0: c - d * half,
                p1: c + d * half,
                transform: Affine::IDENTITY,
                stops,
            }
        }
        GradientKind::Radial => {
            // The unit circle scaled to the ellipse through the box's edge midpoints.
            let rx = (bounds.width() / 2.0).max(1e-6);
            let ry = (bounds.height() / 2.0).max(1e-6);
            Paint::Radial {
                center: Point::ZERO,
                radius: 1.0,
                transform: Affine::translate(c.to_vec2()) * Affine::scale_non_uniform(rx, ry),
                stops,
            }
        }
    }
}

/// What `paint` is, for a panel; `None` for a solid colour.
pub fn describe(paint: &Paint) -> Option<GradientInfo> {
    match paint {
        Paint::Solid(_) => None,
        Paint::Linear {
            p0,
            p1,
            transform,
            stops,
        } => {
            let v = (*transform * *p1) - (*transform * *p0);
            let angle = if v.hypot() > 1e-9 {
                v.y.atan2(v.x).to_degrees()
            } else {
                0.0
            };
            Some(GradientInfo {
                kind: GradientKind::Linear,
                angle,
                stops: stops.clone(),
            })
        }
        Paint::Radial { stops, .. } => Some(GradientInfo {
            kind: GradientKind::Radial,
            angle: 0.0,
            stops: stops.clone(),
        }),
    }
}

impl Document {
    /// A command that gives every painted shape in `ids` (and inside groups among them) a gradient
    /// fill sized to its own box. Shapes with no fill get one.
    pub fn gradient_fill_command(
        &self,
        ids: &[ObjId],
        kind: GradientKind,
        angle: f64,
        stops: &[GradientStop],
    ) -> Command {
        let mut cmds = Vec::new();
        for id in ids {
            for shape in self.subtree_ids(*id) {
                let Some(n) = self.node(shape) else { continue };
                if n.kind.is_container() {
                    continue;
                }
                let Some(b) = n.kind.local_bounds() else {
                    continue;
                };
                let mut style: Style = n.style.clone();
                style.fill = Some(make_paint(kind, angle, stops, b));
                if style != n.style {
                    cmds.push(Command::SetStyle {
                        id: shape,
                        style: Box::new(style),
                    });
                }
            }
        }
        Command::Batch(cmds)
    }
}

// ---- Editing a gradient's geometry on the canvas ----

/// One of the things a gradient shows on the canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GradHandle {
    /// A linear gradient's first end.
    Start,
    /// A linear gradient's last end.
    End,
    /// A radial gradient's centre.
    Centre,
    /// The end of a radial gradient's first axis (also the track its stops sit on).
    AxisX,
    /// The end of a radial gradient's second axis.
    AxisY,
    /// The colour stop with this index.
    Stop(usize),
}

/// A gradient as points in the object's local space, whatever form its paint had.
#[derive(Clone, Debug, PartialEq)]
pub struct Geometry {
    pub kind: GradientKind,
    /// Linear: the start. Radial: the centre.
    pub a: Point,
    /// Linear: the end. Radial: the end of the first axis.
    pub b: Point,
    /// Radial: the end of the second axis. Equal to `a` for a linear gradient.
    pub c: Point,
    pub stops: Vec<GradientStop>,
}

/// The geometry of `paint` in local space; `None` for a solid colour.
pub fn geometry(paint: &Paint) -> Option<Geometry> {
    match paint {
        Paint::Solid(_) => None,
        Paint::Linear {
            p0,
            p1,
            transform,
            stops,
        } => Some(Geometry {
            kind: GradientKind::Linear,
            a: *transform * *p0,
            b: *transform * *p1,
            c: *transform * *p0,
            stops: stops.clone(),
        }),
        Paint::Radial {
            center,
            radius,
            transform,
            stops,
        } => Some(Geometry {
            kind: GradientKind::Radial,
            a: *transform * *center,
            b: *transform * (*center + Vec2::new(*radius, 0.0)),
            c: *transform * (*center + Vec2::new(0.0, *radius)),
            stops: stops.clone(),
        }),
    }
}

/// The paint for `g`, in the form the editor makes (identity transform; radial ones as the unit
/// circle carried onto the two axes).
pub fn paint_from_geometry(g: &Geometry) -> Paint {
    let stops = clean_stops(&g.stops);
    match g.kind {
        GradientKind::Linear => Paint::Linear {
            p0: g.a,
            p1: g.b,
            transform: Affine::IDENTITY,
            stops,
        },
        GradientKind::Radial => {
            let u = g.b - g.a;
            let v = g.c - g.a;
            Paint::Radial {
                center: Point::ZERO,
                radius: 1.0,
                transform: Affine::new([u.x, u.y, v.x, v.y, g.a.x, g.a.y]),
                stops,
            }
        }
    }
}

impl Geometry {
    /// Where the colour stop at `offset` sits: along the line (linear) or the first axis (radial).
    pub fn stop_point(&self, offset: f32) -> Point {
        self.a + (self.b - self.a) * f64::from(offset)
    }

    /// Every handle with its place.
    pub fn handles(&self) -> Vec<(GradHandle, Point)> {
        let mut v = match self.kind {
            GradientKind::Linear => vec![(GradHandle::Start, self.a), (GradHandle::End, self.b)],
            GradientKind::Radial => vec![
                (GradHandle::Centre, self.a),
                (GradHandle::AxisX, self.b),
                (GradHandle::AxisY, self.c),
            ],
        };
        for (i, s) in self.stops.iter().enumerate() {
            v.push((GradHandle::Stop(i), self.stop_point(s.offset)));
        }
        v
    }

    /// How far along the track `p` projects, 0 at its start and 1 at its end; `None` for a track
    /// with no length.
    pub fn along(&self, p: Point) -> Option<f64> {
        let d = self.b - self.a;
        let len2 = d.hypot2();
        (len2 > 1e-18).then(|| (p - self.a).dot(d) / len2)
    }

    /// The distance from `p` to the track (a segment for a linear gradient, the first axis for a
    /// radial one).
    pub fn distance_to_track(&self, p: Point) -> f64 {
        let d = self.b - self.a;
        let len2 = d.hypot2();
        if len2 <= 1e-18 {
            return (p - self.a).hypot();
        }
        let t = ((p - self.a).dot(d) / len2).clamp(0.0, 1.0);
        (p - (self.a + d * t)).hypot()
    }

    /// This geometry with `handle` moved to `to`. A stop slides along the track between its
    /// neighbours, so the order of the stops never changes.
    pub fn moved(&self, handle: GradHandle, to: Point) -> Geometry {
        let mut g = self.clone();
        match handle {
            GradHandle::Start => g.a = to,
            GradHandle::End => g.b = to,
            GradHandle::Centre => {
                let d = to - g.a;
                g.a += d;
                g.b += d;
                g.c += d;
            }
            GradHandle::AxisX => g.b = to,
            GradHandle::AxisY => g.c = to,
            GradHandle::Stop(i) => {
                if let (Some(t), true) = (self.along(to), i < g.stops.len()) {
                    let lo = if i > 0 { g.stops[i - 1].offset } else { 0.0 };
                    let hi = g.stops.get(i + 1).map_or(1.0, |s| s.offset);
                    let t = (t as f32).clamp(lo, hi.max(lo));
                    g.stops[i].offset = (t * 1000.0).round() / 1000.0;
                }
            }
        }
        if g.kind == GradientKind::Linear {
            g.c = g.a;
        }
        g
    }

    /// A stop added at `offset`, in the colour the gradient has there. Returns its index.
    pub fn with_stop_at(&self, offset: f32) -> (Geometry, usize) {
        let mut g = self.clone();
        let t = offset.clamp(0.0, 1.0);
        let color = colour_at(&g.stops, t);
        let idx = g
            .stops
            .iter()
            .position(|s| s.offset > t)
            .unwrap_or(g.stops.len());
        g.stops.insert(
            idx,
            GradientStop {
                offset: (t * 1000.0).round() / 1000.0,
                color,
            },
        );
        (g, idx)
    }

    /// A new gradient of `kind` dragged out from `a` to `b` (linear: from one end to the other;
    /// radial: centred on `a`, a circle through `b`).
    pub fn from_drag(kind: GradientKind, a: Point, b: Point, stops: &[GradientStop]) -> Geometry {
        let d = b - a;
        Geometry {
            kind,
            a,
            b,
            c: match kind {
                GradientKind::Linear => a,
                GradientKind::Radial => a + Vec2::new(-d.y, d.x),
            },
            stops: clean_stops(stops),
        }
    }
}

/// The colour a gradient has at `t`, blended between the stops on either side.
pub fn colour_at(stops: &[GradientStop], t: f32) -> [u8; 4] {
    let s = clean_stops(stops);
    if t <= s[0].offset {
        return s[0].color;
    }
    for w in s.windows(2) {
        if t <= w[1].offset {
            let span = w[1].offset - w[0].offset;
            let f = if span > 0.0 {
                (t - w[0].offset) / span
            } else {
                0.0
            };
            let mix =
                |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * f).round() as u8;
            return [
                mix(w[0].color[0], w[1].color[0]),
                mix(w[0].color[1], w[1].color[1]),
                mix(w[0].color[2], w[1].color[2]),
                mix(w[0].color[3], w[1].color[3]),
            ];
        }
    }
    s[s.len() - 1].color
}

/// The geometry of a gradient fill as it sits in world space: the same, carried through the
/// object's world transform.
fn to_world(g: &Geometry, w: Affine) -> Geometry {
    Geometry {
        a: w * g.a,
        b: w * g.b,
        c: w * g.c,
        ..g.clone()
    }
}

impl Document {
    /// The gradient fill of the shape `id`, in world space; `None` for a flat fill, no fill, or a group.
    pub fn gradient_world(&self, id: ObjId) -> Option<Geometry> {
        let n = self.node(id)?;
        if n.kind.is_container() {
            return None;
        }
        let g = geometry(n.style.fill.as_ref()?)?;
        Some(to_world(&g, self.world_transform(id)?))
    }

    /// The command that makes `id`'s gradient the world-space geometry `g`.
    pub fn set_gradient_world_command(&self, id: ObjId, g: &Geometry) -> Option<Command> {
        let n = self.node(id)?;
        let w = self.world_transform(id)?;
        if w.determinant().abs() < 1e-12 {
            return None;
        }
        let local = to_world(g, w.inverse());
        let mut style: Style = n.style.clone();
        style.fill = Some(paint_from_geometry(&local));
        (style != n.style).then(|| Command::SetStyle {
            id,
            style: Box::new(style),
        })
    }

    /// The stops a new gradient on `id` starts with: the ones it has, else its flat colour fading out.
    pub fn gradient_start_stops(&self, id: ObjId, fallback: [u8; 4]) -> Vec<GradientStop> {
        match self.node(id).and_then(|n| n.style.fill.as_ref()) {
            Some(Paint::Solid(c)) => default_stops(*c),
            Some(p) => match geometry(p) {
                Some(g) => g.stops,
                None => default_stops(fallback),
            },
            None => default_stops(fallback),
        }
    }
}
