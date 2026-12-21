import QtQuick
import QtQuick.Controls

// The open documents, one tab each. Click a tab to show it; the cross closes it (a middle click does
// too) and the + opens a new one. A dot in place of the cross marks unsaved changes, until the pointer
// is over the tab.
Rectangle {
    id: bar
    // [{id, name, path, modified}, ...] in tab order, and the position of the one shown.
    property var tabs: []
    property int current: 0
    signal activated(int index)
    signal closeRequested(int index)
    signal newRequested()

    height: 30
    color: Theme.window
    Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: 1; color: Theme.divider }

    readonly property real tabWidth: Math.max(96, Math.min(190, (width - 44) / Math.max(1, tabs.length)))

    Row {
        id: row
        anchors { left: parent.left; top: parent.top; bottom: parent.bottom; leftMargin: 6; topMargin: 4 }
        spacing: 2
        Repeater {
            model: bar.tabs
            delegate: Rectangle {
                id: tab
                required property var modelData
                required property int index
                objectName: "tab" + index
                readonly property bool active: index === bar.current
                readonly property bool hovered: hover.hovered || closeArea.containsMouse
                width: bar.tabWidth
                height: bar.height - 4
                radius: 6
                color: active ? Theme.surfaceHover : (hovered ? Theme.surface : "transparent")
                Behavior on color { ColorAnimation { duration: 110 } }
                // Square off the bottom corners, so the tab sits on the bar.
                Rectangle { anchors { left: parent.left; right: parent.right; bottom: parent.bottom } height: parent.radius; color: parent.color }
                Rectangle {
                    visible: tab.active
                    anchors { left: parent.left; right: parent.right; bottom: parent.bottom; leftMargin: 6; rightMargin: 6 }
                    height: 2; radius: 1; color: Theme.accent
                }
                Label {
                    objectName: "tabName" + tab.index
                    anchors { left: parent.left; right: mark.left; leftMargin: 10; rightMargin: 4; verticalCenter: parent.verticalCenter }
                    text: tab.modelData.name
                    elide: Text.ElideMiddle
                    font.pixelSize: 12
                    color: tab.active ? Theme.textStrong : Theme.text
                }
                HoverHandler { id: hover }
                TapHandler {
                    acceptedButtons: Qt.LeftButton
                    onTapped: bar.activated(tab.index)
                }
                TapHandler {
                    acceptedButtons: Qt.MiddleButton
                    onTapped: bar.closeRequested(tab.index)
                }
                Item {
                    id: mark
                    objectName: "tabClose" + tab.index
                    anchors { right: parent.right; rightMargin: 6; verticalCenter: parent.verticalCenter }
                    width: 18; height: 18
                    // Unsaved changes show as a dot; the cross takes its place under the pointer.
                    readonly property bool dot: tab.modelData.modified && !tab.hovered
                    Rectangle {
                        objectName: "tabDot" + tab.index
                        visible: mark.dot
                        anchors.centerIn: parent
                        width: 8; height: 8; radius: 4
                        color: Theme.warning
                    }
                    Rectangle {
                        visible: !mark.dot && closeArea.containsMouse
                        anchors.fill: parent; radius: 9
                        color: Theme.hover
                    }
                    Label {
                        visible: !mark.dot
                        anchors.centerIn: parent
                        text: "\u00D7"
                        font.pixelSize: 15
                        color: closeArea.containsMouse ? "white" : Theme.textDim
                    }
                    MouseArea {
                        id: closeArea
                        anchors.fill: parent
                        hoverEnabled: true
                        onClicked: bar.closeRequested(tab.index)
                    }
                }
            }
        }
    }

    Rectangle {
        id: plus
        objectName: "tabNew"
        x: row.x + row.width + 4
        y: 5
        width: 24; height: bar.height - 6; radius: 6
        color: plusArea.containsMouse ? Theme.hover : "transparent"
        Label { anchors.centerIn: parent; text: "+"; font.pixelSize: 16; color: plusArea.containsMouse ? "white" : Theme.textDim }
        MouseArea {
            id: plusArea
            anchors.fill: parent
            hoverEnabled: true
            onClicked: bar.newRequested()
        }
        ToolTip.visible: plusArea.containsMouse
        ToolTip.delay: 450
        ToolTip.text: "New document"
    }
}
