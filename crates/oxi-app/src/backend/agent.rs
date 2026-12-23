//! The app's end of `oximaroon ctl`: the socket thread hands each request to the UI thread,
//! where `oxi-agent` works on the document being shown, and waits for the reply.

use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::QString;
use oxi_agent::Action;
use oxi_doc::kurbo::{Point, Rect as KRect};
use serde_json::{json, Value};

use super::{level_scale, qobject, BackendRust};

/// How long a request waits for the UI thread before giving up.
const UI_WAIT: Duration = Duration::from_secs(10);

/// Start listening, once per program. Without a runtime directory there is nowhere to.
pub(super) fn start(backend: &qobject::Backend) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if std::env::var_os("OXIMAROON_NO_AGENT").is_some() || STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let Some(dir) = oxi_agent::server::socket_dir() else {
        return;
    };
    let qt: CxxQtThread<qobject::Backend> = backend.qt_thread();
    if let Err(e) = oxi_agent::server::serve(&dir, move |line| ask_ui(&qt, line)) {
        eprintln!("oximaroon: no agent socket: {e}");
    }
}

fn ask_ui(qt: &CxxQtThread<qobject::Backend>, request: String) -> String {
    let refused = |why: &str| json!({"ok": false, "error": why}).to_string();
    let (send, receive) = mpsc::channel();
    // Set by whichever comes first, the UI starting on the request or this thread giving up on
    // it, so that a request reported as not done is never done later.
    let claimed = Arc::new(AtomicBool::new(false));
    let theirs = claimed.clone();
    let queued = qt.queue(move |backend| {
        if !theirs.swap(true, Ordering::SeqCst) {
            let _ = send.send(answer(backend, &request).to_string());
        }
    });
    if queued.is_err() {
        return refused("Oximaroon is closing");
    }
    match receive.recv_timeout(UI_WAIT) {
        Ok(reply) => reply,
        Err(_) if !claimed.swap(true, Ordering::SeqCst) => {
            refused("Oximaroon is busy; nothing was done")
        }
        Err(_) => receive
            .recv()
            .unwrap_or_else(|_| refused("the request failed")),
    }
}

impl BackendRust {
    /// The zoom and the visible part of the pasteboard, for "status".
    fn view_value(&self) -> Value {
        let r = self.visible_world_rect();
        json!({
            "zoom": f64::from(level_scale(self.view.zoom_index)),
            "visible": [r.x0.round(), r.y0.round(), r.width().round(), r.height().round()],
        })
    }

    /// Why an edit from outside would get in the way of what is being done with the mouse or
    /// keyboard.
    fn busy_with(&self) -> Option<&'static str> {
        if self.text.is_some() {
            None
        } else if self.move_active
            || self.live.is_some()
            || self.grad_drag.is_some()
            || self.guide_drag.is_some()
            || self.node_grab.is_some()
            || self.pen_dragging.is_some()
        {
            Some("something is being dragged")
        } else {
            None
        }
    }
}

fn answer(mut backend: Pin<&mut qobject::Backend>, request: &str) -> Value {
    let reply = {
        let this = backend.as_mut().rust_mut().get_mut();
        let tabs = serde_json::from_str(&this.tabs_text()).unwrap_or(Value::Null);
        let busy = this.busy_with();
        let typing = this.text.as_ref().map(|t| t.object());
        let file = String::from(&this.file_path);
        let view = this.view_value();
        let layer = this.editor.as_ref().and_then(|e| {
            let shown = |id| e.doc.node(id).is_some();
            this.active_layer
                .filter(|id| shown(*id))
                .or_else(|| e.doc.roots().last().copied())
        });
        let (Some(editor), Some(active_layer)) = (this.editor.as_mut(), layer) else {
            return json!({"ok": false, "error": "no document is open"});
        };
        let mut context = oxi_agent::Context {
            editor,
            revision: this.edits as u64,
            selection: this.selection.ids(),
            active_layer,
            current_page: this.current_page,
            tabs,
            busy,
            typing,
            file: &file,
            view,
        };
        oxi_agent::handle(&mut context, request)
    };
    let mut response = reply.response;
    if let Some(dirty) = reply.changed {
        let this = backend.as_mut().rust_mut().get_mut();
        // Pages may have gone.
        if let Some(count) = this.editor.as_ref().map(|e| e.doc.page().count as usize) {
            this.current_page = this.current_page.min(count.max(1) - 1);
        }
        this.after_edit(dirty.map(|d| d.inflate(4.0, 4.0)));
        backend.as_mut().sync();
    }
    if let Some(action) = reply.action {
        match perform(backend.as_mut(), action) {
            Ok(extra) => {
                let this = backend.as_mut().rust_mut().get_mut();
                let state = format!(
                    "{}.{}",
                    this.edits as u64,
                    this.editor.as_ref().map_or(0, |e| e.state_id())
                );
                response["state"] = json!(state);
                if let (Value::Object(to), Value::Object(from)) = (&mut response, extra) {
                    to.extend(from);
                }
            }
            Err(e) => response = json!({"ok": false, "error": e}),
        }
    }
    response
}

