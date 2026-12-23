use oxi_doc::{Editor, ObjId};
use serde_json::{json, Value};

use crate::{handle, Context};

struct App {
    editor: Editor,
    selection: Vec<ObjId>,
    revision: u64,
}

impl App {
    fn new() -> Self {
        Self {
            editor: Editor::new(),
            selection: vec![],
            revision: 0,
        }
    }

    fn ask(&mut self, request: Value) -> Value {
        let layer = self.editor.doc.roots()[0];
        let mut ctx = Context {
            editor: &mut self.editor,
            revision: self.revision,
            selection: &self.selection,
            active_layer: layer,
            current_page: 0,
            tabs: json!([]),
            busy: None,
        };
        let reply = handle(&mut ctx, &request.to_string());
        if reply.changed.is_some() {
            self.revision += 1;
        }
        self.editor.doc.check_invariants().unwrap();
        reply.response
    }

    /// Apply `ops` on the current state.
    fn apply(&mut self, ops: Value) -> Value {
        let state = self.ask(json!({"cmd": "status"}))["state"].clone();
        self.ask(json!({"cmd": "apply", "state": state, "ops": ops}))
    }

    fn ok(&mut self, ops: Value) -> Value {
        let r = self.apply(ops);
        assert_eq!(r["ok"], true, "{r}");
        r
    }

    fn refused(&mut self, ops: Value, why: &str) {
        let before = self.editor.doc.snapshot();
        let r = self.apply(ops);
        assert_eq!(r["ok"], false, "{r}");
        let error = r["error"].as_str().unwrap();
        assert!(error.contains(why), "{error}");
        assert_eq!(self.editor.doc.snapshot(), before, "a refused change");
    }

    fn get(&mut self, id: u64) -> Value {
        self.ask(json!({"cmd": "get", "ids": [id]}))["objects"][0].clone()
    }
}

fn add(object: Value) -> Value {
    json!({"op": "add", "object": object})
}

fn square(x: f64, y: f64) -> Value {
    add(
        json!({"type": "rect", "x": x, "y": y, "w": 10, "h": 10, "stroke": null, "fill": "#ff0000"}),
    )
}

fn first_id(reply: &Value) -> u64 {
    reply["objects"][0]["id"].as_u64().unwrap()
}

#[test]
fn a_batch_is_one_undo_step() {
    let mut app = App::new();
    let r = app.ok(json!([square(0.0, 0.0), square(20.0, 0.0)]));
    assert_eq!(r["objects"].as_array().unwrap().len(), 2);
    assert_eq!(r["objects"][1]["bounds"], json!([20.0, 0.0, 10.0, 10.0]));
    assert_eq!(app.editor.undo_depth(), 1);
    app.editor.undo().unwrap();
    assert_eq!(app.editor.doc.len(), 1);
}

#[test]
fn a_failing_operation_takes_the_others_back() {
    let mut app = App::new();
    app.ok(json!([square(0.0, 0.0)]));
    app.editor.undo().unwrap();
    app.refused(
        json!([square(0.0, 0.0), {"op": "delete", "id": 999}]),
        "operation 1: there is no object 999",
    );
    assert!(app.editor.can_redo(), "the history is untouched");
}

#[test]
fn an_old_state_is_refused() {
    let mut app = App::new();
    let old = app.ask(json!({"cmd": "status"}))["state"].clone();
    app.ok(json!([square(0.0, 0.0)]));
    let r = app.ask(json!({"cmd": "apply", "state": old, "ops": [square(0.0, 0.0)]}));
    assert_eq!(r["ok"], false);
    assert_eq!(app.editor.doc.len(), 2);
}

#[test]
fn unknown_fields_are_errors() {
    let mut app = App::new();
    app.refused(
        json!([add(
            json!({"type": "rect", "x": 0, "y": 0, "w": 1, "h": 1, "colour": "#000000"})
        )]),
        "unknown field \"colour\"",
    );
    let id = first_id(&app.ok(json!([square(0.0, 0.0)])));
    app.refused(
        json!([{"op": "update", "id": id, "rx": 4}]),
        "unknown field \"rx\"",
    );
}

#[test]
fn update_moves_and_restyles() {
    let mut app = App::new();
    let id = first_id(&app.ok(json!([square(5.0, 5.0)])));
    app.ok(
        json!([{"op": "update", "id": id, "x": 100, "w": 30, "opacity": 0.25,
        "stroke": {"width": 2, "color": "#00ff0080", "dash": [4, 2]}, "name": "box"}]),
    );
    let o = app.get(id);
    assert_eq!((o["x"].clone(), o["y"].clone()), (json!(100.0), json!(5.0)));
    assert_eq!(o["w"], 30.0);
    assert_eq!(o["opacity"], 0.25);
    assert_eq!(o["stroke"]["color"], "#00ff0080");
    assert_eq!(o["name"], "box");
    app.ok(json!([{"op": "update", "id": id, "move_by": [1, 2], "rotate_by": 90}]));
    let o = app.get(id);
    assert!(o["transform"].is_array(), "{o}");
}

