import QtQuick
import QtQuick.Controls

// The right-hand panel: collapsible sections, and the whole panel folds to a thin strip. Fill, stroke,
// size and transparency live in the options bar, and the path operations are in the Object menu; this holds the layers.
Rectangle {
    id: panel
    required property var backend
    // Folded to a thin strip until the user opens it.
    property bool expanded: false
    // Just the layers, always open: what the context menu shows.
    property bool layersOnly: false
    // The colour of the layers' names (the context menu's card has its own).
    property color ink: Theme.text
    readonly property real contentHeight: column.implicitHeight
    // Open the panel with the Layers section open (what a click on the folded strip's label does).
    readonly property bool layersOpen: layersSection.expanded
    function openLayers() {
        panel.expanded = true
        layersSection.expanded = true
    }
    function openColours() {
        panel.expanded = true
        colourSection.expanded = true
    }

    width: expanded || layersOnly ? 248 : 26
    color: Theme.window

    // The colour palette: a click sets the fill of the selection, Shift+click its stroke.
    function paint(c, shift) {
        if (shift) panel.backend.setStroke(c, true)
        else panel.backend.setFill(c, true)
    }
    function paintNone(shift) {
        if (shift) panel.backend.setStroke(panel.backend.styleStroke === "" ? "#000000" : panel.backend.styleStroke, false)
        else panel.backend.setFill(panel.backend.styleFill === "" ? "#000000" : panel.backend.styleFill, false)
    }
    // Twelve columns. The first row is no colour, then white to black in steps of ten percent
    // (0% is white, 100% black); then one row per hue, from the lightest shade to the darkest.
    readonly property int columns: 12
    readonly property var hueRows: [
        { name: "Red", h: 0 }, { name: "Orange", h: 28 }, { name: "Yellow", h: 52 }, { name: "Lime", h: 82 },
        { name: "Green", h: 125 }, { name: "Teal", h: 172 }, { name: "Cyan", h: 190 }, { name: "Blue", h: 212 },
        { name: "Indigo", h: 237 }, { name: "Purple", h: 280 }, { name: "Pink", h: 330 }
    ]
    readonly property var colourSwatches: {
        var out = []
        for (var g = 0; g <= 10; g++) {
            var v = Math.round(255 * (1 - g / 10))
            var hx = (v < 16 ? "0" : "") + v.toString(16)
            out.push({ color: "#" + hx + hx + hx, name: g === 0 ? "White" : (g === 10 ? "Black" : (g * 10) + "% grey") })
        }
        for (var r = 0; r < hueRows.length; r++)
            for (var k = 0; k < columns; k++)
                out.push({ color: String(Qt.hsla(hueRows[r].h / 360, 0.8, 0.94 - k * (0.80 / (columns - 1)), 1)),
                           name: hueRows[r].name + ", shade " + (k + 1) + " of " + columns })
        return out
    }
    // The colours picked: those of the selection, or with nothing selected the ones the next shape gets.
    // While letters of a text are being edited, theirs (when they have a colour of their own).
    readonly property string inkNow: {
        if (!panel.backend.textEditing || panel.backend.textStyle === "") return ""
        var c = JSON.parse(panel.backend.textStyle).color
        return c ? c : ""
    }
    readonly property string pickedFill: inkNow !== "" ? inkNow : panel.backend.selectionCount > 0
        ? (panel.backend.styleFillOn ? panel.backend.styleFill : "")
        : (panel.backend.newFillOn ? panel.backend.newFill : "")
    readonly property string pickedStroke: panel.backend.selectionCount > 0
        ? (panel.backend.styleStrokeOn ? panel.backend.styleStroke : "")
        : (panel.backend.newStrokeOn ? panel.backend.newStroke : "")

    Rectangle { width: 1; height: parent.height; color: Theme.divider }   // left edge

    Button {
        id: fold
        visible: !panel.layersOnly
        anchors { top: parent.top; left: parent.left; margins: 2 }
        width: 22; height: 24
        flat: true
        text: panel.expanded ? "»" : "«"
        onClicked: panel.expanded = !panel.expanded
        ToolTip.visible: hovered
        ToolTip.text: panel.expanded ? "Collapse panel" : "Expand panel"
    }

    // On the folded strip: the names of what is inside, written sideways. A click opens the panel on it.
    Column {
        id: stripLabels
        visible: !panel.expanded && !panel.layersOnly
        anchors { top: fold.bottom; topMargin: 8; left: parent.left; right: parent.right }
        spacing: 6
        Repeater {
            model: [ { name: "Colours", id: "coloursStrip", tip: "Open the Colours palette" },
                     { name: "Layers", id: "layersStrip", tip: "Open the Layers panel" } ]
            delegate: Item {
                id: stripItem
                required property var modelData
                objectName: modelData.id
                width: stripLabels.width
                height: stripText.implicitWidth + 20
                Label {
                    id: stripText
                    anchors.centerIn: parent
                    rotation: -90
                    text: stripItem.modelData.name
                    font.bold: true
                    color: stripHover.containsMouse ? Theme.textStrong : Theme.text
                }
                MouseArea {
                    id: stripHover
                    anchors.fill: parent
                    hoverEnabled: true
                    onClicked: stripItem.modelData.name === "Colours" ? panel.openColours() : panel.openLayers()
                }
                ToolTip.visible: stripHover.containsMouse
                ToolTip.delay: 450
                ToolTip.text: stripItem.modelData.tip
            }
        }
    }

    Flickable {
        anchors { top: panel.layersOnly ? parent.top : fold.bottom; topMargin: 4; left: parent.left; leftMargin: 1; right: parent.right; bottom: parent.bottom }
        visible: panel.expanded || panel.layersOnly
        contentHeight: column.implicitHeight
        clip: true
        boundsBehavior: Flickable.StopAtBounds

        Column {
            id: column
            width: parent.width
            spacing: 6

            Section {
                id: colourSection
                visible: !panel.layersOnly
                objectName: "colourSection"
                title: "Colours"
                width: column.width
                expanded: true

                Grid {
                    id: swatches
                    columns: panel.columns
                    spacing: 2
                    readonly property real cell: Math.floor((colourSection.width - 20 - spacing * (panel.columns - 1)) / panel.columns)

                    // No colour: a white square with a red slash. Click: no fill. Shift+click: no stroke.
                    Rectangle {
                        objectName: "swatchNone"
                        width: swatches.cell; height: swatches.cell
                        radius: 2
                        color: "#ffffff"
                        border.color: noneArea.containsMouse ? Theme.accent : Theme.border
                        Rectangle { anchors.centerIn: parent; width: parent.width * 1.25; height: 2; rotation: -45; color: "#e53935" }
                        // Ringed when the fill (white ring) or the stroke (blue ring) is off.
                        Rectangle { anchors.fill: parent; anchors.margins: -2; radius: 3; color: "transparent"; border.width: 2; border.color: "#ffffff"; visible: panel.pickedFill === "" }
                        Rectangle { anchors.fill: parent; anchors.margins: panel.pickedFill === "" ? 1 : -2; radius: 2; color: "transparent"; border.width: 2; border.color: Theme.accent; visible: panel.pickedStroke === "" }
                        MouseArea {
                            id: noneArea
                            anchors.fill: parent
                            hoverEnabled: true
                            onClicked: (m) => panel.paintNone((m.modifiers & Qt.ShiftModifier) !== 0)
                        }
                        ToolTip.visible: noneArea.containsMouse
                        ToolTip.delay: 400
                        ToolTip.text: "No colour: click for no fill, Shift+click for no stroke"
                    }
                    Repeater {
                        model: panel.colourSwatches
                        delegate: Rectangle {
                            id: sw
                            required property var modelData
                            required property int index
                            objectName: "swatch" + index
                            width: swatches.cell; height: swatches.cell
                            radius: 2
                            color: modelData.color
                            readonly property bool isFill: panel.pickedFill !== "" && panel.pickedFill.toLowerCase() === modelData.color
                            readonly property bool isStroke: panel.pickedStroke !== "" && panel.pickedStroke.toLowerCase() === modelData.color
                            border.color: swArea.containsMouse ? Theme.accent : Theme.border
                            z: isFill || isStroke ? 2 : 0
                            // The picked colours: a white ring with a dark edge for the fill, a blue ring for the stroke.
                            Rectangle {
                                visible: sw.isFill
                                anchors.fill: parent; anchors.margins: -2; radius: 3
                                color: "transparent"; border.width: 2; border.color: "#ffffff"
                                Rectangle { anchors.fill: parent; anchors.margins: -1; radius: 4; color: "transparent"; border.width: 1; border.color: "#000000" }
                            }
                            Rectangle {
                                visible: sw.isStroke
                                anchors.fill: parent; anchors.margins: sw.isFill ? 1 : -2; radius: 2
                                color: "transparent"; border.width: 2; border.color: Theme.accent
                            }
                            MouseArea {
                                id: swArea
                                anchors.fill: parent
                                hoverEnabled: true
                                onClicked: (m) => panel.paint(sw.modelData.color, (m.modifiers & Qt.ShiftModifier) !== 0)
                            }
                            ToolTip.visible: swArea.containsMouse
                            ToolTip.delay: 400
                            ToolTip.text: sw.modelData.name + " (" + sw.modelData.color + "): click for fill, Shift+click for stroke"
                        }
                    }
                }
            }

            Section {
                id: layersSection
                title: "Layers"
                width: column.width
                expanded: panel.layersOnly     // folded when the app starts; click the header to open it

                readonly property var layers: panel.backend.layersJson === "" ? [] : JSON.parse(panel.backend.layersJson)
                readonly property var active: {
                    for (var i = 0; i < layers.length; i++) if (layers[i].active) return layers[i]
                    return null
                }

                Column {
                    id: layerList
                    width: parent.width
                    spacing: 2

                    Repeater {
                        model: layersSection.layers
                        delegate: Rectangle {
                            id: row
                            required property var modelData
                            property bool editing: false
                            width: layerList.width
                            height: 30
                            radius: 3
                            color: modelData.active ? Theme.rowActive : (rowArea.containsMouse ? Theme.row : "transparent")

                            MouseArea {
                                id: rowArea
                                anchors.fill: parent
                                hoverEnabled: true
                                onClicked: panel.backend.setActiveLayer(row.modelData.id)
                                onDoubleClicked: { panel.backend.setActiveLayer(row.modelData.id); row.editing = true; nameEdit.forceActiveFocus(); nameEdit.selectAll() }
                            }
                            Label {
                                id: eye
                                anchors { left: parent.left; leftMargin: 6; verticalCenter: parent.verticalCenter }
                                text: row.modelData.visible ? "\u25C9" : "\u25CB"
                                color: row.modelData.visible ? panel.ink : Theme.textOff
                                font.pixelSize: 16
                                MouseArea {
                                    anchors { fill: parent; margins: -4 }
                                    onClicked: panel.backend.setLayerVisible(row.modelData.id, !row.modelData.visible)
                                    ToolTip.visible: containsMouse
                                    ToolTip.text: row.modelData.visible ? "Hide layer" : "Show layer"
                                    hoverEnabled: true
                                }
                            }
                            Label {
                                visible: !row.editing
                                anchors { left: eye.right; leftMargin: 8; right: count.left; rightMargin: 6; verticalCenter: parent.verticalCenter }
                                text: row.modelData.name
                                elide: Text.ElideRight
                                color: row.modelData.visible ? panel.ink : Theme.textOff
                                font.bold: row.modelData.active
                            }
                            TextField {
                                id: nameEdit
                                visible: row.editing
                                anchors { left: eye.right; leftMargin: 4; right: count.left; rightMargin: 4; verticalCenter: parent.verticalCenter }
                                height: 24
                                text: row.modelData.name
                                onAccepted: { panel.backend.renameLayer(row.modelData.id, text); row.editing = false }
                                onActiveFocusChanged: if (!activeFocus && row.editing) { panel.backend.renameLayer(row.modelData.id, text); row.editing = false }
                                Keys.onEscapePressed: { text = row.modelData.name; row.editing = false }
                            }
                            Label {
                                id: count
                                anchors { right: parent.right; rightMargin: 8; verticalCenter: parent.verticalCenter }
                                text: row.modelData.count
                                color: panel.layersOnly ? panel.ink : Theme.textDim
                            }
                        }
                    }
                }

                Row {
                    spacing: 4
                    Button { text: "+"; implicitWidth: 40; onClicked: panel.backend.addLayer(); ToolTip.visible: hovered; ToolTip.text: "Add layer" }
                    Button {
                        text: "\u25B2"
                        implicitWidth: 40
                        enabled: layersSection.active !== null
                        onClicked: panel.backend.moveLayer(layersSection.active.id, 1)
                        ToolTip.visible: hovered; ToolTip.text: "Move layer up"
                    }
                    Button {
                        text: "\u25BC"
                        implicitWidth: 40
                        enabled: layersSection.active !== null
                        onClicked: panel.backend.moveLayer(layersSection.active.id, -1)
                        ToolTip.visible: hovered; ToolTip.text: "Move layer down"
                    }
                    Button {
                        text: "Delete"
                        implicitWidth: 76
                        enabled: layersSection.active !== null && layersSection.layers.length > 1
                        onClicked: panel.backend.deleteLayer(layersSection.active.id)
                    }
                }
            }
        }
    }
}
