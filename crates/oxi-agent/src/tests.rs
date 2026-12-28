use oxi_doc::{Editor, ObjId};
use serde_json::{json, Value};

use crate::{handle, Action, Context};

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
            typing: None,
            file: "",
            view: json!(null),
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
fn a_shadow_is_set_changed_read_back_and_removed() {
    let mut app = App::new();
    let id = first_id(&app.ok(json!([square(5.0, 5.0)])));
    assert!(app.get(id).get("shadow").is_none(), "none to begin with");
    // Giving only some fields starts from the soft default.
    app.ok(json!([{"op": "update", "id": id, "shadow": {"blur": 12, "color": "#102030"}}]));
    let o = app.get(id);
    assert_eq!(o["shadow"]["blur"], 12.0, "{o}");
    assert_eq!(o["shadow"]["color"], "#102030");
    assert_eq!(o["shadow"]["x"], 4.0);
    assert_eq!(o["shadow"]["opacity"], 0.4);
    // Fields left out keep their value on the next update.
    app.ok(json!([{"op": "update", "id": id, "shadow": {"x": -6, "opacity": 1}}]));
    let o = app.get(id);
    assert_eq!(o["shadow"]["x"], -6.0);
    assert_eq!(o["shadow"]["opacity"], 1.0);
    assert_eq!(o["shadow"]["blur"], 12.0);
    assert_eq!(o["shadow"]["color"], "#102030");
    app.ok(json!([{"op": "update", "id": id, "shadow": null}]));
    assert!(app.get(id).get("shadow").is_none());
}