/// An app method that returns an error message, or nothing.
fn done(error: QString) -> Result<(), String> {
    let error = String::from(&error);
    if error.is_empty() {
        Ok(())
    } else {
        Err(error)
    }
}

/// Carry out what only the app can, the same way its own menus do. Returns what to add to the
/// reply.
fn perform(mut backend: Pin<&mut qobject::Backend>, action: Action) -> Result<Value, String> {
    let canvas = backend.canvas;
    let show = |r: KRect| {
        if !canvas.is_null() {
            unsafe { qobject::oxi_canvas_zoom_to_rect(canvas, r.x0, r.y0, r.x1, r.y1) };
        }
    };
    let text = |s: &str| QString::from(s);
    let mut extra = json!({});
    let imported = matches!(
        action,
        Action::ImportSvg(_) | Action::ImportPdf { .. } | Action::ImportPptx { .. }
    );
    match action {
        Action::Undo(steps) => {
            for _ in 0..steps {
                backend.as_mut().undo();
            }
        }
        Action::Redo(steps) => {
            for _ in 0..steps {
                backend.as_mut().redo();
            }
        }
        Action::Select(ids) => {
            let this = backend.as_mut().rust_mut().get_mut();
            this.node_obj = None;
            this.node_sel = None;
            this.selection.set(&ids);
            if let Some(ed) = this.editor.as_mut() {
                ed.seal();
            }
            backend.as_mut().sync();
        }
        Action::Show(rect) => show(rect),
        Action::Zoom { zoom, center } => {
            let this = backend.as_mut().rust_mut().get_mut();
            let at = center.map_or_else(|| this.view_centre(), |(x, y)| Point::new(x, y));
            let step = zoom.map_or(this.view.zoom_index, |z| (4.0 * z.log2()).round() as i32);
            if !canvas.is_null() {
                unsafe { qobject::oxi_canvas_center_on(canvas, at.x, at.y, step) };
            }
        }
        Action::GoToPage(page) => {
            backend.as_mut().go_to_page(page as i32);
            let rect = backend.editor.as_ref().map(|e| e.doc.page().rect_of(page));
            if let Some(rect) = rect {
                show(rect);
            }
        }
        Action::Save(path) => done(backend.as_mut().save_file(&text(&path)))?,
        Action::Open(path) => done(backend.as_mut().open_file(&text(&path)))?,
        Action::New => backend.as_mut().new_document(),
        Action::Switch(id) => {
            let index = backend.tabs.iter().position(|t| t.id == id);
            backend
                .as_mut()
                .switch_tab(index.ok_or("that tab is gone")? as i32);
        }
        Action::ImportSvg(path) => done(backend.as_mut().import_svg(&text(&path)))?,
        Action::ImportPdf {
            path,
            pages,
            text: keep_text,
        } => {
            let pages: Vec<String> = pages.iter().map(usize::to_string).collect();
            done(
                backend
                    .as_mut()
                    .import_pdf(&text(&path), &text(&pages.join(",")), keep_text),
            )?;
        }
        Action::ImportPptx { path, layout } => {
            done(
                backend
                    .as_mut()
                    .import_pptx_layout(&text(&path), layout as i32),
            )?;
            // It opens in a tab of its own, which has no view of its own yet.
            let rect = backend.editor.as_ref().map(|e| e.doc.page().rect_of(0));
            if let Some(rect) = rect {
                show(rect);
            }
        }
    }
    let notes = String::from(&backend.import_notes);
    let this = backend.as_mut().rust_mut().get_mut();
    extra["selection"] = json!(this.selection.ids().iter().map(|i| i.0).collect::<Vec<_>>());
    if imported && !notes.is_empty() {
        extra["import_notes"] = json!(notes);
    }
    Ok(extra)
}
