//! Requests about more than the document's content: the history, the view, files and tabs. What
//! only the app can do comes back as an [`Action`]; exporting needs just the document.

use std::path::{Path, PathBuf};

use oxi_doc::kurbo::Rect;
use oxi_doc::svg::{to_svg_area, SvgArea};
use oxi_doc::ObjId;
use oxi_interop::{
    content_area, export_pdf, export_png, export_pptx, Background, PdfOptions, PngOptions,
};
use serde_json::{json, Value};

use crate::fields::Fields;
use crate::Context;

const MAX_STEPS: u32 = 1000;

/// Something for the app to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Undo(u32),
    Redo(u32),
    Select(Vec<ObjId>),
    /// Zoom and scroll so this part of the pasteboard fills the window.
    Show(Rect),
    /// Zoom to `zoom` (1 is 100 %) around a point; either may be left as it is.
    Zoom {
        zoom: Option<f64>,
        center: Option<(f64, f64)>,
    },
    /// Make this page (from 0) the current one and show it.
    GoToPage(usize),
    Save(String),
    Open(String),
    New,
    /// Show the tab with this id.
    Switch(u64),
    ImportSvg(String),
    ImportPdf {
        path: String,
        /// From 1; empty for all.
        pages: Vec<usize>,
        text: bool,
    },
    ImportPptx {
        path: String,
        /// From 0.
        layout: usize,
    },
}

fn absolute(path: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(path);
    if p.is_absolute() {
        Ok(p)
    } else {
        Err("\"path\" has to be absolute".into())
    }
}

/// Refuse to write over a file that is already there unless told to.
fn may_write(path: &Path, own: &str, overwrite: bool) -> Result<(), String> {
    if path.is_dir() {
        return Err(format!("{} is a folder", path.display()));
    }
    if !overwrite && path.exists() && path != Path::new(own) {
        return Err(format!(
            "{} exists; send \"overwrite\": true to replace it",
            path.display()
        ));
    }
    Ok(())
}

/// Beside the target, then renamed: a failure never leaves half a file behind.
fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    std::fs::write(&tmp, bytes)
        .and_then(|()| std::fs::rename(&tmp, path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("{}: {e}", path.display())
        })
}

fn existing(f: &mut Fields) -> Result<String, String> {
    let path = f.string("path")?.ok_or("which \"path\"?")?;
    if !absolute(&path)?.is_file() {
        return Err(format!("there is no file {path}"));
    }
    Ok(path)
}

