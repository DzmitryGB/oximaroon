import QtQuick
import QtQuick.Controls

// The right-hand panel: collapsible sections, and the whole panel folds to a thin strip. Fill, stroke,
// size and transparency live in the options bar, and the path operations are in the Object menu; this holds the layers.
Rectangle {
    id: panel
    required property var backend
    // Folded to a thin strip until the user opens it.
    property bool expanded: false
    // Open the panel with the Layers section open (what a click on the folded strip's label does).
    readonly property bool layersOpen: layersSection.expanded
    function openLayers() {
        panel.expanded = true
        layersSection.expanded = true
    }

    width: expanded ? 248 : 26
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
    readonly property var greys: ["#ffffff", "#e0e0e0", "#c4c4c4", "#a8a8a8", "#8c8c8c", "#707070", "#545454", "#383838", "#1c1c1c", "#000000"]
    readonly property var hues: ["#e53935", "#fb8c00", "#fdd835", "#c0ca33", "#43a047", "#00897b", "#00acc1", "#1e88e5", "#3949ab", "#8e24aa", "#d81b60"]
    readonly property var palette: {
        var out = []
        for (var i = 0; i < greys.length; i++) out.push(greys[i])
        for (var j = 0; j < hues.length; j++) out.push(String(Qt.lighter(hues[j], 1.55)))
        for (var k = 0; k < hues.length; k++) out.push(hues[k])
        for (var m = 0; m < hues.length; m++) out.push(String(Qt.darker(hues[m], 1.6)))
        return out
    }

    Rectangle { width: 1; height: parent.height; color: Theme.divider }   // left edge

    Button {
        id: fold
        anchors { top: parent.top; left: parent.left; margins: 2 }
        width: 22; height: 24
        flat: true
        text: panel.expanded ? "»" : "«"
        onClicked: panel.expanded = !panel.expanded
        ToolTip.visible: hovered
        ToolTip.text: panel.expanded ? "Collapse panel" : "Expand panel"
    }

    // On the folded strip: the name of what is inside, written sideways. A click opens the panel on it.
    Item {
        id: stripLabel
        objectName: "layersStrip"
        visible: !panel.expanded
        anchors { top: fold.bottom; topMargin: 8; left: parent.left; right: parent.right }
        height: stripText.implicitWidth + 20
        Label {
            id: stripText
            anchors.centerIn: parent
            rotation: -90
            text: "Layers"
            font.bold: true
            color: stripHover.containsMouse ? Theme.textStrong : Theme.text
        }
        MouseArea {
            id: stripHover
            anchors.fill: parent
            hoverEnabled: true
            onClicked: panel.openLayers()
        }
        ToolTip.visible: stripHover.containsMouse
        ToolTip.delay: 450
        ToolTip.text: "Open the Layers panel"
    }

    Flickable {
        anchors { top: fold.bottom; topMargin: 4; left: parent.left; leftMargin: 1; right: parent.right; bottom: parent.bottom }
        visible: panel.expanded
        contentHeight: column.implicitHeight
        clip: true
        boundsBehavior: Flickable.StopAtBounds

        Column {
            id: column
            width: parent.width
            spacing: 6

            Section {
                id: colourSection
                objectName: "colourSection"
                title: "Colours"
                width: column.width
                expanded: true

                Grid {
                    id: swatches
                    columns: 11
                    spacing: 2
                    readonly property real cell: Math.floor((colourSection.width - 20 - spacing * 10) / 11)

                    // No colour: a white square with a red slash. Click: no fill. Shift+click: no stroke.
                    Rectangle {
                        objectName: "swatchNone"
                        width: swatches.cell; height: swatches.cell
                        radius: 2
                        color: "#ffffff"
                        border.color: noneArea.containsMouse ? Theme.accent : Theme.border
                        Rectangle { anchors.centerIn: parent; width: parent.width * 1.25; height: 2; rotation: -45; color: "#e53935" }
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
                        model: panel.palette
                        delegate: Rectangle {
                            id: sw
                            required property string modelData
                            required property int index
                            objectName: "swatch" + index
                            width: swatches.cell; height: swatches.cell
                            radius: 2
                            color: modelData
                            border.color: swArea.containsMouse ? Theme.accent : Theme.border
                            MouseArea {
                                id: swArea
                                anchors.fill: parent
                                hoverEnabled: true
                                onClicked: (m) => panel.paint(sw.modelData, (m.modifiers & Qt.ShiftModifier) !== 0)
                            }
                            ToolTip.visible: swArea.containsMouse
                            ToolTip.delay: 400
                            ToolTip.text: sw.modelData + ": click for fill, Shift+click for stroke"
                        }
                    }
                }
            }

            Section {
                id: layersSection
                title: "Layers"
                width: column.width
                expanded: false     // folded when the app starts; click the header to open it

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
                                color: row.modelData.visible ? Theme.text : Theme.textOff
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
                                color: row.modelData.visible ? Theme.text : Theme.textOff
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
                                color: Theme.textDim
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
