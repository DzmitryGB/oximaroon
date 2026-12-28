//! Changes: a list of operations made as one undo step, all or nothing.

use std::collections::HashSet;

use oxi_doc::kurbo::{Affine, Point, Rect, Shape, Vec2};
use oxi_doc::{
    Attach, AttachMode, Cap, Command, Dash, DocError, Document, Editor, Join, Kind, Node, ObjId,
    Shadow, Stroke, Style, SubTree, Transparency, VAlign,
};
use oxi_text::{Align, Baseline, Run, RunStyle, TextStyle};
use serde_json::{Map, Value};

use crate::fields::Fields;
use crate::values;

const MAX_OPS: usize = 10_000;
const MAX_DEPTH: usize = 32;
const MAX_TEXT: usize = 1_000_000;
const MAX_PICTURE_BYTES: u64 = 64 << 20;

#[derive(Default)]
pub(crate) struct Done {
    /// Names given to new objects with `"ref"`, and their ids.
    pub refs: Map<String, Value>,
    /// What was added or changed (and is still there), to describe in the reply.
    pub touched: Vec<ObjId>,
    pub edited: bool,
}

pub(crate) fn apply(
    editor: &mut Editor,
    active_layer: ObjId,
    protected: Option<ObjId>,
    ops: Vec<Value>,
) -> Result<(Done, Option<Rect>), String> {
    if ops.len() > MAX_OPS {
        return Err(format!("at most {MAX_OPS} operations at once"));
    }
    let before = editor.state_id();
    let pages = editor.doc.page().span();
    let was = protected.and_then(|id| editor.doc.node(id).cloned());
    let old_extent = editor.doc.extent();
    let mut done = editor.atomically(|ed| {
        let mut done = Done::default();
        for (i, op) in ops.into_iter().enumerate() {
            one(ed, active_layer, op, &mut done).map_err(|e| format!("operation {i}: {e}"))?;
        }
        if let Some(was) = &was {
            if ed.doc.node(was.id) != Some(was) {
                return Err(format!("{} is being typed into; leave it alone", was.id.0));
            }
        }
        let mut seen = HashSet::new();
        done.touched
            .retain(|id| ed.doc.node(*id).is_some() && seen.insert(*id));
        Ok::<_, String>(done)
    })?;
    done.edited = editor.state_id() != before;
    // Everything the drawing covered or covers now.
    let dirty = [old_extent, editor.doc.extent()]
        .into_iter()
        .flatten()
        .fold(pages.union(editor.doc.page().span()), |a, b| a.union(b));
    let changed = done.edited.then_some(dirty);
    Ok((done, changed))
}

pub(crate) fn doc_error(e: DocError) -> String {
    match e {
        DocError::NoSuchNode(i) => format!("there is no object {}", i.0),
        DocError::NotAContainer(i) => format!("{} is not a layer or group", i.0),
        DocError::BadParent(i) => format!("{} cannot go there", i.0),
        DocError::Cycle(i) => format!("{} cannot go inside itself", i.0),
        DocError::BadIndex => "\"index\" is past the end".into(),
        DocError::NothingToDo => "nothing to do".into(),
        e => e.to_string(),
    }
}

/// An id, or "$name" for one made earlier in this request.
pub(crate) fn resolve(v: &Value, done: &Done, doc: &Document) -> Result<ObjId, String> {
    let id = match v {
        Value::String(s) => s
            .strip_prefix('$')
            .and_then(|name| done.refs.get(name))
            .and_then(Value::as_u64),
        v => v.as_u64(),
    }
    .map(ObjId)
    .ok_or_else(|| format!("{v} is not an object id or a \"$ref\" made above"))?;
    doc.node(id)
        .ok_or_else(|| format!("there is no object {}", id.0))?;
    Ok(id)
}

pub(crate) fn any_locked_below(doc: &Document, id: ObjId) -> bool {
    doc.subtree_ids(id)
        .iter()
        .any(|i| doc.node(*i).is_some_and(|n| n.locked))
}

pub(crate) fn check_unlocked(doc: &Document, id: ObjId) -> Result<(), String> {
    if doc.is_locked(id) {
        Err(format!("{} is locked", id.0))
    } else {
        Ok(())
    }
}

fn index_in(doc: &Document, parent: Option<ObjId>, index: Option<f64>) -> Result<usize, String> {
    let len = match parent {
        None => doc.roots().len(),
        Some(p) => doc.node(p).map_or(0, |n| n.kind.children().len()),
    };
    match index {
        None => Ok(len),
        Some(i) if i >= 0.0 && i.fract() == 0.0 && i <= len as f64 => Ok(i as usize),
        Some(_) => Err(format!("\"index\" is 0 (bottom) to {len} (top)")),
    }
}

