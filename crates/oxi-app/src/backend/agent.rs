//! The app's end of `oximaroon ctl`: the socket thread hands each request to the UI thread,
//! where `oxi-agent` works on the document being shown, and waits for the reply.

use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use serde_json::{json, Value};

use super::{qobject, BackendRust};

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
    /// Why an edit from outside would get in the way of what is being done with the mouse or
    /// keyboard.
    fn busy_with(&self) -> Option<&'static str> {
        if self.text.is_some() {
            Some("a text is being edited")
        } else if !self.pen.is_empty() {
            Some("a path is being drawn")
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
    let (response, changed) = {
        let this = backend.as_mut().rust_mut().get_mut();
        let tabs = serde_json::from_str(&this.tabs_text()).unwrap_or(Value::Null);
        let busy = this.busy_with();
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
        };
        let reply = oxi_agent::handle(&mut context, request);
        (reply.response, reply.changed)
    };
    if let Some(dirty) = changed {
        let this = backend.as_mut().rust_mut().get_mut();
        this.after_edit(dirty.map(|d| d.inflate(4.0, 4.0)));
        backend.sync();
    }
    response
}