#[test]
fn a_bad_shadow_is_refused_and_a_new_shape_can_have_one() {
    let mut app = App::new();
    let id = first_id(&app.ok(json!([square(5.0, 5.0)])));
    app.refused(
        json!([{"op": "update", "id": id, "shadow": {"blur": -1}}]),
        "blur",
    );
    app.refused(
        json!([{"op": "update", "id": id, "shadow": {"opacity": 2}}]),
        "opacity",
    );
    app.refused(
        json!([{"op": "update", "id": id, "shadow": {"spread": 3}}]),
        "unknown field",
    );
    let r = app.ok(
        json!([{"op": "add", "object": {"type": "rect", "x": 0, "y": 0, "w": 10, "h": 10,
        "shadow": {"x": 2, "y": 3}}}]),
    );
    let o = app.get(first_id(&r));
    assert_eq!(
        (o["shadow"]["x"].clone(), o["shadow"]["y"].clone()),
        (json!(2.0), json!(3.0))
    );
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
        typing: None,
        file: "",
        view: json!(null),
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

/// Two overlapping squares; returns their ids.
fn pair(app: &mut App) -> (u64, u64) {
    let r = app.ok(json!([square(0.0, 0.0), square(5.0, 5.0)]));
    (
        r["objects"][0]["id"].as_u64().unwrap(),
        r["objects"][1]["id"].as_u64().unwrap(),
    )
}

#[test]
fn boolean_and_ungroup_are_part_of_one_step() {
    let mut app = App::new();
    let (a, b) = pair(&mut app);
    let r = app.ok(json!([
        {"op": "group", "ref": "g", "ids": [a, b]},
        {"op": "ungroup", "ids": ["$g"]},
        {"op": "boolean", "how": "union", "ids": [a, b], "ref": "u"},
        {"op": "update", "id": "$u", "name": "joined"},
    ]));
    let u = r["created"]["u"].as_u64().unwrap();
    assert_eq!(app.get(u)["type"], "path");
    assert_eq!(app.get(u)["bounds"], json!([0.0, 0.0, 15.0, 15.0]));
    app.editor.undo().unwrap();
    assert_eq!(app.editor.doc.len(), 3, "both squares are back");
}

#[test]
fn a_late_failure_takes_back_whole_editor_operations() {
    let mut app = App::new();
    let (a, b) = pair(&mut app);
    app.refused(
        json!([
            {"op": "boolean", "how": "union", "ids": [a, b]},
            {"op": "page", "do": "add"},
            {"op": "delete", "id": 999},
        ]),
        "no object 999",
    );
    assert_eq!(app.editor.undo_depth(), 1);
}

#[test]
fn nodes_can_be_moved_one_at_a_time() {
    let mut app = App::new();
    let id = first_id(&app.ok(json!([add(
        json!({"type": "path", "d": "M0 0 L10 0 L10 10"})
    )])));
    app.ok(json!([{"op": "nodes", "id": id, "do": "move", "node": [0, 1], "by": [5, 0]}]));
    assert_eq!(app.get(id)["d"], "M0 0 L15 0 L10 10");
    let r = app.ask(json!({"cmd": "get", "ids": [id], "nodes": true}));
    assert_eq!(
        r["objects"][0]["nodes"][0]["anchors"][1]["at"],
        json!([15.0, 0.0])
    );
    app.ok(json!([{"op": "nodes", "id": id, "do": "insert", "node": [0, 0]}]));
    assert_eq!(app.get(id)["d"], "M0 0 L7.5 0 L15 0 L10 10");
    app.ok(json!([{"op": "nodes", "id": id, "do": "break", "node": [0, 2]}]));
    assert_eq!(app.editor.doc.len(), 3);
}

#[test]
fn align_arrange_duplicate_guides_and_clip() {
    let mut app = App::new();
    let (a, b) = pair(&mut app);
    app.ok(json!([{"op": "align", "ids": [a, b], "how": "left"}]));
    assert_eq!(app.get(b)["x"], 0.0);
    app.ok(json!([{"op": "arrange", "ids": [a], "how": "front"}]));
    let layer = app.editor.doc.roots()[0].0;
    assert_eq!(app.get(layer)["children"], json!([b, a]));
    let r = app.ok(json!([{"op": "duplicate", "ids": [a], "move_by": [100, 0], "ref": "c"}]));
    assert_eq!(r["objects"][0]["x"], 100.0);
    app.ok(json!([{"op": "guides", "guides": [{"x": 10}, {"y": 20}]}]));
    assert_eq!(
        app.ask(json!({"cmd": "status"}))["guides"],
        json!([{"x": 10.0}, {"y": 20.0}])
    );
    app.ok(json!([{"op": "update", "id": layer, "clip": "M0 0 H5 V5 H0 Z"}]));
    assert_eq!(app.get(layer)["clipped"], true);
}

#[test]
fn pages_can_be_changed() {
    let mut app = App::new();
    app.ok(json!([square(0.0, 0.0)]));
    app.ok(json!([
        {"op": "page", "do": "size", "width": 100, "height": 50, "unit": "mm"},
        {"op": "page", "do": "duplicate", "page": 1},
    ]));
    let page = app.editor.doc.page();
    assert_eq!(page.count, 2);
    assert!((page.width - 377.953).abs() < 0.01);
    assert_eq!(app.editor.doc.len(), 3);
    app.ok(json!([{"op": "page", "do": "delete", "page": 1}]));
    assert_eq!(app.editor.doc.page().count, 1);
    app.refused(
        json!([{"op": "page", "do": "delete", "page": 1}]),
        "only page",
    );
}

#[test]
fn the_object_being_typed_into_is_left_alone() {
    let mut app = App::new();
    let (a, b) = pair(&mut app);
    let layer = app.editor.doc.roots()[0];
    let mut ask = |request: Value| {
        let mut ctx = Context {
            editor: &mut app.editor,
            revision: 0,
            selection: &[],
            active_layer: layer,
            current_page: 0,
            tabs: json!([]),
            busy: None,
            typing: Some(Some(ObjId(a))),
            file: "",
            view: json!(null),
        };
        handle(&mut ctx, &request.to_string())
    };
    let state = ask(json!({"cmd": "status"})).response["state"].clone();
    let r = ask(json!({"cmd": "apply", "state": state, "ops": [{"op": "delete", "id": a}]}));
    assert_eq!(r.response["ok"], false);
    let r = ask(json!({"cmd": "new"}));
    assert_eq!(r.response["ok"], false);
    assert!(r.action.is_none());
    let r = ask(json!({"cmd": "apply", "state": state, "ops": [{"op": "delete", "id": b}]}));
    assert_eq!(r.response["ok"], true, "{}", r.response);
}

#[test]
fn export_does_not_overwrite_unasked() {
    let mut app = App::new();
    app.ok(json!([square(0.0, 0.0)]));
    let dir = std::env::temp_dir().join(format!("oxi-agent-export-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, start) in [
        ("a.svg", "<?xml"),
        ("a.png", "\u{fffd}PNG"),
        ("a.pdf", "%PDF"),
        ("a.pptx", "PK"),
    ] {
        let path = dir.join(name);
        let r = app.ask(json!({"cmd": "export", "path": path}));
        assert_eq!(r["ok"], true, "{r}");
        let bytes = std::fs::read(&path).unwrap();
        assert!(String::from_utf8_lossy(&bytes).starts_with(start), "{name}");
        assert_eq!(app.ask(json!({"cmd": "export", "path": path}))["ok"], false);
        assert_eq!(
            app.ask(json!({"cmd": "export", "path": path, "overwrite": true}))["ok"],
            true
        );
    }
    let r = app.ask(json!({"cmd": "save", "path": dir.join("a.txt")}));
    assert_eq!(r["ok"], false);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn app_commands_are_checked_and_handed_on() {
    let mut app = App::new();
    let id = first_id(&app.ok(json!([square(0.0, 0.0)])));
    let layer = app.editor.doc.roots()[0];
    let mut ctx = Context {
        editor: &mut app.editor,
        revision: 1,
        selection: &[],
        active_layer: layer,
        current_page: 0,
        tabs: json!([{"id": 1}]),
        busy: None,
        typing: None,
        file: "",
        view: json!(null),
    };
    let state = ctx.state();
    let mut ask = |r: Value| handle(&mut ctx, &r.to_string());
    assert_eq!(
        ask(json!({"cmd": "select", "ids": [id]})).action,
        Some(Action::Select(vec![ObjId(id)]))
    );
    assert_eq!(
        ask(json!({"cmd": "undo", "state": state})).action,
        Some(Action::Undo(1))
    );
    assert!(ask(json!({"cmd": "undo", "state": "0.0"})).action.is_none());
    assert!(ask(json!({"cmd": "redo", "state": state})).action.is_none());
    assert!(ask(json!({"cmd": "switch", "tab": 9})).action.is_none());
    assert!(ask(json!({"cmd": "new", "extra": 1})).action.is_none());
    assert!(ask(json!({"cmd": "save"})).action.is_none(), "no file yet");
    assert_eq!(
        ask(json!({"cmd": "view", "zoom": 2})).action,
        Some(Action::Zoom {
            zoom: Some(2.0),
            center: None
        })
    );
}

#[test]
fn paths_are_converted_reversed_joined_and_spread() {
    let mut app = App::new();
    let (a, b) = pair(&mut app);
    let c = first_id(&app.ok(json!([square(40.0, 0.0)])));
    app.ok(json!([{"op": "distribute", "ids": [a, b, c], "how": "centers_x"}]));
    assert_eq!(app.get(b)["x"], 20.0);
    app.ok(json!([{"op": "to_path", "ids": [a]}]));
    let path = app.editor.doc.roots()[0].0;
    let first = app.get(path)["children"][0].as_u64().unwrap();
    assert_eq!(app.get(first)["type"], "path");

    let r = app.ok(json!([
        {"op": "add", "ref": "p", "object": {"type": "path", "d": "M0 50 L10 50"}},
        {"op": "add", "ref": "q", "object": {"type": "path", "d": "M10 50 L10 60"}},
        {"op": "reverse", "ids": ["$p"]},
    ]));
    let p = r["created"]["p"].as_u64().unwrap();
    assert_eq!(app.get(p)["d"], "M10 50 L0 50");
    let q = r["created"]["q"].clone();
    let r = app.ok(json!([{"op": "join", "ids": [p, q], "ref": "j"}]));
    // The same outline; joining may run it from either end.
    assert_eq!(r["objects"][0]["d"], "M10 60 L10 50 L0 50");
}

fn disc() -> Value {
    add(json!({"type": "ellipse", "x": 100, "y": 100, "rx": 40, "ry": 40}))
}

#[test]
fn a_text_put_on_a_shape_is_its_label() {
    let mut app = App::new();
    let shape = first_id(&app.ok(json!([disc()])));
    let r = app.ok(json!([add(
        json!({"type": "text", "on": shape, "text": "Hi", "font": {"size": 20}})
    )]));
    let label = first_id(&r);
    let t = app.get(label);
    assert_eq!(t["on"], json!(shape));
    assert_eq!(t["valign"], json!("middle"));
    assert_eq!(t["font"]["align"], json!("center"), "{t}");
    // The shape placed it: its box is inside the disc, around its centre.
    let b: Vec<f64> = t["bounds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    let (cx, cy) = (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
    assert!(
        (cx - 100.0).abs() < 1.0 && (cy - 100.0).abs() < 8.0,
        "{b:?}"
    );
    assert_eq!(app.editor.undo_depth(), 2);
    // Move the shape: the label follows without being named.
    app.ok(json!([{"op": "update", "id": shape, "move_by": [50, 0]}]));
    let moved = app.get(label)["bounds"][0].as_f64().unwrap();
    assert!((moved - b[0] - 50.0).abs() < 1e-6);
}

#[test]
fn a_label_can_run_along_the_outline_and_be_switched() {
    let mut app = App::new();
    let shape = first_id(&app.ok(json!([disc()])));
    let label = first_id(&app.ok(json!([add(
        json!({"type": "text", "on": shape, "along": {"start": 20, "dist": 6}, "text": "Round and round"})
    )])));
    let t = app.get(label);
    assert_eq!(
        t["along"],
        json!({"start": 20.0, "dist": 6.0, "reverse": false})
    );
    assert_eq!(t["font"]["align"], json!("start"));
    // Said again without `start`, only what is named changes.
    app.ok(json!([{"op": "update", "id": label, "along": {"reverse": true}}]));
    assert_eq!(
        app.get(label)["along"],
        json!({"start": 20.0, "dist": 6.0, "reverse": true})
    );
    // Back inside the shape, then along it again: a fresh start.
    app.ok(json!([{"op": "update", "id": label, "along": false, "valign": "top"}]));
    let t = app.get(label);
    assert_eq!(
        (t["valign"].clone(), t.get("along").cloned()),
        (json!("top"), None)
    );
    app.ok(json!([{"op": "update", "id": label, "along": true}]));
    assert_eq!(
        app.get(label)["along"],
        json!({"start": 0.0, "dist": 0.0, "reverse": false})
    );
    // One undo step each.
    let depth = app.editor.undo_depth();
    app.editor.undo().unwrap();
    assert_eq!(app.editor.undo_depth(), depth - 1);
    assert_eq!(app.get(label)["valign"], json!("top"));
}

#[test]
fn an_invisible_path_carries_text_that_keeps_its_curve() {
    let mut app = App::new();
    let path = first_id(&app.ok(json!([add(
        json!({"type": "path", "d": "M 0 0 C 50 -60 150 -60 200 0", "fill": null, "stroke": null})
    )])));
    let label = first_id(&app.ok(json!([add(
        json!({"type": "text", "on": path, "along": true, "text": "Over the hill"})
    )])));
    let curved = app.get(label)["bounds"].clone();
    assert!(
        curved[3].as_f64().unwrap() > 20.0,
        "bent text is taller than one line: {curved}"
    );
    // Delete the path: the text is ordinary text again, curve and all.
    app.ok(json!([{"op": "delete", "id": path}]));
    let t = app.get(label);
    assert_eq!(t.get("on"), None, "{t}");
    assert_eq!(t["bounds"], curved);
}

#[test]
fn a_label_can_be_tied_and_untied_by_update() {
    let mut app = App::new();
    let shape = first_id(&app.ok(json!([disc()])));
    let text = first_id(&app.ok(json!([add(
        json!({"type": "text", "x": 300, "y": 300, "text": "Loose"})
    )])));
    assert_eq!(app.get(text).get("on"), None);
    app.ok(json!([{"op": "update", "id": text, "on": shape}]));
    assert_eq!(app.get(text)["on"], json!(shape));
    app.ok(json!([{"op": "update", "id": text, "on": null}]));
    assert_eq!(app.get(text).get("on"), None);
    assert!(app.editor.doc.label_of(oxi_doc::ObjId(shape)).is_none());
}

#[test]
fn labels_are_refused_when_they_make_no_sense() {
    let mut app = App::new();
    let shape = first_id(&app.ok(json!([disc()])));
    app.ok(json!([add(
        json!({"type": "text", "on": shape, "text": "One"})
    )]));
    app.refused(
        json!([add(json!({"type": "text", "on": shape, "text": "Two"}))]),
        "already has a label",
    );
    app.refused(
        json!([add(
            json!({"type": "rect", "on": shape, "x": 0, "y": 0, "w": 4, "h": 4})
        )]),
        "only a text",
    );
    app.refused(
        json!([add(
            json!({"type": "text", "along": true, "text": "x", "x": 0, "y": 0})
        )]),
        "go with \"on\"",
    );
    app.refused(
        json!([add(json!({"type": "text", "on": 99999, "text": "x"}))]),
        "no object 99999",
    );
    let a = first_id(&app.ok(json!([square(0.0, 0.0)])));
    let b = first_id(&app.ok(json!([square(20.0, 0.0)])));
    let group = first_id(&app.ok(json!([{"op": "group", "ids": [a, b]}])));
    app.refused(
        json!([add(json!({"type": "text", "on": group, "text": "x"}))]),
        "cannot carry text",
    );
    let loose = first_id(&app.ok(json!([add(
        json!({"type": "text", "x": 5, "y": 5, "text": "y"})
    )])));
    app.refused(
        json!([{"op": "update", "id": loose, "valign": "sideways"}]),
        "valign",
    );
    app.refused(
        json!([{"op": "update", "id": loose, "along": true}]),
        "go with \"on\"",
    );
}
