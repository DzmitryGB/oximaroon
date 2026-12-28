# Working on the open document from a program

While Oximaroon runs, `oximaroon ctl` lets a program, such as an AI agent, see the document on the
screen, change it, look at the result, and do most of what the menus do. Changes appear at once.
Each `apply` is one step of Undo. Nothing is written to disk unless asked with `save` or `export`.
Quitting the app and closing a document are left to the person at the window.

```
oximaroon ctl status                     what is open, the pages, layers, selection and view
oximaroon ctl tree [ID]                  the objects, as an outline
oximaroon ctl get ID... [--nodes]        everything about some objects
oximaroon ctl selection [--nodes]        everything about what is selected
oximaroon ctl apply [FILE]               make changes (from FILE or standard input)
oximaroon ctl render OUT.png             the current page as a picture
        [--page N | --ids ID,...] [--dpi N] [--background transparent]
oximaroon ctl undo STATE [--steps N]     and redo
oximaroon ctl select [ID...]             select objects (none: clear the selection)
oximaroon ctl view --fit page|pages|all|selection | --ids ID,... | --page N
oximaroon ctl view [--zoom N] [--center X,Y]
oximaroon ctl save [FILE.oxm] [--overwrite]
oximaroon ctl open FILE.oxm | new | switch TAB
oximaroon ctl export FILE.svg|png|pdf|pptx [options]
oximaroon ctl import FILE.svg|pdf|pptx [options]
oximaroon ctl inspect FILE.pdf|pptx      the pages or slide layouts, before importing
oximaroon ctl help                       this guide
```

Every reply is one JSON object with `"ok"`. A refused request has `"error"` and changed nothing.
`ctl` exits with 0 when `ok`, 1 when refused and 2 when it could not reach the app. If several
copies of the app are running, choose one with `ctl --pid N ...`.

While the person drags something, changes are refused. While they edit a text, the text being
edited cannot be changed, and neither can anything that would end the editing (undo, opening,
switching tabs, moving the view, selecting).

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
| `ungroup` | `ids`; `"all": true` also dissolves the groups inside |
| `duplicate` | `ids`; optional `move_by` (default `[10, 10]`), `ref` |
| `boolean` | `ids`, `how`: `union`, `subtract` (the bottom one minus the rest), `intersect`, `exclude`; `ref` |
| `to_path` | `ids`: rectangles, ellipses and texts become paths |
| `join`, `reverse` | `ids` of paths |
| `align` | `ids`, `how`: `left`, `center`, `right`, `top`, `middle`, `bottom`; `to`: `selection` (default) or `page` |
| `distribute` | `ids` (three or more), `how`: `centers_x`, `centers_y`, `gaps_x`, `gaps_y` |
| `arrange` | `ids`, `how`: `front`, `forward`, `backward`, `back` |
| `nodes` | `id` of a path, `do`, `node` (see below) |
| `page` | `do`: `size`, `add`, `duplicate`, `delete`, `move` (see below) |
| `guides` | `guides`: the whole new list, such as `[{"x": 100}, {"y": 50}]` |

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

Common to all: `name`, `fill`, `stroke`, `opacity`, `transparency`, `shadow`, `visible`, `locked`.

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
- **`shadow`:** `null`, or any of `{"color": "#000000", "opacity": 0.4, "x": 4, "y": 4, "blur": 8}`: a
  soft shadow behind the shape, `x` and `y` in page units (right and down are positive) and `blur`
  its radius. It keeps its direction on the page when the shape is turned. On `update`, fields left
  out keep their value, and a shape without a shadow gets the values shown here.
- **`font`:** any of `family` (`""` is the default sans-serif), `size`, `weight` (400 regular, 700
  bold), `italic`, `align` (`start|center|end|justify`), `line_height`, `letter_spacing`,
  `underline`, `strike`.
- **`runs`:** formatting inside a text. Say where with `"match": "H2O"` (every occurrence) or
  `"start"` and `"end"` counted in characters; then any of `family`, `size`, `weight`, `italic`,
  `letter_spacing`, `underline`, `strike`, `color`, `baseline` (`normal|super|sub`). Runs cannot
  overlap. Changing `text` without giving `runs` removes them.
