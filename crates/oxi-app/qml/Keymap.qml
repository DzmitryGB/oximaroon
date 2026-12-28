import QtQuick

// Every key binding a person can change, in one place: the list of commands with their default keys,
// the changes made to them (kept in the settings as JSON), and the helpers the Preferences dialog uses
// to record a new key and to resolve clashes.
//
// A command's key is looked up with seq(id). The window binds each action's `shortcut` to it, so a
// change shows in the menus, the tool tips and the shortcut itself at once, with no restart.
//
// Keys are written the way QKeySequence reads them, modifiers in the order Ctrl, Alt, Shift, Meta:
// "Ctrl+Shift+Z", "Del", "F11". An empty string means the command has no key.
QtObject {
    id: km

    // The changed keys as JSON ({"edit.copy": "Ctrl+Alt+C", "tool.rect": ""}); the window stores it.
    property string stored: ""
    // Raised after a change, with the new JSON to store.
    signal modified(string json)

    property var overrides: ({})
    onStoredChanged: {
        var o = ({})
        try { o = JSON.parse(stored === "" ? "{}" : stored) } catch (e) { o = ({}) }
        overrides = (o !== null && typeof o === "object" && !Array.isArray(o)) ? o : ({})
    }

    // group, id, label, default key
    readonly property var commands: [
        { group: "File", id: "file.new", label: "New", def: "Ctrl+N" },
        { group: "File", id: "file.open", label: "Open…", def: "Ctrl+O" },
        { group: "File", id: "tab.new", label: "New Tab", def: "Ctrl+T" },
        { group: "File", id: "file.close", label: "Close", def: "Ctrl+W" },
        { group: "File", id: "file.save", label: "Save", def: "Ctrl+S" },
        { group: "File", id: "file.saveas", label: "Save As…", def: "Ctrl+Shift+S" },
        { group: "File", id: "file.importsvg", label: "Import SVG…", def: "Ctrl+I" },
        { group: "File", id: "file.importpdf", label: "Import PDF…", def: "Ctrl+Shift+I" },
        { group: "File", id: "file.importpptx", label: "Import PPTX Template…", def: "" },
        { group: "File", id: "file.placeimage", label: "Place Image…", def: "Ctrl+Shift+M" },
        { group: "File", id: "file.exportpng", label: "Export as PNG…", def: "Ctrl+Shift+P" },
        { group: "File", id: "file.exportpdf", label: "Export as PDF…", def: "Ctrl+Shift+D" },
        { group: "File", id: "file.exportsvg", label: "Export as SVG…", def: "Ctrl+Shift+E" },
        { group: "File", id: "file.exportpptx", label: "Export as PPTX…", def: "" },
        { group: "File", id: "tab.next", label: "Next Tab", def: "Ctrl+Tab" },
        { group: "File", id: "tab.prev", label: "Previous Tab", def: "Ctrl+Shift+Tab" },
        { group: "File", id: "file.quit", label: "Quit", def: "Ctrl+Q" },
        { group: "Edit", id: "edit.undo", label: "Undo", def: "Ctrl+Z" },
        { group: "Edit", id: "edit.redo", label: "Redo", def: "Ctrl+Shift+Z" },
        { group: "Edit", id: "edit.cut", label: "Cut", def: "Ctrl+X" },
        { group: "Edit", id: "edit.copy", label: "Copy", def: "Ctrl+C" },
        { group: "Edit", id: "edit.paste", label: "Paste", def: "Ctrl+V" },
        { group: "Edit", id: "edit.pasteinplace", label: "Paste in Place", def: "Ctrl+Shift+V" },
        { group: "Edit", id: "edit.duplicate", label: "Duplicate", def: "Ctrl+D" },
        { group: "Edit", id: "edit.delete", label: "Delete", def: "Del" },
        { group: "Edit", id: "edit.selectall", label: "Select All", def: "Ctrl+A" },
        { group: "Edit", id: "edit.selectnone", label: "Select None", def: "" },
        { group: "Edit", id: "app.prefs", label: "Preferences…", def: "Ctrl+," },
        { group: "Object", id: "object.group", label: "Group", def: "Ctrl+G" },
        { group: "Object", id: "object.ungroup", label: "Ungroup", def: "Ctrl+Shift+G" },
        { group: "Object", id: "object.ungroupall", label: "Ungroup All Levels", def: "" },
        { group: "Object", id: "object.lock", label: "Lock as Non-editable Group", def: "" },
        { group: "Object", id: "object.unlockpage", label: "Unlock All on Page", def: "" },
        { group: "Object", id: "object.front", label: "Bring to Front", def: "Ctrl+F" },
        { group: "Object", id: "object.forward", label: "Bring Forward", def: "Ctrl+Shift+F" },
        { group: "Object", id: "object.backward", label: "Send Backward", def: "Ctrl+Shift+B" },
        { group: "Object", id: "object.back", label: "Send to Back", def: "Ctrl+B" },
        { group: "Object", id: "object.topath", label: "Convert to Path", def: "Ctrl+Shift+C" },
        { group: "Object", id: "object.join", label: "Join Paths", def: "Ctrl+J" },
        { group: "Object", id: "object.break", label: "Break at Node", def: "Ctrl+Shift+K" },
        { group: "Align", id: "align.left", label: "Align Left", def: "" },
        { group: "Align", id: "align.center", label: "Align Centre", def: "" },
        { group: "Align", id: "align.right", label: "Align Right", def: "" },
        { group: "Align", id: "align.top", label: "Align Top", def: "" },
        { group: "Align", id: "align.middle", label: "Align Middle", def: "" },
        { group: "Align", id: "align.bottom", label: "Align Bottom", def: "" },
        { group: "Align", id: "distribute.centersh", label: "Distribute Centres Across", def: "" },
        { group: "Align", id: "distribute.centersv", label: "Distribute Centres Down", def: "" },
        { group: "Align", id: "distribute.gapsh", label: "Distribute Space Between Across", def: "" },
        { group: "Align", id: "distribute.gapsv", label: "Distribute Space Between Down", def: "" },
        { group: "View", id: "view.zoomin", label: "Zoom In", def: "Ctrl++" },
        { group: "View", id: "view.zoomout", label: "Zoom Out", def: "Ctrl+-" },
        { group: "View", id: "view.fit", label: "Fit All", def: "Ctrl+0" },
        { group: "View", id: "view.fitpage", label: "Fit Page", def: "Ctrl+Shift+0" },
        { group: "View", id: "view.fitallpages", label: "Fit All Pages", def: "" },
        { group: "View", id: "view.actual", label: "Actual Size", def: "Ctrl+1" },
        { group: "Page", id: "page.prev", label: "Previous Page", def: "" },
        { group: "Page", id: "page.next", label: "Next Page", def: "" },
        { group: "Page", id: "page.add", label: "Add Page", def: "" },
        { group: "Page", id: "page.duplicate", label: "Duplicate Page", def: "" },
        { group: "Page", id: "page.delete", label: "Delete Page", def: "" },
        { group: "Page", id: "page.up", label: "Move Page Up", def: "" },
        { group: "Page", id: "page.down", label: "Move Page Down", def: "" },
        { group: "View", id: "view.zoomsel", label: "Zoom to Selection", def: "Ctrl+2" },
        { group: "View", id: "view.chrome", label: "Hide or Show Toolbars and Panels", def: "Tab" },
        { group: "View", id: "view.fullscreen", label: "Fullscreen", def: "F11" },
        { group: "View", id: "view.rulers", label: "Rulers", def: "Ctrl+R" },
        { group: "View", id: "view.guides", label: "Show Guides", def: "" },
        { group: "View", id: "view.clearguides", label: "Clear Guides", def: "" },
        { group: "View", id: "snap.guides", label: "Snap to Guides", def: "" },
        { group: "View", id: "snap.grid", label: "Snap to Grid", def: "G" },
        { group: "View", id: "snap.objects", label: "Snap to Objects", def: "S" },
        { group: "Tools", id: "tool.select", label: "Select tool", def: "V" },
        { group: "Tools", id: "tool.rect", label: "Rectangle tool", def: "R" },
        { group: "Tools", id: "tool.ellipse", label: "Ellipse tool", def: "E" },
        { group: "Tools", id: "tool.line", label: "Line tool", def: "L" },
        { group: "Tools", id: "tool.pen", label: "Pen tool", def: "P" },
        { group: "Tools", id: "tool.node", label: "Node tool", def: "A" },
        { group: "Tools", id: "tool.text", label: "Text tool", def: "T" },
        { group: "Tools", id: "tool.textpath", label: "Text on path tool", def: "Shift+T" },
        { group: "Tools", id: "tool.shadow", label: "Shadow tool", def: "Shift+W" },
        { group: "Tools", id: "tool.gradient", label: "Gradient tool", def: "F" },
        { group: "Tools", id: "tool.hand", label: "Hand tool", def: "H" },
        { group: "Tools", id: "tool.zoom", label: "Zoom tool", def: "Z" },
        { group: "Tools", id: "node.smooth", label: "Smooth or corner node (Node tool)", def: "C" },
        { group: "Tools", id: "color.wheel", label: "Colour wheel", def: "Q" }
    ]

    readonly property var byId: {
        var m = ({})
        for (var i = 0; i < commands.length; ++i) m[commands[i].id] = commands[i]
        return m
    }

    // The key now bound to a command ("" for none).
    function seq(id) {
        var c = byId[id]
        if (c === undefined) return ""
        var o = overrides[id]
        return (typeof o === "string") ? o : c.def
    }
    function isDefault(id) { return seq(id) === byId[id].def }
    function changedCount() { return Object.keys(overrides).length }

    // The command that uses `key`, other than `except` ("" if none).
    function owner(key, except) {
        if (key === "") return ""
        for (var i = 0; i < commands.length; ++i)
            if (commands[i].id !== except && seq(commands[i].id) === key) return commands[i].id
        return ""
    }

    function store(o) {
        overrides = o
        modified(JSON.stringify(o))
    }
    function copyOverrides() {
        var o = ({})
        for (var k in overrides) o[k] = overrides[k]
        return o
    }

    // Give `key` to a command. A command that had the same key loses it. Returns the label of that
    // command, or "" if there was no clash.
    function assign(id, key) {
        var o = copyOverrides()
        var taken = owner(key, id)
        if (taken !== "") o[taken] = ""
        if (key === byId[id].def) delete o[id]; else o[id] = key
        store(o)
        return taken === "" ? "" : byId[taken].label
    }
    function reset(id) {
        // Restoring the default may take the key back from a command that was given it meanwhile.
        return assign(id, byId[id].def)
    }
    function resetAll() { store(({})) }

    // ---- Turning a key press into a key sequence ----

    function keyName(e) {
        var k = e.key
        if (k >= Qt.Key_A && k <= Qt.Key_Z) return String.fromCharCode(65 + k - Qt.Key_A)
        if (k >= Qt.Key_0 && k <= Qt.Key_9) return String.fromCharCode(48 + k - Qt.Key_0)
        if (k >= Qt.Key_F1 && k <= Qt.Key_F35) return "F" + (k - Qt.Key_F1 + 1)
        switch (k) {
        case Qt.Key_Left: return "Left"
        case Qt.Key_Right: return "Right"
        case Qt.Key_Up: return "Up"
        case Qt.Key_Down: return "Down"
        case Qt.Key_Home: return "Home"
        case Qt.Key_End: return "End"
        case Qt.Key_PageUp: return "PgUp"
        case Qt.Key_PageDown: return "PgDown"
        case Qt.Key_Insert: return "Ins"
        case Qt.Key_Delete: return "Del"
        case Qt.Key_Backspace: return "Backspace"
        case Qt.Key_Return: return "Return"
        case Qt.Key_Enter: return "Enter"
        case Qt.Key_Tab: case Qt.Key_Backtab: return "Tab"
        case Qt.Key_Space: return "Space"
        case Qt.Key_Plus: return "+"
        case Qt.Key_Minus: return "-"
        case Qt.Key_Equal: return "="
        case Qt.Key_Comma: return ","
        case Qt.Key_Period: return "."
        case Qt.Key_Slash: return "/"
        case Qt.Key_Backslash: return "\\"
        case Qt.Key_Semicolon: return ";"
        case Qt.Key_Apostrophe: return "'"
        case Qt.Key_BracketLeft: return "["
        case Qt.Key_BracketRight: return "]"
        case Qt.Key_QuoteLeft: return "`"
        }
        return ""
    }
    function isModifierKey(k) {
        return k === Qt.Key_Control || k === Qt.Key_Shift || k === Qt.Key_Alt || k === Qt.Key_Meta
               || k === Qt.Key_AltGr || k === Qt.Key_Super_L || k === Qt.Key_Super_R
               || k === Qt.Key_CapsLock || k === Qt.Key_NumLock
    }
    // The sequence for a key press, "" while only modifiers are down, or null for a key that cannot
    // be bound (for example a shifted symbol).
    function fromEvent(e) {
        if (isModifierKey(e.key)) return ""
        var name = keyName(e)
        if (name === "") return null
        var m = ""
        if (e.modifiers & Qt.ControlModifier) m += "Ctrl+"
        if (e.modifiers & Qt.AltModifier) m += "Alt+"
        if (e.modifiers & Qt.ShiftModifier) m += "Shift+"
        if (e.modifiers & Qt.MetaModifier) m += "Meta+"
        return m + name
    }
}