pub(crate) fn inverse(t: Affine) -> Result<Affine, String> {
    if t.determinant().abs() > 1e-12 {
        Ok(t.inverse())
    } else {
        Err("an object scaled to nothing cannot be placed".into())
    }
}

fn one(ed: &mut Editor, active_layer: ObjId, op: Value, done: &mut Done) -> Result<(), String> {
    let mut f = Fields::new(op, "the operation")?;
    let name = f.string("op")?.unwrap_or_default();
    match name.as_str() {
        "add" => add(ed, active_layer, f, done),
        "update" => update(ed, f, done),
        "delete" => {
            let id = resolve(&f.take("id").unwrap_or_default(), done, &ed.doc)?;
            f.finish()?;
            let doc = &ed.doc;
            check_unlocked(doc, id)?;
            if any_locked_below(doc, id) {
                return Err(format!("something inside {} is locked", id.0));
            }
            if doc.roots() == [id] {
                return Err("the only layer cannot be deleted".into());
            }
            ed.exec(Command::Remove { id }).map(drop).map_err(doc_error)
        }
        "move" => {
            let id = resolve(&f.take("id").unwrap_or_default(), done, &ed.doc)?;
            let parent = match f.take("parent") {
                Some(v) => Some(resolve(&v, done, &ed.doc)?),
                None => ed.doc.node(id).and_then(|n| n.parent),
            };
            let index = f.number("index")?;
            f.finish()?;
            let doc = &ed.doc;
            check_unlocked(doc, id)?;
            if let Some(p) = parent {
                check_unlocked(doc, p)?;
            }
            let node = doc.node(id).expect("resolved");
            let world = doc.world_transform(id).unwrap_or(Affine::IDENTITY);
            let new_parent_world = parent
                .and_then(|p| doc.world_transform(p))
                .unwrap_or(Affine::IDENTITY);
            let transform = (node.parent != parent)
                .then(|| inverse(new_parent_world).map(|i| i * world))
                .transpose()?;
            // `Command::Move` counts the siblings without the moved object.
            let index = match index {
                None => {
                    let len = index_in(doc, parent, None)?;
                    len - usize::from(node.parent == parent)
                }
                Some(i) => index_in(doc, parent, Some(i))?,
            };
            ed.exec(Command::Move { id, parent, index })
                .map_err(doc_error)?;
            if let Some(transform) = transform {
                ed.exec(Command::SetTransform { id, transform })
                    .map_err(doc_error)?;
            }
            done.touched.push(id);
            Ok(())
        }
        "group" => {
            let ids = f.array("ids")?.ok_or("\"group\" needs \"ids\"")?;
            let ids = ids
                .iter()
                .map(|v| resolve(v, done, &ed.doc))
                .collect::<Result<Vec<_>, _>>()?;
            let reference = f.string("ref")?;
            let title = f.string("name")?;
            f.finish()?;
            for id in &ids {
                check_unlocked(&ed.doc, *id)?;
            }
            let group = ed.doc.alloc_id();
            let cmd = ed.doc.group_command(&ids, group).map_err(|e| match e {
                DocError::NothingToDo => "a group needs two objects not already grouped".into(),
                e => doc_error(e),
            })?;
            ed.exec(cmd).map_err(doc_error)?;
            if title.is_some() {
                ed.exec(Command::SetName {
                    id: group,
                    name: title,
                })
                .map_err(doc_error)?;
            }
            if let Some(r) = reference {
                done.refs.insert(r, group.0.into());
            }
            done.touched.push(group);
            Ok(())
        }
        other => crate::ops::one(ed, other, f, done)
            .unwrap_or_else(|| Err(format!("unknown \"op\" \"{other}\""))),
    }
}

