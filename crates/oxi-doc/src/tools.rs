//! Shape creation: turns a drag from one world point to another into the node to add.

use kurbo::{Affine, BezPath, Point, Rect};

use crate::{Command, DocError, Editor, Kind, Node, ObjId, Paint, Stroke, Style, SubTree};

/// The shape tools.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShapeTool {
    Rect,
    Ellipse,
    Line,
    /// One of the ready-made outlines, drawn into the dragged box.
    Preset(Preset),
}

impl ShapeTool {
    /// 0 rectangle, 1 ellipse, 2 line, 10 and up the presets (the numbering the UI uses).
    pub fn from_index(i: i32) -> Option<ShapeTool> {
        match i {
            0 => Some(ShapeTool::Rect),
            1 => Some(ShapeTool::Ellipse),
            2 => Some(ShapeTool::Line),
            _ => Preset::from_index(i).map(ShapeTool::Preset),
        }
    }
}

/// The ready-made shapes. Each is a closed path that fills the box it is dragged into.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Preset {
    Triangle,
    RightTriangle,
    Diamond,
    Pentagon,
    Hexagon,
    Octagon,
    Star4,
    Star5,
    Star6,
    Heart,
    Arrow,
    Cross,
}

impl Preset {
    /// Every preset, in the order the UI lists them (tool numbers 10, 11, ...).
    pub const ALL: [Preset; 12] = [
        Preset::Triangle,
        Preset::RightTriangle,
        Preset::Diamond,
        Preset::Pentagon,
        Preset::Hexagon,
        Preset::Octagon,
        Preset::Star4,
        Preset::Star5,
        Preset::Star6,
        Preset::Heart,
        Preset::Arrow,
        Preset::Cross,
    ];

    /// The preset for tool number `i` (10 is the first).
    pub fn from_index(i: i32) -> Option<Preset> {
        usize::try_from(i - 10)
            .ok()
            .and_then(|k| Preset::ALL.get(k).copied())
    }

    pub fn name(self) -> &'static str {
        match self {
            Preset::Triangle => "Triangle",
            Preset::RightTriangle => "Right triangle",
            Preset::Diamond => "Diamond",
            Preset::Pentagon => "Pentagon",
            Preset::Hexagon => "Hexagon",
            Preset::Octagon => "Octagon",
            Preset::Star4 => "4-point star",
            Preset::Star5 => "5-point star",
            Preset::Star6 => "6-point star",
            Preset::Heart => "Heart",
            Preset::Arrow => "Arrow",
            Preset::Cross => "Cross",
        }
    }

    /// Width over height of the shape when it is regular (what holding Shift while dragging gives):
    /// a regular hexagon is wider than it is tall, a square-ish cross is not.
    pub fn aspect(self) -> f64 {
        let bounds = |pts: &[Point]| {
            let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for p in pts {
                x0 = x0.min(p.x);
                y0 = y0.min(p.y);
                x1 = x1.max(p.x);
                y1 = y1.max(p.y);
            }
            (x1 - x0) / (y1 - y0)
        };
        match self {
            Preset::Triangle => bounds(&ring(3, -90.0, 1.0, None)),
            Preset::Pentagon => bounds(&ring(5, -90.0, 1.0, None)),
            Preset::Hexagon => bounds(&ring(6, 0.0, 1.0, None)),
            Preset::Octagon => bounds(&ring(8, 22.5, 1.0, None)),
            Preset::Star4 => bounds(&ring(4, -90.0, 1.0, Some(0.4))),
            Preset::Star5 => bounds(&ring(5, -90.0, 1.0, Some(0.382))),
            Preset::Star6 => bounds(&ring(6, -90.0, 1.0, Some(0.5))),
            Preset::Heart => 20.0 / 18.35,
            Preset::RightTriangle | Preset::Diamond | Preset::Arrow | Preset::Cross => 1.0,
        }
    }

    /// The outline filling a `w` by `h` box from its top-left corner.
    pub fn path(self, w: f64, h: f64) -> BezPath {
        let unit = |pts: &[(f64, f64)]| polygon(pts.iter().map(|&(x, y)| Point::new(x * w, y * h)));
        match self {
            Preset::Triangle => fit(&ring(3, -90.0, 1.0, None), w, h),
            Preset::RightTriangle => unit(&[(0.0, 0.0), (1.0, 1.0), (0.0, 1.0)]),
            Preset::Diamond => unit(&[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)]),
            Preset::Pentagon => fit(&ring(5, -90.0, 1.0, None), w, h),
            // Flat top and bottom.
            Preset::Hexagon => fit(&ring(6, 0.0, 1.0, None), w, h),
            Preset::Octagon => fit(&ring(8, 22.5, 1.0, None), w, h),
            Preset::Star4 => fit(&ring(4, -90.0, 1.0, Some(0.4)), w, h),
            Preset::Star5 => fit(&ring(5, -90.0, 1.0, Some(0.382)), w, h),
            Preset::Star6 => fit(&ring(6, -90.0, 1.0, Some(0.5)), w, h),
            Preset::Arrow => unit(&[
                (0.0, 0.3),
                (0.6, 0.3),
                (0.6, 0.0),
                (1.0, 0.5),
                (0.6, 1.0),
                (0.6, 0.7),
                (0.0, 0.7),
            ]),
            Preset::Cross => {
                let (a, b) = (1.0 / 3.0, 2.0 / 3.0);
                unit(&[
                    (a, 0.0),
                    (b, 0.0),
                    (b, a),
                    (1.0, a),
                    (1.0, b),
                    (b, b),
                    (b, 1.0),
                    (a, 1.0),
                    (a, b),
                    (0.0, b),
                    (0.0, a),
                    (a, a),
                ])
            }
            Preset::Heart => {
                // The familiar heart, drawn in a 20 by 18.35 box at (2, 3) and fitted to the box.
                let mut p = BezPath::new();
                p.move_to((12.0, 21.35));
                p.line_to((10.55, 20.03));
                p.curve_to((5.4, 15.36), (2.0, 12.28), (2.0, 8.5));
                p.curve_to((2.0, 5.42), (4.42, 3.0), (7.5, 3.0));
                p.curve_to((9.24, 3.0), (10.91, 3.81), (12.0, 5.09));
                p.curve_to((13.09, 3.81), (14.76, 3.0), (16.5, 3.0));
                p.curve_to((19.58, 3.0), (22.0, 5.42), (22.0, 8.5));
                p.curve_to((22.0, 12.28), (18.6, 15.36), (13.45, 20.04));
                p.line_to((12.0, 21.35));
                p.close_path();
                Affine::scale_non_uniform(w / 20.0, h / 18.35) * Affine::translate((-2.0, -3.0)) * p
            }
        }
    }
}

