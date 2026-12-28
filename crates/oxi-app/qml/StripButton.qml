import QtQuick
import QtQuick.Controls

// A button of the bars along the top while the context menu or the colour wheel is open: the logo's
// light blue on the standard button, and a light blue outline while it is on (or its menu is open).
Button {
    id: b
    property bool on: false
    property string tip: ""
    readonly property color ink: "#6cc8ff"
    implicitHeight: 26
    implicitWidth: implicitContentWidth + leftPadding + rightPadding
    leftPadding: 9; rightPadding: 9
    font.pixelSize: 12
    focusPolicy: Qt.NoFocus
    opacity: enabled ? 1 : 0.4
    contentItem: Text {
        text: b.text
        font: b.font
        color: b.enabled ? b.ink : "#9aa0ab"
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
    }
    Rectangle { anchors.fill: parent; visible: b.on; color: "transparent"; radius: 4; border.width: 2; border.color: b.ink }
    ToolTip.visible: hovered && tip !== ""
    ToolTip.delay: 450
    ToolTip.text: tip
}