/// The mode a label is given by `along` (an object with any of `start`, `dist`, `reverse`, or
/// `true`; `false` or `null` for inside the shape) and `valign` (inside only), where `current` is
/// what it has now: what is not said stays as it is.
fn attach_mode(
    along: Option<Value>,
    valign: Option<Value>,
    current: Option<AttachMode>,
) -> Result<AttachMode, String> {
    let valign = match valign {
        None => None,
        Some(Value::String(s)) => Some(match s.as_str() {
            "top" => VAlign::Top,
            "middle" => VAlign::Middle,
            "bottom" => VAlign::Bottom,
            _ => return Err("\"valign\" is top, middle or bottom".into()),
        }),
        Some(_) => return Err("\"valign\" is top, middle or bottom".into()),
    };
    let inside = |valign: Option<VAlign>| AttachMode::Inside {
        valign: valign
            .or(match current {
                Some(AttachMode::Inside { valign }) => Some(valign),
                _ => None,
            })
            .unwrap_or_default(),
    };
    match along {
        None => match current {
            Some(m @ AttachMode::Along { .. }) if valign.is_none() => Ok(m),
            Some(AttachMode::Along { .. }) => {
                Err("\"valign\" is for text inside a shape; send \"along\": false first".into())
            }
            _ => Ok(inside(valign)),
        },
        Some(Value::Null | Value::Bool(false)) => Ok(inside(valign)),
        Some(v) => {
            if valign.is_some() {
                return Err("\"valign\" is for text inside a shape, not along its outline".into());
            }
            let (mut start, mut dist, mut reverse) = match current {
                Some(AttachMode::Along {
                    start,
                    dist,
                    reverse,
                }) => (start, dist, reverse),
                _ => (0.0, 0.0, false),
            };
            match v {
                Value::Bool(true) => {}
                Value::Object(_) => {
                    let mut f = Fields::new(v, "\"along\"")?;
                    start = f.number("start")?.unwrap_or(start);
                    dist = f.number("dist")?.unwrap_or(dist);
                    reverse = f.boolean("reverse")?.unwrap_or(reverse);
                    f.finish()?;
                }
                _ => {
                    return Err(
                        "\"along\" is true, false, or {\"start\", \"dist\", \"reverse\"}".into(),
                    )
                }
            }
            Ok(AttachMode::Along {
                start,
                dist,
                reverse,
            })
        }
    }
}

/// Check that `target` can carry the label `label` (a new one when `None`).
fn check_label_target(doc: &Document, target: ObjId, label: Option<ObjId>) -> Result<(), String> {
    let n = doc
        .node(target)
        .ok_or(format!("there is no object {}", target.0))?;
    if n.kind.label_frame().is_none() {
        return Err(format!(
            "{} cannot carry text (a rect, ellipse, image or path can)",
            target.0
        ));
    }
    if let Some(other) = doc.label_of(target).filter(|l| Some(*l) != label) {
        return Err(format!(
            "{} already has a label ({}): update that text instead",
            target.0, other.0
        ));
    }
    check_unlocked(doc, target)
}

/// Take `on`, `along` and `valign` out of a text object being added. A text put "on" a shape is
/// that shape's label: the shape places it, so it needs no position.
fn take_label(object: &mut Value, done: &Done, doc: &Document) -> Result<Option<Attach>, String> {
    let Some(map) = object.as_object_mut() else {
        return Ok(None);
    };
    let (on, along, valign) = (map.remove("on"), map.remove("along"), map.remove("valign"));
    let Some(on) = on else {
        if along.is_some() || valign.is_some() {
            return Err("\"along\" and \"valign\" go with \"on\"".into());
        }
        return Ok(None);
    };
    if map.get("type").and_then(Value::as_str) != Some("text") {
        return Err("only a text can be put \"on\" a shape".into());
    }
    let target = resolve(&on, done, doc)?;
    check_label_target(doc, target, None)?;
    let mode = attach_mode(along, valign, None)?;
    map.entry("x").or_insert(Value::from(0));
    map.entry("y").or_insert(Value::from(0));
    Ok(Some(Attach::new(target, mode)))
}

fn add(ed: &mut Editor, active_layer: ObjId, mut f: Fields, done: &mut Done) -> Result<(), String> {
    let mut object = f.take("object").ok_or("\"add\" needs \"object\"")?;
    let label = take_label(&mut object, done, &ed.doc)?;
    let says_align = object.get("font").and_then(|v| v.get("align")).is_some();
    let parent = f.take("parent");
    let index = f.number("index")?;
    let reference = f.string("ref")?;
    f.finish()?;
    let is_layer = object.get("type").and_then(Value::as_str) == Some("layer");
    let parent = match parent {
        Some(v) => Some(resolve(&v, done, &ed.doc)?),
        None if is_layer => None,
        None => Some(active_layer),
    };
    if is_layer != parent.is_none() {
        return Err("layers have no parent, and everything else needs one".into());
    }
    let parent_world = match parent {
        Some(p) => {
            let doc = &ed.doc;
            check_unlocked(doc, p)?;
            if !doc.node(p).is_some_and(|n| n.kind.is_container()) {
                return Err(doc_error(DocError::NotAContainer(p)));
            }
            doc.world_transform(p).unwrap_or(Affine::IDENTITY)
        }
        None => Affine::IDENTITY,
    };
    let index = index_in(&ed.doc, parent, index)?;
    let mut nodes = Vec::new();
    let root = build(ed, object, parent, parent_world, 0, &mut nodes)?;
    if let Some(attach) = label {
        // Centred inside the shape, from the start along its outline, unless the font says.
        if let (Kind::Text { style, .. }, false) = (&mut nodes[0].kind, says_align) {
            style.align = match attach.mode {
                AttachMode::Inside { .. } => Align::Center,
                AttachMode::Along { .. } => Align::Start,
            };
        }
        nodes[0].attach = Some(attach);
    }
    ed.exec(Command::Add {
        parent,
        index,
        subtree: SubTree { nodes },
    })
    .map_err(doc_error)?;
    if let Some(r) = reference {
        done.refs.insert(r, root.0.into());
    }
    done.touched.push(root);
    Ok(())
}

