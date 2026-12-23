//! `oximaroon ctl`: send one request to the running app and print the reply.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{json, Value};

use crate::{server, GUIDE};

const USAGE: &str = "usage: oximaroon ctl [--pid N] COMMAND
  status                what is open, the pages, layers, selection and view
  tree [ID]             the objects, as an outline
  get ID... [--nodes]   everything about some objects
  selection [--nodes]   everything about what is selected
  apply [FILE]          make changes: {\"state\": ..., \"ops\": [...]} from FILE or standard input
  render OUT.png [--page N | --ids ID,...] [--dpi N] [--background transparent]
  undo STATE [--steps N] | redo STATE [--steps N]
  select [ID...]        select objects (none: clear the selection)
  view --fit page|pages|all|selection | --ids ID,... | --page N | [--zoom N] [--center X,Y]
  save [FILE.oxm] [--overwrite]
  open FILE.oxm | new | switch TAB
  export FILE.svg|png|pdf|pptx [--area A] [--page N] [--ids ID,...] [--dpi N] [--transparent]
                        [--overwrite]
  import FILE.svg|pdf|pptx [--pages N,...] [--text false] [--layout N]
  inspect FILE.pdf|pptx
  help                  the full guide, with the shapes of objects and operations";

/// The `--name value` words as fields of `v`. A name in `flags` takes no value; one in `lists`
/// takes numbers separated by commas.
fn options(words: &[&str], v: &mut Value) -> Result<(), String> {
    let flags = ["nodes", "overwrite", "transparent"];
    let lists = ["ids", "pages", "center"];
    let mut words = words.iter();
    while let Some(word) = words.next() {
        let name = word
            .strip_prefix("--")
            .ok_or_else(|| format!("unexpected {word}"))?;
        v[name] = if flags.contains(&name) {
            json!(true)
        } else {
            let value = words.next().ok_or(format!("{word} needs a value"))?;
            let read = |s: &str| serde_json::from_str::<Value>(s).unwrap_or_else(|_| json!(s));
            if lists.contains(&name) {
                value.split(',').map(read).collect()
            } else if name == "area" || name == "fit" || name == "background" {
                json!(value)
            } else {
                read(value)
            }
        };
    }
    Ok(())
}

/// The app has its own working folder, so paths are made absolute here.
fn absolute(path: &str) -> Result<String, String> {
    std::path::absolute(path)
        .map(|p| p.to_string_lossy().into_owned())
        .map_err(|e| format!("{path}: {e}"))
}

fn request(name: &str, rest: &[&str]) -> Result<Value, String> {
    let split = rest
        .iter()
        .position(|w| w.starts_with("--"))
        .unwrap_or(rest.len());
    let (words, named) = rest.split_at(split);
    let number = |w: &str| w.parse::<u64>().map_err(|_| format!("{w} is not a number"));
    let numbers = || {
        words
            .iter()
            .map(|w| number(w))
            .collect::<Result<Vec<_>, _>>()
    };
    let mut v = json!({"cmd": name});
    match (name, words) {
        ("status" | "selection" | "tree" | "new" | "view", []) => {}
        ("tree", [id]) => v["id"] = json!(number(id)?),
        ("get", [_, ..]) => v["ids"] = json!(numbers()?),
        ("select", _) => v["ids"] = json!(numbers()?),
        ("switch", [tab]) => v["tab"] = json!(number(tab)?),
        ("undo" | "redo", [state]) => v["state"] = json!(state),
        ("apply", [] | [_]) => {
            let text = match words.first() {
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
            v = serde_json::from_str(&text).map_err(|e| format!("not JSON: {e}"))?;
            v.as_object_mut()
                .ok_or("\"apply\" takes {\"state\": ..., \"ops\": [...]}")?
                .insert("cmd".into(), json!("apply"));
        }
        // The picture is written by us, not the app.
        ("render", [_]) => {}
        ("save", []) => {}
        ("save" | "open" | "export" | "import" | "inspect", [path]) => {
            v["path"] = json!(absolute(path)?);
        }
        _ => return Err(USAGE.into()),
    }
    options(named, &mut v)?;
    Ok(v)
}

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
    if matches!(name, "help" | "--help" | "-h") {
        print(&format!("{USAGE}\n\n{GUIDE}"));
        return Ok(true);
    }
    let out_file = match (name, rest.first()) {
        ("render", Some(file)) => Some(PathBuf::from(file)),
        _ => None,
    };
    let request = request(name, rest)?;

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
