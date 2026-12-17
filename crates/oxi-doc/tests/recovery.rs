use std::path::PathBuf;

use kurbo::Point;
use oxi_doc::recovery::{self, Session};
use oxi_doc::tools::{shape_from_drag, ShapeOpts, ShapeTool};
use oxi_doc::*;

/// A fresh empty folder per test.
fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("oxi-recovery-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn doc_with_shapes(n: usize) -> Document {
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    for i in 0..n {
        let s = shape_from_drag(
            ShapeTool::Rect,
            Point::new(i as f64 * 10.0, 0.0),
            Point::new(i as f64 * 10.0 + 8.0, 8.0),
            ShapeOpts::default(),
        )
        .unwrap();
        ed.add_shape(layer, s).unwrap();
    }
    ed.doc
}

fn count(doc: &Document) -> usize {
    doc.roots()
        .iter()
        .map(|r| doc.node(*r).unwrap().kind.children().len())
        .sum()
}

#[test]
fn a_dead_session_leaves_a_snapshot_that_restores() {
    let dir = scratch("restore");
    let s = Session::new(dir.clone(), 4242, 1);
    s.write(&doc_with_shapes(3), Some("/home/u/drawing.oxm"))
        .unwrap();

    let found = recovery::scan(&dir, |_| false);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, "4242-1");
    assert_eq!(found[0].original.as_deref(), Some("/home/u/drawing.oxm"));
    assert!(found[0].bytes > 0);

    let doc = recovery::load(&dir, "4242-1").unwrap();
    assert_eq!(count(&doc), 3);
}

#[test]
fn a_running_session_is_not_offered() {
    let dir = scratch("alive");
    Session::new(dir.clone(), 7, 1)
        .write(&doc_with_shapes(1), None)
        .unwrap();
    assert!(recovery::scan(&dir, |pid| pid == 7).is_empty());
    assert_eq!(recovery::scan(&dir, |_| false).len(), 1);
}

#[test]
fn writing_again_replaces_the_snapshot() {
    let dir = scratch("replace");
    let s = Session::new(dir.clone(), 11, 1);
    s.write(&doc_with_shapes(1), None).unwrap();
    s.write(&doc_with_shapes(5), Some("/x.oxm")).unwrap();
    let found = recovery::scan(&dir, |_| false);
    assert_eq!(found.len(), 1);
    assert_eq!(count(&recovery::load(&dir, "11-1").unwrap()), 5);
    assert_eq!(found[0].original.as_deref(), Some("/x.oxm"));
    // No half-written temporaries are left behind.
    let names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.iter().all(|n| !n.ends_with(".tmp")), "{names:?}");
}

#[test]
fn clear_and_discard_remove_both_files() {
    let dir = scratch("clear");
    let a = Session::new(dir.clone(), 1, 1);
    let b = Session::new(dir.clone(), 2, 1);
    a.write(&doc_with_shapes(1), None).unwrap();
    b.write(&doc_with_shapes(1), None).unwrap();
    a.clear();
    assert_eq!(recovery::scan(&dir, |_| false).len(), 1);
    recovery::discard(&dir, "2-1");
    assert!(recovery::scan(&dir, |_| false).is_empty());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    // Clearing when nothing exists is fine.
    a.clear();
}

#[test]
fn a_snapshot_without_its_metadata_or_document_is_ignored() {
    let dir = scratch("torn");
    // The document file alone (a crash between the two renames).
    let mut bytes = Vec::new();
    doc_with_shapes(1).save(&mut bytes).unwrap();
    std::fs::write(dir.join("9-1.oxm"), &bytes).unwrap();
    // The metadata alone.
    std::fs::write(
        dir.join("8-1.json"),
        br#"{"pid":8,"original":null,"saved_at":1}"#,
    )
    .unwrap();
    // Garbage metadata.
    std::fs::write(dir.join("6-1.json"), b"not json").unwrap();
    std::fs::write(dir.join("6-1.oxm"), &bytes).unwrap();
    assert!(recovery::scan(&dir, |_| false).is_empty());
}

