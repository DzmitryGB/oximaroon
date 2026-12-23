# Working on the open document from a program

While Oximaroon runs, `oximaroon ctl` lets a program, such as an AI agent, see the document on the
screen, change it, and look at the result. Changes appear at once. Each `apply` is one step of
Undo. Nothing is saved to disk: that stays with the person at the window.

```
oximaroon ctl status                     what is open, the pages, layers and selection
oximaroon ctl tree [ID]                  the objects, as an outline
oximaroon ctl get ID...                  everything about some objects
oximaroon ctl selection                  everything about what is selected
oximaroon ctl apply [FILE]               make changes (from FILE or standard input)
oximaroon ctl render OUT.png             the current page as a picture
        [--page N | --ids ID...] [--dpi N] [--transparent]
oximaroon ctl help                       this guide
```

Every reply is one JSON object with `"ok"`. A refused request has `"error"` and changed nothing.
`ctl` exits with 0 when `ok`, 1 when refused and 2 when it could not reach the app. If several
copies of the app are running, choose one with `ctl --pid N ...`.

## Coordinates and units

Positions and sizes are in document units, 96 per inch (`mm * 96 / 25.4`). They are **page
coordinates**: the origin is the top-left corner of page 1, x to the right, y down, also for
objects inside groups. Pages are stacked downwards: page N starts at
`y = (N - 1) * (height + gap)`, with `height` and `gap` from `status`.

`bounds` is `[x, y, width, height]` of what an object covers, stroke included. It is read-only,
and it is how to find out how big a text came out.

## A change

```
oximaroon ctl apply <<'END'
{"state": "3.0", "ops": [
  {"op": "add", "ref": "box", "object":
    {"type": "rect", "x": 100, "y": 100, "w": 200, "h": 80, "radius": 8, "fill": "#4a90d9"}},
  {"op": "add", "object":
    {"type": "text", "x": 120, "y": 128, "text": "Hello", "font": {"size": 20}, "fill": "#ffffff"}},
  {"op": "update", "id": "$box", "move_by": [0, 10]}
]}
END
```

`state` is the `state` of the last reply you based the change on. If the person has edited the
document, or switched to another one, since then, the change is refused: read again and redo it.
Changes are also refused while the person is dragging something, drawing a path with the pen or
editing a text.

All operations of one request happen, or none does. The reply lists the objects added and changed,
with their new `bounds`, the ids given to each `"ref"` under `created`, and the new `state`.
Objects under `created` can be named `"$ref"` by later operations of the same request.

| `op` | Fields |
| --- | --- |
| `add` | `object`; optional `parent` (a layer or group; default: the active layer), `index` (0 is the bottom; default: on top), `ref` |
| `update` | `id` and the fields to change |
| `delete` | `id` |
| `move` | `id`; `parent` and `index`, to change group, layer or stacking order (the object stays where it is on the page) |
| `group` | `ids` (two or more); optional `name`, `ref` |

Locked objects cannot be changed; `{"op": "update", "id": 5, "locked": false}` unlocks one.

## Objects

| `type` | Fields |
| --- | --- |
| `rect` | `x`, `y` (top-left), `w`, `h`, optional `radius` |
| `ellipse` | `x`, `y` (centre), `rx`, `ry` |
| `path` | `d`: SVG path data, such as `"M10 10 L90 10 C90 50 50 90 10 90 Z"`. A line is a path |
| `text` | `x`, `y` (top-left of the first line), `text` (`\n` starts a line), optional `width` (wraps there), `font`, `runs` |
| `image` | `x`, `y`, `file` (absolute path of a PNG or JPEG), optional `w`, `h` |
| `group` | `children`: a list of objects |
| `layer` | optional `name`, `children`; added without a parent |

Common to all: `name`, `fill`, `stroke`, `opacity`, `transparency`, `visible`, `locked`.

A new shape given neither `fill` nor `stroke` gets the editor's blue fill and dark outline, and a
new text is black. Giving one of the two leaves the other off.

- **Colour:** `"#rrggbb"` or `"#rrggbbaa"`.
- **`fill`:** a colour, `null`, or a gradient:
  `{"type": "linear", "from": [0, 0], "to": [200, 0], "stops": [[0, "#ff0000"], [1, "#0000ff"]]}` or
  `{"type": "radial", "center": [100, 40], "radius": 100, "stops": [...]}`.
  Gradient points are in the object's own coordinates: from the top-left of a rect, text or image,
  from the centre of an ellipse, and for a path the coordinates its `d` had when it was added.
- **`stroke`:** `null`, or any of `{"color": ..., "width": 2, "join": "miter|round|bevel",
  "cap": "butt|round|square", "dash": [6, 3]}`. On `update`, fields left out keep their value.
  `color` may be a gradient.
- **`opacity`:** 0 (invisible) to 1 (solid).
- **`transparency`:** a fade instead of one opacity:
  `{"type": "linear", "start": 0, "end": 1, "angle": 90}` or `{"type": "radial", "start": 0, "end": 1}`,
  where 0 is solid and 1 invisible.
- **`font`:** any of `family` (`""` is the default sans-serif), `size`, `weight` (400 regular, 700
  bold), `italic`, `align` (`start|center|end|justify`), `line_height`, `letter_spacing`,
  `underline`, `strike`.
- **`runs`:** formatting inside a text. Say where with `"match": "H2O"` (every occurrence) or
  `"start"` and `"end"` counted in characters; then any of `family`, `size`, `weight`, `italic`,
  `letter_spacing`, `underline`, `strike`, `color`, `baseline` (`normal|super|sub`). Runs cannot
  overlap. Changing `text` without giving `runs` removes them.

## Changing what is there

`update` takes the fields above, and:

- `x`, `y`: where to put the object: the top-left corner of a rect, text or image, the centre of an
  ellipse, and the top-left of `bounds` for a path or group;
- `move_by`: `[dx, dy]`;
- `rotate_by`: degrees, clockwise, about the middle of the object;
- `d`: a path's new outline, in page coordinates.

A rotated, scaled or skewed object is reported with its `transform` on the page, `[a, b, c, d, e,
f]` as in SVG.

## The socket

`ctl` talks to `$XDG_RUNTIME_DIR/oximaroon/<pid>.sock`, which only your own user can open. One
connection carries one request line and one reply line, so a program can use it directly: the
request is `{"cmd": "status"}`, `{"cmd": "tree", "id": 1}`, `{"cmd": "get", "ids": [2]}`,
`{"cmd": "selection"}`, `{"cmd": "apply", "state": ..., "ops": [...]}` or
`{"cmd": "render", "ids": [2], "page": 1, "dpi": 96, "background": "white"}`.

Set `OXIMAROON_NO_AGENT=1` to start the app without the socket.
