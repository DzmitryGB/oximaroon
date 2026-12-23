//! Lets a program (typically an AI agent) read and edit the document open in Oximaroon.
//!
//! The app listens on a user-only Unix socket ([`server`]); `oximaroon ctl` talks to it
//! ([`client`]). Each request is one JSON object answered by one JSON object; [`handle`] does the
//! work against an [`Editor`] and knows nothing about Qt. The protocol is described for its users
//! in `docs/agent-api.md`.

mod apply;
pub mod client;
mod describe;
mod fields;
pub mod server;
mod values;

#[cfg(test)]
mod tests;

use oxi_doc::kurbo::Rect;
use oxi_doc::{Editor, ObjId};
use oxi_interop::{export_png, pixel_size, Background, PngOptions};
use serde_json::{json, Value};

use fields::Fields;

/// The guide `oximaroon ctl help` prints.
pub const GUIDE: &str = include_str!("../../../docs/agent-api.md");

/// The longest side of a rendered picture, in pixels.
const MAX_RENDER_SIDE: u32 = 4096;
/// The most objects one reply lists.
const MAX_LISTED: usize = 2000;

/// What the app knows that the document does not.
pub struct Context<'a> {
    /// The document being shown.
    pub editor: &'a mut Editor,
    /// Changes whenever what is shown does: an edit, another tab, another document. With the
    /// editor's own state it makes the `state` a change has to quote.
    pub revision: u64,
    pub selection: &'a [ObjId],
    /// Where new objects go when a request names no parent.
    pub active_layer: ObjId,
    /// Counting from 0.
    pub current_page: usize,
    /// The open documents as the app lists them.
    pub tabs: Value,
    /// Why the document cannot be changed right now, if it cannot.
    pub busy: Option<&'static str>,
}

impl Context<'_> {
    fn state(&self) -> String {
        format!("{}.{}", self.revision, self.editor.state_id())
    }
}

pub struct Reply {
    pub response: Value,
    /// Set when the document was changed, to the area to repaint (`Some(None)`: nothing visible
    /// moved, but the change still has to be shown, for instance a new name).
    pub changed: Option<Option<Rect>>,
}

/// Answer one request. Never changes the document unless the reply says so.
pub fn handle(ctx: &mut Context, request: &str) -> Reply {
    let mut changed = None;
    let response = match run(ctx, request, &mut changed) {
        Ok(mut v) => {
            v["ok"] = json!(true);
            v
        }
        Err(e) => error(&e, ctx.state()),
    };
    Reply { response, changed }
}

pub(crate) fn error(message: &str, state: String) -> Value {
    json!({"ok": false, "error": message, "state": state})
}

fn run(
    ctx: &mut Context,
    request: &str,
    changed: &mut Option<Option<Rect>>,
) -> Result<Value, String> {
    let request: Value =
        serde_json::from_str(request).map_err(|e| format!("the request is not JSON: {e}"))?;
    let mut f = Fields::new(request, "the request")?;
    let cmd = f.string("cmd")?.ok_or("the request has no \"cmd\"")?;
    match cmd.as_str() {
        "status" => {
            f.finish()?;
            Ok(describe::status(ctx))
        }
        "tree" => {
            let id = f.id("id")?;
            f.finish()?;
            let mut out = describe::tree(&ctx.editor.doc, id, MAX_LISTED)?;
            out["state"] = json!(ctx.state());
            Ok(out)
        }
        "get" => {
            let ids = f.ids("ids")?.ok_or("\"get\" needs \"ids\"")?;
            f.finish()?;
            let mut out = describe::list(&ctx.editor.doc, &ids, MAX_LISTED)?;
            out["state"] = json!(ctx.state());
            Ok(out)
        }
        "selection" => {
            f.finish()?;
            let mut out = describe::list(&ctx.editor.doc, ctx.selection, MAX_LISTED)?;
            out["state"] = json!(ctx.state());
            Ok(out)
        }
        "apply" => {
            let state = f.string("state")?.ok_or(
                "\"apply\" needs \"state\": the value from the last reply you based the change on",
            )?;
            let ops = f.array("ops")?.ok_or("\"apply\" needs \"ops\"")?;
            f.finish()?;
            if let Some(why) = ctx.busy {
                return Err(format!("the document cannot be changed now: {why}"));
            }
            if state != ctx.state() {
                return Err("the document has changed since that state; read it again".into());
            }
            let (done, dirty) = apply::apply(ctx.editor, ctx.active_layer, ops)?;
            if done.edited {
                *changed = Some(dirty);
                // The app bumps its revision when it shows the change.
                ctx.revision += 1;
            }
            let mut out = describe::list(&ctx.editor.doc, &done.touched, MAX_LISTED)?;
            out["created"] = Value::Object(done.refs);
            out["state"] = json!(ctx.state());
            Ok(out)
        }
        "render" => render(ctx, f),
        other => Err(format!(
            "unknown command \"{other}\" (status, tree, get, selection, apply, render)"
        )),
    }
}

fn render(ctx: &mut Context, mut f: Fields) -> Result<Value, String> {
    let ids = f.ids("ids")?;
    let page = f.number("page")?;
    let dpi = f.number("dpi")?.unwrap_or(96.0);
    let background = match f.string("background")?.as_deref() {
        None | Some("white") => Background::White,
        Some("transparent") => Background::Transparent,
        Some(_) => return Err("\"background\" is \"white\" or \"transparent\"".into()),
    };
    f.finish()?;
    let doc = &ctx.editor.doc;
    let area = match (ids, page) {
        (Some(_), Some(_)) => return Err("give \"ids\" or \"page\", not both".into()),
        (Some(ids), None) => ids
            .iter()
            .map(|id| {
                doc.subtree_bounds(*id)
                    .ok_or(format!("{} has nothing to show", id.0))
            })
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .reduce(|a, b| a.union(b))
            .ok_or("\"ids\" is empty")?
            .expand(),
        (None, page) => {
            let count = doc.page().count.max(1) as usize;
            let i = match page {
                Some(p) if p.fract() == 0.0 && p >= 1.0 && p <= count as f64 => p as usize - 1,
                Some(_) => return Err(format!("\"page\" is 1 to {count}")),
                None => ctx.current_page.min(count - 1),
            };
            doc.page().rect_of(i)
        }
    };
    let (w, h) = pixel_size(area, dpi).map_err(|e| e.to_string())?;
    if w > MAX_RENDER_SIDE || h > MAX_RENDER_SIDE {
        return Err(format!(
            "a {w} x {h} picture is over the {MAX_RENDER_SIDE} pixel limit; lower \"dpi\""
        ));
    }
    let mut png = Vec::new();
    let options = PngOptions {
        dpi,
        background,
        area: Some(area),
    };
    export_png(doc, &options, &mut png).map_err(|e| e.to_string())?;
    Ok(json!({
        "state": ctx.state(),
        "width": w,
        "height": h,
        "area": describe::rect(area),
        "png": oxi_doc::base64::encode(&png),
    }))
}
