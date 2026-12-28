import QtQuick
import QtQuick.Controls
import QtQuick.Shapes

// The tool dock: a rounded, translucent pill that floats over the canvas, on whichever side the
// settings say. Icons grow a little under the pointer (as in the GNOME dock), the active tool is
// lit, and the whole dock slides and fades when it is shown or hidden.
//
// It is an overlay on purpose: it never changes the canvas's size, so showing, hiding or
// animating it costs no re-rendering. The icons are drawn from SVG path data (no image files), so
// they are crisp at any scale and take their colour from the state.
Item {
    id: dock

    // "left", "right", "top" or "bottom".
    property string side: "left"
    // Room to leave at the left and top edges for the rulers.
    property real inset: 0
    // More room at the top edge, for a bar laid over the canvas (the view strip of the context menu).
    property real topInset: 0
    // The active tool number (-1 is Select, as in the window).
    property int current: -1
    // Slide in and fade in when true, out when false.
    property bool shown: true
    // The key for each tool, by tool number, as bound now (empty: none). Falls back to the built-in letter.
    property var keyLabels: ({})
    function keyHint(t) {
        var k = keyLabels[String(t.tool)]
        if (k === undefined) k = t.key
        return k === "" ? "" : "  (" + k + ")"
    }
    signal picked(int tool)

    // The ready-made shapes behind the "Shapes" button, with their icons (24 x 24 outlines). The tool
    // numbers are the ones the backend knows (10 and up).
    readonly property var shapePresets: [
        { name: "Triangle", tool: 10, d: "M12 4.6 L20.5 19.4 L3.5 19.4 Z" },
        { name: "Right triangle", tool: 11, d: "M3.5 3.5 L20.5 20.5 L3.5 20.5 Z" },
        { name: "Diamond", tool: 12, d: "M12 3.5 L20.5 12 L12 20.5 L3.5 12 Z" },
        { name: "Pentagon", tool: 13, d: "M12 3.9 L20.5 10.1 L17.3 20.1 L6.7 20.1 L3.5 10.1 Z" },
        { name: "Hexagon", tool: 14, d: "M20.5 12 L16.2 19.4 L7.8 19.4 L3.5 12 L7.7 4.6 L16.2 4.6 Z" },
        { name: "Octagon", tool: 15, d: "M20.5 15.5 L15.5 20.5 L8.5 20.5 L3.5 15.5 L3.5 8.5 L8.5 3.5 L15.5 3.5 L20.5 8.5 Z" },
        { name: "4-point star", tool: 16, d: "M12 3.5 L14.4 9.6 L20.5 12 L14.4 14.4 L12 20.5 L9.6 14.4 L3.5 12 L9.6 9.6 Z" },
        { name: "5-point star", tool: 17, d: "M12 3.9 L14 10.1 L20.5 10.1 L15.2 13.9 L17.3 20.1 L12 16.3 L6.7 20.1 L8.8 13.9 L3.5 10.1 L10 10.1 Z" },
        { name: "6-point star", tool: 18, d: "M12 3.5 L14.1 8.3 L19.4 7.8 L16.2 12 L19.4 16.2 L14.1 15.7 L12 20.5 L9.9 15.7 L4.6 16.2 L7.8 12 L4.6 7.7 L9.9 8.3 Z" },
        { name: "Heart", tool: 19, d: "M12 19.8 L10.8 18.7 C6.4 14.7 3.5 12.1 3.5 8.9 C3.5 6.3 5.6 4.2 8.2 4.2 C9.7 4.2 11.1 4.9 12 6 C12.9 4.9 14.3 4.2 15.8 4.2 C18.4 4.2 20.5 6.3 20.5 8.9 C20.5 12.1 17.6 14.7 13.2 18.7 L12 19.8 Z" },
        { name: "Arrow", tool: 20, d: "M3.5 8.6 L13.7 8.6 L13.7 3.5 L20.5 12 L13.7 20.5 L13.7 15.4 L3.5 15.4 Z" },
        { name: "Cross", tool: 21, d: "M9.2 3.5 L14.8 3.5 L14.8 9.2 L20.5 9.2 L20.5 14.8 L14.8 14.8 L14.8 20.5 L9.2 20.5 L9.2 14.8 L3.5 14.8 L3.5 9.2 L9.2 9.2 Z" }
    ]
    readonly property alias shapesPopup: flyout
    // The shape the button shows and draws: the last one picked, the first at the start.
    property int shapeTool: 10
    onCurrentChanged: if (current >= 10 && current <= 21) shapeTool = current
    readonly property var shapeNow: shapePresets[Math.max(0, Math.min(shapePresets.length - 1, shapeTool - 10))]
    // Open the list of shapes beside the button.
    function openShapes(button) {
        var p = button.mapToItem(dock, 0, 0)
        if (vertical) {
            flyout.x = side === "left" ? dock.width + 6 : -flyout.width - 6
            flyout.y = p.y + button.height / 2 - flyout.height / 2
        } else {
            flyout.x = p.x + button.width / 2 - flyout.width / 2
            flyout.y = side === "top" ? dock.height + 6 : -flyout.height - 6
        }
        flyout.open()
    }

    readonly property bool vertical: side === "left" || side === "right"
    readonly property int cell: 40
    readonly property int gap: 10          // distance from the window edge
    // How far the dock sits outside its resting place while hidden: toward its own edge.
    readonly property real hideShift: (vertical ? pill.width : pill.height) + gap

    // The tools, in groups (a bigger space separates groups). `d` is the icon as SVG path data
    // in a 24 x 24 box, drawn with a round-capped stroke.
    readonly property var tools: [
        { name: "Select", tool: -1, key: "V", space: 0,
          d: "M6 3.5 L6 18.5 L9.6 15.2 L12.4 20.8 L14.8 19.6 L12 14 L17 13.6 Z" },
        { name: "Rectangle", tool: 0, key: "R", space: 1,
          d: "M7 5 H17 A2 2 0 0 1 19 7 V17 A2 2 0 0 1 17 19 H7 A2 2 0 0 1 5 17 V7 A2 2 0 0 1 7 5 Z" },
        { name: "Ellipse", tool: 1, key: "E", space: 0,
          d: "M12 5 C16.4 5 20 8.1 20 12 C20 15.9 16.4 19 12 19 C7.6 19 4 15.9 4 12 C4 8.1 7.6 5 12 5 Z" },
        { name: "Line", tool: 2, key: "L", space: 0,
          d: "M5.5 18.5 L18.5 5.5 M4 17 H7 V20 H4 Z M17 4 H20 V7 H17 Z" },
        // One button for all the ready-made shapes: it shows the last one used and opens the list.
        { name: "Shapes", tool: 10, key: "", space: 0, group: true, d: "" },
        { name: "Pen", tool: 5, key: "P", space: 1,
          d: "M12 3 L17.5 10.5 L14.5 15 H9.5 L6.5 10.5 Z M12 15 V21 M12 9.2 A1.4 1.4 0 1 0 12.01 9.2" },
        { name: "Node", tool: 6, key: "A", space: 0,
          d: "M5 18 C7 5 17 5 19 18 M3.5 16.5 H6.5 V19.5 H3.5 Z M17.5 16.5 H20.5 V19.5 H17.5 Z M12 6.2 A1.2 1.2 0 1 0 12.01 6.2" },
        { name: "Text", tool: 7, key: "T", space: 0,
          d: "M5.5 7 V5 H18.5 V7 M12 5 V19.5 M9 19.5 H15" },
        { name: "Text on path", tool: 9, key: "", space: 0,
          d: "M4 18.5 C7 9.5 17 9.5 20 18.5 M9.5 5 H14.5 M12 5 V9.2" },
        { name: "Gradient", tool: 8, key: "F", space: 0,
          d: "M4.5 5 H19.5 V19 H4.5 Z M7.5 16.5 L16.5 7.5 M6.4 17.6 A1.5 1.5 0 1 0 6.41 17.6 M17.6 6.4 A1.5 1.5 0 1 0 17.61 6.4" },
        // One handle on the selected shape: its distance and direction from the shape set the shadow.
        { name: "Shadow", tool: 30, key: "", space: 0,
          d: "M4.5 4.5 H14.5 V14.5 H4.5 Z M17.5 8.5 V17.5 H8.5" },
        { name: "Hand", tool: 3, key: "H", space: 1,
          d: "M8.5 12.5 V6.5 A1.25 1.25 0 0 1 11 6.5 V11 M11 11 V4.8 A1.25 1.25 0 0 1 13.5 4.8 V11 M13.5 11 V5.8 A1.25 1.25 0 0 1 16 5.8 V12 M16 12 V8.6 A1.25 1.25 0 0 1 18.5 8.6 V15 C18.5 18.6 16.2 20.5 13.2 20.5 C10.6 20.5 9.4 19.4 8.2 17.4 L5.8 13.4 A1.2 1.2 0 0 1 7.9 12.2 L8.5 13.2" },
        { name: "Zoom", tool: 4, key: "Z", space: 0,
          d: "M10.5 4.5 A6 6 0 1 0 10.51 4.5 Z M15 15 L19.8 19.8" }
    ]

    width: (vertical ? 1 : count()) * cell + 12 + (vertical ? 0 : extra())
    height: (vertical ? count() : 1) * cell + 12 + (vertical ? extra() : 0)
    function count() { return tools.length }
    function extra() { var e = 0; for (var i = 0; i < tools.length; i++) e += tools[i].space * 10; return e }

    // Resting place, per side. This follows the canvas at once (when everything comes back the canvas
    // gets shorter, and the dock's middle moves with it); only the slide below is animated, so the
    // dock travels straight into its final place instead of drifting there.
    readonly property real restX: side === "left" ? gap + inset : side === "right" ? parent.width - width - gap : (parent.width - width) / 2
    readonly property real restY: side === "top" ? gap + Math.max(inset, topInset) : side === "bottom" ? parent.height - height - gap : (parent.height - height) / 2
    readonly property real offX: side === "left" ? -hideShift : side === "right" ? hideShift : 0
    readonly property real offY: side === "top" ? -hideShift : side === "bottom" ? hideShift : 0
    // 1 when shown, 0 when hidden, animated in between.
    property real amount: shown ? 1 : 0
    Behavior on amount { NumberAnimation { duration: 160; easing.type: Easing.OutCubic } }
    x: restX + offX * (1 - amount)
    y: restY + offY * (1 - amount)
    opacity: Math.min(1, amount * 1.15)
    visible: amount > 0.01

    Rectangle {
        id: pill
        anchors.fill: parent
        radius: 16
        color: Theme.glass
        border.color: Theme.divider
        border.width: 1
        // A click on the pill's own background must not reach the canvas under it and draw.
        MouseArea { anchors.fill: parent; hoverEnabled: true }
    }

    Grid {
        id: grid
        anchors.centerIn: parent
        // Only the columns are given: the rows follow from them, so the number of tools changing
        // before this does cannot leave more items than cells (which warns).
        columns: dock.vertical ? 1 : Math.max(1, dock.tools.length)
        spacing: 0
        Repeater {
            model: dock.tools
            delegate: Item {
                id: cellItem
                required property var modelData
                required property int index
                readonly property bool group: modelData.group === true
                readonly property bool active: group ? dock.current >= 10 && dock.current <= 21 : dock.current === modelData.tool
                width: dock.vertical ? dock.cell : dock.cell + modelData.space * 10
                height: dock.vertical ? dock.cell + modelData.space * 10 : dock.cell

                // The button's hit box, inside its cell (the cell's extra space is the group gap). It
                // never changes size: only the picture inside it grows, so the pointer cannot make
                // the thing under it move away.
                Item {
                    id: button
                    objectName: "tool" + cellItem.modelData.tool
                    width: dock.cell; height: dock.cell
                    x: dock.vertical ? 0 : cellItem.width - dock.cell
                    y: dock.vertical ? cellItem.height - dock.cell : 0
                    // How much the picture has grown (1 at rest).
                    readonly property real grow: face.scale

                    Item {
                      id: face
                      anchors.fill: parent
                      scale: mouse.containsMouse ? 1.16 : 1
                      Behavior on scale { NumberAnimation { duration: 110; easing.type: Easing.OutCubic } }

                    Rectangle {
                        anchors { fill: parent; margins: 3 }
                        radius: 11
                        color: cellItem.active ? Theme.accent : (mouse.containsMouse ? Theme.hover : "transparent")
                        Behavior on color { ColorAnimation { duration: 110 } }
                    }
                    // The icon: a round-capped stroke of the path data, scaled from its 24-unit box.
                    Shape {
                        width: 24; height: 24
                        anchors.centerIn: parent
                        scale: 22 / 24
                        antialiasing: true
                        preferredRendererType: Shape.CurveRenderer
                        ShapePath {
                            strokeColor: cellItem.active ? "white" : (mouse.containsMouse ? "white" : Theme.text)
                            strokeWidth: 1.7
                            fillColor: "transparent"
                            capStyle: ShapePath.RoundCap
                            joinStyle: ShapePath.RoundJoin
                            PathSvg { path: cellItem.group ? dock.shapeNow.d : cellItem.modelData.d }
                        }
                    }
                    // A small corner mark on the button that opens a list.
                    Shape {
                        visible: cellItem.group
                        x: parent.width - 12; y: parent.height - 12
                        width: 6; height: 6
                        ShapePath {
                            strokeColor: "transparent"
                            fillColor: cellItem.active || mouse.containsMouse ? "white" : Theme.textDim
                            startX: 6; startY: 0
                            PathLine { x: 6; y: 6 }
                            PathLine { x: 0; y: 6 }
                        }
                    }
                    }
                    MouseArea {
                        id: mouse
                        anchors.fill: parent
                        hoverEnabled: true
                        onClicked: {
                            if (cellItem.group) dock.openShapes(button)
                            else dock.picked(cellItem.modelData.tool)
                        }
                    }
                    ToolTip.visible: mouse.containsMouse && !flyout.opened
                    ToolTip.delay: 450
                    ToolTip.text: cellItem.group ? "Shapes: " + dock.shapeNow.name : cellItem.modelData.name + dock.keyHint(cellItem.modelData)
                }
            }
        }
    }

    // The list of ready-made shapes. Modal (without dimming) so that the click that closes it does not
    // also reach the canvas and start drawing.
    Popup {
        id: flyout
        objectName: "shapesFlyout"
        parent: dock
        modal: true
        dim: false
        padding: 6
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
        background: Rectangle { radius: 14; color: Theme.glass; border.color: Theme.divider; border.width: 1 }
        contentItem: Grid {
            columns: 4
            Repeater {
                model: dock.shapePresets
                delegate: Item {
                    id: pick
                    required property var modelData
                    readonly property bool active: dock.current === modelData.tool
                    objectName: "shape" + modelData.tool
                    width: dock.cell; height: dock.cell
                    Rectangle {
                        anchors { fill: parent; margins: 3 }
                        radius: 11
                        color: pick.active ? Theme.accent : (m.containsMouse ? Theme.hover : "transparent")
                    }
                    Shape {
                        width: 24; height: 24
                        anchors.centerIn: parent
                        scale: 22 / 24
                        antialiasing: true
                        preferredRendererType: Shape.CurveRenderer
                        ShapePath {
                            strokeColor: pick.active || m.containsMouse ? "white" : Theme.text
                            strokeWidth: 1.7
                            fillColor: "transparent"
                            capStyle: ShapePath.RoundCap
                            joinStyle: ShapePath.RoundJoin
                            PathSvg { path: pick.modelData.d }
                        }
                    }
                    MouseArea {
                        id: m
                        anchors.fill: parent
                        hoverEnabled: true
                        onClicked: { dock.picked(pick.modelData.tool); flyout.close() }
                    }
                    ToolTip.visible: m.containsMouse
                    ToolTip.delay: 450
                    ToolTip.text: pick.modelData.name
                }
            }
        }
    }
}
