//! What is in the document, in the shapes the requests use. All positions are page coordinates:
//! document units (96 per inch) with the origin at the first page's top-left corner.

use oxi_doc::kurbo::{Affine, Point, Rect};
use oxi_doc::nodes::NodePath;
use oxi_doc::{AttachMode, Document, Kind, Node, ObjId, Transparency, PAGE_GAP};
use oxi_text::{Align, Baseline, TextStyle};
use serde_json::{json, Map, Value};

use crate::values::{hex, paint_value, round};
use crate::Context;

/// How much of a text the tree shows.
const PREVIEW_CHARS: usize = 60;

pub(crate) fn rect(r: Rect) -> Value {
    json!([
        round(r.x0),
        round(r.y0),
        round(r.width()),
        round(r.height())
    ])
}

pub(crate) fn kind_name(k: &Kind) -> &'static str {
    match k {
        Kind::Layer { .. } => "layer",
        Kind::Group { .. } => "group",
        Kind::Path(_) => "path",
        Kind::Rect { .. } => "rect",
        Kind::Ellipse { .. } => "ellipse",
        Kind::Text { .. } => "text",
        Kind::Image { .. } => "image",
    }
}

pub(crate) fn status(ctx: &Context) -> Value {
    let doc = &ctx.editor.doc;
    let page = doc.page();
    let layers: Vec<Value> = doc
        .roots()
        .iter()
        .filter_map(|id| doc.node(*id))
        .map(|n| {
            json!({
                "id": n.id.0,
                "name": n.name,
                "visible": n.visible,
                "locked": n.locked,
                "objects": n.kind.children().len(),
            })
        })
        .collect();
    let mut out = json!({
        "state": ctx.state(),
        "documents": ctx.tabs,
        "page": {
            "width": round(page.width),
            "height": round(page.height),
            "count": page.count,
            "gap": PAGE_GAP,
            "current": ctx.current_page + 1,
            "unit_shown": page.unit.label(),
        },
        "layers": layers,
        "active_layer": ctx.active_layer.0,
        "selection": ctx.selection.iter().map(|i| i.0).collect::<Vec<_>>(),
        "file": ctx.file,
        "view": ctx.view,
        "guides": doc.guides().iter().map(|g| {
            if g.vertical { json!({"x": round(g.pos)}) } else { json!({"y": round(g.pos)}) }
        }).collect::<Vec<_>>(),
        "can_undo": ctx.editor.can_undo(),
        "can_redo": ctx.editor.can_redo(),
    });
    if let Some(why) = ctx.busy {
        out["busy"] = json!(why);
    }
    if let Some(object) = ctx.typing {
        out["typing"] = json!(object.map(|o| o.0));
    }
    out
}

/// The fields every listing has.
fn summary(doc: &Document, n: &Node) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("id".into(), json!(n.id.0));
    m.insert("type".into(), json!(kind_name(&n.kind)));
    if let Some(name) = &n.name {
        m.insert("name".into(), json!(name));
    }
    if let Some(b) = doc.subtree_bounds(n.id) {
        m.insert("bounds".into(), rect(b));
    }
    if !n.visible {
        m.insert("visible".into(), json!(false));
    }
    if n.locked {
        m.insert("locked".into(), json!(true));
    }
    m
}

/// The layers, or what is under `id`, as an outline.
pub(crate) fn tree(doc: &Document, id: Option<ObjId>, limit: usize) -> Result<Value, String> {
    fn walk(doc: &Document, id: ObjId, left: &mut usize, cut: &mut bool) -> Option<Value> {
        let n = doc.node(id)?;
        if *left == 0 {
            *cut = true;
            return None;
        }
        *left -= 1;
        let mut m = summary(doc, n);
        if let Kind::Text { text, .. } = &n.kind {
            let mut preview: String = text.chars().take(PREVIEW_CHARS).collect();
            if preview.len() < text.len() {
                preview.push('…');
            }
            m.insert("text".into(), json!(preview));
        }
        if n.kind.is_container() {
            let children: Vec<Value> = n
                .kind
                .children()
                .iter()
                .filter_map(|c| walk(doc, *c, left, cut))
                .collect();
            m.insert("children".into(), Value::Array(children));
        }
        Some(Value::Object(m))
    }
    let tops = match id {
        Some(id) => {
            doc.node(id).ok_or(format!("there is no object {}", id.0))?;
            vec![id]
        }
        None => doc.roots().to_vec(),
    };
    let (mut left, mut cut) = (limit, false);
    let objects: Vec<Value> = tops
        .iter()
        .filter_map(|t| walk(doc, *t, &mut left, &mut cut))
        .collect();
    let mut out = json!({"objects": objects});
    if cut {
        out["truncated"] = json!(true);
    }
    Ok(out)
}