/// Make the nodes for `object` and its children, the object first. `world` is the transform of
/// its parent; positions in `object` are page positions.
fn build(
    ed: &mut Editor,
    object: Value,
    parent: Option<ObjId>,
    world: Affine,
    depth: usize,
    out: &mut Vec<Node>,
) -> Result<ObjId, String> {
    if depth > MAX_DEPTH {
        return Err("objects are nested too deeply".into());
    }
    let mut f = Fields::new(object, "the object")?;
    let kind = f.string("type")?.ok_or("an object needs a \"type\"")?;
    let id = ed.doc.alloc_id();
    let mut node = Node::new(id, Kind::Group { children: vec![] });
    node.parent = parent;
    // The object's origin, on the page.
    let place = |x: f64, y: f64| -> Result<Affine, String> {
        Ok(inverse(world)? * Affine::translate((x, y)))
    };
    let need = |v: Option<f64>, key: &str| v.ok_or(format!("a {kind} needs \"{key}\""));
    let mut children = Vec::new();
    match kind.as_str() {
        "layer" | "group" => {
            children = f.array("children")?.unwrap_or_default();
            if kind == "layer" {
                node.kind = Kind::Layer { children: vec![] };
            }
        }
        "rect" => {
            let (x, y) = (f.number("x")?, f.number("y")?);
            node.transform = place(need(x, "x")?, need(y, "y")?)?;
            let (w, h) = (f.size("w")?, f.size("h")?);
            node.kind = Kind::Rect {
                w: need(w, "w")?,
                h: need(h, "h")?,
                radius: f.number("radius")?.unwrap_or(0.0).max(0.0),
            };
        }
        "ellipse" => {
            let (cx, cy) = (f.number("x")?, f.number("y")?);
            node.transform = place(need(cx, "x")?, need(cy, "y")?)?;
            let (rx, ry) = (f.size("rx")?, f.size("ry")?);
            node.kind = Kind::Ellipse {
                rx: need(rx, "rx")?,
                ry: need(ry, "ry")?,
            };
        }
        "path" => {
            let d = f.string("d")?.ok_or("a path needs \"d\"")?;
            node.transform = inverse(world)?;
            node.kind = Kind::Path(values::path(&d)?);
        }
        "text" => {
            let (x, y) = (f.number("x")?, f.number("y")?);
            node.transform = place(need(x, "x")?, need(y, "y")?)?;
            let text = f.string("text")?.ok_or("a text needs \"text\"")?;
            check_text(&text)?;
            let width = f.size("width")?;
            let mut style = TextStyle::default();
            if let Some(v) = f.take("font") {
                set_font(&mut style, v)?;
            }
            if let Some(v) = f.array("runs")? {
                style.runs = runs(&text, v)?;
                style.tidy_runs(&text);
            }
            node.kind = Kind::Text { text, style, width };
        }
        "image" => {
            let (x, y) = (f.number("x")?, f.number("y")?);
            node.transform = place(need(x, "x")?, need(y, "y")?)?;
            let file = f
                .string("file")?
                .ok_or("an image needs \"file\": a PNG or JPEG")?;
            let image = picture(&file)?;
            let (pw, ph) = (f64::from(image.width()), f64::from(image.height()));
            let (w, h) = match (f.size("w")?, f.size("h")?) {
                (Some(w), Some(h)) => (w, h),
                (Some(w), None) => (w, w * ph / pw),
                (None, Some(h)) => (h * pw / ph, h),
                (None, None) => (pw, ph),
            };
            node.kind = Kind::Image { w, h, image };
        }
        other => {
            return Err(format!(
                "unknown type \"{other}\" (rect, ellipse, path, text, image, group, layer)"
            ))
        }
    }
    // Shapes that say nothing about paint look like ones drawn by hand.
    if !f.has("fill") && !f.has("stroke") {
        node.style = match node.kind {
            Kind::Rect { .. } | Kind::Ellipse { .. } | Kind::Path(_) => Style {
                fill: Some(oxi_doc::Paint::Solid(oxi_doc::tools::DEFAULT_FILL)),
                stroke: Some(Stroke::solid(oxi_doc::tools::DEFAULT_STROKE, 1.0)),
                ..Style::default()
            },
            Kind::Text { .. } => Style::fill([0, 0, 0, 255]),
            _ => Style::default(),
        };
    }
    set_style(&mut node.style, &mut f)?;
    if let Some(v) = f.take("name") {
        node.name = name_value(v)?;
    }
    node.visible = f.boolean("visible")?.unwrap_or(true);
    node.locked = f.boolean("locked")?.unwrap_or(false);
    f.finish()?;

    let at = out.len();
    out.push(node);
    let inner_world = world * out[at].transform;
    let mut ids = Vec::new();
    for child in children {
        if child.get("type").and_then(Value::as_str) == Some("layer") {
            return Err("a layer cannot be inside anything".into());
        }
        ids.push(build(ed, child, Some(id), inner_world, depth + 1, out)?);
    }
    if let Some(c) = out[at].kind.children_mut() {
        *c = ids;
    }
    Ok(id)
}

