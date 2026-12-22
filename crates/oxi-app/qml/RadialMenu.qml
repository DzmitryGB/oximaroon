import QtQuick
import QtQuick.Shapes

// Prototype: a hold-a-key radial menu, centred over the canvas with an open middle so the drawing
// stays visible. Selection follows how far the mouse has moved since the menu opened, not where the
// pointer is. Colour is the only working wedge.
//
// Two ways to open it. Hold a key (start()): the menu lasts as long as the key is down. Or right-click
// (start(x, y)): it opens around that point and stays up until a click (applies what is previewed) or
// Esc (puts it back); this one needs no key held, which matters on a laptop whose touchpad is switched
// off while a key is down.
//
// The owner calls start(), toggleTarget(), finish() and cancel(); colours are applied live and
// `revert` puts them back.
Item {
    id: menu

    signal preview(color c, bool stroke)
    signal revert()
    signal started()
    signal finished(bool apply)

    property bool open: false
    property bool sticky: false          // opened by a right-click: a click or Esc ends it
    property real cx: width / 2          // the middle of the menu
    property real cy: height / 2
    property bool stroke: false          // colour goes to the outline instead of the fill
    property real panelOpacity: 0.78     // backgrounds only: swatches stay opaque
    readonly property real outer: Math.min(380, Math.min(width, height) * 0.34)
    readonly property real hole: outer * 0.55    // inner edge of the main ring
    readonly property real ring: outer * 0.76    // outer edge of the main ring
    readonly property real back: outer * 0.2     // closer to the middle than this: up one level

    // Wedges by angle, clockwise from 3 o'clock; Colour is at the bottom.
    readonly property var wedges: ["Arrange", "Colour", "Path", "Object", "View", "Text"]
    readonly property real wedgeSweep: 360 / wedges.length
    function wedgeMid(i) { return 30 + i * wedgeSweep }

    readonly property var shades: [0.88, 0.76, 0.64, 0.52, 0.42, 0.32, 0.22]
    readonly property var greys: [1.0, 0.85, 0.68, 0.5, 0.34, 0.18, 0.0]
    readonly property int hueCount: 12           // plus one wedge of greys
    readonly property real hueSweep: 360 / (hueCount + 1)
    readonly property real shadeSweep: 14
    function hueColor(i) { return i === hueCount ? Qt.rgba(0.5, 0.5, 0.5, 1) : Qt.hsla(i / hueCount, 0.8, 0.52, 1) }
    function shadeColor(h, k) {
        if (h === hueCount) return Qt.rgba(greys[k], greys[k], greys[k], 1)
        return Qt.hsla(h / hueCount, 0.8, shades[k], 1)
    }

    property bool colourMode: false
    property int hoverWedge: -1
    property int hue: -1                 // hue whose shades are showing
    property int shade: -1               // hovered shade tile, -1 for the hue itself
    property bool armed: false           // the hue ring has been visited, so the shades can be picked
    property bool chosen: false          // a colour is being previewed

    property real vx: 0                  // virtual pointer, relative to the middle
    property real vy: 0
    property var last: null

    visible: open

    // start(): around the middle of the canvas, until finish() or cancel(). start(x, y): around that
    // point (kept clear of the edges), until a click or Esc.
    function start(px, py) {
        sticky = px !== undefined
        cx = sticky ? Math.max(outer + 8, Math.min(width - outer - 8, px)) : width / 2
        cy = sticky ? Math.max(outer + 40, Math.min(height - outer - 8, py)) : height / 2
        vx = 0; vy = 0; last = null
        colourMode = false; hoverWedge = -1; hue = -1; shade = -1
        armed = false; chosen = false; stroke = false
        open = true
        started()
    }
    function finish() { close(chosen) }
    function cancel() { close(false) }
    function close(apply) {
        if (!open) return
        open = false
        if (!apply && chosen) revert()
        chosen = false
        finished(apply)
    }
    function toggleTarget() {
        if (!open) return
        if (chosen) revert()
        stroke = !stroke
        if (chosen) apply()
    }
    function apply() { preview(shade < 0 ? hueColor(hue) : shadeColor(hue, shade), stroke) }
    function unchoose() {
        if (chosen) revert()
        chosen = false
        shade = -1
    }
    function choose(h, k) {
        if (chosen && h === hue && k === shade) return
        hue = h; shade = k; chosen = true
        apply()
    }

    // Move the virtual pointer and work out what is under it.
    function moved(dx, dy) {
        var x = vx + dx, y = vy + dy
        var r = Math.hypot(x, y)
        if (r > outer) { x *= outer / r; y *= outer / r; r = outer }
        vx = x; vy = y
        var deg = (Math.atan2(y, x) * 180 / Math.PI + 360) % 360
        if (!colourMode) {
            hoverWedge = r < back ? -1 : Math.floor(deg / wedgeSweep)
            if (hoverWedge === 1 && r > ring) { colourMode = true; hoverWedge = -1 }
            return
        }
        if (r < back) {
            unchoose(); colourMode = false; hue = -1; armed = false
        } else if (r < hole) {
            unchoose()
        } else if (r <= ring) {
            armed = true
            choose(Math.floor(deg / hueSweep), -1)
        } else if (armed && hue >= 0) {
            var off = ((deg - (hue + 0.5) * hueSweep + 540) % 360) - 180
            var k = Math.floor(off / shadeSweep + shades.length / 2)
            choose(hue, Math.max(0, Math.min(shades.length - 1, k)))
        }
    }

    // Takes every click and wheel turn while the menu is up, so the drawing cannot be touched.
    MouseArea {
        anchors.fill: parent
        enabled: menu.open
        hoverEnabled: true
        acceptedButtons: Qt.AllButtons
        cursorShape: Qt.BlankCursor
        onWheel: (w) => w.accepted = true
        // Any click keeps what is previewed. Closing on the click, not the press, lets the press and
        // release finish on this area before it is switched off.
        onClicked: if (menu.sticky) menu.finish()
        onPositionChanged: (m) => {
            if (menu.last !== null) menu.moved(m.x - menu.last.x, m.y - menu.last.y)
            menu.last = Qt.point(m.x, m.y)
        }
    }

    component Sector: Shape {
        id: sector
        property real from: 0
        property real sweep: 60
        property real r0: 0
        property real r1: 1
        property color fill: "black"
        property color line: "#50ffffff"
        property real lineWidth: 1
        preferredRendererType: Shape.CurveRenderer
        ShapePath {
            fillColor: sector.fill
            strokeColor: sector.line
            strokeWidth: sector.lineWidth
            PathAngleArc { centerX: 0; centerY: 0; radiusX: sector.r1; radiusY: sector.r1; startAngle: sector.from; sweepAngle: sector.sweep }
            PathAngleArc { centerX: 0; centerY: 0; radiusX: sector.r0; radiusY: sector.r0; startAngle: sector.from + sector.sweep; sweepAngle: -sector.sweep; moveToStart: false }
            PathLine { x: sector.r1 * Math.cos(sector.from * Math.PI / 180); y: sector.r1 * Math.sin(sector.from * Math.PI / 180) }
        }
    }

    Item {
        x: menu.cx
        y: menu.cy

        // First level.
        Repeater {
            model: menu.colourMode ? [] : menu.wedges
            delegate: Item {
                required property int index
                required property string modelData
                readonly property bool works: index === 1
                readonly property bool hot: menu.hoverWedge === index
                readonly property real mid: menu.wedgeMid(index) * Math.PI / 180
                Sector {
                    from: index * menu.wedgeSweep; sweep: menu.wedgeSweep
                    r0: menu.hole; r1: menu.ring
                    fill: hot && works ? "#2979ff" : Qt.rgba(0.1, 0.11, 0.13, menu.panelOpacity)
                }
                Text {
                    x: (menu.hole + menu.ring) / 2 * Math.cos(mid) - width / 2
                    y: (menu.hole + menu.ring) / 2 * Math.sin(mid) - height / 2
                    text: modelData
                    color: works ? "white" : "#80ffffff"
                    font.pixelSize: 15
                }
            }
        }

        // Colour: the hues.
        Repeater {
            model: menu.colourMode ? menu.hueCount + 1 : 0
            delegate: Sector {
                required property int index
                from: index * menu.hueSweep; sweep: menu.hueSweep
                r0: menu.hole; r1: menu.ring
                fill: menu.hueColor(index)
                line: menu.hue === index ? "white" : "#60000000"
                lineWidth: menu.hue === index ? 3 : 1
            }
        }

        // Colour: the shades of the hovered hue, fanned out around it.
        Repeater {
            model: menu.colourMode && menu.hue >= 0 ? menu.shades.length : 0
            delegate: Sector {
                required property int index
                from: (menu.hue + 0.5) * menu.hueSweep + (index - menu.shades.length / 2) * menu.shadeSweep
                sweep: menu.shadeSweep
                r0: menu.ring + 4; r1: menu.outer
                fill: menu.shadeColor(menu.hue, index)
                line: menu.shade === index ? "white" : "#60000000"
                lineWidth: menu.shade === index ? 3 : 1
                z: menu.shade === index ? 1 : 0
            }
        }

        // Where the mouse has taken you.
        Rectangle {
            x: menu.vx - width / 2; y: menu.vy - height / 2
            width: 12; height: 12; radius: 6
            color: "white"
            border.color: "black"; border.width: 2
            z: 2
        }

        Rectangle {
            y: -menu.outer - height - 8
            x: -width / 2
            width: hint.implicitWidth + 20; height: hint.implicitHeight + 8
            radius: 4
            color: Qt.rgba(0.1, 0.11, 0.13, menu.panelOpacity)
            visible: menu.colourMode
            Text {
                id: hint
                anchors.centerIn: parent
                text: (menu.stroke ? "Stroke" : "Fill") + "  (Shift switches" + (menu.sticky ? ", click keeps, Esc cancels" : "") + ")"
                color: "white"
            }
        }
    }
}