/// Full descriptions of `ids`.
pub(crate) fn list(
    doc: &Document,
    ids: &[ObjId],
    limit: usize,
    nodes: bool,
) -> Result<Value, String> {
    let objects = ids
        .iter()
        .take(limit)
        .map(|id| {
            doc.node(*id)
                .map(|n| {
                    let mut v = full(doc, n);
                    if let (true, Kind::Path(p)) = (nodes, &n.kind) {
                        v["nodes"] = anchors(doc, n.id, p);
                    }
                    v
                })
                .ok_or(format!("there is no object {}", id.0))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = json!({"objects": objects});
    if ids.len() > limit {
        out["truncated"] = json!(true);
    }
    Ok(out)
}

/// The anchors of a path and their handles, on the page, as the node tool shows them.
fn anchors(doc: &Document, id: ObjId, path: &oxi_doc::kurbo::BezPath) -> Value {
    let world = doc.world_transform(id).unwrap_or(Affine::IDENTITY);
    let xy = |p: Point| json!([round(p.x), round(p.y)]);
    NodePath::from_bezpath(path)
        .transformed(world)
        .subpaths
        .iter()
        .map(|s| {
            json!({
                "closed": s.closed,
                "anchors": s.anchors.iter().map(|a| json!({
                    "at": xy(a.pos),
                    "in": xy(a.pos + a.handle_in),
                    "out": xy(a.pos + a.handle_out),
                })).collect::<Vec<_>>(),
            })
        })
        .collect()
}

/// Where the object's own origin is on the page, and its whole transform if that does more than
/// move it.
fn placement(m: &mut Map<String, Value>, world: Affine, origin: bool) {
    let c = world.as_coeffs();
    if origin {
        let p = world * Point::ZERO;
        m.insert("x".into(), json!(round(p.x)));
        m.insert("y".into(), json!(round(p.y)));
    }
    let moves_only = [c[0] - 1.0, c[1], c[2], c[3] - 1.0]
        .iter()
        .all(|d| d.abs() < 1e-9);
    if !moves_only {
        m.insert("transform".into(), json!(c.map(round)));
    }
}

fn full(doc: &Document, n: &Node) -> Value {
    let mut m = summary(doc, n);
    if let Some(p) = n.parent {
        m.insert("parent".into(), json!(p.0));
    }
    let world = doc.world_transform(n.id).unwrap_or(Affine::IDENTITY);
    match &n.kind {
        Kind::Layer { children } | Kind::Group { children } => {
            m.insert(
                "children".into(),
                json!(children.iter().map(|c| c.0).collect::<Vec<_>>()),
            );
            if n.clip.is_some() {
                m.insert("clipped".into(), json!(true));
            }
            return Value::Object(m);
        }
        Kind::Path(p) => {
            let mut p = p.clone();
            p.apply_affine(world);
            m.insert("d".into(), json!(path_data(&p)));
        }
        Kind::Rect { w, h, radius } => {
            placement(&mut m, world, true);
            m.insert("w".into(), json!(round(*w)));
            m.insert("h".into(), json!(round(*h)));
            if *radius > 0.0 {
                m.insert("radius".into(), json!(round(*radius)));
            }
        }
        Kind::Ellipse { rx, ry } => {
            placement(&mut m, world, true);
            m.insert("rx".into(), json!(round(*rx)));
            m.insert("ry".into(), json!(round(*ry)));
        }
        Kind::Image { w, h, image } => {
            placement(&mut m, world, true);
            m.insert("w".into(), json!(round(*w)));
            m.insert("h".into(), json!(round(*h)));
            m.insert("pixels".into(), json!([image.width(), image.height()]));
        }
        Kind::Text { text, style, width } => {
            placement(&mut m, world, true);
            m.insert("text".into(), json!(text));
            if let Some(w) = width {
                m.insert("width".into(), json!(round(*w)));
            }
            m.insert("font".into(), font(style));
            // Only a live link: with its shape gone the text is ordinary text.
            if let Some(a) = n
                .attach
                .as_ref()
                .filter(|_| doc.label_target(n.id).is_some())
            {
                m.insert("on".into(), json!(a.target.0));
                match a.mode {
                    AttachMode::Inside { valign } => {
                        m.insert("valign".into(), json!(format!("{valign:?}").to_lowercase()));
                    }
                    AttachMode::Along {
                        start,
                        dist,
                        reverse,
                    } => {
                        m.insert(
                            "along".into(),
                            json!({"start": round(start), "dist": round(dist), "reverse": reverse}),
                        );
                    }
                }
            }
            let runs: Vec<Value> = style.valid_runs(text).map(|r| run(text, r)).collect();
            if !runs.is_empty() {
                m.insert("runs".into(), Value::Array(runs));
            }
        }
    }
    if let Some(f) = &n.style.fill {
        m.insert("fill".into(), paint_value(f));
    }
    if let Some(s) = &n.style.stroke {
        let mut v = json!({"color": paint_value(&s.paint), "width": round(s.width)});
        v["join"] = json!(format!("{:?}", s.join).to_lowercase());
        v["cap"] = json!(format!("{:?}", s.cap).to_lowercase());
        if let Some(d) = &s.dash {
            v["dash"] = json!(d.pattern);
        }
        m.insert("stroke".into(), v);
    }
    match n.style.transparency {
        Transparency::None => {}
        Transparency::Flat { value } => {
            m.insert("opacity".into(), json!(round(1.0 - value)));
        }
        Transparency::Linear { start, end, angle } => {
            m.insert(
                "transparency".into(),
                json!({"type": "linear", "start": start, "end": end, "angle": angle}),
            );
        }
        Transparency::Radial { start, end } => {
            m.insert(
                "transparency".into(),
                json!({"type": "radial", "start": start, "end": end}),
            );
        }
    }
    if let Some(s) = &n.style.shadow {
        m.insert(
            "shadow".into(),
            json!({
                "color": hex([s.color[0], s.color[1], s.color[2], 255]),
                "opacity": round(f64::from(s.color[3]) / 255.0),
                "x": round(s.dx),
                "y": round(s.dy),
                "blur": round(s.blur),
            }),
        );
    }
    Value::Object(m)
}

/// SVG path data with rounded numbers.
fn path_data(p: &oxi_doc::kurbo::BezPath) -> String {
    use oxi_doc::kurbo::PathEl;
    let at = |p: &Point| format!("{} {}", round(p.x), round(p.y));
    p.elements()
        .iter()
        .map(|el| match el {
            PathEl::MoveTo(a) => format!("M{}", at(a)),
            PathEl::LineTo(a) => format!("L{}", at(a)),
            PathEl::QuadTo(a, b) => format!("Q{} {}", at(a), at(b)),
            PathEl::CurveTo(a, b, c) => format!("C{} {} {}", at(a), at(b), at(c)),
            PathEl::ClosePath => "Z".to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn font(s: &TextStyle) -> Value {
    let align = match s.align {
        Align::Start => "start",
        Align::Center => "center",
        Align::End => "end",
        Align::Justify => "justify",
    };
    json!({
        "family": s.family,
        "size": s.size,
        "weight": s.weight,
        "italic": s.italic,
        "align": align,
        "line_height": s.line_height,
        "letter_spacing": s.letter_spacing,
        "underline": s.underline,
        "strike": s.strike,
    })
}

/// A run with its ends counted in characters, not bytes.
fn run(text: &str, r: &oxi_text::Run) -> Value {
    let s = &r.style;
    let mut v = json!({
        "start": text[..r.start].chars().count(),
        "end": text[..r.end].chars().count(),
    });
    if let Some(x) = &s.family {
        v["family"] = json!(x);
    }
    if let Some(x) = s.size {
        v["size"] = json!(x);
    }
    if let Some(x) = s.weight {
        v["weight"] = json!(x);
    }
    if let Some(x) = s.italic {
        v["italic"] = json!(x);
    }
    if let Some(x) = s.letter_spacing {
        v["letter_spacing"] = json!(x);
    }
    if let Some(x) = s.underline {
        v["underline"] = json!(x);
    }
    if let Some(x) = s.strike {
        v["strike"] = json!(x);
    }
    if let Some(x) = s.color {
        v["color"] = json!(hex(x));
    }
    if let Some(x) = s.baseline {
        v["baseline"] = json!(match x {
            Baseline::Normal => "normal",
            Baseline::Super => "super",
            Baseline::Sub => "sub",
        });
    }
    v
}