fn update(ed: &mut Editor, mut f: Fields, done: &mut Done) -> Result<(), String> {
    let id = resolve(&f.take("id").unwrap_or_default(), done, &ed.doc)?;
    let doc = &ed.doc;
    let node = doc.node(id).expect("resolved").clone();
    let unlocking = f.boolean("locked")?;
    if doc.is_locked(id) {
        let parent_locked = node.parent.is_some_and(|p| doc.is_locked(p));
        if unlocking != Some(false) || parent_locked {
            return Err(format!(
                "{} is locked (send \"locked\": false to unlock it)",
                id.0
            ));
        }
    }
    if let Some(locked) = unlocking {
        ed.exec(Command::SetLocked { id, locked })
            .map_err(doc_error)?;
    }

    // Geometry.
    let mut kind = node.kind.clone();
    match &mut kind {
        Kind::Rect { w, h, radius } => {
            *w = f.size("w")?.unwrap_or(*w);
            *h = f.size("h")?.unwrap_or(*h);
            *radius = f.number("radius")?.unwrap_or(*radius).max(0.0);
        }
        Kind::Ellipse { rx, ry } => {
            *rx = f.size("rx")?.unwrap_or(*rx);
            *ry = f.size("ry")?.unwrap_or(*ry);
        }
        Kind::Image { w, h, .. } => {
            *w = f.size("w")?.unwrap_or(*w);
            *h = f.size("h")?.unwrap_or(*h);
        }
        Kind::Path(p) => {
            if let Some(d) = f.string("d")? {
                let mut new = values::path(&d)?;
                new.apply_affine(inverse(
                    ed.doc.world_transform(id).unwrap_or(Affine::IDENTITY),
                )?);
                *p = new;
            }
        }
        Kind::Text { text, style, width } => {
            let new_text = f.string("text")?;
            if let Some(t) = &new_text {
                check_text(t)?;
                if t != text {
                    // Runs are positions in the old text.
                    style.runs.clear();
                }
                *text = t.clone();
            }
            if let Some(v) = f.take("width") {
                *width = match v {
                    Value::Null => None,
                    v => Some(
                        v.as_f64()
                            .filter(|w| *w > 0.0 && *w <= 1e7)
                            .ok_or("\"width\" is a number above 0, or null")?,
                    ),
                };
            }
            if let Some(v) = f.take("font") {
                set_font(style, v)?;
            }
            if let Some(v) = f.array("runs")? {
                style.runs = runs(text, v)?;
                style.tidy_runs(text);
            } else if f.has("fill") {
                // A new colour for the whole text replaces the colours inside it.
                for r in &mut style.runs {
                    r.style.color = None;
                }
                style.tidy_runs(text);
            }
        }
        Kind::Layer { .. } | Kind::Group { .. } => {
            if let Some(v) = f.take("clip") {
                let clip = match v {
                    Value::Null => None,
                    Value::String(d) => {
                        let mut p = values::path(&d)?;
                        p.apply_affine(inverse(
                            ed.doc.world_transform(id).unwrap_or(Affine::IDENTITY),
                        )?);
                        Some(p)
                    }
                    _ => return Err("\"clip\" is path data or null".into()),
                };
                ed.exec(Command::SetClip { id, clip }).map_err(doc_error)?;
            }
        }
    }
    if kind != node.kind {
        ed.exec(Command::SetKind { id, kind }).map_err(doc_error)?;
    }

    // What a text is tied to: `on` (a shape's id, or null to cut the tie), `along`, `valign`.
    if matches!(node.kind, Kind::Text { .. }) {
        let (on, along, valign) = (f.take("on"), f.take("along"), f.take("valign"));
        if on.is_some() || along.is_some() || valign.is_some() {
            let current = node.attach.clone();
            let target = match &on {
                Some(Value::Null) => None,
                Some(v) => Some(resolve(v, done, &ed.doc)?),
                None => current.as_ref().map(|a| a.target),
            };
            let attach = match target {
                None if along.is_some() || valign.is_some() => {
                    return Err("\"along\" and \"valign\" go with \"on\"".into())
                }
                None => None,
                Some(t) => {
                    check_label_target(&ed.doc, t, Some(id))?;
                    let mode = attach_mode(along, valign, current.as_ref().map(|a| a.mode))?;
                    Some(Attach::new(t, mode))
                }
            };
            if attach != node.attach {
                let cmd = ed.doc.set_attach_command(id, attach);
                ed.exec(cmd).map_err(doc_error)?;
            }
        }
    }

    // Position, on the page.
    let x = f.number("x")?;
    let y = f.number("y")?;
    let by = match f.take("move_by") {
        None => Vec2::ZERO,
        Some(v) => match v.as_array().map(Vec::as_slice) {
            Some([dx, dy]) => dx.as_f64().zip(dy.as_f64()).map(Vec2::from),
            _ => None,
        }
        .ok_or("\"move_by\" is [dx, dy]")?,
    };
    let turn = f.number("rotate_by")?;
    if x.is_some() || y.is_some() || by != Vec2::ZERO || turn.is_some() {
        let doc = &ed.doc;
        let world = doc.world_transform(id).unwrap_or(Affine::IDENTITY);
        let parent_world = node
            .parent
            .and_then(|p| doc.world_transform(p))
            .unwrap_or(Affine::IDENTITY);
        let bounds = doc.subtree_bounds(id);
        // What "x" and "y" set: the object's origin, or for objects without one their box.
        let anchor = match node.kind {
            Kind::Rect { .. } | Kind::Ellipse { .. } | Kind::Image { .. } | Kind::Text { .. } => {
                world * Point::ZERO
            }
            _ => bounds
                .map(|b| b.origin())
                .ok_or("it has nothing to place")?,
        };
        let shift = Vec2::new(
            x.map_or(0.0, |x| x - anchor.x),
            y.map_or(0.0, |y| y - anchor.y),
        ) + by;
        let mut moved = Affine::translate(shift) * world;
        if let Some(degrees) = turn {
            let centre = match node.kind {
                Kind::Path(ref p) => (world * p.clone()).bounding_box().center(),
                _ => bounds.ok_or("it has nothing to turn")?.center(),
            } + shift;
            moved = Affine::rotate_about(degrees.to_radians(), centre) * moved;
        }
        ed.exec(Command::SetTransform {
            id,
            transform: inverse(parent_world)? * moved,
        })
        .map_err(doc_error)?;
    }

    // Looks and the rest.
    let mut style = node.style.clone();
    set_style(&mut style, &mut f)?;
    if style != node.style {
        ed.exec(Command::SetStyle {
            id,
            style: Box::new(style),
        })
        .map_err(doc_error)?;
    }
    if let Some(v) = f.take("name") {
        ed.exec(Command::SetName {
            id,
            name: name_value(v)?,
        })
        .map_err(doc_error)?;
    }
    if let Some(visible) = f.boolean("visible")? {
        ed.exec(Command::SetVisible { id, visible })
            .map_err(doc_error)?;
    }
    let what = format!("{} {}", f.what(), id.0);
    f.finish().map_err(|e| {
        e.replace(
            "the operation",
            &format!("{what} (a {})", crate::describe::kind_name(&node.kind)),
        )
    })?;
    done.touched.push(id);
    Ok(())
}