fn extension(path: &str) -> String {
    Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// Changes to what is shown have to wait while the person is in the middle of something.
fn check_free(ctx: &Context) -> Result<(), String> {
    match ctx.busy.or(ctx.typing.map(|_| "a text is being edited")) {
        Some(why) => Err(format!("not now: {why}")),
        None => Ok(()),
    }
}

fn check_state(ctx: &Context, f: &mut Fields) -> Result<(), String> {
    let state = f
        .string("state")?
        .ok_or("this needs \"state\", from the last reply")?;
    if state != ctx.state() {
        return Err("the document has changed since that state; read it again".into());
    }
    Ok(())
}

/// The reply and what the app has to do; `None` if `cmd` is not one of these.
pub(crate) fn run(
    ctx: &mut Context,
    cmd: &str,
    f: &mut Fields,
) -> Option<Result<(Value, Option<Action>), String>> {
    Some(match cmd {
        "undo" | "redo" => history(ctx, cmd, f),
        "select" => select(ctx, f),
        "view" => view(ctx, f),
        "save" => save(ctx, f),
        "open" => (|| {
            check_free(ctx)?;
            let path = existing(f)?;
            Ok((json!({}), Some(Action::Open(path))))
        })(),
        "new" => check_free(ctx).map(|()| (json!({}), Some(Action::New))),
        "switch" => (|| {
            check_free(ctx)?;
            let tab = f.number("tab")?.ok_or("which \"tab\"?")?;
            let known = ctx
                .tabs
                .as_array()
                .is_some_and(|t| t.iter().any(|t| t["id"].as_f64() == Some(tab)));
            if !known {
                return Err(format!("there is no tab {tab} (see \"status\")"));
            }
            Ok((json!({}), Some(Action::Switch(tab as u64))))
        })(),
        "export" => export(ctx, f),
        "import" => import(ctx, f),
        "inspect" => inspect(f),
        _ => return None,
    })
}

fn history(
    ctx: &mut Context,
    cmd: &str,
    f: &mut Fields,
) -> Result<(Value, Option<Action>), String> {
    check_free(ctx)?;
    check_state(ctx, f)?;
    let steps = f.number("steps")?.unwrap_or(1.0);
    if !(steps.fract() == 0.0 && (1.0..=f64::from(MAX_STEPS)).contains(&steps)) {
        return Err(format!("\"steps\" is 1 to {MAX_STEPS}"));
    }
    let undo = cmd == "undo";
    let can = if undo {
        ctx.editor.can_undo()
    } else {
        ctx.editor.can_redo()
    };
    if !can {
        return Err(format!("there is nothing to {cmd}"));
    }
    let action = if undo {
        Action::Undo(steps as u32)
    } else {
        Action::Redo(steps as u32)
    };
    Ok((json!({}), Some(action)))
}

fn select(ctx: &mut Context, f: &mut Fields) -> Result<(Value, Option<Action>), String> {
    check_free(ctx)?;
    let ids = f
        .ids("ids")?
        .ok_or("\"select\" needs \"ids\" ([] for none)")?;
    let doc = &ctx.editor.doc;
    for id in &ids {
        let n = doc
            .node(*id)
            .ok_or(format!("there is no object {}", id.0))?;
        if n.parent.is_none() || doc.is_locked(*id) || !doc.is_visible(*id) {
            return Err(format!(
                "{} cannot be selected (a layer, locked or hidden)",
                id.0
            ));
        }
    }
    Ok((json!({}), Some(Action::Select(ids))))
}

fn view(ctx: &mut Context, f: &mut Fields) -> Result<(Value, Option<Action>), String> {
    check_free(ctx)?;
    let doc = &ctx.editor.doc;
    let page = doc.page();
    let ids = f.ids("ids")?;
    let fit = f.string("fit")?;
    let number = f.number("page")?;
    let zoom = f.number("zoom")?;
    let center = match f.take("center") {
        None => None,
        Some(v) => Some(
            match v.as_array().map(Vec::as_slice) {
                Some([x, y]) => x.as_f64().zip(y.as_f64()),
                _ => None,
            }
            .ok_or("\"center\" is [x, y]")?,
        ),
    };
    let zooming = zoom.is_some() || center.is_some();
    let asked = [ids.is_some(), fit.is_some(), number.is_some(), zooming];
    if asked.iter().filter(|a| **a).count() != 1 {
        return Err(
            "\"view\" takes one of \"ids\", \"fit\", \"page\", or \"zoom\"/\"center\"".into(),
        );
    }
    let union = |ids: &[ObjId]| -> Result<Rect, String> {
        ids.iter()
            .filter_map(|id| doc.subtree_bounds(*id))
            .reduce(|a, b| a.union(b))
            .ok_or_else(|| "there is nothing to show".to_string())
    };
    let action = if let Some(ids) = ids {
        Action::Show(union(&ids)?)
    } else if let Some(fit) = fit {
        Action::Show(match fit.as_str() {
            "page" => page.rect_of(ctx.current_page),
            "pages" => page.span(),
            "all" => doc.extent().map_or(page.span(), |e| e.union(page.span())),
            "selection" => union(ctx.selection)?,
            _ => return Err("\"fit\" is page, pages, all or selection".into()),
        })
    } else if let Some(p) = number {
        if !(p.fract() == 0.0 && p >= 1.0 && p <= f64::from(page.count)) {
            return Err(format!("\"page\" is 1 to {}", page.count));
        }
        Action::GoToPage(p as usize - 1)
    } else {
        if zoom.is_some_and(|z| !(0.01..=256.0).contains(&z)) {
            return Err("\"zoom\" is 0.01 to 256 (1 is 100 %)".into());
        }
        Action::Zoom { zoom, center }
    };
    Ok((json!({}), Some(action)))
}

fn save(ctx: &mut Context, f: &mut Fields) -> Result<(Value, Option<Action>), String> {
    let path = match f.string("path")? {
        Some(p) => p,
        None if !ctx.file.is_empty() => ctx.file.to_string(),
        None => return Err("this document has no file yet: give a \"path\"".into()),
    };
    let overwrite = f.boolean("overwrite")?.unwrap_or(false);
    let target = absolute(&path)?;
    if extension(&path) != "oxm" {
        return Err("a document is saved as .oxm (\"export\" writes other formats)".into());
    }
    may_write(&target, ctx.file, overwrite)?;
    Ok((json!({"file": path}), Some(Action::Save(path))))
}

fn export(ctx: &mut Context, f: &mut Fields) -> Result<(Value, Option<Action>), String> {
    let path = f.string("path")?.ok_or("which \"path\"?")?;
    let target = absolute(&path)?;
    let overwrite = f.boolean("overwrite")?.unwrap_or(false);
    let area = f.string("area")?;
    let page = f.number("page")?;
    let ids = f.ids("ids")?;
    let dpi = f.number("dpi")?;
    let transparent = f.boolean("transparent")?.unwrap_or(false);
    // Never over the document itself, whatever "overwrite" says.
    may_write(&target, "", overwrite)?;
    if target == Path::new(ctx.file) {
        return Err("that is the document's own file".into());
    }
    let doc = &ctx.editor.doc;
    let pages = doc.page();
    let current = match page {
        Some(p) if p.fract() == 0.0 && p >= 1.0 && p <= f64::from(pages.count) => p as usize - 1,
        Some(_) => return Err(format!("\"page\" is 1 to {}", pages.count)),
        None => ctx.current_page,
    };
    let ids = match ids {
        Some(ids) => {
            for id in &ids {
                doc.node(*id)
                    .ok_or(format!("there is no object {}", id.0))?;
            }
            ids
        }
        None => ctx.selection.to_vec(),
    };
    let union = || -> Result<Rect, String> {
        ids.iter()
            .filter_map(|id| doc.subtree_bounds(*id))
            .reduce(|a, b| a.union(b))
            .map(|r| r.expand())
            .ok_or_else(|| "nothing is selected".to_string())
    };
    let area = area.as_deref();
    let mut notes = json!(null);
    let bytes = match extension(&path).as_str() {
        "svg" => {
            let area = match area.unwrap_or("page") {
                "page" => SvgArea::Page(current),
                "pages" => SvgArea::Pages,
                "drawing" => SvgArea::Drawing,
                "selection" if !ids.is_empty() => SvgArea::Selection(&ids),
                _ => return Err("\"area\" is page, pages, drawing or selection".into()),
            };
            to_svg_area(doc, area).into_bytes()
        }
        "png" => {
            let area = match area.unwrap_or("page") {
                "page" => pages.rect_of(current),
                "drawing" => content_area(doc).ok_or("there is nothing visible")?,
                "selection" => union()?,
                _ => return Err("for PNG, \"area\" is page, drawing or selection".into()),
            };
            let options = PngOptions {
                dpi: dpi.unwrap_or(96.0),
                background: if transparent {
                    Background::Transparent
                } else {
                    Background::White
                },
                area: Some(area),
            };
            let mut out = Vec::new();
            export_png(doc, &options, &mut out).map_err(|e| e.to_string())?;
            out
        }
        "pdf" => {
            let areas = match area.unwrap_or("pages") {
                "pages" => pages.rects().collect(),
                "page" => vec![pages.rect_of(current)],
                "drawing" => Vec::new(),
                _ => return Err("for PDF, \"area\" is pages, page or drawing".into()),
            };
            let options = PdfOptions {
                title: target.file_stem().map(|s| s.to_string_lossy().into_owned()),
                areas,
                ..Default::default()
            };
            export_pdf(doc, &options).map_err(|e| e.to_string())?
        }
        "pptx" => {
            if area.is_some() {
                return Err("a .pptx holds every page; leave \"area\" out".into());
            }
            let (bytes, report) = export_pptx(doc).map_err(|e| e.to_string())?;
            notes = json!(format!("{report:?}"));
            bytes
        }
        _ => return Err("export writes .svg, .png, .pdf or .pptx".into()),
    };
    write(&target, &bytes)?;
    let mut out = json!({"file": path, "bytes": bytes.len()});
    if !notes.is_null() {
        out["report"] = notes;
    }
    Ok((out, None))
}

fn import(ctx: &mut Context, f: &mut Fields) -> Result<(Value, Option<Action>), String> {
    check_free(ctx)?;
    let path = existing(f)?;
    let action = match extension(&path).as_str() {
        "svg" => Action::ImportSvg(path),
        "pdf" => {
            let pages = f
                .array("pages")?
                .unwrap_or_default()
                .iter()
                .map(|p| p.as_u64().filter(|p| *p >= 1).map(|p| p as usize))
                .collect::<Option<Vec<_>>>()
                .ok_or("\"pages\" is a list of page numbers from 1")?;
            Action::ImportPdf {
                path,
                pages,
                text: f.boolean("text")?.unwrap_or(true),
            }
        }
        "pptx" | "potx" => {
            let layout = f
                .number("layout")?
                .filter(|l| l.fract() == 0.0 && *l >= 1.0)
                .ok_or("a .pptx is imported one slide layout at a time: give \"layout\" (from 1; see \"inspect\")")?;
            Action::ImportPptx {
                path,
                layout: layout as usize - 1,
            }
        }
        _ => {
            return Err(
                "import reads .svg, .pdf or .pptx (for PNG and JPEG, add an \"image\" object)"
                    .into(),
            )
        }
    };
    Ok((json!({}), Some(action)))
}

/// The pages of a PDF, or the slide layouts of a `.pptx`, before importing.
fn inspect(f: &mut Fields) -> Result<(Value, Option<Action>), String> {
    let path = existing(f)?;
    let data = std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
    let out = match extension(&path).as_str() {
        "pdf" => {
            let info = oxi_interop::pdf_info(&data).map_err(|e| e.to_string())?;
            json!({"pages": info.pages.iter().map(|(w, h)| json!([w, h])).collect::<Vec<_>>()})
        }
        "pptx" | "potx" => {
            let info = oxi_interop::pptx_info(&data).map_err(|e| e.to_string())?;
            json!({"layouts": info.layouts.iter().map(|l| l.name.clone()).collect::<Vec<_>>()})
        }
        _ => return Err("\"inspect\" reads .pdf or .pptx".into()),
    };
    Ok((out, None))
}