- **`on`, `along`, `valign`:** tie a text to a shape (a rect, ellipse, image or path) as its label.
  `"on": <id or "$ref">` puts the text in the shape, centred, wrapping at its width (`x`, `y` are not
  needed: the shape places it); `"valign": "top|middle|bottom"` says where in the shape. With
  `"along": true`, or `{"start": 40, "dist": 6, "reverse": false}`, the text runs along the shape's outline
  instead: `start` is how far along it begins, `dist` how far off the line it sits (positive is outside a
  clockwise shape), `reverse` runs it the other way. A path with no `fill` and no `stroke` is an invisible
  line for text to follow. A shape has one label. The label follows its shape when that moves, turns or
  resizes. `get` shows `on` and `valign` or `along` for a tied text. On `update`, `"on": null` unties a text
  (it stays where it is), `"along": false` puts it back inside the shape, and what is not said keeps its
  value. If the shape is deleted the text stays as it was, bent or not, and no longer says `on`.

## Changing what is there

`update` takes the fields above, and:

- `x`, `y`: where to put the object: the top-left corner of a rect, text or image, the centre of an
  ellipse, and the top-left of `bounds` for a path or group;
- `move_by`: `[dx, dy]`;
- `rotate_by`: degrees, clockwise, about the middle of the object;
- `d`: a path's new outline, in page coordinates.

- `clip`: on a layer or group, path data that limits what shows inside it, or `null`.

A rotated, scaled or skewed object is reported with its `transform` on the page, `[a, b, c, d, e,
f]` as in SVG.

## Single anchors

`get --nodes` lists a path's anchors as `nodes`: for each subpath, `closed` and `anchors`, each with
`at`, `in` and `out` (the point and its two handles, on the page). A `nodes` operation names one by
`"node": [subpath, anchor]`, counted from 0:

| `do` | Fields |
| --- | --- |
| `move` | `by: [dx, dy]` or `to: [x, y]` |
| `handle` | `side`: `in` or `out`; `to: [x, y]`; `"alone": true` leaves the other handle of a smooth anchor |
| `smooth`, `corner`, `delete` | |
| `insert` | a new anchor on the segment that starts at this one, at `t` (0 to 1, default 0.5) |
| `break` | cut the path at this anchor |

## Pages

| `do` | Fields |
| --- | --- |
| `size` | `width`, `height`, `unit` (`px`, the default, `mm`, `in`, `pt`); the size is for all pages |
| `add` | optional `page`: the number the new page gets (default: last) |
| `duplicate`, `delete` | `page` |
| `move` | `page`, `to` |

## The window, the history and files

- `undo` and `redo` take the `state` you last saw, so they never take back what you have not seen.
- `select` changes what is selected on screen. `view` fits something in the window, goes to a page,
  or sets `zoom` (1 is 100 %) and `center`.
- `save` writes the document as `.oxm`; without a path, to its own file. `export` picks the format
  from the extension. Neither replaces another file that exists without `--overwrite`.
- `export` options: `--area` is `page` (default for SVG and PNG), `pages` (default for PDF),
  `drawing` or `selection` (`--ids` or what is selected; not PDF); `--page N`; `--dpi N` and
  `--transparent` for PNG.
- `open` and `new` add a tab (an untouched empty one is reused); `switch` takes a tab's `id` from
  `status`.
- `import` adds an SVG, the pages of a PDF (`--pages 1,3`, `--text false` for outlines) or one
  slide layout of a `.pptx` (`--layout N`), which opens as a new document in its own tab. PNG and JPEG pictures are added with an `image` object.

## The socket

`ctl` talks to `$XDG_RUNTIME_DIR/oximaroon/<pid>.sock`, which only your own user can open. One
connection carries one request line and one reply line, so a program can use it directly: the
request is `{"cmd": "status"}`, `{"cmd": "tree", "id": 1}`, `{"cmd": "get", "ids": [2]}`,
`{"cmd": "selection"}`, `{"cmd": "apply", "state": ..., "ops": [...]}`,
`{"cmd": "render", "ids": [2], "dpi": 96}`, and so on: each command of `ctl` is a `cmd`, and each
`--name value` a field of the same name. Paths must be absolute.

Set `OXIMAROON_NO_AGENT=1` to start the app without the socket.
