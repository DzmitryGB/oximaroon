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
