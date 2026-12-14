mod backend;

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};

/// Qt's Wayland platform plugin hangs the window on some setups, while XWayland works everywhere,
/// so on a Wayland session that also has an X display, ask for X11 unless the caller chose.
fn prefer_x11_on_wayland() {
    let chosen = std::env::var_os("QT_QPA_PLATFORM").is_some();
    if !chosen
        && std::env::var_os("WAYLAND_DISPLAY").is_some()
        && std::env::var_os("DISPLAY").is_some()
    {
        std::env::set_var("QT_QPA_PLATFORM", "xcb");
    }
}

fn main() {
    prefer_x11_on_wayland();
    backend::qobject::oxi_register_types();
    let mut app = QGuiApplication::new();
    // Settings (toolbar placement and the like) are stored under this name.
    if let Some(mut app) = app.as_mut() {
        app.as_mut()
            .set_organization_name(&QString::from("Oximaroon"));
        app.as_mut()
            .set_application_name(&QString::from("Oximaroon"));
    }
    let mut engine = QQmlApplicationEngine::new();
    if let Some(engine) = engine.as_mut() {
        engine.load(&QUrl::from("qrc:/qt/qml/com/oximaroon/app/qml/main.qml"));
    }
    if let Some(app) = app.as_mut() {
        app.exec();
    }
}
