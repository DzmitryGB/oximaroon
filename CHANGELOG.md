# Changelog

Notable changes to Oximaroon. Fuller notes for each release are in [docs/release-notes](docs/release-notes).

## Unreleased

### Added
- **Status bar:** the selection's width and height come first, with the proportion lock between them.
- **Colour wheel, Keep open:** a button in the bar along the top keeps the wheel up after a colour is picked. A click
  off the rings selects what is there, a drag or the scroll wheel moves the view (Ctrl zooms, as do Ctrl+= and
  Ctrl+-), and only Esc closes it. The selection's frame stands off the shape while the wheel is up.
- **Context menu:** a drag, the scroll wheel (Ctrl zooms) and Ctrl+=/Ctrl+- move and zoom the view off the ring and
  the cards; Tab and Shift+Tab step through the cards.

### Fixed
- One shade of the colour wheel's outer ring (the first hue's fifth) could be drawn as stray lines on some screens.
- The colour wheel offers the Shadow target only for a shape that has a shadow, and no longer makes a default one;
  Shift skips it otherwise.
- Kept open, Shift on the colour just kept now shows it on the new target at once, not after the pointer moves.

## 0.3.0 (2026-12-29)

### Added
- **Shadows:** a shape can have a soft shadow (offset, blur and darkness in the Object card, beside Transparency). It
  keeps its direction when the shape is turned, follows the shape's stroke and transparency, and is exported to
  SVG, PNG, PDF (a picture under the vector shape) and PowerPoint (a native shadow on shapes). The agent API sets it
  with `shadow` and reads it back.
- **Shadow tool (Shift+W):** one handle on the canvas moves a shape's shadow (half as far as the handle), and a small
  strip under the shape sets Blur (1 to 12 take most of the line) and Dark. Choosing it with a shape selected gives
  the shape a small shadow.
- **Labels:** text tied to a shape. Type with one shape selected and the text is its label, centred inside; it
  moves, turns, resizes and undoes with the shape, and its letters grow and shrink with it (by the smaller of the
  width and height changes, so resizing both ways keeps the line breaks).
- **Text along an outline (Shift+T):** text on the outline of a shape or on a line drawn for it, with handles for
  where it starts and how far off the line it sits, and a flip. Align left, centre and right put it against its
  shape.
- Agent access to labels and to text along an outline.
- The colour wheel has a **Shadow** target that colours the shadow and a **Label** target that colours the text of a
  selected shape's label, beside Fill and Stroke; **Shift** goes on to the next, and the bar along the top has them
  as a drop-down.
- The status bar has the proportion lock: a chain that follows **Alt** and flips the link when clicked.
- Undo and redo work while the context menu is open.

### Changed
- The colour wheel's controls are a full-width bar along the top of the window, like the view bar: what is
  coloured (a drop-down), the hex field, the colours the document uses and, for a fill, Solid, Linear and Radial
  with the stops set in the bar itself. Outlines, shadows and labels show no gradient controls. **Shift** goes on
  to the next thing to colour and **Alt** no longer does anything in the wheel.
- The status bar's View menu is gone. Its settings are a bar along the top of the window that shows while the
  context menu is open: Zoom, Snap to (Grid, Objects, Guides), Show (Rulers, Guide lines, Clear guides),
  Window (Hide bars, Full screen) and Toolbar (the side the dock sits on). Entries that cannot act are dimmed.
- The context menu is drawn in the colours of its cards, with the names set along the ring in a monospaced
  font, rounded corners, and a light blue line along the middle of the open quadrant.
- A finger on an object picks it when it lifts or moves a little, no longer the moment it lands, so a pinch that
  starts on an object does not select it.

### Fixed
- Shadows are fast to draw, and no longer cost more the farther they fall from the shape. Moving a shape, or its
  shadow with the handle, no longer leaves bits of shadow behind or cuts it off at a tile edge.
- A pinch whose second finger lands late no longer selects the shape under the first.
- Letters of text along a path no longer pile up round an inside corner; they are spaced along the baseline.
- The offset handle of text along a shape can be dragged right across it.
- Align centre on text along a rectangle starts it at the middle of the flat top, not the corner.
- On Wayland the window no longer stalls for a few seconds at start: the splash window took the main window's
  frame callbacks, so the app starts without the splash there.

## 0.2.0 (2026-12-23)

### Changed
- **Breaking:** the `.oxm` format is now version 1. Documents saved by 0.1.0 do not open, and there is no
  converter.
- The menu bar, options bar and side panel are replaced by ring menus: a context menu on right-click or the
  Menu key (Document, Object, Page, Layers) and a colour wheel on middle click or `Q`.
- The status bar has a View menu. The tab bar shows only with more than one document. `Tab` hides the status
  bar too.
- Text that names no font is set in the built-in Roboto, so lines in existing drawings may break differently.

### Added
- Fonts built into the app: Roboto, Liberation Sans, Liberation Mono, Tinos and Carlito. They head the font
  list.
- PowerPoint: import a `.pptx` template's slide designs, and export the document as an editable PPTX.
- Agent access to the open document with `oximaroon ctl`.
- Lock objects as a non-editable group.
- A splash screen at launch, and a request for a dark title bar on X11 (GNOME 46 does not honour it).

### Fixed
- PDF import tells fonts apart, keeps spaces in code and keeps line widths.
- SVG and PPTX export name the default font for text that has none.
- A hang while refitting curves.
- Damaged documents with cycles or repeated objects are refused.

## 0.1.0

The first public release. See [its notes](docs/release-notes/0.1.0.md).
