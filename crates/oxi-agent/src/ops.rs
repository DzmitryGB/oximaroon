//! The operations that reshape and rearrange what is there: the editor's own commands.

use oxi_doc::kurbo::{Affine, Point, Vec2};
use oxi_doc::nodes::{NodePath, NodeRef, Side};
use oxi_doc::{
    Align, AlignTo, Arrange, BoolOp, Clip, Command, Distribute, Editor, Guide, Kind, ObjId, Page,
    Unit, MAX_GUIDES,
};
use serde_json::Value;

use crate::apply::{any_locked_below, check_unlocked, doc_error, inverse, resolve, Done};
use crate::fields::Fields;

const MAX_PAGES: u32 = 2000;

/// The objects an operation names, none of them locked or holding anything locked.
fn targets(ed: &Editor, f: &mut Fields, done: &Done) -> Result<Vec<ObjId>, String> {
    let ids = f.array("ids")?.ok_or("this operation needs \"ids\"")?;
    let ids = ids
        .iter()
        .map(|v| resolve(v, done, &ed.doc))
        .collect::<Result<Vec<_>, _>>()?;
    if ids.is_empty() {
        return Err("\"ids\" is empty".into());
    }
    for id in &ids {
        check_unlocked(&ed.doc, *id)?;
        if any_locked_below(&ed.doc, *id) {
            return Err(format!("something inside {} is locked", id.0));
        }
    }
    Ok(ids)
}

/// Run one of this module's operations; `None` if `name` is not one of them.
pub(crate) fn one(
    ed: &mut Editor,
    name: &str,
    mut f: Fields,
    done: &mut Done,
) -> Option<Result<(), String>> {
    let run: fn(&mut Editor, Fields, &mut Done) -> Result<(), String> = match name {
        "ungroup" => ungroup,
        "boolean" => boolean,
        "to_path" | "reverse" | "join" => {
            return Some((|| {
                let ids = targets(ed, &mut f, done)?;
                let reference = f.string("ref")?;
                f.finish()?;
                let new = match name {
                    "to_path" => ed.objects_to_paths_ex(&ids).map(|(new, _)| new),
                    "reverse" => ed.reverse_paths(&ids).map(|_| ids.clone()),
                    _ => ed.join_paths(&ids).map(|(id, _)| vec![id]),
                }
                .map_err(doc_error)?;
                remember(done, reference, &new);
                Ok(())
            })());
        }
        "align" => align,
        "distribute" => distribute,
        "arrange" => arrange,
        "duplicate" => duplicate,
        "nodes" => nodes,
        "page" => page,
        "guides" => guides,
        _ => return None,
    };
    Some(run(ed, f, done))
}

fn remember(done: &mut Done, reference: Option<String>, new: &[ObjId]) {
    if let (Some(r), Some(id)) = (reference, new.first()) {
        done.refs.insert(r, id.0.into());
    }
    done.touched.extend_from_slice(new);
}

fn ungroup(ed: &mut Editor, mut f: Fields, done: &mut Done) -> Result<(), String> {
    let ids = targets(ed, &mut f, done)?;
    let all = f.boolean("all")?.unwrap_or(false);
    f.finish()?;
    let (members, _) = if all {
        ed.ungroup_all(&ids)
    } else {
        ed.ungroup(&ids)
    }
    .map_err(|_| "nothing there can be ungrouped (groups with a clip cannot be)")?;
    done.touched.extend(members);
    Ok(())
}

fn boolean(ed: &mut Editor, mut f: Fields, done: &mut Done) -> Result<(), String> {
    let ids = targets(ed, &mut f, done)?;
    let how = match f.string("how")?.as_deref() {
        Some("union") => BoolOp::Union,
        Some("subtract") => BoolOp::Subtract,
        Some("intersect") => BoolOp::Intersect,
        Some("exclude") => BoolOp::Exclude,
        _ => return Err("\"how\" is union, subtract, intersect or exclude".into()),
    };
    let reference = f.string("ref")?;
    f.finish()?;
    let (id, _) = ed.boolean_op(&ids, how).map_err(doc_error)?;
    remember(done, reference, &[id]);
    Ok(())
}

/// Nothing to move is not a failure.
fn moved(result: Result<Option<oxi_doc::kurbo::Rect>, oxi_doc::DocError>) -> Result<(), String> {
    match result {
        Ok(_) | Err(oxi_doc::DocError::NothingToDo) => Ok(()),
        Err(e) => Err(doc_error(e)),
    }
}

fn align(ed: &mut Editor, mut f: Fields, done: &mut Done) -> Result<(), String> {
    let ids = targets(ed, &mut f, done)?;
    let how = match f.string("how")?.as_deref() {
        Some("left") => Align::Left,
        Some("center") => Align::CenterH,
        Some("right") => Align::Right,
        Some("top") => Align::Top,
        Some("middle") => Align::CenterV,
        Some("bottom") => Align::Bottom,
        _ => return Err("\"how\" is left, center, right, top, middle or bottom".into()),
    };
    let to = match f.string("to")?.as_deref() {
        None | Some("selection") => AlignTo::Selection,
        Some("page") => AlignTo::Page,
        _ => return Err("\"to\" is selection or page".into()),
    };
    f.finish()?;
    moved(ed.align(&ids, how, to))?;
    done.touched.extend(ids);
    Ok(())
}

