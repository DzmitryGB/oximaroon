use cxx_qt_build::{CxxQtBuilder, QmlFile, QmlModule};

fn main() {
    // SAFETY: only adds an include path for our own headers.
    unsafe {
        CxxQtBuilder::new_qml_module(QmlModule::new("com.oximaroon.app").qml_files([
            QmlFile::from("qml/main.qml"),
            QmlFile::from("qml/ColorPicker.qml"),
            QmlFile::from("qml/GradientEditor.qml"),
            QmlFile::from("qml/Ruler.qml"),
            QmlFile::from("qml/Section.qml"),
            QmlFile::from("qml/TabBar.qml"),
            QmlFile::from("qml/LayersList.qml"),
            QmlFile::from("qml/Toolbar.qml"),
            QmlFile::from("qml/OptionsBar.qml"),
            QmlFile::from("qml/StatusPill.qml"),
            QmlFile::from("qml/Check.qml"),
            QmlFile::from("qml/Chip.qml"),
            QmlFile::from("qml/StripButton.qml"),
            QmlFile::from("qml/Keymap.qml"),
            QmlFile::from("qml/RadialMenu.qml"),
            QmlFile::from("qml/Splash.qml"),
            QmlFile::from("qml/CardIcon.qml"),
            QmlFile::from("qml/PreferencesDialog.qml"),
            QmlFile::from("qml/Theme.qml").singleton(true),
        ]))
        .qt_module("Quick")
        .qt_module("Qml")
        .file("src/backend.rs")
        .cpp_files([
            "cpp/tilecanvas.h",
            "cpp/tilecanvas.cpp",
            "cpp/clipboard.h",
            "cpp/clipboard.cpp",
            "cpp/titlebar.h",
            "cpp/titlebar.cpp",
        ])
        .cc_builder(|cc| {
            cc.include("cpp");
        })
        .build();
    }
}
