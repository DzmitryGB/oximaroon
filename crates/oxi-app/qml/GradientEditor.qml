import QtQuick
import QtQuick.Controls

// The Fill popup's content: the kind of fill (solid, linear or radial), for a gradient its colour
// stops on a bar (click the bar to add one, drag a marker to move it) and its angle, and a colour
// picker that edits the solid colour or the selected stop.
//
// The owner passes what the backend says (`solid`, and `grad` as {kind, angle, stops: [{o, c}]} or
// null for a solid fill) and listens for `solidPicked(c)` and `gradientEdited(kind, angle, stops,
// merge)`. Nothing is kept here that the backend does not confirm, except which stop is selected.
Item {
    id: ge
    property color solid: "#000000"
    property var grad: null
    signal solidPicked(color c)
    // kind: 1 linear, 2 radial. stops is JSON. merge: true while one drag goes on.
    signal gradientEdited(int kind, real angle, string stops, bool merge)

    readonly property bool isGradient: grad !== null && grad !== undefined
    readonly property int kind: !isGradient ? 0 : (grad.kind === "radial" ? 2 : 1)
    readonly property var stops: isGradient ? grad.stops : []
    readonly property real angle: isGradient ? grad.angle : 0
    property int sel: 0
    // Laid out in one line, and without the colour picker, for the strip under the colour wheel.
    property bool wide: false
    property bool showPicker: true
    property double lastEdit: 0

    implicitWidth: 224
    implicitHeight: col.implicitHeight

    onStopsChanged: if (sel >= stops.length) sel = Math.max(0, stops.length - 1)

    function colorOf(hex) { return Qt.color(hex) }
    function hexOf(c) { return String(c) }

    // Edits that follow each other closely are one drag; the first of a run starts a new undo step.
    function continuing() {
        var now = Date.now()
        var cont = now - lastEdit < 400
        lastEdit = now
        return cont
    }

    function emitStops(arr, merge, angle) {
        gradientEdited(kind === 0 ? 1 : kind, angle === undefined ? ge.angle : angle,
                       JSON.stringify(arr), merge)
    }
    function copyStops() { return JSON.parse(JSON.stringify(stops)) }

    // The colour a gradient has at offset t, for a stop added there.
    function colorAt(t) {
        var s = stops
        if (s.length === 0) return "#000000"
        if (t <= s[0].o) return s[0].c
        for (var i = 1; i < s.length; ++i) {
            if (t <= s[i].o) {
                var a = colorOf(s[i - 1].c), b = colorOf(s[i].c)
                var span = s[i].o - s[i - 1].o
                var f = span > 0 ? (t - s[i - 1].o) / span : 0
                return hexOf(Qt.rgba(a.r + (b.r - a.r) * f, a.g + (b.g - a.g) * f,
                                     a.b + (b.b - a.b) * f, a.a + (b.a - a.a) * f))
            }
        }
        return s[s.length - 1].c
    }

    // A solid colour becomes its colour fading to white (or to black when it is already light).
    function defaultStops(c) {
        var lum = 0.299 * c.r + 0.587 * c.g + 0.114 * c.b
        var end = lum > 0.78 ? Qt.rgba(0, 0, 0, c.a) : Qt.rgba(1, 1, 1, c.a)
        return [{ o: 0, c: hexOf(c) }, { o: 1, c: hexOf(end) }]
    }

    function chooseKind(k) {
        if (k === kind) return
        lastEdit = 0
        if (k === 0) {
            // Back to a flat colour: the first stop's.
            solidPicked(stops.length > 0 ? colorOf(stops[0].c) : solid)
        } else if (isGradient) {
            gradientEdited(k, k === 1 ? angle : 0, JSON.stringify(stops), false)
        } else {
            sel = 0
            gradientEdited(k, 0, JSON.stringify(defaultStops(solid)), false)
        }
    }

    Grid {
        id: col
        width: ge.wide ? implicitWidth : parent.width
        columns: ge.wide ? 2 : 1
        spacing: 6
        verticalItemAlignment: Grid.AlignVCenter

        Row {
            spacing: 4
            Repeater {
                model: [{ t: "Solid", k: 0 }, { t: "Linear", k: 1 }, { t: "Radial", k: 2 }]
                Chip {
                    objectName: "fillKind" + modelData.t
                    implicitHeight: 24
                    border.width: 1; border.color: ge.kind === modelData.k ? "transparent" : Theme.border
                    text: modelData.t
                    active: ge.kind === modelData.k
                    tip: modelData.k === 0 ? "One flat colour"
                       : modelData.k === 1 ? "A gradient along a line, at any angle"
                                           : "A gradient from the centre out, following the shape"
                    onClicked: ge.chooseKind(modelData.k)
                }
            }
        }

        // ---- The gradient bar, its stop markers and the buttons that act on them ----
        Grid {
            visible: ge.isGradient
            width: ge.wide ? implicitWidth : parent.width
            columns: ge.wide ? 3 : 1
            spacing: ge.wide ? 10 : 4
            verticalItemAlignment: Grid.AlignVCenter

            Item {
                id: barArea
                width: ge.wide ? 224 : parent.width
                height: 40

                Canvas {
                    id: bar
                    objectName: "gradientBar"
                    x: 8; y: 0
                    width: parent.width - 16
                    height: 22
                    property var shown: ge.stops
                    onShownChanged: requestPaint()
                    onWidthChanged: requestPaint()
                    onPaint: {
                        var c = getContext("2d")
                        c.clearRect(0, 0, width, height)
                        var r = 4
                        c.beginPath()
                        c.moveTo(r, 0); c.lineTo(width - r, 0); c.quadraticCurveTo(width, 0, width, r)
                        c.lineTo(width, height - r); c.quadraticCurveTo(width, height, width - r, height)
                        c.lineTo(r, height); c.quadraticCurveTo(0, height, 0, height - r)
                        c.lineTo(0, r); c.quadraticCurveTo(0, 0, r, 0)
                        c.closePath()
                        c.save(); c.clip()
                        // A chequerboard behind, so a stop with alpha shows as such.
                        c.fillStyle = "#ffffff"; c.fillRect(0, 0, width, height)
                        c.fillStyle = "#c8c8c8"
                        for (var y = 0; y < height; y += 6)
                            for (var x = (y / 6) % 2 === 0 ? 0 : 6; x < width; x += 12)
                                c.fillRect(x, y, 6, 6)
                        var g = c.createLinearGradient(0, 0, width, 0)
                        for (var i = 0; i < shown.length; ++i) {
                            var col = Qt.color(shown[i].c)
                            g.addColorStop(shown[i].o, Qt.rgba(col.r, col.g, col.b, col.a))
                        }
                        c.fillStyle = g
                        c.fillRect(0, 0, width, height)
                        c.restore()
                        c.strokeStyle = Theme.borderStrong
                        c.lineWidth = 1
                        c.stroke()
                    }
                    // Click empty bar to add a stop there.
                    MouseArea {
                        anchors.fill: parent
                        onClicked: (m) => {
                            var t = Math.max(0, Math.min(1, m.x / bar.width))
                            var arr = ge.copyStops()
                            var idx = 0
                            while (idx < arr.length && arr[idx].o < t) idx++
                            arr.splice(idx, 0, { o: t, c: ge.colorAt(t) })
                            ge.sel = idx
                            ge.lastEdit = 0
                            ge.emitStops(arr, false)
                        }
                    }
                }

                Repeater {
                    model: ge.stops.length
                    Item {
                        id: mk
                        required property int index
                        readonly property var stop: ge.stops[index]
                        x: bar.x + (stop ? stop.o : 0) * bar.width - width / 2
                        y: 20
                        width: 16; height: 20
                        z: ge.sel === index ? 2 : 1
                        // A small triangle pointing up at the bar, in the stop's own colour.
                        Rectangle {
                            objectName: "stopMarker" + mk.index
                            anchors.horizontalCenter: parent.horizontalCenter
                            y: 3
                            width: 14; height: 14; radius: 3
                            color: mk.stop ? mk.stop.c : "black"
                            border.width: ge.sel === mk.index ? 2 : 1
                            border.color: ge.sel === mk.index ? Theme.accent : Theme.borderStrong
                        }
                        Rectangle {
                            anchors.horizontalCenter: parent.horizontalCenter
                            y: 0; width: 2; height: 4
                            color: ge.sel === mk.index ? Theme.accent : Theme.borderStrong
                        }
                        MouseArea {
                            anchors.fill: parent
                            property bool moved: false
                            onPressed: { ge.sel = mk.index; moved = false }
                            onPositionChanged: (m) => {
                                if (!pressed) return
                                var p = mapToItem(bar, m.x, 0)
                                var t = Math.max(0, Math.min(1, p.x / bar.width))
                                var arr = ge.copyStops()
                                var lo = mk.index > 0 ? arr[mk.index - 1].o : 0
                                var hi = mk.index < arr.length - 1 ? arr[mk.index + 1].o : 1
                                t = Math.max(lo, Math.min(hi, t))
                                if (Math.abs(t - arr[mk.index].o) < 1e-4) return
                                arr[mk.index].o = Math.round(t * 1000) / 1000
                                ge.emitStops(arr, moved)
                                moved = true
                            }
                        }
                    }
                }
            }

            Row {
                spacing: 4
                Chip {
                    objectName: "gradientReverse"
                    implicitHeight: 24
                    border.width: 1; border.color: Theme.border
                    text: "⇄ Reverse"
                    tip: "Swap the two ends of the gradient"
                    onClicked: {
                        var arr = ge.copyStops().reverse()
                        for (var i = 0; i < arr.length; ++i) arr[i].o = Math.round((1 - arr[i].o) * 1000) / 1000
                        ge.sel = arr.length - 1 - ge.sel
                        ge.lastEdit = 0
                        ge.emitStops(arr, false)
                    }
                }
                Chip {
                    objectName: "gradientRemove"
                    implicitHeight: 24
                    border.width: 1; border.color: Theme.border
                    text: "Remove stop"
                    enabled: ge.stops.length > 2
                    opacity: enabled ? 1 : 0.4
                    tip: ge.stops.length > 2 ? "Remove the selected colour stop" : "A gradient needs two stops"
                    onClicked: {
                        if (ge.stops.length <= 2) return
                        var arr = ge.copyStops()
                        arr.splice(ge.sel, 1)
                        ge.sel = Math.max(0, ge.sel - 1)
                        ge.lastEdit = 0
                        ge.emitStops(arr, false)
                    }
                }
            }

            Row {
                visible: ge.kind === 1
                spacing: 4
                Label { text: "Angle"; color: Theme.textDim; font.pixelSize: 12; anchors.verticalCenter: parent.verticalCenter }
                Slider {
                    objectName: "gradientAngle"
                    width: 120; height: 24
                    anchors.verticalCenter: parent.verticalCenter
                    from: -180; to: 180; stepSize: 5
                    snapMode: Slider.SnapAlways
                    focusPolicy: Qt.ClickFocus
                    value: Math.round(ge.angle / 5) * 5
                    onMoved: ge.emitStops(ge.copyStops(), ge.continuing(), value)
                }
                Label {
                    width: 36
                    horizontalAlignment: Text.AlignRight
                    anchors.verticalCenter: parent.verticalCenter
                    text: Math.round(ge.angle) + "°"
                    color: Theme.textDim
                    font.pixelSize: 12
                }
            }
        }

        ColorPicker {
            id: picker
            visible: ge.showPicker
            objectName: "fillPicker"
            width: parent.width
            value: ge.isGradient && ge.sel < ge.stops.length ? ge.colorOf(ge.stops[ge.sel].c) : ge.solid
            onPicked: (c) => {
                if (!ge.isGradient) { ge.solidPicked(c); return }
                var arr = ge.copyStops()
                if (ge.sel >= arr.length) return
                arr[ge.sel].c = ge.hexOf(c)
                ge.emitStops(arr, ge.continuing())
            }
        }
    }
}