fn name_value(v: Value) -> Result<Option<String>, String> {
    match v {
        Value::Null => Ok(None),
        Value::String(s) if s.len() <= 1000 => Ok(Some(s)),
        _ => Err("\"name\" is a short string or null".into()),
    }
}

fn check_text(t: &str) -> Result<(), String> {
    if t.len() > MAX_TEXT {
        Err("the text is too long".into())
    } else {
        Ok(())
    }
}

fn picture(file: &str) -> Result<oxi_doc::ImageData, String> {
    let path = std::path::Path::new(file);
    if !path.is_absolute() {
        return Err("\"file\" has to be an absolute path".into());
    }
    let meta = std::fs::metadata(path).map_err(|e| format!("{file}: {e}"))?;
    if !meta.is_file() || meta.len() > MAX_PICTURE_BYTES {
        return Err(format!("{file} is not a file of a reasonable size"));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{file}: {e}"))?;
    oxi_interop::decode_image(&bytes).map_err(|e| e.to_string())
}

/// Change what `f` says about fill, stroke and see-through; leave the rest.
fn set_style(style: &mut Style, f: &mut Fields) -> Result<(), String> {
    if let Some(v) = f.take("fill") {
        style.fill = match v {
            Value::Null => None,
            v => Some(values::paint(v)?),
        };
    }
    if let Some(v) = f.take("stroke") {
        style.stroke = match v {
            Value::Null => None,
            v => Some(stroke(style.stroke.take(), v)?),
        };
    }
    let opacity = f.number("opacity")?;
    let gradient = f.take("transparency");
    if opacity.is_some() && gradient.is_some() {
        return Err("give \"opacity\" or \"transparency\", not both".into());
    }
    if let Some(o) = opacity {
        if !(0.0..=1.0).contains(&o) {
            return Err("\"opacity\" is 0 to 1".into());
        }
        style.transparency = if o == 1.0 {
            Transparency::None
        } else {
            Transparency::Flat { value: 1.0 - o }
        };
    }
    if let Some(v) = gradient {
        style.transparency = match v {
            Value::Null => Transparency::None,
            v => transparency(v)?,
        };
    }
    if let Some(v) = f.take("shadow") {
        style.shadow = match v {
            Value::Null => None,
            v => Some(shadow(style.shadow.take(), v)?),
        };
    }
    Ok(())
}

/// A shadow with the fields of `v` set over `old` (or over a soft default one).
fn shadow(old: Option<Shadow>, v: Value) -> Result<Shadow, String> {
    let mut s = old.unwrap_or_else(Shadow::soft);
    let mut f = Fields::new(v, "the shadow")?;
    if let Some(c) = f.take("color") {
        let [r, g, b, _] = values::color(&c)?;
        s.color = [r, g, b, s.color[3]];
    }
    if let Some(o) = f.number("opacity")? {
        if !(0.0..=1.0).contains(&o) {
            return Err("a shadow's \"opacity\" is 0 to 1".into());
        }
        s.color[3] = (o * 255.0).round() as u8;
    }
    s.dx = f.number("x")?.unwrap_or(s.dx);
    s.dy = f.number("y")?.unwrap_or(s.dy);
    if let Some(b) = f.number("blur")? {
        if b < 0.0 {
            return Err("a shadow's \"blur\" is 0 or more".into());
        }
        s.blur = b;
    }
    f.finish()?;
    Ok(s)
}

fn transparency(v: Value) -> Result<Transparency, String> {
    let mut f = Fields::new(v, "the transparency")?;
    let kind = f.string("type")?.unwrap_or_default();
    let start = f.number("start")?.unwrap_or(0.0);
    let end = f.number("end")?.unwrap_or(1.0);
    let t = match kind.as_str() {
        "linear" => Transparency::Linear {
            start,
            end,
            angle: f.number("angle")?.unwrap_or(0.0),
        },
        "radial" => Transparency::Radial { start, end },
        _ => return Err("a transparency's \"type\" is \"linear\" or \"radial\"".into()),
    };
    f.finish()?;
    Ok(t.sanitized())
}

/// A stroke with the fields of `v` set over `old` (or over a thin black line).
fn stroke(old: Option<Stroke>, v: Value) -> Result<Stroke, String> {
    let mut s = old.unwrap_or_else(|| Stroke::solid([0, 0, 0, 255], 1.0));
    let mut f = Fields::new(v, "the stroke")?;
    if let Some(c) = f.take("color") {
        s.paint = values::paint(c)?;
    }
    s.width = f.size("width")?.unwrap_or(s.width);
    if let Some(j) = f.string("join")? {
        s.join = match j.as_str() {
            "miter" => Join::Miter,
            "round" => Join::Round,
            "bevel" => Join::Bevel,
            _ => return Err("\"join\" is miter, round or bevel".into()),
        };
    }
    if let Some(c) = f.string("cap")? {
        s.cap = match c.as_str() {
            "butt" => Cap::Butt,
            "round" => Cap::Round,
            "square" => Cap::Square,
            _ => return Err("\"cap\" is butt, round or square".into()),
        };
    }
    if let Some(d) = f.take("dash") {
        s.dash = match d {
            Value::Null => None,
            d => {
                let pattern: Option<Vec<f64>> = d
                    .as_array()
                    .filter(|a| a.len() <= 64)
                    .and_then(|a| a.iter().map(Value::as_f64).collect());
                match pattern {
                    Some(p) if p.iter().all(|x| *x >= 0.0) && p.iter().sum::<f64>() > 0.0 => {
                        Some(Dash {
                            pattern: p,
                            offset: 0.0,
                        })
                    }
                    _ => return Err("\"dash\" is lengths, such as [6, 3], or null".into()),
                }
            }
        };
    }
    f.finish()?;
    Ok(s)
}

fn weight(f: &mut Fields) -> Result<Option<f32>, String> {
    match f.number("weight")? {
        Some(w) if !(1.0..=1000.0).contains(&w) => Err("\"weight\" is 1 to 1000".into()),
        w => Ok(w.map(|w| w as f32)),
    }
}

fn set_font(style: &mut TextStyle, v: Value) -> Result<(), String> {
    let mut f = Fields::new(v, "the font")?;
    if let Some(x) = f.string("family")? {
        style.family = x;
    }
    style.size = f.size("size")?.unwrap_or(style.size);
    style.weight = weight(&mut f)?.unwrap_or(style.weight);
    style.italic = f.boolean("italic")?.unwrap_or(style.italic);
    if let Some(a) = f.string("align")? {
        style.align = match a.as_str() {
            "start" => Align::Start,
            "center" => Align::Center,
            "end" => Align::End,
            "justify" => Align::Justify,
            _ => return Err("\"align\" is start, center, end or justify".into()),
        };
    }
    style.line_height = f.size("line_height")?.unwrap_or(style.line_height);
    style.letter_spacing = f.number("letter_spacing")?.unwrap_or(style.letter_spacing);
    style.underline = f.boolean("underline")?.unwrap_or(style.underline);
    style.strike = f.boolean("strike")?.unwrap_or(style.strike);
    f.finish()
}

/// Runs given by character positions or by the words they cover.
fn runs(text: &str, list: Vec<Value>) -> Result<Vec<Run>, String> {
    if list.len() > oxi_text::runs::MAX_RUNS {
        return Err("too many runs".into());
    }
    // Byte offset of every character, and of the end.
    let at: Vec<usize> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain([text.len()])
        .collect();
    let mut out: Vec<Run> = Vec::new();
    for v in list {
        let mut f = Fields::new(v, "a run")?;
        let spans: Vec<(usize, usize)> = match f.string("match")? {
            Some(m) if !m.is_empty() => {
                let found: Vec<_> = text
                    .match_indices(&m)
                    .map(|(i, m)| (i, i + m.len()))
                    .collect();
                if found.is_empty() {
                    return Err(format!("the text has no \"{m}\""));
                }
                found
            }
            _ => {
                let bad = "a run needs \"match\", or \"start\" and \"end\" in characters";
                let mut end = |key| -> Result<usize, String> {
                    f.number(key)?
                        .filter(|x| *x >= 0.0 && x.fract() == 0.0)
                        .and_then(|x| at.get(x as usize).copied())
                        .ok_or_else(|| bad.to_string())
                };
                let span = (end("start")?, end("end")?);
                if span.0 >= span.1 {
                    return Err(bad.into());
                }
                vec![span]
            }
        };
        let style = RunStyle {
            family: f.string("family")?,
            size: f.size("size")?,
            weight: weight(&mut f)?,
            italic: f.boolean("italic")?,
            letter_spacing: f.number("letter_spacing")?,
            underline: f.boolean("underline")?,
            strike: f.boolean("strike")?,
            color: f.take("color").map(|c| values::color(&c)).transpose()?,
            baseline: match f.string("baseline")?.as_deref() {
                None => None,
                Some("normal") => Some(Baseline::Normal),
                Some("super") => Some(Baseline::Super),
                Some("sub") => Some(Baseline::Sub),
                Some(_) => return Err("\"baseline\" is normal, super or sub".into()),
            },
        };
        f.finish()?;
        for (start, end) in spans {
            if out.iter().any(|r| start < r.end && r.start < end) {
                return Err("runs cannot overlap; put all of a stretch's formatting in one".into());
            }
            out.push(Run {
                start,
                end,
                style: style.clone(),
            });
        }
    }
    out.sort_by_key(|r| r.start);
    Ok(out)
}
