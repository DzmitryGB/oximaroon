import QtQuick
import QtQuick.Shapes

// A ruler along one edge of the canvas. It shows the page's unit with its zero at the page's top-left
// corner, follows the view as it pans and zooms, and marks where the pointer is. Guides are dragged out
// of it (that part lives in main.qml, which owns the canvas).
Item {
    id: ruler

    property bool horizontal: true
    // Screen pixels per document pixel, and the view's offset in logical pixels: the document x of the
    // left edge is `pan / scale`.
    property real scale: 1
    property real pan: 0
    // Where the zero is, in document pixels along this ruler (the current page's left edge for the
    // top ruler).
    property real origin: 0
    // `pan` for the ruler's own zero: the screen position of the document point at the zero is
    // `origin * scale - pan`.
    readonly property real shifted: pan - origin * scale
    // Document pixels in one unit of the page's unit (96 for an inch), and its label.
    property real unitPx: 1
    property string unitName: "px"
    // The pointer's position along the ruler in logical pixels, or -1 when it is elsewhere.
    property real marker: -1
    readonly property real thickness: 20
    // The ruler is dragged on while a guide is being pulled out of it.
    property bool active: false

    implicitWidth: horizontal ? 100 : thickness
    implicitHeight: horizontal ? thickness : 100

    Rectangle { anchors.fill: parent; color: ruler.active ? "#2c3f66" : Theme.window }
    Rectangle {
        // The edge facing the drawing.
        x: ruler.horizontal ? 0 : ruler.width - 1
        y: ruler.horizontal ? ruler.height - 1 : 0
        width: ruler.horizontal ? ruler.width : 1
        height: ruler.horizontal ? 1 : ruler.height
        color: Theme.border
    }

    // The smallest of 1, 2 and 5 times a power of ten that is at least `minimum`.
    function niceStep(minimum) {
        var p = Math.pow(10, Math.floor(Math.log(minimum) / Math.LN10))
        var m = minimum / p
        return (m <= 1 ? 1 : m <= 2 ? 2 : m <= 5 ? 5 : 10) * p
    }
    function label(v) {
        var s = (Math.round(v * 1e6) / 1e6).toString()
        return s === "-0" ? "0" : s
    }

    // The ticks (as line segments) and the labels (position along the ruler, text) for the view, worked
    // out once per change. Drawing them as scene items, not on a 2D canvas, keeps zooming smooth: only
    // the items' positions change from frame to frame.
    readonly property var geometry: {
        var len = ruler.horizontal ? width : height
        var thick = ruler.thickness
        var pxPerUnit = ruler.scale * ruler.unitPx          // screen pixels in one unit
        var ticks = [], labels = []
        for (var z = 0; z < 30; z++) labels.push(null)
        // A hidden ruler (the default) must cost nothing while the view pans and zooms.
        if (!ruler.visible || len <= 0 || pxPerUnit <= 1e-9) return { ticks: ticks, labels: labels }
        var major = ruler.niceStep(70 / pxPerUnit)           // units between labelled ticks
        var minor = major / 10
        var first = Math.floor(ruler.shifted / pxPerUnit / minor) * minor
        var last = (ruler.shifted + len) / pxPerUnit
        var crowded = pxPerUnit * minor < 4
        for (var k = 0, v = first; v <= last + minor && k < 4000; k++, v = first + k * minor) {
            var pos = Math.round(v * pxPerUnit - ruler.shifted) + 0.5
            if (pos < -1 || pos > len + 1) continue
            var idx = Math.round(v / minor)
            if (crowded && idx % 5 !== 0) continue
            var tick = idx % 10 === 0 ? thick - 2 : idx % 5 === 0 ? 9 : 5
            ticks.push(ruler.horizontal ? [Qt.point(pos, thick - 1), Qt.point(pos, thick - 1 - tick)]
                                        : [Qt.point(thick - 1, pos), Qt.point(thick - 1 - tick, pos)])
            // A label keeps its slot while it is in view (slot = which labelled tick, modulo 30), so its text
            // is set once and only its position changes as the view moves.
            if (idx % 10 === 0) labels[(((idx / 10) % 30) + 30) % 30] = [pos, ruler.label(v)]
        }
        return { ticks: ticks, labels: labels }
    }

    Shape {
        anchors.fill: parent
        ShapePath {
            strokeColor: "#8c909c"
            strokeWidth: 1
            fillColor: "transparent"
            PathMultiline { paths: ruler.geometry.ticks }
        }
    }
    Repeater {
        model: 30
        delegate: Text {
            required property int index
            readonly property var info: ruler.geometry.labels[index]
            visible: info !== null
            text: info ? info[1] : text
            font.pixelSize: 10
            color: "#b4b8c4"
            // Horizontal: to the right of its tick. Vertical: turned to read upwards, above its tick.
            rotation: ruler.horizontal ? 0 : -90
            transformOrigin: Item.TopLeft
            x: ruler.horizontal ? (info ? info[0] + 3 : 0) : 2
            y: ruler.horizontal ? 2 : (info ? info[0] - 3 : 0)
        }
    }

    // Where the pointer is.
    Rectangle {
        visible: ruler.marker >= 0
        color: "#ff5c5c"
        x: ruler.horizontal ? ruler.marker : 0
        y: ruler.horizontal ? 0 : ruler.marker
        width: ruler.horizontal ? 1 : ruler.width
        height: ruler.horizontal ? ruler.height : 1
    }
}
