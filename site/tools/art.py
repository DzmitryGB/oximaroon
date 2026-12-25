#!/usr/bin/env python3
"""Draw the illustrations on the site with Oximaroon itself.

Each scene is built through `oximaroon ctl` in a copy of the app that has no window (Qt's offscreen
platform) and a private config folder, then rendered to a PNG. Run it from anywhere:

    python3 site/tools/art.py [path/to/oximaroon] [output folder]

The scenes are code, so the pictures can be redrawn for every release.
"""
import json
import math
import os
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
BIN = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "target", "release", "oximaroon")
OUT = sys.argv[2] if len(sys.argv) > 2 else os.path.join(ROOT, "site", "img")

RUST, MAROON, CREAM, BLUE = "#86340f", "#2e0b14", "#f7ece0", "#6cc8ff"


def lin(x0, y0, x1, y1, *stops):
    n = len(stops) - 1
    return {"type": "linear", "from": [x0, y0], "to": [x1, y1],
            "stops": [[i / n, c] for i, c in enumerate(stops)]}


def rad(cx, cy, r, *stops):
    n = len(stops) - 1
    return {"type": "radial", "center": [cx, cy], "radius": r,
            "stops": [[i / n, c] for i, c in enumerate(stops)]}


def star(cx, cy, outer, inner, points=5, turn=-90):
    pts = []
    for i in range(points * 2):
        r = outer if i % 2 == 0 else inner
        a = math.radians(turn + i * 180 / points)
        pts.append((cx + r * math.cos(a), cy + r * math.sin(a)))
    return "M" + " L".join(f"{x:.1f} {y:.1f}" for x, y in pts) + " Z"


def heart(cx, cy, s):
    p = lambda x, y: f"{cx + x * s:.1f} {cy + y * s:.1f}"
    return (f"M{p(0, 0.9)} C{p(-1.6, -0.5)} {p(-1.1, -1.7)} {p(0, -0.75)} "
            f"C{p(1.1, -1.7)} {p(1.6, -0.5)} {p(0, 0.9)} Z")


def hero():
    ops = [
        {"op": "page", "do": "size", "width": 1200, "height": 630},
        {"op": "add", "object": {"type": "rect", "x": 0, "y": 0, "w": 1200, "h": 630,
                                 "fill": lin(0, 0, 1200, 630, "#86340f", "#2e0b14")}},
        {"op": "add", "object": {"type": "ellipse", "x": 930, "y": 150, "rx": 420, "ry": 420,
                                 "fill": rad(0, 0, 420, "#ffb36b", "#ff7a3d"),
                                 "transparency": {"type": "radial", "start": 0.55, "end": 1}}},
        {"op": "add", "object": {"type": "ellipse", "x": 200, "y": 560, "rx": 380, "ry": 300,
                                 "fill": rad(0, 0, 380, BLUE, "#2979ff"),
                                 "transparency": {"type": "radial", "start": 0.7, "end": 1}}},
    ]
    # A loose grid of cards, in the look of the editor's own shapes.
    cards = [(640, 70, 200, 150, 22, lin(0, 0, 200, 150, "#ffd2a1", "#e8793a")),
             (870, 110, 170, 170, 85, lin(0, 0, 170, 170, "#9be0ff", "#2979ff")),
             (700, 260, 150, 150, 18, lin(0, 0, 150, 150, "#f7ece0", "#c98d6b")),
             (880, 330, 220, 120, 26, lin(0, 0, 220, 120, "#c9a0ff", "#6b3fd0")),
             (640, 440, 190, 120, 20, lin(0, 0, 190, 120, "#8ef0c0", "#1fa36d"))]
    for x, y, w, h, r, fill in cards:
        ops.append({"op": "add", "object": {
            "type": "rect", "x": x, "y": y, "w": w, "h": h, "radius": r, "fill": fill,
            "stroke": {"color": "#ffffff55", "width": 2}}})
    ops += [
        {"op": "add", "object": {"type": "path", "d": star(775, 145, 52, 22), "fill": "#ffffff",
                                 "opacity": 0.9}},
        {"op": "add", "object": {"type": "path", "d": heart(955, 195, 38), "fill": "#ffffff",
                                 "opacity": 0.9}},
        {"op": "add", "object": {"type": "path", "d": star(775, 335, 52, 40, 6, 0),
                                 "fill": "#2e0b14", "opacity": 0.8}},
        {"op": "add", "object": {"type": "ellipse", "x": 990, "y": 390, "rx": 44, "ry": 44,
                                 "fill": None,
                                 "stroke": {"color": "#ffffff", "width": 5, "dash": [2, 10], "cap": "round"}}},
        {"op": "add", "object": {"type": "path", "d": "M650 540 C 700 470 770 610 820 520",
                                 "fill": None,
                                 "stroke": {"color": "#ffffff", "width": 6, "cap": "round"}}},
        # The wordmark.
        {"op": "add", "object": {"type": "text", "x": 70, "y": 175, "text": "Oximaroon",
                                 "font": {"size": 104, "weight": 700}, "fill": CREAM}},
        {"op": "add", "object": {"type": "text", "x": 74, "y": 305, "width": 470,
                                 "text": "A fast 2D vector editor for Linux, with menus where you are working.",
                                 "font": {"size": 30, "line_height": 1.3}, "fill": "#f7ece0cc"}},
        {"op": "add", "object": {"type": "rect", "x": 74, "y": 440, "w": 290, "h": 58, "radius": 29,
                                 "fill": BLUE}},
        {"op": "add", "object": {"type": "text", "x": 108, "y": 452, "text": "Free and open source",
                                 "font": {"size": 20, "weight": 700}, "fill": MAROON}},
    ]
    return ops


