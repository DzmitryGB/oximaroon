//! `oximaroon ctl`: send one request to the running app and print the reply.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{json, Value};

use crate::{server, GUIDE};

const USAGE: &str = "usage: oximaroon ctl [--pid N] COMMAND
  status                what is open, the pages, layers and selection
  tree [ID]             the objects, as an outline
  get ID...             everything about some objects
  selection             everything about what is selected
  apply [FILE]          make changes: {\"state\": ..., \"ops\": [...]} from FILE or standard input
  render OUT.png [--page N | --ids ID...] [--dpi N] [--transparent]
  help                  the full guide, with the shapes of objects and operations";

/// Run with the words after `ctl`; returns the exit status.
pub fn run(args: &[String]) -> i32 {
    match command(args) {
        Ok(ok) => i32::from(!ok),
        Err(e) => {
            eprintln!("oximaroon ctl: {e}");
            2
        }
    }
}

fn command(args: &[String]) -> Result<bool, String> {
    let mut args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut pid = None;
    if args.first() == Some(&"--pid") {
        pid = Some(
            args.get(1)
                .and_then(|p| p.parse::<u32>().ok())
                .ok_or("--pid needs a number")?,
        );
        args.drain(..2);
    }
    let Some((&name, rest)) = args.split_first() else {
        return Err(USAGE.into());
    };
    let ids = |words: &[&str]| -> Result<Vec<u64>, String> {
        words
            .iter()
            .map(|w| w.parse().map_err(|_| format!("{w} is not an object id")))
            .collect()
    };
    let mut out_file = None;
    let request = match (name, rest) {
        ("help" | "--help" | "-h", _) => {
            print(&format!("{USAGE}\n\n{GUIDE}"));
            return Ok(true);
        }
        ("status" | "selection" | "tree", []) => json!({"cmd": name}),
        ("tree", [id]) => json!({"cmd": "tree", "id": ids(&[id])?[0]}),
        ("get", [_, ..]) => json!({"cmd": "get", "ids": ids(rest)?}),
        ("apply", [] | [_]) => {
            let text = match rest.first() {
                Some(file) if *file != "-" => {
                    std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?
                }
                _ => {
                    let mut s = String::new();
                    std::io::stdin()
                        .read_to_string(&mut s)
                        .map_err(|e| e.to_string())?;
                    s
                }
            };
            let mut v: Value = serde_json::from_str(&text).map_err(|e| format!("not JSON: {e}"))?;
            v.as_object_mut()
                .ok_or("\"apply\" takes {\"state\": ..., \"ops\": [...]}")?
                .insert("cmd".into(), json!("apply"));
            v
        }
        ("render", [file, options @ ..]) => {
            out_file = Some(PathBuf::from(file));
            let mut v = json!({"cmd": "render"});
            let mut o = options.iter().peekable();
            while let Some(&word) = o.next() {
                match word {
                    "--page" | "--dpi" => {
                        let n: f64 = o
                            .next()
                            .and_then(|n| n.parse().ok())
                            .ok_or(format!("{word} needs a number"))?;
                        v[&word[2..]] = json!(n);
                    }
                    "--ids" => {
                        let mut words = Vec::new();
                        while let Some(w) = o.next_if(|w| !w.starts_with("--")) {
                            words.push(*w);
                        }
                        v["ids"] = json!(ids(&words)?);
                    }
                    "--transparent" => v["background"] = json!("transparent"),
                    _ => return Err(format!("unknown option {word}")),
                }
            }
            v
        }
        _ => return Err(USAGE.into()),
    };

    let mut reply = send(pid, &request)?;
    let ok = reply["ok"] == json!(true);
    if let (Some(file), Some(png)) = (&out_file, reply.get("png").and_then(Value::as_str)) {
        let bytes = oxi_doc::base64::decode(png).ok_or("the picture is damaged")?;
        std::fs::write(file, bytes).map_err(|e| format!("{}: {e}", file.display()))?;
        if let Some(m) = reply.as_object_mut() {
            m.remove("png");
            m.insert("file".into(), json!(file));
        }
    }
    print(&reply.to_string());
    Ok(ok)
}

/// Print a line, without failing when the reader has gone (`| head`).
fn print(s: &str) {
    let _ = writeln!(std::io::stdout(), "{s}");
}

fn send(pid: Option<u32>, request: &Value) -> Result<Value, String> {
    let dir = server::socket_dir().ok_or("XDG_RUNTIME_DIR is not set")?;
    let mut running = server::running(&dir);
    if let Some(pid) = pid {
        running.retain(|(p, _)| *p == pid);
    }
    let path = match running.as_slice() {
        [] => return Err("Oximaroon is not running (or not this one)".into()),
        [(_, path)] => path,
        many => {
            let pids: Vec<String> = many.iter().map(|(p, _)| p.to_string()).collect();
            return Err(format!(
                "several are running; choose with --pid ({})",
                pids.join(", ")
            ));
        }
    };
    let io = |e: std::io::Error| format!("talking to Oximaroon: {e}");
    let stream = UnixStream::connect(path).map_err(io)?;
    stream
        .set_read_timeout(Some(Duration::from_secs(60)))
        .map_err(io)?;
    let mut line = request.to_string();
    line.push('\n');
    (&stream).write_all(line.as_bytes()).map_err(io)?;
    let mut reply = String::new();
    BufReader::new(&stream).read_line(&mut reply).map_err(io)?;
    serde_json::from_str(&reply).map_err(|_| "no reply from Oximaroon".into())
}
