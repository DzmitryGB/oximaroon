import QtQuick
import QtQuick.Shapes

// Prototype: two ring menus, centred over the canvas with an open middle so the drawing stays visible.
// The context menu (right-click) is four quadrants, one per level (document, object, page, layers).
// Each has a card beside the ring, drawn by main.qml, which a click on the quadrant or the scroll
// wheel brings up. The colour
// wheel (middle click) has the hues on the inner ring; a click on a hue fans its shades out on the
// outer ring, and a click on a shade keeps it. White, black and the checkered segment (no fill, or no
// stroke) have no shades: a click keeps them. The
// strip below the ring (Fill or Stroke, and a hex field) is in main.qml, above the pointer area.
//
// The scroll wheel does the same without pointing: turning it moves the focus along the inner ring, or
// along the shades once a hue is open, and a wheel click opens what is in focus or keeps the shade.
//
// Either stays up until a shade is clicked, a click off the rings, or Esc. A right-click, or the Back
// button, closes the shades, and otherwise closes the menu. Nothing is held down, which matters on a
// laptop whose touchpad is switched off while a key is down.
//
// The mouse is read by a window-wide area in main.qml (so the controls under it stay out of reach
// wherever it goes), which calls pointerAt() and click() in this item's coordinates.
//
// With a gradient fill (`gradientMode`) a colour goes to the selected stop (`keepStop`) and the wheel
// stays open. Esc (abort) undoes everything done since it opened; other ways of closing keep it.
//
// The owner calls start(), cycleTarget(), click(), cancel() and abort(); colours are applied live
// (`preview`) and `revert` puts them back. While text is being edited (`textMode`) nothing is applied live:
// the colour is handed over once, in `committed`, when a click keeps it.
Item {
    id: menu

    signal preview(color c, bool stroke, bool on)      // `on` false: no fill, or no stroke
    signal revert()
    signal started()
    signal finished(bool apply)
    signal committed(color c, bool stroke, bool on)    // text mode only: what a click kept

    signal keepStop()          // gradient mode: the previewed colour stays on the selected stop
    signal aborted()

    property bool open: false
    property bool gradientMode: false    // the fill is a gradient (bound by the owner)
    property bool textMode: false        // opened while text is edited: no live preview (set by the owner on `started`)
    property color picked: "black"       // the colour under the pointer, once one is chosen
    property bool stroke: false          // colour goes to the outline instead of the fill
    property bool shadow: false          // colour goes to the shadow: none takes the shadow away
    property bool label: false           // colour goes to the text of the selected shapes' labels
    // Whether the shadow can be the target: a shape is selected, and no text is being edited.
    property bool shadowAllowed: false
    // Whether the label can be: a selected shape has one, and no text is being edited.
    property bool labelAllowed: false
    // Where the colour goes: 0 the fill, 1 the outline, 2 the shadow, 3 the label's text.
    readonly property int target: label ? 3 : shadow ? 2 : (stroke ? 1 : 0)
    property bool strokeAllowed: true    // false for part of a text: letters have no outline of their own
    property int cursor: Qt.ArrowCursor // the pointer's shape when the menu opened, which it keeps
    property real panelOpacity: 0.78     // the hint's background
    property real restOpacity: 0.65      // inner segments the pointer is not on; shades are always opaque
    property real wedgeRest: 0.96        // the context menu's quadrants at rest: the card's dark, barely see-through
    // The focus outline and arrow are the theme's dark grey, and the logo's light blue on black, where
    // dark grey would not show. The context menu's own focus is light blue.
    readonly property color focusColor: "#6cc8ff"
    function focusOnHue(h) { return h === blackIndex ? focusColor : Theme.window }
    readonly property real outer: Math.min(380, Math.min(width, height) * 0.34)
    readonly property real hole: outer * (colourMode ? 0.55 : 0.46)    // inner edge of the main ring
    readonly property real ring: outer * (colourMode ? 0.76 : 0.68)    // outer edge of the main ring

    // The context menu's quadrants, clockwise from the top left (names given by the owner). In this
    // mode `hue` is the quadrant whose card is showing.
    property var groups: []
    property int openFirst: -1          // the card that is up as the menu opens
    readonly property real wedgeSweep: 360 / Math.max(1, groups.length)
    function wedgeMid(i) { return 180 + (i + 0.5) * wedgeSweep }
    readonly property int card: open && !colourMode ? hue : -1
    // Shades from light to dark; `plainShade` is the hue (or the grey) as the inner ring shows it.
    readonly property var shades: [0.92, 0.84, 0.76, 0.68, 0.60, 0.52, 0.44, 0.36, 0.28, 0.20]
    readonly property var greys: [1.0, 0.9, 0.8, 0.7, 0.6, 0.5, 0.38, 0.26, 0.13, 0.0]
    readonly property int plainShade: 5
    readonly property int hueCount: 12           // plus one segment of greys and three without shades
    readonly property int noneIndex: hueCount + 1
    readonly property int whiteIndex: hueCount + 2
    readonly property int blackIndex: hueCount + 3
    readonly property int segments: hueCount + 4
    readonly property real hueSweep: 360 / segments
    // Letters are always filled, so a text being edited can only lose its outline.
    readonly property bool noneAllowed: (stroke || shadow || !textMode) && !label
    property bool pickedOn: true         // false when what is picked is "no colour"
    property bool appliedNone: false     // the running preview took the fill or stroke off
    readonly property real shadeSweep: 12
    function hueColor(i) { return i === hueCount ? Qt.rgba(0.5, 0.5, 0.5, 1) : Qt.hsla(i / hueCount, 0.8, 0.52, 1) }
    function shadeColor(h, k) {
        if (h === hueCount) return Qt.rgba(greys[k], greys[k], greys[k], 1)
        return Qt.hsla(h / hueCount, 0.8, shades[k], 1)
    }

    property bool colourMode: false      // the colour wheel, not the context menu
    property int hover: -1               // inner segment under the pointer: a wedge, or a hue
    property int hue: -1                 // hue whose shades are showing (clicked)
    property int shade: -1               // shade under the pointer
    // Kept open: a click on a shade keeps the colour and the wheel stays up (and a drag moves the
    // view); only Esc closes it. Set from outside and not reset when the wheel opens.
    property bool sticky: false
    property bool chosen: false          // a colour is being previewed
    property int underHover: -1          // what the pointer itself is over: it takes the focus back from
    property int underShade: -1          // the wheel only when this changes, not at every small movement
    property real scrolled: 0            // wheel turn not yet used up, in eighths of a degree

    // The Back button sits in the top right corner of the square around the rings.
    property bool overBack: false
    function onBackButton(x, y) {
        var bx = x - width / 2 - (outer - backButton.width), by = y - height / 2 + outer
        return colourMode && hue >= 0 && bx >= 0 && bx <= backButton.width && by >= 0 && by <= backButton.height
    }

    // Whether the point is on the rings (or the Back button): what the wheel itself is for.
    function overRings(x, y) {
        if (onBackButton(x, y)) return true
        var r = Math.hypot(x - width / 2, y - height / 2)
        return r >= hole && r <= (colourMode && hue >= 0 ? outer : ring)
    }

    visible: open

    function start(colour) {
        colourMode = colour; hover = -1; hue = -1; shade = -1
        chosen = false; stroke = false; shadow = false; label = false; pickedOn = true; appliedNone = false
        underHover = -1; underShade = -1; scrolled = 0; overBack = false
        if (!colour) hue = openFirst
        open = true
        started()
    }
    function finish() { close(chosen) }
    function cancel() { close(false) }
    function abort() {
        if (!open) return
        if (sticky && colourMode) { cancel(); return }      // what was kept stays kept
        close(false)
        aborted()
    }
    // Keep the previewed colour on the gradient's stop, and carry on.
    function settle() {
        if (!chosen) return
        chosen = false
        keepStop()
    }
    function close(apply) {
        if (!open) return
        open = false
        if (!apply && chosen) revertPreview()
        if (apply && chosen && textMode) committed(picked, stroke, pickedOn)
        chosen = false
        finished(apply)
    }
    // Shift goes on to the next thing to colour: the fill, the outline, the shadow, the label, the fill
    // again, leaving out what cannot be coloured now.
    function allowed(t) { return t === 0 || (t === 1 ? strokeAllowed : t === 2 ? shadowAllowed : labelAllowed) }
    function nextTarget() {
        for (var i = 1; i < 4; i++) {
            var t = (target + i) % 4
            if (allowed(t)) return t
        }
        return target
    }
    function cycleTarget() { setTarget(nextTarget()) }
    function setTarget(t) {
        if (!open || !colourMode || t === target) return
        if (t === 1 && !strokeAllowed) return
        if (t === 2 && !shadowAllowed) return
        if (t === 3 && !labelAllowed) return
        // Kept open, the colour just kept is still under the pointer: it goes on to the new target to be seen
        // there, as a colour in focus would.
        var was = chosen || (sticky && (shade >= 0 || hover >= noneIndex))
        if (chosen) revertPreview()
        stroke = t === 1
        shadow = t === 2
        label = t === 3
        if (was) apply()
    }
    function revertPreview() {
        revert()
        appliedNone = false
    }
    function apply() {
        var none = shade < 0 && hover === noneIndex
        if (none && !noneAllowed) {
            if (chosen) revertPreview()
            chosen = false
            return
        }
        // A colour put on a stroke that the preview removed would get a new stroke, not the old
        // one's width and dashes: go back first.
        // The same before "no fill" over a previewed gradient stop, so that taking it back does not
        // bring the previewed colour with it.
        if (appliedNone || (none && gradientMode && chosen)) revertPreview()
        chosen = true
        pickedOn = !none
        if (!none) picked = shade >= 0 ? shadeColor(hue, shade)
                        : hover === whiteIndex ? Qt.rgba(1, 1, 1, 1)
                        : hover === blackIndex ? Qt.rgba(0, 0, 0, 1) : hueColor(hover)
        preview(picked, stroke, pickedOn)
        appliedNone = none
    }
    // A typed colour: apply it and close.
    function keep(c) {
        if (!open) return
        if (appliedNone) revertPreview()
        chosen = true; pickedOn = true; picked = c
        preview(picked, stroke, true)
        if (gradientMode) settle(); else finish()
    }

    // The pointer is at (x, y): what is under it is in focus, and a colour there is previewed.
    function pointerAt(x, y) {
        overBack = onBackButton(x, y)
        var dx = x - width / 2, dy = y - height / 2
        var r = Math.hypot(dx, dy)
        var deg = (Math.atan2(dy, dx) * 180 / Math.PI + 360) % 360
        var h = -1, k = -1
        if (r >= hole && r <= ring) {
            h = colourMode ? Math.floor(deg / hueSweep) : Math.floor(((deg + 180) % 360) / wedgeSweep)
        } else if (colourMode && hue >= 0 && r > ring && r <= outer) {
            var off = ((deg - (hue + 0.5) * hueSweep + 540) % 360) - 180
            var n = Math.floor(off / shadeSweep + shades.length / 2)
            if (n >= 0 && n < shades.length) k = n
        }
        if (h === underHover && k === underShade) return
        underHover = h; underShade = k
        focusOn(h, k)
    }
    // Put the focus on an inner segment (h) or a shade (k), and preview the colour there.
    function focusOn(h, k) {
        if (h === hover && k === shade) return
        hover = h; shade = k
        if (colourMode && (h >= 0 || k >= 0)) {
            apply()
        } else if (chosen) {
            chosen = false
            revertPreview()
        }
    }
    // Close the shades, else close the menu. Focus goes to what is under the pointer, else to the
    // hue whose shades were open, so that the scroll wheel can carry on.
    function back(x, y) {
        if (!colourMode || hue < 0) {
            if (!(sticky && colourMode)) cancel()      // kept open: only Esc closes it
            return
        }
        var from = hue
        focusOn(-1, -1)
        hue = -1
        underHover = -2
        pointerAt(x, y)
        if (hover < 0) focusOn(from, -1)
    }
    function click(x, y) {
        if (onBackButton(x, y)) {
            back(x, y)
            return
        }
        underHover = -2          // a click acts on what is under the pointer, wherever the wheel was
        pointerAt(x, y)
        activate()
    }
    // A hue opens its shades, or closes them if open. A shade is kept and closes the menu, as does a
    // click with nothing in focus. A quadrant of the context menu shows or hides its card.
    function activate() {
        if (!colourMode) {
            if (hover < 0) finish()
            else hue = hue === hover ? -1 : hover
        } else if (gradientMode && (shade >= 0 || (colourMode && hover > noneIndex))) {
            settle()
        } else if (sticky) {
            if (shade >= 0 || hover >= noneIndex) keepSticky()
            else if (hover >= 0) hue = hue === hover ? -1 : hover
        } else if (shade >= 0 || hover < 0 || (colourMode && hover >= noneIndex)) {
            finish()
        } else if (colourMode) {
            hue = hue === hover ? -1 : hover
        }
    }
    // Kept open: what is previewed stays, and the wheel carries on.
    function keepSticky() {
        if (!chosen) return
        if (textMode) committed(picked, stroke, pickedOn); else keepStop()
        chosen = false
        appliedNone = false
    }
    function wheelClick() {
        var opening = colourMode && hover >= 0 && shade < 0
        activate()
        if (opening && open && hue >= 0) focusOn(-1, plainShade)      // the plain hue, so the preview does not change
    }
    // The wheel turned by `delta`; a notch (120) towards you moves one segment clockwise.
    // The context menu: the card `n` places on (negative: back), the first one if none is up.
    function stepCard(n) {
        if (colourMode) return
        var len = groups.length
        hue = (((hue < 0 ? (n > 0 ? -1 : 0) : hue) + n) % len + len) % len
        hover = hue      // in focus, so it gets the outline
    }
    function wheelTurn(delta) {
        scrolled -= delta
        var n = Math.trunc(scrolled / 120)
        if (n === 0) return
        scrolled -= n * 120
        if (colourMode && hue >= 0) {
            focusOn(-1, shade < 0 ? plainShade : Math.max(0, Math.min(shades.length - 1, shade + n)))
        } else if (colourMode) {
            var count = segments
            focusOn(hover < 0 ? 0 : ((hover + n) % count + count) % count, -1)
        } else stepCard(n)

    }

    // A word set along a circle, one letter at a time (Qt has no text on a path of its own: a PathText only
    // turns the letters into outlines). On the upper half the letters stand on the circle and read clockwise;
    // on the lower half they hang from it and read anticlockwise, so none is upside down.
    component ArcLabel: Item {
        id: arc
        property string text: ""
        property real radius: 100
        property real mid: 0                 // where the middle of the word is, in degrees
        property color color: "white"
        property bool bold: false
        property int pixelSize: 15
        readonly property bool lower: Math.sin(mid * Math.PI / 180) > 0.01
        FontMetrics { id: fm; font.family: "monospace"; font.pixelSize: arc.pixelSize; font.bold: arc.bold }
        readonly property real total: fm.advanceWidth(text)
        Repeater {
            model: arc.text.length
            delegate: Item {
                required property int index
                readonly property string letter: arc.text.charAt(index)
                // How far along the word the middle of this letter is, from the middle of the word.
                readonly property real along: fm.advanceWidth(arc.text.substring(0, index)) + fm.advanceWidth(letter) / 2 - arc.total / 2
                readonly property real angle: arc.mid + (arc.lower ? -1 : 1) * along / arc.radius * 180 / Math.PI
                x: arc.radius * Math.cos(angle * Math.PI / 180)
                y: arc.radius * Math.sin(angle * Math.PI / 180)
                rotation: angle + (arc.lower ? -90 : 90)
                Text {
                    anchors.centerIn: parent
                    text: parent.letter
                    color: arc.color
                    font.family: "monospace"
                    font.pixelSize: arc.pixelSize
                    font.bold: arc.bold
                }
            }
        }
    }

    // A band along the middle of a segment, following the ring, with a gap where the name sits. It is
    // light blue along its middle line and dissolves towards the ring's inner and outer edges: one sector
    // either side of the name, painted with a radial gradient, so it reads as one smooth line.
    component CentreLine: Shape {
        id: line
        property string text: ""
        property real mid: 0                 // degrees
        property real radius: 100
        property real half: 40               // half the segment's sweep, degrees
        property color tint: "#6cc8ff"
        property real strength: 0.9
        property real pad: 11                // clear of the name, px
        property real margin: 1              // clear of the segment's sides, degrees (the wedge itself keeps 1)
        property real thickness: 22
        property color ground: "#1f2024"         // the segment's colour, which the ends fade into
        property real fadeLen: 24                // px
        FontMetrics { id: fm; font.family: "monospace"; font.pixelSize: 15; font.bold: true }
        readonly property real nameHalf: (fm.advanceWidth(text) / 2 + pad) / radius * 180 / Math.PI     // degrees
        readonly property real reach: Math.max(0, half - margin - nameHalf)
        readonly property real h: thickness / 2
        readonly property real inner: radius - h
        readonly property real outer: radius + h
        readonly property real from1: mid - nameHalf - reach
        readonly property real from2: mid + nameHalf
        readonly property color clear: Qt.alpha(tint, 0)
        readonly property color solid: Qt.alpha(tint, strength)
        visible: reach > 0
        preferredRendererType: Shape.CurveRenderer
        ShapePath {
            strokeColor: "transparent"
            fillGradient: RadialGradient {
                centerX: 0; centerY: 0; centerRadius: line.outer; focalX: 0; focalY: 0
                GradientStop { position: line.inner / line.outer; color: line.clear }
                GradientStop { position: line.radius / line.outer; color: line.solid }
                GradientStop { position: 1; color: line.clear }
            }
            PathAngleArc { centerX: 0; centerY: 0; radiusX: line.outer; radiusY: line.outer; startAngle: line.from1; sweepAngle: line.reach }
            PathAngleArc { centerX: 0; centerY: 0; radiusX: line.inner; radiusY: line.inner; startAngle: line.from1 + line.reach; sweepAngle: -line.reach; moveToStart: false }
            PathLine { x: line.outer * Math.cos(line.from1 * Math.PI / 180); y: line.outer * Math.sin(line.from1 * Math.PI / 180) }
        }
        ShapePath {
            strokeColor: "transparent"
            fillGradient: RadialGradient {
                centerX: 0; centerY: 0; centerRadius: line.outer; focalX: 0; focalY: 0
                GradientStop { position: line.inner / line.outer; color: line.clear }
                GradientStop { position: line.radius / line.outer; color: line.solid }
                GradientStop { position: 1; color: line.clear }
            }
            PathAngleArc { centerX: 0; centerY: 0; radiusX: line.outer; radiusY: line.outer; startAngle: line.from2; sweepAngle: line.reach }
            PathAngleArc { centerX: 0; centerY: 0; radiusX: line.inner; radiusY: line.inner; startAngle: line.from2 + line.reach; sweepAngle: -line.reach; moveToStart: false }
            PathLine { x: line.outer * Math.cos(line.from2 * Math.PI / 180); y: line.outer * Math.sin(line.from2 * Math.PI / 180) }
        }
        // Over the end next to the name on each side: the segment's colour, opaque at the name and clear a
        // little way off, so the line grows out of nothing rather than stopping short. Plain rectangles
        // with a linear gradient, turned to the end's angle: the same on every renderer (a conical
        // gradient is measured the other way round on some).
        // The covers start `lap` px before the line's end, fully opaque there: where the two meet, each edge
        // is only partly covering its pixels, and a thin strip of the line would show through.
        readonly property real lap: 3
        readonly property real k: lap / (fadeLen + lap)
        function ramp(p) { return k + (1 - k) * p }
        Item {
            rotation: line.mid + line.nameHalf               // the end of the line after the name
            visible: line.reach > 0
            Rectangle {
                x: line.inner - 2; y: -line.lap
                width: line.outer - line.inner + 4; height: line.fadeLen + line.lap
                gradient: Gradient {      // eased at both ends, so the ramp shows no bright edge where it stops
                    orientation: Gradient.Vertical
                    GradientStop { position: 0; color: line.ground }
                    GradientStop { position: line.ramp(0); color: line.ground }
                    GradientStop { position: line.ramp(0.2); color: Qt.alpha(line.ground, 0.9) }
                    GradientStop { position: line.ramp(0.4); color: Qt.alpha(line.ground, 0.65) }
                    GradientStop { position: line.ramp(0.6); color: Qt.alpha(line.ground, 0.35) }
                    GradientStop { position: line.ramp(0.8); color: Qt.alpha(line.ground, 0.1) }
                    GradientStop { position: 1; color: Qt.alpha(line.ground, 0) }
                }
            }
        }
        Item {
            rotation: line.mid - line.nameHalf               // the end of the line before it
            visible: line.reach > 0
            Rectangle {
                x: line.inner - 2; y: -line.fadeLen
                width: line.outer - line.inner + 4; height: line.fadeLen + line.lap
                gradient: Gradient {
                    orientation: Gradient.Vertical
                    GradientStop { position: 0; color: Qt.alpha(line.ground, 0) }
                    GradientStop { position: 1 - line.ramp(0.8); color: Qt.alpha(line.ground, 0.1) }
                    GradientStop { position: 1 - line.ramp(0.6); color: Qt.alpha(line.ground, 0.35) }
                    GradientStop { position: 1 - line.ramp(0.4); color: Qt.alpha(line.ground, 0.65) }
                    GradientStop { position: 1 - line.ramp(0.2); color: Qt.alpha(line.ground, 0.9) }
                    GradientStop { position: 1 - line.ramp(0); color: line.ground }
                    GradientStop { position: 1; color: line.ground }
                }
            }
        }
    }

    // A band of light along the edges of a segment that dissolves towards its middle: a radial gradient
    // for the two arcs, and a linear one along each straight side.
    component EdgeGlow: Shape {
        id: glow
        property real from: 0
        property real sweep: 60
        property real r0: 0
        property real r1: 1
        property color tint: "#6cc8ff"
        property real strength: 0.8
        readonly property real w: Math.min(16, (r1 - r0) * 0.4)       // how far in it reaches
        readonly property color edge: Qt.alpha(tint, strength)
        readonly property color clear: Qt.alpha(tint, 0)
        readonly property real a1: from * Math.PI / 180
        readonly property real a2: (from + sweep) * Math.PI / 180
        preferredRendererType: Shape.CurveRenderer
        ShapePath {
            strokeColor: "transparent"
            fillGradient: RadialGradient {
                centerX: 0; centerY: 0; centerRadius: glow.r1; focalX: 0; focalY: 0
                GradientStop { position: glow.r0 / glow.r1; color: glow.edge }
                GradientStop { position: (glow.r0 + glow.w) / glow.r1; color: glow.clear }
                GradientStop { position: (glow.r1 - glow.w) / glow.r1; color: glow.clear }
                GradientStop { position: 1; color: glow.edge }
            }
            PathAngleArc { centerX: 0; centerY: 0; radiusX: glow.r1; radiusY: glow.r1; startAngle: glow.from; sweepAngle: glow.sweep }
            PathAngleArc { centerX: 0; centerY: 0; radiusX: glow.r0; radiusY: glow.r0; startAngle: glow.from + glow.sweep; sweepAngle: -glow.sweep; moveToStart: false }
            PathLine { x: glow.r1 * Math.cos(glow.a1); y: glow.r1 * Math.sin(glow.a1) }
        }
        // The side where the segment starts: the band goes inwards, clockwise from it.
        ShapePath {
            strokeColor: "transparent"
            fillGradient: LinearGradient {
                x1: glow.r0 * Math.cos(glow.a1); y1: glow.r0 * Math.sin(glow.a1)
                x2: x1 - glow.w * Math.sin(glow.a1); y2: y1 + glow.w * Math.cos(glow.a1)
                GradientStop { position: 0; color: glow.edge }
                GradientStop { position: 1; color: glow.clear }
            }
            startX: glow.r0 * Math.cos(glow.a1); startY: glow.r0 * Math.sin(glow.a1)
            PathLine { x: glow.r1 * Math.cos(glow.a1); y: glow.r1 * Math.sin(glow.a1) }
            PathLine { x: glow.r1 * Math.cos(glow.a1) - glow.w * Math.sin(glow.a1); y: glow.r1 * Math.sin(glow.a1) + glow.w * Math.cos(glow.a1) }
            PathLine { x: glow.r0 * Math.cos(glow.a1) - glow.w * Math.sin(glow.a1); y: glow.r0 * Math.sin(glow.a1) + glow.w * Math.cos(glow.a1) }
        }
        // The side where it ends: the band goes inwards, anticlockwise from it.
        ShapePath {
            strokeColor: "transparent"
            fillGradient: LinearGradient {
                x1: glow.r0 * Math.cos(glow.a2); y1: glow.r0 * Math.sin(glow.a2)
                x2: x1 + glow.w * Math.sin(glow.a2); y2: y1 - glow.w * Math.cos(glow.a2)
                GradientStop { position: 0; color: glow.edge }
                GradientStop { position: 1; color: glow.clear }
            }
            startX: glow.r0 * Math.cos(glow.a2); startY: glow.r0 * Math.sin(glow.a2)
            PathLine { x: glow.r1 * Math.cos(glow.a2); y: glow.r1 * Math.sin(glow.a2) }
            PathLine { x: glow.r1 * Math.cos(glow.a2) + glow.w * Math.sin(glow.a2); y: glow.r1 * Math.sin(glow.a2) - glow.w * Math.cos(glow.a2) }
            PathLine { x: glow.r0 * Math.cos(glow.a2) + glow.w * Math.sin(glow.a2); y: glow.r0 * Math.sin(glow.a2) - glow.w * Math.cos(glow.a2) }
        }
    }

    // The same outline as a Sector, but as straight pieces only (the arcs and corners are cut into short
    // lines). The shades use it: the curved version of one shade (the first hue's fifth, which crosses
    // 0 degrees) came out as stray lines on some screens.
    component FlatSector: Shape {
        id: flat
        property real from: 0
        property real sweep: 60
        property real r0: 0
        property real r1: 1
        property color fill: "black"
        property color line: "#50ffffff"
        property real lineWidth: 1
        property real round: 5
        readonly property real rc: Math.max(0, Math.min(round, (r1 - r0) / 2 - 1, sweep * Math.PI / 180 * r0 / 2 - 1))
        readonly property real ro: r1 - rc
        readonly property real ri: r0 + rc
        readonly property real ao: Math.asin(rc / ro) * 180 / Math.PI
        readonly property real ai: Math.asin(rc / ri) * 180 / Math.PI
        readonly property real to: from + sweep
        readonly property var points: {
            var out = [], D = Math.PI / 180
            function arc(r, d0, d1) {
                var n = Math.max(2, Math.ceil(Math.abs(d1 - d0) / 1.5))
                for (var i = 0; i <= n; i++) {
                    var d = (d0 + (d1 - d0) * i / n) * D
                    out.push(Qt.point(r * Math.cos(d), r * Math.sin(d)))
                }
            }
            // A corner: a quarter turn of the circle of radius rc whose centre is at polar (cr, cdeg).
            function corner(cr, cdeg, p0, p1) {
                var cx = cr * Math.cos(cdeg * D), cy = cr * Math.sin(cdeg * D)
                for (var i = 0; i <= 6; i++) {
                    var p = (p0 + (p1 - p0) * i / 6) * D
                    out.push(Qt.point(cx + rc * Math.cos(p), cy + rc * Math.sin(p)))
                }
            }
            arc(r1, from + ao, to - ao)
            corner(ro, to - ao, to - ao, to + 90)
            corner(ri, to - ai, to + 90, to - ai + 180)
            arc(r0, to - ai, from + ai)
            corner(ri, from + ai, from + ai + 180, from + 270)
            corner(ro, from + ao, from - 90, from + ao)
            return out
        }
        preferredRendererType: Shape.CurveRenderer
        ShapePath {
            fillColor: flat.fill
            strokeColor: flat.line
            strokeWidth: flat.lineWidth
            joinStyle: ShapePath.RoundJoin
            PathPolyline { path: flat.points }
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
        property real round: 5                  // how far the corners are rounded off, px
        // One outline with the four corners turned into small arcs: a ring sector whose sides are radial
        // lines. A corner's circle (radius rc) touches the arc and the side, so its centre lies rc inside
        // each, at (ro, from + ao) on the outer arc's side and (ri, from + ai) on the inner one's.
        readonly property real rc: Math.max(0, Math.min(round, (r1 - r0) / 2 - 1, sweep * Math.PI / 180 * r0 / 2 - 1))
        readonly property real ro: r1 - rc
        readonly property real ri: r0 + rc
        readonly property real ao: Math.asin(rc / ro) * 180 / Math.PI
        readonly property real ai: Math.asin(rc / ri) * 180 / Math.PI
        readonly property real fo: Math.sqrt(ro * ro - rc * rc)           // where the side's line meets each corner's circle
        readonly property real fi: Math.sqrt(ri * ri - rc * rc)
        readonly property real to: from + sweep
        function px(r, deg) { return r * Math.cos(deg * Math.PI / 180) }
        function py(r, deg) { return r * Math.sin(deg * Math.PI / 180) }
        preferredRendererType: Shape.CurveRenderer
        ShapePath {
            fillColor: sector.fill
            strokeColor: sector.line
            strokeWidth: sector.lineWidth
            joinStyle: ShapePath.RoundJoin
            startX: sector.px(sector.r1, sector.from + sector.ao); startY: sector.py(sector.r1, sector.from + sector.ao)
            PathAngleArc { centerX: 0; centerY: 0; radiusX: sector.r1; radiusY: sector.r1; startAngle: sector.from + sector.ao; sweepAngle: sector.sweep - 2 * sector.ao; moveToStart: false }
            PathArc { x: sector.px(sector.fo, sector.to); y: sector.py(sector.fo, sector.to); radiusX: sector.rc; radiusY: sector.rc; direction: PathArc.Clockwise }
            PathLine { x: sector.px(sector.fi, sector.to); y: sector.py(sector.fi, sector.to) }
            PathArc { x: sector.px(sector.r0, sector.to - sector.ai); y: sector.py(sector.r0, sector.to - sector.ai); radiusX: sector.rc; radiusY: sector.rc; direction: PathArc.Clockwise }
            PathAngleArc { centerX: 0; centerY: 0; radiusX: sector.r0; radiusY: sector.r0; startAngle: sector.to - sector.ai; sweepAngle: -(sector.sweep - 2 * sector.ai); moveToStart: false }
            PathArc { x: sector.px(sector.fi, sector.from); y: sector.py(sector.fi, sector.from); radiusX: sector.rc; radiusY: sector.rc; direction: PathArc.Clockwise }
            PathLine { x: sector.px(sector.fo, sector.from); y: sector.py(sector.fo, sector.from) }
            PathArc { x: sector.px(sector.r1, sector.from + sector.ao); y: sector.py(sector.r1, sector.from + sector.ao); radiusX: sector.rc; radiusY: sector.rc; direction: PathArc.Clockwise }
        }
    }

    Item {
        x: menu.width / 2
        y: menu.height / 2

        // Context menu: the quadrants.
        Repeater {
            model: menu.colourMode ? [] : menu.groups
            delegate: Item {
                required property int index
                required property string modelData
                readonly property bool hot: menu.hover === index
                readonly property real mid: menu.wedgeMid(index) * Math.PI / 180
                readonly property bool expanded: menu.hue === index    // its card is up
                readonly property bool marked: hot || expanded           // the label lights up
                z: expanded ? 1 : 0
                Sector {
                    from: menu.wedgeMid(index) - menu.wedgeSweep / 2 + 1; sweep: menu.wedgeSweep - 2
                    r0: menu.hole; r1: menu.ring
                    // The cards' own look: their dark window and border, a little lighter under the pointer,
                    // and the logo's light blue for the open one.
                    fill: hot && !expanded ? Theme.surface : Theme.window
                    line: expanded ? menu.focusColor : hot ? menu.focusColor : Theme.border
                    lineWidth: expanded ? 1.5 : 1
                    opacity: expanded || hot ? 1 : menu.wedgeRest
                }
                // The open one has a line along its middle, either side of the name: light blue next to the
                // name, fading towards the segment's sides.
                CentreLine {
                    visible: expanded
                    text: modelData
                    mid: menu.wedgeMid(index)
                    radius: (menu.hole + menu.ring) / 2
                    half: menu.wedgeSweep / 2
                    tint: menu.focusColor
                    ground: Theme.window
                }
                ArcLabel {
                    text: modelData
                    radius: (menu.hole + menu.ring) / 2
                    mid: menu.wedgeMid(index)
                    color: marked ? Theme.textStrong : menu.focusColor
                    bold: marked
                    opacity: marked ? 1 : 0.9
                }
            }
        }

        // Colour: the hues.
        Repeater {
            model: menu.colourMode ? menu.hueCount + 1 : 0
            delegate: Sector {
                required property int index
                readonly property bool focused: menu.hover === index
                from: index * menu.hueSweep; sweep: menu.hueSweep
                r0: menu.hole; r1: menu.ring
                fill: menu.hueColor(index)
                line: focused ? menu.focusOnHue(index) : "white"
                lineWidth: focused ? 4 : 2
                opacity: focused ? 1 : menu.restOpacity
                z: focused ? 1 : 0
            }
        }

        // A small arrow pointing outwards on a segment that has shades: the one in focus, and the one
        // whose shades are open.
        Repeater {
            model: menu.colourMode ? menu.hueCount + 1 : 0
            delegate: Item {
                required property int index
                visible: menu.hover === index || menu.hue === index
                rotation: (index + 0.5) * menu.hueSweep
                z: 3
                Shape {
                    x: menu.ring - 16
                    preferredRendererType: Shape.CurveRenderer
                    ShapePath {
                        fillColor: "transparent"
                        strokeColor: menu.focusOnHue(index)
                        strokeWidth: 2.5
                        capStyle: ShapePath.RoundCap
                        joinStyle: ShapePath.RoundJoin
                        startX: 0; startY: -8
                        PathLine { x: 8; y: 0 }
                        PathLine { x: 0; y: 8 }
                    }
                }
            }
        }

        // White, black and no colour (checkered).
        Repeater {
            model: menu.colourMode ? [menu.noneIndex, menu.whiteIndex, menu.blackIndex] : []
            delegate: Canvas {
                required property int modelData
                readonly property bool marked: menu.hover === modelData && (modelData !== menu.noneIndex || menu.noneAllowed)
                x: -menu.ring - 6; y: -menu.ring - 6
                width: 2 * menu.ring + 12; height: width
                opacity: modelData === menu.noneIndex && !menu.noneAllowed ? 0.25 : marked ? 1 : menu.restOpacity
                z: marked ? 1 : 0
                onMarkedChanged: requestPaint()
                onWidthChanged: requestPaint()
                onPaint: {
                    var c = getContext("2d")
                    c.reset()
                    var mid = width / 2
                    var from = modelData * menu.hueSweep * Math.PI / 180
                    var to = from + menu.hueSweep * Math.PI / 180
                    var inner = menu.hole
                    function path() {
                        c.beginPath()
                        c.arc(mid, mid, menu.ring, from, to, false)
                        c.arc(mid, mid, inner, to, from, true)
                        c.closePath()
                    }
                    path()
                    if (modelData === menu.noneIndex) {
                        c.save()
                        c.clip()
                        var q = 9
                        for (var i = 0; i * q < width; i++)
                            for (var j = 0; j * q < height; j++) {
                                c.fillStyle = (i + j) % 2 ? "#9a9a9a" : "#ffffff"
                                c.fillRect(i * q, j * q, q, q)
                            }
                        c.restore()
                    } else {
                        c.fillStyle = modelData === menu.whiteIndex ? "#ffffff" : "#000000"
                        c.fill()
                    }
                    path()
                    c.strokeStyle = marked ? String(menu.focusOnHue(modelData)) : "#ffffff"
                    c.lineWidth = marked ? 4 : 2
                    c.stroke()
                    if (!marked) {      // a dark edge, so that white shows on a white page
                        path()
                        c.strokeStyle = "#60000000"
                        c.lineWidth = 1
                        c.stroke()
                    }
                }
            }
        }

        // Colour: the shades of the clicked hue, fanned out around it.
        Repeater {
            model: menu.colourMode && menu.hue >= 0 ? menu.shades.length : 0
            delegate: FlatSector {
                required property int index
                from: (menu.hue + 0.5) * menu.hueSweep + (index - menu.shades.length / 2) * menu.shadeSweep
                sweep: menu.shadeSweep
                r0: menu.ring + 4; r1: menu.outer
                fill: menu.shadeColor(menu.hue, index)
                line: menu.shade === index ? menu.focusOnHue(menu.hue) : "white"
                lineWidth: menu.shade === index ? 4 : 2
                z: menu.shade === index ? 2 : 0
            }
        }

        Rectangle {
            id: backButton
            x: menu.outer - width
            y: -menu.outer
            width: 56; height: 28
            radius: 4
            visible: menu.colourMode && menu.hue >= 0
            color: menu.overBack ? "#2979ff" : "#1a1c21"
            opacity: menu.overBack ? 1 : menu.restOpacity
            Text { anchors.centerIn: parent; text: "Back"; color: "white"; font.pixelSize: 14 }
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
                text: ["Fill", "Stroke", "Shadow", "Label"][menu.target] + "  ("
                      + (menu.nextTarget() !== menu.target ? "Shift: " + ["fill", "outline", "shadow", "label"][menu.nextTarget()] : "")
                      + (menu.strokeAllowed ? "" : (menu.nextTarget() !== menu.target ? ", " : "") + "outline needs all the text selected")
                      + (menu.gradientMode ? ", click a shade to colour the selected stop" : ", click a shade to keep")
                      + (menu.sticky ? ", right-click goes back, drag to move the view, Esc closes)"
                                     : ", right-click " + (menu.hue >= 0 ? "goes back" : "closes") + ", Esc cancels)")
                color: "white"
            }
        }
    }
}