#[test]
fn newest_snapshot_comes_first() {
    let dir = scratch("order");
    let write = |id: &str, at: u64| {
        let mut bytes = Vec::new();
        doc_with_shapes(1).save(&mut bytes).unwrap();
        std::fs::write(dir.join(format!("{id}-1.oxm")), &bytes).unwrap();
        let meta = format!(r#"{{"pid":{id},"original":null,"saved_at":{at}}}"#);
        std::fs::write(dir.join(format!("{id}-1.json")), meta).unwrap();
    };
    write("30", 100);
    write("20", 300);
    write("10", 200);
    let ids: Vec<String> = recovery::scan(&dir, |_| false)
        .into_iter()
        .map(|e| e.id)
        .collect();
    assert_eq!(ids, ["20-1", "10-1", "30-1"]);
}

#[test]
fn ids_cannot_escape_the_folder() {
    let dir = scratch("escape");
    let outside = dir
        .parent()
        .unwrap()
        .join(format!("oxi-outside-{}.oxm", std::process::id()));
    std::fs::write(&outside, b"keep me").unwrap();
    let evil = format!("../{}", outside.file_stem().unwrap().to_string_lossy());
    assert!(recovery::load(&dir, &evil).is_err());
    recovery::discard(&dir, &evil);
    assert!(outside.exists());
    std::fs::remove_file(outside).unwrap();
}

#[test]
fn the_default_folder_follows_the_environment() {
    // Only reads variables, so it cannot disturb the other tests in this file.
    let dir = recovery::default_dir().expect("a home or state folder");
    assert!(
        dir.ends_with("oximaroon/recovery") || std::env::var_os("OXIMAROON_RECOVERY_DIR").is_some()
    );
}

#[test]
fn this_test_process_is_not_called_oximaroon() {
    assert!(!recovery::process_is_oximaroon(std::process::id()));
    assert!(!recovery::process_is_oximaroon(u32::MAX));
}

#[test]
fn every_open_document_has_its_own_snapshot() {
    let dir = scratch("slots");
    let (a, b) = (
        Session::new(dir.clone(), 5, 1),
        Session::new(dir.clone(), 5, 2),
    );
    a.write(&doc_with_shapes(1), Some("/a.oxm")).unwrap();
    b.write(&doc_with_shapes(4), None).unwrap();
    let found = recovery::scan(&dir, |_| false);
    assert_eq!(found.len(), 2);
    assert_eq!(count(&recovery::load(&dir, "5-1").unwrap()), 1);
    assert_eq!(count(&recovery::load(&dir, "5-2").unwrap()), 4);
    // Closing one document leaves the other.
    a.clear();
    assert_eq!(recovery::scan(&dir, |_| false).len(), 1);
    assert_eq!(recovery::scan(&dir, |_| false)[0].id, "5-2");
}

#[test]
fn a_clean_exit_removes_all_of_a_process_and_only_its_own() {
    let dir = scratch("exit");
    for (pid, slot) in [(5, 1), (5, 2), (50, 1), (6, 1)] {
        Session::new(dir.clone(), pid, slot)
            .write(&doc_with_shapes(1), None)
            .unwrap();
    }
    recovery::clear_process(&dir, 5);
    let mut ids: Vec<String> = recovery::scan(&dir, |_| false)
        .into_iter()
        .map(|e| e.id)
        .collect();
    ids.sort();
    // 50 starts with the digit 5 but is another process.
    assert_eq!(ids, ["50-1", "6-1"]);
    // A folder that does not exist is fine.
    recovery::clear_process(&dir.join("missing"), 5);
}

#[test]
fn only_pid_and_slot_make_an_id() {
    let dir = scratch("ids");
    for bad in ["7", "7-", "-1", "7-1-2", "a-1", "7-b", "7/../1-1", ""] {
        assert!(recovery::load(&dir, bad).is_err(), "{bad:?}");
    }
}