/// A closed straight-sided path through `pts`.
fn polygon(pts: impl IntoIterator<Item = Point>) -> BezPath {
    let mut p = BezPath::new();
    for (i, q) in pts.into_iter().enumerate() {
        if i == 0 {
            p.move_to(q);
        } else {
            p.line_to(q);
        }
    }
    p.close_path();
    p
}

/// `n` points on a circle of radius `r` starting at `start` degrees (0 is to the right, angles grow
/// clockwise on screen). With `inner`, a second ring of that fraction of the radius sits halfway
/// between them, making a star.
fn ring(n: usize, start: f64, r: f64, inner: Option<f64>) -> Vec<Point> {
    let at = |deg: f64, rad: f64| {
        let a = deg.to_radians();
        Point::new(rad * a.cos(), rad * a.sin())
    };
    let step = 360.0 / n as f64;
    let mut out = Vec::new();
    for i in 0..n {
        out.push(at(start + step * i as f64, r));
        if let Some(k) = inner {
            out.push(at(start + step * (i as f64 + 0.5), r * k));
        }
    }
    out
}

/// A closed path through `pts`, stretched to fill a `w` by `h` box exactly.
fn fit(pts: &[Point], w: f64, h: f64) -> BezPath {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in pts {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    }
    let (sx, sy) = (w / (x1 - x0), h / (y1 - y0));
    polygon(
        pts.iter()
            .map(|p| Point::new((p.x - x0) * sx, (p.y - y0) * sy)),
    )
}

/// Modifier behaviour while dragging a new shape.
#[derive(Clone, Copy, Default, Debug)]
pub struct ShapeOpts {
    /// Rectangle and ellipse: make a square or circle. Line: snap to 45 degree steps.
    pub constrain: bool,
    /// Start the drag at the centre instead of a corner or end point.
    pub from_center: bool,
}

/// A shape ready to be added to the document.
#[derive(Clone, Debug)]
pub struct NewShape {
    pub kind: Kind,
    /// Placement in the parent's coordinates (the layer's, which is world space).
    pub transform: Affine,
    pub style: Style,
}

/// Default fill and outline for new closed shapes, and the stroke of new lines.
pub const DEFAULT_FILL: [u8; 4] = [74, 144, 217, 255];
pub const DEFAULT_STROKE: [u8; 4] = [30, 50, 80, 255];

/// Drags shorter than this (world units) in every direction create nothing.
const MIN_EXTENT: f64 = 1e-6;