fn distribute(ed: &mut Editor, mut f: Fields, done: &mut Done) -> Result<(), String> {
    let ids = targets(ed, &mut f, done)?;
    let how = match f.string("how")?.as_deref() {
        Some("centers_x") => Distribute::CentersH,
        Some("centers_y") => Distribute::CentersV,
        Some("gaps_x") => Distribute::GapsH,
        Some("gaps_y") => Distribute::GapsV,
        _ => return Err("\"how\" is centers_x, centers_y, gaps_x or gaps_y".into()),
    };
    f.finish()?;
    if ids.len() < 3 {
        return Err("distributing needs three or more objects".into());
    }
    moved(ed.distribute(&ids, how))?;
    done.touched.extend(ids);
    Ok(())
}

fn arrange(ed: &mut Editor, mut f: Fields, done: &mut Done) -> Result<(), String> {
    let ids = targets(ed, &mut f, done)?;
    let how = match f.string("how")?.as_deref() {
        Some("front") => Arrange::ToFront,
        Some("forward") => Arrange::Forward,
        Some("backward") => Arrange::Backward,
        Some("back") => Arrange::ToBack,
        _ => return Err("\"how\" is front, forward, backward or back".into()),
    };
    f.finish()?;
    moved(ed.arrange(&ids, how))?;
    done.touched.extend(ids);
    Ok(())
}

fn point(v: Value, name: &str) -> Result<Point, String> {
    match v.as_array().map(Vec::as_slice) {
        Some([x, y]) => x
            .as_f64()
            .zip(y.as_f64())
            .filter(|(x, y)| x.abs() <= 1e7 && y.abs() <= 1e7)
            .map(|(x, y)| Point::new(x, y)),
        _ => None,
    }
    .ok_or_else(|| format!("\"{name}\" is [x, y]"))
}

/// Copies of objects, each in the same layer or group as its original.
fn duplicate(ed: &mut Editor, mut f: Fields, done: &mut Done) -> Result<(), String> {
    let ids = f.array("ids")?.ok_or("this operation needs \"ids\"")?;
    let ids = ids
        .iter()
        .map(|v| resolve(v, done, &ed.doc))
        .collect::<Result<Vec<_>, _>>()?;
    let offset = match f.take("move_by") {
        Some(v) => point(v, "move_by")?.to_vec2(),
        None => Vec2::new(10.0, 10.0),
    };
    let reference = f.string("ref")?;
    f.finish()?;
    let mut copies = Vec::new();
    for id in ids {
        let parent = ed
            .doc
            .node(id)
            .and_then(|n| n.parent)
            .ok_or("layers cannot be duplicated")?;
        check_unlocked(&ed.doc, parent)?;
        let clip = Clip::copy(&ed.doc, &[id]).ok_or("there is nothing to copy")?;
        let (new, _) = ed.paste_clip(&clip, parent, offset).map_err(doc_error)?;
        copies.extend(new);
    }
    remember(done, reference, &copies);
    Ok(())
}

/// Change single anchors of a path, as the node tool does.
fn nodes(ed: &mut Editor, mut f: Fields, done: &mut Done) -> Result<(), String> {
    let id = resolve(&f.take("id").unwrap_or_default(), done, &ed.doc)?;
    let what = f.string("do")?.unwrap_or_default();
    let node = f
        .take("node")
        .ok_or("\"nodes\" needs \"node\": [subpath, anchor]")?;
    let index = match node.as_array().map(Vec::as_slice) {
        Some([s, i]) => s.as_u64().zip(i.as_u64()),
        _ => None,
    }
    .ok_or("\"node\" is [subpath, anchor], both counted from 0")?;
    let at = NodeRef {
        sub: index.0 as usize,
        idx: index.1 as usize,
    };
    check_unlocked(&ed.doc, id)?;
    let Some(Kind::Path(local)) = ed.doc.node(id).map(|n| &n.kind) else {
        return Err(format!("{} is not a path (\"to_path\" makes one)", id.0));
    };
    let local = local.clone();
    let world = ed.doc.world_transform(id).unwrap_or(Affine::IDENTITY);
    let back = inverse(world)?;
    let mut path = NodePath::from_bezpath(&local).transformed(world);
    let anchor = *path
        .anchor(at)
        .ok_or_else(|| format!("{} has no anchor {node}", id.0))?;
    match what.as_str() {
        "move" => {
            let by = match (f.take("by"), f.take("to")) {
                (Some(by), None) => point(by, "by")?.to_vec2(),
                (None, Some(to)) => point(to, "to")? - anchor.pos,
                _ => return Err("\"move\" needs \"by\" or \"to\"".into()),
            };
            path.move_anchor(at, by);
        }
        "handle" => {
            let side = match f.string("side")?.as_deref() {
                Some("in") => Side::In,
                Some("out") => Side::Out,
                _ => return Err("\"side\" is in or out".into()),
            };
            let to = point(f.take("to").unwrap_or_default(), "to")?;
            let alone = f.boolean("alone")?.unwrap_or(false);
            path.set_handle(at, side, to, alone);
        }
        "smooth" => path.set_smooth(at, true),
        "corner" => path.set_smooth(at, false),
        "delete" => {
            if !path.delete_anchor(at) {
                return Err("the path would have too few anchors left".into());
            }
        }
        "insert" => {
            let t = f.number("t")?.unwrap_or(0.5);
            if !(t > 0.0 && t < 1.0) {
                return Err("\"t\" is between 0 and 1".into());
            }
            path.insert_at(at.sub, at.idx, t)
                .ok_or("no segment starts at that anchor")?;
        }
        "break" => {
            f.finish()?;
            let (new, _) = ed
                .break_path(id, at)
                .map_err(|_| "it cannot be cut there")?;
            done.touched.push(id);
            done.touched.extend(new);
            return Ok(());
        }
        _ => return Err("\"do\" is move, handle, smooth, corner, delete, insert or break".into()),
    }
    f.finish()?;
    ed.exec(Command::SetKind {
        id,
        kind: Kind::Path(path.transformed(back).to_bezpath()),
    })
    .map_err(doc_error)?;
    done.touched.push(id);
    Ok(())
}

