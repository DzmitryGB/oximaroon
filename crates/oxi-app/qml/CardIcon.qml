import QtQuick

// The pictures on the buttons of the context menu's Object card. They are drawn on an 18 unit grid
// and snapped to whole pixels with 2 px lines, so that straight edges stay sharp.
Canvas {
    id: icon
    property string kind: ""        // "cut", "union", ..., or "align0" to "align9" (as OptionsBar.AlignIcon)
    property color ink: Theme.text
    width: 22; height: 22
    onKindChanged: requestPaint()
    onInkChanged: requestPaint()
    onPaint: {
        var c = getContext("2d")
        c.reset()
        var s = String(ink)
        c.fillStyle = s; c.strokeStyle = s; c.lineWidth = 2
        c.lineCap = "square"; c.lineJoin = "miter"
        var k = width / 18
        function p(v) { return Math.round(v * k) }
        function line() {
            c.beginPath(); c.moveTo(p(arguments[0]), p(arguments[1]))
            for (var i = 2; i < arguments.length; i += 2) c.lineTo(p(arguments[i]), p(arguments[i + 1]))
            c.stroke()
        }
        function box(x, y, w, h) { c.strokeRect(p(x), p(y), p(x + w) - p(x), p(y + h) - p(y)) }
        function solid(x, y, w, h) { c.fillRect(p(x), p(y), p(x + w) - p(x), p(y + h) - p(y)) }
        function hole(x, y, w, h) { c.clearRect(p(x), p(y), p(x + w) - p(x), p(y + h) - p(y)) }
        function ring(x, y, r) { c.beginPath(); c.arc(p(x), p(y), r * k, 0, 2 * Math.PI); c.stroke() }
        // Corners and the middle of each side, with clear gaps between.
        function dashed(x, y, w, h) {
            var a = w / 6, b = h / 6
            c.lineCap = "butt"
            line(x, y + b, x, y, x + a, y); line(x + w - a, y, x + w, y, x + w, y + b)
            line(x + w, y + h - b, x + w, y + h, x + w - a, y + h); line(x + a, y + h, x, y + h, x, y + h - b)
            line(x + w / 2 - a / 2, y, x + w / 2 + a / 2, y); line(x + w / 2 - a / 2, y + h, x + w / 2 + a / 2, y + h)
            line(x, y + h / 2 - b / 2, x, y + h / 2 + b / 2); line(x + w, y + h / 2 - b / 2, x + w, y + h / 2 + b / 2)
            c.lineCap = "square"
        }
        function clipboard() { box(3, 3, 12, 14); solid(6, 1, 6, 4) }
        function outlines() { box(2, 2, 10, 10); box(6, 6, 10, 10) }

        // Align (0-5) and distribute (6-9); the vertical ones are the horizontal ones on their side.
        if (kind.indexOf("align") === 0) {
            var n = Number(kind.slice(5))
            var vertical = n === 3 || n === 4 || n === 5 || n === 7 || n === 9
            if (vertical) c.transform(0, 1, 1, 0, 0, 0)
            var m = vertical && n < 6 ? n - 3 : n
            if (m <= 2) {
                var gx = [2, 9, 16][m]
                line(gx, 1, gx, 17)
                var long_ = [[4, 12], [3, 12], [2, 12]][m], short_ = [[4, 8], [5, 8], [6, 8]][m]
                solid(long_[0], 3, long_[1], 5); solid(short_[0], 10, short_[1], 5)
            } else if (m === 6 || m === 7) {
                var at = [[2, 3], [7, 4], [13, 3]]
                for (var i = 0; i < 3; i++) {
                    solid(at[i][0], 5, at[i][1], 8)
                    line(at[i][0] + at[i][1] / 2, 1, at[i][0] + at[i][1] / 2, 17)
                }
            } else {
                solid(1, 4, 3, 10); solid(7, 4, 4, 10); solid(14, 4, 3, 10)
                line(5, 9, 6, 9); line(12, 9, 13, 9)
            }
            return
        }

        // The colour wheel: the one picture in its own colours.
        if (kind === "colours") {
            c.lineCap = "butt"; c.lineWidth = 5 * k
            for (var h = 0; h < 6; h++) {
                c.strokeStyle = String(Qt.hsla(h / 6, 0.8, 0.55, 1))
                c.beginPath(); c.arc(width / 2, height / 2, 6 * k, h * Math.PI / 3, (h + 1) * Math.PI / 3); c.stroke()
            }
            return
        }

        switch (kind) {
        // An arrow turning back over the top; redo is its mirror image.
        case "undo": case "redo":
            if (kind === "redo") c.transform(-1, 0, 0, 1, width, 0)
            c.beginPath(); c.moveTo(p(4), p(8)); c.lineTo(p(11), p(8)); c.arc(p(11), p(11.5), p(11.5) - p(8), -Math.PI / 2, Math.PI / 2); c.lineTo(p(8), p(15)); c.stroke()
            line(7, 5, 4, 8, 7, 11); break
        case "cut": ring(5, 14, 2.3); ring(13, 14, 2.3); line(6.3, 12, 13, 2); line(11.7, 12, 5, 2); break
        case "copy": box(2, 2, 9, 9); box(7, 7, 9, 9); break
        case "paste": clipboard(); break
        case "pasteInPlace": clipboard(); line(9, 7, 9, 13); line(6, 10, 12, 10); break
        case "duplicate": box(2, 2, 9, 9); box(7, 7, 9, 9); line(11.5, 9.5, 11.5, 13.5); line(9.5, 11.5, 13.5, 11.5); break
        case "delete": line(3, 4, 15, 4); line(7, 4, 7, 2, 11, 2, 11, 4); line(4, 5, 5, 16, 13, 16, 14, 5); line(7, 7, 7, 13); line(11, 7, 11, 13); break
        case "selectAll": dashed(2, 2, 14, 14); solid(5, 5, 8, 8); break
        case "selectNone": dashed(2, 2, 14, 14); break
        // Stacking: the object, and an arrow up or down; a bar at the arrow's end for all the way.
        case "front": solid(1, 6, 8, 8); line(13, 15, 13, 6); line(10, 9, 13, 6, 16, 9); line(10, 2, 16, 2); break
        case "forward": solid(1, 6, 8, 8); line(13, 15, 13, 3); line(10, 6, 13, 3, 16, 6); break
        case "backward": solid(1, 6, 8, 8); line(13, 3, 13, 15); line(10, 12, 13, 15, 16, 12); break
        case "back": solid(1, 6, 8, 8); line(13, 3, 13, 12); line(10, 9, 13, 12, 16, 9); line(10, 16, 16, 16); break
        case "group": dashed(1, 1, 16, 16); solid(4, 4, 6, 6); solid(8, 8, 6, 6); break
        case "ungroup": solid(1, 1, 7, 7); solid(10, 10, 7, 7); line(11, 7, 15, 3); line(12, 3, 15, 3, 15, 6); break
        case "ungroupAll": solid(1, 1, 6, 6); solid(11, 1, 6, 6); solid(1, 11, 6, 6); solid(11, 11, 6, 6); break
        case "lock": solid(3, 8, 12, 9); c.beginPath(); c.arc(p(9), p(6), 3.5 * k, Math.PI, 0); c.stroke(); line(5.5, 6, 5.5, 8); line(12.5, 6, 12.5, 8); break
        case "unlock": solid(3, 8, 12, 9); c.beginPath(); c.arc(p(9), p(5), 3.5 * k, Math.PI, 0); c.stroke(); line(5.5, 5, 5.5, 8); break
        case "toPage": box(3, 1, 12, 16); solid(6, 6, 6, 6); break
        case "union": solid(2, 2, 10, 10); solid(6, 6, 10, 10); break
        case "subtract": solid(2, 2, 10, 10); hole(6, 6, 6, 6); box(6, 6, 10, 10); break
        case "intersect": outlines(); solid(6, 6, 6, 6); break
        case "exclude": solid(2, 2, 10, 10); solid(6, 6, 10, 10); hole(6, 6, 6, 6); box(6, 6, 6, 6); break
        case "toPath": c.beginPath(); c.moveTo(p(3), p(14)); c.bezierCurveTo(p(3), p(2), p(15), p(2), p(15), p(14)); c.stroke(); solid(1, 12, 5, 5); solid(12, 12, 5, 5); break
        case "reverse": line(2, 6, 15, 6); line(12, 3, 15, 6, 12, 9); line(16, 12, 3, 12); line(6, 9, 3, 12, 6, 15); break
        case "join": line(2, 14, 7, 9); line(11, 9, 16, 14); solid(6, 6, 6, 6); break
        case "break": line(1, 14, 5, 10); line(13, 10, 17, 14); box(4, 6, 3, 3); box(11, 6, 3, 3); break
        }
    }
}