/// The shape for dragging `tool` from `a` to `b`, or `None` for an empty drag.
pub fn shape_from_drag(tool: ShapeTool, a: Point, b: Point, o: ShapeOpts) -> Option<NewShape> {
    match tool {
        ShapeTool::Preset(_) => {
            let r = drag_box(tool, a, b, o);
            let ShapeTool::Preset(preset) = tool else {
                unreachable!()
            };
            if r.width() < MIN_EXTENT || r.height() < MIN_EXTENT {
                return None;
            }
            Some(NewShape {
                kind: Kind::Path(preset.path(r.width(), r.height())),
                transform: Affine::translate((r.x0, r.y0)),
                style: Style {
                    fill: Some(Paint::Solid(DEFAULT_FILL)),
                    stroke: Some(Stroke::solid(DEFAULT_STROKE, 1.0)),
                    ..Default::default()
                },
            })
        }
        ShapeTool::Rect | ShapeTool::Ellipse => {
            let r = drag_rect(a, b, o);
            if r.width() < MIN_EXTENT || r.height() < MIN_EXTENT {
                return None;
            }
            let style = Style {
                fill: Some(Paint::Solid(DEFAULT_FILL)),
                stroke: Some(Stroke::solid(DEFAULT_STROKE, 1.0)),
                ..Default::default()
            };
            Some(if tool == ShapeTool::Rect {
                NewShape {
                    kind: Kind::Rect {
                        w: r.width(),
                        h: r.height(),
                        radius: 0.0,
                    },
                    transform: Affine::translate((r.x0, r.y0)),
                    style,
                }
            } else {
                NewShape {
                    kind: Kind::Ellipse {
                        rx: r.width() * 0.5,
                        ry: r.height() * 0.5,
                    },
                    transform: Affine::translate(r.center().to_vec2()),
                    style,
                }
            })
        }
        ShapeTool::Line => {
            let (p0, p1) = drag_line(a, b, o);
            if (p1 - p0).hypot() < MIN_EXTENT {
                return None;
            }
            let mut path = BezPath::new();
            path.move_to((0.0, 0.0));
            path.line_to((p1 - p0).to_point());
            Some(NewShape {
                kind: Kind::Path(path),
                transform: Affine::translate(p0.to_vec2()),
                style: Style {
                    fill: None,
                    stroke: Some(Stroke::solid(DEFAULT_STROKE, 2.0)),
                    ..Default::default()
                },
            })
        }
    }
}

/// The object for a finished pen path: closed paths get the default fill and outline,
/// open ones only a stroke. `None` if the path is too short to draw.
pub fn shape_from_pen(path: &crate::pen::PenPath) -> Option<NewShape> {
    if !path.is_valid() {
        return None;
    }
    let bez = path.to_bezpath();
    let origin = path.anchors[0].pos;
    // Store the path relative to its first anchor so moving the object is a pure translate.
    let local = Affine::translate(-origin.to_vec2()) * bez;
    Some(NewShape {
        kind: Kind::Path(local),
        transform: Affine::translate(origin.to_vec2()),
        style: Style {
            fill: path.closed.then_some(Paint::Solid(DEFAULT_FILL)),
            stroke: Some(Stroke::solid(
                DEFAULT_STROKE,
                if path.closed { 1.0 } else { 2.0 },
            )),
            ..Default::default()
        },
    })
}

/// The box a drag of `tool` from `a` to `b` fills. Like `drag_rect`, except that holding Shift on
/// a preset gives its regular proportions (a regular hexagon, say) instead of a square.
pub fn drag_box(tool: ShapeTool, a: Point, b: Point, o: ShapeOpts) -> Rect {
    let ShapeTool::Preset(preset) = tool else {
        return drag_rect(a, b, o);
    };
    if !o.constrain {
        return drag_rect(a, b, o);
    }
    let d = b - a;
    let k = preset.aspect();
    // The smallest box of the right shape that holds the drag, keeping its direction.
    let w = d.x.abs().max(d.y.abs() * k);
    let sign = |v: f64| if v == 0.0 { 1.0 } else { v.signum() };
    let fixed = Point::new(a.x + w * sign(d.x), a.y + w / k * sign(d.y));
    drag_rect(
        a,
        fixed,
        ShapeOpts {
            constrain: false,
            ..o
        },
    )
}

