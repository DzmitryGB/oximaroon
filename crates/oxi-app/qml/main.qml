import QtQuick
import QtCore
import QtQuick.Controls
import QtQuick.Dialogs
import QtQuick.Layouts
import QtQuick.Shapes
import com.oximaroon.app

ApplicationWindow {
    id: root
    width: 1280
    height: 800
    visible: true
    // Transparent until the first frame is drawn: before that the window shows whatever was left in
    // graphics memory. (Not on Wayland, where a window shows nothing until its first frame and the platform
    // cannot set a window's opacity.)
    opacity: Qt.platform.pluginName.indexOf("wayland") === 0 ? 1 : 0
    onFrameSwapped: if (opacity === 0) opacity = 1
    Timer { interval: 5000; running: true; onTriggered: root.opacity = 1 }
    title: (backend.filePath !== "" ? String(backend.filePath).split("/").pop() : "Untitled")
           + (backend.modified ? " *" : "") + " — Oximaroon"
    color: Theme.window
    // Every standard control, menu, dialog and tooltip takes its colours from here.
    palette {
        window: Theme.window; windowText: Theme.text
        base: Theme.field; text: Theme.text; alternateBase: Theme.surface
        button: Theme.surface; buttonText: Theme.text
        highlight: Theme.accent; highlightedText: Theme.textStrong
        light: Theme.surfaceHover; midlight: Theme.surfaceHover; mid: Theme.border; dark: Theme.border; shadow: "#000000"
        placeholderText: Theme.textDim; brightText: Theme.textStrong
        toolTipBase: "#101114"; toolTipText: Theme.text
        link: Theme.accentHover
    }

    // Under the radial menu the view can be scrolled and zoomed: always in the context menu, and in the colour
    // wheel when it is kept open (otherwise a click or a scroll there is the wheel's own).
    // The colour wheel previews on the drawing: the selection's handles step aside and its frame stands off.
    readonly property bool colourWheelUp: radial.open && radial.colourMode
    readonly property bool viewMoves: radial.open && (!radial.colourMode || radial.sticky)

    // The active tool: -1 select, 0 rectangle, 1 ellipse, 2 line, 3 hand, 4 zoom, 5 pen, 6 node, 7 text.
    // Interface settings, kept between sessions (and, for tests, under XDG_CONFIG_HOME).
    Settings {
        id: ui
        category: "ui"
        // Where the tool dock floats: "left" (the default), "right", "top" or "bottom".
        property string toolbarSide: "left"
        // Whether the width and height boxes keep the proportions (the chain between them).
        property bool keepProportions: false
        // Whether the rulers (and so the way to pull guides out of them) are shown.
        property bool showRulers: false
        // Whether the colour wheel stays up after a colour is picked (only Esc closes it).
        property bool wheelSticky: false
        // Changed key bindings, as JSON (see Keymap.qml); empty means all defaults.
        property string shortcuts: ""
        // Recovery snapshots: whether to keep them, and how often to look for something to save.
        property bool autosave: true
        property int autosaveSeconds: 3
        // Align to the page (true) or to the extent of the selection (false).
        property bool alignToPage: false
    }
    Keymap {
        id: keys
        stored: ui.shortcuts
        onModified: (json) => ui.shortcuts = json
    }
    // What the window was before fullscreen (windowed or maximised), so leaving fullscreen puts it back
    // the way it was instead of always un-maximising.
    property int beforeFullscreen: Window.Windowed
    function toggleFullscreen() {
        if (root.visibility === Window.FullScreen) {
            root.visibility = root.beforeFullscreen
        } else {
            root.beforeFullscreen = root.visibility === Window.Maximized ? Window.Maximized : Window.Windowed
            root.visibility = Window.FullScreen
        }
    }
    // True while the toolbars and panels are hidden (Tab).
    property bool chromeHidden: false
    // The colours most used in the document (at most five), shown as swatches in the status pill.
    property var usedColours: []
    property var scen: ({})             // state a scenario keeps from one tick to the next
    // The document's guides: [[1, x], [0, y], ...] (1 is a vertical line).
    readonly property var guideList: JSON.parse(backend.guidesJson)
    // The pointer over the canvas, in its coordinates (-1 when elsewhere), for the rulers' markers.
    property real hoverX: -1
    property real hoverY: -1
    function refreshUsedColours() { root.usedColours = JSON.parse(backend.documentColors()) }
    Connections {
        target: backend
        function onDocEpochChanged() { usedTimer.restart() }
        function onObjectCountChanged() { usedTimer.restart() }
    }
    Timer { id: usedTimer; interval: 120; onTriggered: root.refreshUsedColours() }
    // True while the keyboard is typing into a text box (the canvas's text, or a number box in a
    // card), where Tab must stay an ordinary key.
    // Whether `item` is one of the controls under the colour wheel.
    component CardSection: Column {
        id: cardSection
        property string title: ""
        property var entries: []        // {a: an Action, t: its label, done: true to close the menu}
        signal picked(var entry)
        width: parent ? parent.width : 0
        spacing: 4
        Label { visible: text !== ""; text: cardSection.title; color: cards.ink }
        Flow {
            width: parent.width
            spacing: 4
            Repeater {
                model: cardSection.entries
                delegate: CardButton {
                    required property var modelData
                    entry: modelData
                    onClicked: cardSection.picked(entry)
                }
            }
        }
    }
    // One group of the context menu's view strip: its name, then its buttons.
    component ViewGroup: Row {
        id: viewGroup
        property var group: ({ name: "", entries: [] })
        property bool measuring: false      // a hidden copy, only there to tell how wide the group is
        spacing: 4
        Label { text: viewGroup.group.name; color: cards.ink; height: 26; verticalAlignment: Text.AlignVCenter; rightPadding: 2 }
        Repeater {
            model: viewGroup.group.entries
            delegate: CardButton {
                required property var modelData
                entry: modelData
                objectName: viewGroup.measuring ? "" : "card:" + entry.t
                onClicked: cards.run(entry)
            }
        }
    }
    component CardButton: Button {
        id: entryButton
        property var entry: ({ a: null, t: "" })
        objectName: "card:" + entry.t
        // A picture where there is one (`icon`, or `align` for align and distribute), with
        // the words as its tooltip.
        readonly property bool pictured: entry.icon !== undefined || entry.align !== undefined
        text: entry.t
        implicitHeight: pictured ? 36 : 26
        implicitWidth: pictured ? 40 : implicitContentWidth + leftPadding + rightPadding
        leftPadding: pictured ? 0 : 9; rightPadding: pictured ? 0 : 9
        font.pixelSize: 12
        contentItem: Item {
            implicitWidth: entryButton.pictured ? 40 : words.implicitWidth
            Text {
                id: words
                anchors.centerIn: parent
                visible: !entryButton.pictured
                text: entryButton.text; font: entryButton.font
                color: entryButton.shade
            }
            CardIcon {
                anchors.centerIn: parent
                visible: entryButton.pictured
                ink: entryButton.shade
                kind: entryButton.entry.align !== undefined ? "align" + entryButton.entry.align
                      : entryButton.entry.icon !== undefined ? entryButton.entry.icon : ""
            }
        }
        ToolTip.visible: pictured && hovered
        ToolTip.delay: 400
        ToolTip.text: entry.t
        focusPolicy: Qt.NoFocus
        enabled: entry.a !== null && entry.a.enabled
        opacity: enabled ? 1 : 0.4     // the palette gives disabled buttons no look of their own
        readonly property bool toggle: entry.a !== null && entry.a.checkable
        // One object on its own always lines up with the page, so there the toggle shows as on.
        readonly property bool on: (toggle && (entry.a.checked || entry.forced === true))
                                   || (entry.state !== undefined && root.viewLit(entry.state))
        // Grey when it cannot be used (a toggle that is merely off keeps the darker blue).
        readonly property color shade: !enabled ? "#9aa0ab" : toggle && !on ? "#33668c" : cards.ink
        Rectangle { anchors.fill: parent; visible: entryButton.on; color: "transparent"; radius: 4; border.width: 2; border.color: cards.ink }
    }
    function inStrip(item) {
        // While the strip's dropdown is open the keyboard is in its popup, which is not under the strip.
        if (targetMenu.visible) return true
        for (; item; item = item.parent) if (item === strip || item === cards || item === history || item === targetMenu.contentItem) return true
        return false
    }
    function typingInText() {
        if (backend.textEditing) return true
        var f = root.activeFocusItem
        return !!f && f.cursorPosition !== undefined
    }
    // True while a number box (in a card) has the keyboard, where Escape means "put the
    // old number back", not "deselect".
    function inNumberBox() {
        var f = root.activeFocusItem
        return !backend.textEditing && !!f && f.cursorPosition !== undefined
    }
    property int activeTool: -1
    // Delete removes the selected objects, except while the node tool has an anchor selected
    // (it removes that) or the pen has a path half drawn (Backspace removes its last anchor).
    readonly property bool deleteObjects: backend.selectionCount > 0 && !(activeTool === 6 && backend.nodeSelected)
    // Leaving the pen tool with a path half drawn keeps what was drawn.
    Connections {
        target: backend
        function onBusyChanged() { if (!backend.busy) root.flushShadowBlur() }
    }
    onActiveToolChanged: {
        // The Shadow tool with a shape selected: it gets a small shadow to start from, if it has none.
        if (activeTool === 30 && backend.selectionCount > 0 && !backend.shadowOn) backend.applyShadowOn(true)
        // A tool that draws new objects works on the whole drawing, not inside an entered group.
        // (Node, text and gradient edit what is in the group, so they keep it.)
        if (backend.inGroup && (activeTool === 5 || (activeTool >= 0 && activeTool <= 2) || (activeTool >= 10 && activeTool <= 21))) backend.leaveGroup()
        if (activeTool !== 5 && backend.penSvg !== "") backend.penFinish()
        if (activeTool !== 6) backend.nodeExit()
        else backend.nodeEnter()     // a selected path is ready to edit, no extra click needed
        if (activeTool !== 7 && activeTool !== 9) backend.textExit()
        // The text-on-path tool puts text along the selected shape's outline; with nothing to put it
        // on, a curve is drawn first (the pen), and the text follows it.
        if (activeTool !== 5 && activeTool !== 9) { root.penForLabel = false; backend.penForLabel(false) }
        if (activeTool === 9 && backend.labelToolEnter() === 0) root.startCurve()
    }
    // The pen is drawing a line for text to follow (the text-on-path tool).
    property bool penForLabel: false
    function startCurve() {
        penForLabel = true
        backend.penForLabel(true)
        activeTool = 5
    }
    // Once the curve is done its label is being edited: on to the text-on-path tool.
    Connections {
        target: backend
        function onTextEditingChanged() {
            if (root.penForLabel && backend.textEditing) { root.penForLabel = false; root.activeTool = 9 }
        }
    }
    // The text-on-path tool's handles (see the label overlay): where the text starts on the outline,
    // and the one that sets how far off the line it sits, drawn labelGapPx beyond it.
    readonly property var labelInfo: backend.labelHandles === "" ? null : JSON.parse(backend.labelHandles)
    readonly property real labelGapPx: 24
    readonly property real labelOffsetShiftPx: 14
    function labelStartScreen() {
        var i = labelInfo
        return Qt.point(i.p[0] * canvas.scale - canvas.panX / canvas.dpr, i.p[1] * canvas.scale - canvas.panY / canvas.dpr)
    }
    // Where the text ends on the line: the offset handle sits beside its last letter.
    function labelEndScreen() {
        var i = labelInfo
        return Qt.point(i.end[0] * canvas.scale - canvas.panX / canvas.dpr, i.end[1] * canvas.scale - canvas.panY / canvas.dpr)
    }
    function labelOffsetScreen() {
        var i = labelInfo, q = labelEndScreen()
        var r = i.dist * canvas.scale + labelGapPx
        var t = labelOffsetShiftPx
        return Qt.point(q.x + i.eup[0] * r - i.eup[1] * t, q.y + i.eup[1] * r + i.eup[0] * t)
    }
    // 0 the start handle, 1 the offset handle, -1 neither, for a screen point.
    function labelHandleAt(x, y) {
        if (!labelInfo) return -1
        var o = labelOffsetScreen(), s = labelStartScreen()
        if (Math.hypot(x - o.x, y - o.y) <= 10) return 1
        if (Math.hypot(x - s.x, y - s.y) <= 10) return 0
        return -1
    }
    // Where the corner-radius handle of the selected rectangle is, in world space, or null. The
    // sum only lists what the position depends on, so the binding is re-evaluated when any of it changes.
    readonly property var radiusPos: {
        var dep = backend.cornerRadius + backend.selX + backend.selY + backend.selW + backend.selH
                  + backend.selectionCount + backend.objectCount + canvas.scale
        var s = backend.radiusHandle(canvas.scale)
        return s === "" ? null : JSON.parse(s)
    }
    // Keys for the text being edited, from the key handler on the canvas. See Backend::text_key.
    function textKey(e) {
        var ctrl = (e.modifiers & Qt.ControlModifier) !== 0
        var flags = (e.modifiers & Qt.ShiftModifier) ? 1 : 0
        var k = -1
        switch (e.key) {
        case Qt.Key_Backspace: k = 1; break
        case Qt.Key_Delete: k = 2; break
        case Qt.Key_Left: k = ctrl ? 5 : 3; break
        case Qt.Key_Right: k = ctrl ? 6 : 4; break
        case Qt.Key_Up: k = 7; break
        case Qt.Key_Down: k = 8; break
        case Qt.Key_Home: k = ctrl ? 11 : 9; break
        case Qt.Key_End: k = ctrl ? 12 : 10; break
        case Qt.Key_Return: case Qt.Key_Enter: k = 13; break
        case Qt.Key_Escape: k = 15; break
        }
        e.accepted = true
        if (ctrl && e.key === Qt.Key_A) { backend.textKey(14, "", 0); return }
        // Bold, italic and underline switch on or off for what is selected (or typed next).
        if (ctrl && (e.key === Qt.Key_Period || e.key === Qt.Key_Comma)) {
            var cb = backend.textStyle === "" ? {} : JSON.parse(backend.textStyle)
            var want = e.key === Qt.Key_Period ? "super" : "sub"
            backend.textSetStyle(JSON.stringify({ baseline: cb.baseline === want ? "normal" : want }))
            return
        }
        if (ctrl && (e.key === Qt.Key_B || e.key === Qt.Key_I || e.key === Qt.Key_U)) {
            var cur = backend.textStyle === "" ? {} : JSON.parse(backend.textStyle)
            if (e.key === Qt.Key_B) backend.textSetStyle(JSON.stringify({ weight: cur.weight >= 600 ? 400 : 700 }))
            else if (e.key === Qt.Key_I) backend.textSetStyle(JSON.stringify({ italic: cur.italic !== true }))
            else backend.textSetStyle(JSON.stringify({ underline: cur.underline !== true }))
            return
        }
        if (ctrl && (e.key === Qt.Key_C || e.key === Qt.Key_X)) {
            var sel = backend.textSelectedText()
            if (sel !== "") {
                clipboard.setPlainText(sel)
                if (e.key === Qt.Key_X) backend.textKey(1, "", 0)
            }
            return
        }
        if (ctrl && e.key === Qt.Key_V) {
            var t = clipboard.plainText()
            if (t !== "") backend.textKey(0, t, 0)
            return
        }
        if (k >= 0) { backend.textKey(k, "", flags); return }
        if (!ctrl && e.text.length > 0) backend.textKey(0, e.text, 0)
    }
    readonly property bool wheelLog: backend.logWheel()
    // Space held: the hand tool, whatever tool is active.
    property bool spaceDown: false
    // Alt is held: it flips the proportion lock for a scale-handle drag, and the status pill shows that.
    property bool altDown: false
    // The blur the Shadow tool's slider was moved to while tiles were still being drawn: it is made when
    // they are done, as the handle's own moves are (every step cancels the tiles being drawn).
    property var blurPending: null
    property var darkPending: null
    function setShadowBlur(v) {
        if (backend.busy) { blurPending = v; return }
        blurPending = null
        backend.applyShadowBlur(v)
    }
    function setShadowDark(v) {
        if (backend.busy) { darkPending = v; return }
        darkPending = null
        backend.applyShadowOpacity(v)
    }
    function flushShadowBlur() {
        if (blurPending !== null) { var b = blurPending; blurPending = null; backend.applyShadowBlur(b) }
        if (darkPending !== null) { var d = darkPending; darkPending = null; backend.applyShadowOpacity(d) }
    }
    property var scPoint: [0, 0]       // a scenario's point, kept between its steps

    // View commands.
    // The zoom Fit last chose (the Fit chip is lit while the zoom is still that).
    property real fitScale: -1
    // Which of the fits chose it ("all", "page", "pages"), so the view bar lights only that one.
    property string fitKind: ""
    // Whether a view-bar entry that is a state and not a switch is on: bars hidden, full screen, and the
    // zoom the last Fit, Page or All pages chose (or 100%) while the zoom is still that.
    function viewLit(state) {
        switch (state) {
        case "chrome": return root.chromeHidden
        case "fullscreen": return root.visibility === Window.FullScreen
        case "actual": return canvas.zoomIndex === 0
        case "all": case "page": case "pages":
            return root.fitKind === state && root.fitScale > 0 && Math.abs(canvas.scale - root.fitScale) < 1e-9
        }
        return false
    }
    function fitAll() {
        var r = backend.contentBounds()
        if (r.width > 0 || r.height > 0) {
            canvas.zoomToRect(r.x, r.y, r.x + r.width, r.y + r.height, 40)
            root.fitScale = canvas.scale
            root.fitKind = "all"
        } else {
            fitPage()
        }
    }
    // Show the whole page (an empty document has nothing else to fit).
    function fitPage() {
        if (canvas.width < 1 || canvas.height < 1 || backend.pageW <= 0) return
        canvas.zoomToRect(0, backend.pageY, backend.pageW, backend.pageY + backend.pageH, 40)
        root.fitScale = canvas.scale
        root.fitKind = "page"
    }
    // Show all of the pages, one below another.
    function fitAllPages() {
        if (canvas.width < 1 || canvas.height < 1 || backend.pageW <= 0) return
        var last = (backend.pageCount - 1) * (backend.pageH + 48)
        canvas.zoomToRect(0, 0, backend.pageW, last + backend.pageH, 40)
        root.fitScale = canvas.scale
        root.fitKind = "pages"
    }
    function zoomSelection() {
        if (backend.selectionCount > 0)
            canvas.zoomToRect(backend.selX, backend.selY, backend.selX + backend.selW, backend.selY + backend.selH, 40)
    }
    function actualSize() { canvas.zoomAt(-canvas.zoomIndex, canvas.width / 2, canvas.height / 2) }

    Backend {
        id: backend
    }

    // ---- File handling -------------------------------------------------------------
    property var pendingAction: null        // what to do once unsaved changes are dealt with
    property bool closeConfirmed: false
    property string errorText: ""

    function urlToPath(url) { return decodeURIComponent(String(url).replace(/^file:\/\//, "")) }
    Clipboard { id: clipboard }

    // Copy (or cut) the selection to the system clipboard in several formats: Oximaroon's own, SVG
    // (also as text) and PNG, so other programs can take what suits them.
    function copySelection(cut) {
        if (backend.prepareCopy(cut) === 0) return false
        clipboard.set(backend.clipNative(), backend.clipSvg(), backend.clipPng())
        if (cut) backend.deleteSelection()
        return true
    }

    // Paste whatever the clipboard holds: Oximaroon objects, else SVG (a vector format, or SVG text).
    function pasteClipboard(inPlace) {
        var err = ""
        var own = clipboard.text("application/x-oximaroon-clip")
        if (own !== "") {
            err = backend.paste(own, inPlace)
        } else {
            var svg = clipboard.text("image/svg+xml")
            if (svg === "") {
                var t = clipboard.plainText()
                if (t.indexOf("<svg") >= 0) svg = t
            }
            if (svg !== "") {
                err = backend.pasteSvg(svg)
                if (err === "") showImportNotes("the pasted SVG")
            } else if (clipboard.hasImage()) {
                var png = clipboard.imagePng()
                err = png === "" ? "The clipboard picture could not be read"
                                 : backend.placeImageData(png, "Pasted picture", false, 0, 0)
            }
        }
        if (err !== "") showError(err)
    }

    function showImportNotes(name) {
        if (backend.importNotes === "") return
        importDialog.file = name
        importDialog.open()
    }

    // Import an SVG; if parts of it could not be reproduced exactly, list them.
    function importSvgFile(path) {
        var err = backend.importSvg(path)
        if (err !== "") { showError(err); return }
        showImportNotes(path.replace(/^.*\//, ""))
    }
    // Place a PNG or JPEG as a picture in the middle of the view.
    function placeImageFile(path) {
        var err = backend.placeImage(path)
        if (err !== "") showError(err)
    }
    // Dropped files: pictures are placed where they were dropped, SVG and documents open as usual.
    function dropFiles(urls, x, y) {
        for (var i = 0; i < urls.length; i++) {
            var path = urlToPath(urls[i])
            var low = path.toLowerCase()
            if (/\.(png|jpe?g)$/.test(low)) {
                var err = backend.placeImageAt(path, canvas.worldX(x), canvas.worldY(y))
                if (err !== "") { showError(err); return }
            } else if (/\.svgz?$/.test(low)) {
                importSvgFile(path)
            } else if (/\.pdf$/.test(low)) {
                importPdfFile(path)
            } else if (/\.pptx$/.test(low)) {
                importPptxFile(path)
            } else if (/\.oxm$/.test(low)) {
                openPath(path)
            } else {
                showError("Don't know how to open " + path.replace(/^.*\//, ""))
                return
            }
        }
    }
    // Import a PDF: ask which pages to take and whether to keep the text as text (even for one page,
    // so that choice is always there).
    function importPdfFile(path) {
        var info = backend.pdfPageInfo(path)
        if (info.indexOf("error:") === 0) { showError(info.substring(6).trim()); return }
        var lines = info.split("\n")
        pdfPages.clear()
        for (var i = 0; i < lines.length; i++) pdfPages.append({ size: lines[i], on: i === 0 })
        pdfPagesDialog.path = path
        pdfPagesDialog.open()
    }
    function runPdfImport(path, pages, text) {
        if (pages === "") return
        var err = backend.importPdf(path, pages, text)
        if (err !== "") { showError(err); return }
        fitPage()
        showImportNotes(path.replace(/^.*\//, ""))
    }
    // Import a PPTX template: show a picture of each of its designs and ask which one to start from.
    function importPptxFile(path) {
        designDialog.mode = "import"
        designDialog.path = path
        designDialog.open()
    }
    function runPptxImport(path, layoutIndex) {
        var err = backend.importPptxLayout(path, layoutIndex)
        if (err !== "") { showError(err); return }
        fitPage()
        showImportNotes(path.replace(/^.*\//, ""))
    }
    function showError(msg) { errorText = msg; errorDialog.open() }
    // Save to the current file. Returns false if there was none (the Save As dialog opens) or it failed.
    function save() {
        if (backend.filePath === "") { saveDialog.open(); return false }
        var err = backend.saveFile(backend.filePath)
        if (err !== "") { showError(err); return false }
        return true
    }
    // Run `action` now, or after the user has saved or discarded unsaved changes.
    function confirmDiscard(action) {
        if (!backend.modified) { action(); return }
        pendingAction = action
        discardDialog.open()
    }
    function saveThen(action) {
        if (backend.filePath !== "") { if (save()) action() }
        else { saveDialog.after = action; saveDialog.open() }
    }
    // At the start: bring back the tabs the last session left, else show the empty page; then open the
    // file named on the command line and offer what a crash left behind.
    function startDocuments() {
        if (backend.restoreSession() > 0) fitRestoredTabs()
        else fitPage()
        openFromCommandLine()
        checkRecovery()
    }
    // Each restored tab gets the whole drawing in view (the views are not kept between sessions).
    function fitRestoredTabs() {
        var shown = backend.tabIndex
        for (var i = 0; i < tabList.length; i++) { backend.switchTab(i); fitAll() }
        backend.switchTab(shown)
    }
    // `oximaroon file.oxm` (and a double click in the file manager) opens that document.
    function openFromCommandLine() {
        var args = Qt.application.arguments
        for (var i = 1; i < args.length; ++i) {
            if (args[i] !== "" && args[i].charAt(0) !== "-") { openPath(args[i]); return }
        }
    }
    function openPath(path) {
        // A file that is already open is only shown (its view stays as it was).
        var had = tabList.some(function(t) { return t.path === path })
        var err = backend.openFile(path)
        if (err !== "") showError(err)
        else if (!had) fitAll()
    }

    // ---- Tabs: the open documents ---------------------------------------------------
    readonly property var tabList: JSON.parse(backend.tabsJson)
    // Where each document was looking (zoom and pan) when it was last left, by tab id; the canvas
    // holds only the view of the one shown.
    property var tabViews: ({})
    property int shownTabId: -1
    Connections {
        target: backend
        function onTabsJsonChanged() {
            var list = root.tabList, now = -1, ids = {}
            for (var i = 0; i < list.length; i++) {
                ids[list[i].id] = true
                if (list[i].active) now = list[i].id
            }
            // This runs inside the backend call that changed the tab, before the canvas moves, so the
            // canvas still has the view of the tab that was shown.
            if (now !== root.shownTabId && root.shownTabId >= 0 && ids[root.shownTabId])
                root.tabViews[root.shownTabId] = { x: canvas.panX, y: canvas.panY, z: canvas.zoomIndex }
            for (var k in root.tabViews) if (!ids[k]) delete root.tabViews[k]
            if (now === root.shownTabId) return
            root.shownTabId = now
            var v = root.tabViews[now]
            if (v) canvas.setView(v.x, v.y, v.z)
        }
    }
    function showTab(i) {
        backend.switchTab(i)
        tool.forceActiveFocus()
    }
    // Close tab `i`; one with unsaved changes is shown first and asked about.
    function closeTabAt(i) {
        if (i < 0 || i >= tabList.length) return
        var last = tabList.length === 1
        function close() {
            backend.closeTab(backend.tabIndex)
            if (last) fitPage()
            tool.forceActiveFocus()
        }
        if (!tabList[i].modified) { backend.closeTab(i); if (last) fitPage(); return }
        backend.switchTab(i)
        confirmDiscard(close)
    }
    function anyModified() { return tabList.some(function(t) { return t.modified }) }
    // Leaving the program: go through the documents with unsaved changes one by one.
    function closeNextModified() {
        for (var i = 0; i < tabList.length; i++) {
            if (!tabList[i].modified) continue
            backend.switchTab(i)
            confirmDiscard(function() { backend.closeTab(backend.tabIndex); closeNextModified() })
            return
        }
        closeConfirmed = true
        root.close()
    }
    // Leaving keeps every open document for the next start (a snapshot for each one with unsaved
    // changes), so nothing is asked. Only when snapshots are switched off, or cannot be written, are
    // the unsaved documents asked about one by one.
    onClosing: (close) => {
        if (closeConfirmed) return
        if (ui.autosave && backend.saveSession()) {
            skipRecoveryClear = true
            return
        }
        if (anyModified()) {
            close.accepted = false
            closeNextModified()
        }
    }

    FileDialog {
        id: openDialog
        title: "Open"
        fileMode: FileDialog.OpenFile
        nameFilters: ["Oximaroon documents (*.oxm)", "All files (*)"]
        onAccepted: root.openPath(root.urlToPath(selectedFile))
    }
    FileDialog {
        id: importSvgDialog
        title: "Import SVG"
        fileMode: FileDialog.OpenFile
        nameFilters: ["SVG images (*.svg *.svgz)", "All files (*)"]
        onAccepted: root.importSvgFile(root.urlToPath(selectedFile))
    }
    FileDialog {
        id: placeImageDialog
        title: "Place image"
        fileMode: FileDialog.OpenFiles
        nameFilters: ["Pictures (*.png *.jpg *.jpeg)", "All files (*)"]
        onAccepted: {
            for (var i = 0; i < selectedFiles.length; i++) root.placeImageFile(root.urlToPath(selectedFiles[i]))
        }
    }
    FileDialog {
        id: importPdfDialog
        title: "Import PDF"
        fileMode: FileDialog.OpenFile
        nameFilters: ["PDF documents (*.pdf)", "All files (*)"]
        onAccepted: root.importPdfFile(root.urlToPath(selectedFile))
    }
    FileDialog {
        id: importPptxDialog
        title: "Import PPTX Template"
        fileMode: FileDialog.OpenFile
        nameFilters: ["PowerPoint templates (*.pptx)", "All files (*)"]
        onAccepted: root.importPptxFile(root.urlToPath(selectedFile))
    }
    ListModel { id: pdfPages }
    Dialog {
        id: pdfPagesDialog
        title: "Import PDF pages"
        modal: true
        // Only OK, Cancel or Escape close it: a stray click outside must not lose the choice of pages.
        closePolicy: Popup.CloseOnEscape
        anchors.centerIn: parent
        standardButtons: Dialog.Ok | Dialog.Cancel
        property string path: ""
        function chosen() {
            var out = []
            for (var i = 0; i < pdfPages.count; i++) if (pdfPages.get(i).on) out.push(i + 1)
            return out.join(",")
        }
        function setAll(v) { for (var i = 0; i < pdfPages.count; i++) pdfPages.setProperty(i, "on", v) }
        onAccepted: root.runPdfImport(path, chosen(), keepText.checked)
        ColumnLayout {
            spacing: 6
            RowLayout {
                Label { text: pdfPages.count === 1 ? "1 page." : pdfPages.count + " pages. Pick the ones to import:"; Layout.fillWidth: true }
                Button { text: "All"; onClicked: pdfPagesDialog.setAll(true) }
                Button { text: "None"; onClicked: pdfPagesDialog.setAll(false) }
            }
            ListView {
                Layout.preferredWidth: 380
                Layout.preferredHeight: Math.min(300, contentHeight)
                clip: true
                model: pdfPages
                delegate: Check {
                    text: "Page " + (index + 1) + "     " + size + " px"
                    checked: on
                    onToggled: pdfPages.setProperty(index, "on", checked)
                }
            }
            Check {
                id: keepText
                text: "Keep text as text"
                checked: true
            }
            Label {
                Layout.preferredWidth: 380
                wrapMode: Text.WordWrap
                text: "Text goes into the default font, sized to be about as wide as the PDF's, and lines that make a paragraph become one text, so letter shapes differ from the PDF. Text the PDF gives no characters for stays as outlines. Switch this off for an exact copy of the page."
                color: Theme.textDim
            }
            Label {
                Layout.preferredWidth: 380
                wrapMode: Text.WordWrap
                text: "Each page becomes a page of the document: an empty document takes the PDF's size, any other gets them after its last page."
                color: Theme.textDim
            }
        }
    }
    // Pictures of a template's slide designs, to choose from: when importing a .pptx template
    // (mode "import": pick the one to start from) and for the current page (mode "page": switch it).
    // A new page starts with the design of the page before it.
    Dialog {
        id: designDialog
        title: mode === "import" ? "Import PPTX template: choose a design to start from" : "Page Design"
        modal: true
        // Only a choice, Cancel/Close or Escape closes it: a stray click outside must not lose it.
        closePolicy: Popup.CloseOnEscape
        anchors.centerIn: parent
        width: Math.min(root.width - 80, 820)
        height: Math.min(root.height - 80, 560)
        standardButtons: mode === "import" ? Dialog.Cancel : Dialog.Close
        property string mode: "page"
        property string path: ""
        property var designs: []
        property int current: -1
        onAboutToShow: {
            designs = []
            current = mode === "import" ? -1 : backend.pageDesign()
            var json = mode === "import" ? backend.pptxDesigns(path, 300) : backend.templateDesigns(300)
            if (json.indexOf("error:") === 0) { root.showError(json.substring(6).trim()); Qt.callLater(close); return }
            designs = JSON.parse(json)
        }
        ScrollView {
            anchors.fill: parent
            clip: true
            contentWidth: availableWidth
            Label {
                visible: designDialog.designs.length === 0
                text: "This document has no template designs. Import a PPTX template to get some."
                color: Theme.textDim
            }
            Flow {
                width: parent.width
                spacing: 12
                Repeater {
                    model: designDialog.designs
                    delegate: Rectangle {
                        width: 220; height: img.height + nameLabel.height + 20
                        radius: 4
                        color: area.containsMouse ? Theme.surfaceHover : Theme.surface
                        border.width: index === designDialog.current ? 2 : 1
                        border.color: index === designDialog.current ? Theme.accent : Theme.border
                        Image {
                            id: img
                            x: 10; y: 10
                            width: 200
                            height: sourceSize.width > 0 ? Math.round(200 * sourceSize.height / sourceSize.width) : 112
                            source: modelData.image
                            fillMode: Image.PreserveAspectFit
                        }
                        Label {
                            id: nameLabel
                            x: 10; y: img.height + 14
                            width: 200
                            text: modelData.name
                            elide: Text.ElideRight
                            color: Theme.text
                        }
                        MouseArea {
                            id: area
                            anchors.fill: parent
                            hoverEnabled: true
                            onClicked: {
                                designDialog.close()
                                if (designDialog.mode === "import") root.runPptxImport(designDialog.path, index)
                                else { backend.setPageDesign(index); root.fitPage() }
                            }
                        }
                    }
                }
            }
        }
    }
    Dialog {
        id: svgOptions
        closePolicy: Popup.CloseOnEscape    // a click outside must not lose what was entered
        title: "Export as SVG"
        modal: true
        anchors.centerIn: parent
        standardButtons: Dialog.Ok | Dialog.Cancel
        property int area: 0     // 0 every page, 1 the current page, 2 the selection
        // With one page there is no difference between "every page" and "the page".
        readonly property var codes: (backend.pageCount > 1 ? [0, 1] : [0]).concat(backend.selectionCount > 0 ? [2] : [])
        onAboutToShow: { area = 0; svgAreaBox.currentIndex = 0 }
        onAccepted: exportDialog.open()
        ColumnLayout {
            spacing: 10
            RowLayout {
                Label { text: "Export" }
                ComboBox {
                    id: svgAreaBox
                    implicitWidth: 180
                    model: svgOptions.codes.map(function(c) {
                        return c === 2 ? "Selection" : c === 1 ? "Page " + (backend.pageIndex + 1)
                                                               : (backend.pageCount > 1 ? "All pages" : "Page")
                    })
                    onActivated: svgOptions.area = svgOptions.codes[currentIndex]
                }
            }
            Label {
                text: svgOptions.area === 2 ? "Just the selected objects, as big as they are."
                    : "At the page size, with the objects that touch it; what sticks out is cropped."
                color: Theme.textDim
            }
        }
    }
    FileDialog {
        id: exportDialog
        title: "Export as SVG"
        fileMode: FileDialog.SaveFile
        nameFilters: ["SVG images (*.svg)", "All files (*)"]
        onAccepted: {
            var p = root.urlToPath(selectedFile)
            if (!/\.[^\/]+$/.test(p)) p += ".svg"
            var err = backend.exportSvg(p, svgOptions.area)
            if (err !== "") root.showError(err)
        }
    }
    FileDialog {
        id: exportPptxDialog
        title: "Export as PPTX"
        fileMode: FileDialog.SaveFile
        nameFilters: ["PowerPoint presentations (*.pptx)", "All files (*)"]
        onAccepted: {
            var p = root.urlToPath(selectedFile)
            if (!/\.[^\/]+$/.test(p)) p += ".pptx"
            var err = backend.exportPptx(p)
            if (err !== "") root.showError(err)
        }
    }
    FileDialog {
        id: saveDialog
        title: "Save As"
        fileMode: FileDialog.SaveFile
        nameFilters: ["Oximaroon documents (*.oxm)", "All files (*)"]
        property var after: null
        onAccepted: {
            var p = root.urlToPath(selectedFile)
            if (!/\.[^\/]+$/.test(p)) p += ".oxm"
            var err = backend.saveFile(p)
            if (err !== "") { root.showError(err); after = null; return }
            if (after) { var a = after; after = null; a() }
        }
        onRejected: after = null
    }
    PreferencesDialog { id: prefsDialog; prefs: ui; keymap: keys }
    Dialog {
        id: discardDialog
        closePolicy: Popup.CloseOnEscape    // a click outside must not lose what was entered
        title: "Unsaved changes"
        modal: true
        anchors.centerIn: parent
        standardButtons: Dialog.Save | Dialog.Discard | Dialog.Cancel
        Label { text: "The document has unsaved changes." }
        // What follows runs after the dialog has finished closing, since it may ask again (the next
        // unsaved document when leaving) and the dialog closes itself once these handlers return.
        onAccepted: { var a = root.pendingAction; root.pendingAction = null; Qt.callLater(function() { root.saveThen(a) }) }
        onDiscarded: { var a = root.pendingAction; root.pendingAction = null; close(); if (a) Qt.callLater(a) }
        onRejected: root.pendingAction = null
    }
    // Work left behind by a session that crashed or was killed: restore one, or throw it away.
    property var recoveryList: []
    property bool skipRecoveryClear: false
    function checkRecovery() {
        recoveryList = JSON.parse(backend.recoveryEntries())
        if (recoveryList.length > 0) recoveryDialog.open()
    }
    Dialog {
        id: recoveryDialog
        closePolicy: Popup.CloseOnEscape    // a click outside must not lose what was entered
        objectName: "recoveryDialog"
        title: "Recover unsaved work"
        modal: true
        anchors.centerIn: parent
        standardButtons: Dialog.Close
        Column {
            spacing: 10
            width: 420
            Label {
                width: parent.width; wrapMode: Text.Wrap
                text: "Oximaroon did not close properly. This work was saved automatically:"
            }
            Repeater {
                model: root.recoveryList
                delegate: Row {
                    required property var modelData
                    spacing: 10
                    width: 420
                    Column {
                        width: 420 - 2 * 84 - 20
                        anchors.verticalCenter: parent.verticalCenter
                        Label { text: modelData.name; font.bold: true; elide: Text.ElideMiddle; width: parent.width }
                        Label {
                            opacity: 0.7; elide: Text.ElideRight; width: parent.width
                            text: new Date(modelData.savedAt * 1000).toLocaleString(Qt.locale(), Locale.ShortFormat)
                                  + " · " + Math.max(1, Math.round(modelData.bytes / 1024)) + " KB"
                        }
                    }
                    Button {
                        objectName: "recoverRestore"
                        width: 84; text: "Restore"; highlighted: true
                        onClicked: {
                            var err = backend.restoreRecovery(modelData.id)
                            if (err !== "") { root.showError(err); return }
                            root.fitAll()
                            // Other documents may be waiting: the dialog stays until the list is empty.
                            // (Emptying the list removes this row, so nothing may use it afterwards.)
                            var left = JSON.parse(backend.recoveryEntries())
                            if (left.length === 0) recoveryDialog.close()
                            root.recoveryList = left
                        }
                    }
                    Button {
                        objectName: "recoverDiscard"
                        width: 84; text: "Discard"
                        onClicked: {
                            backend.discardRecovery(modelData.id)
                            var left = JSON.parse(backend.recoveryEntries())
                            if (left.length === 0) recoveryDialog.close()
                            root.recoveryList = left
                        }
                    }
                }
            }
            Label {
                width: parent.width; wrapMode: Text.Wrap; opacity: 0.7
                visible: root.recoveryList.length > 1
                text: "Each one you restore opens in a tab; the others stay until you restore or discard them."
            }
        }
    }
    // Every few seconds (waiting for a pause in editing), keep a snapshot of unsaved work where a crash
    // cannot reach it.
    Timer {
        id: autosaveTimer
        interval: Math.max(1, ui.autosaveSeconds) * 1000
        repeat: true
        running: ui.autosave
        onTriggered: backend.autosave(false)
    }
    Component.onDestruction: { if (!skipRecoveryClear) backend.clearRecovery() }

    Dialog {
        id: errorDialog
        closePolicy: Popup.CloseOnEscape    // a click outside must not lose what was entered
        title: "Oximaroon"
        modal: true
        anchors.centerIn: parent
        standardButtons: Dialog.Ok
        Label { text: root.errorText; wrapMode: Text.Wrap; width: 360 }
    }

    // Document setup: the page size (a preset or custom), its orientation and the unit sizes are shown in.
    Dialog {
        id: docSetup
        closePolicy: Popup.CloseOnEscape    // a click outside must not lose what was entered
        title: "Document setup"
        modal: true
        anchors.centerIn: parent
        standardButtons: Dialog.Ok | Dialog.Cancel
        // Preset sizes in millimetres, portrait.
        readonly property var presets: [["A5", 148, 210], ["A4", 210, 297], ["A3", 297, 420], ["A2", 420, 594],
                                        ["Letter", 215.9, 279.4], ["Legal", 215.9, 355.6], ["Tabloid", 279.4, 431.8]]
        property int unit: 1
        property real w: 210
        property real h: 297
        function fmt(v) { return String(Math.round(v * 100) / 100) }
        function show() {
            wField.text = fmt(w); hField.text = fmt(h)
            unitBox.currentIndex = unit
            orientBox.currentIndex = w > h ? 1 : 0
            // The preset that matches this size, else Custom.
            var mm = backend.unitPx(unit) / backend.unitPx(1)
            var a = Math.min(w, h) * mm, b = Math.max(w, h) * mm
            var idx = presets.length
            for (var i = 0; i < presets.length; i++)
                if (Math.abs(presets[i][1] - a) < 0.1 && Math.abs(presets[i][2] - b) < 0.1) { idx = i; break }
            presetBox.currentIndex = idx
        }
        onAboutToShow: {
            unit = backend.pageUnit
            w = backend.pageW / backend.unitPx(unit)
            h = backend.pageH / backend.unitPx(unit)
            show()
        }
        onAccepted: {
            if (w > 0 && h > 0) {
                var before = backend.pageW + "x" + backend.pageH
                backend.setPage(w, h, unit)
                if (backend.pageW + "x" + backend.pageH !== before) root.fitPage()
            }
        }
        GridLayout {
            columns: 2
            columnSpacing: 12
            rowSpacing: 8
            Label { text: "Page size" }
            ComboBox {
                id: presetBox
                implicitWidth: 160
                model: ["A5", "A4", "A3", "A2", "Letter", "Legal", "Tabloid", "Custom"]
                onActivated: {
                    if (currentIndex >= docSetup.presets.length) return
                    var p = docSetup.presets[currentIndex]
                    var k = backend.unitPx(1) / backend.unitPx(docSetup.unit)
                    var landscape = orientBox.currentIndex === 1
                    docSetup.w = (landscape ? p[2] : p[1]) * k
                    docSetup.h = (landscape ? p[1] : p[2]) * k
                    docSetup.show()
                }
            }
            Label { text: "Orientation" }
            ComboBox {
                id: orientBox
                implicitWidth: 160
                model: ["Portrait", "Landscape"]
                onActivated: {
                    if ((docSetup.w > docSetup.h) !== (currentIndex === 1)) {
                        var t = docSetup.w; docSetup.w = docSetup.h; docSetup.h = t
                    }
                    docSetup.show()
                }
            }
            Label { text: "Width" }
            TextField {
                id: wField
                implicitWidth: 160
                validator: DoubleValidator { bottom: 0.1; top: 100000 }
                onTextEdited: {
                    var v = parseFloat(text.replace(",", "."))
                    if (!isNaN(v) && v > 0) { docSetup.w = v; presetBox.currentIndex = presetBox.count - 1
                                              orientBox.currentIndex = docSetup.w > docSetup.h ? 1 : 0 }
                }
            }
            Label { text: "Height" }
            TextField {
                id: hField
                implicitWidth: 160
                validator: DoubleValidator { bottom: 0.1; top: 100000 }
                onTextEdited: {
                    var v = parseFloat(text.replace(",", "."))
                    if (!isNaN(v) && v > 0) { docSetup.h = v; presetBox.currentIndex = presetBox.count - 1
                                              orientBox.currentIndex = docSetup.w > docSetup.h ? 1 : 0 }
                }
            }
            Label { text: "Unit" }
            ComboBox {
                id: unitBox
                implicitWidth: 160
                model: ["px", "mm", "in", "pt"]
                onActivated: {
                    // Same physical size, shown in the new unit.
                    var k = backend.unitPx(docSetup.unit) / backend.unitPx(currentIndex)
                    docSetup.w *= k
                    docSetup.h *= k
                    docSetup.unit = currentIndex
                    docSetup.show()
                }
            }
        }
    }

    // PNG export: pick the resolution and background first, then where to save.
    Dialog {
        id: pngOptions
        closePolicy: Popup.CloseOnEscape    // a click outside must not lose what was entered
        title: "Export as PNG"
        modal: true
        anchors.centerIn: parent
        standardButtons: Dialog.Ok | Dialog.Cancel
        property real dpi: 96
        property int area: 0     // 0 the page, 1 all objects, 2 the selection
        onAboutToShow: { area = 0; areaBox.currentIndex = 0; dpiBox.currentIndex = 0 }
        onAccepted: pngDialog.open()
        ColumnLayout {
            spacing: 10
            RowLayout {
                Label { text: "Resolution" }
                ComboBox {
                    id: dpiBox
                    model: ["96 dpi (1 px per unit)", "192 dpi (2x)", "300 dpi (print)", "600 dpi", "Custom"]
                    onActivated: {
                        var v = [96, 192, 300, 600]
                        if (currentIndex < 4) { pngOptions.dpi = v[currentIndex]; customDpi.text = v[currentIndex] }
                    }
                    Component.onCompleted: pngOptions.dpi = 96
                }
                TextField {
                    id: customDpi
                    text: "96"
                    implicitWidth: 64
                    validator: DoubleValidator { bottom: 1; top: 4800 }
                    onTextEdited: {
                        var v = parseFloat(text)
                        if (!isNaN(v)) { pngOptions.dpi = v; dpiBox.currentIndex = 4 }
                    }
                }
                Label { text: "dpi" }
            }
            RowLayout {
                Label { text: "Area" }
                ComboBox {
                    id: areaBox
                    implicitWidth: 160
                    // "Page" is the one being worked on (the PDF export writes all of them).
                    readonly property string pageName: backend.pageCount > 1 ? "Page " + (backend.pageIndex + 1) : "Page"
                    model: backend.selectionCount > 0 ? [pageName, "All objects", "Selection"] : [pageName, "All objects"]
                    onActivated: pngOptions.area = currentIndex
                }
            }
            Check { id: transparentBox; text: "Transparent background" }
            Label {
                text: backend.pngSize(pngOptions.dpi, pngOptions.area)
                color: Theme.textDim
            }
        }
    }
    FileDialog {
        id: pdfDialog
        title: "Export as PDF"
        fileMode: FileDialog.SaveFile
        nameFilters: ["PDF documents (*.pdf)", "All files (*)"]
        onAccepted: {
            var p = root.urlToPath(selectedFile)
            if (!/\.[^\/]+$/.test(p)) p += ".pdf"
            var err = backend.exportPdf(p, 0)
            if (err !== "") root.showError(err)
        }
    }
    FileDialog {
        id: pngDialog
        title: "Export as PNG"
        fileMode: FileDialog.SaveFile
        nameFilters: ["PNG images (*.png)", "All files (*)"]
        onAccepted: {
            var p = root.urlToPath(selectedFile)
            if (!/\.[^\/]+$/.test(p)) p += ".png"
            var err = backend.exportPng(p, pngOptions.dpi, transparentBox.checked,
                                        Math.min(pngOptions.area, backend.selectionCount > 0 ? 2 : 1))
            if (err !== "") root.showError(err)
        }
    }
    Dialog {
        id: importDialog
        closePolicy: Popup.CloseOnEscape    // a click outside must not lose what was entered
        title: "Imported with differences"
        modal: true
        anchors.centerIn: parent
        standardButtons: Dialog.Ok
        property string file: ""
        ColumnLayout {
            spacing: 8
            Label {
                text: "Some parts of " + importDialog.file + " could not be reproduced exactly:"
                wrapMode: Text.Wrap
                Layout.preferredWidth: 420
            }
            Label {
                text: backend.importNotes
                wrapMode: Text.Wrap
                Layout.preferredWidth: 420
                color: Theme.warning
            }
        }
    }

    // ---- Actions (menus, toolbar buttons and shortcuts share these) ---------------
    Action { id: actNew; text: "&New"; shortcut: keys.seq("file.new"); onTriggered: { backend.newDocument(); root.fitPage() } }
    Action { id: actFitPage; text: "Fit &Page"; shortcut: keys.seq("view.fitpage"); onTriggered: root.fitPage() }
    Action { id: actFitAllPages; text: "Fit &All Pages"; shortcut: keys.seq("view.fitallpages"); enabled: backend.pageCount > 1; onTriggered: root.fitAllPages() }
    // Going to a page shows it, too.
    function showPage(i) { backend.goToPage(i); fitPage() }
    Action { id: actPrevPage; text: "&Previous Page"; shortcut: keys.seq("page.prev"); enabled: backend.pageIndex > 0; onTriggered: root.showPage(backend.pageIndex - 1) }
    Action { id: actNextPage; text: "&Next Page"; shortcut: keys.seq("page.next"); enabled: backend.pageIndex < backend.pageCount - 1; onTriggered: root.showPage(backend.pageIndex + 1) }
    Action { id: actAddPage; text: "&Add Page"; shortcut: keys.seq("page.add"); onTriggered: { backend.addPage(); root.fitPage() } }
    Action { id: actPageDesign; text: "Page D&esign…"; onTriggered: { designDialog.mode = "page"; designDialog.open() } }
    Action { id: actDuplicatePage; text: "&Duplicate Page"; shortcut: keys.seq("page.duplicate"); onTriggered: { backend.duplicatePage(); root.fitPage() } }
    Action { id: actDeletePage; text: "D&elete Page"; shortcut: keys.seq("page.delete"); enabled: backend.pageCount > 1; onTriggered: { backend.deletePage(); root.fitPage() } }
    Action { id: actPageUp; text: "Move Page &Up"; shortcut: keys.seq("page.up"); enabled: backend.pageIndex > 0; onTriggered: backend.movePage(-1) }
    Action { id: actPageDown; text: "Move Page &Down"; shortcut: keys.seq("page.down"); enabled: backend.pageIndex < backend.pageCount - 1; onTriggered: backend.movePage(1) }
    Action { id: actDocSetup; text: "Document Set&up..."; onTriggered: docSetup.open() }
    Action { id: actOpen; text: "&Open…"; shortcut: keys.seq("file.open"); onTriggered: openDialog.open() }
    Shortcut { sequence: keys.seq("tab.new"); onActivated: actNew.trigger() }
    Action { id: actCloseTab; text: "&Close"; shortcut: keys.seq("file.close"); onTriggered: root.closeTabAt(backend.tabIndex) }
    Action { id: actNextTab; text: "Next &Tab"; shortcut: keys.seq("tab.next"); enabled: root.tabList.length > 1; onTriggered: root.showTab((backend.tabIndex + 1) % root.tabList.length) }
    Action { id: actPrevTab; text: "Pre&vious Tab"; enabled: root.tabList.length > 1; onTriggered: root.showTab((backend.tabIndex + root.tabList.length - 1) % root.tabList.length) }
    Shortcut { sequences: [keys.seq("tab.prev"), "Ctrl+Backtab"]; enabled: actPrevTab.enabled; onActivated: actPrevTab.trigger() }
    Shortcut { sequence: "Ctrl+PgDown"; enabled: actNextTab.enabled; onActivated: actNextTab.trigger() }
    Shortcut { sequence: "Ctrl+PgUp"; enabled: actPrevTab.enabled; onActivated: actPrevTab.trigger() }
    Action { id: actSave; text: "&Save"; shortcut: keys.seq("file.save"); onTriggered: root.save() }
    Action { id: actSaveAs; text: "Save &As…"; shortcut: keys.seq("file.saveas"); onTriggered: saveDialog.open() }
    Action { id: actImportSvg; text: "&Import SVG…"; shortcut: keys.seq("file.importsvg"); onTriggered: importSvgDialog.open() }
    Action { id: actPlaceImage; text: "Place Ima&ge…"; shortcut: keys.seq("file.placeimage"); onTriggered: placeImageDialog.open() }
    Action { id: actImportPdf; text: "Import &PDF…"; shortcut: keys.seq("file.importpdf"); onTriggered: importPdfDialog.open() }
    Action { id: actImportPptx; text: "Import PPTX &Template…"; shortcut: keys.seq("file.importpptx"); onTriggered: importPptxDialog.open() }
    Action { id: actExportPng; text: "Export as &PNG…"; shortcut: keys.seq("file.exportpng"); onTriggered: pngOptions.open() }
    Action { id: actExportPdf; text: "Export as P&DF…"; shortcut: keys.seq("file.exportpdf"); onTriggered: pdfDialog.open() }
    Action { id: actExportSvg; text: "Export as &SVG…"; shortcut: keys.seq("file.exportsvg"); onTriggered: svgOptions.open() }
    Action { id: actExportPptx; text: "Export as PPT&X…"; shortcut: keys.seq("file.exportpptx"); onTriggered: exportPptxDialog.open() }
    Action { id: actQuit; text: "&Quit"; shortcut: keys.seq("file.quit"); onTriggered: root.close() }

    Action { id: actUndo; text: "&Undo"; shortcut: keys.seq("edit.undo"); enabled: backend.canUndo && !tool.dragging; onTriggered: backend.undo() }
    // Redo is bound explicitly, each key to exactly one owner: StandardKey.Redo means Ctrl+Y on some
    // desktops and Ctrl+Shift+Z on others, and where it was Ctrl+Y it collided with the separate
    // Ctrl+Y shortcut below, which Qt treats as ambiguous (so the key fired only some of the time).
    Action { id: actRedo; text: "&Redo"; shortcut: keys.seq("edit.redo"); enabled: backend.canRedo && !tool.dragging; onTriggered: backend.redo() }
    readonly property bool canCopy: backend.selectionCount > 0 && !(activeTool === 6 && backend.nodeSelected) && !tool.dragging
    Action { id: actCut; text: "Cu&t"; shortcut: keys.seq("edit.cut"); enabled: root.canCopy; onTriggered: root.copySelection(true) }
    Action { id: actCopy; text: "&Copy"; shortcut: keys.seq("edit.copy"); enabled: root.canCopy; onTriggered: root.copySelection(false) }
    Action { id: actPaste; text: "&Paste"; shortcut: keys.seq("edit.paste"); enabled: !tool.dragging; onTriggered: root.pasteClipboard(false) }
    Action { id: actPasteInPlace; text: "Paste in P&lace"; shortcut: keys.seq("edit.pasteinplace"); enabled: !tool.dragging; onTriggered: root.pasteClipboard(true) }
    Action { id: actDuplicate; text: "&Duplicate"; shortcut: keys.seq("edit.duplicate"); enabled: root.canCopy; onTriggered: backend.duplicate() }
    Action { id: actDelete; text: "&Delete"; shortcut: keys.seq("edit.delete"); enabled: root.deleteObjects; onTriggered: backend.deleteSelection() }
    // Path operations on the selected shapes; a refusal is reported in a small message at the bottom of the canvas.
    property string pathOpStatus: ""
    // The message goes away by itself after a few seconds (it also goes when the selection changes).
    onPathOpStatusChanged: if (pathOpStatus !== "") toastTimer.restart()
    Timer { id: toastTimer; interval: 5000; repeat: false; onTriggered: root.pathOpStatus = "" }
    function pathOp(op) {
        var r = backend.booleanOp(op)
        pathOpStatus = r === 0 ? "" : r === 1 ? "Select at least two shapes." : r === 2 ? "Nothing would be left, so nothing was changed." : "That could not be done."
    }
    // Other path commands: "reverse", "toPath", "join", "break". The panel shows what went wrong.
    function pathCmd(name) {
        var r = name === "reverse" ? backend.reversePaths()
              : name === "toPath" ? backend.objectsToPaths()
              : name === "join" ? backend.joinPaths()
              : name === "group" ? backend.groupSelection()
              : name === "ungroup" ? backend.ungroupSelection()
              : name === "ungroupAll" ? backend.ungroupAllLevels()
              : name === "lock" ? backend.lockSelection()
              : name === "unlockPage" ? backend.unlockPage()
              : backend.breakAtNode()
        var why = {
            reverse: "Select a path to reverse.",
            toPath: "Nothing to convert: the selection is already paths. Only rectangles, ellipses and text turn into paths (a rectangle from an import, a paste or a boolean operation already is one).",
            join: "Select open paths with at least three points in total (one path closes itself).",
            group: "Select two or more objects that are not already the whole contents of one group.",
            ungroup: "Select a group to ungroup.",
            ungroupAll: "Select a group to ungroup.",
            lock: "Select two or more objects, or one group, to lock.",
            unlockPage: "Nothing is locked on this page.",
            "break": "Select an anchor in the middle of an open path, or any anchor of a closed one."
        }
        pathOpStatus = r === 0 ? "" : r === 1 ? why[name] : "That could not be done."
        // A converted shape is now a path: switch to the Node tool so its nodes can be edited at once.
        if (name === "toPath" && r === 0) activeTool = 6
    }
    // Grouping. Ctrl+G groups the selection (one group per set of objects), Ctrl+Shift+G ungroups.
    Action { id: actGroup; text: "&Group"; shortcut: keys.seq("object.group"); enabled: root.canArrange; onTriggered: root.pathCmd("group") }
    Action { id: actUngroup; text: "&Ungroup"; shortcut: keys.seq("object.ungroup"); enabled: root.canArrange; onTriggered: root.pathCmd("ungroup") }
    Action { id: actUngroupAll; text: "Ungroup All &Levels"; shortcut: keys.seq("object.ungroupall"); enabled: root.canArrange; onTriggered: root.pathCmd("ungroupAll") }
    // Non-editable groups: locking turns the selection into a group that cannot be picked or edited
    // (imported template shapes come locked); Unlock All opens every one on the current page.
    Action { id: actLock; text: "Loc&k as Non-editable Group"; shortcut: keys.seq("object.lock"); enabled: root.canArrange; onTriggered: root.pathCmd("lock") }
    Action { id: actUnlockPage; text: "Unlock All on &Page"; shortcut: keys.seq("object.unlockpage"); onTriggered: root.pathCmd("unlockPage") }
    // Stacking order: 0 front, 1 forward one step, 2 backward one step, 3 back.
    function arrangeCmd(how) {
        var r = backend.arrange(how)
        pathOpStatus = r === 0 ? "" : r === 1 ? "Already there." : "That could not be done."
    }
    readonly property bool canArrange: backend.selectionCount > 0 && !backend.textEditing && root.activeTool !== 6
    // The text-on-path tool, on a text along a shape: Align left, centre and right are for the text.
    readonly property bool canAlignText: root.activeTool === 9 && backend.labelMode === 2 && !bareLabel
    // The curve under the text has nothing drawn: Align is for the object, against the page or the others.
    readonly property bool bareLabel: root.activeTool === 9 && labelInfo !== null && labelInfo.bare === true
    Action { id: actFront; text: "Bring to &Front"; shortcut: keys.seq("object.front"); enabled: root.canArrange; onTriggered: root.arrangeCmd(0) }
    Action { id: actForward; text: "Bring F&orward"; shortcut: keys.seq("object.forward"); enabled: root.canArrange; onTriggered: root.arrangeCmd(1) }
    Action { id: actBackward; text: "Send Back&ward"; shortcut: keys.seq("object.backward"); enabled: root.canArrange; onTriggered: root.arrangeCmd(2) }
    Action { id: actBack; text: "Send to &Back"; shortcut: keys.seq("object.back"); enabled: root.canArrange; onTriggered: root.arrangeCmd(3) }
    // Align (0 left, 1 centre, 2 right, 3 top, 4 middle, 5 bottom) and distribute (0 centre distance
    // across, 1 down, 2 space between across, 3 down). They move objects only.
    function alignCmd(how) {
        // With the text-on-path tool at work on a text along a shape, left, centre and right put
        // the text against the shape (where on its outline it starts, centres or ends).
        if (canAlignText) {
            var t = how <= 2 ? backend.labelAlign(how) : 3
            pathOpStatus = t === 0 ? "" : t === 1 ? "Already there." : "That could not be done."
            return
        }
        var r = backend.alignSelection(how, ui.alignToPage)
        pathOpStatus = r === 0 ? "" : r === 1 ? "Already lined up." : "That could not be done."
    }
    function distributeCmd(how) {
        var r = backend.distributeSelection(how)
        pathOpStatus = r === 0 ? "" : r === 1 ? (backend.selectionCount < 3 ? "Select three or more objects." : "Already evenly spread.")
                                              : "That could not be done."
    }
    Action { id: actAlignLeft; text: "Align &Left"; shortcut: keys.seq("align.left"); enabled: root.canArrange || root.canAlignText || root.bareLabel; onTriggered: root.alignCmd(0) }
    Action { id: actAlignCenter; text: "Align &Centre"; shortcut: keys.seq("align.center"); enabled: root.canArrange || root.canAlignText || root.bareLabel; onTriggered: root.alignCmd(1) }
    Action { id: actAlignRight; text: "Align &Right"; shortcut: keys.seq("align.right"); enabled: root.canArrange || root.canAlignText || root.bareLabel; onTriggered: root.alignCmd(2) }
    Action { id: actAlignTop; text: "Align &Top"; shortcut: keys.seq("align.top"); enabled: (root.canArrange || root.bareLabel) && !root.canAlignText; onTriggered: root.alignCmd(3) }
    Action { id: actAlignMiddle; text: "Align &Middle"; shortcut: keys.seq("align.middle"); enabled: (root.canArrange || root.bareLabel) && !root.canAlignText; onTriggered: root.alignCmd(4) }
    Action { id: actAlignBottom; text: "Align &Bottom"; shortcut: keys.seq("align.bottom"); enabled: (root.canArrange || root.bareLabel) && !root.canAlignText; onTriggered: root.alignCmd(5) }
    Action { id: actDistributeCentersH; text: "Centres &Across"; shortcut: keys.seq("distribute.centersh"); enabled: root.canArrange && backend.selectionCount >= 3; onTriggered: root.distributeCmd(0) }
    Action { id: actDistributeCentersV; text: "Centres &Down"; shortcut: keys.seq("distribute.centersv"); enabled: root.canArrange && backend.selectionCount >= 3; onTriggered: root.distributeCmd(1) }
    Action { id: actDistributeGapsH; text: "Space Between Ac&ross"; shortcut: keys.seq("distribute.gapsh"); enabled: root.canArrange && backend.selectionCount >= 3; onTriggered: root.distributeCmd(2) }
    Action { id: actDistributeGapsV; text: "Space Between Do&wn"; shortcut: keys.seq("distribute.gapsv"); enabled: root.canArrange && backend.selectionCount >= 3; onTriggered: root.distributeCmd(3) }
    Action { id: actAlignPage; text: "Align to &Page"; checkable: true; checked: ui.alignToPage; onTriggered: ui.alignToPage = checked }
    Action { id: actReverse; text: "&Reverse Direction"; enabled: backend.selectionCount > 0; onTriggered: root.pathCmd("reverse") }
    Action { id: actToPath; text: "Convert to &Path"; shortcut: keys.seq("object.topath"); enabled: backend.selectionCount > 0; onTriggered: root.pathCmd("toPath") }
    Action { id: actJoin; text: "&Join Paths"; shortcut: keys.seq("object.join"); enabled: backend.selectionCount > 0; onTriggered: root.pathCmd("join") }
    Action { id: actBreak; text: "&Break at Node"; shortcut: keys.seq("object.break"); enabled: root.activeTool === 6 && backend.nodeSelected; onTriggered: root.pathCmd("break") }
    Connections { target: backend; function onSelectionCountChanged() { root.pathOpStatus = "" } }
    Action { id: actUnion; text: "&Union"; enabled: backend.selectionCount >= 2; onTriggered: root.pathOp(0) }
    Action { id: actSubtract; text: "&Subtract (bottom minus the rest)"; enabled: backend.selectionCount >= 2; onTriggered: root.pathOp(1) }
    Action { id: actIntersect; text: "&Intersect"; enabled: backend.selectionCount >= 2; onTriggered: root.pathOp(2) }
    Action { id: actExclude; text: "E&xclude"; enabled: backend.selectionCount >= 2; onTriggered: root.pathOp(3) }
    Action { id: actSelectAll; text: "Select &All"; shortcut: keys.seq("edit.selectall"); onTriggered: backend.selectAll() }
    Action { id: actPrefs; text: "&Preferences…"; shortcut: keys.seq("app.prefs"); onTriggered: prefsDialog.open() }
    Action { id: actSelectNone; text: "Select &None"; shortcut: keys.seq("edit.selectnone"); onTriggered: backend.clearSelection() }

    Action { id: actZoomIn; text: "Zoom &In"; shortcut: keys.seq("view.zoomin"); onTriggered: canvas.zoomAt(2, canvas.width / 2, canvas.height / 2) }
    Action { id: actZoomOut; text: "Zoom &Out"; shortcut: keys.seq("view.zoomout"); onTriggered: canvas.zoomAt(-2, canvas.width / 2, canvas.height / 2) }
    Action { id: actFit; text: "&Fit All"; shortcut: keys.seq("view.fit"); onTriggered: root.fitAll() }
    Action { id: actActual; text: "&Actual Size"; shortcut: keys.seq("view.actual"); onTriggered: root.actualSize() }
    Action { id: actZoomSel; text: "Zoom to &Selection"; shortcut: keys.seq("view.zoomsel"); enabled: backend.selectionCount > 0; onTriggered: root.zoomSelection() }
    // Tab hides or shows the dock and the status bar, as in GIMP. F11 is true fullscreen.
    Action {
        id: actChrome
        text: root.chromeHidden ? "Show &Toolbars and Panels" : "Hide &Toolbars and Panels"
        shortcut: keys.seq("view.chrome")
        enabled: !root.typingInText()
        onTriggered: root.chromeHidden = !root.chromeHidden
    }
    Action {
        id: actFullscreen
        text: root.visibility === Window.FullScreen ? "Leave &Fullscreen" : "&Fullscreen"
        shortcut: keys.seq("view.fullscreen")
        onTriggered: root.toggleFullscreen()
    }
    ActionGroup { id: sideGroup }
    Action { id: actSideLeft; text: "&Left"; checkable: true; ActionGroup.group: sideGroup; checked: ui.toolbarSide === "left"; onTriggered: ui.toolbarSide = "left" }
    Action { id: actSideRight; text: "&Right"; checkable: true; ActionGroup.group: sideGroup; checked: ui.toolbarSide === "right"; onTriggered: ui.toolbarSide = "right" }
    Action { id: actSideTop; text: "&Top"; checkable: true; ActionGroup.group: sideGroup; checked: ui.toolbarSide === "top"; onTriggered: ui.toolbarSide = "top" }
    Action { id: actSideBottom; text: "&Bottom"; checkable: true; ActionGroup.group: sideGroup; checked: ui.toolbarSide === "bottom"; onTriggered: ui.toolbarSide = "bottom" }
    Action { id: actGrid; text: "Snap to &Grid"; shortcut: keys.seq("snap.grid"); checkable: true; checked: backend.snapGrid; onTriggered: backend.snapGrid = checked }
    Action { id: actRulers; text: "&Rulers"; shortcut: keys.seq("view.rulers"); checkable: true; checked: ui.showRulers; onTriggered: ui.showRulers = checked }
    Action { id: actShowGuides; text: "Show &Guides"; shortcut: keys.seq("view.guides"); checkable: true; checked: backend.showGuides; onTriggered: backend.showGuides = checked }
    Action { id: actClearGuides; text: "&Clear Guides"; shortcut: keys.seq("view.clearguides"); enabled: root.guideList.length > 0; onTriggered: backend.deleteAllGuides() }
    Action { id: actGuideSnap; text: "Snap to Gui&des"; shortcut: keys.seq("snap.guides"); checkable: true; checked: backend.snapGuides; onTriggered: backend.snapGuides = checked }
    Action { id: actObjSnap; text: "Snap to &Objects"; shortcut: keys.seq("snap.objects"); checkable: true; checked: backend.snapObjects; onTriggered: backend.snapObjects = checked }

    // Extra key bindings for actions above.
    Shortcut { sequences: ["Backspace"]; enabled: root.deleteObjects && backend.penSvg === ""; onActivated: backend.deleteSelection() }
    Shortcut { sequences: ["Ctrl+Y"]; enabled: backend.canRedo && !tool.dragging; onActivated: backend.redo() }
    Shortcut { sequences: ["Ctrl+="]; onActivated: actZoomIn.trigger() }

    // Dropping picture, SVG, PDF or document files on the window.
    DropArea {
        objectName: "dropArea"
        anchors.fill: parent
        keys: ["text/uri-list"]
        onDropped: (drop) => { if (drop.hasUrls) { root.dropFiles(drop.urls, drop.x, drop.y); drop.accept() } }
    }
    TileCanvas {
        id: canvas
        // The canvas takes its final place at once: anchored to where the tab bar will rest (its height),
        // not to its animated edge. Following that would resize the canvas on every frame of the slide,
        // re-rendering tiles each time and making anything floating over it (the dock, the pill) drift
        // while it slides in.
        anchors { left: parent.left; top: parent.top; bottom: parent.bottom; right: parent.right
                  topMargin: root.chromeHidden ? 0 : tabbar.height }

        onViewChanged: backend.updateView(width * dpr, height * dpr, panX, panY, zoomIndex, dpr)

        // When the canvas moves down or up in the window (the options bar grew or shrank, or the
        // chrome was hidden), shift the view the opposite way so the drawing stays exactly where it
        // was on screen instead of jumping.
        property real lastY: -1
        onYChanged: {
            if (lastY >= 0 && Math.abs(y - lastY) > 0.01) setView(panX, panY + (y - lastY) * dpr, zoomIndex)
            lastY = y
        }

        // Middle button pans.
        DragHandler {
            id: pan
            // Mouse only: a touch drag belongs to the tools (and the pinch), and this handler
            // would otherwise steal it from them.
            acceptedDevices: PointerDevice.Mouse
            acceptedButtons: Qt.MiddleButton
            target: null
            property real lastX: 0
            property real lastY: 0
            onActiveChanged: { lastX = 0; lastY = 0 }
            onTranslationChanged: {
                canvas.panBy(translation.x - lastX, translation.y - lastY)
                lastX = translation.x
                lastY = translation.y
            }
        }

        // The wheel and a touchpad's two-finger scroll move the view: up and down, with Shift left and
        // right (a touchpad also scrolls sideways by itself). Ctrl zooms about the pointer, in steps.
        // A plain MouseArea hears all of them. (A WheelHandler did not: it ignored a touchpad's
        // continuous scroll events, which arrive as angle deltas that are not whole notches, and it hears
        // one orientation only.) With OXIMAROON_LOG_WHEEL set, every event is printed.
        MouseArea {
            id: wheel
            anchors.fill: parent
            acceptedButtons: Qt.NoButton
            enabled: !tool.dragging
            property real acc: 0
            // Logical pixels one notch (120 units) of a mouse wheel scrolls. A touchpad sends smaller,
            // continuous amounts on the same scale.
            readonly property real notch: 60
            onWheel: (e) => scroll(e, e.x, e.y)
            // The scrolling itself, from here or (with the colour wheel kept open) from over the drawing.
            function scroll(e, x, y) {
                if (root.wheelLog) console.log("wheel: angle=(" + e.angleDelta.x + "," + e.angleDelta.y + ") pixel=(" + e.pixelDelta.x + "," + e.pixelDelta.y
                                               + ") modifiers=" + e.modifiers + " inverted=" + e.inverted + " phase=" + e.phase)
                if (e.modifiers & Qt.ControlModifier) {
                    acc += e.angleDelta.y / 120
                    var steps = Math.trunc(acc)
                    if (steps !== 0) {
                        acc -= steps
                        canvas.zoomAt(steps, x, y)
                    }
                    return
                }
                // A device that reports pixels says exactly how far the fingers moved.
                var smooth = e.pixelDelta.x !== 0 || e.pixelDelta.y !== 0
                var dx = smooth ? e.pixelDelta.x : e.angleDelta.x / 120 * notch
                var dy = smooth ? e.pixelDelta.y : e.angleDelta.y / 120 * notch
                if (e.modifiers & Qt.ShiftModifier) { dx = dx !== 0 ? dx : dy; dy = 0 }
                if (dx !== 0 || dy !== 0) canvas.panBy(dx, dy)
            }
        }

        // Two fingers (touchscreen) or a touchpad pinch: zoom about the midpoint between the
        // fingers while it moves with them, so the drawing follows the fingers. Zoom comes in
        // the same quarter-octave steps as the wheel; the soft preview fills in between.
        PinchHandler {
            id: pinch
            target: null
            acceptedDevices: PointerDevice.TouchScreen | PointerDevice.TouchPad
            minimumPointCount: 2
            maximumPointCount: 2
            dragThreshold: 2                    // start almost at once: little movement is lost
            property int appliedSteps: 0
            property real lastX: 0
            property real lastY: 0
            onActiveChanged: {
                if (active) {
                    tool.abortGesture()         // a finger that had started a tool action stops it
                    appliedSteps = 0
                    // Count from where the midpoint first landed, not from where the gesture
                    // crossed its threshold, so the first bit of movement isn't lost.
                    lastX = centroid.pressPosition.x
                    lastY = centroid.pressPosition.y
                    follow()
                }
            }
            function follow() {
                if (!active) return
                canvas.panBy(centroid.position.x - lastX, centroid.position.y - lastY)
                lastX = centroid.position.x
                lastY = centroid.position.y
                if (activeScale <= 0) return
                var steps = Math.round(4 * Math.log(activeScale) / Math.LN2)
                if (steps !== appliedSteps) {
                    canvas.zoomAt(steps - appliedSteps, centroid.position.x, centroid.position.y)
                    appliedSteps = steps
                }
            }
            onCentroidChanged: follow()
            onActiveScaleChanged: follow()
        }

        // The selection tool: click, shift-click, rubber band, drag to move, and the
        // scale and rotate handles around the selection.
        MouseArea {
            id: tool
            anchors.fill: parent
            acceptedButtons: Qt.LeftButton
            hoverEnabled: true
            focus: true
            readonly property int toolNow: root.spaceDown ? 3 : root.activeTool
            // While text is being edited every key is for the text, so single-letter tool
            // shortcuts must not fire; Ctrl combinations stay shortcuts except the ones a text
            // field owns (select all, clipboard, word and text-wide movement).
            Keys.onShortcutOverride: (e) => {
                if (radial.open) {
                    // No shortcuts under the menu, except taking back and redoing what was just done.
                    var k = keys.fromEvent(e)
                    if (k === keys.seq("edit.undo") || k === keys.seq("edit.redo")) return
                    // The view can be zoomed.
                    if (root.viewMoves
                        && (k === keys.seq("view.zoomin") || k === keys.seq("view.zoomout")
                            || ((e.modifiers & Qt.ControlModifier) && (e.key === Qt.Key_Equal || e.key === Qt.Key_Plus || e.key === Qt.Key_Minus)))) return
                    e.accepted = true
                    return
                }
                if (!backend.textEditing) return
                if ((e.modifiers & (Qt.ControlModifier | Qt.MetaModifier)) === 0) { e.accepted = true; return }
                switch (e.key) {
                case Qt.Key_A: case Qt.Key_C: case Qt.Key_X: case Qt.Key_V:
                case Qt.Key_B: case Qt.Key_I: case Qt.Key_U: case Qt.Key_Period: case Qt.Key_Comma:
                case Qt.Key_Left: case Qt.Key_Right: case Qt.Key_Home: case Qt.Key_End:
                    e.accepted = true
                }
            }
            Keys.onPressed: (e) => {
                if (e.key === Qt.Key_Alt && !e.isAutoRepeat && !radial.open) root.altDown = true      // the menus have no use for Alt
                if (e.key === Qt.Key_Menu) {
                    if (!e.isAutoRepeat) tool.toggleContext()
                    e.accepted = true
                    return
                }
                if (radial.open) {
                    if (e.key === Qt.Key_Escape) radial.abort()
                    else if (e.key === Qt.Key_Shift && !e.isAutoRepeat) radial.cycleTarget()
                    else if (e.key === Qt.Key_Tab) radial.stepCard(1)          // the context menu's next card
                    else if (e.key === Qt.Key_Backtab) radial.stepCard(-1)
                    else if (!e.isAutoRepeat && keys.fromEvent(e) === keys.seq("color.wheel")) tool.toggleColours()
                    e.accepted = true
                    return
                }
                if (backend.textEditing) { root.textKey(e); return }
                if (e.key === Qt.Key_Space && !e.isAutoRepeat) { root.spaceDown = true; e.accepted = true }
            }
            // The hex field under the menu may take the keyboard; anything else closes the menu.
            onActiveFocusChanged: if (!activeFocus) {
                root.altDown = false      // its release goes to whatever has the keyboard now
                Qt.callLater(function() {
                    if (radial.colourMode && !tool.activeFocus && !root.inStrip(root.activeFocusItem)) radial.cancel()
                })
            }
            Keys.onReleased: (e) => {
                if (e.key === Qt.Key_Alt && !e.isAutoRepeat) root.altDown = false
                if (e.key === Qt.Key_Space && !e.isAutoRepeat) { root.spaceDown = false; e.accepted = true }
            }
            cursorShape: {
                if (toolNow === 3) return mode === 4 ? Qt.ClosedHandCursor : Qt.OpenHandCursor
                if (toolNow === 7) return Qt.IBeamCursor
                if (toolNow === 8) return Qt.CrossCursor
                if (toolNow === 9) return hoverLabel || mode === 13 ? Qt.PointingHandCursor : Qt.CrossCursor
                if (mode === 12 || (mode < 0 && hoverGuide >= 0)) {
                    var cg = root.guideList[mode === 12 ? dragGuide : hoverGuide]
                    if (cg) return cg[0] === 1 ? Qt.SplitHCursor : Qt.SplitVCursor
                }
                if (toolNow <= 2 && (hoverRadius || mode === 10)) return Qt.PointingHandCursor
                if (toolNow > 2 || (toolNow >= 0 && mode !== 2 && hoverHandle < 0)) return Qt.CrossCursor
                if (mode === 1 && dragging) return Qt.ClosedHandCursor
                var h = mode === 2 ? handle : hoverHandle
                switch (h) {
                case 0: case 4: return Qt.SizeFDiagCursor
                case 2: case 6: return Qt.SizeBDiagCursor
                case 1: case 5: return Qt.SizeVerCursor
                case 3: case 7: return Qt.SizeHorCursor
                case 8: return Qt.PointingHandCursor
                default: return Qt.ArrowCursor
                }
            }
            // -1 = idle, 0 = rubber band, 1 = move, 2 = scale or rotate handle, 3 = drawing a shape, 4 = hand pan, 5 = zoom, 6 = pen, 7 = node editing
            property int mode: -1
            property int handle: -1             // handle being dragged (0-7 scale, 8 rotate)
            property int hoverHandle: -1
            property int hoverGuide: -1         // the guide under the pointer (select tool), or -1
            property int dragGuide: -1          // the guide being dragged, or -1
            property bool hoverLabel: false     // the pointer is over a handle of the text-on-path tool
            property bool hoverRadius: false    // the pointer is over the corner-radius handle
            property bool dragging: false
            property bool finishing: false      // drop finished; waiting for tiles before hiding the overlay
            property real startX: 0
            property real startY: 0
            property real curX: 0
            property real curY: 0
            property bool touchBand: false      // Alt held: the rubber band selects anything it touches
            // A finger on an object does not pick it at once: a second finger may be about to make it a
            // pinch. The pick waits until the finger moves a little or lifts.
            property bool touchPending: false
            property double touchDownAt: 0          // when that finger landed (ms)
            // How long a finger gets, and how far it may go, before it counts as a drag of its own. The
            // second finger of a pinch lands a little after the first, and the first may already be on
            // its way: so a slow start waits for it, and only a quick, long move is taken for a drag.
            property real touchGraceMs: 250
            readonly property real touchStartPx: 8
            readonly property real touchSurePx: 40
            readonly property real touchJumpPx: 60
            property real touchLastX: 0
            property real touchLastY: 0
            function flushTouchPress() {
                touchPending = false
                mode = backend.press(canvas.worldX(startX), canvas.worldY(startY), 4 / canvas.scale, false, false)
            }
            // Affine currently applied to the overlay, in logical item pixels:
            // x' = a x + c y + tx, y' = b x + d y + ty
            property var shown: [1, 0, 0, 1, 0, 0]
            readonly property real handleGap: 24    // rotation handle distance above the box (px)
            readonly property real handleTol: 7     // grab radius (px)

            // Show the dragged layer once the tiles beneath it no longer contain the objects.
            function applyOverlay() {
                if (!dragging || (mode !== 1 && mode !== 2)) return
                // Rectangles and ellipses being scaled are edited live, so there is no layer to
                // stretch: drop the one that was started.
                if (backend.liveResize) {
                    if (canvas.overlayActive) canvas.clearOverlay()
                    return
                }
                if (backend.busy || !canvas.overlayActive) return
                if (mode === 1) {
                    shown = [1, 0, 0, 1, backend.mvDx * canvas.scale, backend.mvDy * canvas.scale]
                } else {
                    // World affine -> screen: same linear part, translation M*o + s*t - o,
                    // where o is the pan in logical pixels.
                    var a = backend.xfA, b = backend.xfB, c = backend.xfC, d = backend.xfD
                    var s = canvas.scale
                    var ox = canvas.panX / canvas.dpr, oy = canvas.panY / canvas.dpr
                    shown = [a, b, c, d,
                             a * ox + c * oy + s * backend.xfE - ox,
                             b * ox + d * oy + s * backend.xfF - oy]
                }
                canvas.setOverlayTransform(shown[0], shown[1], shown[2], shown[3], shown[4], shown[5])
            }

            // Modifier bits for the backend: 1 Shift (constrain), 2 Alt (from centre), 4 Ctrl (bypass snapping).
            function flagsOf(mods) {
                return ((mods & Qt.ShiftModifier) ? 1 : 0) | ((mods & Qt.AltModifier) ? 2 : 0)
                       | ((mods & Qt.ControlModifier) ? 4 : 0)
            }

            function worldTol() { return handleTol / canvas.scale }
            function worldGap() { return handleGap / canvas.scale }

            onPressed: (m) => {
                // Only the left button works the tools; a right-click belongs to the handlers below
                // (the radial menu, the Node tool's menu) and must not move the caret or start a drag.
                if (m.button !== Qt.LeftButton) return
                startX = curX = m.x
                startY = curY = m.y
                dragging = false
                handle = -1
                touchBand = (m.modifiers & Qt.AltModifier) !== 0
                shown = [1, 0, 0, 1, 0, 0]
                forceActiveFocus()
                if (toolNow === 3) { mode = 4; return }     // hand: drag pans
                if (toolNow === 4) { mode = 5; return }     // zoom: click zooms, drag zooms to a box
                if (toolNow === 7) {                        // text: click into text, or start new text
                    mode = 7 + backend.textPress(canvas.worldX(m.x), canvas.worldY(m.y), worldTol(), flagsOf(m.modifiers))
                    return
                }
                if (toolNow === 9) {                        // text on path: grab a handle, click into the text, put text on a shape, or draw a curve
                    var lx = canvas.worldX(m.x), ly = canvas.worldY(m.y)
                    var lh = root.labelHandleAt(m.x, m.y)
                    if (lh >= 0 && backend.labelHandlePress(lh, lx, ly)) { mode = 13; return }
                    var lr = backend.labelToolPress(lx, ly, worldTol(), flagsOf(m.modifiers))
                    if (lr === 1) { mode = 8; return }      // the caret is in the text; a drag selects
                    if (lr === 2) { mode = -1; return }     // text now runs along the shape under the pointer
                    root.startCurve()                        // nothing there: draw the line the text follows
                    mode = 6
                    if (backend.penPress(lx, ly, worldTol(), flagsOf(m.modifiers))) mode = -1
                    return
                }
                if (toolNow === 8) {                        // gradient tool: grab a handle, or start a new gradient
                    var gr = backend.gradientPress(canvas.worldX(m.x), canvas.worldY(m.y), worldTol())
                    mode = gr > 0 ? 11 : -1
                    return
                }
                if (toolNow === 30) {                       // shadow tool: grab a handle, or pick the shape to give a shadow
                    if (shadowOverlay.overStrip(m.x, m.y)) {   // the Blur and Dark strip: a press on a line sets it too
                        var sr = shadowOverlay.rowAt(m.x, m.y)
                        mode = sr < 0 ? -1 : 15 + sr
                        if (sr === 0) root.setShadowBlur(shadowOverlay.blurAt(m.x))
                        else if (sr === 1) root.setShadowDark(shadowOverlay.darkAt(m.x))
                        return
                    }
                    mode = backend.shadowToolPress(canvas.worldX(m.x), canvas.worldY(m.y), worldTol()) ? 14 : -1
                    // A shape picked with the tool gets a small shadow to start from.
                    if (mode === -1 && backend.selectionCount === 1 && !backend.shadowOn) backend.applyShadowOn(true)
                    return
                }
                if (toolNow === 6) {                        // node tool: pick a path, grab a node or handle
                    mode = 7
                    backend.nodePress(canvas.worldX(m.x), canvas.worldY(m.y), worldTol(), flagsOf(m.modifiers))
                    return
                }
                if (toolNow === 5) {                        // pen: click adds a corner, drag pulls out handles
                    mode = 6
                    var closed = backend.penPress(canvas.worldX(m.x), canvas.worldY(m.y), worldTol(), flagsOf(m.modifiers))
                    if (closed) mode = -1
                    return
                }
                if (root.radiusPos !== null
                        && backend.radiusHandleHit(canvas.worldX(m.x), canvas.worldY(m.y), canvas.scale)) {
                    mode = 10                               // the corner-radius handle of a selected rectangle
                    backend.radiusBegin()
                    return
                }
                if (toolNow >= 0 && (toolNow <= 2 || (toolNow >= 10 && toolNow <= 21)) && backend.selectionCount > 0) {
                    // A shape tool still lets you scale or rotate what is selected: grabbing one
                    // of its handles works as with the select tool. Anywhere else draws.
                    var gh = backend.hitHandle(canvas.worldX(m.x), canvas.worldY(m.y), worldTol(), worldGap())
                    if (gh >= 0) {
                        mode = 2
                        handle = gh
                        return
                    }
                }
                if (toolNow >= 0) {                         // a shape tool: the drag draws a new shape
                    mode = 3
                    return
                }
                var wx = canvas.worldX(m.x), wy = canvas.worldY(m.y)
                var h = backend.selectionCount > 0 ? backend.hitHandle(wx, wy, worldTol(), worldGap()) : -1
                if (h >= 0) {
                    mode = 2
                    handle = h
                    return
                }
                var gi = backend.guideNear(wx, wy, worldTol())       // a guide line: drag it
                if (gi >= 0 && backend.guideGrab(gi)) {
                    mode = 12
                    dragGuide = gi
                    return
                }
                var tol = 4 / canvas.scale
                if (m.source !== Qt.MouseEventNotSynthesized) {      // a finger: pick when it is clear it is not a pinch
                    mode = -1
                    touchPending = true
                    touchDownAt = Date.now()
                    touchLastX = m.x
                    touchLastY = m.y
                    return
                }
                mode = backend.press(wx, wy, tol, (m.modifiers & Qt.ShiftModifier) !== 0, (m.modifiers & Qt.ControlModifier) !== 0)
            }
            onExited: { root.hoverX = -1; root.hoverY = -1; hoverGuide = -1 }
            onPositionChanged: (m) => {
                root.hoverX = m.x
                root.hoverY = m.y
                if (!pressed) {
                    hoverGuide = toolNow === -1 ? backend.guideNear(canvas.worldX(m.x), canvas.worldY(m.y), worldTol()) : -1
                    if (toolNow === 5) backend.penHover(canvas.worldX(m.x), canvas.worldY(m.y), worldTol())
                    hoverLabel = toolNow === 9 && root.labelHandleAt(m.x, m.y) >= 0
                    hoverRadius = toolNow <= 2 && root.radiusPos !== null
                                  && backend.radiusHandleHit(canvas.worldX(m.x), canvas.worldY(m.y), canvas.scale)
                    hoverHandle = backend.selectionCount > 0
                        ? backend.hitHandle(canvas.worldX(m.x), canvas.worldY(m.y), worldTol(), worldGap()) : -1
                    return
                }
                if (touchPending) {
                    // A second finger shows up here as the pointer jumping to it: no finger moves that far
                    // between two events. It is a pinch (or a two-finger pan) starting, not a pick.
                    if (Math.hypot(m.x - touchLastX, m.y - touchLastY) > touchJumpPx) {
                        touchPending = false
                        return
                    }
                    touchLastX = m.x
                    touchLastY = m.y
                    var away = Math.hypot(m.x - startX, m.y - startY)
                    if (away < touchStartPx || (away < touchSurePx && Date.now() - touchDownAt < touchGraceMs)) return   // still waiting
                    flushTouchPress()
                }
                if (mode < 0) return
                if (mode === 12) {
                    if (!dragging && Math.hypot(m.x - startX, m.y - startY) < 2) return
                    dragging = true
                    var gv = root.guideList[dragGuide] && root.guideList[dragGuide][0] === 1
                    backend.guideMove(gv ? canvas.worldX(m.x) : canvas.worldY(m.y), (m.modifiers & Qt.ControlModifier) !== 0)
                    return
                }
                if (mode === 15 || mode === 16) {
                    dragging = true
                    if (mode === 15) root.setShadowBlur(shadowOverlay.blurAt(m.x))
                    else root.setShadowDark(shadowOverlay.darkAt(m.x))
                    return
                }
                if (mode === 14) {
                    dragging = true
                    backend.shadowHandleDrag(canvas.worldX(m.x), canvas.worldY(m.y))
                    return
                }
                if (mode === 13) {
                    dragging = true
                    backend.labelHandleDrag(canvas.worldX(m.x), canvas.worldY(m.y), root.labelGapPx / canvas.scale)
                    return
                }
                if (mode === 11) {
                    if (!dragging && Math.hypot(m.x - startX, m.y - startY) < 3) return   // still a click
                    dragging = true
                    backend.gradientDrag(canvas.worldX(m.x), canvas.worldY(m.y), flagsOf(m.modifiers))
                    return
                }
                if (mode === 10) {
                    dragging = true
                    backend.radiusDrag(canvas.worldX(m.x), canvas.worldY(m.y), canvas.scale)
                    return
                }
                if (mode === 8 || mode === 9) {     // text: select by dragging, or size an area
                    if (!dragging && Math.hypot(m.x - startX, m.y - startY) < 3) return   // still a click
                    dragging = true
                    backend.textDrag(canvas.worldX(m.x), canvas.worldY(m.y))
                    return
                }
                if (mode === 6) {
                    if (!dragging && Math.hypot(m.x - startX, m.y - startY) < 3) return   // still a click
                    dragging = true
                    backend.penDrag(canvas.worldX(m.x), canvas.worldY(m.y))
                    return
                }
                if (mode === 7) {
                    if (!dragging && Math.hypot(m.x - startX, m.y - startY) < 3) return   // still a click
                    dragging = true
                    // Alt: drag one handle of a smooth anchor on its own.
                    backend.nodeDrag(canvas.worldX(m.x), canvas.worldY(m.y), flagsOf(m.modifiers))
                    return
                }
                if (mode === 4) {
                    canvas.panBy(m.x - curX, m.y - curY)
                    curX = m.x
                    curY = m.y
                    return
                }
                curX = m.x
                curY = m.y
                touchBand = (m.modifiers & Qt.AltModifier) !== 0
                if (!dragging) {
                    if (Math.hypot(curX - startX, curY - startY) < 3) return   // still a click
                    dragging = true
                    if (mode === 1 || mode === 2) backend.beginMove()
                }
                if (mode === 5) return
                if (mode === 3) {
                    // Shift: square, circle or 45 degree line. Alt: draw from the centre.
                    backend.updatePreview(root.activeTool,
                                          canvas.worldX(startX), canvas.worldY(startY),
                                          canvas.worldX(curX), canvas.worldY(curY),
                                          flagsOf(m.modifiers))
                    return
                }
                if (mode === 2) {
                    // Scaling: Shift scales from the centre; Alt flips whether proportions are kept (the W x H
                    // link says whether they are by default). Rotating: Shift snaps to 15 degrees.
                    var tf = flagsOf(m.modifiers)
                    if (handle < 8) {
                        var shift = (tf & 1) !== 0, alt = (tf & 2) !== 0
                        tf = (tf & 4) | (shift ? 2 : 0) | ((ui.keepProportions !== alt) ? 1 : 0)
                    }
                    backend.updateTransform(handle,
                                            canvas.worldX(startX), canvas.worldY(startY),
                                            canvas.worldX(curX), canvas.worldY(curY),
                                            tf)
                }
                if (mode === 1) {
                    backend.updateMove((curX - startX) / canvas.scale, (curY - startY) / canvas.scale,
                                       (m.modifiers & Qt.ControlModifier) !== 0)
                }
                applyOverlay()
            }
            onReleased: (m) => {
                if (touchPending) flushTouchPress()      // a tap: pick what is under the finger now
                if (mode === 9) {
                    backend.textEnd(canvas.worldX(m.x), canvas.worldY(m.y), dragging)
                } else if (mode === 10) {
                    backend.radiusEnd()
                } else if (mode === 15 || mode === 16) {
                    root.flushShadowBlur()
                    backend.sealPreview()
                } else if (mode === 14) {
                    backend.shadowHandleRelease()
                } else if (mode === 13) {
                    backend.labelHandleRelease()
                } else if (mode === 11) {
                    backend.gradientRelease()
                } else if (mode === 12) {
                    // Dropped on a ruler, or off the canvas, a guide is deleted.
                    var rt = ui.showRulers && !root.chromeHidden ? rulerH.thickness : 0
                    var gvert = root.guideList[dragGuide] && root.guideList[dragGuide][0] === 1
                    var off = gvert ? (m.x < rt || m.x > canvas.width) : (m.y < rt || m.y > canvas.height)
                    backend.guideEnd(dragging && off)
                    dragGuide = -1
                } else if (mode === 6) {
                    backend.penRelease()
                } else if (mode === 7) {
                    backend.nodeRelease()
                } else if ((mode === 1 || mode === 2) && dragging) {
                    if (mode === 1) {
                        backend.commitMove(backend.mvDx, backend.mvDy)
                    } else {
                        backend.commitTransform()
                    }
                    // Keep the overlay at the drop position until the re-rendered tiles are in.
                    if (backend.busy) finishing = true
                    else canvas.clearOverlay()
                } else if (mode === 5) {
                    if (dragging) {
                        canvas.zoomToRect(canvas.worldX(Math.min(startX, curX)), canvas.worldY(Math.min(startY, curY)),
                                          canvas.worldX(Math.max(startX, curX)), canvas.worldY(Math.max(startY, curY)), 0)
                    } else {
                        // Click: zoom in one octave about the cursor; Alt zooms out.
                        canvas.zoomAt((m.modifiers & Qt.AltModifier) ? -4 : 4, m.x, m.y)
                    }
                } else if (mode === 3 && dragging) {
                    backend.createShape(root.activeTool,
                                        canvas.worldX(startX), canvas.worldY(startY),
                                        canvas.worldX(curX), canvas.worldY(curY),
                                        flagsOf(m.modifiers))
                } else if (mode === 0 && dragging) {
                    backend.marquee(canvas.worldX(startX), canvas.worldY(startY),
                                    canvas.worldX(curX), canvas.worldY(curY),
                                    (m.modifiers & Qt.AltModifier) !== 0,
                                    (m.modifiers & Qt.ShiftModifier) !== 0)
                }
                mode = -1
                handle = -1
                dragging = false
            }
            // Stop whatever the pointer had started, without leaving a trace: a move or
            // transform in progress is dropped (the objects stay where they were), a shape
            // preview or guide disappears, a pen tap loses its anchor, a node drag is undone.
            // Used when a second finger turns the touch into a pinch, or the grab is lost.
            function abortGesture() {
                touchPending = false                       // a finger that had not picked anything yet never will
                if ((mode === 1 || mode === 2) && dragging) {
                    backend.commitMove(0, 0)               // unchanged: restores the hidden tiles
                    shown = [1, 0, 0, 1, 0, 0]
                    canvas.setOverlayTransform(1, 0, 0, 1, 0, 0)
                    if (backend.busy) finishing = true
                    else canvas.clearOverlay()
                } else if (mode === 3) {
                    backend.clearGuides()
                } else if (mode === 6) {
                    backend.penRelease()
                    backend.penBackspace()
                } else if (mode === 7) {
                    backend.nodeRelease()
                    if (dragging) backend.undo()
                } else if (mode === 10) {
                    backend.radiusEnd()
                    if (dragging) backend.undo()
                } else if (mode === 15 || mode === 16) {
                    root.blurPending = null
                    root.darkPending = null
                    backend.sealPreview()
                    if (dragging) backend.undo()
                } else if (mode === 14) {
                    backend.shadowHandleRelease()
                    if (dragging) backend.undo()
                } else if (mode === 13) {
                    backend.labelHandleRelease()
                    if (dragging) backend.undo()
                } else if (mode === 11) {
                    backend.gradientRelease()
                    if (dragging) backend.undo()
                } else if (mode === 12) {
                    backend.guideEnd(false)
                    if (dragging) backend.undo()
                    dragGuide = -1
                }
                mode = -1
                handle = -1
                dragging = false
            }
            onCanceled: abortGesture()
            // Double-clicking text with the select tool (or the text tool) edits it; a group is entered.
            // With the Node tool, double-clicking a path's line adds a node there. With the select tool,
            // double-clicking a path switches to the Node tool to edit it.
            onDoubleClicked: (m) => {
                var wx = canvas.worldX(m.x), wy = canvas.worldY(m.y)
                if (root.activeTool === 6) { backend.nodeAddAt(wx, wy, worldTol()); return }
                if (root.activeTool !== -1 && root.activeTool !== 7) return
                var wasText = root.activeTool === 7
                root.activeTool = 7
                if (backend.textBeginAt(wx, wy, worldTol())) {
                    // A text along an outline is edited with its own tool, and its handles.
                    if (backend.labelMode === 2) root.activeTool = 9
                } else if (!wasText) {
                    root.activeTool = -1
                    // A group: enter it (its members become directly selectable); on empty canvas
                    // inside a group, step back out.
                    if (backend.enterGroupAt(wx, wy, worldTol())) return
                    if (backend.nodePress(wx, wy, worldTol(), 0) === 4) {
                        backend.nodeRelease()
                        root.activeTool = 6
                    }
                }
            }

            // The ring menus, up until a click or Esc, also while text is edited: right-click (anywhere
            // but in the Node tool) for the context menu, a middle click (dragging still pans) for the
            // colour wheel.
            function openRing(colour, at) {
                if (radial.open || mode >= 0) return
                forceActiveFocus()    // Esc and Shift must reach the canvas
                radial.cursor = cursorShape
                radial.start(colour)
                var p = mapToItem(radial, at.x, at.y)
                radial.pointerAt(p.x, p.y)
            }
            // The colour wheel without a mouse (the key and the ring's button): it opens with nothing
            // in focus, and the same again closes it.
            function toggleColours() {
                if (radial.open) {
                    var wasWheel = radial.colourMode
                    radial.cancel()
                    if (wasWheel) return
                }
                openRing(true, mapFromItem(radial, radial.width / 2, radial.height / 2))
            }
            // The keyboard's Menu key: the context menu, and the same again closes it.
            function toggleContext() {
                if (radial.open) {
                    var wasContext = !radial.colourMode
                    radial.cancel()
                    if (wasContext) return
                }
                openRing(false, mapFromItem(radial, radial.width / 2, radial.height / 2))
            }
            // The wheels belong to the mouse and the touchpad's buttons; a finger on the screen draws, pans
            // and pinches, and must not open them.
            TapHandler {
                acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
                acceptedButtons: Qt.RightButton
                enabled: root.activeTool !== 6
                onPressedChanged: if (pressed) tool.openRing(false, point.position)
            }
            TapHandler {
                acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
                acceptedButtons: Qt.MiddleButton
                onTapped: (point) => tool.openRing(true, point.position)
            }

            // Right-click in the Node tool: a menu for the node or the line under the pointer.
            TapHandler {
                acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
                acceptedButtons: Qt.RightButton
                enabled: root.activeTool === 6
                onTapped: (ep, button) => {
                    var x = ep.position.x, y = ep.position.y
                    var wx = canvas.worldX(x), wy = canvas.worldY(y)
                    var kind = backend.nodeContext(wx, wy, tool.worldTol())
                    if (kind === 0) tool.openRing(false, ep.position)
                    else if (kind === 1) nodeMenu.popup(x, y)
                    else if (kind === 2) { lineMenu.wx = wx; lineMenu.wy = wy; lineMenu.popup(x, y) }
                }
            }
            Menu {
                id: nodeMenu
                MenuItem { text: "Break at Node"; onTriggered: root.pathCmd("break") }
                MenuItem { text: "Delete Node"; onTriggered: backend.nodeDelete() }
            }
            Menu {
                id: lineMenu
                property real wx: 0
                property real wy: 0
                MenuItem { text: "Add Node Here"; onTriggered: backend.nodeAddAt(lineMenu.wx, lineMenu.wy, tool.worldTol()) }
                MenuItem {
                    text: "Add Node and Break Here"
                    onTriggered: root.pathOpStatus = backend.nodeBreakAt(lineMenu.wx, lineMenu.wy, tool.worldTol()) === 0 ? "" : "That could not be done."
                }
            }
        }

        Connections {
            target: backend
            function onBusyChanged() {
                if (!backend.busy && tool.finishing) {
                    canvas.clearOverlay()
                    tool.finishing = false
                }
                tool.applyOverlay()
            }
        }
        Connections {
            target: canvas
            function onOverlayChanged() { tool.applyOverlay() }
        }

        // Grid lines, shown while grid snapping is on.
        Shape {
            id: gridLines
            anchors.fill: parent
            visible: backend.snapGrid
            // Rebuilt whenever the view or the grid spacing changes.
            readonly property var lines: {
                var out = []
                var s = canvas.scale, step = backend.gridStep
                if (!backend.snapGrid || step <= 0 || s <= 0) return out
                var ox = canvas.panX / canvas.dpr, oy = canvas.panY / canvas.dpr
                var w = width, h = height
                for (var x = Math.floor(ox / s / step) * step; x * s - ox <= w; x += step) {
                    var sx = Math.round(x * s - ox) + 0.5
                    out.push([Qt.point(sx, 0), Qt.point(sx, h)])
                }
                for (var y = Math.floor(oy / s / step) * step; y * s - oy <= h; y += step) {
                    var sy = Math.round(y * s - oy) + 0.5
                    out.push([Qt.point(0, sy), Qt.point(w, sy)])
                }
                return out
            }
            ShapePath {
                strokeColor: "#302979ff"
                strokeWidth: 1
                fillColor: "transparent"
                PathMultiline { paths: gridLines.lines }
            }
        }

        // Snap guides: the lines a drag has locked onto (above the selection outline).
        Rectangle {
            visible: backend.hasGuideX
            z: 5
            x: Math.round(backend.guideX * canvas.scale - canvas.panX / canvas.dpr)
            y: 0; width: 1; height: parent.height
            color: "#ff2d95"
        }
        Rectangle {
            visible: backend.hasGuideY
            z: 5
            x: 0; width: parent.width; height: 1
            y: Math.round(backend.guideY * canvas.scale - canvas.panY / canvas.dpr)
            color: "#ff2d95"
        }

        // The document's guide lines.
        Repeater {
            model: backend.showGuides ? root.guideList : []
            delegate: Rectangle {
                required property var modelData
                required property int index
                readonly property bool vert: modelData[0] === 1
                z: 4
                color: (tool.hoverGuide === index || tool.dragGuide === index) ? "#7ee8ff" : "#00b8d4"
                x: vert ? Math.round(modelData[1] * canvas.scale - canvas.panX / canvas.dpr) : 0
                y: vert ? 0 : Math.round(modelData[1] * canvas.scale - canvas.panY / canvas.dpr)
                width: vert ? 1 : canvas.width
                height: vert ? canvas.height : 1
            }
        }

        // The rulers: along the top and left edges, over the canvas (it is never resized for them).
        // Dragging out of one pulls a new guide; dropping it back on a ruler deletes it.
        Ruler {
            id: rulerH
            z: 9
            visible: ui.showRulers && !root.chromeHidden
            horizontal: true
            x: thickness; y: 0
            width: canvas.width - thickness; height: thickness
            scale: canvas.scale
            pan: canvas.panX / canvas.dpr + thickness
            unitPx: backend.unitPx(backend.pageUnit)
            unitName: backend.unitLabel(backend.pageUnit)
            marker: root.hoverX >= thickness ? root.hoverX - thickness : -1
            active: hArea.dragging
        }
        Ruler {
            id: rulerV
            z: 9
            visible: rulerH.visible
            horizontal: false
            x: 0; y: thickness
            width: thickness; height: canvas.height - thickness
            scale: canvas.scale
            pan: canvas.panY / canvas.dpr + thickness
            origin: backend.pageY
            unitPx: backend.unitPx(backend.pageUnit)
            unitName: backend.unitLabel(backend.pageUnit)
            marker: root.hoverY >= thickness ? root.hoverY - thickness : -1
            active: vArea.dragging
        }
        Rectangle {
            z: 9
            visible: rulerH.visible
            width: rulerH.thickness; height: rulerH.thickness
            color: Theme.window
            Rectangle { x: parent.width - 1; width: 1; height: parent.height; color: Theme.border }
            Rectangle { y: parent.height - 1; height: 1; width: parent.width; color: Theme.border }
            Label {
                anchors.centerIn: parent
                text: rulerH.unitName
                font.pixelSize: 8
                color: Theme.textDim
            }
        }
        MouseArea {
            id: hArea
            objectName: "rulerH"
            z: 10
            visible: rulerH.visible
            x: rulerH.x; y: rulerH.y; width: rulerH.width; height: rulerH.height
            cursorShape: Qt.SplitVCursor
            acceptedButtons: Qt.LeftButton
            property bool dragging: false
            onPressed: (m) => {
                var p = mapToItem(canvas, m.x, m.y)
                dragging = backend.guideNew(false, canvas.worldY(p.y)) >= 0
                tool.forceActiveFocus()
            }
            onPositionChanged: (m) => {
                if (!dragging) return
                var p = mapToItem(canvas, m.x, m.y)
                backend.guideMove(canvas.worldY(p.y), (m.modifiers & Qt.ControlModifier) !== 0)
            }
            onReleased: (m) => {
                if (!dragging) return
                var p = mapToItem(canvas, m.x, m.y)
                backend.guideEnd(!(p.y >= rulerH.height && p.y <= canvas.height))
                dragging = false
            }
            onCanceled: { if (dragging) { backend.guideEnd(true); dragging = false } }
        }
        MouseArea {
            id: vArea
            objectName: "rulerV"
            z: 10
            visible: rulerH.visible
            x: rulerV.x; y: rulerV.y; width: rulerV.width; height: rulerV.height
            cursorShape: Qt.SplitHCursor
            acceptedButtons: Qt.LeftButton
            property bool dragging: false
            onPressed: (m) => {
                var p = mapToItem(canvas, m.x, m.y)
                dragging = backend.guideNew(true, canvas.worldX(p.x)) >= 0
                tool.forceActiveFocus()
            }
            onPositionChanged: (m) => {
                if (!dragging) return
                var p = mapToItem(canvas, m.x, m.y)
                backend.guideMove(canvas.worldX(p.x), (m.modifiers & Qt.ControlModifier) !== 0)
            }
            onReleased: (m) => {
                if (!dragging) return
                var p = mapToItem(canvas, m.x, m.y)
                backend.guideEnd(!(p.x >= rulerV.width && p.x <= canvas.width))
                dragging = false
            }
            onCanceled: { if (dragging) { backend.guideEnd(true); dragging = false } }
        }

        // Selection bounds. While a drag preview is showing it follows the overlay.
        Rectangle {
            id: selBox
            readonly property bool previewing: canvas.overlayActive
            visible: backend.selectionCount > 0 && backend.selW >= 0 && root.activeTool !== 6 && root.activeTool !== 9 && !backend.textEditing   // typing has its own frame
            // Under the colour wheel the frame stands off the shape, so the shape's own outline can be seen.
            readonly property real pad: root.colourWheelUp ? 10 : 0
            x: backend.selX * canvas.scale - canvas.panX / canvas.dpr - pad
            y: backend.selY * canvas.scale - canvas.panY / canvas.dpr - pad
            width: backend.selW * canvas.scale + 2 * pad
            height: backend.selH * canvas.scale + 2 * pad
            color: "transparent"
            border.color: "#2979ff"
            border.width: 1
            // Item space -> screen: A l + (A - I)(x, y) + t, with (a b c d tx ty) = tool.shown.
            transform: Matrix4x4 {
                matrix: {
                    var m = selBox.previewing ? tool.shown : [1, 0, 0, 1, 0, 0]
                    return Qt.matrix4x4(m[0], m[2], 0, (m[0] - 1) * selBox.x + m[2] * selBox.y + m[4],
                                        m[1], m[3], 0, m[1] * selBox.x + (m[3] - 1) * selBox.y + m[5],
                                        0, 0, 1, 0,
                                        0, 0, 0, 1)
                }
            }
        }

        // Scale handles (8) and the rotation handle, hidden while a drag preview shows.
        Repeater {
            id: handleRepeater
            model: 9
            delegate: Item {
                id: hnd
                required property int index
                readonly property var fx: [0, 0.5, 1, 1, 1, 0.5, 0, 0]
                readonly property var fy: [0, 0, 0, 0.5, 1, 1, 1, 0.5]
                readonly property real bx: backend.selX * canvas.scale - canvas.panX / canvas.dpr
                readonly property real by: backend.selY * canvas.scale - canvas.panY / canvas.dpr
                readonly property real bw: backend.selW * canvas.scale
                readonly property real bh: backend.selH * canvas.scale
                visible: backend.selectionCount > 0 && !root.colourWheelUp && !canvas.overlayActive && !tool.dragging && root.activeTool !== 6 && root.activeTool !== 8 && root.activeTool !== 9 && root.activeTool !== 30 && !backend.textEditing
                x: index < 8 ? bx + fx[index] * bw : bx + bw / 2
                y: index < 8 ? by + fy[index] * bh : by - tool.handleGap
                Rectangle {
                    // Stem joining the rotation handle to the box.
                    visible: hnd.index === 8
                    x: -0.5; y: 0
                    width: 1; height: tool.handleGap
                    color: "#2979ff"
                }
                Rectangle {
                    x: -width / 2; y: -height / 2
                    width: hnd.index === 8 ? 10 : 8
                    height: width
                    radius: hnd.index === 8 ? width / 2 : 0
                    color: "white"
                    border.color: "#2979ff"
                    border.width: 1
                }
            }
        }

        // Preview of the shape being drawn.
        Item {
            id: preview
            visible: tool.mode === 3 && tool.dragging
            readonly property real s: canvas.scale
            readonly property real ox: canvas.panX / canvas.dpr
            readonly property real oy: canvas.panY / canvas.dpr
            readonly property real x0: backend.pvX0 * s - ox
            readonly property real y0: backend.pvY0 * s - oy
            readonly property real x1: backend.pvX1 * s - ox
            readonly property real y1: backend.pvY1 * s - oy
            Rectangle {
                visible: root.activeTool === 0
                radius: Math.min(backend.newCornerRadius * preview.s, Math.min(width, height) / 2)
                x: preview.x0; y: preview.y0
                width: preview.x1 - preview.x0; height: preview.y1 - preview.y0
                color: "#304a90d9"
                border.color: "#1e3250"
                border.width: 1
            }
            Shape {
                anchors.fill: parent
                visible: root.activeTool === 1
                ShapePath {
                    strokeColor: "#1e3250"
                    strokeWidth: 1
                    fillColor: "#304a90d9"
                    PathAngleArc {
                        centerX: (preview.x0 + preview.x1) / 2
                        centerY: (preview.y0 + preview.y1) / 2
                        radiusX: Math.abs(preview.x1 - preview.x0) / 2
                        radiusY: Math.abs(preview.y1 - preview.y0) / 2
                        startAngle: 0
                        sweepAngle: 360
                    }
                }
            }
            // A ready-made shape: its outline, made at the size of the box being dragged.
            Shape {
                visible: root.activeTool >= 10 && root.activeTool <= 21
                x: Math.min(preview.x0, preview.x1); y: Math.min(preview.y0, preview.y1)
                ShapePath {
                    strokeColor: "#1e3250"
                    strokeWidth: 1
                    fillColor: "#304a90d9"
                    PathSvg { path: root.activeTool >= 10 && root.activeTool <= 21 ? backend.presetPath(root.activeTool, Math.abs(preview.x1 - preview.x0), Math.abs(preview.y1 - preview.y0)) : "" }
                }
            }
            Shape {
                anchors.fill: parent
                visible: root.activeTool === 2
                ShapePath {
                    strokeColor: "#1e3250"
                    strokeWidth: 2
                    fillColor: "transparent"
                    startX: preview.x0
                    startY: preview.y0
                    PathLine { x: preview.x1; y: preview.y1 }
                }
            }
        }

        // The corner-radius handle: a yellow-edged circle on the top edge of a selected rectangle.
        Rectangle {
            id: radiusHandleItem
            readonly property bool shown: root.radiusPos !== null && root.activeTool <= 2
                                          && (!tool.dragging || tool.mode === 10)
            visible: shown
            // Same size and stroke as the corner handles (8 px, white, 1 px border), a circle, in yellow.
            width: 8; height: 8
            radius: width / 2
            color: "white"
            border.color: tool.mode === 10 ? "#e09b00" : "#f5b400"
            border.width: 1
            x: shown ? root.radiusPos[0] * canvas.scale - canvas.panX / canvas.dpr - width / 2 : 0
            y: shown ? root.radiusPos[1] * canvas.scale - canvas.panY / canvas.dpr - height / 2 : 0
        }

        // The box being dragged for new area text.
        Item {
            id: textPreview
            anchors.fill: parent
            visible: tool.mode === 9 && tool.dragging
            readonly property real s: canvas.scale
            Rectangle {
                x: backend.pvX0 * textPreview.s - canvas.panX / canvas.dpr
                y: backend.pvY0 * textPreview.s - canvas.panY / canvas.dpr
                width: (backend.pvX1 - backend.pvX0) * textPreview.s
                height: (backend.pvY1 - backend.pvY0) * textPreview.s
                color: "#202979ff"
                border.color: "#2979ff"
                border.width: 1
            }
        }

        // Text being edited: its frame, the selected characters and a blinking caret.
        Item {
            id: textOv
            anchors.fill: parent
            visible: backend.textEditing
            readonly property real s: canvas.scale
            readonly property real ox: canvas.panX / canvas.dpr
            readonly property real oy: canvas.panY / canvas.dpr
            property bool caretOn: true
            Timer {
                interval: 530; repeat: true; running: backend.textEditing
                onTriggered: textOv.caretOn = !textOv.caretOn
            }
            Connections {
                target: backend
                function onTextCaretChanged() { textOv.caretOn = true }
            }
            Shape {
                transform: [Scale { xScale: textOv.s; yScale: textOv.s }, Translate { x: -textOv.ox; y: -textOv.oy }]
                ShapePath {
                    strokeColor: "#802979ff"
                    strokeWidth: 1 / textOv.s
                    fillColor: "transparent"
                    PathSvg { path: backend.textFrame }
                }
                ShapePath {
                    strokeColor: "transparent"
                    fillColor: "#552979ff"
                    PathSvg { path: backend.textSelection }
                }
                ShapePath {
                    strokeColor: "#101010"
                    strokeWidth: 1.5 / textOv.s
                    fillColor: "transparent"
                    PathSvg { path: textOv.caretOn ? backend.textCaret : "" }
                }
            }
        }

        // The pen path being drawn: outline with the rubber band, then anchors and handles.
        Item {
            id: pen
            anchors.fill: parent
            visible: backend.penSvg !== ""
            readonly property real s: canvas.scale
            readonly property real ox: canvas.panX / canvas.dpr
            readonly property real oy: canvas.panY / canvas.dpr
            readonly property var pts: backend.penAnchors === "" ? [] : JSON.parse(backend.penAnchors)

            Shape {
                transform: [Scale { xScale: pen.s; yScale: pen.s }, Translate { x: -pen.ox; y: -pen.oy }]
                ShapePath {
                    strokeColor: "#1e3250"
                    strokeWidth: 1.5 / pen.s
                    fillColor: "#204a90d9"
                    PathSvg { path: backend.penSvg }
                }
            }
            Repeater {
                model: pen.pts
                delegate: Item {
                    required property var modelData
                    required property int index
                    readonly property real ax: modelData[0] * pen.s - pen.ox
                    readonly property real ay: modelData[1] * pen.s - pen.oy
                    readonly property real ix: modelData[2] * pen.s - pen.ox
                    readonly property real iy: modelData[3] * pen.s - pen.oy
                    readonly property real ex: modelData[4] * pen.s - pen.ox
                    readonly property real ey: modelData[5] * pen.s - pen.oy
                    readonly property bool smooth: Math.abs(ix - ax) + Math.abs(iy - ay) > 0.5
                    // Handle lines and ends.
                    Shape {
                        visible: smooth
                        ShapePath {
                            strokeColor: "#6080b0"; strokeWidth: 1; fillColor: "transparent"
                            startX: ix; startY: iy
                            PathLine { x: ex; y: ey }
                        }
                    }
                    Rectangle { visible: smooth; x: ix - 3; y: iy - 3; width: 6; height: 6; radius: 3; color: "white"; border.color: "#2979ff" }
                    Rectangle { visible: smooth; x: ex - 3; y: ey - 3; width: 6; height: 6; radius: 3; color: "white"; border.color: "#2979ff" }
                    // The anchor: the first one grows and turns green when a click would close the path.
                    Rectangle {
                        readonly property bool closing: index === 0 && backend.penClosable
                        x: ax - width / 2; y: ay - height / 2
                        width: closing ? 12 : 8; height: width
                        color: closing ? "#2ecc71" : (index === pen.pts.length - 1 ? "#2979ff" : "white")
                        border.color: closing ? "#1b8a4b" : "#2979ff"
                        border.width: 1.5
                    }
                }
            }
        }

        // Node editing: handle lines, handles and anchors of the path being edited.
        Item {
            id: nodes
            anchors.fill: parent
            visible: root.activeTool === 6 && backend.nodesJson !== ""
            readonly property real s: canvas.scale
            readonly property real ox: canvas.panX / canvas.dpr
            readonly property real oy: canvas.panY / canvas.dpr
            readonly property var info: backend.nodesJson === "" ? ({ subs: [], sel: null }) : JSON.parse(backend.nodesJson)

            Repeater {
                model: nodes.info.subs
                delegate: Item {
                    required property var modelData
                    required property int index
                    readonly property int sub: index
                    Repeater {
                        model: modelData.a
                        delegate: Item {
                            required property var modelData
                            required property int index
                            readonly property bool selected: nodes.info.sel !== null && nodes.info.sel[0] === sub && nodes.info.sel[1] === index
                            readonly property real ax: modelData[0] * nodes.s - nodes.ox
                            readonly property real ay: modelData[1] * nodes.s - nodes.oy
                            readonly property real ix: modelData[2] * nodes.s - nodes.ox
                            readonly property real iy: modelData[3] * nodes.s - nodes.oy
                            readonly property real ex: modelData[4] * nodes.s - nodes.ox
                            readonly property real ey: modelData[5] * nodes.s - nodes.oy
                            readonly property bool hasIn: Math.abs(ix - ax) + Math.abs(iy - ay) > 0.5
                            readonly property bool hasOut: Math.abs(ex - ax) + Math.abs(ey - ay) > 0.5
                            Shape {
                                visible: hasIn || hasOut
                                ShapePath {
                                    strokeColor: "#6080b0"; strokeWidth: 1; fillColor: "transparent"
                                    startX: hasIn ? ix : ax; startY: hasIn ? iy : ay
                                    PathLine { x: ax; y: ay }
                                    PathLine { x: hasOut ? ex : ax; y: hasOut ? ey : ay }
                                }
                            }
                            Rectangle { visible: hasIn; x: ix - 4; y: iy - 4; width: 8; height: 8; radius: 4; color: "white"; border.color: "#2979ff"; border.width: 1.5 }
                            Rectangle { visible: hasOut; x: ex - 4; y: ey - 4; width: 8; height: 8; radius: 4; color: "white"; border.color: "#2979ff"; border.width: 1.5 }
                            // Squares are corners, circles are smooth anchors; the selected one is filled.
                            Rectangle {
                                x: ax - 5; y: ay - 5; width: 10; height: 10
                                radius: modelData[6] ? 5 : 0
                                color: selected ? "#2979ff" : "white"
                                border.color: "#2979ff"; border.width: 1.5
                            }
                        }
                    }
                }
            }
        }

        // The gradient tool: the line (or ellipse) of the selected shape's gradient, its end handles
        // and its colour stops.
        Item {
            id: gradOverlay
            objectName: "gradientOverlay"
            anchors.fill: parent
            visible: root.activeTool === 8 && backend.gradientHandles !== ""
            readonly property real s: canvas.scale
            readonly property real ox: canvas.panX / canvas.dpr
            readonly property real oy: canvas.panY / canvas.dpr
            readonly property var info: backend.gradientHandles === "" ? null : JSON.parse(backend.gradientHandles)
            readonly property bool radial: info !== null && info.kind === "radial"
            function sx(p) { return p[0] * s - ox }
            function sy(p) { return p[1] * s - oy }
            // The ellipse through the two axes' ends, as screen points.
            readonly property var ring: {
                if (!info || !radial) return []
                var pts = []
                for (var i = 0; i <= 72; ++i) {
                    var t = i * Math.PI / 36
                    var u = Math.cos(t), v = Math.sin(t)
                    var wx = info.a[0] + u * (info.b[0] - info.a[0]) + v * (info.c[0] - info.a[0])
                    var wy = info.a[1] + u * (info.b[1] - info.a[1]) + v * (info.c[1] - info.a[1])
                    pts.push(Qt.point(wx * s - ox, wy * s - oy))
                }
                return pts
            }
            // A dark line under a light one reads on any background.
            Shape {
                visible: gradOverlay.info !== null
                ShapePath {
                    strokeColor: "#aa000000"; strokeWidth: 3; fillColor: "transparent"
                    startX: gradOverlay.info ? gradOverlay.sx(gradOverlay.info.a) : 0
                    startY: gradOverlay.info ? gradOverlay.sy(gradOverlay.info.a) : 0
                    PathLine { x: gradOverlay.info ? gradOverlay.sx(gradOverlay.info.b) : 0; y: gradOverlay.info ? gradOverlay.sy(gradOverlay.info.b) : 0 }
                }
                ShapePath {
                    strokeColor: "white"; strokeWidth: 1; fillColor: "transparent"
                    startX: gradOverlay.info ? gradOverlay.sx(gradOverlay.info.a) : 0
                    startY: gradOverlay.info ? gradOverlay.sy(gradOverlay.info.a) : 0
                    PathLine { x: gradOverlay.info ? gradOverlay.sx(gradOverlay.info.b) : 0; y: gradOverlay.info ? gradOverlay.sy(gradOverlay.info.b) : 0 }
                }
            }
            Shape {
                visible: gradOverlay.radial
                ShapePath {
                    strokeColor: "#aa000000"; strokeWidth: 3; fillColor: "transparent"
                    PathPolyline { path: gradOverlay.ring }
                }
                ShapePath {
                    strokeColor: "white"; strokeWidth: 1; strokeStyle: ShapePath.DashLine; fillColor: "transparent"
                    PathPolyline { path: gradOverlay.ring }
                }
                ShapePath {
                    strokeColor: "#aa000000"; strokeWidth: 3; fillColor: "transparent"
                    startX: gradOverlay.info ? gradOverlay.sx(gradOverlay.info.a) : 0
                    startY: gradOverlay.info ? gradOverlay.sy(gradOverlay.info.a) : 0
                    PathLine { x: gradOverlay.info ? gradOverlay.sx(gradOverlay.info.c) : 0; y: gradOverlay.info ? gradOverlay.sy(gradOverlay.info.c) : 0 }
                }
                ShapePath {
                    strokeColor: "white"; strokeWidth: 1; fillColor: "transparent"
                    startX: gradOverlay.info ? gradOverlay.sx(gradOverlay.info.a) : 0
                    startY: gradOverlay.info ? gradOverlay.sy(gradOverlay.info.a) : 0
                    PathLine { x: gradOverlay.info ? gradOverlay.sx(gradOverlay.info.c) : 0; y: gradOverlay.info ? gradOverlay.sy(gradOverlay.info.c) : 0 }
                }
            }
            // Colour stops on the line.
            Repeater {
                model: gradOverlay.info ? gradOverlay.info.stops : []
                delegate: Rectangle {
                    required property var modelData
                    objectName: "gradientStop"
                    x: gradOverlay.sx(modelData.p) - 6; y: gradOverlay.sy(modelData.p) - 6
                    width: 12; height: 12; radius: 2
                    color: modelData.c
                    border.color: "white"; border.width: 1.5
                    Rectangle { anchors.fill: parent; anchors.margins: -1.5; radius: 3.5; color: "transparent"; border.color: "#99000000"; border.width: 1 }
                }
            }
            // The end handles: large, white with a blue ring, as the scale handles are.
            Repeater {
                model: gradOverlay.info === null ? [] : (gradOverlay.radial ? [gradOverlay.info.a, gradOverlay.info.b, gradOverlay.info.c]
                                                                                : [gradOverlay.info.a, gradOverlay.info.b])
                delegate: Rectangle {
                    required property var modelData
                    required property int index
                    objectName: "gradientHandle" + index
                    x: gradOverlay.sx(modelData) - 6; y: gradOverlay.sy(modelData) - 6
                    width: 12; height: 12; radius: 6
                    color: "white"
                    border.color: "#2979ff"; border.width: 2
                }
            }
        }

        // The Shadow tool: one handle on the selected shape. Where it sits, from the shape's centre, is
        // where the shadow falls: its distance and direction are the shadow's offset.
        Item {
            id: shadowOverlay
            objectName: "shadowOverlay"
            anchors.fill: parent
            visible: root.activeTool === 30 && backend.selectionCount === 1
            readonly property real s: canvas.scale
            readonly property real ox: canvas.panX / canvas.dpr
            readonly property real oy: canvas.panY / canvas.dpr
            readonly property point centre: Qt.point((backend.selX + backend.selW / 2) * s - ox,
                                                     (backend.selY + backend.selH / 2) * s - oy)
            // The handle is twice as far from the centre as the shadow is: moving it 1 cm moves the shadow 0.5 cm.
            readonly property point handle: Qt.point(centre.x + (backend.shadowOn ? backend.shadowX : 0) * 2 * s,
                                                     centre.y + (backend.shadowOn ? backend.shadowY : 0) * 2 * s)
            Shape {
                ShapePath {
                    strokeColor: "#aa000000"; strokeWidth: 3; fillColor: "transparent"
                    startX: shadowOverlay.centre.x; startY: shadowOverlay.centre.y
                    PathLine { x: shadowOverlay.handle.x; y: shadowOverlay.handle.y }
                }
                ShapePath {
                    strokeColor: "white"; strokeWidth: 1; strokeStyle: ShapePath.DashLine; fillColor: "transparent"
                    startX: shadowOverlay.centre.x; startY: shadowOverlay.centre.y
                    PathLine { x: shadowOverlay.handle.x; y: shadowOverlay.handle.y }
                }
            }
            // Blur and Dark: a small strip under the shape, as the status pill is, each a line with a
            // round handle on it. The whole width of a row is the range.
            // Blur goes to 30, but what is useful is 1 to 12: the line is squared, so those take the
            // first two thirds of it and the finer settings are not a pixel apart.
            readonly property real blurMax: 30
            readonly property real stripW: 226
            readonly property real stripH: 58
            readonly property real stripX: centre.x - stripW / 2
            readonly property real stripY: (backend.selY + backend.selH) * s - oy + 22
            readonly property real trackX0: stripX + 56
            readonly property real trackW: 124
            readonly property real blurRowY: stripY + 17
            readonly property real darkRowY: stripY + 41
            readonly property real blurX: trackX0 + Math.sqrt(Math.min(blurMax, backend.shadowBlur) / blurMax) * trackW
            readonly property real darkX: trackX0 + Math.min(100, backend.shadowOpacity) / 100 * trackW
            // The strip is up while the shape has a shadow.
            readonly property bool stripUp: visible && backend.shadowOn
            function overStrip(x, y) { return stripUp && x >= stripX && x <= stripX + stripW && y >= stripY && y <= stripY + stripH }
            // 0 the blur row, 1 the dark row, -1 the labels or the gaps (nothing to set).
            function rowAt(x, y) {
                if (!overStrip(x, y) || x < trackX0 - 10 || x > trackX0 + trackW + 10) return -1
                return y < stripY + stripH / 2 ? 0 : 1
            }
            function fraction(x) { return Math.max(0, Math.min(1, (x - trackX0) / trackW)) }
            function blurAt(x) { var f = fraction(x); return Math.round(f * f * blurMax) }
            function darkAt(x) { return Math.round(fraction(x) * 100) }
            Rectangle {
                id: shadowStrip
                objectName: "shadowStrip"
                visible: shadowOverlay.stripUp
                x: shadowOverlay.stripX; y: shadowOverlay.stripY
                width: shadowOverlay.stripW; height: shadowOverlay.stripH
                radius: 15
                color: Theme.glass; border.color: Theme.divider; border.width: 1
                component Row_: Item {
                    id: srow
                    property string label: ""
                    property real rowY: 0
                    property real handleX: 0
                    property string valueText: ""
                    property string tip: ""
                    Text {
                        x: 14; y: srow.rowY - shadowOverlay.stripY - height / 2
                        text: srow.label; color: Theme.text; font.pixelSize: 12
                    }
                    Rectangle {
                        x: shadowOverlay.trackX0 - shadowOverlay.stripX; y: srow.rowY - shadowOverlay.stripY - 1.5
                        width: shadowOverlay.trackW; height: 3; radius: 1.5; color: "#40ffffff"
                    }
                    Rectangle {
                        x: shadowOverlay.trackX0 - shadowOverlay.stripX; y: srow.rowY - shadowOverlay.stripY - 1.5
                        width: srow.handleX - shadowOverlay.trackX0; height: 3; radius: 1.5; color: Theme.accent
                    }
                    Text {
                        x: shadowOverlay.trackX0 - shadowOverlay.stripX + shadowOverlay.trackW + 10
                        y: srow.rowY - shadowOverlay.stripY - height / 2
                        text: srow.valueText; color: Theme.textDim; font.pixelSize: 11
                    }
                    // As the scale handles: white, with a blue ring.
                    Rectangle {
                        x: srow.handleX - shadowOverlay.stripX - 6; y: srow.rowY - shadowOverlay.stripY - 6
                        width: 12; height: 12; radius: 6
                        color: "white"; border.color: "#2979ff"; border.width: 2
                        HoverHandler { id: srowHover }
                        ToolTip.visible: srowHover.hovered
                        ToolTip.delay: 450
                        ToolTip.text: srow.tip
                    }
                }
                Row_ {
                    objectName: "shadowBlurRow"
                    anchors.fill: parent
                    label: "Blur"; rowY: shadowOverlay.blurRowY; handleX: shadowOverlay.blurX
                    valueText: Math.round(backend.shadowBlur)
                    tip: "Blur: drag along the line. To the left the shadow is sharp, to the right it is soft. Most shadows want 4 to 12."
                }
                Row_ {
                    objectName: "shadowDarkRow"
                    anchors.fill: parent
                    label: "Dark"; rowY: shadowOverlay.darkRowY; handleX: shadowOverlay.darkX
                    valueText: Math.round(backend.shadowOpacity) + "%"
                    tip: "Dark: drag along the line. To the left the shadow is faint, to the right it is black."
                }
            }
            // Where the distance is measured from.
            Rectangle {
                x: shadowOverlay.centre.x - 3; y: shadowOverlay.centre.y - 3
                width: 6; height: 6; radius: 3
                color: "white"; border.color: "#2979ff"; border.width: 1
            }
            // As the scale handles: white, with a blue ring.
            Rectangle {
                objectName: "shadowHandle"
                x: shadowOverlay.handle.x - 6; y: shadowOverlay.handle.y - 6
                width: 12; height: 12; radius: 6
                color: "white"; border.color: "#2979ff"; border.width: 2
                HoverHandler { id: shadowHover }
                ToolTip.visible: shadowHover.hovered
                ToolTip.delay: 450
                ToolTip.text: "Shadow: drag to move it. The shadow falls in the direction of the handle from the centre of the shape, half as far."
            }
        }
        // The text-on-path tool: the line the text follows, a handle on it for where the text starts
        // (drag along the line), one beyond the text for how far off the line it sits, and Flip and
        // Inside buttons.
        Item {
            id: labelOverlay
            objectName: "labelOverlay"
            anchors.fill: parent
            visible: root.activeTool === 9 && root.labelInfo !== null
            readonly property real s: canvas.scale
            readonly property real ox: canvas.panX / canvas.dpr
            readonly property real oy: canvas.panY / canvas.dpr
            readonly property point start: root.labelInfo ? root.labelStartScreen() : Qt.point(0, 0)
            readonly property point offs: root.labelInfo ? root.labelOffsetScreen() : Qt.point(0, 0)
            // Where the stem to the offset handle meets the line.
            readonly property point under: {
                if (!root.labelInfo) return Qt.point(0, 0)
                var e = root.labelEndScreen(), u = root.labelInfo.eup
                return Qt.point(e.x - u[1] * root.labelOffsetShiftPx, e.y + u[0] * root.labelOffsetShiftPx)
            }
            readonly property var line: {
                if (!root.labelInfo) return []
                var pts = []
                var l = root.labelInfo.line
                for (var i = 0; i < l.length; ++i) pts.push(Qt.point(l[i][0] * s - ox, l[i][1] * s - oy))
                return pts
            }
            // A dark line under a light one reads on any background.
            Shape {
                ShapePath {
                    strokeColor: "#aa000000"; strokeWidth: 3; fillColor: "transparent"
                    PathPolyline { path: labelOverlay.line }
                }
                ShapePath {
                    strokeColor: "white"; strokeWidth: 1; strokeStyle: ShapePath.DashLine; fillColor: "transparent"
                    PathPolyline { path: labelOverlay.line }
                }
                ShapePath {
                    strokeColor: "#aa000000"; strokeWidth: 3; fillColor: "transparent"
                    startX: labelOverlay.under.x; startY: labelOverlay.under.y
                    PathLine { x: labelOverlay.offs.x; y: labelOverlay.offs.y }
                }
                ShapePath {
                    strokeColor: "white"; strokeWidth: 1; fillColor: "transparent"
                    startX: labelOverlay.under.x; startY: labelOverlay.under.y
                    PathLine { x: labelOverlay.offs.x; y: labelOverlay.offs.y }
                }
            }
            // Large, white with a blue ring, as the scale handles are.
            Rectangle {
                objectName: "labelHandleStart"
                x: labelOverlay.start.x - 6; y: labelOverlay.start.y - 6
                width: 12; height: 12; radius: 6
                color: "white"; border.color: "#2979ff"; border.width: 2
                HoverHandler { id: startHover }
                ToolTip.visible: startHover.hovered
                ToolTip.delay: 450
                ToolTip.text: "Start: drag along the line to move where the text begins"
            }
            Rectangle {
                objectName: "labelHandleOffset"
                x: labelOverlay.offs.x - 6; y: labelOverlay.offs.y - 6
                width: 12; height: 12; radius: 2
                color: "white"; border.color: "#2979ff"; border.width: 2
                HoverHandler { id: offsetHover }
                ToolTip.visible: offsetHover.hovered
                ToolTip.delay: 450
                ToolTip.text: "Offset: drag away from the line to lift the text off it, or across it to put it on the other side"
            }
            Rectangle {
                id: labelButtons
                objectName: "labelButtons"
                // On the side of the line the text is not.
                readonly property real away: root.labelInfo && root.labelInfo.dist < 0 ? 1 : -1
                // Clear of the handle whichever way the line runs: the box's own half size along that direction, plus a gap.
                readonly property real reach: root.labelInfo
                    ? 18 + Math.abs(root.labelInfo.up[0]) * width / 2 + Math.abs(root.labelInfo.up[1]) * height / 2 : 0
                x: labelOverlay.start.x + (root.labelInfo ? root.labelInfo.up[0] * away * reach : 0) - width / 2
                y: labelOverlay.start.y + (root.labelInfo ? root.labelInfo.up[1] * away * reach : 0) - height / 2
                width: buttonsRow.implicitWidth + 8; height: 28; radius: 14
                color: Theme.window; border.color: Theme.border
                Row {
                    id: buttonsRow
                    anchors.centerIn: parent
                    spacing: 2
                    Chip {
                        objectName: "labelFlip"
                        text: "Flip"
                        tip: "Run the text the other way round the line, to its other side"
                        onClicked: { backend.labelFlip(); tool.forceActiveFocus() }
                    }
                    Chip {
                        objectName: "labelInside"
                        text: "Inside"
                        tip: "Put the text back inside the shape"
                        onClicked: { backend.applyLabelMode(1); tool.forceActiveFocus() }
                    }
                }
            }
        }

        // The zoom, Fit and the snap toggles, floating at the bottom-right.
        // The message for an operation that did nothing ("Select at least two shapes.", "Already there.").
        Rectangle {
            id: toast
            objectName: "toast"
            z: 20
            anchors { horizontalCenter: parent.horizontalCenter; bottom: parent.bottom; bottomMargin: 18 }
            width: toastLabel.implicitWidth + 32
            height: 30
            radius: 15
            color: Theme.glass
            border.color: Theme.divider
            opacity: root.pathOpStatus !== "" ? 1 : 0
            visible: opacity > 0.01
            Behavior on opacity { NumberAnimation { duration: 140 } }
            Label { id: toastLabel; anchors.centerIn: parent; text: root.pathOpStatus; color: Theme.text; font.pixelSize: 12 }
            // A click dismisses it, and does not reach the canvas under it.
            MouseArea { anchors.fill: parent; onClicked: root.pathOpStatus = "" }
        }

        // The ring menus (prototype): see RadialMenu.qml. Colours show on the selection as you
        // move; while text is edited the colour is applied once, when a click keeps it.
        RadialMenu {
            id: radial
            anchors.fill: parent
            z: 50
            property var saved: null        // the colours new shapes had before the menu opened
            property int mark: 0            // the undo history when the menu opened
            property bool stopRun: false    // a stop's colour is being previewed
            readonly property var fillGradient: backend.styleFillGradient === "" ? null : JSON.parse(backend.styleFillGradient)
            groups: ["Document", "Object", "Layers", "Page"]
            // With something to set up, the Object card is up at once.
            openFirst: backend.selectionCount > 0 || backend.textEditing || [0, 5, 6, 7].indexOf(root.activeTool) >= 0 ? 1 : -1
            gradientMode: colourMode && !stroke && !shadow && !label && !textMode && fillGradient !== null
            // The colour the strip's hex field shows.
            function shownColour() {
                if (shadow) return backend.shadowColour || "#000000"
                if (label) return backend.labelColour || "#000000"
                if (stroke) return backend.styleStroke || backend.newStroke
                if (gradientMode && fillGradient && ringGradient.sel < fillGradient.stops.length) return fillGradient.stops[ringGradient.sel].c
                return backend.styleFill || backend.newFill
            }
            // What can be coloured, for the selection as it is now.
            function refreshTargets() {
                textMode = backend.textEditing
                strokeAllowed = !textMode || backend.textWholeSelected()
                // Only a shape that has a shadow: the wheel colours one, it does not make one (the Object card
                // and the Shadow tool do).
                shadowAllowed = !textMode && backend.selectionCount > 0 && backend.shadowOn
                labelAllowed = !textMode && backend.hasLabel
            }
            onStarted: {
                refreshTargets()
                stopRun = false
                ringGradient.sel = 0
                if (textMode) return
                saved = [backend.newFill, backend.newFillOn, backend.newStroke, backend.newStrokeOn]
                mark = backend.historyMark()
            }
            // Kept open: a click off the rings picks what is under it, as the Select tool does. The wheel then
            // colours that, and what it had kept stays kept.
            function pickUnder(x, y, shift, ctrl) {
                if (textMode) return
                if (chosen) revertPreview()
                chosen = false
                var q = canvas.mapFromItem(radialCatcher, x, y)
                backend.press(canvas.worldX(q.x), canvas.worldY(q.y), 4 / canvas.scale, shift, ctrl)
                refreshTargets()
                if (!allowed(target)) setTarget(0)
                ringGradient.sel = 0
                saved = [backend.newFill, backend.newFillOn, backend.newStroke, backend.newStrokeOn]
                mark = backend.historyMark()
            }
            // What `setFill` / `setStroke` take for a pick: "no colour" keeps the colour it had.
            function put(c, stroke, on) {
                var old = stroke ? backend.styleStroke || (textMode ? "" : saved[2]) : backend.styleFill || (textMode ? "" : saved[0])
                var colour = on ? c.toString() : old || "#000000"
                if (stroke) backend.setStroke(colour, on); else backend.setFill(colour, on)
            }
            onPreview: (c, stroke, on) => {
                if (textMode) return
                if (radial.shadow) { backend.applyShadowColour(c.toString(), on); return }
                if (radial.label) { backend.applyLabelColour(c.toString()); return }
                if (!gradientMode || !on) { put(c, stroke, on); return }     // "no fill" takes the gradient too
                var stops = ringGradient.copyStops()
                if (ringGradient.sel >= stops.length) return
                stops[ringGradient.sel].c = c.toString()
                backend.setFillGradient(ringGradient.kind, ringGradient.angle, JSON.stringify(stops), stopRun)
                stopRun = true
            }
            sticky: ui.wheelSticky
            onKeepStop: {
                backend.sealPreview(); stopRun = false
                // Kept open: what was kept is the new starting point (an Esc takes back only what is previewed).
                if (sticky && !textMode) { saved = [backend.newFill, backend.newFillOn, backend.newStroke, backend.newStrokeOn]; mark = backend.historyMark() }
            }
            onCommitted: (c, stroke, on) => {
                backend.sealPreview()
                put(c, stroke, on)
                backend.sealPreview()
            }
            onRevert: {
                if (textMode) return
                if (radial.shadow) { backend.revertShadowPreview(); return }
                if (radial.label) { backend.revertLabelPreview(); return }
                if (stopRun) {
                    backend.revertGradientPreview()
                    stopRun = false
                    return
                }
                backend.revertPreview(stroke)
                backend.newFill = saved[0]; backend.newFillOn = saved[1]
                backend.newStroke = saved[2]; backend.newStrokeOn = saved[3]
            }
            onAborted: {
                if (textMode || !colourMode) return     // the context menu's changes are ordinary edits
                backend.discardTo(mark)
                backend.newFill = saved[0]; backend.newFillOn = saved[1]
                backend.newStroke = saved[2]; backend.newStrokeOn = saved[3]
            }
            onFinished: {
                if (!textMode) backend.sealPreview()
                if (root.inStrip(root.activeFocusItem)) tool.forceActiveFocus()
            }
            Connections {
                target: root
                function onActiveChanged() { if (!root.active) radial.cancel() }
            }
        }

        // While the radial menu is up this takes every move, click and wheel turn anywhere in the window,
        // so nothing under it (the drawing, the bars) can be touched; the pointer keeps its shape.
        MouseArea {
            id: radialCatcher
            parent: root.contentItem
            anchors.fill: parent
            z: 1000
            visible: radial.open     // hidden, not just disabled: a disabled area still sets its cursor
            enabled: radial.open
            hoverEnabled: true
            acceptedButtons: Qt.AllButtons
            cursorShape: radial.cursor
            onWheel: (w) => {
                w.accepted = true
                // Off the rings: the wheel moves and zooms the view, as over the drawing.
                var p = mapToItem(radial, w.x, w.y)
                if (root.viewMoves && !radial.overRings(p.x, p.y)) {
                    var q = wheel.mapFromItem(radialCatcher, w.x, w.y)
                    wheel.scroll(w, q.x, q.y)
                } else radial.wheelTurn(w.angleDelta.y)
            }
            // On the click, not the press, so the press and release both end here before this switches off.
            onClicked: (m) => {
                if (panning) { panning = false; return }
                if (m.button === Qt.MiddleButton) { radial.wheelClick(); return }
                var p = mapToItem(radial, m.x, m.y)
                if (m.button === Qt.RightButton) { radial.back(p.x, p.y); return }
                if (root.inStrip(root.activeFocusItem)) tool.forceActiveFocus()    // a number box keeps what was typed
                // Kept open, off the rings: select what is there.
                if (radial.sticky && radial.colourMode && m.button === Qt.LeftButton && !radial.onBackButton(p.x, p.y)) {
                    radial.pointerAt(p.x, p.y)
                    if (radial.hover < 0 && radial.shade < 0) {
                        radial.pickUnder(m.x, m.y, (m.modifiers & Qt.ShiftModifier) !== 0, (m.modifiers & Qt.ControlModifier) !== 0)
                        return
                    }
                }
                radial.click(p.x, p.y)
            }
            // A drag moves the view, as the Hand tool does, and is not a click.
            property real pressX: 0
            property real pressY: 0
            property real lastX: 0
            property real lastY: 0
            property bool panning: false
            onPressed: (m) => { pressX = lastX = m.x; pressY = lastY = m.y; panning = false }
            onPositionChanged: (m) => {
                if (root.viewMoves && (pressedButtons & Qt.LeftButton)) {
                    if (!panning && Math.hypot(m.x - pressX, m.y - pressY) > 4) panning = true
                    if (panning) {
                        canvas.panBy(m.x - lastX, m.y - lastY)
                        lastX = m.x; lastY = m.y
                        return
                    }
                }
                var p = mapToItem(radial, m.x, m.y); radial.pointerAt(p.x, p.y)
            }
        }

        // Along the top while the colour wheel is open, like the context menu's view settings: across the
        // whole width, in one row (a second only when it does not fit). What is being coloured, a colour by
        // its code, the colours the document uses and the gradient editor. Above the menu's pointer area,
        // so that it can be clicked and typed into.
        Rectangle {
            id: strip
            parent: root.contentItem
            z: 1001
            visible: radial.open && radial.colourMode
            x: 0
            width: parent.width
            height: stripColumn.implicitHeight + 12
            y: 0
            color: Theme.window
            Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: Theme.border }
            readonly property string colour: radial.open ? radial.shownColour() : ""
            function showColour() { hexField.text = radial.shownColour(); hexField.bad = false }
            // Below the tabs and the ruler when they are showing.
            onVisibleChanged: if (visible) {
                y = Math.round(Math.max(tabbar.visible ? tabbar.y + tabbar.height : 0,
                                        rulerH.visible ? rulerH.y + rulerH.height : 0))
                showColour()
            }
            onColourChanged: if (visible && !radial.chosen && !hexField.activeFocus) showColour()
            // Once a previewed colour has been kept or taken back.
            Connections {
                target: radial
                function onChosenChanged() { if (strip.visible && !radial.chosen && !hexField.activeFocus) strip.showColour() }
            }
            // Escape pressed in one of the strip's controls (the angle slider keeps the keyboard).
            Keys.onShortcutOverride: (e) => { if (e.key === Qt.Key_Escape) e.accepted = true }
            Keys.onEscapePressed: radial.abort()
            HoverHandler { onHoveredChanged: if (hovered) radial.focusOn(-1, -1) }
            MouseArea { anchors.fill: parent; acceptedButtons: Qt.AllButtons; onWheel: (w) => w.accepted = true }
            Flow {
              id: stripColumn
              // As wide as its parts need, centred; the whole width, wrapping, when they do not fit.
              readonly property real wanted: stripRow.implicitWidth
                                             + (usedRow.visible ? 16 + usedRow.implicitWidth : 0)
                                             + (ringGradient.visible ? 16 + ringGradient.width : 0)
              width: Math.min(strip.width - 16, wanted)
              anchors.horizontalCenter: parent.horizontalCenter
              y: 6
              spacing: 16
              Row {
                id: stripRow
                spacing: 6
                StripButton {
                    objectName: "ringKeep"
                    text: "Keep open"
                    on: ui.wheelSticky
                    tip: "Stay open after a colour is picked; drag to move the view, Esc closes"
                    onClicked: ui.wheelSticky = !ui.wheelSticky
                }
                Item { width: 14; height: 1 }      // a gap between the mode and what is being coloured
                // What is coloured: Fill, Stroke or Shadow. Shift and Alt change it as well.
                StripButton {
                    objectName: "ringTarget"
                    text: ["Fill", "Stroke", "Shadow", "Label"][radial.target] + "  \u25BE"
                    on: targetMenu.visible
                    tip: "What the colour is for (Shift goes on to the next)"
                    onClicked: targetMenu.visible ? targetMenu.close() : targetMenu.popup(0, height + 2)
                    Menu {
                        id: targetMenu
                        Repeater {
                            model: ["Fill", "Stroke", "Shadow", "Label"]
                            delegate: MenuItem {
                                required property int index
                                required property string modelData
                                text: modelData
                                checkable: true
                                checked: radial.target === index
                                enabled: radial.allowed(index)
                                onTriggered: if (radial.target !== index) {
                                    radial.setTarget(index)
                                    strip.showColour()
                                }
                            }
                        }
                    }
                }
                TextField {
                    id: hexField
                    objectName: "ringHex"
                    property bool bad: false
                    width: 96; height: 26
                    topPadding: 0; bottomPadding: 0
                    verticalAlignment: TextInput.AlignVCenter
                    selectByMouse: true
                    placeholderText: "#rrggbb"
                    color: bad ? "#ff6b6b" : Theme.text
                    onTextEdited: bad = false
                    onAccepted: {
                        var t = text.trim().replace(/^#/, "")
                        if (/^([0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/.test(t)) radial.keep(Qt.color("#" + t))
                        else bad = true
                    }
                    Keys.onShortcutOverride: (e) => { if (e.key === Qt.Key_Escape) e.accepted = true }
                    Keys.onEscapePressed: radial.abort()
                }
                StripButton {
                    objectName: "ringDone"
                    visible: radial.gradientMode
                    text: "Done"
                    onClicked: radial.finish()
                }
              }
              // The colours most used in the document, as in the status bar.
              Row {
                id: usedRow
                objectName: "ringUsed"
                visible: root.usedColours.length > 0
                height: 26
                spacing: 4
                Repeater {
                    model: root.usedColours
                    delegate: Rectangle {
                        id: usedSwatch
                        required property string modelData
                        width: 22; height: 22; radius: 4
                        color: modelData
                        border.width: usedHover.hovered ? 3 : 1
                        border.color: usedHover.hovered ? radial.focusColor : "#80ffffff"
                        HoverHandler { id: usedHover }
                        TapHandler { onTapped: radial.keep(Qt.color(usedSwatch.modelData)) }
                    }
                }
              }
              GradientEditor {
                id: ringGradient
                objectName: "ringGradient"
                wide: true
                showPicker: false
                width: childrenRect.width
                height: 26
                // Only a fill can be a gradient: outlines, shadows and labels take one colour, and there is nothing to fill without a selection.
                visible: radial.target === 0 && !radial.textMode && backend.selectionCount > 0
                solid: Qt.color(backend.styleFill || backend.newFill)
                grad: radial.fillGradient
                onSolidPicked: (c) => { backend.sealPreview(); backend.setFill(c.toString(), true); backend.sealPreview() }
                onGradientEdited: (kind, angle, stops, merge) => backend.setFillGradient(kind, angle, stops, merge)
              }
            }
        }

        // Around the context menu: the card of the quadrant that is open, on its side of the ring, and
        // Undo and Redo in the ring's open middle.
        Rectangle {
            id: cards
            parent: root.contentItem
            z: 1001
            readonly property var engine: backend     // inside the loaders `backend` is the item's own property
            readonly property color ink: "#6cc8ff"    // the logo's light blue, for the cards' words and pictures
            palette { windowText: cards.ink; text: cards.ink; buttonText: cards.ink }
            readonly property bool onRight: radial.card === 1 || radial.card === 2
            readonly property real clear: radial.ring + 14     // from the middle to the card's near side
            visible: radial.card >= 0
            // The ring's middle, which is that of the drawing area and not of the window.
            readonly property real middle: radial.open ? radial.mapToItem(parent, radial.width / 2, 0).x : 0
            width: Math.min(430, Math.max(300, (onRight ? parent.width - middle : middle) - clear - 8))
            height: Math.min(parent.height - 16, cardColumn.implicitHeight + 20)
            x: Math.max(8, Math.min(parent.width - width - 8, middle + (onRight ? clear : -clear - width)))
            // Level with its quadrant: from the ring's top downwards, or up from its bottom.
            // The top ones start a little above the ring; all stay clear of the status bar where they fit.
            y: Math.max(8, Math.min(parent.height - height - 48, radial.card < 2
                    ? radial.mapToItem(parent, 0, radial.height / 2 - radial.ring).y - 80
                    : radial.mapToItem(parent, 0, radial.height / 2 + radial.ring).y - height))
            radius: 10
            color: Theme.window
            border.color: Theme.border
            Keys.onShortcutOverride: (e) => { if (e.key === Qt.Key_Escape) e.accepted = true }
            Keys.onEscapePressed: radial.cancel()
            // What opens a dialog, and the file commands, close the menu; the rest leave it up.
            function run(entry) {
                if (root.inStrip(root.activeFocusItem)) tool.forceActiveFocus()
                var action = entry.a, done = entry.done === true
                if (done) radial.finish()
                action.trigger()
            }
            MouseArea { anchors.fill: parent; hoverEnabled: true; acceptedButtons: Qt.AllButtons; onEntered: radial.focusOn(-1, -1); onWheel: {}
                        onClicked: (e) => { if (e.button === Qt.RightButton) radial.cancel() } }
            Flickable {
                anchors { fill: parent; margins: 10 }
                contentHeight: cardColumn.implicitHeight
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                interactive: contentHeight > height
                Column {
                    id: cardColumn
                    width: parent.width
                    spacing: 10
                    Label { text: radial.card >= 0 ? radial.groups[radial.card] : ""; font.bold: true; font.pixelSize: 15 }

                    // Document.
                    Column {
                        width: parent.width; spacing: 8
                        visible: radial.card === 0
                        CardSection {
                            title: "File"
                            entries: [{ a: actNew, t: "New", done: true }, { a: actOpen, t: "Open\u2026", done: true }, { a: actSave, t: "Save", done: true }, { a: actSaveAs, t: "Save as\u2026", done: true }, { a: actCloseTab, t: "Close", done: true }]
                            onPicked: (entry) => cards.run(entry)
                        }
                        CardSection {
                            title: "Tabs"
                            entries: [{ a: actPrevTab, t: "Previous", done: true }, { a: actNextTab, t: "Next", done: true }]
                            onPicked: (entry) => cards.run(entry)
                        }
                        CardSection {
                            title: "Import"
                            entries: [{ a: actImportSvg, t: "SVG", done: true }, { a: actImportPdf, t: "PDF", done: true }, { a: actImportPptx, t: "PPTX template", done: true }, { a: actPlaceImage, t: "Image", done: true }]
                            onPicked: (entry) => cards.run(entry)
                        }
                        CardSection {
                            title: "Export"
                            entries: [{ a: actExportPng, t: "PNG", done: true }, { a: actExportPdf, t: "PDF", done: true }, { a: actExportSvg, t: "SVG", done: true }, { a: actExportPptx, t: "PPTX", done: true }]
                            onPicked: (entry) => cards.run(entry)
                        }
                        CardSection {
                            title: "Application"
                            entries: [{ a: actDocSetup, t: "Document setup", done: true }, { a: actPrefs, t: "Preferences", done: true }, { a: actQuit, t: "Quit", done: true }]
                            onPicked: (entry) => cards.run(entry)
                        }
                    }

                    // Object.
                    Column {
                        width: parent.width; spacing: 8
                        visible: radial.card === 1
                        Loader {
                            id: settingsLoader
                            active: radial.card === 1
                            width: parent.width
                            sourceComponent: OptionsBar {
                                objectName: "ringOptions"
                                backend: cards.engine
                                ink: cards.ink
                                inkDim: cards.ink
                                width: settingsLoader.width
                                color: "transparent"
                                rectActive: root.activeTool === 0 || backend.rectSelected
                                textActive: root.activeTool === 7 || backend.textEditing
                                nodeActive: root.activeTool === 6
                                penActive: root.activeTool === 5
                                gradientActive: root.activeTool === 8
                                linked: ui.keepProportions
                                onLinkedChanged: ui.keepProportions = linked
                                onPathCommand: (name) => root.pathCmd(name)
                                onTextStyle: (json) => cards.engine.textSetStyle(json)
                                onDone: tool.forceActiveFocus()
                            }
                        }
                        CardSection {
                            title: "Edit"
                            entries: [{ a: actCut, t: "Cut", icon: "cut" }, { a: actCopy, t: "Copy", icon: "copy" }, { a: actPaste, t: "Paste", icon: "paste" }, { a: actPasteInPlace, t: "Paste in place", icon: "pasteInPlace" }, { a: actDuplicate, t: "Duplicate", icon: "duplicate" }, { a: actDelete, t: "Delete", icon: "delete" }, { a: actSelectAll, t: "Select all", icon: "selectAll" }, { a: actSelectNone, t: "Select none", icon: "selectNone" }]
                            onPicked: (entry) => cards.run(entry)
                        }
                        CardSection {
                            title: "Order"
                            entries: [{ a: actFront, t: "To front", icon: "front" }, { a: actForward, t: "Forward", icon: "forward" }, { a: actBackward, t: "Backward", icon: "backward" }, { a: actBack, t: "To back", icon: "back" }]
                            onPicked: (entry) => cards.run(entry)
                        }
                        CardSection {
                            title: "Group and lock"
                            entries: [{ a: actGroup, t: "Group", icon: "group" }, { a: actUngroup, t: "Ungroup", icon: "ungroup" }, { a: actUngroupAll, t: "Ungroup all", icon: "ungroupAll" }, { a: actLock, t: "Lock", icon: "lock" }, { a: actUnlockPage, t: "Unlock all", icon: "unlock" }]
                            onPicked: (entry) => cards.run(entry)
                        }
                        Column {
                            width: parent.width
                            spacing: 4
                            Label { text: "Align and distribute"; color: cards.ink }
                            Row {
                                spacing: 14
                                Column {
                                    spacing: 4
                                    Row {
                                        spacing: 4
                                        Repeater {
                                            model: [{ a: actAlignLeft, t: "Left", align: 0 }, { a: actAlignCenter, t: "Centre", align: 1 }, { a: actAlignRight, t: "Right", align: 2 }, { a: actDistributeCentersH, t: "Centres across", align: 6 }, { a: actDistributeGapsH, t: "Spaces across", align: 8 }]
                                            delegate: CardButton {
                                                required property var modelData
                                                entry: modelData
                                                onClicked: cards.run(entry)
                                            }
                                        }
                                    }
                                    Row {
                                        spacing: 4
                                        Repeater {
                                            model: [{ a: actAlignTop, t: "Top", align: 3 }, { a: actAlignMiddle, t: "Middle", align: 4 }, { a: actAlignBottom, t: "Bottom", align: 5 }, { a: actDistributeCentersV, t: "Centres down", align: 7 }, { a: actDistributeGapsV, t: "Spaces down", align: 9 }]
                                            delegate: CardButton {
                                                required property var modelData
                                                entry: modelData
                                                onClicked: cards.run(entry)
                                            }
                                        }
                                    }
                                }
                                CardButton {
                                    anchors.verticalCenter: parent.verticalCenter
                                    entry: ({ a: actAlignPage, t: "To page", icon: "toPage", forced: backend.selectionCount === 1 })
                                    onClicked: cards.run(entry)
                                }
                            }
                        }
                        CardSection {
                            title: "Combine and path"
                            entries: [{ a: actUnion, t: "Union", icon: "union" }, { a: actSubtract, t: "Subtract", icon: "subtract" }, { a: actIntersect, t: "Intersect", icon: "intersect" }, { a: actExclude, t: "Exclude", icon: "exclude" }, { a: actToPath, t: "To path", icon: "toPath" }, { a: actReverse, t: "Reverse", icon: "reverse" }, { a: actJoin, t: "Join", icon: "join" }, { a: actBreak, t: "Break at node", icon: "break" }]
                            onPicked: (entry) => cards.run(entry)
                        }
                    }

                    // Page.
                    Column {
                        width: parent.width; spacing: 8
                        visible: radial.card === 3
                        Label { text: "Page " + (backend.pageIndex + 1) + " of " + backend.pageCount; color: cards.ink }
                        CardSection {
                            title: ""
                            entries: [{ a: actPrevPage, t: "Previous" }, { a: actNextPage, t: "Next" }, { a: actAddPage, t: "Add" }, { a: actDuplicatePage, t: "Duplicate" }, { a: actPageUp, t: "Move up" }, { a: actPageDown, t: "Move down" }, { a: actDeletePage, t: "Delete" }, { a: actPageDesign, t: "Design\u2026", done: true }]
                            onPicked: (entry) => cards.run(entry)
                        }
                    }

                    // Layers.
                    Loader {
                        id: layersLoader
                        visible: radial.card === 2
                        active: radial.card === 2
                        width: parent.width
                        height: visible && item ? item.contentHeight : 0
                        sourceComponent: LayersList {
                            objectName: "ringLayers"
                            backend: cards.engine
                            ink: cards.ink
                        }
                    }
                }
            }
        }
        Row {
            id: history
            parent: root.contentItem
            z: 1001
            visible: radial.open && !radial.colourMode
            spacing: 6
            x: Math.round(cards.middle - width / 2)
            y: radial.mapToItem(parent, 0, radial.height / 2 + radial.hole).y - height - 30
            Repeater {
                model: [{ name: "ringUndo", tip: "Undo", icon: "undo", a: actUndo },
                        { name: "ringColours", tip: "Colours" + (keys.seq("color.wheel") === "" ? "" : " (" + keys.seq("color.wheel") + ")"), icon: "colours", a: null }, { name: "ringRedo", tip: "Redo", icon: "redo", a: actRedo }]
                delegate: Button {
                    required property var modelData
                    objectName: modelData.name
                    implicitWidth: 40; implicitHeight: 36; padding: 0
                    focusPolicy: Qt.NoFocus
                    enabled: modelData.a === null || modelData.a.enabled
                    onClicked: modelData.a === null ? tool.toggleColours() : modelData.a.trigger()
                    // Solid even when off, to be seen over a white page; only the picture dims.
                    background: Rectangle { radius: 4; color: parent.hovered && parent.enabled ? "#3a3d45" : "#26282e"; border.color: Theme.border }
                    contentItem: Item { CardIcon { anchors.centerIn: parent; kind: modelData.icon; ink: cards.ink; opacity: modelData.a === null || modelData.a.enabled ? 1 : 0.35 } }
                    ToolTip.visible: hovered
                    ToolTip.delay: 400
                    ToolTip.text: modelData.tip
                }
            }
        }

        // The view settings along the top while the context menu is open, like a toolbar: across the whole
        // width, in groups (zoom, what the pointer snaps to, what is shown, the window, where the tool dock
        // sits) that flow onto a second row only when they do not fit. A button that cannot be used is
        // grey; one that is a switch shows whether it is on. The menu stays open.
        Rectangle {
            id: viewStrip
            objectName: "viewStrip"
            parent: root.contentItem
            z: 1001
            visible: radial.open && !radial.colourMode
            readonly property var groups: [
                { name: "Zoom", entries: [
                    { t: "In", a: actZoomIn }, { t: "Out", a: actZoomOut }, { t: "Fit", a: actFit, state: "all" },
                    { t: "Page", a: actFitPage, state: "page" }, { t: "All pages", a: actFitAllPages, state: "pages" },
                    { t: "100%", a: actActual, state: "actual" }, { t: "Selection", a: actZoomSel }] },
                { name: "Snap to", entries: [
                    { t: "Grid", a: actGrid }, { t: "Objects", a: actObjSnap }, { t: "Guides", a: actGuideSnap }] },
                { name: "Show", entries: [
                    { t: "Rulers", a: actRulers }, { t: "Guide lines", a: actShowGuides }, { t: "Clear guides", a: actClearGuides }] },
                { name: "Window", entries: [
                    { t: "Hide bars", a: actChrome, state: "chrome" }, { t: "Full screen", a: actFullscreen, state: "fullscreen" }] },
                { name: "Toolbar", entries: [
                    { t: "Left", a: actSideLeft }, { t: "Right", a: actSideRight }, { t: "Top", a: actSideTop }, { t: "Bottom", a: actSideBottom }] }]
            x: 0
            width: root.contentItem.width
            height: viewFlow.implicitHeight + 10
            y: 0
            // Below the tabs and the ruler when they are showing.
            onVisibleChanged: if (visible) y = Math.round(Math.max(tabbar.visible ? tabbar.y + tabbar.height : 0,
                                                                   rulerH.visible ? rulerH.y + rulerH.height : 0))
            color: Theme.window
            Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: Theme.border }
            // The groups go across, centred, and on to a next row only when they would not fit: the rows are
            // worked out here from each group's own width, which a hidden copy of them measures.
            property var widths: []
            readonly property real avail: width - 16
            readonly property var layoutRows: {
                // Only while it is showing: resizing the window must not rebuild a hidden bar's buttons.
                if (!visible) return []
                var rowsOut = [], cur = [], used = 0
                for (var i = 0; i < groups.length; i++) {
                    var w = widths[i] || 0
                    if (cur.length > 0 && used + 16 + w > avail) { rowsOut.push(cur); cur = []; used = 0 }
                    if (cur.length > 0) used += 16
                    cur.push(i); used += w
                }
                if (cur.length > 0) rowsOut.push(cur)
                return rowsOut
            }
            function measured(i, w) {
                var copy = widths.slice()
                copy[i] = w
                widths = copy
            }
            Repeater {
                model: viewStrip.groups
                delegate: ViewGroup {
                    required property int index
                    required property var modelData
                    group: modelData
                    measuring: true
                    visible: false
                    onImplicitWidthChanged: viewStrip.measured(index, implicitWidth)
                    Component.onCompleted: viewStrip.measured(index, implicitWidth)
                }
            }
            Column {
                id: viewFlow
                x: 8; y: 5
                width: parent.width - 16
                spacing: 3
                Repeater {
                    model: viewStrip.layoutRows
                    delegate: Row {
                        id: rowLine
                        required property var modelData
                        anchors.horizontalCenter: parent.horizontalCenter
                        spacing: 16
                        Repeater {
                            model: rowLine.modelData
                            delegate: ViewGroup {
                                required property int modelData
                                group: viewStrip.groups[modelData]
                            }
                        }
                    }
                }
            }
        }

        StatusPill {
            id: pill
            z: 20
            zoom: canvas.scale
            zoomIndex: canvas.zoomIndex
            linked: ui.keepProportions
            altDown: root.altDown
            onLockToggled: ui.keepProportions = !ui.keepProportions
            hasSize: backend.selectionCount > 0 && backend.geomW > 0
            sizeW: backend.geomW / backend.unitPx(backend.pageUnit)
            sizeH: backend.geomH / backend.unitPx(backend.pageUnit)
            sizeUnit: backend.unitLabel(backend.pageUnit)
            docColors: root.usedColours
            onSwatchClicked: (c, stroke) => { if (stroke) backend.setStroke(c, true); else backend.setFill(c, true) }
            fitActive: root.fitScale > 0 && Math.abs(canvas.scale - root.fitScale) < 1e-9
            onZoomTo: (index) => canvas.zoomAt(index - canvas.zoomIndex, canvas.width / 2, canvas.height / 2)
            gridAction: actGrid
            guidesAction: actGuideSnap
            snapAction: actObjSnap
            pageCount: backend.pageCount
            pageIndex: backend.pageIndex
            pageActions: ({ prev: actPrevPage, next: actNextPage, add: actAddPage, duplicate: actDuplicatePage,
                            remove: actDeletePage, up: actPageUp, down: actPageDown })
            shown: !root.chromeHidden
            onFit: root.fitAll()
        }

        // The tool dock floats over the canvas (it never resizes it).
        Toolbar {
            id: dock
            z: 20
            side: ui.toolbarSide
            inset: rulerH.visible ? rulerH.thickness : 0
            topInset: viewStrip.visible ? viewStrip.y + viewStrip.height : 0     // under the context menu's view strip
            current: root.penForLabel ? 9 : root.activeTool
            keyLabels: ({"9": keys.seq("tool.textpath"), "-1": keys.seq("tool.select"), "0": keys.seq("tool.rect"), "1": keys.seq("tool.ellipse"),
                         "2": keys.seq("tool.line"), "5": keys.seq("tool.pen"), "6": keys.seq("tool.node"),
                         "7": keys.seq("tool.text"), "8": keys.seq("tool.gradient"), "30": keys.seq("tool.shadow"), "3": keys.seq("tool.hand"), "4": keys.seq("tool.zoom")})
            shown: !root.chromeHidden
            onPicked: (t) => { root.activeTool = t; tool.forceActiveFocus() }
        }

        // Rubber band.
        Rectangle {
            visible: (tool.mode === 0 || tool.mode === 5) && tool.dragging
            x: Math.min(tool.startX, tool.curX)
            y: Math.min(tool.startY, tool.curY)
            width: Math.abs(tool.curX - tool.startX)
            height: Math.abs(tool.curY - tool.startY)
            // Blue: select what is fully inside. Green: Alt held, select what it touches.
            color: tool.mode === 0 && tool.touchBand ? "#2000a050" : "#202979ff"
            border.color: tool.mode === 0 && tool.touchBand ? "#00a050" : "#2979ff"
            border.width: tool.mode === 0 && tool.touchBand ? 2 : 1
        }
    }

    // The open documents, along the very top; it slides and fades away with Tab.
    TabBar {
        id: tabbar
        objectName: "tabbar"
        z: 10
        tabs: root.tabList
        current: backend.tabIndex
        // Only with more than one document to choose between.
        readonly property bool wanted: root.tabList.length > 1
        height: wanted ? 30 : 0
        anchors { left: parent.left; right: parent.right; top: parent.top
                  topMargin: root.chromeHidden ? -height : 0 }
        opacity: root.chromeHidden ? 0 : 1
        visible: wanted && opacity > 0.01
        Behavior on anchors.topMargin { NumberAnimation { duration: 160; easing.type: Easing.OutCubic } }
        Behavior on opacity { NumberAnimation { duration: 140 } }
        onActivated: (i) => root.showTab(i)
        onCloseRequested: (i) => root.closeTabAt(i)
        onNewRequested: { backend.newDocument(); root.fitPage(); tool.forceActiveFocus() }
    }
    Shortcut { sequence: keys.seq("tool.select"); onActivated: root.activeTool = -1 }
    Shortcut { sequence: "Menu"; autoRepeat: false; onActivated: tool.toggleContext() }
    Shortcut { sequence: keys.seq("color.wheel"); enabled: !root.typingInText(); autoRepeat: false; onActivated: tool.toggleColours() }
    Shortcut { sequence: keys.seq("tool.rect"); onActivated: root.activeTool = 0 }
    Shortcut { sequence: keys.seq("tool.ellipse"); onActivated: root.activeTool = 1 }
    Shortcut { sequence: keys.seq("tool.line"); onActivated: root.activeTool = 2 }
    Shortcut { sequence: keys.seq("tool.pen"); onActivated: root.activeTool = 5 }
    Shortcut { sequence: keys.seq("tool.node"); onActivated: root.activeTool = 6 }
    Shortcut { sequence: keys.seq("tool.text"); onActivated: root.activeTool = 7 }
    Shortcut { sequence: keys.seq("tool.gradient"); onActivated: root.activeTool = 8 }
    Shortcut { sequence: keys.seq("tool.textpath"); onActivated: root.activeTool = 9 }
    Shortcut { sequence: keys.seq("tool.shadow"); onActivated: root.activeTool = 30 }
    Shortcut { sequence: keys.seq("node.smooth"); enabled: root.activeTool === 6 && backend.nodeSelected; onActivated: backend.nodeToggleSmooth() }
    Shortcut { sequences: ["Delete", "Backspace"]; enabled: root.activeTool === 6 && backend.nodeSelected; onActivated: backend.nodeDelete() }
    Shortcut { sequences: ["Return", "Enter"]; enabled: backend.penSvg !== ""; onActivated: backend.penFinish() }
    // Enter on the one selected shape writes on it: a label in its frame (also for a path, which
    // a double click edits with the Node tool instead). Not while a number box has the keyboard.
    Shortcut {
        sequences: ["Return", "Enter"]
        enabled: root.activeTool === -1 && backend.selectionCount === 1 && !root.typingInText()
        onActivated: {
            root.activeTool = 7
            if (!backend.labelSelected()) root.activeTool = -1
        }
    }
    Shortcut { sequence: "Backspace"; enabled: backend.penSvg !== ""; onActivated: backend.penBackspace() }
    Shortcut { sequence: keys.seq("tool.hand"); onActivated: root.activeTool = 3 }
    Shortcut { sequence: keys.seq("tool.zoom"); onActivated: root.activeTool = 4 }

    // View: zoom about the centre, fit everything, zoom to the selection, 100%.

    // Nudge the selection: 1 world unit, 10 with Shift.
    Shortcut { sequence: "Left"; enabled: !tool.dragging; onActivated: backend.nudge(-1, 0) }
    Shortcut { sequence: "Right"; enabled: !tool.dragging; onActivated: backend.nudge(1, 0) }
    Shortcut { sequence: "Up"; enabled: !tool.dragging; onActivated: backend.nudge(0, -1) }
    Shortcut { sequence: "Down"; enabled: !tool.dragging; onActivated: backend.nudge(0, 1) }
    Shortcut { sequence: "Shift+Left"; enabled: !tool.dragging; onActivated: backend.nudge(-10, 0) }
    Shortcut { sequence: "Shift+Right"; enabled: !tool.dragging; onActivated: backend.nudge(10, 0) }
    Shortcut { sequence: "Shift+Up"; enabled: !tool.dragging; onActivated: backend.nudge(0, -10) }
    Shortcut { sequence: "Shift+Down"; enabled: !tool.dragging; onActivated: backend.nudge(0, 10) }

    Shortcut { sequences: ["Escape"]; enabled: !root.inNumberBox(); onActivated: { if (backend.penSvg !== "") backend.penCancel(); else if (root.activeTool >= 0) root.activeTool = -1; else if (backend.inGroup) backend.leaveGroup(); else backend.clearSelection() } }

    // `OXIMAROON_SCREENSHOT=file.png` renders the first complete frame, saves it and quits.
    // With `OXIMAROON_SHOT_ZOOM=n` it then zooms n steps about the centre and saves the very
    // next frames instead (combine with `OXIMAROON_DELAY_MS` to catch the scaled preview).
    // With `OXIMAROON_SHOT_DRAG=1` it instead runs a scripted selection: rubber-band a region,
    // drag it, drop it, undo, saving file.png (selected), file-drag.png (mid-drag),
    // file-moved.png and file-undo.png.
    Timer {
        id: shot
        interval: 100
        repeat: true
        running: backend.screenshotPath() !== ""
        property int quiet: 0
        property bool zoomed: false
        property int stage: 0
        property int wait: 0
        function name(suffix) {
            var p = backend.screenshotPath()
            return suffix === "" ? p : p.replace(/\.png$/, "-" + suffix + ".png")
        }
        function save(suffix, then, keepRunning, item) {
            running = false
            var target = item ? item : canvas
            target.grabToImage(function(result) {
                result.saveToFile(name(suffix))
                console.log('saved ' + name(suffix) + ' busy=' + backend.busy + ' sel=' + backend.selectionCount)
                if (then) { running = true; then() }
                else if (keepRunning) running = true
                else Qt.quit()
            })
        }
        function idle() { return !backend.busy && canvas.tileCount > 0 }
        onTriggered: {
            if (backend.screenshotDrag() !== "") { dragScript(); return }
            if (zoomed) { save("", null); return }
            quiet = idle() ? quiet + 1 : 0
            if (quiet < 3) return
            var z = backend.screenshotZoom()
            if (z !== 0) {
                zoomed = true
                canvas.zoomAt(z, canvas.width / 2, canvas.height / 2)
            } else {
                save("", null)
            }
        }
        // Path operations: on a fresh document draw an ellipse and a rectangle that overlap,
        // select both and run each operation, undoing after each, then check the failure codes.
        function boolScript() {
            if (!idle()) return
            function X(f) { return canvas.worldX(canvas.width * f) }
            function Y(f) { return canvas.worldY(canvas.height * f) }
            var ops = ["union", "subtract", "intersect", "exclude"]
            if (stage === 0) {
                backend.newDocument()
                backend.createShape(1, X(0.2), Y(0.25), X(0.6), Y(0.75), 0)     // ellipse (bottom)
                backend.createShape(0, X(0.4), Y(0.4), X(0.8), Y(0.9), 0)       // rectangle (top)
                backend.selectAll()
                console.log("boolcheck start: objects=" + backend.objectCount + " selected=" + backend.selectionCount)
                stage = 1
            } else if (stage === 1) {
                stage = 2
                save("operands", null, true)
            } else if (stage >= 2 && stage < 2 + 2 * ops.length) {
                var k = Math.floor((stage - 2) / 2), phase = (stage - 2) % 2
                if (phase === 0) {
                    var r = backend.booleanOp(k)
                    console.log("boolcheck " + ops[k] + ": status=" + r + " objects=" + backend.objectCount
                                + " selected=" + backend.selectionCount + " canUndo=" + backend.canUndo)
                    stage++
                } else {
                    stage++
                    save(ops[k], function() {
                        backend.undo()
                        backend.selectAll()
                        console.log("boolcheck undo " + ops[k] + ": objects=" + backend.objectCount + " selected=" + backend.selectionCount)
                    }, true)
                }
            } else if (stage === 2 + 2 * ops.length) {
                stage++
                save("undone", null, true)
            } else if (stage === 3 + 2 * ops.length) {
                stage++
                backend.clearSelection()
                console.log("boolcheck none selected: status=" + backend.booleanOp(0))
                // Subtracting a shape that covers the bottom one leaves nothing: refused, nothing changed.
                backend.createShape(0, X(0.1), Y(0.1), X(0.95), Y(0.95), 0)
                backend.selectAll()
                console.log("boolcheck covered: status=" + backend.booleanOp(1) + " objects=" + backend.objectCount)
                backend.undo(); backend.undo(); backend.undo()   // back to the empty document, so quitting asks nothing
                console.log("boolcheck cleaned up: objects=" + backend.objectCount + " modified=" + backend.modified)
            } else if (stage === 4 + 2 * ops.length) {
                stage++
                save("end", null)
            }
        }

        // Touch: inject real touch sequences through QtTest (loaded only here, so the app itself
        // needs no test module). Each gesture is played one frame per timer tick, like a real
        // finger; injecting it all at once would let Qt coalesce the moves into a single jump.
        property var touch: null
        property var gframes: null        // frames of [op, finger, x, y]
        property int gi: 0
        property var gseq: null
        // Play the next frame; true once the gesture (frames, then lift) is finished.
        function gplay() {
            if (gi === 0) gseq = touch.touchEvent(canvas)
            if (gi < gframes.length) {
                var fr = gframes[gi++]
                for (var k = 0; k < fr.length; k++) {
                    var e = fr[k]
                    if (e[0] === "press") gseq.press(e[1], canvas, e[2], e[3])
                    else gseq.move(e[1], canvas, e[2], e[3])
                }
                gseq.commit()
                return false
            }
            for (var f in gend) gseq.release(f, canvas, gend[f][0], gend[f][1])
            gseq.commit()
            gi = 0; gframes = null
            return true
        }
        property var gend: ({})
        // Frames for fingers 0 and 1 moving linearly between two configurations over n steps.
        function fingersFrames(a0, b0, a1, b1, n) {
            var out = [[["press", 0, a0[0], a0[1]], ["press", 1, b0[0], b0[1]]]]
            for (var s = 1; s <= n; s++) {
                var t = s / n
                out.push([["move", 0, a0[0] + (a1[0] - a0[0]) * t, a0[1] + (a1[1] - a0[1]) * t],
                          ["move", 1, b0[0] + (b1[0] - b0[0]) * t, b0[1] + (b1[1] - b0[1]) * t]])
            }
            gend = { "0": a1, "1": b1 }
            return out
        }
        property var gcheck: null         // state captured before a gesture, for its report
        property var pinchShape: null     // world point in the middle of the left shape, for finding it again after zooming
        function pinchScript() {
            var cx = canvas.width / 2, cy = canvas.height / 2
            function worldAt(x, y) { return [canvas.worldX(x), canvas.worldY(y)] }
            function offBy(w, x, y) {       // how far (px) world point w is from screen point (x, y)
                return Math.hypot((canvas.worldX(x) - w[0]) * canvas.scale, (canvas.worldY(y) - w[1]) * canvas.scale)
            }
            // While a gesture is playing, keep going every tick; otherwise wait for rendering.
            if (gframes !== null) { gplay(); return }
            if (!idle()) return
            if (stage === 0) {
                touch = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "touch")
                backend.newDocument()
                backend.createShape(0, canvas.worldX(cx - 200), canvas.worldY(cy - 100), canvas.worldX(cx - 40), canvas.worldY(cy + 60), 0)
                pinchShape = [canvas.worldX(cx - 120), canvas.worldY(cy - 20)]
                backend.createShape(1, canvas.worldX(cx + 40), canvas.worldY(cy - 100), canvas.worldX(cx + 200), canvas.worldY(cy + 60), 0)
                stage = 1
            } else if (stage === 1) {
                stage = 2
                save("start", null, true)
            } else if (stage === 2) {
                // Spread two fingers from 100 px to 400 px apart (4x), centred on the view.
                gcheck = { z: canvas.zoomIndex, w: worldAt(cx, cy) }
                gframes = fingersFrames([cx - 50, cy], [cx + 50, cy], [cx - 200, cy], [cx + 200, cy], 20)
                stage = 3
            } else if (stage === 3) {
                console.log("pinchcheck spread 4x: zoomIndex " + gcheck.z + " -> " + canvas.zoomIndex
                            + " (4 steps per octave, so +8), pinch.active=" + pinch.active)
                console.log("pinchcheck midpoint held: world point under it is off by "
                            + offBy(gcheck.w, cx, cy).toFixed(2) + " px")
                stage = 4
            } else if (stage === 4) {
                stage = 5
                save("zoomed", null, true)
            } else if (stage === 5) {
                // Squeeze from 300 px to 100 px apart (1/3) while both fingers drift right and down.
                gcheck = { z: canvas.zoomIndex, w: worldAt(cx, cy) }
                gframes = fingersFrames([cx - 150, cy], [cx + 150, cy], [cx + 50, cy + 80], [cx + 150, cy + 80], 20)
                stage = 6
            } else if (stage === 6) {
                console.log("pinchcheck squeeze 3x while drifting: zoomIndex " + gcheck.z + " -> " + canvas.zoomIndex
                            + " (expect -6)")
                console.log("pinchcheck drawing follows the fingers: world point first under the midpoint is now off by "
                            + offBy(gcheck.w, cx + 100, cy + 80).toFixed(2) + " px from the midpoint's new position")
                stage = 7
            } else if (stage === 7) {
                // Same spacing, both fingers move together: a pure pan.
                gcheck = { z: canvas.zoomIndex, w: worldAt(cx, cy) }
                gframes = fingersFrames([cx - 40, cy], [cx + 40, cy], [cx + 56, cy + 40], [cx + 136, cy + 40], 16)
                stage = 8
            } else if (stage === 8) {
                console.log("pinchcheck two-finger pan: zoomIndex " + gcheck.z + " -> " + canvas.zoomIndex
                            + " (expect unchanged); world point under the start midpoint is off by "
                            + offBy(gcheck.w, cx + 96, cy + 40).toFixed(2) + " px from where the midpoint went")
                root.fitAll()
                stage = 9
            } else if (stage === 9) {
                // Control: one finger alone drags a selected shape (touch is mouse for the tools).
                backend.selectAll()
                var hx = canvas.width * 0.3, hy = canvas.height * 0.5
                gcheck = { x: backend.selX }
                gend = { "0": [hx + 60, hy] }
                var fr = [[["press", 0, hx, hy]]]
                for (var c = 1; c <= 12; c++) fr.push([["move", 0, hx + 5 * c, hy]])
                gframes = fr
                stage = 10
            } else if (stage === 10) {
                console.log("pinchcheck one finger drags: selection moved by " + (backend.selX - gcheck.x).toFixed(1)
                            + " world units (60 px = " + (60 / canvas.scale).toFixed(1) + ")")
                backend.undo()
                stage = 11
            } else if (stage === 11) {
                // One finger starts dragging, then a second lands and they pinch: the drag is dropped.
                backend.selectAll()
                var gx = canvas.width * 0.3, gy = canvas.height * 0.5
                gcheck = { x: backend.selX, y: backend.selY, undo: backend.canUndo, z: canvas.zoomIndex }
                var f2 = [[["press", 0, gx, gy]]]
                for (var m = 1; m <= 6; m++) f2.push([["move", 0, gx + 6 * m, gy + 3 * m]])
                var p0 = [gx + 36, gy + 18], p1 = [cx + 120, cy]
                f2.push([["press", 1, p1[0], p1[1]]])
                for (var n = 1; n <= 12; n++)
                    f2.push([["move", 0, p0[0] - 6 * n, p0[1]], ["move", 1, p1[0] + 6 * n, p1[1]]])
                gend = { "0": [p0[0] - 72, p0[1]], "1": [p1[0] + 72, p1[1]] }
                gframes = f2
                stage = 12
            } else if (stage === 12) {
                console.log("pinchcheck interrupted drag: tool.mode=" + tool.mode + " dragging=" + tool.dragging
                            + ", zoomIndex " + gcheck.z + " -> " + canvas.zoomIndex)
                console.log("pinchcheck nothing was moved: selection box shifted by (" + (backend.selX - gcheck.x).toFixed(3)
                            + ", " + (backend.selY - gcheck.y).toFixed(3) + ") in world units while the view changed zoom; canUndo "
                            + gcheck.undo + " -> " + backend.canUndo)
                stage = 13
            } else if (stage === 13) {
                // A pinch that starts with a finger on an object that is not selected: nothing gets selected.
                backend.clearSelection()
                root.fitAll()
                stage = 14
            } else if (stage === 14) {
                gcheck = { z: canvas.zoomIndex }
                var ox = (pinchShape[0] - canvas.worldX(0)) * canvas.scale, oy = (pinchShape[1] - canvas.worldY(0)) * canvas.scale
                gframes = fingersFrames([ox, oy], [ox + 240, oy + 20], [ox - 60, oy], [ox + 300, oy + 20], 16)
                stage = 15
            } else if (stage === 15) {
                console.log("pinchcheck pinch starting on an unselected object: selected " + backend.selectionCount
                            + " (expect 0), zoomIndex " + gcheck.z + " -> " + canvas.zoomIndex + " (expect it zoomed)")
                stage = 16
            } else if (stage === 16) {
                // A tap on the same object still selects it.
                backend.clearSelection()
                root.fitAll()
                stage = 17
            } else if (stage === 17) {
                var tx = (pinchShape[0] - canvas.worldX(0)) * canvas.scale, ty = (pinchShape[1] - canvas.worldY(0)) * canvas.scale
                gend = { "0": [tx, ty] }
                gframes = [[["press", 0, tx, ty]]]
                stage = 18
            } else if (stage === 18) {
                console.log("pinchcheck tap on an object: selected " + backend.selectionCount + " (expect 1)")
                stage = 19
            } else if (stage === 19) {
                // A pinch whose second finger lands late, with the first already drifting: nothing is picked.
                backend.clearSelection()
                root.fitAll()
                stage = 20
            } else if (stage === 20) {
                gcheck = { z: canvas.zoomIndex }
                // The frames here are 100 ms apart, ten times a real touchscreen's: the grace is scaled to match.
                tool.touchGraceMs = 2500
                var lx = (pinchShape[0] - canvas.worldX(0)) * canvas.scale, ly = (pinchShape[1] - canvas.worldY(0)) * canvas.scale
                var lf = [[["press", 0, lx, ly]]]
                lf.push([["move", 0, lx - 10, ly]])                                 // 10 px, before the second finger
                lf.push([["press", 1, lx + 240, ly + 20]])
                for (var r = 1; r <= 14; r++)
                    lf.push([["move", 0, lx - 10 - 6 * r, ly], ["move", 1, lx + 240 + 6 * r, ly + 20]])
                gend = { "0": [lx - 10 - 84, ly], "1": [lx + 240 + 84, ly + 20] }
                gframes = lf
                stage = 21
            } else if (stage === 21) {
                tool.touchGraceMs = 250
                console.log("pinchcheck second finger late, first already 10 px away: selected " + backend.selectionCount
                            + " (expect 0), zoomIndex " + gcheck.z + " -> " + canvas.zoomIndex + " (expect it zoomed)")
                stage = 22
            } else if (stage === 22) {
                stage = 23
                while (backend.canUndo) backend.undo()      // back to the empty document, so quitting asks nothing
                save("end", null)
            }
        }

        // SVG import: write a small SVG with a feature that cannot be imported, import it, and check
        // placement, selection, the notes and undo.
        function importScript() {
            if (!idle()) return
            var cx = canvas.width / 2, cy = canvas.height / 2
            if (stage === 0) {
                backend.newDocument()
                stage = 1
            } else if (stage === 1) {
                var src = backend.screenshotPath().replace(/\.png$/, "") + "-src.svg"
                stage = 2
                save("before", function() {
                    var err = backend.importSvg(src)
                    console.log("importcheck import: error='" + err + "' selected=" + backend.selectionCount
                                + " notes='" + backend.importNotes.replace(/\n/g, " | ") + "'")
                    // The drawing's centre is the view centre (within a pixel or two).
                    var mx = backend.selX + backend.selW / 2, my = backend.selY + backend.selH / 2
                    console.log("importcheck centre offset from the view centre: ("
                                + ((mx - canvas.worldX(cx)) * canvas.scale).toFixed(1) + ", "
                                + ((my - canvas.worldY(cy)) * canvas.scale).toFixed(1) + ") px")
                    console.log("importcheck bad file: error='" + backend.importSvg("/nonexistent/x.svg") + "'")
                }, true)
            } else if (stage === 2) {
                stage = 3
                save("imported", function() {
                    backend.undo()
                    console.log("importcheck after one undo: objects=" + backend.objectCount + " canUndo=" + backend.canUndo)
                }, true)
            } else if (stage === 3) {
                stage = 4
                save("undone", null)
            }
        }

        // PDF import: export the sample drawing as a PDF, import that back (one page, then the
        // same page twice, then once more into a document that has something in it), and check
        // that each PDF page becomes a document page, the current page, the page size and undo.
        function pdfImportScript() {
            if (!idle()) return
            var cx = canvas.width / 2, cy = canvas.height / 2
            var base = backend.screenshotPath().replace(/\.png$/, "")
            if (stage === 0) {
                backend.newDocument()
                stage = 1
            } else if (stage === 1) {
                stage = 2
                var err = backend.importSvg(base + "-src.svg")
                err += backend.exportPdf(base + ".pdf", 1)
                while (backend.canUndo) backend.undo()
                console.log("pdfimportcheck prepared: error='" + err + "' objects=" + backend.objectCount)
                console.log("pdfimportcheck info: '" + backend.pdfPageInfo(base + ".pdf").replace(/\n/g, " | ") + "'")
                console.log("pdfimportcheck bad file: '" + backend.pdfPageInfo("/nonexistent/x.pdf") + "'")
                console.log("pdfimportcheck not a pdf: '" + backend.pdfPageInfo(base + "-src.svg") + "'")
            } else if (stage === 2) {
                stage = 3
                save("before", function() {
                    var err = backend.importPdf(base + ".pdf", "1", true)
                    console.log("pdfimportcheck import: error='" + err + "' selected=" + backend.selectionCount
                                + " objects=" + backend.objectCount + " notes='" + backend.importNotes.replace(/\n/g, " | ") + "'")
                    console.log("pdfimportcheck pages after one page into an empty document (expect 1 page, index 0, nothing selected): count="
                                + backend.pageCount + " index=" + backend.pageIndex + " size=" + backend.pageW.toFixed(1) + "x" + backend.pageH.toFixed(1))
                    console.log("pdfimportcheck bad page: '" + backend.importPdf(base + ".pdf", "5", true) + "'")
                    console.log("pdfimportcheck not a pdf: '" + backend.importPdf(base + "-src.svg", "1", true) + "'")
                }, true)
            } else if (stage === 3) {
                stage = 4
                save("imported", function() {
                    backend.undo()
                    console.log("pdfimportcheck after one undo: objects=" + backend.objectCount + " canUndo=" + backend.canUndo)
                    var err = backend.importPdf(base + ".pdf", "1,1", true)
                    console.log("pdfimportcheck two pages: error='" + err + "' (expect 2 pages, index 0) count=" + backend.pageCount
                                + " index=" + backend.pageIndex + " pageY=" + backend.pageY.toFixed(1))
                }, true)
            } else if (stage === 4) {
                stage = 5
                save("twopages", function() {
                    var err = backend.importPdf(base + ".pdf", "1", true)
                    console.log("pdfimportcheck one more: error='" + err + "' (expect 3 pages, index 2, pageY = 2 x (pageH + 48) = "
                                + (2 * (backend.pageH + 48)).toFixed(1) + ") count=" + backend.pageCount + " index=" + backend.pageIndex
                                + " pageY=" + backend.pageY.toFixed(1))
                }, true)
            } else if (stage === 5) {
                stage = 6
                save("threepages", function() {
                    backend.undo()
                    console.log("pdfimportcheck undo of the last (expect 2 pages): count=" + backend.pageCount + " objects=" + backend.objectCount)
                    while (backend.canUndo) backend.undo()
                    console.log("pdfimportcheck all undone (expect 1 page, back to A4): count=" + backend.pageCount + " size="
                                + backend.pageW.toFixed(1) + "x" + backend.pageH.toFixed(1) + " objects=" + backend.objectCount)
                }, true)
            } else if (stage === 6) {
                stage = 7
                save("undone", null)
            }
        }

        // SVG export: draw a few shapes, export, and report the result. The file is checked
        // outside (see the README); exporting must not touch the modified state or file name.
        function svgScript() {
            if (!idle()) return
            function X(f) { return canvas.worldX(canvas.width * f) }
            function Y(f) { return canvas.worldY(canvas.height * f) }
            if (stage === 0) {
                backend.newDocument()
                backend.createShape(0, X(0.1), Y(0.2), X(0.4), Y(0.6), 0)
                backend.createShape(1, X(0.5), Y(0.3), X(0.9), Y(0.8), 0)
                stage = 1
            } else if (stage === 1) {
                var path = backend.screenshotPath().replace(/\.png$/, "") + ".svg"
                var modified = backend.modified, file = backend.filePath
                var err = backend.exportSvg(path, 0)
                console.log("svgcheck export: error='" + err + "' path=" + path)
                console.log("svgcheck state: modified " + modified + " -> " + backend.modified
                            + ", file '" + file + "' -> '" + backend.filePath + "'")
                console.log("svgcheck bad path: error='" + backend.exportSvg("/nonexistent-dir/x.svg", 0) + "'")
                var base = path.replace(/\.svg$/, "")
                console.log("svgcheck page: error='" + backend.exportSvg(base + "-page.svg", 1) + "'")
                backend.clearSelection()
                console.log("svgcheck selection with none selected: error='" + backend.exportSvg(base + "-sel.svg", 2) + "'")
                backend.selectAll()
                console.log("svgcheck selection: error='" + backend.exportSvg(base + "-sel.svg", 2) + "'")
                backend.undo(); backend.undo()
                stage = 2
            } else if (stage === 2) {
                stage = 3
                save("end", null)
            }
        }

        // PNG export: two shapes, export all / selection / transparent / 2x, and a bad path.
        function pngScript() {
            if (!idle()) return
            function X(f) { return canvas.worldX(canvas.width * f) }
            function Y(f) { return canvas.worldY(canvas.height * f) }
            if (stage === 0) {
                backend.newDocument()
                backend.createShape(0, X(0.1), Y(0.2), X(0.4), Y(0.6), 0)
                backend.createShape(1, X(0.5), Y(0.3), X(0.9), Y(0.8), 0)
                stage = 1
            } else if (stage === 1) {
                var base = backend.screenshotPath().replace(/\.png$/, "")
                var modified = backend.modified, file = backend.filePath
                console.log("pngcheck size all 96: " + backend.pngSize(96, 1)
                            + ", selection only: " + backend.pngSize(96, 2)
                            + ", 2x: " + backend.pngSize(192, 1)
                            + ", bad dpi: " + backend.pngSize(0, 1))
                console.log("pngcheck all: '" + backend.exportPng(base + "-all.png", 96, false, 1) + "'")
                console.log("pngcheck 2x: '" + backend.exportPng(base + "-2x.png", 192, false, 1) + "'")
                console.log("pngcheck transparent: '" + backend.exportPng(base + "-clear.png", 96, true, 1) + "'")
                console.log("pngcheck selection (is the last shape): '" + backend.exportPng(base + "-sel.png", 96, false, 2) + "'")
                console.log("pngcheck bad path: '" + backend.exportPng("/nonexistent-dir/x.png", 96, false, 1) + "'")
                console.log("pngcheck bad dpi: '" + backend.exportPng(base + "-bad.png", 9999, false, 1) + "'")
                console.log("pngcheck state: modified " + modified + " -> " + backend.modified
                            + ", file '" + file + "' -> '" + backend.filePath + "'")
                backend.undo(); backend.undo()
                stage = 2
            } else if (stage === 2) {
                stage = 3
                save("end", null)
            }
        }

        // Clipboard: copy, paste (repeated, in place), cut, duplicate, SVG paste and bad input,
        // each checked and undone.
        function clipScript() {
            if (!idle()) return
            function X(f) { return canvas.worldX(canvas.width * f) }
            function Y(f) { return canvas.worldY(canvas.height * f) }
            function log(what) {
                console.log("clipcheck " + what + ": objects=" + backend.objectCount
                            + " selected=" + backend.selectionCount + " canUndo=" + backend.canUndo)
            }
            if (stage === 0) {
                backend.newDocument()
                backend.createShape(0, X(0.1), Y(0.2), X(0.3), Y(0.5), 0)
                backend.createShape(1, X(0.5), Y(0.3), X(0.8), Y(0.7), 0)
                stage = 1
            } else if (stage === 1) {
                log("two shapes drawn")
                backend.clearSelection()
                console.log("clipcheck copy with nothing selected: " + root.copySelection(false))
                backend.selectAll()
                console.log("clipcheck copy: " + root.copySelection(false))
                console.log("clipcheck formats: " + clipboard.formats().replace(/\n/g, ", "))
                console.log("clipcheck text/plain holds the svg: " + (clipboard.plainText().indexOf("<svg") >= 0))
                console.log("clipcheck native data bytes: " + clipboard.text("application/x-oximaroon-clip").length)
                root.pasteClipboard(false); log("pasted once (offset 10)")
                root.pasteClipboard(false); log("pasted twice (offset 20)")
                root.pasteClipboard(true); log("pasted in place")
                backend.undo(); backend.undo(); backend.undo(); log("after three undos")
                stage = 2
            } else if (stage === 2) {
                // Cut: the objects go, and the first paste lands where they were.
                backend.selectAll()
                console.log("clipcheck cut: " + root.copySelection(true)); log("after cut")
                root.pasteClipboard(false); log("pasted after cut (in place)")
                backend.undo(); backend.undo(); log("undone cut and paste")
                // Duplicate.
                backend.selectAll()
                console.log("clipcheck duplicate: " + backend.duplicate()); log("after duplicate")
                backend.undo(); log("after undo")
                stage = 3
            } else if (stage === 3) {
                // SVG text on the clipboard, then things that are not ours.
                clipboard.set("", '<svg xmlns="http://www.w3.org/2000/svg" width="60" height="40"><rect width="60" height="40" fill="#c33"/><circle cx="30" cy="20" r="10" fill="#fff"/></svg>', "")
                root.pasteClipboard(false); log("pasted SVG text")
                console.log("clipcheck notes after svg paste: '" + backend.importNotes + "'")
                backend.undo()
                console.log("clipcheck bad native data: '" + backend.paste("nonsense", false) + "'")
                console.log("clipcheck bad svg text: '" + backend.pasteSvg("hello") + "'")
                log("after the refusals")
                stage = 4
            } else if (stage === 4) {
                backend.undo(); backend.undo()   // back to the empty document, so the app can exit
                stage = 5
                save("end", null)
            }
        }

        // Two-process clipboard check on a real display: this instance copies two shapes and
        // keeps the clipboard for a while; `clippaste` (another instance) reads it.
        property real holdUntil: 0
        function clipCopyScript() {
            if (!idle()) return
            function X(f) { return canvas.worldX(canvas.width * f) }
            function Y(f) { return canvas.worldY(canvas.height * f) }
            if (stage === 0) {
                backend.newDocument()
                backend.createShape(0, X(0.1), Y(0.2), X(0.3), Y(0.5), 0)
                backend.createShape(1, X(0.5), Y(0.3), X(0.8), Y(0.7), 0)
                stage = 1
            } else if (stage === 1) {
                backend.selectAll()
                console.log("clipcopy copied: " + root.copySelection(false))
                console.log("clipcopy formats: " + clipboard.formats().replace(/\n/g, ", "))
                holdUntil = Date.now() + 14000
                stage = 2
            } else if (stage === 2) {
                if (Date.now() < holdUntil) return
                backend.undo(); backend.undo()
                stage = 3
                save("end", null)
            }
        }
        function clipPasteScript() {
            if (!idle()) return
            if (stage === 0) {
                backend.newDocument()
                stage = 1
            } else if (stage === 1) {
                console.log("clippaste formats seen: " + clipboard.formats().replace(/\n/g, ", "))
                console.log("clippaste hasImage: " + clipboard.hasImage())
                var svg = clipboard.text("image/svg+xml")
                console.log("clippaste svg: " + svg.length + " bytes, starts '" + svg.substring(0, 5) + "', has a circle/path: " + (svg.indexOf("<ellipse") >= 0 || svg.indexOf("<path") >= 0))
                console.log("clippaste svg text again via plain text: " + (clipboard.plainText() === svg))
                root.pasteClipboard(false)
                console.log("clippaste pasted Oximaroon objects: objects=" + backend.objectCount + " selected=" + backend.selectionCount)
                backend.undo()
                console.log("clippaste svg import: '" + backend.pasteSvg(svg) + "' objects=" + backend.objectCount)
                backend.undo()
                stage = 2
            } else if (stage === 2) {
                stage = 3
                save("end", null)
            }
        }

        // PDF export: a styled shape and an empty document, a bad path, state untouched.
        function pdfScript() {
            if (!idle()) return
            function X(f) { return canvas.worldX(canvas.width * f) }
            function Y(f) { return canvas.worldY(canvas.height * f) }
            if (stage === 0) {
                backend.newDocument()
                console.log("pdfcheck empty document: '" + backend.exportPdf(backend.screenshotPath().replace(/\.png$/, "") + "-empty.pdf", 1) + "'")
                backend.createShape(0, X(0.1), Y(0.2), X(0.4), Y(0.6), 0)
                backend.createShape(1, X(0.5), Y(0.3), X(0.9), Y(0.8), 0)
                stage = 1
            } else if (stage === 1) {
                var base = backend.screenshotPath().replace(/\.png$/, "")
                var modified = backend.modified, file = backend.filePath
                console.log("pdfcheck export: '" + backend.exportPdf(base + ".pdf", 1) + "'")
                console.log("pdfcheck bad path: '" + backend.exportPdf("/nonexistent-dir/x.pdf", 1) + "'")
                console.log("pdfcheck state: modified " + modified + " -> " + backend.modified
                            + ", file '" + file + "' -> '" + backend.filePath + "'")
                backend.undo(); backend.undo()
                stage = 2
            } else if (stage === 2) {
                stage = 3
                save("end", null)
            }
        }

        // Path commands: convert shapes to paths, join, reverse and break, each undone.
        function pathsScript() {
            if (!idle()) return
            function X(f) { return canvas.worldX(canvas.width * f) }
            function Y(f) { return canvas.worldY(canvas.height * f) }
            var tol = 7 / canvas.scale
            function log(what) {
                console.log("pathscheck " + what + ": objects=" + backend.objectCount + " selected=" + backend.selectionCount)
            }
            if (stage === 0) {
                backend.newDocument()
                backend.createShape(0, X(0.15), Y(0.2), X(0.45), Y(0.5), 0)     // rectangle
                backend.createShape(1, X(0.55), Y(0.2), X(0.85), Y(0.5), 0)     // ellipse
                backend.selectAll()
                log("start")
                stage = 1
            } else if (stage === 1) {
                stage = 2
                save("shapes", null, true)
            } else if (stage === 2) {
                console.log("pathscheck reverse of shapes: status=" + backend.reversePaths() + " (1 = nothing to reverse)")
                console.log("pathscheck to-path: status=" + backend.objectsToPaths())
                stage = 3
            } else if (stage === 3) {
                stage = 4
                save("topath", function() {                       // the same picture as before the conversion
                    console.log("pathscheck join of closed shapes: status=" + backend.joinPaths() + " (1 = not open paths)")
                    backend.undo()
                }, true)
            } else if (stage === 4) {
                stage = 5
                save("undone", function() {
                    // Open paths: pen two polylines that nearly meet, then join them.
                    backend.clearSelection()
                    root.activeTool = 5
                    backend.penPress(X(0.15), Y(0.8), tol, 0); backend.penRelease()
                    backend.penPress(X(0.3), Y(0.65), tol, 0); backend.penRelease()
                    backend.penPress(X(0.45), Y(0.8), tol, 0); backend.penRelease()
                    backend.penFinish()
                    backend.penPress(X(0.55), Y(0.8), tol, 0); backend.penRelease()
                    backend.penPress(X(0.7), Y(0.65), tol, 0); backend.penRelease()
                    backend.penPress(X(0.85), Y(0.8), tol, 0); backend.penRelease()
                    backend.penFinish()
                    root.activeTool = -1
                    backend.marquee(X(0.1), Y(0.55), X(0.9), Y(0.9), false, false)   // just the two open paths
                    log("two open paths")
                }, true)
            } else if (stage === 5) {
                stage = 6
                save("open", function() {
                    console.log("pathscheck join: status=" + backend.joinPaths())
                    log("joined")
                }, true)
            } else if (stage === 6) {
                stage = 7
                save("joined", function() {
                    console.log("pathscheck reverse: status=" + backend.reversePaths())
                    backend.undo()                                  // reverse, then undo
                    // Break the joined path at its middle anchor (index 3 of 6) with the node tool.
                    root.activeTool = 6
                    backend.nodePress(X(0.5), Y(0.8), tol, 0)       // pick the path by its closing gap line
                    backend.nodeRelease()
                    var d = JSON.parse(backend.nodesJson), a = d.subs[0].a[2]
                    var r = backend.nodePress(a[0], a[1], tol, 0)  // third anchor (interior)
                    backend.nodeRelease()
                    console.log("pathscheck node picked: press=" + r + " anchors=" + d.subs[0].a.length + " selected=" + backend.nodeSelected)
                    console.log("pathscheck break: status=" + backend.breakAtNode())
                    log("broken")
                }, true)
            } else if (stage === 7) {
                stage = 8
                save("broken", function() {
                    backend.undo()                                  // the break
                    backend.undo()                                  // the join
                    backend.undo()                                  // the two paths
                    backend.undo()                                  // the conversion
                    backend.undo(); backend.undo()                  // both shapes
                    log("all undone")
                }, true)
            } else if (stage === 8) {
                stage = 9
                save("end", null)
            }
        }

        // Node editing: draw a closed four-corner path with the pen, then with the node tool
        // drag a corner, split a segment (Alt), smooth the new anchor, drag one of its handles
        // and delete a corner; finally undo everything and check the frame is as it started.
        function nodeScript() {
            if (!idle()) return
            function X(f) { return canvas.worldX(canvas.width * f) }
            function Y(f) { return canvas.worldY(canvas.height * f) }
            function data() { return JSON.parse(backend.nodesJson) }
            function a(i) { return data().subs[0].a[i] }
            function count() { return data().subs[0].a.length }
            var tol = 7 / canvas.scale
            if (stage === 0) {
                stage = 1
                save("before", null, true)
            } else if (stage === 1) {
                root.activeTool = 5
                backend.penPress(X(0.25), Y(0.7), tol, 0); backend.penRelease()
                backend.penPress(X(0.25), Y(0.3), tol, 0); backend.penRelease()
                backend.penPress(X(0.75), Y(0.3), tol, 0); backend.penRelease()
                backend.penPress(X(0.75), Y(0.7), tol, 0); backend.penRelease()
                backend.penPress(X(0.25), Y(0.7), tol, 0)          // close on the first anchor
                root.activeTool = 6                             // the new path is selected
                var r = backend.nodePress(X(0.5), Y(0.5), tol, 0) // click inside: pick it for editing
                backend.nodeRelease()
                console.log("nodecheck picked: result=" + r + " nodes=" + count())
                stage = 2
            } else if (stage === 2) {
                // Drag corner 1 (top left) up and left.
                var p = a(1)
                var r1 = backend.nodePress(p[0], p[1], tol, 0)
                backend.nodeDrag(p[0] - 40 / canvas.scale, p[1] - 30 / canvas.scale, 0)
                backend.nodeDrag(p[0] - 90 / canvas.scale, p[1] - 60 / canvas.scale, 0)
                backend.nodeRelease()
                var q1 = a(1)
                console.log("nodecheck moved: grabbed=" + r1 + " dx=" + ((q1[0] - p[0]) * canvas.scale).toFixed(1)
                            + "px dy=" + ((q1[1] - p[1]) * canvas.scale).toFixed(1) + "px")
                // Alt+click the top edge (between corners 1 and 2) to split it.
                var m = [(a(1)[0] + a(2)[0]) / 2, (a(1)[1] + a(2)[1]) / 2]
                var r2 = backend.nodePress(m[0], m[1], tol, 2)
                backend.nodeRelease()
                console.log("nodecheck split: result=" + r2 + " nodes=" + count() + " selSmooth=" + backend.nodeSmooth)
                stage = 3
            } else if (stage === 3) {
                // The split node starts smooth, with handles. Toggle: it becomes a corner without handles;
                // toggle again: smooth with handles once more.
                var born = a(2)
                console.log("nodecheck new anchor starts smooth (expect true, handles): smooth=" + backend.nodeSmooth + " hasHandles="
                            + (Math.abs(born[4] - born[0]) > 1e-6))
                backend.nodeToggleSmooth()
                var corner = a(2)
                console.log("nodecheck toggled to corner (expect false, no handles): smooth=" + backend.nodeSmooth + " hasHandles="
                            + (Math.abs(corner[4] - corner[0]) > 1e-6))
                backend.nodeToggleSmooth()
                var s = a(2)
                console.log("nodecheck toggled back to smooth (expect true, handles): smooth=" + backend.nodeSmooth + " hasHandles="
                            + (Math.abs(s[4] - s[0]) > 1e-6))
                // Drag its outgoing handle down: the incoming one must stay in line (mirrored direction).
                var r3 = backend.nodePress(s[4], s[5], tol, 0)
                backend.nodeDrag(s[4], s[5] + 80 / canvas.scale, 0)
                backend.nodeRelease()
                var t = a(2)
                var cross = (t[2] - t[0]) * (t[5] - t[1]) - (t[3] - t[1]) * (t[4] - t[0])
                console.log("nodecheck handle (expect grabbed=2, collinear, smooth): grabbed=" + r3 + " collinear=" + (Math.abs(cross) < 1e-6 * Math.hypot(t[4] - t[0], t[5] - t[1]) * Math.hypot(t[2] - t[0], t[3] - t[1]) + 1e-6)
                            + " smooth=" + backend.nodeSmooth)
                stage = 4
            } else if (stage === 4) {
                stage = 5
                save("edited", function() {
                    // Delete corner 0 (bottom left).
                    var z = a(0)
                    backend.nodePress(z[0], z[1], tol, 0); backend.nodeRelease()
                    backend.nodeDelete()
                    console.log("nodecheck deleted: nodes=" + count() + " selected=" + backend.nodeSelected)
                })
            } else if (stage === 5) {
                stage = 6
                save("deleted", function() {
                    for (var i = 0; i < 7; i++) backend.undo()      // commit, move, split, corner, smooth again, handle, delete
                    console.log("nodecheck after 7 undos: objects=" + backend.objectCount + " modified=" + backend.modified)
                })
            } else if (stage === 6) {
                stage = 7
                save("undone", null)
            }
        }

        // Pen: click a corner, click-drag a smooth anchor, click a third, hover, then close on
        // the first anchor. Checks the preview, the committed shape, and that undo removes it.
        function penScript() {
            if (!idle()) return
            function X(f) { return canvas.worldX(canvas.width * f) }
            function Y(f) { return canvas.worldY(canvas.height * f) }
            var tol = 7 / canvas.scale
            if (stage === 0) {
                stage = 1
                save("before", null, true)
            } else if (stage === 1) {
                root.activeTool = 5
                backend.penPress(X(0.25), Y(0.7), tol, 0); backend.penRelease()
                backend.penPress(X(0.5), Y(0.25), tol, 0); backend.penDrag(X(0.62), Y(0.25)); backend.penRelease()
                backend.penPress(X(0.75), Y(0.7), tol, 0); backend.penRelease()
                backend.penHover(X(0.254), Y(0.703), tol)
                console.log("pencheck drawing: closable=" + backend.penClosable + " anchors=" + backend.penAnchors)
                stage = 2
            } else if (stage === 2) {
                stage = 3
                save("drawing", function() {
                    var n = backend.objectCount
                    var finished = backend.penPress(X(0.25), Y(0.7), tol, 0)
                    console.log("pencheck closed: finished=" + finished + " objects " + n + " -> " + backend.objectCount
                                + " selected=" + backend.selectionCount + " penSvg='" + backend.penSvg + "'")
                })
            } else if (stage === 3) {
                stage = 4
                save("after", function() {
                    backend.undo()
                    console.log("pencheck undone: objects=" + backend.objectCount + " modified=" + backend.modified)
                })
            } else if (stage === 4) {
                stage = 5
                save("undone", null)
            }
        }

        // The ring menus: right-click for the context menu; a middle click for the colour wheel, where
        // the pointer or the scroll wheel picks, a shade is kept and right-click goes back.
        // The pictures in the documentation: a rounded rectangle with a gradient and a radial fade, some
        // text, then the context menu open on its Object card and on the colour wheel. Saved as
        // target/sc-docshots-*.png; the files in docs/screenshots are copies of them.
        property var docShown: []         // the parts of the picture being put together
        property var docComp: null
        function docshotsScript() {
            if (!idle()) return
            var cx = canvas.width / 2, cy = canvas.height / 2
            function found(item, name) {
                if (item.objectName === name) return item
                for (var i = 0; i < item.children.length; i++) { var f = found(item.children[i], name); if (f) return f }
                return null
            }
            // The window's content cannot be grabbed as a whole, so the canvas and each panel that floats
            // over it are saved on their own, then laid out in one item that can be.
            function part(tag, item) {
                if (!item.visible) return
                var at = item.mapToItem(root.contentItem, 0, 0)
                docShown.push({ file: shot.name(tag), x: at.x, y: at.y })
                save(tag, function() {}, false, item)
            }
            function compose() {
                docComp = Qt.createQmlObject('import QtQuick; Item { width: 1280; height: 800; z: 3000 }', root.contentItem, "comp")
                for (var i = 0; i < docShown.length; i++)
                    Qt.createQmlObject('import QtQuick; Image { cache: false }', docComp, "img").source = (docShown[i].file.charAt(0) === "/" ? "file://" : "file:///mnt/data/git/oximaroon/") + docShown[i].file
                for (var k = 0; k < docShown.length; k++) { docComp.children[k].x = docShown[k].x; docComp.children[k].y = docShown[k].y }
            }
            var steps = [
                function() {
                    tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                    backend.newDocument(); root.activeTool = -1
                    root.fitPage()
                    var x0 = canvas.worldX(cx - 220), y0 = canvas.worldY(cy - 270), x1 = canvas.worldX(cx + 220), y1 = canvas.worldY(cy + 90)
                    backend.createShape(0, x0, y0, x1, y1, 0)
                    backend.applyCornerRadius(20)
                    backend.setFillGradient(1, 90, JSON.stringify([{ o: 0, c: "#e07a2f" }, { o: 1, c: "#8fbdf0" }]), false)
                    backend.applyTransparencyMode(2)
                    backend.setStroke("#555555", true)
                },
                function() {
                    backend.clearSelection()
                    root.activeTool = 7
                    var tol = 4 / canvas.scale
                    var tx = canvas.worldX(cx - 215), ty = canvas.worldY(cy + 200)
                    backend.textPress(tx, ty, tol, 0)
                    backend.textEnd(tx, ty, false)
                    backend.textKey(0, "Oximaroon is here", 0)
                    backend.textSetStyle(JSON.stringify({ size: 44, weight: 400 }))
                    backend.textKey(14, "", 0)
                    backend.setFill("#b0b0b0", true)
                },
                function() { root.activeTool = -1; backend.clearSelection() },
                function() { backend.marquee(canvas.worldX(cx - 230), canvas.worldY(cy - 280), canvas.worldX(cx + 230), canvas.worldY(cy + 100), false, false) },
                function() { tc.mouseMove(tool, cx - 40, cy - 90, 0, Qt.NoButton); tc.mouseClick(tool, cx - 40, cy - 90, Qt.RightButton, Qt.NoModifier) },
                function() { },                   // the Object card opens by itself, and lays itself out before the next step
                function() { docShown = []; part("part-base", radial.parent) },
                function() { part("part-cards", cards) },
                function() { part("part-strip", viewStrip) },
                function() { part("part-history", history) },
                function() { compose() },
                function() { },
                function() { save("menu", function() {}, false, docComp) },
                function() { docComp.destroy(); var b = found(history, "ringColours"); tc.mouseClick(b, b.width / 2, b.height / 2, Qt.LeftButton, Qt.NoModifier) },
                function() { docShown = []; part("part-base", radial.parent) },
                function() { part("part-cards", cards) },
                function() { part("part-strip", strip) },
                function() { compose() },
                function() { },
                function() { save("wheel", function() {}, false, docComp) },
                function() { docComp.destroy() },
                function() { tc.keyClick(Qt.Key_Escape) },
                function() { while (backend.canUndo) backend.undo() }
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                stage++
            }
        }

        function radialScript() {
            if (!idle()) return
            var cx = canvas.width / 2, cy = canvas.height / 2
            var ox = cx + 100, oy = cy + 50          // where the right-click happens
            function log(what) {
                var t = backend.textStyle === "" ? {} : JSON.parse(backend.textStyle)
                console.log("radialcheck " + what + ": open=" + radial.open + " colourMode=" + radial.colourMode + " hover=" + radial.hover
                            + " hue=" + radial.hue + " shade=" + radial.shade + " chosen=" + radial.chosen + " newFill=" + backend.newFill
                            + " cursor=" + radial.cursor + " editing=" + backend.textEditing + " textColor=" + JSON.stringify(t.color))
            }
            // A point at `deg` (clockwise from 3 o'clock), `k` outer radii from the menu's middle.
            function px(deg, k) { return radial.width / 2 + radial.outer * k * Math.cos(deg * Math.PI / 180) }
            function py(deg, k) { return radial.height / 2 + radial.outer * k * Math.sin(deg * Math.PI / 180) }
            function move(deg, k) { tc.mouseMove(radial, px(deg, k), py(deg, k), 0, Qt.NoButton) }
            function click(deg, k) { move(deg, k); tc.mouseClick(radial, px(deg, k), py(deg, k), Qt.LeftButton, Qt.NoModifier) }
            function open() { tc.mouseMove(tool, ox, oy, 0, Qt.NoButton); tc.mouseClick(tool, ox, oy, Qt.MiddleButton, Qt.NoModifier) }
            function notch(n) { tc.mouseWheel(radial, radial.width / 2, radial.height / 2, 0, -120 * n) }
            function wheelClick() { tc.mouseClick(radial, radial.width / 2, radial.height / 2, Qt.MiddleButton, Qt.NoModifier) }
            function rightClick() { tc.mouseClick(radial, radial.width / 2, radial.height / 2, Qt.RightButton, Qt.NoModifier) }
            function backClick() {
                var x = radial.width / 2 + radial.outer - 28, y = radial.height / 2 - radial.outer + 14
                tc.mouseClick(radial, x, y, Qt.LeftButton, Qt.NoModifier)
            }
            function stripClick(name) {
                function find(item) {
                    if (item.objectName === name) return item
                    for (var i = 0; i < item.children.length; i++) { var f = find(item.children[i]); if (f) return f }
                    return null
                }
                var it = find(strip)
                tc.mouseClick(it, it.width / 2, it.height / 2)
            }
            var noneDeg = (radial.noneIndex + 0.5) * radial.hueSweep
            var inner = 0.65, out = 0.9
            var hueDeg = 3.5 * radial.hueSweep          // the fourth hue
            var shadeDeg = hueDeg + 2.5 * radial.shadeSweep
            function quadrant(name) { click(radial.wedgeMid(radial.groups.indexOf(name)), 0.57) }
            function found(item, name) {
                if (item.objectName === name) return item
                for (var i = 0; i < item.children.length; i++) { var f = found(item.children[i], name); if (f) return f }
                return null
            }
            function cardClick(name) { tc.mouseClick(found(cards, name)) }
            function lit(what) {
                var out = []
                var names = ["Fit", "Page", "All pages", "100%", "Hide bars", "Full screen", "Rulers"]
                for (var i = 0; i < names.length; i++) { var b = found(viewStrip, "card:" + names[i]); out.push(names[i] + "=" + (b ? b.on : "none")) }
                console.log("radialcheck lit " + what + ": " + out.join(" "))
            }
            function openContext() { tc.mouseMove(tool, ox, oy, 0, Qt.NoButton); tc.mouseClick(tool, ox, oy, Qt.RightButton, Qt.NoModifier) }
            var steps = [
                function() { tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                             log("tabs: at launch (expect no tab bar with one document: " + (root.tabList.length === 1 && !tabbar.visible && tabbar.height === 0) + ")")
                             backend.newDocument(); root.activeTool = -1
                             backend.createShape(0, cx - 100, cy - 60, cx + 100, cy + 60, 0)
                             log("before") },
                // The context menu: four quadrants, each with a card beside the ring.
                function() { openContext() },     // the cards lay themselves out before the next step
                function() { log("context: right-clicked with a selection (expect Object card: " + radial.card + ")") },
                function() { save("object", function() {}, false, cards) },
                function() { save("wheel", function() {}, false, radial) },
                // The View strip along the bottom of the context menu: rulers on, menu stays open.
                function() { save("viewstrip", function() {}, false, viewStrip) },
                // Entries that are states light up: the zoom a fit chose, 100%, hidden bars.
                function() { root.fitAll() },
                function() { lit("after Fit") },
                function() { root.fitPage() },
                function() { lit("after Page") },
                function() { root.actualSize() },
                function() { lit("after 100%") },
                function() { canvas.zoomAt(2, canvas.width / 2, canvas.height / 2) },
                function() { lit("after zooming in") },
                function() { root.chromeHidden = true },
                function() { lit("bars hidden") },
                function() { root.chromeHidden = false; root.fitAll() },
                function() { var b = found(viewStrip, "card:Rulers"); log("context: View strip Rulers button found=" + (b !== null) + " enabled=" + (b && b.enabled) + " rulers before=" + ui.showRulers); if (b) tc.mouseClick(b) },
                function() { var g = found(viewStrip, "card:Clear guides"); log("context: Rulers now " + ui.showRulers + ", menu open " + radial.open + "; Clear guides enabled=" + (g && g.enabled) + " opacity=" + (g && g.opacity) + " (no guides: expect dimmed)"); ui.showRulers = false },
                function() { var rb = radial.mapToItem(root.contentItem, radial.width / 2, radial.height / 2 + radial.outer).y; log("context: strip top " + viewStrip.y.toFixed(0) + ", height " + viewStrip.height.toFixed(0) + ", bottom of the ring " + rb.toFixed(0) + " (the strip is along the top: its bottom " + (viewStrip.y + viewStrip.height).toFixed(0) + " must be above the cards' top " + cards.y.toFixed(0) + " and the ring's top " + (radial.mapToItem(root.contentItem, radial.width / 2, radial.height / 2 - radial.outer).y).toFixed(0) + "), window " + root.contentItem.width + "x" + root.contentItem.height) },
                function() { var b = found(viewStrip, "card:Grid"); log("context: Grid button found=" + (b !== null) + " snapGrid before=" + backend.snapGrid + " toolbar side=" + ui.toolbarSide + " (Left lit: " + found(viewStrip, "card:Left").on + ")"); if (b) tc.mouseClick(b) },
                function() { log("context: Grid now " + backend.snapGrid + " (expect true), menu open " + radial.open + ", Grid lit " + found(viewStrip, "card:Grid").on); backend.snapGrid = false },
                // The tool dock at the top moves down out of the strip's way while the menu is up.
                function() { ui.toolbarSide = "top" },
                function() { log("context: dock at the top, menu open: dock y " + dock.y.toFixed(0) + ", strip bottom " + (viewStrip.y + viewStrip.height).toFixed(0) + " (expect the dock below the strip)"); ui.toolbarSide = "left" },
                function() { save("history", function() {}, false, history); log("context: buttons' middle " + (history.x + history.width / 2) + ", ring's " + radial.mapToItem(history.parent, radial.width / 2, 0).x + ", window's " + history.parent.width / 2) },
                function() { backend.applyTransparencyMode(2) },
                function() { save("objectfade", function() {}, false, cards) },
                function() { backend.applyTransparencyMode(0) },
                // and with one already set as the card opens
                function() { rightClick(); backend.applyTransparencyMode(2) },
                function() { openContext() },
                function() { save("objectfade2", function() {}, false, cards) },
                function() { backend.applyTransparencyMode(0) },
                function() { cardClick("card:Duplicate"); log("context: Duplicate (expect open, " + backend.layersJson + ")") },
                function() { tc.mouseClick(found(history, "ringUndo")); log("context: Undo (expect open, one object: " + backend.layersJson + ")"); backend.selectAll() },
                function() { quadrant("Layers") },
                function() { log("context: Layers quadrant (expect card 2: " + radial.card + ", height " + Math.round(cards.height) + ")"); save("layers", function() {}, false, cards) },
                function() { quadrant("Page") },
                function() { log("context: Page quadrant (expect card 3: " + radial.card + ")"); save("page", function() {}, false, cards) },
                function() { notch(1) },
                function() { log("context: one notch on (expect Document, card 0: " + radial.card + ", in focus " + radial.hover + ")"); save("document", function() {}, false, cards) },
                function() { quadrant("Document"); log("context: clicked the open quadrant (expect no card: " + radial.card + ", open " + radial.open + ")") },
                function() { save("context", function() {}, false, radial.parent) },
                function() { rightClick(); log("context: right-clicked again (expect closed)") },
                function() { openContext() },
                function() { tc.keyClick(Qt.Key_Escape); log("context: Esc (expect closed)") },
                // A middle drag opens nothing (the simulated drag does not pan, so panning is not checked here).
                function() { 
                             tc.mousePress(tool, ox, oy, Qt.MiddleButton); for (var i = 1; i <= 5; i++) tc.mouseMove(tool, ox + 20 * i, oy, 0, Qt.MiddleButton)
                             tc.mouseRelease(tool, ox + 100, oy, Qt.MiddleButton)
                             log("middle drag (expect closed)") },
                function() { open(); log("middle click (expect open in colour, nothing in focus)") },
                function() { click(hueDeg, inner); log("clicked a hue (expect hue=3)") },
                function() { move(shadeDeg, out); log("over a shade (expect preview, shade=7)") },
                function() { save("shades", function() {}, false, radial.parent) },
                function() { rightClick(); log("right-click (expect shades closed)") },
                function() { rightClick(); log("right-click again (expect closed, colour back)") },
                function() { open(); click(hueDeg, inner); backClick(); log("Back button (expect hue=-1, open)") },
                function() { click(hueDeg, inner); click(shadeDeg, out); log("clicked a shade (expect closed, kept)") },
                // Kept open: shades are kept and the wheel stays up, a drag moves the view, only Esc closes.
                function() { backend.undo(); ui.wheelSticky = true; open(); click(hueDeg, inner); click(shadeDeg, out)
                             log("sticky: clicked a shade (expect still open: " + radial.open + ", kept: " + backend.styleFill + ", chosen " + radial.chosen + ")") },
                function() { click(shadeDeg + 2 * radial.shadeSweep, out); log("sticky: a second shade (expect open: " + radial.open + ", fill " + backend.styleFill + ")") },
                function() { gcheck = { f: backend.styleFill, t: radial.target }; tc.keyClick(Qt.Key_Shift); log("sticky: Shift after a kept shade (target " + gcheck.t + " -> " + radial.target + ", chosen " + radial.chosen + ", stroke " + backend.styleStroke + ", fill " + backend.styleFill + ", kept fill " + gcheck.f + ")") },
                function() { tc.keyClick(Qt.Key_Shift); tc.keyClick(Qt.Key_Shift); tc.keyClick(Qt.Key_Shift); log("sticky: Shift round to Fill again (target " + radial.target + ", fill " + backend.styleFill + ")") },
                function() { gcheck = { panX: canvas.panX }; var dx0 = radial.width / 2 + 330, dy0 = 140; tc.mousePress(radial, dx0, dy0, Qt.LeftButton); for (var i = 1; i <= 6; i++) tc.mouseMove(radial, dx0 - 12 * i, dy0, 0, Qt.LeftButton); tc.mouseRelease(radial, dx0 - 72, dy0, Qt.LeftButton)
                             log("sticky: dragged (expect open: " + radial.open + ", view moved: " + (canvas.panX !== gcheck.panX) + ")") },
                function() { tc.mouseClick(radial, 70, 300, Qt.LeftButton, Qt.NoModifier); log("sticky: clicked empty canvas (expect open " + radial.open + ", nothing selected: " + backend.selectionCount + ")") },
                function() { tc.mouseClick(radial, radial.width / 2 + 330, 200, Qt.LeftButton, Qt.NoModifier); log("sticky: clicked the shape (expect open " + radial.open + ", selected: " + backend.selectionCount + ")") },
                function() { gcheck = { z: canvas.zoomIndex }; tc.keyClick(Qt.Key_Equal, Qt.ControlModifier); log("sticky: Ctrl+= (expect zoom in: " + gcheck.z + " -> " + canvas.zoomIndex + ", open " + radial.open + ")") },
                function() { gcheck = { z: canvas.zoomIndex }; tc.keyClick(Qt.Key_Minus, Qt.ControlModifier); log("sticky: Ctrl+- (expect zoom out: " + gcheck.z + " -> " + canvas.zoomIndex + ", open " + radial.open + ")") },
                function() { gcheck = { y: canvas.panY, h: radial.hover }; tc.mouseWheel(radial, radial.width / 2 + 330, 200, 0, -120, Qt.NoButton, Qt.NoModifier)
                             log("sticky: scrolled off the rings (expect the view moved: " + (canvas.panY !== gcheck.y) + ", focus unchanged: " + (radial.hover === gcheck.h) + ")") },
                function() { gcheck = { z: canvas.zoomIndex }; tc.mouseWheel(radial, radial.width / 2 + 330, 200, 0, 120, Qt.NoButton, Qt.ControlModifier)
                             log("sticky: Ctrl+scroll off the rings (expect zoom: " + gcheck.z + " -> " + canvas.zoomIndex + ")") },
                function() { gcheck = { y: canvas.panY, h: radial.shade }; tc.mouseWheel(radial, radial.width / 2 + (radial.hole + radial.ring) / 2, radial.height / 2, 0, -120, Qt.NoButton, Qt.NoModifier)
                             log("sticky: scrolled on the rings (expect the view still: " + (canvas.panY === gcheck.y) + ", a shade chosen: " + (radial.shade !== gcheck.h) + ")") },
                function() { log("sticky: the frame under the wheel (expect visible: " + selBox.visible + ", standing off by " + selBox.pad + ", handles hidden: " + !handleRepeater.itemAt(2).visible + ")") },
                function() { rightClick(); rightClick(); log("sticky: right-clicks (expect still open: " + radial.open + ")") },
                function() { tc.keyClick(Qt.Key_Escape); log("sticky: Esc (expect closed: " + !radial.open + ", fill kept: " + backend.styleFill + ")"); ui.wheelSticky = false },
                function() { log("sticky: the frame is back (expect visible: " + selBox.visible + ", pad " + selBox.pad + ")") },
                // The context menu moves and zooms the view too, off its ring and cards.
                function() { tc.mouseMove(tool, ox, oy, 0, Qt.NoButton); tc.mouseClick(tool, ox, oy, Qt.RightButton, Qt.NoModifier) },
                function() { gcheck = { y: canvas.panY, h: radial.hue }; tc.mouseWheel(radial, radial.width / 2, radial.height / 2 + radial.outer + 40, 0, -120, Qt.NoButton, Qt.NoModifier)
                             log("context: scrolled off the ring (expect the view moved: " + (canvas.panY !== gcheck.y) + ", card unchanged: " + (radial.hue === gcheck.h) + ", open " + radial.open + ")") },
                function() { gcheck = { z: canvas.zoomIndex }; tc.mouseWheel(radial, radial.width / 2, radial.height / 2 + radial.outer + 40, 0, 120, Qt.NoButton, Qt.ControlModifier)
                             log("context: Ctrl+scroll off the ring (expect zoom: " + gcheck.z + " -> " + canvas.zoomIndex + ")") },
                function() { gcheck = { z: canvas.zoomIndex }; tc.keyClick(Qt.Key_Equal, Qt.ControlModifier); log("context: Ctrl+= (expect zoom in: " + gcheck.z + " -> " + canvas.zoomIndex + ", open " + radial.open + ")") },
                function() { gcheck = { x: canvas.panX, y: canvas.panY }; tc.mousePress(radial, radial.width / 2, radial.height / 2 + radial.outer + 40, Qt.LeftButton); tc.mouseMove(radial, radial.width / 2 + 60, radial.height / 2 + radial.outer + 70); tc.mouseRelease(radial, radial.width / 2 + 60, radial.height / 2 + radial.outer + 70, Qt.LeftButton)
                             log("context: dragged off the ring (expect still open: " + radial.open + ", view moved: " + (canvas.panX !== gcheck.x || canvas.panY !== gcheck.y) + ")") },
                function() { gcheck = { y: canvas.panY, h: radial.hue }; tc.mouseWheel(radial, radial.width / 2 + (radial.hole + radial.ring) / 2, radial.height / 2, 0, -120, Qt.NoButton, Qt.NoModifier)
                             log("context: scrolled on the ring (expect the view still: " + (canvas.panY === gcheck.y) + ", the card turned: " + (radial.hue !== gcheck.h) + ")") },
                function() { gcheck = { h: radial.hue }; tc.keyClick(Qt.Key_Tab); log("context: Tab (expect the next card: " + gcheck.h + " -> " + radial.hue + ")") },
                function() { gcheck = { h: radial.hue }; tc.keyClick(Qt.Key_Backtab, Qt.ShiftModifier); log("context: Shift+Tab (expect back: " + gcheck.h + " -> " + radial.hue + ", status bar still shown: " + pill.shown + ")") },
                function() { tc.mouseClick(radial, radial.width / 2, radial.height / 2 + radial.outer + 40, Qt.LeftButton, Qt.NoModifier); log("context: a click off the ring (expect closed: " + !radial.open + ")") },
                // The wheel alone, the pointer resting in the middle.
                // No colour, the strip, and a typed colour.
                function() { backend.undo(); backend.setStrokeWidth(4); open(); move(noneDeg, inner); log("over None (expect no fill previewed: " + !backend.styleFillOn + ")") },
                function() { save("none", function() {}, false, radial.parent) },
                function() { save("strip", function() {}, false, strip) },
                function() { click(noneDeg, inner); log("clicked None (expect closed, fill off: " + !backend.styleFillOn + ")") },
                function() { backend.undo(); open(); click((radial.whiteIndex + 0.5) * radial.hueSweep, inner); log("clicked White (expect closed, fill " + backend.styleFill + ")") },
                function() { backend.undo(); open(); move((radial.blackIndex + 0.5) * radial.hueSweep, inner); log("over Black (expect fill " + backend.styleFill + " black, hue=-1)") },
                function() { save("black", function() {}, false, radial.parent) },
                function() { click((radial.blackIndex + 0.5) * radial.hueSweep, inner); log("clicked Black (expect closed)") },
                function() { backend.undo(); log("undo (expect fill on: " + backend.styleFillOn + ")"); open(); radial.setTarget(1); strip.showColour() },
                function() { move(noneDeg, inner); move(hueDeg, inner); log("stroke: None then a hue (expect width 4: " + backend.styleStrokeWidth + ", on: " + backend.styleStrokeOn + ")") },
                function() { tc.keyClick(Qt.Key_Escape); open() },
                function() { stripClick("ringTarget"); log("opened the target menu (expect open, menu visible): menu=" + targetMenu.visible) },
                function() { log("the menu is up (expect the wheel still open): open=" + radial.open + ", menu=" + targetMenu.visible) },
                function() { tc.mouseClick(targetMenu.itemAt(1)); log("chose Stroke in it (expect open, target 1, menu closed): open=" + radial.open + " target=" + radial.target + " menu=" + targetMenu.visible) },
                function() { radial.setTarget(0); strip.showColour(); tc.keyClick(Qt.Key_Escape); open() },
                function() { stripClick("ringHex"); log("clicked the hex field (expect still open)") },
                function() { hexField.text = "#123456"; tc.keyClick(Qt.Key_Return); log("typed a colour + Enter (expect closed, fill " + backend.styleFill + ")") },
                function() { backend.undo(); open(); stripClick("ringHex"); tc.keyClick(Qt.Key_Escape); log("Esc in the hex field (expect closed)") },
                function() { open(); click(8.5 * radial.hueSweep, inner); move(8.5 * radial.hueSweep + 2 * radial.shadeSweep, out) },
                function() { save("blue", function() {}, false, radial.parent) },
                function() { tc.keyClick(Qt.Key_Escape); log("Esc after the blue shades (expect closed)") },
                // Gradients: the strip makes one, the wheel colours its stops, Esc takes it all back.
                function() { open(); stripClick("fillKindLinear"); log("Linear (expect gradient: " + radial.gradientMode + ")") },
                function() { click(hueDeg, inner); click(shadeDeg, out); log("clicked a shade (expect open, stop 0 = " + radial.fillGradient.stops[0].c + ")") },
                function() { stripClick("stopMarker1"); move(0, 0); log("selected stop " + ringGradient.sel) },
                function() { click((radial.blackIndex + 0.5) * radial.hueSweep, inner); log("hex field " + hexField.text + "; clicked Black (expect stop 1 = " + radial.fillGradient.stops[1].c + ", stop 0 kept " + radial.fillGradient.stops[0].c + ")") },
                function() { save("gradient", function() {}, false, radial.parent) },
                function() { save("gradientstrip", function() {}, false, strip) },
                function() { move(noneDeg, inner); log("over None (expect no fill: on=" + backend.styleFillOn + " gradient='" + backend.styleFillGradient + "')") },
                function() { move(0, 0); log("off None (expect the gradient back, stop 1 " + (radial.fillGradient ? radial.fillGradient.stops[1].c : "GONE") + ", on=" + backend.styleFillOn + ")") },
                function() { stripClick("gradientAngle"); log("clicked the angle slider (expect open: " + radial.open + ", angle " + radial.fillGradient.angle + ")") },
                function() { tc.keyClick(Qt.Key_Escape); log("Esc (expect closed, no gradient: '" + backend.styleFillGradient + "')") },
                function() { open(); stripClick("fillKindLinear"); click(noneDeg, inner); log("clicked None on a gradient (expect closed, no fill: open=" + radial.open + " on=" + backend.styleFillOn + " gradient='" + backend.styleFillGradient + "')") },
                function() { backend.undo(); log("undo (expect the gradient back: " + (backend.styleFillGradient !== "") + ")"); backend.undo(); log("undo again (expect no gradient: '" + backend.styleFillGradient + "')") },
                function() { open(); stripClick("fillKindRadial"); stripClick("ringDone"); log("Radial then Done (expect closed, kept: " + (backend.styleFillGradient !== "") + ")") },
                function() { open(); move(hueDeg, inner); rightClick(); log("right-click closes (expect gradient still there: " + (backend.styleFillGradient !== "") + ")") },
                function() { open(); stripClick("fillKindSolid"); log("Solid (expect no gradient: '" + backend.styleFillGradient + "')") },
                function() { tc.keyClick(Qt.Key_Escape); log("Esc (expect the gradient back: " + (backend.styleFillGradient !== "") + ")") },
                function() { backend.undo(); log("undo (expect no gradient: '" + backend.styleFillGradient + "')") },
                function() { open(); move(0, 0); notch(1); notch(1); notch(1); notch(1); log("wheel: four notches (expect hover=3)") },
                function() { wheelClick(); log("wheel: click (expect hue=3, shade=5)") },
                function() { notch(1); notch(1); log("wheel: two notches (expect shade=7)") },
                function() { wheelClick(); log("wheel: click (expect closed, kept)") },
                function() { root.activeTool = 7; backend.newDocument() },
                function() { tc.mouseClick(tool, tool.width * 0.15, tool.height * 0.3, Qt.LeftButton, Qt.NoModifier)
                             var w = "Hello world"; for (var c = 0; c < w.length; c++) tc.keyClick(w.charAt(c)) },
                function() { tc.keyClick(Qt.Key_Home); for (var i = 0; i < 5; i++) tc.keyClick(Qt.Key_Right, Qt.ShiftModifier) },
                function() { open(); click(hueDeg, inner); move(shadeDeg, out); log("text: over a shade (expect nothing applied yet)") },
                function() { click(shadeDeg, out); log("text: clicked (expect closed, coloured, still editing)") },
                function() { tc.keyClick(Qt.Key_Z, Qt.ControlModifier); log("text: Ctrl+Z (expect no colour)") },
                function() { openContext() },
                function() { log("context: while typing (expect Object card: " + radial.card + ", editing " + backend.textEditing + ")"); save("objecttext", function() {}, false, cards) },
                function() { tc.keyClick(Qt.Key_Escape); log("context: Esc (expect closed, still typing)") },
                // With no menu bar, the keys still run the commands.
                function() { root.activeTool = -1; tool.forceActiveFocus(); backend.newDocument(); backend.createShape(0, 10, 10, 90, 90, 0) },
                function() { tc.keyClick(Qt.Key_A, Qt.ControlModifier); tc.keyClick(Qt.Key_D, Qt.ControlModifier); log("keys: Ctrl+A, Ctrl+D (expect two objects: " + backend.layersJson + ")") },
                function() { tc.keyClick(Qt.Key_Z, Qt.ControlModifier); log("keys: Ctrl+Z (expect one object: " + backend.layersJson + ")"); save("nobar", function() {}, false, radial.parent) },
                function() { tool.forceActiveFocus(); tc.keyClick(Qt.Key_Q); log("keys: Q (expect the wheel, nothing in focus)") },
                function() { tc.keyClick(Qt.Key_Q); log("keys: Q again (expect closed)") },
                function() { openContext() },
                function() { save("centre", function() {}, false, history); tc.mouseClick(found(history, "ringColours")); log("keys: the ring's colour button (expect the wheel)") },
                function() { tc.keyClick(Qt.Key_Escape); log("keys: Esc (expect closed)") },
                function() { openContext() },
                function() { tc.keyClick(Qt.Key_Q); log("keys: Q over the context menu (expect the wheel)") },
                function() { tc.keyClick(Qt.Key_Escape) },
                // A second document brings the tab bar.
                function() { backend.createShape(0, 10, 10, 90, 90, 0); backend.newDocument() },
                function() { log("tabs: two documents (expect a tab bar: " + (tabbar.visible && tabbar.height === 30) + ", " + root.tabList.length + " open)") },
                function() { tool.forceActiveFocus(); tc.keyClick(Qt.Key_Menu); log("menu key (expect the context menu: " + (radial.open && !radial.colourMode) + ")") },
                function() { tc.keyClick(Qt.Key_Menu); log("menu key again (expect closed: " + !radial.open + ")") },
                function() { root.activeTool = -1; backend.createShape(0, 20, 20, 120, 120, 0); backend.setFill("#cc3366", true); backend.createShape(0, 140, 20, 240, 120, 0); backend.setFill("#228844", true); root.refreshUsedColours() },
                function() { tc.keyClick(Qt.Key_Q) },
                function() { save("used", function() {}, false, radial.parent); var row = found(strip, "ringUsed"); tc.mouseClick(row.children[0]); log("quick palette (expect closed: " + !radial.open + ", fill " + root.usedColours[0] + " got " + backend.styleFill + ")") },
                function() { tc.keyClick(Qt.Key_Tab); log("Tab (expect status bar going: " + !pill.shown + ")") },
                function() { log("Tab: (expect status bar gone: " + !pill.visible + ")"); tc.keyClick(Qt.Key_Tab) },
                // A finger on the screen opens neither wheel.
                function() { var t = tc.touchEvent(tool); t.press(0, tool, ox, oy); t.commit(); t.release(0, tool, ox, oy); t.commit()
                             log("a touch on the canvas (expect closed)") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                stage++
            }
        }

        // Rounded rectangles drawn with real mouse events, then, with the rectangle tool still active,
        // Convert to Path on a rectangle drawn with the mouse, then after a radius change, a corner
        // resize and a radius-handle drag: each must convert (status 0), never "nothing to convert".
        function topathScript() {
            if (!idle()) return
            var tl = canvas.width, th = canvas.height
            function log(what, r) {
                console.log("topathcheck " + what + ": result=" + r + " objects=" + backend.objectCount + " selected=" + backend.selectionCount
                            + " rect=" + backend.rectSelected)
            }
            function drag(x0, y0, x1, y1) {
                tc.mousePress(tool, x0, y0, Qt.LeftButton, Qt.NoModifier)
                for (var i = 1; i <= 10; i++)
                    tc.mouseMove(tool, x0 + (x1 - x0) * i / 10, y0 + (y1 - y0) * i / 10, 0, Qt.LeftButton)
                tc.mouseRelease(tool, x1, y1, Qt.LeftButton, Qt.NoModifier)
            }
            function convertAndUndo(what) { var r = backend.objectsToPaths(); log(what, r); backend.undo() }
            var steps = [
                function() { tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                             backend.newDocument(); root.activeTool = 0
                             drag(tl * 0.25, th * 0.3, tl * 0.55, th * 0.6)
                             convertAndUndo("plain rectangle, rectangle tool still active") },
                function() { root.activeTool = -1; convertAndUndo("same, select tool") },
                function() { backend.applyCornerRadius(30); convertAndUndo("after a radius change") },
                function() {
                    var hx = (backend.selX + backend.selW) * canvas.scale - canvas.panX / canvas.dpr
                    var hy = (backend.selY + backend.selH) * canvas.scale - canvas.panY / canvas.dpr
                    tc.mousePress(tool, hx, hy, Qt.LeftButton, Qt.NoModifier)
                    for (var q = 1; q <= 10; q++) tc.mouseMove(tool, hx + 5 * q, hy + 3 * q, 0, Qt.LeftButton)
                    tc.mouseRelease(tool, hx + 50, hy + 30, Qt.LeftButton, Qt.NoModifier)
                    convertAndUndo("after a corner resize") },
                function() {
                    var rp = backend.radiusHandle(canvas.scale)
                    if (rp !== "") {
                        var p = JSON.parse(rp)
                        var rx = p[0] * canvas.scale - canvas.panX / canvas.dpr, ry = p[1] * canvas.scale - canvas.panY / canvas.dpr
                        tc.mousePress(tool, rx, ry, Qt.LeftButton, Qt.NoModifier)
                        for (var q = 1; q <= 6; q++) tc.mouseMove(tool, rx + 4 * q, ry, 0, Qt.LeftButton)
                        tc.mouseRelease(tool, rx + 24, ry, Qt.LeftButton, Qt.NoModifier)
                    }
                    convertAndUndo("after a radius-handle drag") },
                function() { root.activeTool = 0
                             drag(tl * 0.1, th * 0.1, tl * 0.2, th * 0.2)
                             root.pathCmd("toPath")
                             console.log("topathcheck first press through the menu command: status='" + root.pathOpStatus + "' selected=" + backend.selectionCount)
                             root.pathCmd("toPath")
                             console.log("topathcheck second press (already a path): status='" + root.pathOpStatus + "'") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                stage++
            }
        }
        // Node tool after Convert to Path, and adding nodes by double-click, with real mouse events:
        // a rectangle is drawn and converted (the Node tool must come up on it with its 4 nodes showing),
        // double-clicking the top edge adds a node and selects it, Break at Node cuts there, undo steps
        // back, and the right-click context says "line" on the line and "anchor" on an anchor.
        function nodeaddScript() {
            if (!idle()) return
            var tl = canvas.width, th = canvas.height
            function nodes() { var j = backend.nodesJson; return j === "" ? 0 : JSON.parse(j).subs[0].a.length }
            function subs() { var j = backend.nodesJson; return j === "" ? 0 : JSON.parse(j).subs.length }
            function log(what) {
                console.log("nodeaddcheck " + what + ": tool=" + root.activeTool + " nodes=" + nodes() + " subpaths=" + subs()
                            + " nodeSelected=" + backend.nodeSelected + " smooth=" + backend.nodeSmooth + " objects=" + backend.objectCount)
            }
            function drag(x0, y0, x1, y1) {
                tc.mousePress(tool, x0, y0, Qt.LeftButton, Qt.NoModifier)
                for (var i = 1; i <= 10; i++)
                    tc.mouseMove(tool, x0 + (x1 - x0) * i / 10, y0 + (y1 - y0) * i / 10, 0, Qt.LeftButton)
                tc.mouseRelease(tool, x1, y1, Qt.LeftButton, Qt.NoModifier)
            }
            // Screen position of a world point.
            function sx(wx) { return wx * canvas.scale - canvas.panX / canvas.dpr }
            function sy(wy) { return wy * canvas.scale - canvas.panY / canvas.dpr }
            var steps = [
                function() { tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                             backend.newDocument(); root.activeTool = 0
                             drag(tl * 0.25, th * 0.3, tl * 0.6, th * 0.65)
                             log("rectangle drawn (rectangle tool)") },
                function() { root.pathCmd("toPath"); log("after To path (expect tool=6, 4 nodes showing, none selected)") },
                function() {
                    // The middle of the top edge, in screen pixels, from the path's own nodes.
                    var d = JSON.parse(backend.nodesJson).subs[0].a
                    var xs = d.map(function(q) { return q[0] }), ys = d.map(function(q) { return q[1] })
                    var x0 = Math.min.apply(null, xs), x1 = Math.max.apply(null, xs), y0 = Math.min.apply(null, ys)
                    tc.mouseDoubleClickSequence(tool, sx((x0 + x1) / 2), sy(y0), Qt.LeftButton, Qt.NoModifier)
                    log("double-click on the top edge (expect 5 nodes, the new one selected and smooth)") },
                function() { log("break at the selected node: status " + backend.breakAtNode() + " (expect subpaths=1, open, 6 anchors: the cut node at both ends)") },
                function() { backend.undo(); log("undo the break (expect 5 nodes, closed)") },
                function() { backend.undo(); log("undo the added node (expect 4 nodes)") },
                function() {
                    var d = JSON.parse(backend.nodesJson).subs[0].a
                    var xs = d.map(function(q) { return q[0] }), ys = d.map(function(q) { return q[1] })
                    var mx = (Math.min.apply(null, xs) + Math.max.apply(null, xs)) / 2, ty = Math.min.apply(null, ys)
                    var onLine = backend.nodeContext(mx, ty, 7 / canvas.scale)
                    var onAnchor = backend.nodeContext(d[0][0], d[0][1], 7 / canvas.scale)
                    var off = backend.nodeContext(mx, ty + 80, 7 / canvas.scale)
                    console.log("nodeaddcheck context (expect line=2 anchor=1 empty=0): line=" + onLine + " anchor=" + onAnchor + " empty=" + off)
                    var r = backend.nodeBreakAt(mx, ty, 7 / canvas.scale)
                    log("add node and break here: status " + r + " (expect 0; the cut leaves the node at both ends: 6 anchors, open)") },
                function() { backend.undo(); backend.undo(); log("two undos (expect 4 nodes closed again)") },
                function() { backend.nodeExit(); root.activeTool = 0
                             drag(tl * 0.7, th * 0.1, tl * 0.9, th * 0.25)    // a second rectangle
                             root.pathCmd("toPath") },                         // converted: the Node tool is up on it
                function() {
                    var d = JSON.parse(backend.nodesJson).subs[0].a
                    var xs = d.map(function(q) { return q[0] }), ys = d.map(function(q) { return q[1] })
                    var lo = Math.min.apply(null, xs), hi = Math.max.apply(null, xs)
                    stash = [lo + 0.3 * (hi - lo), Math.min.apply(null, ys)]   // on the line, clear of the handles
                    root.activeTool = -1
                    log("back on the select tool (expect tool=-1, no nodes showing)") },
                function() {
                    // Double-click the path's top edge with the select tool: it switches to the Node tool.
                    tc.mouseDoubleClickSequence(tool, sx(stash[0]), sy(stash[1]), Qt.LeftButton, Qt.NoModifier)
                    log("select tool, double-click a path (expect tool=6 with its 4 nodes showing)") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                stage++
                if (stage / 2 - 1 === 2 || stage / 2 - 1 === 3) save("n" + (stage / 2 - 1), null, true)
            }
        }
        // Grouping with real key presses and mouse. Three overlapping rectangles; select all and press
        // Ctrl+G (one group, selected), Ctrl+G again (refused: it already is one group), Ctrl+Shift+G
        // (three objects again), Ctrl+G (a group again). With the group in place, a click on one member
        // must select the whole group (same size as all three together) and a drag moves all of it.
        function groupScript() {
            if (!idle()) return
            var tl = canvas.width, th = canvas.height
            function log(what) {
                console.log("groupcheck " + what + ": objects=" + backend.objectCount + " selected=" + backend.selectionCount
                            + " selW=" + backend.selW.toFixed(1) + " selX=" + backend.selX.toFixed(1)
                            + " status='" + root.pathOpStatus.substring(0, 40) + "' modified=" + backend.modified)
            }
            function drag(x0, y0, x1, y1) {
                tc.mousePress(tool, x0, y0, Qt.LeftButton, Qt.NoModifier)
                for (var i = 1; i <= 10; i++)
                    tc.mouseMove(tool, x0 + (x1 - x0) * i / 10, y0 + (y1 - y0) * i / 10, 0, Qt.LeftButton)
                tc.mouseRelease(tool, x1, y1, Qt.LeftButton, Qt.NoModifier)
            }
            function key(k, mods) { tc.keyClick(k, mods) }
            var C = Qt.ControlModifier, CS = Qt.ControlModifier | Qt.ShiftModifier
            var steps = [
                function() { tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                             backend.newDocument(); root.activeTool = 0 },
                function() { drag(tl * 0.20, th * 0.20, tl * 0.40, th * 0.40); backend.setFill("#e53935", true) },
                function() { drag(tl * 0.35, th * 0.30, tl * 0.55, th * 0.50); backend.setFill("#43a047", true) },
                function() { drag(tl * 0.50, th * 0.40, tl * 0.70, th * 0.60); backend.setFill("#1e88e5", true)
                             root.activeTool = -1; backend.selectAll(); log("three rectangles, all selected") },
                function() { key(Qt.Key_G, C);  log("Ctrl+G (expect 1 selected: the group, spanning all three)") },
                function() { key(Qt.Key_G, C);  log("Ctrl+G again (expect refused: still 1, message says it is one group's contents)") },
                function() { key(Qt.Key_G, CS); log("Ctrl+Shift+G (expect 3 selected, the same total width as before, no message)") },
                function() { key(Qt.Key_G, CS); log("Ctrl+Shift+G with nothing to ungroup (expect 3, message)") },
                function() { key(Qt.Key_G, C);  log("Ctrl+G (expect a group again: 1 selected)") },
                function() { backend.clearSelection()
                             tc.mouseClick(tool, tl * 0.25, th * 0.25, Qt.LeftButton, Qt.NoModifier)
                             log("click on the first rectangle only (expect the whole group: 1 selected, full width)") },
                function() { var x0 = backend.selX
                             drag(tl * 0.25, th * 0.25, tl * 0.25 + 60, th * 0.25 + 40)
                             console.log("groupcheck dragged the group 60 px right: selX moved " + ((backend.selX - x0) * canvas.scale).toFixed(1)
                                         + " px (expect 60.0), selected=" + backend.selectionCount) },
                function() { backend.undo(); backend.undo(); backend.undo(); log("undo drag, group, ungroup... (3 undos)") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                stage++
            }
        }
        // Groups: a plain click takes the group, Ctrl+click the shape inside it, a double-click enters
        // the group (its members are then picked directly, a drag moves one of them, Esc or the chip or a
        // double-click on empty canvas leave), and Ungroup / Ungroup All Levels take groups apart.
        function groupenterScript() {
            if (!idle()) return
            var tl = canvas.width, th = canvas.height
            function find(item, name) {
                if (item.objectName === name) return item
                for (var i = 0; i < item.children.length; ++i) { var r = find(item.children[i], name); if (r) return r }
                return null
            }
            function log(what) {
                console.log("groupentercheck " + what + ": selected=" + backend.selectionCount + " selX=" + backend.selX.toFixed(1)
                            + " selW=" + backend.selW.toFixed(1) + " inGroup=" + backend.inGroup
                            + " status='" + root.pathOpStatus.substring(0, 40) + "'")
            }
            function drag(x0, y0, x1, y1) {
                tc.mousePress(tool, x0, y0, Qt.LeftButton, Qt.NoModifier)
                for (var i = 1; i <= 10; i++)
                    tc.mouseMove(tool, x0 + (x1 - x0) * i / 10, y0 + (y1 - y0) * i / 10, 0, Qt.LeftButton)
                tc.mouseRelease(tool, x1, y1, Qt.LeftButton, Qt.NoModifier)
            }
            var C = Qt.ControlModifier, CS = Qt.ControlModifier | Qt.ShiftModifier
            var bx = tl * 0.45, by = th * 0.32       // inside the second rectangle only
            var steps = [
                function() { tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                             backend.newDocument(); root.activeTool = 0 },
                function() { drag(tl * 0.10, th * 0.20, tl * 0.30, th * 0.40); backend.setFill("#e53935", true) },
                function() { drag(tl * 0.40, th * 0.20, tl * 0.60, th * 0.40); backend.setFill("#43a047", true) },
                function() { drag(tl * 0.70, th * 0.20, tl * 0.90, th * 0.40); backend.setFill("#1e88e5", true)
                             root.activeTool = -1; backend.selectAll(); tc.keyClick(Qt.Key_G, C) },
                function() { backend.clearSelection(); tc.mouseClick(tool, bx, by, Qt.LeftButton, Qt.NoModifier)
                             log("plain click on the middle rectangle (expect the whole group: 1 selected, wide)") },
                function() { tc.mouseClick(tool, bx, by, Qt.LeftButton, C)
                             log("Ctrl+click on it (expect the one rectangle: 1 selected, about a quarter of the width)") },
                function() { tc.mouseDoubleClickSequence(tool, bx, by, Qt.LeftButton, Qt.NoModifier)
                             log("double-click on it (expect inGroup true, chip visible, the one rectangle selected)") },
                function() { tc.mouseClick(tool, tl * 0.20, th * 0.30, Qt.LeftButton, Qt.NoModifier)
                             log("click on the left rectangle inside the group (expect that one rectangle)") },
                function() { var x0 = backend.selX, y0 = backend.selY
                             drag(tl * 0.20, th * 0.30, tl * 0.20, th * 0.30 + 50)
                             console.log("groupentercheck dragged one member 50 px down: still inGroup=" + backend.inGroup
                                         + " selX unchanged=" + (Math.abs(backend.selX - x0) < 0.01)
                                         + " moved " + ((backend.selY - y0) * canvas.scale).toFixed(1) + " px (expect 50.0) selected=" + backend.selectionCount) },
                function() { tc.keyClick(Qt.Key_A, C); log("Select All inside the group (expect the 3 members)") },
                function() { tc.mouseClick(tool, tl * 0.5, th * 0.8, Qt.LeftButton, Qt.NoModifier)
                             log("click on empty canvas (expect still inGroup, nothing selected)") },
                function() { tc.keyClick(Qt.Key_Escape); log("Esc (expect left the group, the group selected: 1 wide)") },
                function() { tc.mouseDoubleClickSequence(tool, bx, by, Qt.LeftButton, Qt.NoModifier); log("entered again") },
                function() { backend.leaveGroup(); log("left through the command (expect left, group selected)") },
                function() { tc.mouseDoubleClickSequence(tool, bx, by, Qt.LeftButton, Qt.NoModifier)
                             tc.mouseDoubleClickSequence(tool, tl * 0.5, th * 0.8, Qt.LeftButton, Qt.NoModifier)
                             log("entered, then double-clicked empty canvas (expect left, group selected)") },
                function() { tc.mouseClick(tool, bx, by, Qt.LeftButton, Qt.NoModifier); tc.keyClick(Qt.Key_G, CS)
                             log("Ctrl+Shift+G on the group (expect 3 rectangles selected, no message)") },
                function() { backend.undo(); backend.clearSelection(); tc.mouseClick(tool, bx, by, Qt.LeftButton, Qt.NoModifier)
                             log("undo, then a click (expect the group back: 1 selected, wide)") },
                function() { backend.redo(); backend.clearSelection(); tc.mouseClick(tool, bx, by, Qt.LeftButton, Qt.NoModifier)
                             log("redo the ungroup, then a click (expect one loose rectangle: 1 selected, narrow)") },
                // A group inside a group: Ungroup takes one level, Ungroup All Levels all of them.
                function() { backend.clearSelection(); drag(tl * 0.34, th * 0.12, tl * 0.95, th * 0.48); tc.keyClick(Qt.Key_G, C)
                             log("grouped the middle and right rectangles (expect 1 selected, the inner group)") },
                function() { tc.keyClick(Qt.Key_A, C); tc.keyClick(Qt.Key_G, C)
                             log("grouped that with the left rectangle (expect 1 selected, the outer group, wide)") },
                function() { tc.keyClick(Qt.Key_G, CS); log("Ctrl+Shift+G (expect one level: 2 selected, the inner group and the left rectangle)") },
                function() { backend.undo(); backend.clearSelection(); tc.mouseClick(tool, bx, by, Qt.LeftButton, Qt.NoModifier)
                             root.pathCmd("ungroupAll"); log("undo, click, Ungroup All Levels (expect 3 selected, no message)") },
                function() { backend.clearSelection(); tc.mouseClick(tool, bx, by, Qt.LeftButton, Qt.NoModifier)
                             log("click on the middle rectangle (expect it alone: 1 selected, narrow, so no group is left)") },
                function() { backend.undo(); backend.clearSelection(); tc.mouseClick(tool, bx, by, Qt.LeftButton, Qt.NoModifier)
                             log("undo, click (expect the outer group back: 1 selected, wide)") },
                // Everything outside the entered group is drawn faint; a drawing tool leaves the group.
                function() { root.activeTool = 0; drag(tl * 0.40, th * 0.60, tl * 0.60, th * 0.80); backend.setFill("#fb8c00", true); root.activeTool = -1
                             backend.clearSelection(); tc.mouseClick(tool, bx, by, Qt.LeftButton, Qt.NoModifier)
                             log("drew a loose orange rectangle below, clicked the group (expect the group: wide)") },
                function() { tc.mouseDoubleClickSequence(tool, bx, by, Qt.LeftButton, Qt.NoModifier)
                             log("entered the group (look at the picture: the orange rectangle is faint, the group is not)") },
                function() { tc.mouseClick(tool, tl * 0.20, th * 0.30, Qt.LeftButton, Qt.NoModifier); root.activeTool = 0
                             log("picked a member, then chose the Rectangle tool (expect inGroup false: it left the group)") },
                function() { root.activeTool = -1; log("back to Select (expect no dimming in the picture, no chip)") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }
        // The drawing stays where it is on screen when the canvas moves (the tool changing, Tab hiding and
        // showing everything), and the status pill: zoom readout, Fit,
        // and the two snap toggles, clicked for real, without drawing anything underneath.
        function steadyScript() {
            if (!idle()) return
            var tl = canvas.width, th = canvas.height
            function find(item, name) {
                if (item.objectName === name) return item
                for (var i = 0; i < item.children.length; ++i) { var r = find(item.children[i], name); if (r) return r }
                return null
            }
            // Where the selection's top-left corner is in the window, in pixels.
            function wx() { return canvas.x + backend.selX * canvas.scale - canvas.panX / canvas.dpr }
            function wy() { return canvas.y + backend.selY * canvas.scale - canvas.panY / canvas.dpr }
            function log(what) {
                console.log("steadycheck " + what + ": corner=(" + wx().toFixed(2) + "," + wy().toFixed(2) + ")"
                            + " canvasY=" + Math.round(canvas.y) + " hidden=" + root.chromeHidden + " zoom=" + canvas.scale.toFixed(3) + " objects=" + backend.objectCount)
            }
            function drag(x0, y0, x1, y1) {
                tc.mousePress(tool, x0, y0, Qt.LeftButton, Qt.NoModifier)
                for (var i = 1; i <= 10; i++)
                    tc.mouseMove(tool, x0 + (x1 - x0) * i / 10, y0 + (y1 - y0) * i / 10, 0, Qt.LeftButton)
                tc.mouseRelease(tool, x1, y1, Qt.LeftButton, Qt.NoModifier)
            }
            function chip(name) { var c = find(pill, name); tc.mouseClick(c, c.width / 2, c.height / 2, Qt.LeftButton, Qt.NoModifier) }
            var steps = [
                function() { tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                             backend.newDocument(); root.activeTool = 0; log("start, rectangle tool") },
                function() { drag(tl * 0.3, th * 0.3, tl * 0.6, th * 0.6); root.activeTool = -1 },
                function() { log("rectangle drawn and selected (the reference position)") },
                function() { root.activeTool = 7 },
                function() { log("text tool: the bar grows for the text options (expect the same corner)") },
                function() { root.activeTool = -1 },
                function() { log("back to select, the bar shrinks (expect the same corner)") },
                function() { tc.keyClick(Qt.Key_Tab) },
                function() { },
                function() { log("Tab hid everything, the canvas moved to the top (expect the same corner)") },
                function() { tc.keyClick(Qt.Key_Tab) },
                function() { },
                function() { log("Tab showed everything (expect the same corner)") },
                function() { var g = find(pill, "gridChip"), s = find(pill, "snapChip")
                             console.log("steadycheck pill: zoom readout='" + find(pill, "zoomReadout").text + "' (expect " + Math.round(canvas.scale * 100) + "%) grid=" + actGrid.checked + " snap=" + actObjSnap.checked
                                         + " chips lit " + g.active + "/" + s.active) },
                function() { var f = find(pill, "fitChip")
                             console.log("steadycheck before any Fit: fit lit=" + f.active + " (expect false)") },
                function() { chip("fitChip") },
                function() { var f = find(pill, "fitChip")
                             console.log("steadycheck after Fit: fit lit=" + f.active + " zoom=" + canvas.scale.toFixed(3) + " (expect lit)") },
                function() { tc.mouseMove(canvas, tl * 0.5, th * 0.5); canvas.zoomAt(1, canvas.width / 2, canvas.height / 2) },
                function() { console.log("steadycheck after one zoom step: fit lit=" + find(pill, "fitChip").active + " (expect not lit)") },
                function() { var z = find(pill, "zoomReadout"); tc.mouseClick(z, z.width / 2, z.height / 2, Qt.LeftButton, Qt.NoModifier) },
                function() { var m = pill.zoomMenuPopup; var out = []
                             for (var i = 0; i < m.count; i++) out.push(m.itemAt(i).text + (m.itemAt(i).checked ? "*" : ""))
                             console.log("steadycheck zoom menu opened=" + m.opened + " items: " + out.join(" ") + " (the current step is starred)")
                             m.contentItem.grabToImage(function(r) { r.saveToFile("target/menu-zoom.png") })
                             m.parent.grabToImage(function(r) { r.saveToFile("target/menu-zoom-btn.png") }) },

                function() { var m = pill.zoomMenuPopup, it = null
                             for (var i = 0; i < m.count; i++) if (m.itemAt(i).objectName === "zoomPreset-4") it = m.itemAt(i)
                             tc.mouseClick(it, it.width / 2, it.height / 2, Qt.LeftButton, Qt.NoModifier) },
                function() { console.log("steadycheck chose 50%: zoomIndex=" + canvas.zoomIndex + " (expect -4) readout='" + find(pill, "zoomReadout").text + "' menu closed=" + !pill.zoomMenuPopup.opened + " fit lit=" + find(pill, "fitChip").active) },
                function() { chip("fitChip") },
                function() { console.log("steadycheck Fit again: fit lit=" + find(pill, "fitChip").active + " zoom=" + canvas.scale.toFixed(3)) },
                function() { chip("gridChip"); chip("snapChip") },
                function() { var g = find(pill, "gridChip"), s = find(pill, "snapChip")
                             console.log("steadycheck clicked Grid and Snap: grid=" + actGrid.checked + " snap=" + actObjSnap.checked + " chips lit " + g.active + "/" + s.active + " objects=" + backend.objectCount + " (Snap starts on, so expect grid on and snap off, 1 object)") },
                function() { chip("gridChip") },
                function() { console.log("steadycheck clicked Grid again: grid=" + actGrid.checked + " (expect off)") },
                function() { tc.mouseClick(pill, 3, 3, Qt.LeftButton, Qt.NoModifier); chip("fitChip") },
                function() { console.log("steadycheck clicked the pill's own edge, then Fit: objects=" + backend.objectCount + " zoom=" + canvas.scale.toFixed(3) + " readout='" + find(pill, "zoomReadout").text + "' (expect 1 object; the rectangle fits the view)") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("y" + n, null, n < steps.length - 1)
            }
        }
        // The page: a new document is an A4 sheet in millimetres; Document setup picks a preset, an
        // orientation, a unit or a custom size; accepting it is one undo step; the page is drawn
        // white on the pasteboard and fits the window.
        function pageScript() {
            if (!idle()) return
            function n2(v) { return Number(v).toFixed(2) }
            function log(what) {
                console.log("pagecheck " + what + ": page=" + n2(backend.pageW) + "x" + n2(backend.pageH) + " px, unit="
                            + backend.unitLabel(backend.pageUnit) + " canUndo=" + backend.canUndo + " fitLit=" + (Math.abs(canvas.scale - root.fitScale) < 1e-6)
                            + " scale=" + n2(canvas.scale))
            }
            function dlg(what) {
                console.log("pagecheck " + what + ": open=" + docSetup.opened + " preset=" + presetBox.currentText + " orientation=" + orientBox.currentText
                            + " W=" + wField.text + " H=" + hField.text + " unit=" + unitBox.currentText)
            }
            var steps = [
                function() { tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                             backend.newDocument(); root.fitPage(); log("new document (expect A4 = 793.70 x 1122.52 px, mm, fit lit)") },
                function() { docSetup.open() },
                function() { dlg("dialog opened (expect A4, Portrait, 210 x 297 mm)") },
                function() { presetBox.currentIndex = 2; presetBox.activated(2); orientBox.currentIndex = 1; orientBox.activated(1)
                             dlg("A3 then Landscape (expect 420 x 297 mm)") },
                function() { unitBox.currentIndex = 2; unitBox.activated(2); dlg("unit changed to in (expect 16.54 x 11.69, same sheet)") },
                function() { wField.text = "10"; wField.textEdited(); dlg("typed width 10 (expect Custom, Portrait since 10 < 11.69)") },
                function() { docSetup.accept() },
                function() { log("accepted (expect 960.00 x 1122.52 px, in, one undo step)") },
                function() { backend.undo(); log("undo (expect back to 793.70 x 1122.52 mm)") },
                function() { backend.redo(); log("redo (expect 960.00 x 1122.52 in)") },
                function() { backend.setPage(0, 5, 1); log("setPage with a zero side is refused (expect unchanged)") },
                function() { backend.setPage(1000000, 5, 1); log("a huge width is limited to 200 in = 19200 px") },
                function() { backend.newDocument(); root.fitAll(); log("fitAll on an empty document falls back to the page (expect A4, fit lit)") },
                function() { console.log("pagecheck PNG of the page: " + backend.pngSize(96, 0) + " at 96 dpi, " + backend.pngSize(300, 0) + " at 300 dpi (expect 794 x 1123 and 2480 x 3508), all objects on an empty page: " + backend.pngSize(96, 1))
                             console.log("pagecheck exports: png='" + backend.exportPng("target/page-a4.png", 96, false, 0) + "' pdf='" + backend.exportPdf("target/page-a4.pdf", 0) + "'") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }
        // Pages: the pill's page menu with real clicks. A page is added, duplicated, moved and removed,
        // and the objects, the current page, the rulers' zero and undo follow.
        function pagesScript() {
            if (!idle()) return
            function find(item, name) {
                if (item.objectName === name) return item
                for (var i = 0; i < item.children.length; ++i) { var r = find(item.children[i], name); if (r) return r }
                return null
            }
            function menuItem(menu, i) {
                var it = menu.itemAt(i)
                tc.mouseClick(it, it.width / 2, it.height / 2, Qt.LeftButton, Qt.NoModifier)
            }
            function openMenu() { var b = find(pill, "pageButton"); tc.mouseClick(b, b.width / 2, b.height / 2, Qt.LeftButton, Qt.NoModifier) }
            function step() { return backend.pageH + 48 }
            function boxes() { return JSON.parse(backend.selectedBoxes()) }
            function log(what) {
                console.log("pagescheck " + what + ": pages=" + backend.pageCount + " index=" + backend.pageIndex + " pageY=" + backend.pageY.toFixed(1)
                            + " objects=" + backend.objectCount + " sel=" + backend.selectionCount + " rulerOrigin=" + rulerV.origin.toFixed(1)
                            + " label='" + find(pill, "pageButton").children[0].text + "' canUndo=" + backend.canUndo)
            }
            var steps = [
                function() { tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                             backend.newDocument(); root.fitPage(); backend.createShape(0, 100, 100, 300, 200, 0) },
                function() { log("new document, one rectangle (expect 1 page, index 0)") },
                function() { openMenu() },
                function() { var m = pill.pageMenuPopup, out = []
                             for (var i = 0; i < m.count; i++) out.push(m.itemAt(i).text + (m.itemAt(i).enabled ? "" : "(off, opacity " + m.itemAt(i).opacity + ")"))
                             console.log("pagescheck menu opened=" + m.opened + ": " + out.join(" | ") + " (only Add and Duplicate on)") },
                function() { menuItem(pill.pageMenuPopup, 3) },
                function() { log("Add Page (expect 2 pages, current = 1 at y " + step().toFixed(1) + ", ruler zero there)") },
                function() { backend.createShape(0, 100, step() + 100, 220, step() + 200, 0) },
                function() { log("a rectangle on page 2 (expect 2 objects)"); console.log("pagescheck its box " + JSON.stringify(boxes())) },
                function() { openMenu() },
                function() { menuItem(pill.pageMenuPopup, 4) },
                function() { log("Duplicate Page (expect 3 pages, current 2, 3 objects)"); console.log("pagescheck copy box " + JSON.stringify(boxes())) },
                function() { backend.createShape(0, 100, 2 * step() + 300, 160, 2 * step() + 340, 0) },
                function() { log("a small rectangle on the copy (expect 4 objects)"); console.log("pagescheck contents " + backend.pageContents() + " (expect [[200],[120],[120,60 wide]])") },
                function() { backend.clearSelection(); backend.goToPage(0) },
                function() { log("went to page 1 (expect index 0, ruler zero 0)") },
                function() { backend.selectAll() },
                function() { log("everything selected (expect the current page to follow the selection's middle)") },
                function() { backend.clearSelection(); backend.goToPage(2); openMenu() },
                function() { menuItem(pill.pageMenuPopup, 7) },
                function() { log("Move Page Up from 3 (expect index 1: the old page 2 and the copy swapped)"); console.log("pagescheck contents after move " + backend.pageContents() + " (expect [[200],[120,60 wide],[120]])") },
                function() { backend.undo() },
                function() { log("undo (expect the order back: copy last, index follows within range)"); console.log("pagescheck contents after undo " + backend.pageContents() + " (expect [[200],[120],[120,60 wide]])") },
                function() { backend.goToPage(1); openMenu() },
                function() { menuItem(pill.pageMenuPopup, 5) },
                function() { log("Delete Page 2 (expect 2 pages, 3 objects: the page 2 one is gone, index 1)"); console.log("pagescheck contents after delete " + backend.pageContents() + " (expect [[200],[120,60 wide]])") },
                function() { backend.undo() },
                function() { log("undo (expect 3 pages and 4 objects again)"); console.log("pagescheck contents after undo of delete " + backend.pageContents()) },
                function() { var f = "target/pages-test.pdf"; console.log("pagescheck export pdf: '" + backend.exportPdf(f, 0) + "' (expect empty)") },
                function() { root.fitAllPages() },
                function() { log("Fit All Pages (zoom " + canvas.scale.toFixed(3) + ")") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1, null)
            }
        }
        // Tabs: several documents, driven with real clicks on the tab bar. Each keeps its own contents,
        // undo history, selection and view; opening what is open shows it; closing asks about unsaved work.
        function tabsScript() {
            if (!idle()) return
            function find(item, name) {
                if (item.objectName === name) return item
                for (var i = 0; i < item.children.length; ++i) { var r = find(item.children[i], name); if (r) return r }
                return null
            }
            function click(item) { var c = item.mapToItem(root.contentItem, item.width / 2, item.height / 2); tc.mouseClick(root.contentItem, c.x, c.y, Qt.LeftButton, Qt.NoModifier) }
            function middle(item) { var c = item.mapToItem(root.contentItem, item.width / 2, item.height / 2); tc.mouseClick(root.contentItem, c.x, c.y, Qt.MiddleButton, Qt.NoModifier) }
            function names() { return root.tabList.map(function(t) { return t.name + (t.modified ? "*" : "") }).join(" | ") }
            function dot(i) { var d = find(tabbar, "tabDot" + i); return d && d.visible ? "dot" : "no dot" }
            // What the bar's "+" does (the bar is not there while there is one document).
            function newTab() { backend.newDocument(); root.fitPage(); tool.forceActiveFocus() }
            function log(what) {
                console.log("tabscheck " + what + ": tabs=" + root.tabList.length + " [" + names() + "] index=" + backend.tabIndex
                            + " objects=" + backend.objectCount + " sel=" + backend.selectionCount + " modified=" + backend.modified
                            + " canUndo=" + backend.canUndo + " zoom=" + canvas.zoomIndex + " file='" + backend.filePath + "'")
            }
            var zoomA = 0, zoomB = 0
            var steps = [
                function() { tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                             backend.newDocument(); root.fitPage(); backend.createShape(0, 100, 100, 300, 200, 0)
                             canvas.zoomAt(2, canvas.width / 2, canvas.height / 2); zoomA = canvas.zoomIndex },
                function() { log("one document with a rectangle, zoomed in (expect 1 tab, modified, " + dot(0) + " shown)") },
                function() { console.log("tabscheck layout: tab bar y=" + tabbar.y + " height=" + tabbar.height
                                         + " canvas y=" + canvas.y + " (expect tab bar y 0, canvas y = " + tabbar.height + ")") },
                function() { newTab() },
                function() { log("clicked + (expect 2 tabs, index 1, empty, tab 1 has " + dot(0) + ")") },
                function() { backend.createShape(1, 100, 100, 200, 180, 0); backend.createShape(1, 250, 100, 350, 180, 0)
                             canvas.zoomAt(-3, canvas.width / 2, canvas.height / 2); zoomB = canvas.zoomIndex },
                function() { log("two ellipses in the second, zoomed out (expect 2 objects, zoom " + zoomB + " differing from " + zoomA + ")") },
                function() { click(find(tabbar, "tab0")) },
                function() { log("clicked tab 1 (expect its 1 object back, zoom " + zoomA + ", selection 1: the new shape stayed selected)") },
                function() { backend.undo() },
                function() { log("undo in the first (expect 0 objects) - the second must keep its 2") },
                function() { click(find(tabbar, "tab1")) },
                function() { log("clicked tab 2 (expect 2 objects, zoom " + zoomB + ", own undo)") },
                function() { backend.undo() },
                function() { log("undo in the second (expect 1 object)") },
                function() { click(find(tabbar, "tab0")) },
                function() { log("back on the first (expect 0 objects, redo available, zoom " + zoomA + ")"); backend.redo() },
                function() { log("redo (expect 1 object)") },
                function() { tool.forceActiveFocus(); tc.keyClick(Qt.Key_Tab, Qt.ControlModifier) },
                function() { log("Ctrl+Tab (expect index 1)") },
                function() { tc.keyClick(Qt.Key_Tab, Qt.ControlModifier | Qt.ShiftModifier) },
                function() { log("Ctrl+Shift+Tab (expect index 0)") },
                function() { tc.keyClick(Qt.Key_PageDown, Qt.ControlModifier) },
                function() { log("Ctrl+PgDown (expect index 1)") },
                function() { tc.keyClick(Qt.Key_T, Qt.ControlModifier) },
                function() { log("Ctrl+T (expect 3 tabs, index 2, empty)") },
                function() { root.closeTabAt(2) },
                function() { log("closed it again (expect 2 tabs, index 1)") },
                function() { console.log("tabscheck save: '" + backend.saveFile("target/tabs-b.oxm") + "'") },
                function() { log("saved the second as tabs-b.oxm (expect name tabs-b.oxm, no *, " + dot(1) + ")") },
                function() { newTab() },
                function() { log("clicked + (expect 3 tabs, index 2, empty and untouched)") },
                function() { console.log("tabscheck open the file already open: '" + backend.openFile("target/tabs-b.oxm") + "'") },
                function() { log("opened tabs-b.oxm again (expect still 3 tabs, shown tab 2, index 1)") },
                function() { middle(find(tabbar, "tab1")) },
                function() { log("middle click on tab 2 (expect 2 tabs: it was saved, so no question; the empty one is shown)") },
                function() { console.log("tabscheck open into the untouched tab: '" + backend.openFile("target/tabs-b.oxm") + "'") },
                function() { log("opened tabs-b.oxm (expect still 2 tabs: it replaced the empty one; 2 objects, index 1)") },
                function() { click(find(tabbar, "tabClose0")) },
                function() { console.log("tabscheck first tab closed with a change: dialog opened=" + discardDialog.opened + " index=" + backend.tabIndex + " (expect true, shown and asked, index 0)") },
                function() { var b = discardDialog.standardButton(Dialog.Cancel); click(b) },
                function() { log("Cancel (expect 2 tabs still, dialog closed=" + !discardDialog.opened + ")") },
                function() { click(find(tabbar, "tabClose0")) },
                function() { var b = discardDialog.standardButton(Dialog.Discard); click(b) },
                function() { log("Discard (expect 1 tab: tabs-b.oxm)") },
                function() { click(find(tabbar, "tabClose0")) },
                function() { log("closed the last tab (expect 1 tab, empty, Untitled)") },
                function() { backend.createShape(0, 100, 100, 200, 160, 0); newTab() },
                function() { backend.createShape(1, 100, 100, 200, 160, 0); ui.autosave = false; root.close() },
                function() { console.log("tabscheck window close with two unsaved documents: dialog opened=" + discardDialog.opened + " index=" + backend.tabIndex + " (expect true, the first one shown: with snapshots switched off, leaving asks)")
                             var b = discardDialog.standardButton(Dialog.Discard); click(b) },
                function() { console.log("tabscheck after discarding the first: dialog opened=" + discardDialog.opened + " tabs=" + root.tabList.length + " (expect true again for the second, 1 tab left)")
                             var b = discardDialog.standardButton(Dialog.Cancel); click(b) },
                function() { log("Cancel on the second (expect the window still open, 1 tab, modified)"); root.chromeHidden = true },
                function() { },
                function() { console.log("tabscheck chrome hidden: tab bar visible=" + tabbar.visible + " canvas y=" + canvas.y + " (expect false, 0)"); root.chromeHidden = false },
                function() { },
                function() { console.log("tabscheck chrome back: tab bar visible=" + tabbar.visible + " y=" + tabbar.y + " canvas y=" + canvas.y + " (expect true, 0, " + tabbar.height + ")"); ui.autosave = true; root.closeConfirmed = true },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1, tabbar.visible ? tabbar : null)
            }
        }
        // Leaving keeps the open documents and the next start brings them back, in two runs that share the
        // recovery folder: "save" opens three tabs (a saved file, an unsaved drawing, a saved file with
        // changes) and closes the window; "restore" starts afterwards and looks at what came back.
        function sessionScript(mode) {
            function newTab() { backend.newDocument(); root.fitPage(); tool.forceActiveFocus() }   // what the bar's "+" does
            if (!idle()) return
            function find(item, name) {
                if (item.objectName === name) return item
                for (var i = 0; i < item.children.length; ++i) { var r = find(item.children[i], name); if (r) return r }
                return null
            }
            function click(item) { var c = item.mapToItem(root.contentItem, item.width / 2, item.height / 2); tc.mouseClick(root.contentItem, c.x, c.y, Qt.LeftButton, Qt.NoModifier) }
            function names() { return root.tabList.map(function(t) { return t.name + (t.modified ? "*" : "") }).join(" | ") }
            function log(what) {
                console.log("sessioncheck " + what + ": tabs=" + root.tabList.length + " [" + names() + "] index=" + backend.tabIndex
                            + " objects=" + backend.objectCount + " modified=" + backend.modified + " canUndo=" + backend.canUndo
                            + " file='" + backend.filePath + "'")
            }
            var steps = []
            if (mode === "restore") {
                steps = [
                    function() { tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                                 backend.newDocument(); log("fresh start, before restoring") },
                    function() { var n = backend.restoreSession(); root.fitRestoredTabs()
                                 console.log("sessioncheck restoreSession opened " + n + " (expect 3)"); log("restored (expect 3 tabs in order, the second shown with its 2 objects, modified)") },
                    function() { console.log("sessioncheck crash entries left=" + backend.recoveryEntries() + " (expect [])"); backend.switchTab(0) },
                    function() { log("first tab (expect session-a.oxm, 1 object, not modified)"); backend.switchTab(2) },
                    function() { log("third tab (expect session-c.oxm*, 2 objects, modified: the change was kept)"); backend.undo() },
                    function() { log("undo there (expect 1 object: back to what was saved, which was not kept as history, so undo does nothing: canUndo false)") },
                    function() { console.log("sessioncheck second start finds nothing: " + backend.restoreSession() + " (expect 0)") },
                ]
            } else {
                steps = [
                    function() { tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                                 backend.newDocument(); backend.createShape(0, 100, 100, 300, 200, 0)
                                 console.log("sessioncheck save A: '" + backend.saveFile("target/session-a.oxm") + "'") },
                    function() { newTab() },
                    function() { backend.createShape(1, 100, 100, 200, 180, 0); backend.createShape(1, 250, 100, 350, 180, 0) },
                    function() { newTab() },
                    function() { backend.createShape(0, 100, 100, 160, 140, 0); console.log("sessioncheck save C: '" + backend.saveFile("target/session-c.oxm") + "'") },
                    function() { backend.createShape(1, 300, 300, 360, 340, 0) },
                    function() { backend.switchTab(1) },
                    function() { log("before leaving (expect 3 tabs: session-a.oxm, Untitled*, session-c.oxm*; the second shown)"); ui.autosave = true },
                    function() { console.log("sessioncheck closing the window: nothing may be asked"); root.close() },
                ]
            }
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (mode === "restore" && n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1 || mode === "save", tabbar.visible ? tabbar : null)
            }
        }
        // Scrolling: the wheel moves the view up and down, Shift left and right, Ctrl zooms; and the view
        // cannot go far past the pages and the drawing. Real wheel events on the canvas.
        function scrollScript() {
            if (!idle()) return
            var P = function() { return "pan=(" + (canvas.panX / canvas.dpr).toFixed(0) + "," + (canvas.panY / canvas.dpr).toFixed(0) + ") zoom=" + canvas.zoomIndex }
            function wheel(dx, dy, mods) { tc.mouseWheel(canvas, canvas.width / 2, canvas.height / 2, dx, dy, Qt.NoButton, mods === undefined ? Qt.NoModifier : mods) }
            // The page's edges on screen (logical px).
            function edges() {
                var s = canvas.scale, d = canvas.dpr
                return { l: -canvas.panX / d, r: backend.pageW * s - canvas.panX / d,
                         t: backend.pageY * s - canvas.panY / d, b: (backend.pageY + backend.pageH) * s - canvas.panY / d }
            }
            var steps = [
                function() { tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                             backend.newDocument(); root.fitPage(); root.actualSize() },
                function() { gcheck = { x: canvas.panX / canvas.dpr, y: canvas.panY / canvas.dpr }
                             console.log("scrollcheck start at 100%: " + P() + " item " + canvas.width.toFixed(0) + "x" + canvas.height.toFixed(0) + " page " + backend.pageW.toFixed(0) + "x" + backend.pageH.toFixed(0)) },
                function() { wheel(0, -120) },
                function() { console.log("scrollcheck one notch down: " + P() + " (expect y + 60, x unchanged: " + (gcheck.x).toFixed(0) + "," + (gcheck.y + 60).toFixed(0) + ")") },
                function() { wheel(0, 360) },
                function() { console.log("scrollcheck three notches up: " + P() + " (expect y - 180 from there: " + (gcheck.y - 120).toFixed(0) + ")") },
                function() { wheel(0, -120, Qt.ShiftModifier) },
                function() { console.log("scrollcheck Shift + one notch down: " + P() + " (page narrower than the window, so it stays centred: expect x unchanged " + gcheck.x.toFixed(0) + ", y unchanged " + (gcheck.y - 120).toFixed(0) + ")") },
                function() { wheel(-120, 0) },
                function() { console.log("scrollcheck sideways wheel: " + P() + " (also centred: expect x unchanged " + gcheck.x.toFixed(0) + ")") },
                function() { wheel(0, 120, Qt.ControlModifier) },
                function() { console.log("scrollcheck Ctrl + one notch up: " + P() + " (expect zoom +1, no panning beyond keeping the pointer fixed)") },
                function() { root.actualSize(); wheel(0, -120 * 400) },
                function() { var e = edges(); console.log("scrollcheck scrolled far down: page bottom at y=" + e.b.toFixed(1) + " of " + canvas.height.toFixed(0) + " (expect " + (canvas.height - 120).toFixed(1) + ": 120 px margin)") },
                function() { wheel(0, 120 * 800) },
                function() { var e = edges(); console.log("scrollcheck scrolled far up: page top at y=" + e.t.toFixed(1) + " (expect 120.0)") },
                function() { wheel(0, -120 * 5, Qt.ShiftModifier); wheel(120 * 400, 0) },
                function() { var e = edges(); console.log("scrollcheck scrolled far left: page left at x=" + e.l.toFixed(1) + " (expect " + ((canvas.width - backend.pageW * canvas.scale) / 2).toFixed(1) + ": the page is narrower than the window, so it stays centred)") },
                function() { root.fitPage(); wheel(0, -120 * 50); wheel(-120 * 50, 0) },
                function() { var e = edges(); console.log("scrollcheck whole page in view, scrolled: left gap " + e.l.toFixed(1) + " right gap " + (canvas.width - e.r).toFixed(1) + " top gap " + e.t.toFixed(1) + " bottom gap " + (canvas.height - e.b).toFixed(1) + " (expect equal left and right: centred sideways; the bottom gap is the 120 px margin because it was scrolled down)") },
                function() { backend.createShape(0, 3000, 200, 3200, 300, 0); root.actualSize() },
                function() { gcheck = { x: canvas.panX / canvas.dpr, y: canvas.panY / canvas.dpr }; wheel(-120, 0) },
                function() { console.log("scrollcheck with room to move sideways, one sideways notch: pan " + P() + " from x=" + gcheck.x.toFixed(0) + " (expect x + 60)"); wheel(0, -120, Qt.ShiftModifier) },
                function() { console.log("scrollcheck Shift + one notch down: " + P() + " (expect x + 60 again: " + (gcheck.x + 120).toFixed(0) + ")"); wheel(-120 * 2000, 0) },
                function() { var s = canvas.scale, d = canvas.dpr; var r = 3200 * s - canvas.panX / d
                             console.log("scrollcheck shape far to the right of the page: its right edge at x=" + r.toFixed(1) + " of " + canvas.width.toFixed(0) + " (expect " + (canvas.width - 120).toFixed(1) + ": the drawing counts, not only the page)") },
                function() { backend.undo(); root.actualSize() },
                function() { wheel(-120 * 2000, 0) },
                function() { var e = edges(); console.log("scrollcheck after undoing it: page right at x=" + e.r.toFixed(1) + " (expect " + ((canvas.width + backend.pageW * canvas.scale) / 2).toFixed(1) + ": the limit shrank back and the page is centred again)") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1, null)
            }
        }
        // Formatting inside one text, with the real keyboard and the backend's text style command (what the
        // options bar's buttons send).
        function richScript() {
            if (!idle()) return
            function find(item, name) {
                if (item.objectName === name) return item
                for (var i = 0; i < item.children.length; ++i) { var r = find(item.children[i], name); if (r) return r }
                return null
            }
            // What each of the bar's toggle buttons sends, from the style as it is now.
            function press(name) {
                var t = ts()
                var j = ({ textBold: { weight: t.weight >= 700 ? 400 : 700 }, textItalic: { italic: !t.italic },
                           textUnderline: { underline: !t.underline }, textStrike: { strike: !t.strike },
                           textSuper: { baseline: t.baseline === "super" ? "normal" : "super" },
                           textSub: { baseline: t.baseline === "sub" ? "normal" : "sub" } })[name]
                backend.textSetStyle(JSON.stringify(j))
                if (backend.textEditing) tool.forceActiveFocus()
            }
            function typeInto(name, text) {
                var j = {}; j[name === "textSize" ? "size" : name] = Number(text)
                backend.textSetStyle(JSON.stringify(j))
                if (backend.textEditing) tool.forceActiveFocus()
            }
            function type(t) { for (var c = 0; c < t.length; c++) tc.keyClick(t.charAt(c)) }
            function click(item) { var c = item.mapToItem(root.contentItem, item.width / 2, item.height / 2); tc.mouseClick(root.contentItem, c.x, c.y, Qt.LeftButton, Qt.NoModifier) }
            function ts() { return backend.textStyle === "" ? {} : JSON.parse(backend.textStyle) }
            function log(what) {
                var t = ts()
                console.log("richcheck " + what + ": selected=" + JSON.stringify(backend.textSelectedText()) + " weight=" + t.weight + " italic=" + t.italic
                            + " color=" + JSON.stringify(t.color) + " baseline=" + t.baseline + " styleFill=" + backend.styleFill
                            + " underline=" + t.underline + " strike=" + t.strike + " size=" + t.size + " editing=" + backend.textEditing
                            + " canUndo=" + backend.canUndo)
            }
            var S = Qt.ShiftModifier, C = Qt.ControlModifier
            var steps = [
                function() { tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                             backend.newDocument(); root.activeTool = 7 },
                function() { tc.mouseClick(tool, tool.width * 0.15, tool.height * 0.3, Qt.LeftButton, Qt.NoModifier); type("Hello world") },
                function() { log("typed Hello world (expect plain)") },
                function() { tc.keyClick(Qt.Key_Home); for (var i = 0; i < 5; i++) tc.keyClick(Qt.Key_Right, S) },
                function() { log("selected Hello") },
                function() { press("textBold") },
                function() { log("Bold button on the selection (expect weight 700, boldChecked)") },
                function() { tc.keyClick(Qt.Key_I, C) },
                function() { log("Ctrl+I on the selection (expect italic true)") },
                function() { press("textUnderline") },
                function() { log("Underline button (expect underline true)") },
                function() { tc.keyClick(Qt.Key_End) },
                function() { log("caret at the end, after plain d (expect weight 400, no italic, no underline)") },
                function() { tc.keyClick(Qt.Key_Left); tc.keyClick(Qt.Key_Left); for (var i = 0; i < 3; i++) tc.keyClick(Qt.Key_Left, S) },
                function() { log("selected the rld before 'd' (expect plain)") },
                function() { typeInto("textSize", "50") },
                function() { log("size 50 on 'rld' (expect size 50 and still editing)") },
                function() { tc.keyClick(Qt.Key_End); tc.keyClick(Qt.Key_B, C) },
                function() { log("Ctrl+B at the end with nothing selected (expect weight 700 shown, nothing typed yet)") },
                function() { type("!!") },
                function() { log("typed !! (expect weight 700 carried)") },
                function() { tc.keyClick(Qt.Key_Z, C) },
                function() { log("Ctrl+Z (expect the !! typing run undone)") },
                function() { tc.keyClick(Qt.Key_Left, C) },
                function() { log("word left") },
                function() { tc.keyClick(Qt.Key_Home); for (var i = 0; i < 5; i++) tc.keyClick(Qt.Key_Right, S) },
                function() { backend.setFill("#e7e723", true) },
                function() { log("a colour on 'Hello' (expect color #e7e723, still editing, styleFill unchanged)") },
                function() { tc.keyClick(Qt.Key_Period, C) },
                function() { log("Ctrl+. on the selection (expect baseline super)") },
                function() { tc.keyClick(Qt.Key_Period, C) },
                function() { log("Ctrl+. again (expect normal)") },
                function() { press("textSuper") },
                function() { log("x2 button (expect super)") },
                function() { tc.keyClick(Qt.Key_Comma, C) },
                function() { log("Ctrl+, (expect sub)") },
                function() { tc.keyClick(Qt.Key_End); tc.keyClick(Qt.Key_Period, C) },
                function() { log("Ctrl+. at a caret after plain text (expect super shown, nothing typed yet)"); type("2") },
                function() { log("typed 2 (expect super carried)") },
                function() { tc.keyClick(Qt.Key_A, C) },
                function() { backend.setFill("#2979ff", true) },
                function() { log("everything selected then a colour (expect the letters' own colour gone: color empty, styleFill #2979ff)") },
                function() { tc.keyClick(Qt.Key_Escape) },
                function() { console.log("richcheck left the text: editing=" + backend.textEditing + " selected=" + backend.selectionCount) },
                function() { press("textStrike") },
                function() { log("Strikethrough on the whole selected text (expect strike true, the stretches' own settings kept)") },
                function() { console.log("richcheck default for new text: " + JSON.stringify(backend.textStyle)) },
                function() { console.log("richcheck svg: " + backend.exportSvg("target/rich.svg", 0) + "|") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }
        // Align and distribute, from the commands the menu entries run, then from a key bound in
        // Preferences. The boxes come from backend.selectedBoxes().
        function alignScript() {
            if (!idle()) return
            function find(item, name) {
                if (item.objectName === name) return item
                for (var i = 0; i < item.children.length; ++i) { var r = find(item.children[i], name); if (r) return r }
                return null
            }
            function click(item) { var c = item.mapToItem(root.contentItem, item.width / 2, item.height / 2); tc.mouseClick(root.contentItem, c.x, c.y, Qt.LeftButton, Qt.NoModifier) }
            function boxes() { return JSON.parse(backend.selectedBoxes()) }
            function same(list, f) { var v = list.map(f); return v.every(function(x) { return Math.abs(x - v[0]) < 1e-6 }) }
            // What the menu's entries do: Align and Distribute with the document's alignment target.
            function act(name) {
                var m = /^(align|distribute)(\d)$/.exec(name)
                if (m) { if (m[1] === "align") root.alignCmd(+m[2]); else root.distributeCmd(+m[2]) }
                else if (name === "alignToPage") ui.alignToPage = true
                else if (name === "alignToSelection") ui.alignToPage = false
            }
            function show(what) {
                var b = boxes()
                console.log("aligncheck " + what + ": " + b.map(function(r) { return "[" + r.map(function(v) { return Math.round(v * 100) / 100 }).join(",") + "]" }).join(" ")
                            + " toPage=" + ui.alignToPage + " canUndo=" + backend.canUndo)
            }
            var steps = [
                function() {
                    tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                    backend.newDocument()
                    backend.createShape(0, 100, 100, 160, 140, 0); backend.createShape(1, 260, 220, 360, 300, 0)
                    backend.createShape(0, 480, 60, 520, 200, 0); backend.createShape(0, 600, 320, 700, 380, 0)
                    backend.selectAll()
                },
                function() { show("four shapes selected") },
                function() { console.log("aligncheck align and distribute enabled=" + root.canArrange) },
                function() { act("align0") },
                function() { show("Left"); var b = boxes(); console.log("aligncheck all x0 equal=" + same(b, function(r) { return r[0] })) },
                function() { backend.undo() },
                function() { show("undo (expect the original places)"); act("distribute2") },
                function() {
                    show("Space between, across")
                    var b = boxes().sort(function(p, q) { return p[0] - q[0] })
                    var gaps = [b[1][0] - b[0][2], b[2][0] - b[1][2], b[3][0] - b[2][2]]
                    console.log("aligncheck gaps=" + gaps.map(function(g) { return Math.round(g * 1000) / 1000 }).join(",") + " equal=" + (Math.abs(gaps[0] - gaps[1]) < 1e-6 && Math.abs(gaps[1] - gaps[2]) < 1e-6)
                                + " first x0=" + b[0][0] + " last x1=" + b[3][2])
                },
                function() { backend.undo(); act("distribute1") },
                function() {
                    show("Centres, down")
                    var b = boxes().sort(function(p, q) { return (p[1] + p[3]) - (q[1] + q[3]) })
                    var c = b.map(function(r) { return (r[1] + r[3]) / 2 })
                    console.log("aligncheck centre gaps=" + [c[1] - c[0], c[2] - c[1], c[3] - c[2]].map(function(g) { return Math.round(g * 1000) / 1000 }).join(","))
                },
                function() { backend.undo(); act("alignToPage") },
                function() { console.log("aligncheck Page chosen: ui.alignToPage=" + ui.alignToPage); act("align1") },
                function() { show("Centre on the page"); console.log("aligncheck page centre x=" + (backend.pageW / 2) + " all centred=" + same(boxes(), function(r) { return (r[0] + r[2]) / 2 })) },
                function() { act("alignToSelection"); backend.undo() },
                function() { console.log("aligncheck Selection chosen: ui.alignToPage=" + ui.alignToPage + " undo restores:"); show("after undo"); act("align5") },
                function() { show("Bottom"); var b = boxes(); console.log("aligncheck all y1 equal=" + same(b, function(r) { return r[3] }) + " = the lowest original y1 380: " + (Math.abs(b[0][3] - 380) < 1e-6)) },
                function() { backend.undo(); backend.clearSelection() },
                function() { actPrefs.trigger() },
                function() { console.log("aligncheck nothing selected: align and distribute enabled=" + root.canArrange)
                             console.log("aligncheck keymap: left='" + keys.seq("align.left") + "' (expect none by default) rows") },
                function() { prefsDialog.close(); keys.assign("align.left", "Ctrl+Alt+L"); keys.assign("distribute.gapsh", "Ctrl+Alt+G"); backend.selectAll() },
                function() { tool.forceActiveFocus(); tc.keyClick(Qt.Key_L, Qt.ControlModifier | Qt.AltModifier) },
                function() { show("Ctrl+Alt+L (Align Left, selection)"); var b = boxes(); console.log("aligncheck all x0 equal=" + same(b, function(r) { return r[0] })); backend.undo() },
                function() { tool.forceActiveFocus(); tc.keyClick(Qt.Key_G, Qt.ControlModifier | Qt.AltModifier) },
                function() { show("Ctrl+Alt+G (space between, across)"); backend.undo() },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }
        // Placing pictures: a small PNG lands at its pixel size in the middle of the view, a big one is
        // shrunk to the page, one dropped at a point is centred there, bad data is refused with a message,
        // and every placement is one undo step.
        function placeimageScript() {
            if (!idle()) return
            var small = "iVBORw0KGgoAAAANSUhEUgAAADwAAAAoCAYAAACiu5n/AAAAS0lEQVR4nO3PQQ0AIBDAMOTgXw9eQAbJro/913X2vpNavweAgYGBgYGB5wRcD7gecD3gesD1gOsB1wOuB1wPuB5wPeB6wPWA6wHXe71HVE3H7DsRAAAAAElFTkSuQmCC"
            var big = "iVBORw0KGgoAAAANSUhEUgAAB9AAAAXcCAYAAAB6ZRUrAADwBklEQVR4AezcQRHAIBAEQeTgXw9eYNBx/YiAUD35bJG197keZ8AAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwMN3Amn4A3t9HgAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGDgGzCgu4HvDwQMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMZMKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxkwoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGTCgC0EIDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMBjz44JAAAAAIL1b02QdZgLAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADGzDQhSAEBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggIENGOhCEAIDDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAwAYMdCEIgQEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGBgAwa6EITAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMLABA10IQmCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYY2ICBLgQhMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwxswEAXghAYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBjZgoAtBCAwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMFB7dkwAAAAAEKx/a4Ksw1wYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2YKALQQgMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAxsw0IUgBAYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYICBDRjoQhACAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwMAGDHQhCIEBBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhgYAMGuhCEwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDCwAQNdCEJggAEGGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGNiAgS4EITDAAAMMMMAAAwwwwAADDDDAAAMMMMAAAwwwwAADDDDAAAMMbMBAF4IQGGCAAQYYYIABBhhggAEGGGCAAQYYYIABBhhggAEGGGCAAQY2EOlssy653m3sAAAAAElFTkSuQmCC"
            function box() { return backend.selectionCount > 0 ? backend.selW.toFixed(1) + "x" + backend.selH.toFixed(1) + " at " + backend.selX.toFixed(1) + "," + backend.selY.toFixed(1) : "-" }
            function log(what, r) { console.log("imagecheck " + what + ": result='" + r + "' objects=" + backend.objectCount + " selected=" + backend.selectionCount + " box=" + box()) }
            var steps = [
                function() { backend.newDocument(); root.fitPage(); log("empty", "") },
                function() { log("small png, view centre", backend.placeImageData(small, "red.png", false, 0, 0)) },
                function() { log("big png (2000x1500), shrunk to the page", backend.placeImageData(big, "big.png", false, 0, 0)) },
                function() { log("small png at 100,100", backend.placeImageData(small, "red.png", true, 100, 100)) },
                function() { log("not a picture", backend.placeImageData("aGVsbG8gd29ybGQ=", "x.png", false, 0, 0)) },
                function() { log("broken base64", backend.placeImageData("!!!", "x.png", false, 0, 0)) },
                function() { log("missing file", backend.placeImage("/nonexistent/none.png")) },
                function() { backend.undo(); log("undo 1", "") },
                function() { backend.undo(); log("undo 2", "") },
                function() { backend.undo(); log("undo 3", "") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }

        // The W x H link also governs scale-handle drags on the canvas: linked keeps proportions (Alt then
        // lets them change), unlinked is free (Alt keeps them); Shift scales about the centre. QtTest cannot
        // hold a modifier through the moves of a drag, so the modifier cases are not exercised here.
        function linkdragScript() {
            if (!idle()) return
            function wx2s(x) { return x * canvas.scale - canvas.panX / canvas.dpr }
            function wy2s(y) { return y * canvas.scale - canvas.panY / canvas.dpr }
            function drag(x0, y0, x1, y1, mods) {
                var m = mods === undefined ? Qt.NoModifier : mods
                tc.mousePress(tool, wx2s(x0), wy2s(y0), Qt.LeftButton, m)
                for (var i = 1; i <= 8; i++)
                    tc.mouseMove(tool, wx2s(x0 + (x1 - x0) * i / 8), wy2s(y0 + (y1 - y0) * i / 8), 0, Qt.LeftButton)
                tc.mouseRelease(tool, wx2s(x1), wy2s(y1), Qt.LeftButton, m)
            }
            function show(what) {
                console.log("linkdragcheck " + what + ": " + backend.selW.toFixed(1) + " x " + backend.selH.toFixed(1)
                            + " ratio=" + (backend.selW / backend.selH).toFixed(3) + " linked=" + ui.keepProportions)
            }
            var steps = [
                function() {
                    tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                    backend.newDocument()
                    backend.createShape(0, 100, 100, 300, 200, 0)
                    root.fitPage()
                    root.activeTool = -1
                    ui.keepProportions = true
                    show("start (200 x 100, ratio 2)")
                },
                function() { drag(300, 200, 400, 220) },
                function() { show("linked, corner dragged to 400,220 (expect ratio 2.000)"); backend.undo() },
                function() { drag(300, 150, 400, 150) },
                function() { show("linked, right edge dragged to 400 (expect ratio 2.000)"); backend.undo() },
                function() { ui.keepProportions = false },
                function() { drag(300, 200, 400, 220) },
                function() { show("unlinked, corner (expect free: 300 x 120)"); backend.undo() },
                function() { ui.keepProportions = true },
                function() { show("end") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }

        // The pen's curve mode with real mouse events: the Curves chip in the options bar, clicks that
        // make a smooth path instead of a polygon, a drag that still pulls out handles, closing, undo.
        function pencurvesScript() {
            if (!idle()) return
            function wx2s(x) { return x * canvas.scale - canvas.panX / canvas.dpr }
            function wy2s(y) { return y * canvas.scale - canvas.panY / canvas.dpr }
            function find(item, name) {
                if (item.objectName === name) return item
                for (var i = 0; i < item.children.length; ++i) { var r = find(item.children[i], name); if (r) return r }
                return null
            }
            function click(x, y) { tc.mouseClick(tool, wx2s(x), wy2s(y), Qt.LeftButton, Qt.NoModifier) }
            // Which anchors of the path being drawn have handles, as 1 and 0.
            function handles() {
                return JSON.parse(backend.penAnchors).map(function(a) { return (Math.abs(a[2] - a[0]) + Math.abs(a[3] - a[1]) + Math.abs(a[4] - a[0]) + Math.abs(a[5] - a[1])) > 1e-9 ? 1 : 0 }).join("")
            }
            function kinds() { return (backend.penSvg.match(/[MLCZ]/g) || []).join("") }
            function show(what) {
                console.log("pencurvescheck " + what + ": curves=" + backend.penCurves
                            + " path=" + kinds() + " objects=" + backend.objectCount + " selected=" + backend.selectionCount)
            }
            var steps = [
                function() {
                    tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                    backend.newDocument()
                    root.fitPage()
                    root.activeTool = -1
                    show("select tool (expect no Curves chip shown)")
                },
                function() { root.activeTool = 5 },
                function() { show("pen tool (expect the chip shown, curves off)") },
                function() { click(100, 100); click(200, 250); click(300, 100) },
                function() { show("three clicks, curves off (expect straight lines: MLL)") },
                function() { backend.penCancel() },
                function() { backend.penCurves = !backend.penCurves },
                function() { show("clicked the Curves chip (expect curves on, chip lit)") },
                function() { click(100, 100); click(200, 250); click(300, 100) },
                function() { show("three clicks, curves on (expect curves: MCC)") },
                function() { tc.mouseMove(tool, wx2s(400), wy2s(250), 0, Qt.NoButton) },
                function() { show("hovering with a rubber band (expect MCCC: the band curves too)") },
                function() { click(400, 250) },
                function() { show("a fourth click (expect MCCC)") },
                function() { tc.mouseClick(tool, wx2s(100), wy2s(100), Qt.LeftButton, Qt.NoModifier) },
                function() { show("clicked the first anchor to close (expect one object, selected, nothing half drawn)") },
                function() { backend.undo() },
                function() { show("undo (expect no objects)") },
                function() {
                    // A drag in curve mode still pulls out handles by hand.
                    tc.mousePress(tool, wx2s(100), wy2s(400), Qt.LeftButton, Qt.NoModifier)
                    for (var i = 1; i <= 6; i++) tc.mouseMove(tool, wx2s(100), wy2s(400 - 10 * i), 0, Qt.LeftButton)
                    tc.mouseRelease(tool, wx2s(100), wy2s(340), Qt.LeftButton, Qt.NoModifier)
                    click(300, 400)
                },
                function() { show("a dragged first anchor then a click (expect MC)"); console.log("pencurvescheck anchors=" + backend.penAnchors) },
                function() { backend.penCancel() },
                // Alt flips the mode for one point. Curves is on now: a corner among smooth points.
                function() { click(100, 100); tc.mouseClick(tool, wx2s(200), wy2s(250), Qt.LeftButton, Qt.AltModifier); click(300, 100) },
                function() { show("curves on: click, Alt-click, click (expect handles on 0 and 2, none on 1: " + handles() + ")"); backend.penCancel() },
                function() { backend.penCurves = !backend.penCurves },
                function() { click(100, 100); tc.mouseClick(tool, wx2s(200), wy2s(250), Qt.LeftButton, Qt.AltModifier); click(300, 100) },
                function() { show("curves off: click, Alt-click, click (expect a handle on 1 only: " + handles() + ")"); backend.penCancel() },
                function() { root.activeTool = -1 },
                function() { show("end (expect the chip gone again)") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }

        // Fill and transparency while a text is open for typing.
        // Labels: double-click a rectangle and type, Enter on a selected shape, click on the label
        // picks the shape, deleting the shape leaves the text, undo ties it back.
        // The colour wheel's Label target: a shape with a label, the wheel opened on it, Shift through to the
        // label, a colour kept, and undo.
        function labelColourScript() {
            if (!idle()) return
            var tl = canvas.width, th = canvas.height
            var cx = tl * 0.45, cy = th * 0.45
            function show(what) {
                console.log("labelcolourcheck " + what + ": hasLabel=" + backend.hasLabel + " labelColour=" + backend.labelColour
                            + " target=" + radial.target + " open=" + radial.open + " sel=" + backend.selectionCount
                            + " objects=" + backend.objectCount + " canUndo=" + backend.canUndo)
            }
            var steps = [
                function() {
                    tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                    backend.newDocument(); root.activeTool = -1
                    root.fitPage()
                    backend.createShape(0, canvas.worldX(tl * 0.3), canvas.worldY(th * 0.3), canvas.worldX(tl * 0.6), canvas.worldY(th * 0.6), 0)
                    backend.clearSelection()
                },
                function() { show("a rectangle, nothing selected (expect no label)") },
                function() { tc.mouseDoubleClickSequence(tool, cx, cy, Qt.LeftButton, Qt.NoModifier) },
                function() { backend.textKey(0, "Hello", 0) },
                function() { backend.textExit(); root.activeTool = -1 },
                function() { tc.mouseClick(tool, cx, cy, Qt.LeftButton, Qt.NoModifier) },
                function() { show("the shape selected (expect hasLabel true, 2 objects)") },
                function() { tool.toggleColours() },
                function() { radial.setTarget(2) },
                function() { show("asked for the shadow of a shape with none (expect target 0 still: no shadow target)") },
                function() { backend.applyShadowColour("#2255cc", true) },
                function() { show("a shadow colour sent to a shape with none (expect shadowOn=" + false + ": nothing is made); shadowOn=" + backend.shadowOn) },
                function() { radial.cycleTarget(); radial.cycleTarget() },
                function() { show("Shift twice with a label and no shadow (expect target 3, the label; the shadow is left out)") },
                function() { radial.cycleTarget() },
                function() { show("Shift once more (expect target 0, the fill)") },
                function() { radial.setTarget(3); strip.showColour() },
                function() { show("the label chosen; the hex field shows " + hexField.text) },
                function() { radial.keep(Qt.color("#2255cc")) },
                function() { show("kept #2255cc on the label (expect labelColour #2255cc, wheel closed)") },
                function() { backend.applyLabelColour("#aa0000") },
                function() { show("previewed #aa0000 (expect labelColour #aa0000)") },
                function() { backend.revertLabelPreview() },
                function() { show("preview taken back (expect labelColour #2255cc)") },
                function() { backend.undo() },
                function() { show("undo (expect the label's old colour back: not #2255cc)") },
                function() { backend.redo() },
                function() { show("redo (expect #2255cc)") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }

        // A label grows and shrinks with its shape: draw a shape, type a label, drag a corner with the mouse
        // and read the label's size before, after and after undo.
        function labelScaleScript() {
            if (!idle()) return
            var tl = canvas.width, th = canvas.height
            function mid() {
                return Qt.point((backend.selX + backend.selW / 2) * canvas.scale - canvas.panX / canvas.dpr,
                                (backend.selY + backend.selH / 2) * canvas.scale - canvas.panY / canvas.dpr)
            }
            function size() { return backend.textStyle === "" ? -1 : JSON.parse(backend.textStyle).size }
            function drag(x0, y0, x1, y1) {
                tc.mousePress(tool, x0, y0, Qt.LeftButton, Qt.NoModifier)
                for (var i = 1; i <= 10; i++)
                    tc.mouseMove(tool, x0 + (x1 - x0) * i / 10, y0 + (y1 - y0) * i / 10, 0, Qt.LeftButton)
                tc.mouseRelease(tool, x1, y1, Qt.LeftButton, Qt.NoModifier)
            }
            function log(what) {
                console.log("labelscalecheck " + what + ": objects=" + backend.objectCount + " sel=" + backend.selectionCount
                            + " editing=" + backend.textEditing + " size=" + size() + " box=" + backend.selW.toFixed(1) + "x" + backend.selH.toFixed(1))
            }
            var steps = [
                function() {
                    tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                    backend.newDocument(); root.activeTool = 0
                    root.fitPage()
                    drag(tl * 0.3, th * 0.3, tl * 0.55, th * 0.5)
                },
                function() { root.activeTool = -1; var m = mid(); tc.mouseDoubleClickSequence(tool, m.x, m.y, Qt.LeftButton, Qt.NoModifier) },
                function() { backend.textKey(0, "Hello label", 0) },
                function() { backend.textExit(); root.activeTool = -1 },
                function() { var m = mid(); tc.mouseClick(tool, m.x, m.y, Qt.LeftButton, Qt.NoModifier) },
                function() { gcheck = { w0: backend.selW, h0: backend.selH }; var m = mid(); tc.mouseDoubleClickSequence(tool, m.x, m.y, Qt.LeftButton, Qt.NoModifier) },
                function() { gcheck.size0 = size(); log("the label as typed"); backend.textExit(); root.activeTool = -1 },
                function() { var m = mid(); tc.mouseClick(tool, m.x, m.y, Qt.LeftButton, Qt.NoModifier) },
                function() {
                    var hx = (backend.selX + backend.selW) * canvas.scale - canvas.panX / canvas.dpr
                    var hy = (backend.selY + backend.selH) * canvas.scale - canvas.panY / canvas.dpr
                    drag(hx, hy, hx + 90, hy + 60)
                },
                function() { var m = mid(); tc.mouseDoubleClickSequence(tool, m.x, m.y, Qt.LeftButton, Qt.NoModifier) },
                function() {
                    var size1 = size()
                    log("after dragging the corner (box was " + gcheck.w0.toFixed(1) + "x" + gcheck.h0.toFixed(1) + ")")
                    var want = gcheck.size0 * Math.min(backend.selW / gcheck.w0, backend.selH / gcheck.h0)
                    console.log("labelscalecheck expected about " + want.toFixed(2) + " from " + gcheck.size0.toFixed(2) + ", got " + size1.toFixed(2)
                                + (Math.abs(want - size1) < 0.5 && size1 > gcheck.size0 ? " OK" : " WRONG"))
                    backend.textExit(); root.activeTool = -1
                },
                function() { backend.undo() },
                function() { var m = mid(); tc.mouseDoubleClickSequence(tool, m.x, m.y, Qt.LeftButton, Qt.NoModifier) },
                function() {
                    log("after undo")
                    console.log("labelscalecheck size after undo " + size().toFixed(3) + " vs first " + gcheck.size0.toFixed(3)
                                + (Math.abs(size() - gcheck.size0) < 0.01 ? " OK" : " WRONG"))
                    backend.textExit()
                },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }

        function labelsScript() {
            if (!idle()) return
            var tl = canvas.width, th = canvas.height
            function show(what) {
                console.log("labelcheck " + what + ": objects=" + backend.objectCount + " sel=" + backend.selectionCount
                            + " editing=" + backend.textEditing + " tool=" + root.activeTool
                            + " sel=" + backend.selW.toFixed(0) + "x" + backend.selH.toFixed(0))
            }
            function drag(x0, y0, x1, y1) {
                tc.mousePress(tool, x0, y0, Qt.LeftButton, Qt.NoModifier)
                for (var i = 1; i <= 10; i++)
                    tc.mouseMove(tool, x0 + (x1 - x0) * i / 10, y0 + (y1 - y0) * i / 10, 0, Qt.LeftButton)
                tc.mouseRelease(tool, x1, y1, Qt.LeftButton, Qt.NoModifier)
            }
            var cx = tl * 0.45, cy = th * 0.45
            var steps = [
                function() {
                    tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                    backend.newDocument()
                    root.fitPage()
                    root.activeTool = 0
                    drag(tl * 0.3, th * 0.3, tl * 0.6, th * 0.6)
                },
                function() { root.activeTool = -1; show("drew a rectangle (expect 1 object)") },
                function() { tc.mouseDoubleClickSequence(tool, cx, cy, Qt.LeftButton, Qt.NoModifier) },
                function() { show("double-clicked it (expect editing, text tool 7)") },
                function() { backend.textKey(0, "Hello label", 0) },
                function() { show("typed (expect 2 objects, still editing)") },
                function() { backend.textExit() },
                function() { root.activeTool = -1; show("left the text (expect not editing)") },
                function() { tc.mouseClick(tool, cx, cy, Qt.LeftButton, Qt.NoModifier) },
                function() { show("clicked the label (expect the rectangle selected: 1 selected, size of the rectangle)") },
                function() { tc.keyClick(Qt.Key_Return) },
                function() { show("Enter on the selected rectangle (expect editing its label)") },
                // Alignment is relative to the shape: left, centre and right of its frame.
                function() { backend.textSetStyle(JSON.stringify({ align: "start" })) },
                function() { show("aligned left (expect the text at the left edge of the rectangle)") },
                function() { backend.textSetStyle(JSON.stringify({ align: "end" })) },
                function() { show("aligned right (expect the text at the right edge)") },
                function() { backend.textSetStyle(JSON.stringify({ align: "center" })) },
                function() { show("centred again") },
                function() { backend.textExit() },
                function() { root.activeTool = -1; tc.mouseClick(tool, tl * 0.32, th * 0.32, Qt.LeftButton, Qt.NoModifier) },
                function() { tc.keyClick(Qt.Key_Delete) },
                function() { show("deleted the rectangle (expect the text left: 1 object)") },
                function() { backend.undo() },
                function() { show("undo (expect 2 objects again)") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }

        // A shape with text along it: dragged, resized, framed; a double click on the text; a curve
        // with nothing drawn but its text.
        function labelsmoveScript() {
            if (!idle()) return
            var tl = canvas.width, th = canvas.height
            function sx(wx) { return wx * canvas.scale - canvas.panX / canvas.dpr }
            function sy(wy) { return wy * canvas.scale - canvas.panY / canvas.dpr }
            function show(what) {
                console.log("movecheck " + what + ": objects=" + backend.objectCount + " sel=" + backend.selectionCount
                            + " tool=" + root.activeTool + " frame=" + backend.selX.toFixed(0) + "," + backend.selY.toFixed(0)
                            + " " + backend.selW.toFixed(0) + "x" + backend.selH.toFixed(0))
            }
            function press(x, y) { tc.mouseMove(tool, x, y, 0, Qt.NoButton); tc.mousePress(tool, x, y, Qt.LeftButton, Qt.NoModifier) }
            function moveTo(x0, y0, x1, y1) {
                for (var i = 1; i <= 10; i++)
                    tc.mouseMove(tool, x0 + (x1 - x0) * i / 10, y0 + (y1 - y0) * i / 10, 0, Qt.LeftButton)
            }
            var cx = tl * 0.45, cy = th * 0.45
            var steps = [
                function() {
                    tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                    backend.newDocument()
                    root.fitPage()
                    root.activeTool = 1
                    press(tl * 0.35, th * 0.3); moveTo(tl * 0.35, th * 0.3, tl * 0.55, th * 0.55)
                    tc.mouseRelease(tool, tl * 0.55, th * 0.55, Qt.LeftButton, Qt.NoModifier)
                },
                function() { root.activeTool = -1 },
                function() { root.activeTool = 9 },
                function() { backend.textKey(0, "Text around the shape", 0) },
                function() { backend.textExit(); root.activeTool = -1 },
                function() { show("the ellipse with its text (expect the frame to take in the text)") },
                // A double click on the text goes back into the text-on-path tool.
                function() {
                    var x = tl * 0.45, y = th * 0.425
                    tc.mouseDoubleClickSequence(tool, sx(backend.selX + backend.selW) - 27, sy(backend.selY + backend.selH) - 74, Qt.LeftButton, Qt.NoModifier)
                },
                function() { show("double click on the text (expect tool 9 and editing)"); console.log("movecheck editing=" + backend.textEditing + " mode=" + backend.labelMode) },
                function() { backend.textExit(); root.activeTool = -1 },
                // (a) The text travels with the shape while it is dragged.
                function() { press(tl * 0.45, th * 0.425); moveTo(tl * 0.45, th * 0.425, tl * 0.65, th * 0.5) },
                function() { show("mid-drag (expect the text with the shape in the picture)") },
                function() { tc.mouseRelease(tool, tl * 0.65, th * 0.5, Qt.LeftButton, Qt.NoModifier) },
                function() { show("dropped") },
                // (d) Resize from the bottom-right handle: the text grows with the shape.
                function() {
                    var x = sx(backend.selX + backend.selW), y = sy(backend.selY + backend.selH)
                    press(x, y); moveTo(x, y, x + 70, y + 50)
                },
                function() { tc.mouseRelease(tool, sx(backend.selX + backend.selW) + 70, sy(backend.selY + backend.selH) + 50, Qt.LeftButton, Qt.NoModifier) },
                function() { show("resized (expect the text bigger, in the same place along the outline)") },
                function() { backend.undo() },
                function() { show("undo (expect the old size and the text as it was)") },
                // (c) A curve with nothing drawn: the frame goes round the text.
                function() { backend.newDocument(); root.activeTool = -1 },
                function() { root.activeTool = 9 },
                function() { press(tl * 0.25, th * 0.6); tc.mouseRelease(tool, tl * 0.25, th * 0.6, Qt.LeftButton, Qt.NoModifier) },
                function() { press(tl * 0.75, th * 0.4); tc.mouseRelease(tool, tl * 0.75, th * 0.4, Qt.LeftButton, Qt.NoModifier) },
                function() { tc.keyClick(Qt.Key_Return) },
                function() { backend.textKey(0, "Text on a bare curve", 0) },
                function() { backend.textExit(); root.activeTool = -1 },
                function() { show("bare curve with text (expect the frame round the text, not only the curve)") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }

        // Text on an outline: a circle, the handles, Align, Flip and Inside, undo; then a curve of its own.
        function labelsalongScript() {
            if (!idle()) return
            var tl = canvas.width, th = canvas.height
            function find(item, name) {
                if (item.objectName === name) return item
                for (var i = 0; i < item.children.length; ++i) { var r = find(item.children[i], name); if (r) return r }
                return null
            }
            function handles() {
                var i = root.labelInfo
                return i ? "p=" + i.p.map(Math.round) + " up=" + i.up.map(function(v) { return v.toFixed(2) }) + " dist=" + i.dist.toFixed(1) : "no handles"
            }
            function show(what) {
                console.log("alongcheck " + what + ": objects=" + backend.objectCount + " sel=" + backend.selectionCount
                            + " editing=" + backend.textEditing + " mode=" + backend.labelMode + " tool=" + root.activeTool + " " + handles())
            }
            function drag(x0, y0, x1, y1) {
                tc.mouseMove(tool, x0, y0, 0, Qt.NoButton)
                tc.mousePress(tool, x0, y0, Qt.LeftButton, Qt.NoModifier)
                for (var i = 1; i <= 10; i++)
                    tc.mouseMove(tool, x0 + (x1 - x0) * i / 10, y0 + (y1 - y0) * i / 10, 0, Qt.LeftButton)
                tc.mouseRelease(tool, x1, y1, Qt.LeftButton, Qt.NoModifier)
            }
            function press(x, y) {
                tc.mouseMove(tool, x, y, 0, Qt.NoButton)
                tc.mouseClick(tool, x, y, Qt.LeftButton, Qt.NoModifier)
            }
            function chip(name) {
                var c = find(labelOverlay, name)
                if (!c) { console.log("alongcheck no chip " + name); return }
                tc.mouseMove(c, c.width / 2, c.height / 2, 0, Qt.NoButton)
                tc.mouseClick(c, c.width / 2, c.height / 2, Qt.LeftButton, Qt.NoModifier)
            }
            var depth0 = 0
            var steps = [
                function() {
                    tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                    backend.newDocument()
                    root.fitPage()
                    root.activeTool = 1
                    drag(tl * 0.3, th * 0.25, tl * 0.6, th * 0.65)
                },
                function() { root.activeTool = -1; show("drew an ellipse (expect selected, mode 0)") },
                function() { root.activeTool = 9 },
                function() { show("picked the text-on-path tool with the ellipse selected (expect editing, mode 2, handles)") },
                function() { backend.textKey(0, "Text around the shape", 0) },
                function() { show("typed (expect 2 objects, mode 2)") },
                // Left, centre and right put the text against the shape.
                function() { root.alignCmd(0) },
                function() { },
                function() { show("Align left (expect p at the left of the ellipse, text starting there)") },
                function() { root.alignCmd(2) },
                function() { },
                function() { show("Align right (expect p at the right of the ellipse, text ending there)"); console.log("alongcheck right: style=" + backend.textStyle + " sel=" + backend.selX.toFixed(0) + "," + backend.selY.toFixed(0) + " " + backend.selW.toFixed(0) + "x" + backend.selH.toFixed(0)) },
                function() { root.alignCmd(1) },
                function() { },
                function() { show("Align centre (expect p at the top middle, text centred there)") },
                // The handles say what they are when the pointer rests on them.
                function() { var s = root.labelStartScreen(); tc.mouseMove(tool, s.x, s.y, 0, Qt.NoButton) },
                function() { console.log("alongcheck over the start handle: startHover=" + startHover.hovered + " offsetHover=" + offsetHover.hovered) },
                function() { var o = root.labelOffsetScreen(); tc.mouseMove(tool, o.x, o.y, 0, Qt.NoButton) },
                function() { console.log("alongcheck over the offset handle: startHover=" + startHover.hovered + " offsetHover=" + offsetHover.hovered) },
                function() { backend.textExit() },
                function() { show("left the text (expect still the ellipse, handles still up)") },
                // Drag the start handle a good way along the outline with the mouse.
                function() { var s = root.labelStartScreen(); drag(s.x, s.y, s.x - 120, s.y + 60) },
                function() { show("dragged the start handle (expect p moved)") },
                function() { var o = root.labelOffsetScreen(); var i = root.labelInfo; drag(o.x, o.y, o.x + i.up[0] * 30, o.y + i.up[1] * 30) },
                function() { show("dragged the offset handle 30 px outwards (expect dist about 30)") },
                function() { chip("labelFlip") },
                function() { show("flipped (expect up reversed, p the same place)") },
                function() { backend.undo() },
                function() { show("undo (expect flipped back)") },
                function() { backend.undo() },
                function() { show("undo (expect dist back to 0)") },
                function() { backend.undo() },
                function() { show("undo (expect p back at the start)") },
                function() { chip("labelInside") },
                function() { show("Inside (expect mode 1, no handles)") },
                // A curve of its own: nothing selected, so the tool draws one.
                function() { backend.newDocument(); root.activeTool = -1 },
                function() { root.activeTool = 9 },
                function() { show("tool picked with nothing selected (expect the pen drawing: tool 5)") },
                function() { press(tl * 0.25, th * 0.6) },
                function() { drag(tl * 0.5, th * 0.3, tl * 0.58, th * 0.3) },
                function() { press(tl * 0.8, th * 0.6) },
                function() { tc.keyClick(Qt.Key_Return) },
                function() { show("finished the curve (expect tool 9, editing, handles already, no text yet)") },
                // A colour picked before the first letter belongs to the text, not to the curve.
                function() { backend.setFill("#d62d20", true) },
                function() { backend.textKey(0, "Over the hill", 0) },
                function() { },
                function() { show("typed on the curve after picking red (expect 2 objects, handles; the text red)") },
                function() { tc.keyClick(Qt.Key_A, Qt.ControlModifier) },
                function() { backend.setFill("#1f6feb", true) },
                function() { show("all of it selected, then blue (expect the text blue, the curve still unfilled)") },
                // The curve has nothing drawn: Align goes by the page, not by the curve.
                function() { console.log("alongcheck bare=" + root.bareLabel + " canAlignText=" + root.canAlignText + " frame=" + backend.selX.toFixed(0) + "," + backend.selY.toFixed(0) + " " + backend.selW.toFixed(0) + "x" + backend.selH.toFixed(0)); root.alignCmd(0) },
                function() { },
                function() { console.log("alongcheck bare curve, Align left to the page: frame=" + backend.selX.toFixed(0) + "," + backend.selY.toFixed(0) + " " + backend.selW.toFixed(0) + "x" + backend.selH.toFixed(0) + " status=" + root.pathOpStatus) },
                // Undo works with the context menu up.
                function() { tool.openRing(false, Qt.point(tl * 0.5, th * 0.5)) },
                function() { tc.keyClick(Qt.Key_Z, Qt.ControlModifier) },
                function() { },
                function() { console.log("alongcheck Ctrl+Z with the menu open: menu=" + radial.open + " frame=" + backend.selX.toFixed(0) + " (expect the align taken back: -153)"); radial.cancel() },
                // A rectangle: Align centre puts the text in the middle of its flat top, not at the corner.
                function() { backend.newDocument(); root.activeTool = -1; backend.createShape(0, 100, 100, 500, 300, 0) },
                function() { root.activeTool = 9 },
                function() { backend.textKey(0, "Middle", 0) },
                function() { root.alignCmd(1) },
                function() { },
                function() { show("rectangle (100,100)-(500,300), Align centre (expect p at x 300, y 100: the middle of the top edge)") },
                // Text right round the corners, standing on the inside of the bend: the letters keep clear of each other.
                function() { backend.textKey(0, " goes round the corners of the rectangle and on", 0); root.alignCmd(0) },
                function() { backend.labelFlip() },
                function() { },
                function() { save("rect", function() {}, false, canvas); show("rectangle, text round the corners, flipped (look at the screenshot)") },
                // The offset handle goes right across the shape: 260 in from its right edge is past the middle of a 400 wide one.
                function() { var e = root.labelInfo.end; var ok = backend.labelHandlePress(1, e[0], e[1]); console.log("alongcheck press ok=" + ok + " end=" + e + " dist before " + root.labelInfo.dist); var up = root.labelInfo.eup; backend.labelHandleDrag(e[0] - up[0] * 260, e[1] - up[1] * 260, 0); backend.labelHandleRelease() },
                function() { },
                function() { console.log("alongcheck offset dragged 260 across the line, past the middle of the 400 wide rectangle: dist=" + root.labelInfo.dist.toFixed(1) + " (expect magnitude 260)") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }

        function textfadeScript() {
            if (!idle()) return
            function X(f) { return canvas.worldX(canvas.width * f) }
            function Y(f) { return canvas.worldY(canvas.height * f) }
            var tol = 4 / canvas.scale
            function find(item, name) {
                if (item.objectName === name) return item
                for (var i = 0; i < item.children.length; ++i) { var r = find(item.children[i], name); if (r) return r }
                return null
            }
            function show(what) {
                console.log("tfcheck " + what + ": editing=" + backend.textEditing + " selBox=" + selBox.visible + " sel=" + backend.selectionCount
                            + " fillOn=" + backend.styleFillOn + " fill=" + backend.styleFill
                            + " fadeMode=" + backend.transparencyMode + " style=" + backend.textStyle)
            }
            var steps = [
                function() {
                    tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                    backend.newDocument()
                    root.fitPage()
                    root.activeTool = 7
                    backend.textPress(100, 150, tol, 0)
                    backend.textEnd(100, 150, false)
                    backend.textKey(0, "Hello world", 0)
                    backend.textSetStyle(JSON.stringify({ size: 60, weight: 700 }))
                },
                function() { root.zoomSelection() },
                function() { show("typed a text, still editing") },
                function() { backend.setFill(backend.styleFill, !backend.styleFillOn) },
                function() { show("switched Fill off") },
                function() { backend.setFill(backend.styleFill, !backend.styleFillOn) },
                function() { show("switched Fill on again") },
                function() { backend.setFill("#d02020", true) },
                function() { show("set fill red at the caret (only what is typed next)") },
                function() { backend.textKey(14, "", 0) },
                function() { show("Ctrl+A in the text") },
                function() { backend.setFill("#d02020", true) },
                function() { show("fill red on the selected letters") },
                function() { backend.applyTransparencyMode(1) },
                function() { show("transparency flat, letters selected") },
                function() { backend.applyTransparencyMode(2) },
                function() { backend.applyTransparencyStart(0); backend.applyTransparencyEnd(100) },
                function() { show("transparency linear 0 to 100, letters selected") },
                function() { backend.applyTransparencyMode(0) },
                function() { backend.textKey(11, "", 0); for (var i = 0; i < 5; i++) backend.textKey(4, "", 1) },
                function() { backend.setFill("#2060d0", true) },
                function() { show("first word blue (own colour), rest the object's red") },
                function() { backend.textKey(14, "", 0) },
                function() { backend.applyTransparencyMode(1) },
                function() { show("flat transparency over mixed colours (expect all letters faded)") },
                function() { backend.textExit() },
                function() { show("left the text") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }


        // Shadow: switch it on from the card's state, change its parts, undo and redo it, and look at it.
        function shadowScript() {
            if (!idle()) return
            var cx = canvas.width / 2, cy = canvas.height / 2
            function found(item, name) {
                if (item.objectName === name) return item
                for (var i = 0; i < item.children.length; i++) { var f = found(item.children[i], name); if (f) return f }
                return null
            }
            function show(what) {
                console.log("shadowcheck " + what + ": on=" + backend.shadowOn + " x=" + backend.shadowX + " y=" + backend.shadowY
                            + " blur=" + backend.shadowBlur + " dark=" + backend.shadowOpacity + " sel=" + backend.selectionCount)
            }
            var steps = [
                function() {
                    tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                    backend.newDocument(); root.activeTool = -1
                    root.fitPage()
                    var x0 = canvas.worldX(cx - 160), y0 = canvas.worldY(cy - 120), x1 = canvas.worldX(cx + 60), y1 = canvas.worldY(cy + 60)
                    backend.createShape(0, x0, y0, x1, y1, 0)
                    backend.setFill("#e07a2f", true)
                },
                function() { show("a new shape") },
                function() { backend.applyShadowOn(true) },
                function() { show("shadow on") },
                function() { backend.applyShadowX(12); backend.applyShadowY(-6) },
                function() { show("offset 12, -6") },
                function() { backend.applyShadowBlur(20); backend.applyShadowOpacity(70) },
                function() { show("blur 20, dark 70") },
                function() { root.zoomSelection() },
                function() { show("zoomed to the shape") },
                function() { backend.undo() },
                function() { show("undo (blur and dark are one run)") },
                function() { backend.redo() },
                function() { show("redo") },
                function() { backend.applyShadowOn(false) },
                function() { show("shadow off") },
                function() { backend.undo() },
                function() { show("undo the switch-off") },
                function() { backend.clearSelection() },
                function() { show("nothing selected (the card shows none)") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }

        // Dragging a shape whose shadow falls on tiles the shape is not in: the shadow there must move
        // with it, not stay behind. The picture is taken with the mouse still down.
        function shadowMoveScript() {
            if (!idle()) return
            var cx = canvas.width / 2, cy = canvas.height / 2
            var steps = [
                function() {
                    tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                    backend.newDocument(); root.activeTool = -1
                    root.fitPage()
                    var x0 = canvas.worldX(cx - 200), y0 = canvas.worldY(cy - 150)
                    backend.createShape(0, x0, y0, canvas.worldX(cx - 60), canvas.worldY(cy - 40), 0)
                    backend.setFill("#e07a2f", true)
                    backend.applyShadowOn(true)
                    backend.applyShadowBlur(10)
                    backend.applyShadowX(260); backend.applyShadowY(200)
                    backend.clearSelection()
                },
                function() {
                    tc.mousePress(tool, cx - 130, cy - 95, Qt.LeftButton, Qt.NoModifier)
                    for (var i = 1; i <= 10; i++) tc.mouseMove(tool, cx - 130 - 20 * i, cy - 95 + 10 * i, 0, Qt.LeftButton)
                    console.log("shadowmovecheck mouse is down, moved by (-200, +100): mode=" + tool.mode + " overlay=" + canvas.overlayActive)
                },
                function() { console.log("shadowmovecheck waiting: overlay=" + canvas.overlayActive + " busy=" + backend.busy) },
                function() {
                    tc.mouseRelease(tool, cx - 130 - 200, cy - 95 + 100, Qt.LeftButton, Qt.NoModifier)
                    console.log("shadowmovecheck released: selX=" + backend.selX.toFixed(0))
                },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }

        // How long the Shadow tool's handle takes to follow the pointer: many quick moves with the
        // tiles rendering behind them, timed, then the picture compared with a fresh one.
        function shadowDragScript() {
            if (!idle()) return
            var steps = [
                function() {
                    tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                    backend.newDocument(); root.activeTool = -1
                    root.fitPage()
                    for (var k = 0; k < 6; k++) {
                        var x0 = canvas.worldX(canvas.width / 2 - 200 + k * 20), y0 = canvas.worldY(canvas.height / 2 - 150 + k * 25)
                        backend.createShape(k % 2, x0, y0, x0 + 90, y0 + 70, 0)
                    }
                    root.activeTool = 30
                    var x1 = canvas.worldX(canvas.width / 2 - 150), y1 = canvas.worldY(canvas.height / 2 - 100)
                    backend.shadowToolPress(x1, y1, 3)
                    backend.applyShadowOn(true)
                    backend.applyShadowBlur(14)
                },
                function() {
                    var c = [backend.selX + backend.selW / 2, backend.selY + backend.selH / 2]
                    console.log("shadowdragcheck grabbed the handle: " + backend.shadowToolPress(c[0] + 8, c[1] + 8, 6) + " sel=" + backend.selectionCount)
                    var t0 = Date.now(), n = 120
                    for (var i = 1; i <= n; i++)
                        backend.shadowHandleDrag(c[0] + 8 + 220 * Math.sin(i / 14), c[1] + 8 + 160 * Math.cos(i / 17))
                    var ms = Date.now() - t0
                    backend.shadowHandleRelease()
                    console.log("shadowdragcheck " + n + " moves took " + ms + " ms: " + (ms / n).toFixed(2) + " ms each on the UI thread; shadow now " + backend.shadowX.toFixed(0) + "," + backend.shadowY.toFixed(0))
                },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }

        // A shadow moved a long way, as the Shadow tool's handle does: every step must leave the whole
        // shadow drawn, whichever tiles it crosses (no edge where a tile has not caught up).
        function shadowFarScript() {
            if (!idle()) return
            var steps = [
                function() {
                    tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                    backend.newDocument(); root.activeTool = -1
                    root.fitPage()
                    var x0 = canvas.worldX(canvas.width / 2 - 200), y0 = canvas.worldY(canvas.height / 2 - 150)
                    var x1 = canvas.worldX(canvas.width / 2 - 60), y1 = canvas.worldY(canvas.height / 2 - 40)
                    backend.createShape(0, x0, y0, x1, y1, 0)
                    backend.setFill("#e07a2f", true)
                    backend.applyShadowOn(true)
                    backend.applyShadowBlur(14)
                },
                function() { backend.applyShadowX(60); backend.applyShadowY(40) },
                function() { backend.applyShadowX(160); backend.applyShadowY(110) },
                function() { backend.applyShadowX(260); backend.applyShadowY(190) },
                function() { backend.applyShadowX(-120); backend.applyShadowY(-60) },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }

        // The Shadow tool and the shadow target of the colour wheel, with real mouse events, and the
        // status pill's proportion lock.
        function shadowToolScript() {
            if (!idle()) return
            function wx2s(x) { return x * canvas.scale - canvas.panX / canvas.dpr }
            function wy2s(y) { return y * canvas.scale - canvas.panY / canvas.dpr }
            function find(item, name) {
                if (item.objectName === name) return item
                for (var i = 0; i < item.children.length; ++i) { var r = find(item.children[i], name); if (r) return r }
                return null
            }
            function drag(x0, y0, x1, y1) {
                tc.mousePress(tool, wx2s(x0), wy2s(y0), Qt.LeftButton, Qt.NoModifier)
                for (var i = 1; i <= 8; i++)
                    tc.mouseMove(tool, wx2s(x0 + (x1 - x0) * i / 8), wy2s(y0 + (y1 - y0) * i / 8), 0, Qt.LeftButton)
                tc.mouseRelease(tool, wx2s(x1), wy2s(y1), Qt.LeftButton, Qt.NoModifier)
            }
            var cxw = root.scPoint[0], cyw = root.scPoint[1]
            function show(what) {
                var h = find(root.contentItem, "shadowHandle"), o = find(root.contentItem, "shadowOverlay")
                console.log("shadowtoolcheck " + what + ": tool=" + root.activeTool + " sel=" + backend.selectionCount
                            + " on=" + backend.shadowOn + " x=" + backend.shadowX.toFixed(1) + " y=" + backend.shadowY.toFixed(1)
                            + " blur=" + backend.shadowBlur.toFixed(1) + " colour=" + backend.shadowColour + " dark=" + backend.shadowOpacity
                            + " overlay=" + (o ? o.visible : "none")
                            + " handle=" + (h && o && o.visible ? Math.round(h.x + 6) + "," + Math.round(h.y + 6) : "-")
                            + " lock=" + find(root.contentItem, "lockChip").active + " alt=" + root.altDown
                            + " pill=[" + find(root.contentItem, "sizeWLabel").text + " | " + find(root.contentItem, "sizeHLabel").text
                            + "] shown=" + find(root.contentItem, "sizeReadout").visible)
            }
            var steps = [
                function() {
                    tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                    backend.newDocument(); root.activeTool = -1
                    root.fitPage()
                    var x0 = canvas.worldX(canvas.width / 2 - 160), y0 = canvas.worldY(canvas.height / 2 - 120)
                    var x1 = canvas.worldX(canvas.width / 2 + 60), y1 = canvas.worldY(canvas.height / 2 + 60)
                    backend.createShape(0, x0, y0, x1, y1, 0)
                    backend.setFill("#e07a2f", true)
                    root.scPoint = [(x0 + x1) / 2, (y0 + y1) / 2]
                    root.activeTool = 30
                },
                function() { show("the Shadow tool with the shape selected (expect a small shadow, 4 and 4, and the handle at 2x that)") },
                function() { tc.mouseClick(tool, wx2s(cxw - 40), wy2s(cyw - 30), Qt.LeftButton, Qt.NoModifier) },
                function() { show("clicked the shape (expect it still selected, shadow 4 and 4)") },
                function() { drag(cxw, cyw, cxw + 30, cyw + 20) },
                function() { show("handle dragged by +30,+20 (expect the shadow at half of that: 15 and 10)") },
                function() { drag(cxw + 30, cyw + 20, cxw - 40, cyw + 50) },
                function() { show("dragged on to -40,+50 (expect half of that: -20 and 25, the handle at twice)") },
                function() { backend.undo() },
                function() { show("undo (expect 15 and 10: a drag is one step)") },
                function() { backend.undo() },
                function() { show("undo again (expect the first small shadow, 4 and 4)") },
                function() { backend.redo(); backend.redo() },
                function() { show("redo twice (expect -20 and 25 again)") },
                function() {
                    var o = find(root.contentItem, "shadowOverlay")
                    console.log("shadowtoolcheck strip at " + o.stripX.toFixed(0) + "," + o.stripY.toFixed(0) + " up=" + o.stripUp + " track " + o.trackX0.toFixed(0) + " wide " + o.trackW)
                    var x0 = o.trackX0 + o.trackW * Math.sqrt(4 / 30), x1 = o.trackX0 + o.trackW * Math.sqrt(12 / 30)
                    tc.mousePress(tool, x0, o.blurRowY, Qt.LeftButton, Qt.NoModifier)
                    for (var i = 1; i <= 8; i++) tc.mouseMove(tool, x0 + (x1 - x0) * i / 8, o.blurRowY, 0, Qt.LeftButton)
                    tc.mouseRelease(tool, x1, o.blurRowY, Qt.LeftButton, Qt.NoModifier)
                },
                function() { show("blur dragged from 4 to 12 (expect blur 12, one step)") },
                function() {
                    var o = find(root.contentItem, "shadowOverlay")
                    var x0 = o.trackX0 + o.trackW * 0.4, x1 = o.trackX0 + o.trackW * 0.7
                    tc.mousePress(tool, x0, o.darkRowY, Qt.LeftButton, Qt.NoModifier)
                    for (var i = 1; i <= 8; i++) tc.mouseMove(tool, x0 + (x1 - x0) * i / 8, o.darkRowY, 0, Qt.LeftButton)
                    tc.mouseRelease(tool, x1, o.darkRowY, Qt.LeftButton, Qt.NoModifier)
                },
                function() { show("dark dragged from 40 to 70 (expect dark 70, blur still 12)") },
                function() { tc.mouseClick(tool, find(root.contentItem, "shadowOverlay").stripX + 20, find(root.contentItem, "shadowOverlay").blurRowY, Qt.LeftButton, Qt.NoModifier) },
                function() { show("clicked the label of the strip (expect nothing changed and still selected)") },
                function() { backend.undo() },
                function() { show("undo (expect dark 40 again, blur 12)") },
                function() { backend.undo() },
                function() { show("undo (expect blur 8 again, the shadow where it was)") },
                function() { backend.redo(); backend.redo() },
                function() { tc.mouseClick(tool, wx2s(cxw + 600), wy2s(cyw + 400), Qt.LeftButton, Qt.NoModifier) },
                function() { show("clicked the empty page (expect nothing selected)") },
                function() { tc.mouseClick(tool, wx2s(cxw - 40), wy2s(cyw - 30), Qt.LeftButton, Qt.NoModifier); root.activeTool = -1 },
                function() { tool.toggleColours() },
                function() { radial.setTarget(2) },
                function() { show("the wheel open, target = " + radial.target + " (expect 2, shadow)") },
                function() { radial.keep(Qt.color("#2255cc")) },
                function() { show("blue typed in the wheel (expect the shadow blue, dark unchanged, fill untouched: " + backend.styleFill + ")") },
                function() { backend.undo() },
                function() { show("undo (expect the shadow back to black)") },
                function() { tool.toggleColours() },
                function() { radial.cycleTarget(); radial.cycleTarget(); radial.cycleTarget() },
                function() { show("Shift three times with no label (expect target " + radial.target + " = 0, the fill, going through the outline and the shadow)") },
                function() { radial.cancel() },
                function() { root.altDown = false; ui.keepProportions = true },
                function() { show("lock, linked, Alt up (expect true)") },
                function() { root.altDown = true },
                function() { show("lock, linked, Alt down (expect false)") },
                function() { root.altDown = false; ui.keepProportions = false },
                function() { show("lock, unlinked, Alt up (expect false)") },
                function() { root.altDown = true },
                function() { show("lock, unlinked, Alt down (expect true)") },
                function() { root.altDown = false; tc.mouseClick(find(root.contentItem, "lockChip"), 10, 10, Qt.LeftButton, Qt.NoModifier) },
                function() { show("the chip clicked (expect linked: " + ui.keepProportions + ")") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }

        // The ready-made shapes with real mouse events: open the Shapes list from the dock, pick one,
        // draw it, and check that clicking away from the list only closes it.
        function shapesScript() {
            if (!idle()) return
            function wx2s(x) { return x * canvas.scale - canvas.panX / canvas.dpr }
            function wy2s(y) { return y * canvas.scale - canvas.panY / canvas.dpr }
            function find(item, name) {
                if (item.objectName === name) return item
                for (var i = 0; i < item.children.length; ++i) { var r = find(item.children[i], name); if (r) return r }
                return null
            }
            function click(item) { tc.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier) }
            function drag(x0, y0, x1, y1) {
                tc.mousePress(tool, wx2s(x0), wy2s(y0), Qt.LeftButton, Qt.NoModifier)
                for (var i = 1; i <= 8; i++)
                    tc.mouseMove(tool, wx2s(x0 + (x1 - x0) * i / 8), wy2s(y0 + (y1 - y0) * i / 8), 0, Qt.LeftButton)
                tc.mouseRelease(tool, wx2s(x1), wy2s(y1), Qt.LeftButton, Qt.NoModifier)
            }
            function show(what) {
                console.log("shapecheck " + what + ": tool=" + root.activeTool + " list=" + dock.shapesPopup.opened
                            + " button=" + dock.shapeNow.name + " selected=" + backend.selectionCount
                            + " size=" + backend.selW.toFixed(1) + "x" + backend.selH.toFixed(1)
                            + " canUndo=" + backend.canUndo)
            }
            var steps = [
                function() {
                    tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                    backend.newDocument()
                    root.fitPage()
                    root.activeTool = -1
                    show("start (button shows the first shape, no list)")
                },
                function() { click(find(dock, "tool10")) },
                function() {
                    show("clicked the Shapes button (expect the list open, tool unchanged)")
                    dock.shapesPopup.contentItem.grabToImage(function(r) { r.saveToFile("target/shapes-flyout.png") })
                },
                function() { click(find(dock.shapesPopup.contentItem, "shape17")) },
                function() { show("picked the 5-point star (expect tool 17, list closed, button = 5-point star)") },
                function() { drag(100, 100, 300, 280) },
                function() { show("dragged 100,100 to 300,280 (expect one object, about 200 x 180 plus the 1 px outline)") },
                function() { click(find(dock, "tool10")) },
                function() { tc.mouseClick(tool, wx2s(500), wy2s(500), Qt.LeftButton, Qt.NoModifier) },
                function() { show("clicked the canvas with the list open (expect list closed, still one object selected, nothing drawn)") },
                function() { backend.undo() },
                function() { show("undo (expect nothing selected, nothing to undo)") },
                function() { backend.createShape(14, 50, 50, 250, 50, 1); backend.createShape(19, 300, 50, 400, 150, 0); backend.createShape(13, 50, 200, 90, 260, 0) },
                function() { show("a hexagon with Shift (expect a regular one 200 wide), a heart and a pentagon were added; the last is selected") },
                function() { root.activeTool = 10 },
                function() { show("tool 10 selected from outside (expect the button lit with the triangle)") },
                function() { root.activeTool = -1 },
                function() { show("end") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }

        // Rulers and guides with real mouse events: pull a guide out of each ruler, snap an object to
        // one, drag a guide with the select tool, drop one back on a ruler to delete it, and undo.
        function guidesScript() {
            if (!idle()) return
            function wx2s(x) { return x * canvas.scale - canvas.panX / canvas.dpr }
            function wy2s(y) { return y * canvas.scale - canvas.panY / canvas.dpr }
            function gl() { return JSON.parse(backend.guidesJson) }
            function r(v) { return Math.round(v * 10) / 10 }
            function show(what) {
                console.log("guidecheck " + what + ": guides=" + JSON.stringify(gl().map(function(g) { return [g[0], r(g[1])] }))
                            + " rulers=" + ui.showRulers + " modified=" + backend.modified + " canUndo=" + backend.canUndo)
            }
            function dragOn(item, x0, y0, x1, y1) {
                tc.mousePress(item, x0, y0, Qt.LeftButton, Qt.NoModifier)
                for (var i = 1; i <= 8; i++) tc.mouseMove(item, x0 + (x1 - x0) * i / 8, y0 + (y1 - y0) * i / 8, 0, Qt.LeftButton)
                tc.mouseRelease(item, x1, y1, Qt.LeftButton, Qt.NoModifier)
            }
            var steps = [
                function() {
                    tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                    backend.newDocument(); root.fitPage(); root.activeTool = -1
                    show("start, rulers off")
                },
                function() { ui.showRulers = true },
                function() { show("rulers on"); dragOn(hArea, 300, 10, 300, 200) },
                function() { show("horizontal guide pulled down to screen y 200"); dragOn(vArea, 10, 300, 250, 300) },
                function() { show("vertical guide pulled right to screen x 250"); backend.createShape(0, 400, 300, 560, 380, 0) },
                function() {
                    var g = gl(); root.scen.vg = g[1][1]; root.scen.hg = g[0][1]
                    var hg = root.scen.hg
                    // Drag the rectangle up so its top edge ends 2 px under the horizontal guide.
                    var top = backend.selY, grab = Qt.point(wx2s(480), wy2s(top + 40))
                    var dy = (hg + 2) - top
                    dragOn(tool, grab.x, grab.y, grab.x, grab.y + dy * canvas.scale)
                },
                function() { console.log("guidecheck rectangle top after the drag: selY=" + r(backend.selY) + " guide=" + r(root.scen.hg) + " (expect equal)") },
                function() { backend.undo() },
                function() {
                    // Pick the guide up with the select tool and move it 40 px down.
                    backend.clearSelection()
                    var sx = wx2s(100), sy = wy2s(root.scen.hg)
                    dragOn(tool, sx, sy, sx, sy + 40)
                },
                function() { show("horizontal guide dragged 40 px down (expect about " + r(root.scen.hg + 40 / canvas.scale) + ")") },
                function() { dragOn(tool, wx2s(root.scen.vg), wy2s(500), 6, wy2s(500)) },
                function() { show("vertical guide dragged onto the left ruler (expect it deleted)") },
                function() { backend.undo() },
                function() { show("undo (expect the vertical guide back, horizontal still moved)"); backend.undo() },
                function() { show("undo 2 (expect the horizontal guide at its first place)"); backend.undo() },
                function() { show("undo 3 (expect the horizontal guide only)"); backend.undo() },
                function() { show("undo 4 (expect none)"); backend.redo() },
                function() { show("redo (expect the horizontal guide)"); dragOn(hArea, 300, 10, 300, 5) },
                function() { show("a guide pulled out and dropped back on the ruler (expect no new guide)"); backend.deleteAllGuides() },
                function() { show("cleared"); ui.showRulers = false },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }

        // The gradient tool, driven with real mouse events: drag out a gradient, move its end, add a
        // stop on its line, drag the stop, Alt+drag a radial one, and walk back through undo.
        function gradtoolScript() {
            if (!idle()) return
            function wx2s(x) { return x * canvas.scale - canvas.panX / canvas.dpr }
            function wy2s(y) { return y * canvas.scale - canvas.panY / canvas.dpr }
            function drag(x0, y0, x1, y1, mods) {
                var m = mods === undefined ? Qt.NoModifier : mods
                tc.mousePress(tool, wx2s(x0), wy2s(y0), Qt.LeftButton, m)
                for (var i = 1; i <= 8; i++)
                    tc.mouseMove(tool, wx2s(x0 + (x1 - x0) * i / 8), wy2s(y0 + (y1 - y0) * i / 8), 0, Qt.LeftButton)
                tc.mouseRelease(tool, wx2s(x1), wy2s(y1), Qt.LeftButton, m)
            }
            function h() { var j = backend.gradientHandles; return j === "" ? null : JSON.parse(j) }
            function r(v) { return Math.round(v * 10) / 10 }
            function show(what) {
                var g = h(), f = backend.styleFillGradient === "" ? null : JSON.parse(backend.styleFillGradient)
                console.log("gradtoolcheck " + what + ": " + (g ? g.kind + " a=" + g.a.map(r) + " b=" + g.b.map(r) + (g.kind === "radial" ? " c=" + g.c.map(r) : "")
                            + " stops=" + g.stops.map(function(s) { return r(s.o * 100) / 100 }).join(",") : "no handles")
                            + " | fill " + (f ? f.kind + " angle=" + r(f.angle) : "solid") + " selected=" + backend.selectionCount)
            }
            var steps = [
                function() {
                    tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                    backend.newDocument()
                    backend.createShape(0, 100, 100, 400, 250, 0)
                    backend.createShape(0, 500, 100, 700, 300, 0)
                    root.fitPage()
                    backend.clearSelection()
                    root.activeTool = 8
                },
                function() { show("tool on, nothing selected"); drag(150, 175, 350, 175) },
                function() { show("dragged out on the first rectangle (expect linear a=150,175 b=350,175)") },
                function() { drag(350, 175, 350, 230) },
                function() { show("end handle dragged down (expect b=350,230, a unchanged)") },
                function() { tc.mousePress(tool, wx2s(250), wy2s(202.5), Qt.LeftButton, Qt.NoModifier); tc.mouseRelease(tool, wx2s(250), wy2s(202.5), Qt.LeftButton, Qt.NoModifier) },
                function() { show("clicked on the line (expect 3 stops)") },
                function() { drag(250, 202.5, 300, 216.25) },
                function() { show("the middle stop dragged along the line (expect about 0.75)") },
                // QtTest cannot hold Alt through a drag, so the radial case calls the backend with the Alt flag.
                function() { backend.gradientPress(600, 200, 5); backend.gradientDrag(650, 200, 2); backend.gradientDrag(700, 200, 2); backend.gradientRelease() },
                function() { show("Alt-drag on the second rectangle (expect radial, centre 600,200, b=700,200, c=600,300)") },
                function() { tc.mousePress(tool, wx2s(380), wy2s(120), Qt.LeftButton, Qt.NoModifier); tc.mouseRelease(tool, wx2s(380), wy2s(120), Qt.LeftButton, Qt.NoModifier) },
                function() { show("clicked the first rectangle (expect its handles, 3 stops)"); backend.undo() },
                function() { show("undo 1: the second rectangle's radial went (first still selected, unchanged)"); backend.undo() },
                function() { show("undo 2 (expect the stop at 0.505 again)"); backend.undo() },
                function() { show("undo 3 (expect the stop added, still 0.505... or two stops)"); backend.undo() },
                function() { show("undo 4 (expect 2 stops)"); backend.undo() },
                function() { show("undo 5 (expect b=350,175)"); backend.undo() },
                function() { show("undo 6 (expect solid)") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }
        // `oximaroon some.oxm`: the document on the command line opens (the runner passes target/file-test.oxm).
        function openargScript() {
            if (!idle()) return
            var steps = [
                function() { backend.newDocument(); console.log("openargcheck before: args=" + JSON.stringify(Qt.application.arguments.slice(1)) + " objects=" + backend.objectCount) },
                function() { root.openFromCommandLine() },
                function() { console.log("openargcheck after: path='" + backend.filePath + "' objects=" + backend.objectCount + " modified=" + backend.modified + " title='" + root.title + "'") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }
        // Crash recovery, in three runs that share OXIMAROON_RECOVERY_DIR:
        //   recoverycrash   draws three shapes, autosaves and exits without the clean-exit cleanup
        //   recoveryrestore starts after that "crash", sees the dialog, clicks Restore
        //   recoveryclean   draws, autosaves, then exits normally: nothing may be left behind
        function recoveryScript(mode) {
            if (!idle()) return
            function find(item, name) {
                if (item.objectName === name) return item
                for (var i = 0; i < item.children.length; ++i) { var r = find(item.children[i], name); if (r) return r }
                return null
            }
            function click(item) { var c = item.mapToItem(root.contentItem, item.width / 2, item.height / 2); tc.mouseClick(root.contentItem, c.x, c.y, Qt.LeftButton, Qt.NoModifier) }
            function log(what) {
                console.log("recoverycheck " + what + ": objects=" + backend.objectCount + " modified=" + backend.modified
                            + " path='" + backend.filePath + "' entries=" + backend.recoveryEntries())
            }
            var steps = []
            if (mode === "restore") {
                steps = [
                    function() { tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                                 backend.newDocument(); log("fresh document, before the check") },
                    function() { root.checkRecovery() },
                    function() { console.log("recoverycheck dialog opened=" + recoveryDialog.opened + " rows=" + root.recoveryList.length + " (expect 2: one per document)") },
                    function() { click(find(recoveryDialog.contentItem, "recoverRestore")) },
                    function() { log("restored the newest, the second document (expect it in place of the empty one: 1 tab, 1 object)")
                                 console.log("recoverycheck tabs=" + root.tabList.length + " dialog opened=" + recoveryDialog.opened + " (expect true: one entry left)") },
                    function() { click(find(recoveryDialog.contentItem, "recoverRestore")) },
                    function() { log("restored the first (expect 2 tabs, each modified, no entries left, 3 objects shown)")
                                 console.log("recoverycheck tabs=" + root.tabList.map(function(t) { return t.name + ":" + t.modified }).join(",")
                                             + " dialog opened=" + recoveryDialog.opened + " canUndo=" + backend.canUndo) },
                    function() { backend.autosave(true) },
                    function() { log("autosaved the restored document again (expect one entry only after this process exits)") },
                ]
            } else {
                steps = [
                    function() { tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                                 backend.newDocument()
                                 backend.createShape(0, 100, 100, 300, 200, 0)
                                 backend.createShape(1, 350, 100, 500, 200, 0)
                                 backend.createShape(0, 100, 250, 300, 350, 0) },
                    function() { console.log("recoverycheck autosave wrote=" + backend.autosave(true) + " (expect true)") },
                    function() { console.log("recoverycheck autosave again wrote=" + backend.autosave(true) + " (expect false: nothing changed)") },
                    function() { backend.undo(); console.log("recoverycheck after undo wrote=" + backend.autosave(true) + " (expect true)") },
                    function() { backend.redo(); console.log("recoverycheck after redo wrote=" + backend.autosave(true) + " (expect true)") },
                    function() { backend.newDocument(); backend.createShape(1, 100, 100, 200, 180, 0)
                                 console.log("recoverycheck second document: tabs=" + root.tabList.length + " objects=" + backend.objectCount + " (expect 2 tabs, 1 object)") },
                    function() { console.log("recoverycheck autosave of the second wrote=" + backend.autosave(true) + " (expect true)") },
                    function() { backend.switchTab(0) },
                    function() { console.log("recoverycheck back on the first: objects=" + backend.objectCount + " (expect 3)") },
                    function() { root.skipRecoveryClear = (mode === "crash")
                                 console.log("recoverycheck leaving " + (mode === "crash" ? "without" : "with") + " the clean-exit cleanup") },
                ]
            }
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }
        // Key bindings and preferences with real key presses and clicks, in two runs that share the
        // config folder: "a" changes bindings, "b" starts from what "a" stored and resets it.
        function keymapScript(mode) {
            if (!idle()) return
            function find(item, name) {
                if (item.objectName === name) return item
                for (var i = 0; i < item.children.length; ++i) { var r = find(item.children[i], name); if (r) return r }
                return null
            }
            function click(item) { var c = item.mapToItem(root.contentItem, item.width / 2, item.height / 2); tc.mouseClick(root.contentItem, c.x, c.y, Qt.LeftButton, Qt.NoModifier) }
            function seqs() {
                return "rect='" + keys.seq("tool.rect") + "' ellipse='" + keys.seq("tool.ellipse") + "' dup='" + keys.seq("edit.duplicate")
                       + "' copy='" + keys.seq("edit.copy") + "'"
            }
            function log(what) { console.log("keymapcheck " + what + ": tool=" + root.activeTool + " " + seqs()) }
            function pressTool(key) { tool.forceActiveFocus(); tc.keyClick(key) }
            var d = prefsDialog.contentItem
            var steps = []
            if (mode === "a") {
                steps = [
                    function() {
                        tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                        backend.newDocument()
                        var seen = ({}), dup = []
                        for (var i = 0; i < keys.commands.length; ++i) {
                            var c = keys.commands[i]
                            if (c.def === "") continue
                            if (seen[c.def]) dup.push(c.def + " (" + seen[c.def] + ", " + c.id + ")")
                            seen[c.def] = c.id
                        }
                        console.log("keymapcheck commands=" + keys.commands.length + " duplicate defaults=" + JSON.stringify(dup)
                                    + " actCopy=" + actCopy.shortcut + " actDelete=" + actDelete.shortcut + " actZoomIn=" + actZoomIn.shortcut
                                    + " actPrefs=" + actPrefs.shortcut + " stored='" + ui.shortcuts + "'")
                    },
                    function() { root.activeTool = -1; pressTool(Qt.Key_R) },
                    function() { log("pressed R (expect tool 0)"); pressTool(Qt.Key_V) },
                    function() { log("pressed V (expect tool -1)"); actPrefs.trigger() },
                    function() { console.log("keymapcheck dialog opened=" + prefsDialog.opened + " Ctrl+, works by action"); click(find(d, "prefsTabShortcuts")) },
                    function() { var L = find(d, "prefsList")
                                 console.log("keymapcheck list rows=" + L.count + " (all commands, none filtered) delegates=" + L.contentItem.children.length
                                             + " visible=" + L.visible + " height=" + L.height + " tabIndex=" + find(d, "prefsTabShortcuts").checked + " dialogH=" + prefsDialog.height) },
                    function() { find(d, "prefsFilter").text = "rectangle tool" },
                    function() { click(find(d, "key_tool.rect")) },
                    function() { console.log("keymapcheck recording=" + prefsDialog.recording + " button='" + find(d, "key_tool.rect").text + "'"); tc.keyClick(Qt.Key_Q) },
                    function() { log("rect is now Q (expect rect='Q')"); console.log("keymapcheck recording=" + prefsDialog.recording + " stored=" + ui.shortcuts + " button='" + find(d, "key_tool.rect").text + "'"); prefsDialog.close() },
                    function() { root.activeTool = -1; pressTool(Qt.Key_Q) },
                    function() { log("pressed Q (expect tool 0)"); root.activeTool = -1; pressTool(Qt.Key_R) },
                    function() { log("pressed the old R (expect tool -1: it no longer selects Rectangle)"); actPrefs.trigger() },
                    function() { click(find(d, "prefsTabShortcuts")) },
                    function() { find(d, "prefsFilter").text = "ellipse tool" },
                    function() { click(find(d, "key_tool.ellipse")) },
                    function() { tc.keyClick(Qt.Key_Q) },
                    function() { log("Q given to Ellipse (expect ellipse='Q', rect='')"); console.log("keymapcheck notice='" + prefsDialog.notice + "'") },
                    function() { find(d, "prefsFilter").text = "copy" },
                    function() { click(find(d, "key_edit.copy")) },
                    function() { tc.keyClick(Qt.Key_Escape) },
                    function() { log("Esc while recording (expect copy unchanged, recording='" + prefsDialog.recording + "')"); find(d, "prefsFilter").text = "duplicate" },
                    function() { click(find(d, "key_edit.duplicate")) },
                    function() { tc.keyClick(Qt.Key_J, Qt.ControlModifier | Qt.AltModifier) },
                    function() { log("Ctrl+Alt+J for Duplicate (expect dup='Ctrl+Alt+J')"); console.log("keymapcheck actDuplicate.shortcut=" + actDuplicate.shortcut) },
                    function() { find(d, "prefsFilter").text = "copy" },
                    function() { click(find(d, "key_edit.copy")) },
                    function() { tc.keyClick(Qt.Key_Shift) },
                    function() { console.log("keymapcheck after Shift alone: recording=" + prefsDialog.recording + " (expect still on edit.copy)"); tc.keyClick(Qt.Key_Escape) },
                    function() { click(find(d, "clear_edit.copy")) },
                    function() { log("cleared Copy (expect copy='')"); click(find(d, "reset_edit.copy")) },
                    function() { log("reset Copy (expect copy='Ctrl+C')"); prefsDialog.close() },
                    function() { console.log("keymapcheck tooltips: rect='" + dock.keyHint({ tool: 0, key: "R" }) + "' ellipse='" + dock.keyHint({ tool: 1, key: "E" }) + "' select='" + dock.keyHint({ tool: -1, key: "V" }) + "'")
                                 console.log("keymapcheck stored=" + ui.shortcuts) },
                    function() { actPrefs.trigger() },
                    function() { click(find(d, "prefsTabShortcuts")) },
                    function() { find(d, "prefsFilter").text = "ellipse" },
                    function() { console.log("keymapcheck filter 'ellipse' rows=" + find(d, "prefsList").count); find(d, "prefsFilter").text = "ctrl+alt+j" },
                    function() { console.log("keymapcheck filter by key rows=" + find(d, "prefsList").count); find(d, "prefsFilter").text = "" },
                ]
            } else {
                steps = [
                    function() {
                        tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                        backend.newDocument()
                        log("started from the stored settings (expect rect='' ellipse='Q' dup='Ctrl+Alt+J')")
                        console.log("keymapcheck stored=" + ui.shortcuts + " actDuplicate=" + actDuplicate.shortcut)
                    },
                    function() { root.activeTool = -1; pressTool(Qt.Key_Q) },
                    function() { log("pressed Q (expect tool 1, Ellipse, after the restart)"); actPrefs.trigger() },
                    function() { click(find(d, "prefsTabShortcuts")) },
                    function() { find(d, "prefsFilter").text = "" },
                    function() { click(find(d, "prefsResetAll")) },
                    function() { log("Reset all (expect defaults)"); console.log("keymapcheck stored=" + ui.shortcuts + " actDuplicate=" + actDuplicate.shortcut) },
                    function() { click(find(d, "prefsTabGeneral")) },
                    function() { console.log("keymapcheck autosave=" + ui.autosave + " timer running=" + autosaveTimer.running + " interval=" + autosaveTimer.interval); click(find(d, "prefsAutosave")) },
                    function() { console.log("keymapcheck unticked: autosave=" + ui.autosave + " timer running=" + autosaveTimer.running); find(d, "prefsAutosaveSeconds").value = 20; find(d, "prefsAutosaveSeconds").valueModified() },
                    function() { console.log("keymapcheck seconds=" + ui.autosaveSeconds + " interval=" + autosaveTimer.interval); click(find(d, "prefsAutosave")) },
                    function() { console.log("keymapcheck ticked again: autosave=" + ui.autosave + " timer running=" + autosaveTimer.running)
                                 find(d, "prefsAutosaveSeconds").value = 3; find(d, "prefsAutosaveSeconds").valueModified() },
                    function() { var cb = find(d, "prefsToolbarSide"); cb.currentIndex = 2; cb.activated(2) },
                    function() { console.log("keymapcheck toolbar side=" + ui.toolbarSide + " dock side=" + dock.side); var cb = find(d, "prefsToolbarSide"); cb.currentIndex = 0; cb.activated(0) },
                    function() { console.log("keymapcheck toolbar side=" + ui.toolbarSide); prefsDialog.close() },
                ]
            }
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("s" + n, null, n < steps.length - 1)
            }
        }
        // Tab and F11 with real key presses: everything hides and comes back, the canvas takes the freed
        // space, tool keys and drawing still work while hidden, Tab stays a plain key while text is being
        // typed, and the frames during the animation keep their pace.
        property var swaps: []   // frame-swap times, for the pacing check
        property var dockTrace: []   // the dock's x and y on every frame, for the slide check
        function tabScript() {
            if (!idle()) return
            var tl = canvas.width, th = canvas.height
            function state() {
                return "hidden=" + root.chromeHidden + " dock=" + (dock.visible ? "on" : "off") + " snap=" + (pill.visible ? "on" : "off")
                       + " canvas=" + Math.round(canvas.width) + "x" + Math.round(canvas.height) + " window=" + root.width + "x" + root.height
            }
            function log(what) { console.log("tabcheck " + what + ": " + state() + " tool=" + root.activeTool + " objects=" + backend.objectCount) }
            function drag(x0, y0, x1, y1) {
                tc.mousePress(tool, x0, y0, Qt.LeftButton, Qt.NoModifier)
                for (var i = 1; i <= 10; i++)
                    tc.mouseMove(tool, x0 + (x1 - x0) * i / 10, y0 + (y1 - y0) * i / 10, 0, Qt.LeftButton)
                tc.mouseRelease(tool, x1, y1, Qt.LeftButton, Qt.NoModifier)
            }
            function animating() { return root.chromeHidden ? dock.visible : dock.opacity < 0.99 }
            // Re-run this step on the next tick while something is still sliding.
            function settle() { if (animating() && stash[0]++ < 80) stage -= 2 }
            function pacing(what) {
                var t = swaps.slice(stash[1]), d = []
                for (var i = 1; i < t.length; i++) d.push(t[i] - t[i - 1])
                d.sort(function(a, b) { return a - b })
                // Only the frames where the dock can be seen count: while it is hidden its resting place
                // may change at once (the canvas resizes), and nobody sees that.
                var started = stash[2]
                var tr = dockTrace.filter(function(q) { return q[0] >= started && q[3] }), xs = tr.map(function(q) { return q[1] }), ys = tr.map(function(q) { return q[2] })
                var mono = true
                for (var k = 1; k < xs.length; k++) if (Math.abs(xs[k] - xs[0]) < Math.abs(xs[k - 1] - xs[0]) - 0.01 && what.indexOf("showing") >= 0 && xs[k] < xs[k - 1]) mono = false
                console.log("tabcheck " + what + " dock slide, visible frames only: " + tr.length + " frames, x " + Math.round(xs[0]) + " -> " + Math.round(xs[xs.length - 1])
                            + ", y spread = " + (ys.length ? (Math.max.apply(null, ys) - Math.min.apply(null, ys)).toFixed(2) : "n/a") + " px (expect 0: it only slides sideways)")
                console.log("tabcheck " + what + ": " + t.length + " frames in " + (Date.now() - stash[2]) + " ms, interval p50="
                            + (d.length ? d[Math.floor(d.length / 2)] : 0) + " p95=" + (d.length ? d[Math.floor(d.length * 0.95)] : 0) + " max=" + (d.length ? d[d.length - 1] : 0) + " ms")
            }
            function press(k) { stash = [0, swaps.length, Date.now()]; tc.keyClick(k, Qt.NoModifier) }
            // Press Tab with the scenario's own timer paused, so no screenshot grab can land inside the
            // measured window: only the animation and its frames are timed. Resumes 700 ms later.
            function measured(what) {
                stash = [0, swaps.length, Date.now()]
                running = false
                tc.keyClick(Qt.Key_Tab, Qt.NoModifier)
                var t = Qt.createQmlObject('import QtQuick; Timer { interval: 700; running: true; repeat: false }', root, "pace")
                t.triggered.connect(function() { pacing(what); running = true; t.destroy() })
            }
            var steps = [
                function() { tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                             root.frameSwapped.connect(function() { swaps.push(Date.now()); dockTrace.push([Date.now(), dock.x, dock.y, dock.visible]) })
                             backend.newDocument(); root.activeTool = 0 },
                function() { drag(tl * 0.30, th * 0.25, tl * 0.60, th * 0.55); root.activeTool = -1; log("start, one rectangle (expect all on)") },
                function() { measured("hiding, no screenshot in the window") },
                function() { settle() },
                function() { log("after Tab (expect hidden, dock/snap off, canvas as big as the window)") },
                function() { tc.keyClick(Qt.Key_R); drag(tl * 0.65, th * 0.3, tl * 0.9, th * 0.6) },
                function() { log("R then a drag while hidden (expect tool=0, objects=2)"); root.activeTool = -1 },
                function() { measured("showing, no screenshot in the window") },
                function() { settle() },
                function() { log("after Tab again (expect all on)") },
                function() { root.activeTool = 7; tc.mouseClick(tool, tl * 0.3, th * 0.75, Qt.LeftButton, Qt.NoModifier) },
                function() { tc.keyClick(Qt.Key_A); console.log("tabcheck typing: textEditing=" + backend.textEditing) },
                function() { tc.keyClick(Qt.Key_Tab); log("Tab while typing text (expect hidden=false: Tab is an ordinary key there)") },
                function() { tc.keyClick(Qt.Key_Escape); root.activeTool = -1 },
                function() { root.visibility = Window.Maximized },
                function() { console.log("tabcheck maximised: visibility=" + root.visibility + " (Maximized=" + Window.Maximized + ")"); tc.keyClick(Qt.Key_F11) },
                function() { console.log("tabcheck F11 from maximised: visibility=" + root.visibility + " (FullScreen=" + Window.FullScreen + ")"); tc.keyClick(Qt.Key_F11) },
                function() { console.log("tabcheck F11 again, expect back to maximised: visibility=" + root.visibility + " (Maximized=" + Window.Maximized + ")"); root.visibility = Window.Windowed },
                function() { tc.keyClick(Qt.Key_F11) },
                function() { tc.keyClick(Qt.Key_F11) },
                function() { console.log("tabcheck F11 twice from windowed: visibility=" + root.visibility + " (Windowed=" + Window.Windowed + ")") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("t" + n, null, n < steps.length - 1)
            }
        }
        // The tool dock, with real mouse events: every button, a click on the pill's own background (which
        // must not draw), hover growth, and the four placements, each with a frame saved. The setting is
        // left on "bottom" so a second run can show that it was kept.
        function dockScript() {
            if (!idle()) return
            var tl = canvas.width, th = canvas.height
            function log(what) {
                console.log("dockcheck " + what + ": tool=" + root.activeTool + " side=" + ui.toolbarSide + " objects=" + backend.objectCount
                            + " dock=(" + Math.round(dock.x) + "," + Math.round(dock.y) + " " + Math.round(dock.width) + "x" + Math.round(dock.height) + ")"
                            + " canvas=" + Math.round(canvas.width) + "x" + Math.round(canvas.height))
            }
            function find(item, name) {
                if (item.objectName === name) return item
                for (var i = 0; i < item.children.length; ++i) { var r = find(item.children[i], name); if (r) return r }
                return null
            }
            function clickTool(t) { var b = find(dock, "tool" + t); tc.mouseClick(b, b.width / 2, b.height / 2, Qt.LeftButton, Qt.NoModifier) }
            function drag(x0, y0, x1, y1) {
                tc.mousePress(tool, x0, y0, Qt.LeftButton, Qt.NoModifier)
                for (var i = 1; i <= 10; i++)
                    tc.mouseMove(tool, x0 + (x1 - x0) * i / 10, y0 + (y1 - y0) * i / 10, 0, Qt.LeftButton)
                tc.mouseRelease(tool, x1, y1, Qt.LeftButton, Qt.NoModifier)
            }
            var order = [-1, 0, 1, 2, 5, 6, 7, 3, 4]
            var steps = [
                function() { tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                             backend.newDocument(); log("start (side as kept from any earlier run)") },
                // Hover with moves only (no clicks yet): onto Line, then onto Pen, then well away.
                function() { var b = find(dock, "tool2"); tc.mouseMove(b, b.width / 2, b.height / 2) },
                function() { },
                function() { var g = []; for (var i = 0; i < order.length; i++) g.push(order[i] + "=" + find(dock, "tool" + order[i]).grow.toFixed(2))
                             console.log("dockcheck pointer on Line: " + g.join(" ") + " (expect only 2=1.16)") },
                function() { var b = find(dock, "tool5"); tc.mouseMove(b, b.width / 2, b.height / 2) },
                function() { },
                function() { var g = []; for (var i = 0; i < order.length; i++) g.push(order[i] + "=" + find(dock, "tool" + order[i]).grow.toFixed(2))
                             console.log("dockcheck pointer moved on to Pen: " + g.join(" ") + " (expect only 5=1.16)") },
                function() { tc.mouseMove(canvas, tl * 0.6, th * 0.5) },
                function() { },
                function() { var g = []; for (var i = 0; i < order.length; i++) g.push(order[i] + "=" + find(dock, "tool" + order[i]).grow.toFixed(2))
                             console.log("dockcheck pointer well away: " + g.join(" ") + " (expect all 1.00)") },
                function() { var got = []
                             for (var i = 0; i < order.length; i++) { clickTool(order[i]); got.push(root.activeTool) }
                             console.log("dockcheck clicked the nine buttons, tool after each: " + got.join(",") + " (expect " + order.join(",") + ")") },
                function() { clickTool(0); drag(tl * 0.45, th * 0.3, tl * 0.75, th * 0.6); log("rectangle tool picked in the dock, one rectangle drawn (expect objects=1)") },
                function() { tc.mouseMove(canvas, tl * 0.6, th * 0.8) },       // away from the dock before the next click
                function() { var x = dock.x + dock.width / 2, y = dock.y + 4     // 4 px in: the pill's padding, outside every button
                             tc.mouseClick(canvas, x, y, Qt.LeftButton, Qt.NoModifier); log("clicked the pill's padding with the rectangle tool (expect tool=0, objects still 1)") },
                function() { tc.mouseMove(canvas, tl * 0.6, th * 0.8); ui.toolbarSide = "right"; root.activeTool = -1 },
                function() { log("side right") },
                function() { ui.toolbarSide = "top" },
                function() { log("side top") },
                function() { ui.toolbarSide = "bottom" },
                function() { log("side bottom (left as the setting for the next run)") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { root.closeConfirmed = true; Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true
                save("k" + n, null, n < steps.length - 1)
            }
        }
        // Stacking order with real key presses. Three overlapping rectangles (red, green, blue, drawn
        // in that order, each pair overlapping where the third does not reach, so every stacking
        // order paints different pixels); then Ctrl+B / Ctrl+F / Ctrl+Shift+B / Ctrl+Shift+F on the blue one. The frames
        // saved after each press must show the change, and going forward again must give back the same
        // pixels as the start.
        function arrangeScript() {
            if (!idle()) return
            var tl = canvas.width, th = canvas.height
            function log(what) {
                console.log("arrangecheck " + what + ": objects=" + backend.objectCount + " selected=" + backend.selectionCount
                            + " status='" + root.pathOpStatus + "'")
            }
            function drag(x0, y0, x1, y1) {
                tc.mousePress(tool, x0, y0, Qt.LeftButton, Qt.NoModifier)
                for (var i = 1; i <= 10; i++)
                    tc.mouseMove(tool, x0 + (x1 - x0) * i / 10, y0 + (y1 - y0) * i / 10, 0, Qt.LeftButton)
                tc.mouseRelease(tool, x1, y1, Qt.LeftButton, Qt.NoModifier)
            }
            function key(k, mods) { tc.keyClick(k, mods) }
            var C = Qt.ControlModifier, CS = Qt.ControlModifier | Qt.ShiftModifier
            // [what to do, name of the frame saved afterwards]
            var steps = [
                function() { tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                             backend.newDocument(); root.activeTool = 0 },
                function() { drag(tl * 0.20, th * 0.20, tl * 0.50, th * 0.50); backend.setFill("#e53935", true) },
                function() { drag(tl * 0.40, th * 0.20, tl * 0.70, th * 0.50); backend.setFill("#43a047", true) },
                function() { drag(tl * 0.30, th * 0.40, tl * 0.60, th * 0.70); backend.setFill("#1e88e5", true)
                             root.activeTool = -1; log("three drawn, blue selected on top") },
                function() { key(Qt.Key_B, C);  log("Ctrl+B (blue to the back)") },
                function() { key(Qt.Key_F, C);  log("Ctrl+F (blue to the front)") },
                function() { key(Qt.Key_B, CS); log("Ctrl+Shift+B (blue one step down)") },
                function() { key(Qt.Key_F, CS); log("Ctrl+Shift+F (blue one step up)") },
                function() { key(Qt.Key_F, C);  log("Ctrl+F again (already in front: nothing to do)") },
                function() { backend.undo(); log("undo (blue back one step down)") },
                function() { backend.undo(); log("undo (blue at the front again before that)") },
            ]
            if (stage % 2 === 0) {
                var i = stage / 2
                if (i >= steps.length) { Qt.quit(); return }
                steps[i]()
                stage++
            } else {
                var n = (stage - 1) / 2
                stage++
                if (n === steps.length - 1) root.closeConfirmed = true   // the document is modified; quit without asking
                save("s" + n, null, n < steps.length - 1)
            }
        }
        // a corner handle dragged to scale what was drawn (it must not draw a second rectangle).
        property var tc: null
        property var stash: [0, 0]     // a position carried from one scripted step to the next
        function cornersScript() {
            if (!idle()) return
            var tl = canvas.width, th = canvas.height
            function log(what) {
                console.log("cornercheck " + what + ": objects=" + backend.objectCount + " selected=" + backend.selectionCount
                            + " rect=" + backend.rectSelected + " radius=" + backend.cornerRadius
                            + " new=" + backend.newCornerRadius + " selW=" + backend.selW.toFixed(1) + " selH=" + backend.selH.toFixed(1))
            }
            function drag(x0, y0, x1, y1) {
                tc.mousePress(tool, x0, y0, Qt.LeftButton, Qt.NoModifier)
                for (var i = 1; i <= 10; i++)
                    tc.mouseMove(tool, x0 + (x1 - x0) * i / 10, y0 + (y1 - y0) * i / 10, 0, Qt.LeftButton)
                tc.mouseRelease(tool, x1, y1, Qt.LeftButton, Qt.NoModifier)
            }
            if (stage === 0) {
                tc = Qt.createQmlObject('import QtQuick; import QtTest; TestCase { when: false }', root, "tc")
                backend.newDocument()
                stage = 1
                save("before", null, true)
            } else if (stage === 1) {
                backend.applyCornerRadius(24)
                log("radius set with nothing selected (expect new=24, nothing drawn)")
                root.activeTool = 0
                drag(tl * 0.25, th * 0.3, tl * 0.55, th * 0.6)
                log("drew with the mouse (expect 1 object, a rectangle, radius 24)")
                stage = 2
            } else if (stage === 2) {
                stage = 3
                save("drawn", function() {
                    // The bottom right handle sits at the corner of the selection box.
                    var hx = (backend.selX + backend.selW) * canvas.scale - canvas.panX / canvas.dpr
                    var hy = (backend.selY + backend.selH) * canvas.scale - canvas.panY / canvas.dpr
                    var w0 = backend.selW
                    drag(hx, hy, hx + 90, hy + 50)
                    log("dragged the corner handle with the rectangle tool still active (expect 1 object, selW grown from "
                        + w0.toFixed(1) + " by about " + (90 / canvas.scale).toFixed(1) + ")")
                    // Hold a corner drag half way: the rectangle itself is being resized (live), its radius
                    // kept, with no stretched layer. Then abort it, as a second finger would: all restored.
                    var sw0 = backend.selW, sh0 = backend.selH
                    var cx = (backend.selX + backend.selW) * canvas.scale - canvas.panX / canvas.dpr
                    var cy = (backend.selY + backend.selH) * canvas.scale - canvas.panY / canvas.dpr
                    tc.mousePress(tool, cx, cy, Qt.LeftButton, Qt.NoModifier)
                    for (var q = 1; q <= 10; q++) tc.mouseMove(tool, cx + 6 * q, cy + 4 * q, 0, Qt.LeftButton)
                    log("mid-drag, held (expect live=true, selW " + sw0.toFixed(1) + " -> about " + (sw0 + 60 / canvas.scale).toFixed(1)
                        + ", radius kept) live=" + backend.liveResize)
                    tool.abortGesture()
                    tc.mouseRelease(tool, cx + 60, cy + 40, Qt.LeftButton, Qt.NoModifier)
                    log("after the abort (expect live=false, selW " + sw0.toFixed(1) + " selH " + sh0.toFixed(1) + ") live=" + backend.liveResize)
                    // The yellow handle on the top edge sets the corner radius; the pointer's drift off the edge is ignored.
                    var r0 = backend.cornerRadius
                    var hp = JSON.parse(backend.radiusHandle(canvas.scale))
                    var rx = hp[0] * canvas.scale - canvas.panX / canvas.dpr
                    var ry = hp[1] * canvas.scale - canvas.panY / canvas.dpr
                    drag(rx, ry, rx + 30, ry + 6)
                    log("dragged the radius handle 30 px right (expect radius " + r0.toFixed(1) + " + " + (30 / canvas.scale).toFixed(1) + "), size kept")
                    // Away from the handles the rectangle tool still draws.
                    drag(tl * 0.08, th * 0.72, tl * 0.2, th * 0.9)
                    log("dragged on empty canvas (expect a second object, selected, radius 24)")
                    backend.applyCornerRadius(40)
                    log("radius 40 on the selection (the new rectangle)")
                })
            } else if (stage === 3) {
                stage = 4
                save("scaled", function() {
                    var n = 0
                    while (backend.canUndo && n < 10) { backend.undo(); n++ }
                    log("after " + n + " undos (expect 5: draw, scale, radius drag, draw, radius; empty) modified=" + backend.modified)
                })
            } else if (stage === 4) {
                stage = 5
                save("undone", null)
            }
        }

        // Text: type point text, restyle it, make area text by dragging, edit with the keyboard and
        // the mouse, then undo everything and check the picture is exactly as it started.
        // Double and triple clicks in text, and empty text being destroyed. Several presses inside one
        // call are well within the double-click time, like fast clicks.
        function textselScript() {
            if (!idle()) return
            function X(f) { return canvas.worldX(canvas.width * f) }
            function Y(f) { return canvas.worldY(canvas.height * f) }
            var tol = 4 / canvas.scale
            function sel() { return JSON.stringify(backend.textSelectedText()) }
            function click(x, y, n) {
                for (var i = 0; i < n; i++) { backend.textPress(x, y, tol, 0); backend.textEnd(x, y, false) }
            }
            if (stage === 0) {
                stage = 1
                save("before", null, true)
            } else if (stage === 1) {
                var n0 = backend.objectCount
                root.activeTool = 7
                backend.textPress(X(0.1), Y(0.3), tol, 0); backend.textEnd(X(0.1), Y(0.3), false)
                backend.textKey(0, "alpha beta gamma delta", 0)
                backend.textExit()
                var x0 = X(0.1)
                // The text starts at x0; scan to find where each word lies (3 clicks, 3 spots).
                var out = []
                for (var dx = 6; dx <= 300; dx += 6) {
                    click(x0 + dx, Y(0.3) - 6, 2)
                    var w = backend.textSelectedText()
                    if (out.length === 0 || out[out.length - 1] !== w) out.push(w)
                    backend.textExit()
                }
                console.log("textselcheck words met by double clicks while scanning right: " + JSON.stringify(out) + " (expect each word whole, no spaces)")
                click(x0 + 60, Y(0.3) - 6, 1)
                console.log("textselcheck single click: selected=" + sel() + " (expect empty)")
                click(x0 + 60, Y(0.3) - 6, 1)
                console.log("textselcheck a second quick click: selected=" + sel() + " (expect one word)")
                click(x0 + 60, Y(0.3) - 6, 1)
                console.log("textselcheck a third quick click: selected=" + sel() + " (expect the whole text)")
                click(x0 + 200, Y(0.3) - 6, 1)
                console.log("textselcheck a click far away starts over: selected=" + sel() + " (expect empty)")
                // A double click with the Select tool starts editing and selects the word.
                backend.textExit()
                root.activeTool = -1
                backend.textBeginAt(x0 + 60, Y(0.3) - 6, tol)
                console.log("textselcheck Select-tool double click: selected=" + sel() + " editing=" + backend.textEditing + " (expect one word, editing)")
                click(x0 + 60, Y(0.3) - 6, 1)
                console.log("textselcheck one more quick press then: selected=" + sel() + " (expect the whole text)")
                backend.textExit()
                console.log("textselcheck objects after all that: " + backend.objectCount + " (expect " + (n0 + 1) + ")")
                stage = 2
            } else if (stage === 2) {
                stage = 3
                save("sel", function() {
                    // Empty text: type then delete everything, and leave. The object goes, and so does the typing
                    // from the undo history.
                    root.activeTool = 7
                    var n1 = backend.objectCount, u1 = backend.canUndo
                    backend.textPress(X(0.1), Y(0.6), tol, 0); backend.textEnd(X(0.1), Y(0.6), false)
                    backend.textKey(0, "oops", 0)
                    var during = backend.objectCount
                    for (var i = 0; i < 4; i++) backend.textKey(1, "", 0)   // backspace
                    console.log("textselcheck emptied while editing: objects=" + backend.objectCount + " (expect " + during + ", still there)")
                    backend.textExit()
                    console.log("textselcheck after leaving: objects=" + backend.objectCount + " (expect " + n1 + ") selected=" + backend.selectionCount + " (expect 0)")
                    // A click that never typed leaves nothing either.
                    backend.textPress(X(0.1), Y(0.7), tol, 0); backend.textEnd(X(0.1), Y(0.7), false)
                    backend.textExit()
                    console.log("textselcheck click and leave: objects=" + backend.objectCount + " (expect " + n1 + ")")
                    // Existing text emptied: comes back with one undo.
                    backend.textPress(x0b(), Y(0.3) - 6, tol, 0); backend.textEnd(x0b(), Y(0.3) - 6, false)
                    backend.textKey(14, "", 0)
                    backend.textKey(1, "", 0)
                    backend.textExit()
                    console.log("textselcheck emptied the existing text and left: objects=" + backend.objectCount + " (expect " + (n1 - 1) + ")")
                    backend.undo()
                    console.log("textselcheck one undo: objects=" + backend.objectCount + " (expect " + n1 + ")")
                    function x0b() { return X(0.1) + 20 }
                })
            } else if (stage === 3) {
                stage = 4
                root.closeConfirmed = true     // the document is modified; quitting must not ask
                save("after", null)
            }
        }

        function textScript() {
            if (!idle()) return
            function X(f) { return canvas.worldX(canvas.width * f) }
            function Y(f) { return canvas.worldY(canvas.height * f) }
            var tol = 4 / canvas.scale
            function log(what) {
                console.log("textcheck " + what + ": objects=" + backend.objectCount + " selected=" + backend.selectionCount
                            + " editing=" + backend.textEditing + " canUndo=" + backend.canUndo)
            }
            if (stage === 0) {
                stage = 1
                save("before", null, true)
            } else if (stage === 1) {
                var n0 = backend.objectCount
                root.activeTool = 7
                var r = backend.textPress(X(0.1), Y(0.3), tol, 0)
                backend.textEnd(X(0.1), Y(0.3), false)
                log("clicked (mode " + r + ", nothing typed yet, expect objects unchanged " + n0 + ")")
                backend.textKey(0, "Hello, ", 0)
                backend.textKey(0, "Zara", 0)
                backend.textKey(13, "", 0)
                backend.textKey(0, "office fi ffi AV To", 0)
                log("typed point text (expect +1)")
                backend.textKey(14, "", 0)
                console.log("textcheck selected text: " + JSON.stringify(backend.textSelectedText()) + " selection svg " + (backend.textSelection !== "" ? "drawn" : "MISSING"))
                backend.textKey(12, "", 0)
                backend.textSetStyle(JSON.stringify({ size: 44, weight: 700, align: "center" }))
                console.log("textcheck style: " + backend.textStyle)
                stage = 2
            } else if (stage === 2) {
                stage = 3
                save("typed", function() {
                    backend.textExit()
                    var r2 = backend.textPress(X(0.55), Y(0.2), tol, 0)
                    backend.textDrag(X(0.9), Y(0.45))
                    backend.textEnd(X(0.9), Y(0.45), true)
                    backend.textSetStyle(JSON.stringify({ size: 22, weight: 400, align: "start", italic: true }))
                    backend.textKey(0, "Area text wraps inside the box that was dragged out, however long the sentence runs.", 0)
                    log("area text (mode " + r2 + ", expect +1 more)")
                }, false, null)
            } else if (stage === 3) {
                stage = 4
                save("area", function() {
                    // Click into the first text, select the word "Zara" with Shift+Right, replace it.
                    backend.textExit()
                    var hit = backend.textPress(X(0.1) + 40, Y(0.3) + 5, tol, 0)
                    backend.textEnd(X(0.1) + 40, Y(0.3) + 5, false)
                    backend.textKey(11, "", 0)                       // text start
                    for (var i = 0; i < 7; i++) backend.textKey(4, "", 0)
                    for (var j = 0; j < 4; j++) backend.textKey(4, "", 1)
                    console.log("textcheck selecting: " + JSON.stringify(backend.textSelectedText()) + " (click returned " + hit + ")")
                    backend.textKey(0, "World", 0)
                    log("replaced")
                })
            } else if (stage === 4) {
                stage = 5
                save("edited", function() {
                    root.activeTool = -1
                    // Four steps: point text (creation and typing), its restyle, the area text, the replace.
                    for (var n = 0; n < 4; n++) backend.undo()
                    console.log("textcheck undid " + n + " steps, modified=" + backend.modified)
                    log("after undo")
                })
            } else if (stage === 5) {
                stage = 6
                save("undone", null)
            }
        }

        // Layers: add, draw on the new one, hide and show the demo layer, reorder, rename,
        // then undo all six edits and check the picture is exactly as it started.
        function layersScript() {
            if (!idle()) return
            function layers() { return JSON.parse(backend.layersJson) }
            if (stage === 0) {
                stage = 1
                console.log("layercheck start: " + backend.layersJson)
                save("before", null, true)
            } else if (stage === 1) {
                var base = layers()[0].id
                backend.addLayer()
                var top = layers()[0]
                console.log("layercheck added: " + backend.layersJson)
                backend.createShape(1, canvas.worldX(canvas.width * 0.2), canvas.worldY(canvas.height * 0.2),
                                    canvas.worldX(canvas.width * 0.7), canvas.worldY(canvas.height * 0.7), 0)
                console.log("layercheck drew on the new (active) layer: " + backend.layersJson)
                backend.setLayerVisible(base, false)
                console.log("layercheck hid the demo layer: " + backend.layersJson + " objects=" + backend.objectCount)
                stage = 2
            } else if (stage === 2) {
                stage = 3
                save("hidden", function() {
                    var ls = layers()
                    var base2 = ls[ls.length - 1].id, top2 = ls[0].id
                    backend.setLayerVisible(base2, true)
                    backend.moveLayer(top2, -1)               // the new layer goes under the demo layer
                    backend.renameLayer(top2, "  Sketch  ")
                    console.log("layercheck shown, reordered and renamed: " + backend.layersJson)
                }, false, null)
            } else if (stage === 3) {
                stage = 4
                save("reordered", function() {
                    for (var i = 0; i < 6; i++) backend.undo()
                    console.log("layercheck after 6 undos: " + backend.layersJson + " modified=" + backend.modified)
                })
            } else if (stage === 4) {
                stage = 5
                save("undone", null)
            }
        }

        // Recolour the selection the way a slider drag does (many edits in a row), check it
        // undoes as one step.
        function styleScript() {
            if (!idle()) return
            if (stage === 0) {
                backend.marquee(canvas.worldX(canvas.width * 0.3), canvas.worldY(canvas.height * 0.3),
                                canvas.worldX(canvas.width * 0.5), canvas.worldY(canvas.height * 0.5), false, false)
                stage = 1
            } else if (stage === 1) {
                console.log("stylecheck before: fill=" + backend.styleFill + " on=" + backend.styleFillOn
                            + " stroke=" + backend.styleStroke + " on=" + backend.styleStrokeOn
                            + " width=" + backend.styleStrokeWidth + " selected=" + backend.selectionCount)
                stage = 2
                save("before", null, true)
            } else if (stage === 2) {
                // A 24-step drag across the colour square.
                for (var i = 0; i <= 24; i++) {
                    var c = Qt.hsva(i / 30, 0.4 + i * 0.02, 0.9, 1)
                    backend.setFill(String(c), true)
                }
                backend.setStroke("#cc0033", true)
                backend.setStrokeWidth(3)
                backend.setStrokeWidth(5)
                console.log("stylecheck after: fill=" + backend.styleFill + " stroke=" + backend.styleStroke
                            + " width=" + backend.styleStrokeWidth)
                stage = 3
            } else if (stage === 3) {
                stage = 4
                save("panel", function() {
                    save("after", function() {
                        backend.undo(); backend.undo(); backend.undo()
                        console.log("stylecheck after 3 undos (fill run, stroke colour, width run): fill=" + backend.styleFill
                                    + " stroke=" + backend.styleStroke + " strokeOn=" + backend.styleStrokeOn
                                    + " width=" + backend.styleStrokeWidth + " canUndo=" + backend.canUndo)
                    }, false, null)
                }, false, null)
            } else if (stage === 4) {
                stage = 5
                save("undone", null)
            }
        }

        // Save, edit, undo, new, reopen: the file round trip and the modified flag.
        function fileScript() {
            if (!idle()) return
            var path = "target/file-test.oxm"
            if (stage === 0) {
                stage = 1
                save("before", null, true)
            } else if (stage === 1) {
                console.log("filecheck start: objects=" + backend.objectCount + " modified=" + backend.modified)
                var err = backend.saveFile(path)
                console.log("filecheck saved: err='" + err + "' modified=" + backend.modified + " filePath=" + backend.filePath)
                backend.createShape(0, canvas.worldX(100), canvas.worldY(100), canvas.worldX(200), canvas.worldY(200), 0)
                console.log("filecheck after edit: objects=" + backend.objectCount + " modified=" + backend.modified)
                backend.undo()
                console.log("filecheck after undo back to the saved point: modified=" + backend.modified)
                backend.createShape(0, canvas.worldX(100), canvas.worldY(100), canvas.worldX(200), canvas.worldY(200), 0)
                backend.undo()
                backend.createShape(1, canvas.worldX(300), canvas.worldY(300), canvas.worldX(400), canvas.worldY(400), 0)
                backend.undo()
                console.log("filecheck after edit+undo+different edit+undo: modified=" + backend.modified)
                stage = 2
            } else if (stage === 2) {
                backend.newDocument()
                console.log("filecheck new: objects=" + backend.objectCount + " modified=" + backend.modified + " filePath='" + backend.filePath + "'")
                stage = 3
            } else if (stage === 3) {
                console.log("filecheck open missing: '" + backend.openFile("target/nope.oxm") + "'")
                console.log("filecheck open non-oximaroon: '" + backend.openFile("Cargo.toml") + "'")
                console.log("filecheck still empty after failed opens: objects=" + backend.objectCount)
                var e2 = backend.openFile(path)
                console.log("filecheck reopened: err='" + e2 + "' objects=" + backend.objectCount + " modified=" + backend.modified)
                stage = 4
            } else if (stage === 4) {
                stage = 5
                save("after", null)
            }
        }

        // Zoom to the selection, then to everything, then 100%, checking what fits where.
        function fitScript() {
            function view() {
                var s = canvas.scale, ox = canvas.panX / canvas.dpr, oy = canvas.panY / canvas.dpr
                return "zoom=" + canvas.zoomIndex + " scale=" + s.toFixed(3)
                    + " sel on screen x " + (backend.selX * s - ox).toFixed(1) + ".." + ((backend.selX + backend.selW) * s - ox).toFixed(1)
                    + " of " + canvas.width + ", y " + (backend.selY * s - oy).toFixed(1) + ".." + ((backend.selY + backend.selH) * s - oy).toFixed(1)
                    + " of " + canvas.height
            }
            if (!idle()) return
            if (stage === 0) {
                backend.marquee(canvas.worldX(canvas.width * 0.3), canvas.worldY(canvas.height * 0.3),
                                canvas.worldX(canvas.width * 0.5), canvas.worldY(canvas.height * 0.5), false, false)
                console.log("fitcheck start: " + view())
                root.zoomSelection()
                stage = 1
            } else if (stage === 1) {
                console.log("fitcheck zoom-to-selection: " + view())
                stage = 2
                save("selection", function() { root.fitAll() })
            } else if (stage === 2) {
                var r = backend.contentBounds()
                var s2 = canvas.scale, ox2 = canvas.panX / canvas.dpr, oy2 = canvas.panY / canvas.dpr
                console.log("fitcheck fit-all: content " + (r.x * s2 - ox2).toFixed(1) + ".." + ((r.x + r.width) * s2 - ox2).toFixed(1)
                            + " of " + canvas.width + ", y " + (r.y * s2 - oy2).toFixed(1) + ".." + ((r.y + r.height) * s2 - oy2).toFixed(1)
                            + " of " + canvas.height + " zoom=" + canvas.zoomIndex)
                stage = 3
                save("all", function() { root.actualSize() })
            } else if (stage === 3) {
                console.log("fitcheck 100%: zoom=" + canvas.zoomIndex + " scale=" + canvas.scale)
                stage = 4
                save("actual", null)
            }
        }

        // Drag a selection so it lands 1.5 px off a grid line and check it snaps onto it.
        function snapScript() {
            if (stage === 0) {
                if (!idle()) return
                backend.snapGrid = true
                backend.snapObjects = false
                backend.marquee(canvas.worldX(canvas.width * 0.25), canvas.worldY(canvas.height * 0.25),
                                canvas.worldX(canvas.width * 0.55), canvas.worldY(canvas.height * 0.6), false, false)
                backend.beginMove()
                stage = 1
            } else if (stage === 1) {
                if (!idle() || !canvas.overlayActive) return
                var g = backend.gridStep
                var want = Math.round((backend.selX + 60) / g) * g
                var dx = want - backend.selX + 1.5 / canvas.scale
                tool.mode = 1; tool.dragging = true
                backend.updateMove(dx, 37, false)
                console.log("snapcheck grid=" + g + " asked dx=" + dx + " got dx=" + backend.mvDx
                            + " guideX=" + backend.guideX + " hasGuideX=" + backend.hasGuideX)
                tool.applyOverlay()
                stage = 2
            } else if (stage === 2) {
                stage = 3
                save("drag", function() {
                    backend.commitMove(backend.mvDx, backend.mvDy)
                    tool.dragging = false; tool.mode = -1
                    tool.finishing = backend.busy
                    if (!backend.busy) canvas.clearOverlay()
                })
            } else if (stage === 3) {
                if (!idle() || canvas.overlayActive) return
                var gg = backend.gridStep
                console.log("snapcheck after drop: selX=" + backend.selX + " selX/grid=" + (backend.selX / gg)
                            + " selY/grid=" + (backend.selY / gg) + " hasGuideX=" + backend.hasGuideX)
                stage = 4
                save("", null)
            }
        }

        // Draw a rectangle, an ellipse and a line, then undo them all.
        function drawScript() {
            var W = canvas.width, H = canvas.height
            function wx(f) { return canvas.worldX(W * f) }
            function wy(f) { return canvas.worldY(H * f) }
            if (!idle()) return
            if (stage === 0) {
                stage = 1
                save("before", null, true)
            } else if (stage === 1) {
                // Show the preview of an ellipse being dragged out.
                root.activeTool = 1
                tool.mode = 3; tool.dragging = true
                backend.updatePreview(1, wx(0.55), wy(0.2), wx(0.8), wy(0.45), 0)
                stage = 2
            } else if (stage === 2) {
                stage = 3
                save("preview", function() { tool.mode = -1; tool.dragging = false })
            } else if (stage === 3) {
                backend.createShape(0, wx(0.1), wy(0.1), wx(0.3), wy(0.3), 0)
                backend.createShape(1, wx(0.55), wy(0.2), wx(0.8), wy(0.45), 0)
                backend.createShape(2, wx(0.1), wy(0.6), wx(0.5), wy(0.9), 0)
                root.activeTool = -1
                stage = 4
            } else if (stage === 4) {
                stage = 5
                save("drawn", function() { backend.undo(); backend.undo(); backend.undo() })
            } else if (stage === 5) {
                stage = 6
                save("undone", null)
            }
        }

        // "1" or "move" drags the selection; "scale" and "rotate" use the handles.
        function dragScript() {
            var kind = backend.screenshotDrag()
            if (kind === "draw") { drawScript(); return }
            if (kind === "snap") { snapScript(); return }
            if (kind === "fit") { fitScript(); return }
            if (kind === "file") { fileScript(); return }
            if (kind === "style") { styleScript(); return }
            if (kind === "layers") { layersScript(); return }
            if (kind === "pen") { penScript(); return }
            if (kind === "node") { nodeScript(); return }
            if (kind === "text") { textScript(); return }
            if (kind === "textsel") { textselScript(); return }
            if (kind === "corners") { cornersScript(); return }
            if (kind === "arrange") { arrangeScript(); return }
            if (kind === "topath") { topathScript(); return }
            if (kind === "radial") { radialScript(); return }
            if (kind === "docshots") { docshotsScript(); return }
            if (kind === "nodeadd") { nodeaddScript(); return }
            if (kind === "group") { groupScript(); return }
            if (kind === "groupenter") { groupenterScript(); return }
            if (kind === "dock") { dockScript(); return }
            if (kind === "tab") { tabScript(); return }
            if (kind === "page") { pageScript(); return }
            if (kind === "pages") { pagesScript(); return }
            if (kind === "tabs") { tabsScript(); return }
            if (kind === "scroll") { scrollScript(); return }
            if (kind === "openarg") { openargScript(); return }
            if (kind === "align") { alignScript(); return }
            if (kind === "richtext") { richScript(); return }
            if (kind === "gradtool") { gradtoolScript(); return }
            if (kind === "guides") { guidesScript(); return }
            if (kind === "linkdrag") { linkdragScript(); return }
            if (kind === "shapes") { shapesScript(); return }
            if (kind === "pencurves") { pencurvesScript(); return }
            if (kind === "textfade") { textfadeScript(); return }
            if (kind === "shadow") { shadowScript(); return }
            if (kind === "shadowtool") { shadowToolScript(); return }
            if (kind === "shadowfar") { shadowFarScript(); return }
            if (kind === "shadowdrag") { shadowDragScript(); return }
            if (kind === "shadowmove") { shadowMoveScript(); return }
            if (kind === "labels") { labelsScript(); return }
            if (kind === "labelcolour") { labelColourScript(); return }
            if (kind === "labelscale") { labelScaleScript(); return }
            if (kind === "labelsalong") { labelsalongScript(); return }
            if (kind === "labelsmove") { labelsmoveScript(); return }
            if (kind === "placeimage") { placeimageScript(); return }
            if (kind === "keymapa") { keymapScript("a"); return }
            if (kind === "keymapb") { keymapScript("b"); return }
            if (kind === "recoverycrash") { recoveryScript("crash"); return }
            if (kind === "recoveryrestore") { recoveryScript("restore"); return }
            if (kind === "recoveryclean") { recoveryScript("clean"); return }
            if (kind === "sessionsave") { sessionScript("save"); return }
            if (kind === "sessionrestore") { sessionScript("restore"); return }
            if (kind === "steady") { steadyScript(); return }
            if (kind === "bool") { boolScript(); return }
            if (kind === "paths") { pathsScript(); return }
            if (kind === "svg") { svgScript(); return }
            if (kind === "png") { pngScript(); return }
            if (kind === "pdf") { pdfScript(); return }
            if (kind === "clip") { clipScript(); return }
            if (kind === "clipcopy") { clipCopyScript(); return }
            if (kind === "clippaste") { clipPasteScript(); return }
            if (kind === "pinch") { pinchScript(); return }
            if (kind === "import") { importScript(); return }
            if (kind === "pdfimport") { pdfImportScript(); return }
            var xform = kind === "scale" || kind === "rotate"
            if (stage === 0) {                       // wait for the first full render, then select
                quiet = idle() ? quiet + 1 : 0
                if (quiet < 3) return
                backend.marquee(canvas.worldX(canvas.width * 0.25), canvas.worldY(canvas.height * 0.25),
                                canvas.worldX(canvas.width * 0.55), canvas.worldY(canvas.height * 0.6), false, false)
                stage = 1
            } else if (stage === 1) {
                stage = 2
                save("", function() { backend.beginMove() })
            } else if (stage === 2) {                // overlay ready and tiles under it re-rendered
                if (!idle() || !canvas.overlayActive) return
                tool.dragging = true
                if (xform) {
                    var x0 = backend.selX, y0 = backend.selY, w = backend.selW, h = backend.selH
                    tool.mode = 2
                    if (kind === "scale") {
                        tool.handle = 4              // SE corner, dragged out by half the box
                        backend.updateTransform(4, x0 + w, y0 + h, x0 + 1.5 * w, y0 + 1.5 * h, 0)
                    } else {
                        tool.handle = 8              // rotate handle, swept 30 degrees clockwise
                        var cx = x0 + w / 2, cy = y0 + h / 2
                        var fx = cx, fy = y0 - tool.worldGap()
                        var t = Math.PI / 6
                        var dx = fx - cx, dy = fy - cy
                        backend.updateTransform(8, fx, fy,
                                                cx + dx * Math.cos(t) - dy * Math.sin(t),
                                                cy + dx * Math.sin(t) + dy * Math.cos(t), 0)
                    }
                } else {
                    tool.mode = 1
                    tool.startX = 0; tool.startY = 0; tool.curX = 220; tool.curY = 140
                }
                tool.applyOverlay()
                stage = 3
            } else if (stage === 3) {
                stage = 4
                save("drag", function() {
                    if (xform) backend.commitTransform()
                    else backend.commitMove(220 / canvas.scale, 140 / canvas.scale)
                    tool.finishing = backend.busy
                    if (!backend.busy) canvas.clearOverlay()
                    tool.dragging = false
                    tool.mode = -1
                })
            } else if (stage === 4) {
                if (!idle() || canvas.overlayActive) return
                stage = 5
                save("moved", function() { backend.undo() })
            } else if (stage === 5) {
                if (!idle()) return
                stage = 6
                save("undo", null)
            }
        }
    }

    // `OXIMAROON_SELFTEST=1`: scripted pan, zoom and window resizes while recording frame
    // intervals; prints a report and quits. Frame interval ~16.7 ms means no UI stall.
    FrameAnimation {
        id: selftest
        running: backend.selfTest()
        property real t: 0
        property var frames: ({ pan: [], zoom: [], resize: [] })
        property int zoomTick: 0
        property int resizeTick: 0
        onTriggered: {
            var dt = frameTime * 1000
            t += frameTime
            var phase = t < 3 ? "pan" : (t < 7 ? "zoom" : "resize")
            if (t > 1) frames[phase].push(dt)   // skip start-up
            if (phase === "pan") {
                canvas.panBy(8 * Math.cos(t * 2), 5 * Math.sin(t * 1.3))
            } else if (phase === "zoom") {
                if (Math.floor(t * 5) !== zoomTick) {      // 5 zoom steps per second
                    zoomTick = Math.floor(t * 5)
                    var dir = (zoomTick % 16) < 8 ? 1 : -1
                    canvas.zoomAt(dir, canvas.width / 2, canvas.height / 2)
                }
            } else if (t < 9.5) {
                if (Math.floor(t * 4) !== resizeTick) {    // resize 4 times a second
                    resizeTick = Math.floor(t * 4)
                    root.width = (resizeTick % 2) ? 1000 : 1280
                    root.height = (resizeTick % 2) ? 640 : 800
                }
            } else {
                running = false
                report()
                Qt.quit()
            }
        }
        function pct(a, p) {
            var s = a.slice().sort(function(x, y) { return x - y })
            return s.length ? s[Math.floor((s.length - 1) * p)] : 0
        }
        function report() {
            for (var k in frames) {
                var a = frames[k]
                console.log("selftest " + k + ": frames=" + a.length + " p50=" + pct(a, 0.5).toFixed(1)
                    + "ms p95=" + pct(a, 0.95).toFixed(1) + "ms p99=" + pct(a, 0.99).toFixed(1)
                    + "ms max=" + pct(a, 1).toFixed(1) + "ms")
            }
            console.log("selftest " + backend.stats())
        }
    }

    Component.onCompleted: {
        var scenario = backend.screenshotDrag()
                backend.attachCanvas(canvas)
        if (backend.demoRequested()) {
            // The self-test and the screenshot hooks start from 10,000 shapes.
            canvas.setView(3000 * canvas.dpr - canvas.width * canvas.dpr / 2,
                           2000 * canvas.dpr - canvas.height * canvas.dpr / 2, 0)
            backend.loadDemo(10000)
        } else {
            // A new, empty A4 page, shown whole; or the documents the last session left open.
            backend.newDocument()
            Qt.callLater(root.startDocuments)
        }
    }
}
