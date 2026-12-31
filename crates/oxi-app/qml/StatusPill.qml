import QtQuick
import QtQuick.Controls

// A small floating pill at the bottom-right of the canvas, in the same dark glass as the tool dock:
// the zoom, a Fit button, and the two snap toggles. Like the dock it is an overlay, so it never
// changes the canvas's size, and it slides away and fades with the rest of the interface.
Item {
    id: pill
    // A menu entry that shows when it cannot be used: the palette gives a disabled one no look of its own.
    component DimItem: MenuItem { opacity: enabled ? 1 : 0.4 }
    // Screen pixels per document unit (1 is 100%), and the zoom step it is (4 steps per doubling).
    property real zoom: 1
    property int zoomIndex: 0
    // Lit when Fit was used and the zoom has not changed since.
    property bool fitActive: false
    // Whether the W x H link keeps proportions, and whether Alt is down (it flips what the link says
    // for a scale-handle drag). The lock shows what a drag does now.
    property bool linked: false
    property bool altDown: false
    readonly property bool lockOn: linked !== altDown
    signal lockToggled()
    // The size of what is selected (without strokes), in the document's unit, shown first with the proportion
    // lock between width and height. Nothing shows when nothing is selected.
    property bool hasSize: false
    property real sizeW: 0
    property real sizeH: 0
    property string sizeUnit: ""
    function fmt(v) { return String(Number((v || 0).toFixed(2))) }
    // The snap actions (checkable), owned by the window so the menu and the keys share them.
    property var gridAction
    property var snapAction
    property var guidesAction
    // The pages: how many there are and the one being worked on (from 0), and the actions for the
    // pages menu (prev, next, add, duplicate, remove, up, down), owned by the window.
    property int pageCount: 1
    property int pageIndex: 0
    property var pageActions: ({})
    readonly property alias pageMenuPopup: pageMenu
    // The colours most used in the document (a few), as strings; a click paints the selection's fill,
    // Shift+click its stroke.
    property var docColors: []
    signal swatchClicked(string color, bool stroke)
    // Slide in and fade in when true, out when false.
    property bool shown: true
    signal fit()
    // The zoom presets menu (a popup, so not among the children), for the scenarios.
    readonly property alias zoomMenuPopup: zoomMenu
    // Go to the zoom step `index` (centred on the view).
    signal zoomTo(int index)
    // The presets, as zoom steps: the zoom moves in quarter-octave steps, so 150% itself does not
    // exist; 141% is the nearest step below it.
    readonly property var presets: [-8, -4, -2, 0, 2, 4, 8, 12]
    function percentOf(index) { return Math.round(Math.pow(2, index / 4) * 100) }
    readonly property int gap: 10
    width: row.implicitWidth + 14
    height: 30
    anchors.right: parent.right
    anchors.rightMargin: gap
    anchors.bottom: parent.bottom
    anchors.bottomMargin: shown ? gap : -(height + 8)
    opacity: shown ? 1 : 0
    visible: opacity > 0.01
    Behavior on anchors.bottomMargin { NumberAnimation { duration: 160; easing.type: Easing.OutCubic } }
    Behavior on opacity { NumberAnimation { duration: 140 } }

    Rectangle {
        anchors.fill: parent
        radius: 15
        color: Theme.glass
        border.color: Theme.divider
        border.width: 1
        // A click on the pill's own background must not reach the canvas under it.
        MouseArea { anchors.fill: parent; hoverEnabled: true }
    }

    Row {
        id: row
        anchors.centerIn: parent
        spacing: 2
        // The selection's size, with the proportion lock between its width and height.
        Row {
            id: sizeGroup
            objectName: "sizeReadout"
            visible: pill.hasSize
            spacing: 2
            height: 22
            Label {
                objectName: "sizeWLabel"
                height: parent.height
                verticalAlignment: Text.AlignVCenter
                leftPadding: 6
                font.pixelSize: 12
                color: Theme.text
                text: "W " + pill.fmt(pill.sizeW)
                ToolTip.visible: wMouse.containsMouse
                ToolTip.delay: 450
                ToolTip.text: "Width of the selection in " + pill.sizeUnit + ", without strokes"
                MouseArea { id: wMouse; anchors.fill: parent; hoverEnabled: true }
            }
        // The proportion lock, as in the options bar: two chain links, joined when scaling keeps the
        // proportions. Holding Alt flips it for the drag, and it shows that at once.
        Chip {
            objectName: "lockChip"
            leadingWidth: 22
            active: pill.lockOn
            tip: (pill.lockOn ? "Scaling keeps the proportions" : "Scaling changes width and height separately")
                 + (pill.altDown ? " while Alt is held" : ". Hold Alt to flip it for one drag.") + " Click to change it."
            onClicked: pill.lockToggled()
            Item {
                anchors.fill: parent
                Rectangle {
                    width: 11; height: 7; radius: 3.5; y: 7.5; x: pill.lockOn ? 3.5 : 0.5
                    color: "transparent"; border.width: 1.6; border.color: pill.lockOn ? "white" : Theme.textDim
                    Behavior on x { NumberAnimation { duration: 90 } }
                }
                Rectangle {
                    width: 11; height: 7; radius: 3.5; y: 7.5; x: pill.lockOn ? 8.5 : 11.5
                    color: "transparent"; border.width: 1.6; border.color: pill.lockOn ? "white" : Theme.textDim
                    Behavior on x { NumberAnimation { duration: 90 } }
                }
            }
        }
            Label {
                objectName: "sizeHLabel"
                height: parent.height
                verticalAlignment: Text.AlignVCenter
                rightPadding: 4
                font.pixelSize: 12
                color: Theme.text
                text: "H " + pill.fmt(pill.sizeH) + " " + pill.sizeUnit
                ToolTip.visible: hMouse.containsMouse
                ToolTip.delay: 450
                ToolTip.text: "Height of the selection in " + pill.sizeUnit + ", without strokes"
                MouseArea { id: hMouse; anchors.fill: parent; hoverEnabled: true }
            }
        }
        Item {
            visible: pill.hasSize
            width: 9; height: 22
            Rectangle { anchors.centerIn: parent; width: 1; height: 14; color: "#40ffffff" }
        }
        // The document's own colours.
        Row {
            id: used
            objectName: "usedColours"
            visible: pill.docColors.length > 0
            spacing: 3
            height: 22
            Repeater {
                model: pill.docColors
                delegate: Item {
                    id: usedCell
                    required property string modelData
                    width: 16; height: 22
                    Rectangle {
                        anchors.centerIn: parent
                        width: 14; height: 14; radius: 3
                        color: usedCell.modelData
                        border.color: usedArea.containsMouse ? Theme.accent : "#60ffffff"
                    }
                    MouseArea {
                        id: usedArea
                        anchors.fill: parent
                        hoverEnabled: true
                        onClicked: (m) => pill.swatchClicked(usedCell.modelData, (m.modifiers & Qt.ShiftModifier) !== 0)
                    }
                    ToolTip.visible: usedArea.containsMouse
                    ToolTip.delay: 400
                    ToolTip.text: usedCell.modelData + " (used in the document): click for fill, Shift+click for stroke"
                }
            }
        }
        Item {
            visible: used.visible
            width: 9; height: 22
            Rectangle { anchors.centerIn: parent; width: 1; height: 14; color: "#40ffffff" }
        }
        // The pages: "Page 2 / 5", and a click for the page menu.
        Rectangle {
            id: pageButton
            objectName: "pageButton"
            implicitWidth: pageLabel.implicitWidth + 28
            implicitHeight: 22
            radius: 11
            color: pageMenu.opened ? Theme.surfaceHover : (pageMouse.containsMouse ? Theme.hover : "transparent")
            Behavior on color { ColorAnimation { duration: 110 } }
            Label {
                id: pageLabel
                x: 9
                anchors.verticalCenter: parent.verticalCenter
                font.pixelSize: 12
                color: pageMouse.containsMouse || pageMenu.opened ? "white" : Theme.text
                text: "Page " + (pill.pageIndex + 1) + " / " + pill.pageCount
            }
            Canvas {
                id: pageArrow
                x: parent.width - 16; y: 9; width: 8; height: 5
                onPaint: {
                    var c = getContext("2d")
                    c.reset()
                    c.fillStyle = pageMouse.containsMouse || pageMenu.opened ? "#ffffff" : "#a9adb8"
                    c.beginPath(); c.moveTo(0, 0); c.lineTo(8, 0); c.lineTo(4, 5); c.closePath(); c.fill()
                }
                Connections { target: pageMouse; function onContainsMouseChanged() { pageArrow.requestPaint() } }
                Connections { target: pageMenu; function onOpenedChanged() { pageArrow.requestPaint() } }
            }
            MouseArea {
                id: pageMouse
                anchors.fill: parent
                hoverEnabled: true
                onClicked: pageMenu.opened ? pageMenu.close() : pageMenu.open()
            }
            ToolTip.visible: pageMouse.containsMouse && !pageMenu.opened
            ToolTip.delay: 450
            ToolTip.text: "Pages"
            Menu {
                id: pageMenu
                objectName: "pageMenu"
                y: -height - 6
                DimItem { action: pill.pageActions.prev }
                DimItem { action: pill.pageActions.next }
                MenuSeparator {}
                DimItem { action: pill.pageActions.add }
                DimItem { action: pill.pageActions.duplicate }
                DimItem { action: pill.pageActions.remove }
                MenuSeparator {}
                DimItem { action: pill.pageActions.up }
                DimItem { action: pill.pageActions.down }
            }
        }
        Item {
            width: 5; height: 22
        }
        // The zoom: click for the presets.
        Rectangle {
            id: zoomButton
            objectName: "zoomReadout"
            property string text: Math.round(pill.zoom * 100) + "%"
            implicitWidth: zoomLabel.implicitWidth + 28
            implicitHeight: 22
            radius: 11
            color: zoomMenu.opened ? Theme.surfaceHover : (zoomMouse.containsMouse ? Theme.hover : "transparent")
            Behavior on color { ColorAnimation { duration: 110 } }
            Label {
                id: zoomLabel
                x: 9
                anchors.verticalCenter: parent.verticalCenter
                font.pixelSize: 12
                color: zoomMouse.containsMouse || zoomMenu.opened ? "white" : Theme.text
                text: zoomButton.text
            }
            // A small down-pointing arrow.
            Canvas {
                id: arrow
                x: parent.width - 16; y: 9; width: 8; height: 5
                onPaint: {
                    var c = getContext("2d")
                    c.reset()
                    c.fillStyle = zoomMouse.containsMouse || zoomMenu.opened ? "#ffffff" : "#a9adb8"
                    c.beginPath(); c.moveTo(0, 0); c.lineTo(8, 0); c.lineTo(4, 5); c.closePath(); c.fill()
                }
                Connections { target: zoomMouse; function onContainsMouseChanged() { arrow.requestPaint() } }
                Connections { target: zoomMenu; function onOpenedChanged() { arrow.requestPaint() } }
            }
            MouseArea {
                id: zoomMouse
                anchors.fill: parent
                hoverEnabled: true
                onClicked: zoomMenu.opened ? zoomMenu.close() : zoomMenu.open()
            }
            ToolTip.visible: zoomMouse.containsMouse && !zoomMenu.opened
            ToolTip.delay: 450
            ToolTip.text: "Zoom"
            Menu {
                id: zoomMenu
                objectName: "zoomMenu"
                y: -height - 6
                Repeater {
                    model: pill.presets
                    delegate: MenuItem {
                        required property int modelData
                        objectName: "zoomPreset" + modelData
                        text: pill.percentOf(modelData) + "%"
                        checkable: true
                        checked: pill.zoomIndex === modelData
                        autoExclusive: true
                        onTriggered: pill.zoomTo(modelData)
                    }
                }
            }
        }
        Chip { objectName: "fitChip"; text: "Fit"; tip: "Zoom to fit the whole drawing"; active: pill.fitActive; onClicked: pill.fit() }
        // A thin divider, then the two snap switches under their caption.
        Item { width: 9; height: 22; Rectangle { anchors.centerIn: parent; width: 1; height: 14; color: "#40ffffff" } }
        Label {
            height: 22
            verticalAlignment: Text.AlignVCenter
            rightPadding: 3
            font.pixelSize: 12
            color: Theme.textDim
            text: "Snap"
        }
        Chip {
            objectName: "gridChip"
            text: "Grid"; tip: "Snap to the grid (G)"
            active: pill.gridAction ? pill.gridAction.checked : false
            onClicked: if (pill.gridAction) pill.gridAction.trigger()
        }
        Chip {
            objectName: "snapChip"
            text: "Objects"; tip: "Snap to other objects (S)"
            active: pill.snapAction ? pill.snapAction.checked : false
            onClicked: if (pill.snapAction) pill.snapAction.trigger()
        }
        Chip {
            objectName: "guidesChip"
            text: "Guides"; tip: "Snap to guide lines"
            active: pill.guidesAction ? pill.guidesAction.checked : false
            onClicked: if (pill.guidesAction) pill.guidesAction.trigger()
        }
    }
}