fn page(ed: &mut Editor, mut f: Fields, _: &mut Done) -> Result<(), String> {
    let action = f.string("do")?.unwrap_or_default();
    let count = ed.doc.page().count;
    let number = |f: &mut Fields, key: &str, max: u32| -> Result<Option<usize>, String> {
        match f.number(key)? {
            Some(p) if p.fract() == 0.0 && p >= 1.0 && p <= f64::from(max) => {
                Ok(Some(p as usize - 1))
            }
            Some(_) => Err(format!("\"{key}\" is 1 to {max}")),
            None => Ok(None),
        }
    };
    match action.as_str() {
        "size" => {
            let old = ed.doc.page();
            let unit = match f.string("unit")?.as_deref() {
                None => Unit::Px,
                Some("px") => Unit::Px,
                Some("mm") => Unit::Mm,
                Some("in") => Unit::In,
                Some("pt") => Unit::Pt,
                _ => return Err("\"unit\" is px, mm, in or pt".into()),
            };
            let k = unit.px_per_unit();
            let width = f.size("width")?.map_or(old.width, |w| w * k);
            let height = f.size("height")?.map_or(old.height, |h| h * k);
            f.finish()?;
            if !(1.0..=1e6).contains(&width) || !(1.0..=1e6).contains(&height) {
                return Err("that page size is out of range".into());
            }
            ed.set_page_size(Page {
                width,
                height,
                unit,
                count: old.count,
            })
            .map_err(doc_error)?;
        }
        "add" => {
            // "page" is the number the new page gets.
            let at = number(&mut f, "page", count + 1)?.unwrap_or(count as usize);
            f.finish()?;
            if count >= MAX_PAGES {
                return Err(format!("at most {MAX_PAGES} pages"));
            }
            ed.add_page(at).map_err(doc_error)?;
            let _ = oxi_interop::design_for_new_page(ed, at);
        }
        "duplicate" | "delete" | "move" => {
            let i = number(&mut f, "page", count)?.ok_or("which \"page\"?")?;
            let to = number(&mut f, "to", count)?;
            f.finish()?;
            match action.as_str() {
                "duplicate" => {
                    if count >= MAX_PAGES {
                        return Err(format!("at most {MAX_PAGES} pages"));
                    }
                    ed.duplicate_page(i).map_err(doc_error)?;
                    oxi_interop::copy_page_design(ed, i, i + 1);
                }
                "delete" => {
                    ed.delete_page(i)
                        .map_err(|_| "the only page cannot be deleted")?;
                }
                _ => {
                    ed.move_page(i, to.ok_or("\"move\" needs \"to\"")?)
                        .map_err(doc_error)?;
                }
            }
        }
        _ => return Err("\"do\" is size, add, duplicate, delete or move".into()),
    }
    Ok(())
}

fn guides(ed: &mut Editor, mut f: Fields, _: &mut Done) -> Result<(), String> {
    let list = f
        .array("guides")?
        .ok_or("\"guides\" needs the whole list")?;
    f.finish()?;
    if list.len() > MAX_GUIDES {
        return Err(format!("at most {MAX_GUIDES} guides"));
    }
    let guides = list
        .into_iter()
        .map(|v| {
            let mut g = Fields::new(v, "a guide")?;
            let (x, y) = (g.number("x")?, g.number("y")?);
            g.finish()?;
            match (x, y) {
                (Some(pos), None) => Ok(Guide {
                    vertical: true,
                    pos,
                }),
                (None, Some(pos)) => Ok(Guide {
                    vertical: false,
                    pos,
                }),
                _ => Err("a guide is {\"x\": ...} or {\"y\": ...}".to_string()),
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    ed.exec(Command::SetGuides(guides)).map_err(doc_error)?;
    Ok(())
}