#[test]
fn paths_are_in_page_coordinates_inside_a_moved_group() {
    let mut app = App::new();
    let r = app.ok(json!([
        {"op": "add", "ref": "g", "object": {"type": "group", "children": [
            {"type": "path", "d": "M10 10 L20 10 L20 20 Z"},
            {"type": "rect", "x": 0, "y": 0, "w": 1, "h": 1},
        ]}},
    ]));
    let group = r["created"]["g"].as_u64().unwrap();
    let path = r["objects"][0]["children"][0].as_u64().unwrap();
    app.ok(json!([{"op": "update", "id": group, "move_by": [100, 0]}]));
    assert_eq!(app.get(path)["d"], "M110 10 L120 10 L120 20 Z");
    app.ok(json!([{"op": "update", "id": path, "d": "M0 0 L5 5"}]));
    assert_eq!(app.get(path)["d"], "M0 0 L5 5");
    // Adding into the moved group still uses page coordinates.
    let r = app.ok(json!([{"op": "add", "parent": group, "object":
        {"type": "ellipse", "x": 7, "y": 8, "rx": 2, "ry": 2}}]));
    assert_eq!(
        (r["objects"][0]["x"].clone(), r["objects"][0]["y"].clone()),
        (json!(7.0), json!(8.0))
    );
}

#[test]
fn text_runs_count_characters() {
    let mut app = App::new();
    let r = app.ok(json!([add(
        json!({"type": "text", "x": 0, "y": 0, "text": "é = mc2",
        "runs": [{"match": "mc", "weight": 700}, {"start": 6, "end": 7, "baseline": "super"}]})
    )]));
    let o = &r["objects"][0];
    assert_eq!(
        o["runs"],
        json!([
            {"start": 4, "end": 6, "weight": 700.0},
            {"start": 6, "end": 7, "baseline": "super"},
        ])
    );
    assert!(
        o["bounds"][2].as_f64().unwrap() > 0.0,
        "the size is reported"
    );
    app.refused(
        json!([add(json!({"type": "text", "x": 0, "y": 0, "text": "é",
            "runs": [{"start": 0, "end": 2}]}))]),
        "in characters",
    );
}

#[test]
fn move_and_group() {
    let mut app = App::new();
    let r = app.ok(json!([
        {"op": "add", "ref": "a", "object": {"type": "rect", "x": 0, "y": 0, "w": 1, "h": 1}},
        {"op": "add", "ref": "b", "object": {"type": "rect", "x": 2, "y": 0, "w": 1, "h": 1}},
        {"op": "move", "id": "$b", "index": 0},
        {"op": "group", "ref": "g", "ids": ["$a", "$b"], "name": "pair"},
        {"op": "move", "id": "$a"},
    ]));
    let g = r["created"]["g"].as_u64().unwrap();
    let (a, b) = (r["created"]["a"].clone(), r["created"]["b"].clone());
    assert_eq!(app.get(g)["children"], json!([b, a]));
}

#[test]
fn locked_objects_are_left_alone() {
    let mut app = App::new();
    let id = first_id(&app.ok(json!([square(0.0, 0.0)])));
    app.ok(json!([{"op": "update", "id": id, "locked": true}]));
    app.refused(json!([{"op": "update", "id": id, "x": 1}]), "is locked");
    app.refused(json!([{"op": "delete", "id": id}]), "is locked");
    app.ok(json!([{"op": "update", "id": id, "locked": false, "x": 1}]));
}

#[test]
fn the_only_layer_stays() {
    let mut app = App::new();
    let layer = app.editor.doc.roots()[0].0;
    app.refused(json!([{"op": "delete", "id": layer}]), "only layer");
    app.ok(json!([{"op": "add", "object": {"type": "layer", "name": "Top"}}]));
    app.ok(json!([{"op": "delete", "id": layer}]));
}

#[test]
fn busy_documents_are_not_changed() {
    let mut editor = Editor::new();
    let layer = editor.doc.roots()[0];
    let mut ctx = Context {
        editor: &mut editor,
        revision: 0,
        selection: &[],
        active_layer: layer,
        current_page: 0,
        tabs: json!([]),
        busy: Some("text is being typed"),
    };
    let r = handle(&mut ctx, r#"{"cmd":"apply","state":"0.0","ops":[]}"#).response;
    assert!(
        r["error"].as_str().unwrap().contains("text is being typed"),
        "{r}"
    );
}

#[test]
fn render_gives_a_png() {
    let mut app = App::new();
    let id = first_id(&app.ok(json!([square(0.0, 0.0)])));
    let r = app.ask(json!({"cmd": "render", "ids": [id], "dpi": 192}));
    assert_eq!(
        (r["width"].clone(), r["height"].clone()),
        (json!(20), json!(20)),
        "{r}"
    );
    let png = oxi_doc::base64::decode(r["png"].as_str().unwrap()).unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    let r = app.ask(json!({"cmd": "render", "dpi": 4800}));
    assert_eq!(r["ok"], false);
}

#[test]
fn the_socket_answers() {
    let dir = std::env::temp_dir().join(format!("oxi-agent-test-{}", std::process::id()));
    let path = crate::server::serve(&dir, |line| format!("got {}", line.trim())).unwrap();
    use std::io::{Read, Write};
    let mut s = std::os::unix::net::UnixStream::connect(&path).unwrap();
    s.write_all(b"hello\n").unwrap();
    let mut reply = String::new();
    s.read_to_string(&mut reply).unwrap();
    assert_eq!(reply, "got hello\n");
    assert_eq!(crate::server::running(&dir).len(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}
