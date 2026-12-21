//! Crash recovery: periodic snapshots of the open documents, kept outside the user's files.
//!
//! Each open document owns one snapshot, named after its process id and its slot, a number that
//! stays with the document while it is open (`<pid>-<slot>.oxm` plus a small `<pid>-<slot>.json`
//! holding the original path and the time). A clean exit, a save and closing the document all
//! remove it. If the program dies, the snapshots stay; the next start finds the ones whose
//! process is gone and offers to restore them.
//!
//! A clean exit keeps the work too: it leaves the snapshots of the documents with unsaved changes
//! and a small manifest (`<pid>-session.json`) naming every open document in tab order, so the next
//! start can bring them all back as they were ([`write_session`], [`scan_sessions`]). A manifest
//! marks its snapshots as part of a session, so [`scan`] leaves them out: it finds only what a crash
//! left behind.
//!
//! Both files are written beside their final name and renamed, so a crash while saving never
//! leaves a torn snapshot. The metadata file is renamed last: a snapshot without it is ignored.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Document, FileError};

#[derive(Serialize, Deserialize)]
struct Meta {
    pid: u32,
    /// The file the document was last saved to, if any.
    original: Option<String>,
    /// Seconds since the Unix epoch.
    saved_at: u64,
}

/// One snapshot left behind by a session that is no longer running.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// Opaque id to pass to [`load`] and [`discard`].
    pub id: String,
    pub original: Option<String>,
    pub saved_at: u64,
    pub bytes: u64,
}

/// The snapshot of one open document of the running session.
pub struct Session {
    dir: PathBuf,
    pid: u32,
    slot: u64,
}

/// Where snapshots live: `$OXIMAROON_RECOVERY_DIR`, else `$XDG_STATE_HOME/oximaroon/recovery`,
/// else `~/.local/state/oximaroon/recovery`.
pub fn default_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("OXIMAROON_RECOVERY_DIR") {
        return Some(PathBuf::from(d));
    }
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".local/state")))?;
    Some(state.join("oximaroon/recovery"))
}

/// Is this process one of ours? A reused pid belonging to another program counts as gone.
pub fn process_is_oximaroon(pid: u32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/comm"))
        .map(|c| c.trim() == "oximaroon")
        .unwrap_or(false)
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut f = fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    fs::rename(&tmp, path)
}

impl Session {
    pub fn new(dir: PathBuf, pid: u32, slot: u64) -> Session {
        Session { dir, pid, slot }
    }

    fn doc_path(&self) -> PathBuf {
        self.dir.join(format!("{}-{}.oxm", self.pid, self.slot))
    }

    fn meta_path(&self) -> PathBuf {
        self.dir.join(format!("{}-{}.json", self.pid, self.slot))
    }

    /// Replace this document's snapshot with its current state.
    pub fn write(&self, doc: &Document, original: Option<&str>) -> Result<(), FileError> {
        fs::create_dir_all(&self.dir)?;
        let mut bytes = Vec::new();
        doc.save(&mut bytes)?;
        write_atomic(&self.doc_path(), &bytes)?;
        let meta = Meta {
            pid: self.pid,
            original: original.map(str::to_owned),
            saved_at: now(),
        };
        let json = serde_json::to_vec(&meta)?;
        write_atomic(&self.meta_path(), &json)?;
        Ok(())
    }

    /// Remove this document's snapshot (it was saved, replaced or closed).
    pub fn clear(&self) {
        let _ = fs::remove_file(self.meta_path());
        let _ = fs::remove_file(self.doc_path());
    }
}

/// One open document in a saved session.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct SessionTab {
    /// The snapshot (an id for [`load`]) holding the document's unsaved state, or `None` when the
    /// document is exactly the file at `path`.
    pub snapshot: Option<String>,
    pub path: Option<String>,
}

/// The documents open when a session ended cleanly.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct SessionEntry {
    pub pid: u32,
    /// Seconds since the Unix epoch.
    pub saved_at: u64,
    /// Which tab was shown.
    pub active: usize,
    pub tabs: Vec<SessionTab>,
}

