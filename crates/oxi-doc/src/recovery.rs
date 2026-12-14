//! Crash recovery: periodic snapshots of the open document, kept outside the user's files.
//!
//! Each running session owns one snapshot, named after its process id (`<pid>.oxm` plus a small
//! `<pid>.json` holding the original path and the time). A clean exit, a save, New and Open all
//! remove it. If the program dies, the snapshot stays; the next start finds the ones whose
//! process is gone and offers to restore them.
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

/// The snapshot of the running session.
pub struct Session {
    dir: PathBuf,
    pid: u32,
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
    pub fn new(dir: PathBuf, pid: u32) -> Session {
        Session { dir, pid }
    }

    fn doc_path(&self) -> PathBuf {
        self.dir.join(format!("{}.oxm", self.pid))
    }

    fn meta_path(&self) -> PathBuf {
        self.dir.join(format!("{}.json", self.pid))
    }

    /// Replace this session's snapshot with the current document.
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

    /// Remove this session's snapshot (a clean exit, a save, New or Open).
    pub fn clear(&self) {
        let _ = fs::remove_file(self.meta_path());
        let _ = fs::remove_file(self.doc_path());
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
        if alive(meta.pid) {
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

/// Ids are process ids; anything else could point outside the folder.
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 10 && id.bytes().all(|b| b.is_ascii_digit())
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