/// The rectangle a drag from `a` to `b` describes.
pub fn drag_rect(a: Point, b: Point, o: ShapeOpts) -> Rect {
    let mut d = b - a;
    if o.constrain {
        // A square: both sides take the longer one, each keeping the drag's direction.
        let side = d.x.abs().max(d.y.abs());
        d.x = side.copysign(if d.x == 0.0 { 1.0 } else { d.x });
        d.y = side.copysign(if d.y == 0.0 { 1.0 } else { d.y });
    }
    if o.from_center {
        Rect::new(
            a.x - d.x.abs(),
            a.y - d.y.abs(),
            a.x + d.x.abs(),
            a.y + d.y.abs(),
        )
    } else {
        Rect::from_points(a, a + d)
    }
}

/// The end points of a line dragged from `a` to `b`.
pub fn drag_line(a: Point, b: Point, o: ShapeOpts) -> (Point, Point) {
    let mut d = b - a;
    if o.constrain && d.hypot2() > 0.0 {
        let step = std::f64::consts::FRAC_PI_4;
        let angle = (d.atan2() / step).round() * step;
        d = kurbo::Vec2::from_angle(angle) * d.hypot();
    }
    if o.from_center {
        (a - d, a + d)
    } else {
        (a, a + d)
    }
}

/// The largest corner radius a `w` x `h` rectangle can have: half its shorter side, so the
/// corners never overlap. Negative or non-finite requests become 0.
pub fn clamp_radius(radius: f64, w: f64, h: f64) -> f64 {
    if !radius.is_finite() || radius <= 0.0 {
        return 0.0;
    }
    radius.min(w.min(h) * 0.5)
}

/// Round the corners of a new rectangle (clamped, see `clamp_radius`). Other shapes pass
/// through unchanged.
pub fn with_corner_radius(mut shape: NewShape, radius: f64) -> NewShape {
    if let Kind::Rect {
        w, h, radius: r, ..
    } = &mut shape.kind
    {
        *r = clamp_radius(radius, *w, *h);
    }
    shape
}

/// New text with its top-left corner at `at`, filled with the default text colour. `width`
/// makes it area text that wraps there; `None` makes point text.
pub fn text_shape(
    at: Point,
    text: &str,
    style: oxi_text::TextStyle,
    width: Option<f64>,
) -> NewShape {
    NewShape {
        kind: Kind::Text {
            text: text.to_string(),
            style,
            width,
        },
        transform: Affine::translate(at.to_vec2()),
        style: Style {
            fill: Some(Paint::Solid(DEFAULT_TEXT)),
            stroke: None,
            ..Default::default()
        },
    }
}

/// The colour new text is filled with.
pub const DEFAULT_TEXT: [u8; 4] = [34, 34, 34, 255];

/// Merge key of the run of edits made by dragging a corner-radius control.
const RADIUS_RUN: u64 = 0x5241_4449;

impl Editor {
    /// Set the corner radius of every rectangle among the selected shapes (clamped per
    /// rectangle to half its shorter side). Others are skipped. A run of calls is one undo
    /// step, so dragging a spin box undoes in one go. Returns the area to repaint, `None` if
    /// nothing changed, and `NothingToDo` if no rectangle was selected.
    pub fn set_corner_radius(
        &mut self,
        ids: &[ObjId],
        radius: f64,
    ) -> Result<Option<Rect>, DocError> {
        let (_, leaves) = crate::pathops::selected_shapes(&self.doc, ids)?;
        let mut any = false;
        let mut cmds = Vec::new();
        for id in leaves {
            if let Some(Node {
                kind: Kind::Rect { w, h, radius: old },
                ..
            }) = self.doc.node(id)
            {
                any = true;
                let new = clamp_radius(radius, *w, *h);
                if (new - old).abs() > 1e-9 {
                    cmds.push(Command::SetKind {
                        id,
                        kind: Kind::Rect {
                            w: *w,
                            h: *h,
                            radius: new,
                        },
                    });
                }
            }
        }
        if !any {
            return Err(DocError::NothingToDo);
        }
        match cmds.len() {
            0 => Ok(None),
            1 => self.exec_merging(cmds.pop().expect("one command"), RADIUS_RUN),
            _ => self.exec_merging(Command::Batch(cmds), RADIUS_RUN),
        }
    }

    /// Add `shape` on top of `parent` as one undo step. Returns the new object's id and
    /// the area to repaint.
    pub fn add_shape(
        &mut self,
        parent: ObjId,
        shape: NewShape,
    ) -> Result<(ObjId, Option<Rect>), DocError> {
        let id = self.doc.alloc_id();
        let index = self.doc.node(parent).map_or(0, |n| n.kind.children().len());
        let node = Node::new(id, shape.kind)
            .with_transform(shape.transform)
            .with_style(shape.style);
        let dirty = self.exec(Command::Add {
            parent: Some(parent),
            index,
            subtree: SubTree::single(node),
        })?;
        Ok((id, dirty))
    }
}
