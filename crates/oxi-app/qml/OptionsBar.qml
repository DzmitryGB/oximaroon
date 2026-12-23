import QtQuick
import QtQuick.Controls

// The options bar: a strip under the menu bar with what applies to the selection and the active
// tool, wrapping onto more rows when the window is narrow. It is docked (the canvas sits below
// it), so it changes the canvas's size when it appears, wraps or hides, but never while animating.
Rectangle {
    id: bar
    required property var backend
    // Whether a width or height typed in one box also sets the other, keeping the proportions.
    property bool linked: false
    // In the context menu's card: no colour swatches (the colour wheel has them), no menu, align or
    // combine buttons (the card lists those), long groups wrap, and the scroll wheel turns the numbers.
    property bool compact: false
    // The colours of its words (the card has its own).
    property color ink: Theme.text
    property color inkDim: Theme.textDim
    readonly property int labelWidth: 104     // of the word before a setting, in the card
    // Extra controls pinned to the right end (the snap buttons).
    default property alias extras: extraRow.data
    // Typing is done (Enter, Escape or leaving the box): the window should take the keyboard back.
    signal done()
    // Change some fields of the text style; the argument is a JSON object of just those.
    signal textStyle(string json)
    // A path command that the window runs (it shares them with the menu): "break" and the like.
    signal pathCommand(string name)
    // Which tool's options show: the rectangle options (rectangle tool, or a rectangle selected), the
    // text options (text tool, or text being edited) and the node options (node tool).
    property bool rectActive: false
    property bool textActive: false
    property bool nodeActive: false
    property bool penActive: false
    property bool gradientActive: false
    property var fonts: []
    readonly property var ts: backend.textStyle === "" ? ({}) : JSON.parse(backend.textStyle)
    // While letters of a text are being edited their own colour (when they have one) is the fill shown.
    readonly property bool inkShown: backend.textEditing && ts.color !== undefined && ts.color !== ""
    readonly property string fillShown: inkShown ? ts.color : (backend.styleFill === "" ? "#000000" : backend.styleFill)
    // The installed fonts are listed the first time the text options are needed.
    function listFonts() {
        if (!textActive || fonts.length > 0) return
        shipped = backend.shippedFontCount()
        fonts = JSON.parse(backend.fontFamilies())
    }
    // How many of `fonts`, from the start, ship with the app; a line in the list sets them apart.
    property int shipped: 0
    onTextActiveChanged: listFonts()
    Component.onCompleted: {
        listFonts()
        if (compact) {
            // y: where the old parent had put them.
            strokeGroup.parent = strokeLine
            strokeGroup.y = 0
            aBox.parent = strokeLine
            aBox.y = 0
            var lines = [[textLine1, [sizeField, familyBox]],
                         [textLine2, [boldButton, italicButton, underlineButton, strikeButton, gapOne, superButton, subButton, gapTwo, textAlignRow]],
                         [textLine3, [lineField, spacingField]]]
            for (var i = 0; i < lines.length; ++i)
                for (var j = 0; j < lines[i][1].length; ++j) {
                    lines[i][1][j].parent = lines[i][0]
                    lines[i][1][j].y = 0
                }
        }
    }

    readonly property bool hasSel: backend.selectionCount > 0
    // What the bar shows follows the tool, so only what applies is there. Size, angle and Align are about
    // objects: they need a selection, and they stay out of the way while text is being typed, while nodes
    // are edited, with the pen and with the gradient tool. Stroke is left out for typing and for gradients.
    // The combine buttons need two or more objects.
    readonly property bool objectTools: !textActive && !nodeActive && !penActive && !gradientActive
    readonly property bool showSize: hasSel && objectTools
    readonly property bool showStroke: !textActive && !gradientActive
    readonly property bool showCombine: backend.selectionCount >= 2 && objectTools
    // Combine: 0 union, 1 subtract, 2 intersect, 3 exclude (the window runs them, as the menu does).
    signal combineRequested(int op)
    // The popup that holds the combine operations, for the scenarios.
    readonly property alias combinePopupItem: combinePopup
    // Align to the page instead of to the selection's extent (kept by the window between sessions).
    property bool alignToPage: false
    signal alignToPageToggled(bool toPage)
    signal alignRequested(int how)
    signal distributeRequested(int how)
    // The popup that holds the align buttons, for the scenarios.
    readonly property alias alignPopupItem: alignPopup
    readonly property alias fillPopupItem: pop
    // The colour popup (fill or stroke), for the scenarios to look at.
    readonly property alias pickerPopup: pop
    // The transparency menu, for the scenarios.
    readonly property alias fadeMenuPopup: fadeMenu
    readonly property alias dashMenuPopup: dashMenu
    // Where the window's menu (File, Edit, Object, View) sits: first in the row, with the properties after it.
    property real menuWidth: 0
    readonly property alias menuSlot: menuSlotItem

    color: Theme.window
    implicitHeight: Math.max(flow.implicitHeight, extraRow.implicitHeight) + 12
    height: implicitHeight
    clip: true

    Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: 1; color: Theme.divider }

    // Numbers shown in the boxes: up to two decimals, no trailing zeros.
    function fmt(v) { return String(Number((v || 0).toFixed(2))) }

    // The fill swatch (for the scenarios to click or open).
    function fillSwatch() { return findByName(bar, "fillSwatch") }
    function findByName(item, name) {
        if (item.objectName === name) return item
        for (var i = 0; i < item.children.length; ++i) { var r = findByName(item.children[i], name); if (r) return r }
        return null
    }

    // Open (or close, if already open for it) the colour popup under `item`, for "fill" or "stroke".
    function openPicker(which, item) {
        if (pop.opened && pop.which === which) { pop.close(); return }
        pop.which = which
        var p = item.mapToItem(Overlay.overlay, 0, item.height + 4)
        pop.x = Math.max(4, Math.min(p.x, Overlay.overlay.width - pop.width - 4))
        pop.y = p.y
        pop.open()
    }

    // One labelled number box. Commits on Enter or when it loses focus; Escape puts the old number
    // back. A TextField, not a SpinBox: nothing to nudge, and Tab moves on to the next box.
    component NumberBox: Row {
        id: nb
        property string label: ""
        // A fixed width for the label, so that fields line up in the card; 0 for its own width.
        property real labelWidth: bar.compact ? bar.labelWidth : 0
        property real value: 0
        property string unit: ""
        // Shown when the pointer rests on the box.
        property string tip: ""
        property real minimum: 0.01
        property real maximum: 1000000
        property alias field: tf
        property bool active: true
        // The box's own width: the number boxes that hold short numbers are narrower.
        property real boxWidth: 74
        signal committed(real v)
        spacing: 4
        enabled: active
        opacity: active ? 1 : 0.45
        function refresh() { tf.text = bar.fmt(nb.value) }
        onValueChanged: refresh()
        Component.onCompleted: refresh()
        Label { text: nb.label; visible: text !== ""; width: nb.labelWidth > 0 ? nb.labelWidth : implicitWidth; anchors.verticalCenter: parent.verticalCenter }
        TextField {
            id: tf
            width: nb.boxWidth
            height: 24
            leftPadding: nb.boxWidth < 74 ? 5 : 8
            rightPadding: nb.boxWidth < 74 ? 5 : 8
            topPadding: 0
            bottomPadding: 0
            verticalAlignment: TextInput.AlignVCenter
            selectByMouse: true
            horizontalAlignment: Text.AlignRight
            ToolTip.visible: nb.tip !== "" && hovered && !activeFocus
            ToolTip.delay: 500
            ToolTip.text: nb.tip
            validator: DoubleValidator { bottom: nb.minimum; top: nb.maximum; decimals: 2; notation: DoubleValidator.StandardNotation }
            onAccepted: { focus = false }                       // Enter: leaving the box commits it
            onEditingFinished: {
                var v = parseFloat(text.replace(",", "."))
                if (isFinite(v) && v >= nb.minimum && v <= nb.maximum && Math.abs(v - nb.value) > 1e-9) nb.committed(v)
                nb.refresh()
                // Hand the keyboard back to the canvas, unless Tab is carrying it to the other box
                // (checked a moment later, once the focus has settled).
                Qt.callLater(function() {
                    var f = bar.Window.window ? bar.Window.window.activeFocusItem : null
                    if (!(f && f.cursorPosition !== undefined)) bar.done()
                })
            }
            Keys.onEscapePressed: { nb.refresh(); focus = false }
            WheelHandler {
                enabled: bar.compact
                onWheel: (e) => {
                    var v = Math.max(nb.minimum, Math.min(nb.maximum, nb.value + (e.angleDelta.y > 0 ? 1 : -1)))
                    if (Math.abs(v - nb.value) > 1e-9) nb.committed(v)
                }
            }
            // Leaving with something half-typed that is not a valid number puts the old one back.
            onActiveFocusChanged: if (!activeFocus) nb.refresh()
        }
        Label { text: nb.unit; visible: text !== ""; color: bar.inkDim; anchors.verticalCenter: parent.verticalCenter }
    }

    // A compact slider with its label and value: a percentage (0 is solid, 100 invisible) or, with
    // another unit and range, an angle. A slider rather than a number box on purpose: an editable
    // box keeps the keyboard focus after a click and swallows Ctrl+Z.
    component FadeSlider: Row {
        id: fr
        width: bar.compact ? flow.width : undefined      // a line to itself
        property string label: ""
        property string unit: "%"
        property real to: 100
        property real step: 1
        property real percent: 0
        property alias slider: sld
        signal edited(real percent)
        spacing: 4
        Label { text: fr.label; width: bar.compact ? bar.labelWidth : implicitWidth; anchors.verticalCenter: parent.verticalCenter }
        Slider {
            id: sld
            width: bar.compact ? 200 : 86
            height: 24
            anchors.verticalCenter: parent.verticalCenter
            from: 0; to: fr.to; stepSize: fr.step
            snapMode: Slider.SnapAlways
            focusPolicy: Qt.ClickFocus
            value: fr.percent
            onMoved: fr.edited(value)
        }
        Label {
            width: 38
            anchors.verticalCenter: parent.verticalCenter
            horizontalAlignment: Text.AlignRight
            text: Math.round(fr.percent) + fr.unit
        }
    }

    // A text alignment button drawn as four lines (no icon font needed).
    component AlignButton: Button {
        id: ab
        property string mode: "start"
        property string tip: ""
        width: 32; height: 24; padding: 0
        focusPolicy: Qt.NoFocus
        checkable: true
        ToolTip.visible: hovered
        ToolTip.delay: 400
        ToolTip.text: ab.tip
        contentItem: Item {
            Column {
                anchors.centerIn: parent
                spacing: 2.5
                Repeater {
                    model: [14, 9, 14, 9]
                    delegate: Rectangle {
                        required property int modelData
                        required property int index
                        height: 1.6; radius: 0.8
                        width: ab.mode === "justify" ? 14 : modelData
                        color: ab.checked ? Theme.accent : Theme.textDim
                        x: ab.mode === "center" ? (14 - width) / 2 : ab.mode === "end" ? 14 - width : 0
                    }
                }
            }
        }
    }

    // A fill or stroke: a button that switches it on and off (lit when on), and a swatch that opens
    // the colour popup.
    // A short horizontal line drawn in one of the stroke line types (solid, dashed, long dashes,
    // dotted, dash and dot), in the same proportions the document uses.
    // The pictures on the align buttons. 0-5 align (left, centre, right, top, middle, bottom), 6-9
    // distribute (equal centre distance across and down, equal space between across and down). The
    // vertical ones are the horizontal ones turned on their side.
    component AlignIcon: Canvas {
        property int kind: 0
        property color ink: Theme.text
        width: 20; height: 20
        onKindChanged: requestPaint()
        onInkChanged: requestPaint()
        onPaint: {
            var c = getContext("2d")
            c.reset()
            var s = String(ink)
            c.fillStyle = s; c.strokeStyle = s; c.lineWidth = 1.5
            var vertical = kind === 3 || kind === 4 || kind === 5 || kind === 7 || kind === 9
            if (vertical) c.transform(0, 1, 1, 0, 0, 0)     // swap x and y
            var k = vertical && kind < 6 ? kind - 3 : kind
            if (k <= 2) {
                // A guide line and two bars of different lengths lined up on it.
                var gx = [2.5, 10, 17.5][k]
                c.beginPath(); c.moveTo(gx, 1); c.lineTo(gx, 19); c.stroke()
                var a = [[4, 17], [3.5, 16.5], [3, 16]][k], b = [[4, 12], [6, 14], [8, 16]][k]
                c.fillRect(a[0], 4, a[1] - a[0], 5)
                c.fillRect(b[0], 11, b[1] - b[0], 5)
            } else if (kind === 6 || kind === 7) {
                // Three bars with the same distance between their centres (marked by the ticks).
                var xs = [[2, 6], [6.5, 13.5], [14, 18]]
                c.lineWidth = 1
                for (var i = 0; i < 3; i++) {
                    c.fillRect(xs[i][0], 5, xs[i][1] - xs[i][0], 10)
                    var cx = (xs[i][0] + xs[i][1]) / 2
                    c.beginPath(); c.moveTo(cx, 1); c.lineTo(cx, 19); c.stroke()
                }
            } else {
                // Three bars with the same space between them (marked by the arrows).
                var bx = [[1.5, 4.5], [7.5, 12.5], [15.5, 18.5]]
                for (var j = 0; j < 3; j++) c.fillRect(bx[j][0], 5, bx[j][1] - bx[j][0], 10)
                c.lineWidth = 1
                for (var g = 0; g < 2; g++) {
                    var x0 = bx[g][1] + 0.5, x1 = bx[g + 1][0] - 0.5
                    c.beginPath(); c.moveTo(x0, 10); c.lineTo(x1, 10)
                    c.moveTo(x0, 8); c.lineTo(x0, 12); c.moveTo(x1, 8); c.lineTo(x1, 12); c.stroke()
                }
            }
        }
    }

    component ObjectAlignButton: Rectangle {
        id: ab
        property int kind: 0
        property string tip: ""
        signal clicked()
        width: 30; height: 28; radius: 5
        color: !enabled ? "transparent" : (am.pressed ? Theme.accent : (am.containsMouse ? Theme.hover : "transparent"))
        border.color: Theme.border
        opacity: enabled ? 1 : 0.35
        AlignIcon {
            anchors.centerIn: parent
            kind: ab.kind
            ink: am.pressed ? "#ffffff" : Theme.text
        }
        MouseArea {
            id: am
            anchors.fill: parent
            hoverEnabled: true
            onClicked: ab.clicked()
        }
        ToolTip.visible: am.containsMouse && ab.tip !== ""
        ToolTip.delay: 500
        ToolTip.text: ab.tip
    }

    component DashPreview: Canvas {
        property int kind: 0
        property color ink: Theme.text
        width: 36; height: 16
        onKindChanged: requestPaint()
        onInkChanged: requestPaint()
        onPaint: {
            var c = getContext("2d")
            c.reset()
            c.strokeStyle = String(ink)
            c.lineWidth = 2
            var p = [[], [4, 3], [8, 4], [1, 2], [4, 2, 1, 2]][kind]
            var y = height / 2
            if (p.length === 0) { c.beginPath(); c.moveTo(0, y); c.lineTo(width, y); c.stroke(); return }
            var x = 0, i = 0
            while (x < width) {
                var len = p[i % p.length] * 2
                if (i % 2 === 0) { c.beginPath(); c.moveTo(x, y); c.lineTo(Math.min(x + len, width), y); c.stroke() }
                x += len
                i++
            }
        }
    }

    component PaintRow: Row {
        id: pr
        property string which: "fill"
        property string title: "Fill"
        property string color: "#000000"
        property bool on: false
        // Text has no fill switch: its fill is the colour of the letters, always there.
        property bool switchable: true
        property alias swatch: sw
        signal toggled(bool on)
        spacing: 4
        enabled: bar.hasSel
        opacity: bar.hasSel ? 1 : 0.45
        Label {
            visible: !pr.switchable
            anchors.verticalCenter: parent.verticalCenter
            leftPadding: 8
            text: pr.title
            font.pixelSize: 12
            color: Theme.text
        }
        Chip {
            objectName: pr.which + "Chip"
            visible: pr.switchable
            anchors.verticalCenter: parent.verticalCenter
            implicitHeight: 24
            text: pr.title
            active: pr.on
            tip: pr.on ? "Turn the " + pr.title.toLowerCase() + " off" : "Turn the " + pr.title.toLowerCase() + " on"
            onClicked: pr.toggled(!pr.on)
        }
        Rectangle {
            id: sw
            objectName: pr.which + "Swatch"
            width: 24; height: 24; radius: 4
            anchors.verticalCenter: parent.verticalCenter
            color: pr.color
            opacity: pr.on ? 1 : 0.35
            border.color: pop.opened && pop.which === pr.which ? Theme.accent : Theme.borderStrong
            border.width: pop.opened && pop.which === pr.which ? 2 : 1
            MouseArea { anchors.fill: parent; onClicked: bar.openPicker(pr.which, sw) }
        }
    }

    Popup {
        id: pop
        property string which: "fill"
        parent: Overlay.overlay
        padding: 8
        focus: false
        modal: false
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
        background: Rectangle { radius: 8; color: Theme.window; border.color: Theme.border }
        contentItem: Item {
            implicitWidth: 224
            implicitHeight: pop.which === "fill" ? fillEditor.implicitHeight : strokePicker.implicitHeight
            ColorPicker {
                id: strokePicker
                visible: pop.which !== "fill"
                width: parent.width
                value: Qt.color(bar.backend.styleStroke === "" ? "#000000" : bar.backend.styleStroke)
                onPicked: (c) => bar.backend.setStroke(String(c), true)
            }
            GradientEditor {
                id: fillEditor
                objectName: "fillEditor"
                visible: pop.which === "fill"
                width: parent.width
                solid: Qt.color(bar.fillShown)
                grad: bar.inkShown ? null : bar.backend.styleFillGradient === "" ? null : JSON.parse(bar.backend.styleFillGradient)
                onSolidPicked: (c) => bar.backend.setFill(String(c), true)
                onGradientEdited: (kind, angle, stops, merge) => bar.backend.setFillGradient(kind, angle, stops, merge)
            }
        }
    }

    Item {
        anchors { fill: parent; margins: 6 }

        Flow {
            id: flow
            anchors { left: parent.left; right: extraRow.left; rightMargin: 12; top: parent.top }
            // One spacing serves both directions, so it is small (rows sit close); each group carries
            // its own gap after it as right padding, and a hidden group takes no room at all.
            spacing: bar.compact ? 12 : 4

            Item { id: menuSlotItem; visible: !bar.compact; width: bar.menuWidth + 8; height: 24 }

            // ---- Size ----
            Row {
                id: sizeRow
                visible: bar.showSize
                spacing: 4
                rightPadding: 12
                readonly property bool has: bar.hasSel && bar.backend.geomW > 0
                // The sizes are shown in the document's unit (millimetres on the default A4 page); the
                // document itself stays in pixels.
                readonly property real k: bar.backend.unitPx(bar.backend.pageUnit)
                readonly property string unitName: bar.backend.unitLabel(bar.backend.pageUnit)
                // One label for the pair, then width, the proportion link, height.
                Label {
                    text: "W\u00d7H"
                    visible: !bar.compact      // the card has room to name each box
                    anchors.verticalCenter: parent.verticalCenter
                    color: bar.inkDim
                }
                NumberBox {
                    id: wBox
                    objectName: "sizeW"
                    tip: "Width of the selection in " + sizeRow.unitName + ", without strokes"
                    label: bar.compact ? "Size (W \u00d7 H)" : ""
                    boxWidth: 58
                    value: bar.backend.geomW / sizeRow.k
                    active: sizeRow.has
                    onCommitted: (v) => {
                        var w = v * sizeRow.k
                        var h = bar.linked && bar.backend.geomW > 1e-9 ? w * bar.backend.geomH / bar.backend.geomW : bar.backend.geomH
                        bar.backend.applySelectionSize(w, h)
                    }
                    field.KeyNavigation.tab: hBox.field
                }
                // The proportion lock: two chain links, overlapping when joined and apart when not.
                Item {
                    id: chain
                    objectName: "sizeLink"
                    width: 30; height: 24
                    opacity: sizeRow.has ? 1 : 0.45
                    Rectangle {
                        width: 14; height: 9; radius: 4.5; y: 9.5; x: bar.linked ? 4.5 : 1
                        color: "transparent"; border.width: 1.8; border.color: bar.linked ? Theme.accent : Theme.textDim
                        Behavior on x { NumberAnimation { duration: 90 } }
                    }
                    Rectangle {
                        width: 14; height: 9; radius: 4.5; y: 9.5; x: bar.linked ? 11.5 : 15
                        color: "transparent"; border.width: 1.8; border.color: bar.linked ? Theme.accent : Theme.textDim
                        Behavior on x { NumberAnimation { duration: 90 } }
                    }
                    Rectangle { anchors.fill: parent; radius: 5; color: chainMouse.containsMouse ? Theme.hover : "transparent" }
                    MouseArea {
                        id: chainMouse
                        anchors.fill: parent
                        hoverEnabled: true
                        onClicked: bar.linked = !bar.linked
                    }
                    ToolTip.visible: chainMouse.containsMouse
                    ToolTip.delay: 400
                    ToolTip.text: bar.linked ? "Width and height change together. Click to change them separately."
                                             : "Width and height change separately. Click to keep the proportions."
                }
                NumberBox {
                    id: hBox
                    objectName: "sizeH"
                    tip: "Height of the selection in " + sizeRow.unitName + ", without strokes"
                    label: ""
                    boxWidth: 58
                    unit: bar.compact ? "(" + sizeRow.unitName + ")" : sizeRow.unitName
                    value: bar.backend.geomH / sizeRow.k
                    active: sizeRow.has && bar.backend.geomH > 0
                    onCommitted: (v) => {
                        var h = v * sizeRow.k
                        var w = bar.linked && bar.backend.geomH > 1e-9 ? h * bar.backend.geomW / bar.backend.geomH : bar.backend.geomW
                        bar.backend.applySelectionSize(w, h)
                    }
                    field.KeyNavigation.tab: aBox.field
                }
                NumberBox {
                    id: aBox
                    visible: bar.showSize
                    objectName: "sizeAngle"
                    labelWidth: 0        // second on its line
                    tip: "Rotation of the selected object in degrees, clockwise. Type an angle to turn it about its centre."
                    label: bar.compact ? "Rotation" : "\u03c6"
                    boxWidth: 36
                    unit: "\u00b0"
                    minimum: -360
                    maximum: 360
                    value: bar.backend.geomAngle
                    active: sizeRow.has && bar.backend.angleOk
                    onCommitted: (v) => bar.backend.applySelectionAngle(v)
                    field.KeyNavigation.tab: wBox.field
                }
            }

            // In the card: stroke, then rotation, on one line (both are moved here on completion).
            Row { id: strokeLine; visible: bar.compact && (bar.showStroke || bar.showSize); width: flow.width; height: 24; spacing: 8 }

            // In the card, text settings come first: size and font, then style and alignment, then
            // spacing (the controls are moved here on completion).
            Column {
                visible: bar.compact && bar.textActive
                width: flow.width
                spacing: 12
                Row { id: textLine1; spacing: 8 }
                Row { id: textLine2; spacing: 4 }
                Item { id: gapOne; width: 8; height: 1 }     // moved between the groups on completion
                Item { id: gapTwo; width: 8; height: 1 }
                Row {
                    id: textLine3
                    spacing: 12
                    Label { text: "Text spacing"; color: bar.ink; width: bar.labelWidth - 8; height: 24; verticalAlignment: Text.AlignVCenter }
                }
            }

            // ---- Align and distribute ----
            Row {
                id: alignGroup
                visible: bar.showSize && !bar.compact
                spacing: 8
                rightPadding: 12
                Chip {
                    id: alignButton
                    objectName: "alignButton"
                    anchors.verticalCenter: parent.verticalCenter
                    implicitHeight: 24
                    caret: true
                    leadingWidth: 16
                    quiet: alignPopup.opened
                    tip: "Align and distribute"
                    active: alignPopup.opened
                    onClicked: alignPopup.opened ? alignPopup.close() : alignPopup.open()
                    AlignIcon {
                        anchors.verticalCenter: parent.verticalCenter
                        width: 16; height: 16
                        scale: 0.8; transformOrigin: Item.TopLeft
                        y: 2
                        kind: 1
                        ink: alignButton.active || alignButton.hovered ? "#ffffff" : Theme.text
                    }
                    Popup {
                        id: alignPopup
                        objectName: "alignPopup"
                        y: alignButton.height + 4
                        padding: 10
                        focus: true
                        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutsideParent
                        background: Rectangle { color: Theme.window; radius: 8; border.color: Theme.border }
                        contentItem: Column {
                            spacing: 8
                            Label { text: "Align"; color: Theme.textDim; font.pixelSize: 11 }
                            Row {
                                spacing: 4
                                Repeater {
                                    model: [["Left", "left edges"], ["Centre", "centres, left to right"], ["Right", "right edges"],
                                            ["Top", "top edges"], ["Middle", "centres, top to bottom"], ["Bottom", "bottom edges"]]
                                    delegate: ObjectAlignButton {
                                        required property int index
                                        required property var modelData
                                        objectName: "align" + index
                                        kind: index
                                        enabled: bar.hasSel
                                        tip: "Align " + modelData[1]
                                        onClicked: bar.alignRequested(index)
                                    }
                                }
                            }
                            Label { text: "Distribute (three or more)"; color: Theme.textDim; font.pixelSize: 11 }
                            Row {
                                spacing: 4
                                Repeater {
                                    model: ["Same distance between centres, across", "Same distance between centres, down",
                                            "Same space between objects, across", "Same space between objects, down"]
                                    delegate: ObjectAlignButton {
                                        required property int index
                                        required property string modelData
                                        objectName: "distribute" + index
                                        kind: 6 + index
                                        enabled: bar.backend.selectionCount >= 3
                                        tip: modelData
                                        onClicked: bar.distributeRequested(index)
                                    }
                                }
                            }
                            Label { text: "Align to"; color: Theme.textDim; font.pixelSize: 11 }
                            Row {
                                spacing: 4
                                Chip {
                                    objectName: "alignToSelection"
                                    text: "Selection"; implicitHeight: 24
                                    active: !bar.alignToPage
                                    tip: "Line objects up with each other. One object on its own goes to the page"
                                    onClicked: bar.alignToPageToggled(false)
                                }
                                Chip {
                                    objectName: "alignToPage"
                                    text: "Page"; implicitHeight: 24
                                    active: bar.alignToPage
                                    tip: "Line objects up with the page"
                                    onClicked: bar.alignToPageToggled(true)
                                }
                            }
                        }
                    }
                }
            }
            // ---- Inside a group (entered with a double-click): a way back out ----
            Row {
                id: groupIndicator
                objectName: "groupIndicator"
                visible: bar.backend.inGroup
                spacing: 4
                rightPadding: 12
                Chip {
                    objectName: "leaveGroupButton"
                    anchors.verticalCenter: parent.verticalCenter
                    implicitHeight: 24
                    text: "Inside a group: leave"
                    active: true
                    tip: "You are inside a group, so clicks pick its members. Click here, press Esc or double-click empty canvas to leave."
                    onClicked: bar.backend.leaveGroup()
                }
            }
            // ---- Combine: shown with two or more objects selected ----
            Row {
                id: combineGroup
                objectName: "combineGroup"
                visible: bar.showCombine && !bar.compact
                spacing: 4
                rightPadding: 12
                Chip {
                    objectName: "groupButton"
                    anchors.verticalCenter: parent.verticalCenter
                    implicitHeight: 24
                    text: "Group"
                    tip: "Group the selected objects into one (Ctrl+G by default)"
                    onClicked: bar.pathCommand("group")
                }
                Chip {
                    id: combineButton
                    objectName: "combineButton"
                    anchors.verticalCenter: parent.verticalCenter
                    implicitHeight: 24
                    text: "Combine"
                    caret: true
                    quiet: combinePopup.opened
                    active: combinePopup.opened
                    tip: "Merge the selected shapes into one outline"
                    onClicked: combinePopup.opened ? combinePopup.close() : combinePopup.open()
                    Popup {
                        id: combinePopup
                        objectName: "combinePopup"
                        y: combineButton.height + 4
                        padding: 10
                        focus: true
                        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutsideParent
                        background: Rectangle { color: Theme.window; radius: 8; border.color: Theme.border }
                        contentItem: Column {
                            spacing: 8
                            Label { text: "Combine shapes"; color: Theme.textDim; font.pixelSize: 11 }
                            Row {
                                spacing: 4
                                Repeater {
                                    model: [["Union", "Merge into one outline"],
                                            ["Subtract", "Cut the shapes above out of the bottom one"],
                                            ["Intersect", "Keep only where the shapes overlap"],
                                            ["Exclude", "Keep only where the shapes do not overlap"]]
                                    delegate: Chip {
                                        required property int index
                                        required property var modelData
                                        objectName: "combine" + index
                                        implicitHeight: 24
                                        text: modelData[0]
                                        tip: modelData[1]
                                        onClicked: { combinePopup.close(); bar.combineRequested(index) }
                                    }
                                }
                            }
                            Chip {
                                objectName: "combineJoin"
                                implicitHeight: 24
                                text: "Join open paths"
                                tip: "Join the ends of the selected open paths into one path"
                                onClicked: { combinePopup.close(); bar.pathCommand("join") }
                            }
                        }
                    }
                }
            }
            // ---- Fill and stroke ----
            PaintRow {
                objectName: "fillRow"
                visible: !bar.compact
                rightPadding: 12
                which: "fill"; title: bar.textActive ? "Colour" : "Fill"
                color: bar.fillShown
                switchable: !bar.textActive
                on: bar.textActive || bar.inkShown || bar.backend.styleFillOn
                onToggled: (on) => bar.backend.setFill(bar.backend.styleFill, on)
            }
            // ---- Transparency ----
            Flow {
                id: fadeGroup
                width: bar.compact ? flow.width : undefined
                spacing: 8
                rightPadding: 12
                // 0 none, 1 flat, 2 linear, 3 radial.
                // Nothing selected means no transparency to show, whatever the last selection had.
                readonly property int mode: bar.hasSel ? bar.backend.transparencyMode : 0
                readonly property bool fades: mode >= 2
                Label {
                    visible: bar.compact
                    text: "Transparency"
                    width: bar.labelWidth - 4      // with the wider gap of this row, as the others
                    height: 24; verticalAlignment: Text.AlignVCenter
                }
                // One button, always there. Its icon is a square split along a diagonal, one half solid and
                // the other chequered; once there is transparency it turns blue and names the kind (Flat,
                // Linear or Radial). It opens the menu to change it, also with nothing selected, where the
                // entries are greyed out so the menu can still be looked at.
                Chip {
                    id: fadeButton
                    objectName: "fadeButton"
                    implicitHeight: 24
                    caret: true
                    leadingWidth: bar.compact ? 0 : 16
                    quiet: fadeMenu.opened
                    text: fadeGroup.mode === 0 ? (bar.compact ? "None" : "") : ["", "Flat", "Linear", "Radial"][fadeGroup.mode]
                    active: fadeGroup.mode > 0
                    tip: "Transparency"
                    onClicked: fadeMenu.opened ? fadeMenu.close() : fadeMenu.popup(fadeButton, 0, fadeButton.height + 4)
                    Canvas {
                        id: fadeIcon
                        visible: !bar.compact
                        objectName: "fadeIcon"
                            width: 16; height: 16
                        property color ink: fadeButton.active || fadeButton.hovered ? "#ffffff" : Theme.text
                        onInkChanged: requestPaint()
                        onPaint: {
                            var c = getContext("2d")
                            c.reset()
                            var s = String(ink)
                            c.strokeStyle = s; c.lineWidth = 1.2
                            c.strokeRect(0.6, 0.6, 14.8, 14.8)
                            // One half solid: above the diagonal from the top right to the bottom left.
                            c.fillStyle = s
                            c.beginPath(); c.moveTo(1, 1); c.lineTo(15, 1); c.lineTo(1, 15); c.closePath(); c.fill()
                            // The other half chequered: 4 by 4 squares of 3.5 px, every other one filled.
                            c.save()
                            c.beginPath(); c.moveTo(15, 1); c.lineTo(15, 15); c.lineTo(1, 15); c.closePath(); c.clip()
                            for (var y = 0; y < 4; y++)
                                for (var x = 0; x < 4; x++)
                                    if ((x + y) % 2 === 0) c.fillRect(1 + x * 3.5, 1 + y * 3.5, 3.5, 3.5)
                            c.restore()
                        }
                    }
                }
                // In the card the swap button sits here, beside the kind (moved on completion).
                Button {
                    objectName: "fadeSwapCard"
                    visible: bar.compact && fadeGroup.fades
                    width: 34; height: 24
                    padding: 2
                    text: "⇄"
                    focusPolicy: Qt.NoFocus
                    onClicked: bar.backend.swapTransparency()
                    ToolTip.visible: hovered
                    ToolTip.delay: 400
                    ToolTip.text: fadeGroup.mode === 3 ? "Swap the centre and edge values" : "Swap the start and end values"
                }
                Menu {
                    id: fadeMenu
                    objectName: "fadeMenu"
                    // Closes on Escape or a press elsewhere; not on a release that lands off the button,
                    // which a click that drifts a little would otherwise count as.
                    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutsideParent
                    Repeater {
                        model: ["None", "Flat", "Linear", "Radial"]
                        delegate: MenuItem {
                            required property int index
                            required property string modelData
                            objectName: "fadeMode" + index
                            enabled: bar.hasSel     // greyed out with nothing selected
                            text: modelData
                            checkable: true
                            checked: fadeGroup.mode === index
                            autoExclusive: true
                            onTriggered: bar.backend.applyTransparencyMode(index)
                        }
                    }
                }
                FadeSlider {
                    objectName: "fadeFlat"
                    visible: fadeGroup.mode === 1
                    label: "Amount"
                    percent: bar.backend.transparencyStart
                    onEdited: (p) => bar.backend.applyTransparencyStart(p)
                }
                FadeSlider {
                    objectName: "fadeStart"
                    visible: fadeGroup.fades
                    label: fadeGroup.mode === 3 ? "Centre" : "Start"
                    percent: bar.backend.transparencyStart
                    onEdited: (p) => bar.backend.applyTransparencyStart(p)
                }
                Button {
                    objectName: "fadeSwap"
                    visible: fadeGroup.fades && !bar.compact
                    width: 34; height: 24
                    padding: 2
                    text: "⇄"
                    focusPolicy: Qt.NoFocus
                    onClicked: bar.backend.swapTransparency()
                    ToolTip.visible: hovered
                    ToolTip.delay: 400
                    ToolTip.text: fadeGroup.mode === 3 ? "Swap the centre and edge values" : "Swap the start and end values"
                }
                FadeSlider {
                    objectName: "fadeEnd"
                    visible: fadeGroup.fades
                    label: fadeGroup.mode === 3 ? "Edge" : "End"
                    percent: bar.backend.transparencyEnd
                    onEdited: (p) => bar.backend.applyTransparencyEnd(p)
                }
                // 0 runs left to right, 90 top to bottom.
                FadeSlider {
                    objectName: "fadeAngle"
                    visible: fadeGroup.mode === 2
                    label: "Angle"
                    unit: "°"
                    to: 355
                    step: 5
                    percent: bar.backend.transparencyAngle
                    onEdited: (a) => bar.backend.applyTransparencyAngle(a)
                }
            }

            Row {
                id: strokeGroup
                visible: bar.showStroke
                spacing: 4
                rightPadding: 12
                PaintRow {
                    objectName: "strokeRow"
                    visible: !bar.compact
                    which: "stroke"; title: "Stroke"
                    color: bar.backend.styleStroke === "" ? "#000000" : bar.backend.styleStroke
                    on: bar.backend.styleStrokeOn
                    onToggled: (on) => bar.backend.setStroke(bar.backend.styleStroke === "" ? "#000000" : bar.backend.styleStroke, on)
                }
                NumberBox {
                    objectName: "strokeWidth"
                    tip: "Stroke width in pixels"
                    boxWidth: 28
                    label: bar.compact ? "Stroke" : ""
                    value: bar.backend.styleStrokeWidth
                    minimum: 0
                    active: bar.hasSel && bar.backend.styleStrokeOn
                    onCommitted: (v) => bar.backend.setStrokeWidth(v)
                    anchors.verticalCenter: parent.verticalCenter
                }
                // The line type: a dropdown showing the current one. With nothing selected it sets the type
                // the next shape gets.
                Chip {
                    id: dashButton
                    objectName: "dashButton"
                    readonly property int shown: bar.hasSel ? bar.backend.styleDash : bar.backend.newDash
                    anchors.verticalCenter: parent.verticalCenter
                    implicitHeight: 24
                    caret: true
                    leadingWidth: 36
                    quiet: dashMenu.opened
                    // Lit only while its menu is open: the picture on it already says which type is set, and a
                    // blue button that stays blue looks like a switch that is on.
                    active: dashMenu.opened
                    enabled: !bar.hasSel || bar.backend.styleStrokeOn
                    opacity: enabled ? 1 : 0.45
                    tip: "Line type"
                    onClicked: dashMenu.opened ? dashMenu.close() : dashMenu.popup(dashButton, 0, dashButton.height + 4)
                    DashPreview {
                        anchors.verticalCenter: parent.verticalCenter
                        kind: dashButton.shown < 0 ? 1 : dashButton.shown
                        ink: dashButton.active || dashButton.hovered ? "#ffffff" : Theme.text
                    }
                    Menu {
                        id: dashMenu
                        objectName: "dashMenu"
                        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutsideParent
                        Repeater {
                            model: ["Solid", "Dashed", "Long dashes", "Dotted", "Dash and dot"]
                            delegate: MenuItem {
                                id: dashItem
                                required property int index
                                required property string modelData
                                objectName: "dashKind" + index
                                checkable: true
                                checked: dashButton.shown === index
                                autoExclusive: true
                                onTriggered: bar.backend.setStrokeDash(index)
                                contentItem: Row {
                                    spacing: 10
                                    // A custom content item does not make room for the check mark, so leave it.
                                    leftPadding: dashItem.indicator ? dashItem.indicator.width + dashItem.spacing : 0
                                    DashPreview { kind: dashItem.index; ink: dashItem.highlighted ? "#ffffff" : Theme.text; anchors.verticalCenter: parent.verticalCenter }
                                    Label { text: dashItem.modelData; color: dashItem.highlighted ? "#ffffff" : Theme.text; anchors.verticalCenter: parent.verticalCenter }
                                }
                            }
                        }
                    }
                }
            }

            // ---- Pen options ----
            Chip {
                objectName: "penCurves"
                visible: bar.penActive
                implicitHeight: 24
                text: "Curves"
                active: bar.backend.penCurves
                tip: "Pen curve mode: a click makes a smooth anchor and the path flows through the points. Drag as usual to pull out handles yourself."
                onClicked: bar.backend.penCurves = !bar.backend.penCurves
            }

            // ---- Rectangle options ----
            NumberBox {
                objectName: "radiusBox"
                tip: "Corner radius in pixels, for the selected rectangles and ones you draw next"
                boxWidth: 46
                rightPadding: 12
                visible: bar.rectActive
                label: bar.compact ? "Corner radius" : "Radius"
                value: bar.backend.cornerRadius
                minimum: 0
                // Applies to the selected rectangles and to ones drawn next; too large is capped at half
                // the shorter side.
                onCommitted: (v) => bar.backend.applyCornerRadius(v)
            }

            // ---- Text options ----
            Flow {
                id: textGroup
                width: bar.compact ? flow.width : undefined
                objectName: "textGroup"
                visible: bar.textActive && !bar.compact
                spacing: 6
                rightPadding: 12
                ComboBox {
                    id: familyBox
                    objectName: "fontFamily"
                    width: 170; height: 24
                    focusPolicy: Qt.NoFocus
                    model: ["Default sans-serif"].concat(bar.fonts)
                    delegate: ItemDelegate {
                        required property int index
                        required property string modelData
                        width: ListView.view.width
                        text: modelData
                        highlighted: familyBox.highlightedIndex === index
                        Rectangle {
                            visible: bar.shipped > 0 && index === bar.shipped
                            anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
                            height: 1; color: Theme.textDim
                        }
                    }
                    displayText: bar.ts.family === undefined || bar.ts.family === "" ? "Default sans-serif" : bar.ts.family
                    onActivated: (i) => bar.textStyle(JSON.stringify({ family: i === 0 ? "" : bar.fonts[i - 1] }))
                }
                NumberBox {
                    id: sizeField
                    objectName: "textSize"
                    label: bar.compact ? "Font" : "Size"
                    unit: ""
                    minimum: 1; maximum: 1000
                    value: bar.ts.size === undefined ? 24 : bar.ts.size
                    onCommitted: (v) => bar.textStyle(JSON.stringify({ size: v }))
                }
                Button {
                    id: boldButton
                    objectName: "textBold"
                    text: "B"; font.bold: true; checkable: true; focusPolicy: Qt.NoFocus
                    width: 32; height: 24; padding: 0
                    checked: bar.ts.weight !== undefined && bar.ts.weight >= 600
                    onClicked: bar.textStyle(JSON.stringify({ weight: checked ? 700 : 400 }))
                    ToolTip.visible: hovered; ToolTip.delay: 400; ToolTip.text: "Bold (Ctrl+B)"
                }
                Button {
                    id: italicButton
                    objectName: "textItalic"
                    text: "I"; font.italic: true; checkable: true; focusPolicy: Qt.NoFocus
                    width: 32; height: 24; padding: 0
                    checked: bar.ts.italic === true
                    onClicked: bar.textStyle(JSON.stringify({ italic: checked }))
                    ToolTip.visible: hovered; ToolTip.delay: 400; ToolTip.text: "Italic (Ctrl+I)"
                }
                Button {
                    id: underlineButton
                    objectName: "textUnderline"
                    text: "U"; font.underline: true; checkable: true; focusPolicy: Qt.NoFocus
                    width: 32; height: 24; padding: 0
                    checked: bar.ts.underline === true
                    onClicked: bar.textStyle(JSON.stringify({ underline: checked }))
                    ToolTip.visible: hovered; ToolTip.delay: 400; ToolTip.text: "Underline (Ctrl+U)"
                }
                Button {
                    id: strikeButton
                    objectName: "textStrike"
                    text: "S"; font.strikeout: true; checkable: true; focusPolicy: Qt.NoFocus
                    width: 32; height: 24; padding: 0
                    checked: bar.ts.strike === true
                    onClicked: bar.textStyle(JSON.stringify({ strike: checked }))
                    ToolTip.visible: hovered; ToolTip.delay: 400; ToolTip.text: "Strikethrough"
                }
                Button {
                    id: superButton
                    objectName: "textSuper"
                    text: "x\u00b2"; checkable: true; focusPolicy: Qt.NoFocus
                    width: 32; height: 24; padding: 0
                    checked: bar.ts.baseline === "super"
                    onClicked: bar.textStyle(JSON.stringify({ baseline: checked ? "super" : "normal" }))
                    ToolTip.visible: hovered; ToolTip.delay: 400; ToolTip.text: "Superscript (Ctrl+.)"
                }
                Button {
                    id: subButton
                    objectName: "textSub"
                    text: "x\u2082"; checkable: true; focusPolicy: Qt.NoFocus
                    width: 32; height: 24; padding: 0
                    checked: bar.ts.baseline === "sub"
                    onClicked: bar.textStyle(JSON.stringify({ baseline: checked ? "sub" : "normal" }))
                    ToolTip.visible: hovered; ToolTip.delay: 400; ToolTip.text: "Subscript (Ctrl+,)"
                }
                NumberBox {
                    id: spacingField
                    objectName: "textSpacing"
                    // A percentage of the font size in the card, document units in the bar.
                    readonly property real em: bar.compact ? (bar.ts.size === undefined ? 24 : bar.ts.size) / 100 : 1
                    label: bar.compact ? "\u2192" : "Spacing"
                    labelWidth: 0
                    tip: bar.compact ? "Letter spacing, as a percentage of the font size" : ""
                    boxWidth: bar.compact ? 48 : 74
                    unit: bar.compact ? "%" : ""
                    minimum: bar.compact ? -50 : -20; maximum: bar.compact ? 200 : 100
                    value: (bar.ts.letterSpacing === undefined ? 0 : bar.ts.letterSpacing) / em
                    onCommitted: (v) => bar.textStyle(JSON.stringify({ letterSpacing: v * em }))
                }
                Row {
                    id: textAlignRow
                    spacing: 2
                    Repeater {
                        model: [
                            { a: "start", tip: "Align left" },
                            { a: "center", tip: "Centre" },
                            { a: "end", tip: "Align right" },
                            { a: "justify", tip: "Justify" }
                        ]
                        delegate: AlignButton {
                            required property var modelData
                            objectName: "textAlign" + modelData.a
                            mode: modelData.a
                            tip: modelData.tip
                            checked: bar.ts.align === modelData.a
                            onClicked: bar.textStyle(JSON.stringify({ align: modelData.a }))
                        }
                    }
                }
                NumberBox {
                    id: lineField
                    objectName: "textLineHeight"
                    label: bar.compact ? "\u2191" : "Line"
                    tip: bar.compact ? "Line height" : ""
                    labelWidth: 0
                    boxWidth: bar.compact ? 48 : 74
                    unit: "%"
                    minimum: 50; maximum: 500
                    value: Math.round((bar.ts.lineHeight === undefined ? 1.2 : bar.ts.lineHeight) * 100)
                    onCommitted: (v) => bar.textStyle(JSON.stringify({ lineHeight: v / 100 }))
                }
            }

            // ---- Gradient tool hint ----
            Label {
                objectName: "gradientHint"
                visible: bar.gradientActive
                height: 24
                verticalAlignment: Text.AlignVCenter
                rightPadding: 12
                color: bar.inkDim
                font.pixelSize: 12
                text: "Drag on a shape for a linear gradient (Alt: radial). Drag the handles; click the line to add a colour stop."
            }
            // ---- Node options ----
            Flow {
                id: nodeGroup
                width: bar.compact ? flow.width : undefined
                objectName: "nodeGroup"
                visible: bar.nodeActive
                spacing: 6
                rightPadding: 12
                Button {
                    objectName: "nodeSmooth"
                    height: 24; padding: 8
                    text: bar.backend.nodeSmooth ? "Make corner" : "Make smooth"
                    enabled: bar.backend.nodeSelected
                    focusPolicy: Qt.NoFocus
                    onClicked: bar.backend.nodeToggleSmooth()
                    ToolTip.visible: hovered; ToolTip.delay: 400
                    ToolTip.text: "Switch the selected node between smooth and corner (C)"
                }
                Button {
                    objectName: "nodeBreak"
                    height: 24; padding: 8
                    text: "Break"
                    enabled: bar.backend.nodeSelected
                    focusPolicy: Qt.NoFocus
                    onClicked: bar.pathCommand("break")
                    ToolTip.visible: hovered; ToolTip.delay: 400
                    ToolTip.text: "Break the path at the selected node (Ctrl+Shift+K)"
                }
                Label {
                    visible: !bar.backend.nodeSelected
                    height: 24; verticalAlignment: Text.AlignVCenter
                    color: bar.inkDim
                    text: "Click a node. Double-click a line to add one."
                }
            }

        }

        Row {
            id: extraRow
            anchors { right: parent.right; top: parent.top }
            spacing: 4
        }
    }
}