fn session_path(dir: &Path, pid: u32) -> PathBuf {
    dir.join(format!("{pid}-session.json"))
}

/// Record the open documents of process `pid`, replacing any earlier record.
pub fn write_session(
    dir: &Path,
    pid: u32,
    active: usize,
    tabs: Vec<SessionTab>,
) -> Result<(), FileError> {
    fs::create_dir_all(dir)?;
    let entry = SessionEntry {
        pid,
        saved_at: now(),
        active,
        tabs,
    };
    write_atomic(&session_path(dir, pid), &serde_json::to_vec(&entry)?)?;
    Ok(())
}

/// The sessions of processes that are gone, oldest first. `alive` says whether a pid is still a
/// running session (use [`process_is_oximaroon`]).
pub fn scan_sessions(dir: &Path, alive: impl Fn(u32) -> bool) -> Vec<SessionEntry> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<SessionEntry> = rd
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with("-session.json"))
        .filter_map(|e| fs::read(e.path()).ok())
        .filter_map(|b| serde_json::from_slice::<SessionEntry>(&b).ok())
        .filter(|s| !alive(s.pid) && !s.tabs.is_empty())
        .collect();
    out.sort_by_key(|s| (s.saved_at, s.pid));
    out
}

/// Remove the record of process `pid`'s session (its snapshots are removed with [`discard`]).
pub fn discard_session(dir: &Path, pid: u32) {
    let _ = fs::remove_file(session_path(dir, pid));
}

/// Remove every snapshot of process `pid`: a clean exit.
pub fn clear_process(dir: &Path, pid: u32) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let prefix = format!("{pid}-");
    for e in rd.flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(&prefix) && (name.ends_with(".oxm") || name.ends_with(".json")) {
            let _ = fs::remove_file(e.path());
        }
    }
}

/// Snapshots of sessions that are gone, newest first. `alive` says whether a pid is still a
/// running session (use [`process_is_oximaroon`]).
pub fn scan(dir: &Path, alive: impl Fn(u32) -> bool) -> Vec<Entry> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in rd.flatten() {
        let path = e.path();
        if path.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        let Some(id) = path.file_stem().and_then(|s| s.to_str()).map(str::to_owned) else {
            continue;
        };
        if !valid_id(&id) {
            continue;
        }
        let Ok(meta) = fs::read(&path)
            .map_err(|_| ())
            .and_then(|b| serde_json::from_slice::<Meta>(&b).map_err(|_| ()))
        else {
            continue;
        };
        if alive(meta.pid) || session_path(dir, meta.pid).exists() {
            continue;
        }
        let Ok(md) = fs::metadata(dir.join(format!("{id}.oxm"))) else {
            continue;
        };
        out.push(Entry {
            id,
            original: meta.original,
            saved_at: meta.saved_at,
            bytes: md.len(),
        });
    }
    out.sort_by(|a, b| b.saved_at.cmp(&a.saved_at).then(a.id.cmp(&b.id)));
    out
}

/// Ids are a process id and a slot, `<pid>-<slot>`; anything else could point outside the folder.
fn valid_id(id: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit());
    id.split_once('-')
        .is_some_and(|(pid, slot)| digits(pid) && digits(slot))
}

/// Read a snapshot back as a document.
pub fn load(dir: &Path, id: &str) -> Result<Document, FileError> {
    if !valid_id(id) {
        return Err(FileError::NotADocument);
    }
    let f = fs::File::open(dir.join(format!("{id}.oxm")))?;
    Document::load(io::BufReader::new(f))
}

/// Delete a snapshot, whether or not it was restored.
pub fn discard(dir: &Path, id: &str) {
    if valid_id(id) {
        let _ = fs::remove_file(dir.join(format!("{id}.json")));
        let _ = fs::remove_file(dir.join(format!("{id}.oxm")));
    }
}
