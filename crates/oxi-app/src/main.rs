mod backend;

use cxx_qt::casting::Upcast;
use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QQmlEngine, QString, QUrl};
use std::sync::atomic::{AtomicBool, Ordering};

/// On a Wayland session that also has an X display, ask for X11 unless the caller chose: the window
/// then gets the desktop's own title bar, which Qt's Wayland platform does not use on GNOME.
fn prefer_x11_on_wayland() {
    let chosen = std::env::var_os("QT_QPA_PLATFORM").is_some();
    if !chosen
        && std::env::var_os("WAYLAND_DISPLAY").is_some()
        && std::env::var_os("DISPLAY").is_some()
    {
        std::env::set_var("QT_QPA_PLATFORM", "xcb");
    }
}

/// Whether Qt will use its Wayland platform: asked for by name, or left to choose on a Wayland session
/// with no X display.
fn on_wayland() -> bool {
    match std::env::var("QT_QPA_PLATFORM") {
        Ok(name) if !name.is_empty() => name.starts_with("wayland"),
        _ => std::env::var_os("WAYLAND_DISPLAY").is_some(),
    }
}

/// The font DPI that goes with a text scaling factor as the desktop portal reports it, such as
/// `(<<1.2000000000000002>>,)`: 96 for 1.0.
fn font_dpi_from(reply: &str) -> Option<u32> {
    let start = reply.find(|c: char| c.is_ascii_digit())?;
    let number: String = reply[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let factor: f64 = number.parse().ok()?;
    ((0.5..=3.0).contains(&factor)).then(|| (96.0 * factor).round() as u32)
}

/// Qt's X11 platform takes the desktop's text scaling from `Xft.dpi`; its Wayland platform has no such
/// source, so text came out smaller than in other apps. Ask the desktop portal (which a Flatpak may use
/// too) and pass what it says on as the font DPI, unless the caller set one.
fn apply_text_scale() {
    if !on_wayland() || std::env::var_os("QT_FONT_DPI").is_some() {
        return;
    }
    let reply = std::process::Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--timeout",
            "2",
            "--dest",
            "org.freedesktop.portal.Desktop",
            "--object-path",
            "/org/freedesktop/portal/desktop",
            "--method",
            "org.freedesktop.portal.Settings.Read",
            "org.gnome.desktop.interface",
            "text-scaling-factor",
        ])
        .output();
    if let Ok(reply) = reply {
        if let Some(dpi) = font_dpi_from(&String::from_utf8_lossy(&reply.stdout)) {
            if dpi != 96 {
                std::env::set_var("QT_FONT_DPI", dpi.to_string());
            }
        }
    }
}

/// On Wayland the window's title bar is drawn by Qt itself (GNOME draws none for it). Of the two styles Qt
/// ships, the Adwaita one is the closer to GNOME's own; a Qt without it falls back to its plain one.
fn prefer_adwaita_title_bar() {
    if on_wayland() && std::env::var_os("QT_WAYLAND_DECORATION").is_none() {
        std::env::set_var("QT_WAYLAND_DECORATION", "adwaita");
    }
}

fn main() {
    // `oximaroon ctl ...` talks to the running app and opens no window of its own.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("ctl") {
        std::process::exit(oxi_agent::client::run(&args[1..]));
    }
    prefer_x11_on_wayland();
    apply_text_scale();
    prefer_adwaita_title_bar();
    backend::qobject::oxi_register_types();
    let mut app = QGuiApplication::new();
    backend::qobject::oxi_dark_title_bars();
    // Settings (toolbar placement and the like) are stored under this name.
    if let Some(mut app) = app.as_mut() {
        app.as_mut()
            .set_organization_name(&QString::from("Oximaroon"));
        app.as_mut()
            .set_application_name(&QString::from("Oximaroon"));
    }
    let mut engine = QQmlApplicationEngine::new();
    // On rare occasions Qt's QML type registration can fail at startup (seen even for
    // builtin types like QtCore's Settings, so it isn't specific to our own code). Without
    // this check the app would otherwise sit running with no visible window forever; fail
    // fast instead with a clear message so the problem is obvious rather than a silent hang.
    let load_failed = std::sync::Arc::new(AtomicBool::new(false));
    let _guard = engine.as_mut().map(|engine| {
        let flag = load_failed.clone();
        engine.on_object_creation_failed(move |_engine, url| {
            eprintln!("oximaroon: failed to load QML component: {url}");
            flag.store(true, Ordering::SeqCst);
        })
    });
    if let Some(mut engine) = engine.as_mut() {
        // Development only (see scripts/dev-qml.sh): read the QML from a folder on disk instead of
        // the copy built into the program, so a change to a .qml file needs no rebuild.
        // The splash loads main.qml itself. Offscreen (the scripted scenarios) there is nothing
        // to show it on. On Wayland a second window costs the main one its frame callbacks: in three
        // runs out of three the main window stalled for one to three seconds with the splash, and in
        // none of three without it, so there the app starts straight into the main window.
        let first =
            if std::env::var("QT_QPA_PLATFORM").as_deref() == Ok("offscreen") || on_wayland() {
                "main.qml"
            } else {
                "Splash.qml"
            };
        let first_qml = match std::env::var("OXIMAROON_QML_DIR") {
            Ok(dir) if !dir.is_empty() => {
                // The folders in QML_IMPORT_PATH go first, ahead of the built-in copy of the module.
                if let Some(paths) = std::env::var_os("QML_IMPORT_PATH") {
                    let mut base: std::pin::Pin<&mut QQmlEngine> = engine.as_mut().upcast_pin();
                    for p in std::env::split_paths(&paths) {
                        base.as_mut()
                            .add_import_path(&QString::from(p.to_string_lossy().as_ref()));
                    }
                }
                format!("file://{dir}/{first}")
            }
            _ => format!("qrc:/qt/qml/com/oximaroon/app/qml/{first}"),
        };
        engine.load(&QUrl::from(first_qml.as_str()));
    }
    if load_failed.load(Ordering::SeqCst) {
        eprintln!(
            "oximaroon: startup failed (QML type registration error); see message above. Exiting."
        );
        std::process::exit(1);
    }
    if let Some(app) = app.as_mut() {
        app.exec();
    }
}

#[cfg(test)]
mod tests {
    use super::font_dpi_from;

    #[test]
    fn the_portal_reply_gives_a_font_dpi() {
        assert_eq!(font_dpi_from("(<<1.2000000000000002>>,)\n"), Some(115));
        assert_eq!(font_dpi_from("(<<1.0>>,)"), Some(96));
        assert_eq!(font_dpi_from("(<<1.5>>,)"), Some(144));
    }

    #[test]
    fn nothing_usable_gives_none() {
        assert_eq!(font_dpi_from(""), None);
        assert_eq!(font_dpi_from("Error: no such key"), None);
        assert_eq!(font_dpi_from("(<<0.0>>,)"), None);
        assert_eq!(font_dpi_from("(<<40.0>>,)"), None);
    }
}