def text():
    body = ("Type in a box and it wraps where you set the width. Justify it, centre it or "
            "leave it ragged. Inside one text you can mix bold, italic, underline, strike-through, "
            "colour and size, and write H2O or E = mc2 with real subscripts and superscripts.")
    at = lambda word: body.index(word)
    runs = [
        {"match": "bold", "weight": 700},
        {"match": "italic", "italic": True},
        {"match": "underline", "underline": True},
        {"match": "strike-through", "strike": True},
        {"match": "colour", "color": "#d0481f", "weight": 700},
        {"start": at("H2O") + 1, "end": at("H2O") + 2, "baseline": "sub"},
        {"start": at("mc2") + 2, "end": at("mc2") + 3, "baseline": "super"},
    ]
    ops = [
        {"op": "page", "do": "size", "width": 1000, "height": 620},
        {"op": "add", "object": {"type": "rect", "x": 0, "y": 0, "w": 1000, "h": 620,
                                 "fill": lin(0, 0, 1000, 620, "#f7ece0", "#ead3bd")}},
        {"op": "add", "object": {"type": "text", "x": 60, "y": 48, "text": "Text that wraps and aligns",
                                 "font": {"size": 46, "weight": 700}, "fill": MAROON}},
        {"op": "add", "object": {
            "type": "text", "x": 60, "y": 130, "width": 520, "text": body, "fill": "#3a2a2e",
            "font": {"size": 22, "align": "justify", "line_height": 1.45}, "runs": runs}},
        {"op": "add", "object": {"type": "rect", "x": 640, "y": 130, "w": 300, "h": 200, "radius": 16,
                                 "fill": lin(0, 0, 300, 200, RUST, MAROON)}},
        {"op": "add", "object": {"type": "text", "x": 660, "y": 160, "width": 260, "text": "Centred on a card",
                                 "font": {"size": 34, "weight": 700, "align": "center"}, "fill": CREAM}},
        {"op": "add", "object": {"type": "text", "x": 660, "y": 250, "width": 260,
                                 "text": "Roboto, Liberation, Tinos and Carlito are built in.",
                                 "font": {"size": 18, "align": "center"}, "fill": "#f7ece0cc"}},
        {"op": "add", "object": {"type": "text", "x": 60, "y": 420, "text": "Right aligned, in a serif",
                                 "font": {"family": "Tinos", "size": 40, "italic": True, "align": "end"},
                                 "width": 880, "fill": RUST}},
        {"op": "add", "object": {"type": "text", "x": 60, "y": 500, "text": "MONOSPACED  0123456789",
                                 "font": {"family": "Liberation Mono", "size": 32, "letter_spacing": 2},
                                 "fill": "#1b5e8c"}},
    ]
    return ops


