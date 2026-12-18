import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// Preferences: how the window is laid out, how often work is saved for recovery, and every key
// binding. Settings apply as soon as they change and are kept between sessions; there is nothing to
// confirm. `prefs` is the window's Settings object, `keymap` its Keymap.
Dialog {
    id: dlg

    property var prefs
    property var keymap

    title: "Preferences"
    modal: true
    closePolicy: Popup.CloseOnEscape    // a click outside must not lose what was entered
    anchors.centerIn: parent
    width: 660
    height: Math.min(560, parent ? parent.height - 40 : 560)
    standardButtons: Dialog.Close

    // The command whose key is being recorded ("" when none), and the last thing that happened.
    property string recording: ""
    property string notice: ""
    property string filter: ""

    onClosed: { recording = ""; notice = "" }

    // Stored values are written as is, so a hand-edited setting cannot break the controls.
    readonly property var sides: ["left", "right", "top", "bottom"]

    function sideIndex() { var i = sides.indexOf(prefs.toolbarSide); return i < 0 ? 0 : i }

    function startRecording(id) {
        notice = ""
        recording = id
    }

    function record(id, e) {
        e.accepted = true
        if (e.key === Qt.Key_Escape) { recording = ""; return }
        var s = keymap.fromEvent(e)
        if (s === "") return                       // only modifiers so far: keep waiting
        if (s === null) { notice = "That key cannot be used on its own or with Shift. Try another."; return }
        var lost = keymap.assign(id, s)
        notice = lost === "" ? "" : s + " moved here from " + lost + "."
        recording = ""
    }

    contentItem: ColumnLayout {
        spacing: 10

        TabBar {
            id: tabs
            Layout.fillWidth: true
            TabButton { text: "General"; objectName: "prefsTabGeneral" }
            TabButton { text: "Shortcuts"; objectName: "prefsTabShortcuts" }
        }

        StackLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            currentIndex: tabs.currentIndex

            // ---- General ----
            Item {
                ColumnLayout {
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.top: parent.top
                    anchors.topMargin: 8
                    spacing: 18

                    GridLayout {
                        columns: 2
                        columnSpacing: 16
                        rowSpacing: 12
                        Label { text: "Tool dock position" }
                        ComboBox {
                            objectName: "prefsToolbarSide"
                            model: ["Left", "Right", "Top", "Bottom"]
                            currentIndex: dlg.prefs ? dlg.sideIndex() : 0
                            onActivated: (i) => dlg.prefs.toolbarSide = dlg.sides[i]
                        }
                        Label { text: "Recovery snapshots" }
                        CheckBox {
                            objectName: "prefsAutosave"
                            text: "Keep a copy of unsaved work in case the program crashes, and keep the open documents when you quit"
                            checked: dlg.prefs ? dlg.prefs.autosave : true
                            onToggled: {
                                dlg.prefs.autosave = checked
                                if (!checked) backend.clearRecovery()
                            }
                        }
                        Label { text: "Snapshot interval"; enabled: dlg.prefs && dlg.prefs.autosave }
                        RowLayout {
                            enabled: dlg.prefs && dlg.prefs.autosave
                            SpinBox {
                                objectName: "prefsAutosaveSeconds"
                                from: 3; to: 300; stepSize: 1
                                editable: true
                                value: dlg.prefs ? dlg.prefs.autosaveSeconds : 3
                                onValueModified: dlg.prefs.autosaveSeconds = value
                            }
                            Label { text: "seconds, after a pause in editing"; opacity: 0.7 }
                        }
                    }
                    Label {
                        Layout.fillWidth: true
                        wrapMode: Text.Wrap
                        opacity: 0.7
                        text: "A snapshot is removed when you save or close its document. Quitting keeps the open documents and the next start brings the tabs back; after a crash, the next start offers to restore them. With this off, quitting asks about unsaved work instead."
                    }
                }
            }

            // ---- Shortcuts ----
            ColumnLayout {
                spacing: 8
                RowLayout {
                    Layout.fillWidth: true
                    TextField {
                        id: search
                        objectName: "prefsFilter"
                        Layout.fillWidth: true
                        placeholderText: "Search commands or keys"
                        onTextChanged: dlg.filter = text.toLowerCase()
                    }
                    Button {
                        objectName: "prefsResetAll"
                        text: "Reset all"
                        enabled: dlg.keymap && dlg.keymap.changedCount() > 0
                        onClicked: { dlg.keymap.resetAll(); dlg.notice = "All shortcuts are back to their defaults." }
                    }
                }
                Label {
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    opacity: 0.7
                    text: "Click a key, then press the new combination. Esc cancels. A key already in use moves to the command you choose."
                }
                ListView {
                    id: list
                    objectName: "prefsList"
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    boundsBehavior: Flickable.StopAtBounds
                    ScrollBar.vertical: ScrollBar {}
                    model: {
                        var out = []
                        if (!dlg.keymap) return out
                        var cs = dlg.keymap.commands
                        for (var i = 0; i < cs.length; ++i) {
                            var c = cs[i]
                            var k = dlg.keymap.seq(c.id)
                            if (dlg.filter === "" || c.label.toLowerCase().indexOf(dlg.filter) >= 0
                                || c.group.toLowerCase().indexOf(dlg.filter) >= 0
                                || k.toLowerCase().indexOf(dlg.filter) >= 0)
                                out.push({ id: c.id, label: c.label, group: c.group })
                        }
                        return out
                    }
                    section.property: "group"
                    section.delegate: Label {
                        required property string section
                        text: section
                        font.bold: true
                        topPadding: 8
                        bottomPadding: 2
                    }
                    delegate: RowLayout {
                        id: row
                        required property var modelData
                        width: list.width - 14
                        spacing: 8
                        readonly property bool rec: dlg.recording === modelData.id
                        readonly property string key: dlg.keymap.seq(modelData.id)
                        Label { text: row.modelData.label; Layout.fillWidth: true; elide: Text.ElideRight }
                        Button {
                            id: keyButton
                            objectName: "key_" + row.modelData.id
                            Layout.preferredWidth: 170
                            highlighted: row.rec
                            text: row.rec ? "Press the new keys…" : (row.key === "" ? "None" : row.key)
                            opacity: !row.rec && row.key === "" ? 0.6 : 1
                            onClicked: { dlg.startRecording(row.modelData.id); forceActiveFocus() }
                            // While recording, every key is for us, even ones that are shortcuts.
                            Keys.onShortcutOverride: (e) => { if (row.rec) e.accepted = true }
                            Keys.onPressed: (e) => { if (row.rec) dlg.record(row.modelData.id, e) }
                            onActiveFocusChanged: if (!activeFocus && row.rec) dlg.recording = ""
                        }
                        Button {
                            objectName: "clear_" + row.modelData.id
                            text: "×"
                            implicitWidth: 30
                            enabled: row.key !== ""
                            ToolTip.visible: hovered; ToolTip.text: "Remove the key"
                            onClicked: { dlg.keymap.assign(row.modelData.id, ""); dlg.notice = "" }
                        }
                        Button {
                            objectName: "reset_" + row.modelData.id
                            text: "Reset"
                            enabled: !dlg.keymap.isDefault(row.modelData.id)
                            onClicked: {
                                var lost = dlg.keymap.reset(row.modelData.id)
                                dlg.notice = lost === "" ? "" : dlg.keymap.byId[row.modelData.id].def + " moved back from " + lost + "."
                            }
                        }
                    }
                }
                Label {
                    objectName: "prefsNotice"
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    visible: dlg.notice !== ""
                    color: Theme.warning
                    text: dlg.notice
                }
                Label {
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    opacity: 0.6
                    text: "Fixed keys: Ctrl+PgDown and Ctrl+PgUp (next and previous tab), Ctrl+B, Ctrl+I, Ctrl+U, Ctrl+. and Ctrl+, while typing text (bold, italic, underline, superscript, subscript), Esc (cancel), arrows (nudge by 1, with Shift by 10), Backspace (delete, and step back while drawing a path), Return (finish a path), Ctrl+Y (redo), Ctrl+= (zoom in)."
                }
            }
        }
    }
}
