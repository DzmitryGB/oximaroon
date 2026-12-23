//! The socket the running app listens on: `$XDG_RUNTIME_DIR/oximaroon/<pid>.sock`, in a folder
//! only the user can enter. One connection carries one request line and one reply line.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The longest request line accepted.
const MAX_REQUEST: u64 = 16 << 20;

/// Where the sockets are; `None` without a runtime directory, and then there is no server.
pub fn socket_dir() -> Option<PathBuf> {
    let run = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    run.is_absolute().then(|| run.join("oximaroon"))
}

/// The sockets of running apps, as `(pid, path)`. Ones left by programs that died are removed.
pub fn running(dir: &Path) -> Vec<(u32, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<(u32, PathBuf)> = entries
        .filter_map(|e| {
            let path = e.ok()?.path();
            let pid = path
                .file_name()?
                .to_str()?
                .strip_suffix(".sock")?
                .parse()
                .ok()?;
            match UnixStream::connect(&path) {
                Ok(_) => Some((pid, path)),
                Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => {
                    let _ = std::fs::remove_file(&path);
                    None
                }
                Err(_) => None,
            }
        })
        .collect();
    out.sort();
    out
}

/// Listen in `dir` and answer each request with `answer`, on a thread of its own, one request at
/// a time. Returns the socket's path.
pub fn serve(
    dir: &Path,
    answer: impl Fn(String) -> String + Send + 'static,
) -> io::Result<PathBuf> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    running(dir); // sweeps dead sockets
    let path = dir.join(format!("{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path)?;
    std::thread::Builder::new()
        .name("agent-socket".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                // A client that goes wrong only loses its own reply.
                let _ = serve_one(stream, &answer);
            }
        })?;
    Ok(path)
}

fn serve_one(stream: UnixStream, answer: &impl Fn(String) -> String) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    let mut line = String::new();
    BufReader::new((&stream).take(MAX_REQUEST)).read_line(&mut line)?;
    if line.ends_with('\n') {
        let mut reply = answer(line);
        reply.push('\n');
        (&stream).write_all(reply.as_bytes())?;
    }
    Ok(())
}