def paths():
    ops = [
        {"op": "page", "do": "size", "width": 1000, "height": 620},
        {"op": "add", "object": {"type": "rect", "x": 0, "y": 0, "w": 1000, "h": 620,
                                 "fill": lin(0, 0, 0, 620, "#1d1620", "#2e0b14")}},
    ]
    # Two circles and the shapes you can get from them with path operations.
    base = [(130, 150, "#ff9d57", "#e8793a"), (200, 150, "#6cc8ff", "#2979ff")]
    for i, (x, y, c1, c2) in enumerate(base):
        ops.append({"op": "add", "ref": f"c{i}", "object": {
            "type": "ellipse", "x": x, "y": y, "rx": 70, "ry": 70,
            "fill": lin(-70, -70, 70, 70, c1, c2), "opacity": 0.9}})
    ops.append({"op": "add", "object": {"type": "text", "x": 80, "y": 245, "text": "Overlapping shapes",
                                        "font": {"size": 22}, "fill": "#f7ece0cc"}})
    # The result of a union and an intersection, side by side.
    for j, (ox, how, label) in enumerate([(430, "union", "Union"), (700, "intersect", "Intersect")]):
        ops.append({"op": "add", "ref": f"a{j}", "object": {
            "type": "ellipse", "x": ox, "y": 150, "rx": 70, "ry": 70, "fill": "#ff9d57"}})
        ops.append({"op": "add", "ref": f"b{j}", "object": {
            "type": "ellipse", "x": ox + 70, "y": 150, "rx": 70, "ry": 70, "fill": "#6cc8ff"}})
        ops.append({"op": "boolean", "ids": [f"$a{j}", f"$b{j}"], "how": how, "ref": f"r{j}"})
        ops.append({"op": "update", "id": f"$r{j}", "fill": lin(0, 0, 200, 0, "#ffd2a1", "#6cc8ff"),
                    "stroke": {"color": "#ffffff", "width": 3}})
        ops.append({"op": "add", "object": {"type": "text", "x": ox - 30, "y": 245, "text": label,
                                            "font": {"size": 22}, "fill": "#f7ece0cc"}})
    # Strokes: dashes, caps and a gradient.
    ops += [
        {"op": "add", "object": {"type": "path", "d": "M80 360 H900", "fill": None,
                                 "stroke": {"color": "#f7ece0", "width": 10, "dash": [1, 18], "cap": "round"}}},
        {"op": "add", "object": {"type": "path", "d": "M80 420 H900", "fill": None,
                                 "stroke": {"color": "#f7ece0", "width": 10, "dash": [40, 16], "cap": "butt"}}},
        {"op": "add", "object": {"type": "path", "d": "M80 480 C 300 380, 500 580, 900 480", "fill": None,
                                 "stroke": {"color": lin(80, 0, 900, 0, "#ff9d57", "#6cc8ff"), "width": 14,
                                            "cap": "round"}}},
        {"op": "add", "object": {"type": "rect", "x": 80, "y": 530, "w": 820, "h": 50, "radius": 25,
                                 "fill": lin(0, 0, 820, 0, "#c9a0ff", "#6b3fd0"),
                                 "transparency": {"type": "linear", "start": 0, "end": 1, "angle": 0}}},
    ]
    return ops


SCENES = {"hero": hero, "text": text, "paths": paths}


def ctl(env, *args, check=True):
    p = subprocess.run([BIN, "ctl", *args], env=env, capture_output=True, text=True, timeout=60)
    if check and p.returncode != 0:
        raise SystemExit(f"ctl {' '.join(args)}: {p.stdout}{p.stderr}")
    return json.loads(p.stdout) if p.stdout.strip() else {}


def draw(name, ops, dpi, run):
    env = dict(os.environ, QT_QPA_PLATFORM="offscreen",
               XDG_CONFIG_HOME=os.path.join(run, "cfg"), XDG_RUNTIME_DIR=os.path.join(run, "rt"))
    os.makedirs(env["XDG_CONFIG_HOME"], exist_ok=True)
    os.makedirs(env["XDG_RUNTIME_DIR"], mode=0o700, exist_ok=True)
    app = subprocess.Popen([BIN], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        for _ in range(60):
            if ctl(env, "status", check=False).get("ok"):
                break
            time.sleep(0.5)
        else:
            raise SystemExit("the app did not start")
        status = ctl(env, "status")
        request = os.path.join(run, name + ".json")
        with open(request, "w") as f:
            json.dump({"state": status["state"], "ops": ops}, f)
        reply = ctl(env, "apply", request, check=False)
        if not reply.get("ok"):
            raise SystemExit(f"{name}: {reply}")
        os.makedirs(OUT, exist_ok=True)
        target = os.path.join(OUT, name + ".png")
        ctl(env, "render", target, "--dpi", str(dpi))
        print("wrote", target)
    finally:
        app.terminate()
        try:
            app.wait(timeout=10)
        except subprocess.TimeoutExpired:
            app.kill()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as run:
        for name, scene in SCENES.items():
            draw(name, scene(), 144, run)
