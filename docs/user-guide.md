# Oximaroon user guide

Oximaroon is a fast 2D vector editor: shapes, Bézier paths and text, with fills, strokes,
transparency, groups and layers. It imports SVG, PDF and PowerPoint templates, exports SVG, PNG, PDF and PPTX,
and saves its own documents as readable JSON (`.oxm`). Everything is drawn on the CPU, so it needs no graphics card.

This is the guide for using it. What it cannot do yet is in [known-limitations.md](known-limitations.md);
working on a document with an AI agent or a script is in [agent-api.md](agent-api.md).
Details can still change before 1.0.

## Contents

1. [Getting started](#1-getting-started)
2. [The window](#2-the-window)
3. [Drawing shapes](#3-drawing-shapes)
4. [Selecting, moving, scaling and rotating](#4-selecting-moving-scaling-and-rotating)
5. [Colour, stroke and transparency](#5-colour-stroke-and-transparency)
6. [Paths, the pen and nodes](#6-paths-the-pen-and-nodes)
7. [Text](#7-text)
8. [Organising: groups, layers, order and alignment](#8-organising-groups-layers-order-and-alignment)
9. [The page, units and snapping](#9-the-page-units-and-snapping)
10. [Importing and exporting](#10-importing-and-exporting) (with [PowerPoint](#powerpoint))
11. [Copy and paste](#11-copy-and-paste)
12. [Saving, autosave and recovery](#12-saving-autosave-and-recovery)
13. [Preferences and shortcuts](#13-preferences-and-shortcuts)
14. [Troubleshooting](#14-troubleshooting)
15. [Shortcut reference](#15-shortcut-reference)

## 1. Getting started

**Install.** On Debian 13 or Ubuntu 25.04 or later, download the `.deb` from the
[releases page](https://github.com/DzmitryGB/oximaroon/releases) and install it with
`sudo apt install ./oximaroon_*.deb`; apt pulls in Qt 6. To build the package yourself, run
`packaging/deb/build.sh` (it writes `target/deb/`). To run from a source checkout instead: `cargo run --release -p oxi-app` (see
`crates/oxi-app/README.md` for the build requirements).

**Start.** Choose Oximaroon in your applications menu, or run `oximaroon`. Run `oximaroon
drawing.oxm` to open a document directly; the file manager does this when you double-click an `.oxm`
file.

A new document is an empty A4 page. Draw something with the rectangle tool (**R**), save with
**Ctrl+S**, and you have a file.

Several documents can be open at once, each in its own tab (see [Tabs](#tabs)).

## 2. The window

The drawing has the whole window. There is no menu bar or side panel; the menus open over the drawing.

- **Canvas:** the page is white on a dark pasteboard. Shapes can sit anywhere, on the page or off it.
- **Tool dock**, floating on the left: Select, Rectangle, Ellipse, Line, Shapes, Pen, Node, Text, Gradient,
  Hand and Zoom. Hover a tool to see its key. The context menu's view bar (below) or Preferences puts it on
  any side.
- **Status bar**, at the bottom right: with something selected, its width and height (without strokes, in the
  page's unit) with the proportion lock (a chain; see Scale below) between them; then the colours used most in
  the document (click for fill, Shift+click for stroke), the page button, the zoom (click it for presets),
  **Fit** and the snapping switches **Grid**, **Objects** and **Guides**, which light up when on.
- **Tabs** run along the top once more than one document is open.

Press **Tab** to hide the dock, the status bar, the tabs and the rulers; press it again to bring them back.
**F11** toggles full screen.

### The context menu

**Right-click** the canvas, or press the keyboard's **Menu** key. Four quadrants appear around the middle of
the drawing, with **Undo**, **Colours** and **Redo** in the centre. Click a quadrant, or turn the scroll wheel
or press **Tab** (**Shift+Tab** goes back), to open its card. Off the ring and the cards the view can still be
moved: a drag, the scroll wheel (**Ctrl** zooms) and **Ctrl+=** / **Ctrl+-** work as under the colour wheel kept
open; a plain click there closes the menu.

| Quadrant | What its card holds |
|---|---|
| **Document** (top left) | New, Open, Save, Save as, Close; previous and next tab; import SVG, PDF, PPTX template, image; export PNG, PDF, SVG, PPTX; Document setup, Preferences, Quit |
| **Object** (top right) | The settings of the selection or tool (size, stroke, rotation, transparency, corner radius, text, nodes); Edit; Order; Group and lock; Align and distribute; Combine and path |
| **Layers** (bottom right) | The layers, to select, rename, show or hide, add, reorder and delete |
| **Page** (bottom left) | Previous, next, add, duplicate, move and delete a page; its template design |

The **Object** card is open from the start when something is selected, while you type text, and with a shape,
Pen, Node or Text tool. It shows only what applies; buttons that cannot act are dimmed, and hovering a button
names it. Object and page commands leave the menu up, so you can repeat them; file commands and anything that
opens a dialog close it. Close it with a right-click, **Esc** or a click outside. With the **Node** tool, a
right-click on a node or its path gives that node's own short menu instead.

**The view bar.** While the menu is open, a bar runs along the top of the window with the view settings, in
groups: **Zoom** (In, Out, Fit, Page, All pages, 100%, Selection), **Snap to** (Grid, Objects, Guides), **Show**
(Rulers, Guide lines, Clear guides), **Window** (Hide bars, Full screen) and **Toolbar** (the side the tool dock
sits on). Switches that are on are lit and ones that cannot act are dimmed. The groups flow onto a second row
in a narrow window, and a dock set to the top moves down out of the way while the menu is open. Clicking in the
bar keeps the menu up.

### Moving around the canvas

The mouse wheel, or two fingers on a touchpad, scrolls up and down; hold **Shift** (or scroll sideways) to
scroll left and right; hold **Ctrl** and scroll to zoom about the pointer. Drag with the middle button, or with
the Hand tool (**H**, or hold **Space**), to pan. The view cannot go far past what there is to see: about 120
pixels beyond the pages and the drawing, and a page that fits the window stays centred. **Ctrl+0** fits
everything, **Ctrl+Shift+0** the page, **Ctrl+1** goes to 100%, **Ctrl+2** zooms to the selection. The Zoom
tool (**Z**): click to zoom in, **Alt**+click to zoom out, drag a box to zoom to it. On a touchscreen, pinch to
zoom and drag with two fingers to pan. A finger on an object picks it when it lifts or moves a little, not the
moment it lands, so a pinch that starts on an object does not select it. A second finger that lands a moment
late does not make the first one pick either.

## 3. Drawing shapes

Pick a tool and drag on the canvas. The new shape is selected and goes on the active layer.

- **Rectangle (R)** and **Ellipse (E)**: hold **Shift** for a square or circle, **Alt** to draw from the
  centre.
- **Line (L)**: hold **Shift** to snap to 45 degree steps.
- **Shapes**: the button after Line, with a small corner mark, opens a list of ready-made shapes:
  triangle, right triangle, diamond, pentagon, hexagon, octagon, 4-, 5- and 6-point stars, heart,
  arrow and cross. Pick one and drag, as with a rectangle: the shape fills the box you drag. The
  button then shows the shape you picked last, and a click on it opens the list again. **Shift** keeps
  the shape regular (a hexagon with equal sides, say, which is wider than it is tall), and **Alt**
  draws from the centre. The result is an ordinary path with the usual fill and outline, so the Node
  tool edits it, and you can scale it, colour it, and combine it with other shapes in the Object card's
  **Combine and path**. Clicking away from the list only closes it.
- **Pen (P)**: see [Paths](#6-paths-the-pen-and-nodes).
- **Text (T)**: see [Text](#7-text).
- **Gradient (F)**: drag on a shape to make a gradient, then drag its handles; see [Colour, stroke and transparency](#5-colour-stroke-and-transparency).

Rectangles have a **Corner radius** box in the Object card, and a round handle on the top edge of the
selected rectangle that you can drag to set the radius. The box rounds every selected rectangle; the
handle appears when exactly one is selected.
Changing a rectangle's proportions keeps its corner radius and border width, and does not stretch
them.

The fill, stroke, line type and radius you chose most recently are what the next shape gets, with or
without a selection.

## 4. Selecting, moving, scaling and rotating

- **Click** an object to select it; click empty space to clear. **Shift+click** adds or removes
  one. **Ctrl+A** selects all.
- **Drag a box** on empty space to select every object inside it. Hold **Alt** to select anything the
  box touches (the box turns green); hold **Shift** to add to the current selection.
- **Drag** a selected object to move it. **Arrow keys** nudge by 1 unit, **Shift+arrows** by 10.
- **Scale** by dragging a corner or edge handle. **Shift** scales about the centre. Whether proportions
  are kept follows the link between the width and height boxes in the Object card (linked keeps them); hold **Alt**
  to do the opposite for one drag. The chain in the status bar shows the state: closed when proportions are
  kept, open when not. It follows **Alt** while you hold it, and a click on it flips the link.
- **Rotate** by dragging the circle above the box. **Shift** snaps to 15 degree steps.
- The **Size (W × H)** and **Rotation** boxes in the Object card set the exact size and angle. Type a number
  and press Enter, or turn the scroll wheel over the box. The chain between the sizes keeps the proportions when
  it is joined.

The scale and rotate handles also work while a shape tool is active, so you can fix a shape right
after drawing it. Holding **Ctrl** while dragging switches snapping off for that drag. Everything is
undoable: **Ctrl+Z** and **Ctrl+Shift+Z** (or **Ctrl+Y**).

## 5. Colour, stroke and transparency

**The colour wheel** holds everything about colour. Open it with a **middle click** (on many touchpads a
three-finger tap), with **Q**, or with **Colours** in the middle of the context menu.

- **Hues** are on the ring. Pointing at one previews it on the selection. Click it to fan out ten shades, and
  click a shade to keep it.
- **White**, **black** and the checkered segment (**none**: no fill, or no stroke) need one click.
- **In the bar along the top:** a drop-down for what is coloured, **Fill**, **Stroke**, **Shadow** (for a shape that has one) or **Label** (the text of the selected shape's label; tap **Shift** to go on to the next, which leaves out what cannot be coloured), a hex field (6 or 8 digits, then **Enter**),
  and the colours your document already uses.
- **Scroll wheel:** turn it to move round the hues, click the wheel to open one, turn and click again to keep a
  shade.
- **Right-click** or **Back** closes the shades, then the wheel. **Esc** cancels.
- **Keep open** (the button at the left of the bar along the top) keeps the wheel up after you pick a colour,
  so you can colour one thing after another. A click on a shade keeps it and the wheel stays; a click off the
  rings selects what is under it (empty canvas selects nothing; **Shift** adds, **Ctrl** takes a shape inside a
  group); a drag moves the view, as the Hand tool does, and so do the scroll wheel (**Ctrl** zooms) and **Ctrl+=** /
  **Ctrl+-** when the pointer is off the rings (over them the wheel still turns through the colours). Only
  **Esc** closes it, and it leaves what you kept. The choice is remembered. While the wheel is up the selection's
  frame stands a little off the shape (and its handles are hidden), so the shape's outline can be seen.

With nothing selected, a choice sets what the next shape gets.

**Gradient fills.** With objects selected and **Fill** as what is coloured, choose **Linear** or **Radial** in the
bar along the top (outlines, shadows and labels take one colour). The bar shows the
colour stops: click it to add one, drag a marker to move it, click a marker and then a colour on the wheel to
change it. **Remove stop** deletes the selected one (two stay), **Reverse** swaps the ends, and a linear
gradient has an **Angle** slider (0 runs left to right, 90 top to bottom). **Done** or a right-click keeps the
result; **Esc** undoes everything since the wheel opened. **Solid** goes back to one colour, and so do white,
black and none chosen under Solid. A linear gradient runs corner to corner of the object and follows it when
resized; a radial one follows its shape.

**The Gradient tool (F)** edits a gradient on the canvas. Drag on a shape to give it a linear gradient from
where you pressed to where you let go (hold **Alt** for a radial one; **Shift** snaps to 45 degree steps). Drag
an end handle to turn or stretch it, the centre to move it, a stop along the line to move it, and click the
line to add a stop. Every drag is one undo step, and **Esc** during a drag puts it back.

**Stroke width and line type** are on the **Stroke** line of the Object card: a width in pixels, and solid,
dashed, long dashes, dotted or dash and dot. Dash lengths follow the line width.

**Transparency**, in the same card: **None**, **Flat** (one value), **Linear** (Start, End and Angle) or
**Radial** (Centre and Edge). 0 is solid and 100 invisible. **⇄** swaps the two values.

**Shadow**, in the same card: click **None** to give the selected shapes a soft shadow, and **On** to take
it away. **X** and **Y** say how far it lies to the right and below (negative values put it left and above),
**Blur** how soft its edge is (0 is sharp) and **Dark** how dark it is, in percent. The shadow has the shape
of what it is behind, strokes and transparency included, and keeps its direction on the page when you turn
the shape. It is exported to SVG, PNG and PDF (in the PDF as a picture under the shape, which itself stays
vector) and to PowerPoint as a native shadow on shapes. The shadow's colour is set with the colour wheel's
**Shadow** target, which colours a shadow that is there and never makes one.

**The Shadow tool (Shift+W)** moves a shadow on the canvas. Choosing it with a shape selected gives the shape a
small shadow if it has none; with nothing selected, click a shape to pick it. A white handle sits beyond the
shape: drag it and the shadow goes the same way, half as far (a handle 2 cm out puts the shadow 1 cm out). Under
the shape a small strip has two lines: **Blur** (0 to 30, with 1 to 12 taking most of the line) and **Dark**
(0 to 100%). Drag the round handle on a line, or click the line to jump there. Each drag is one undo step.
Dragging a shape moves the shadow that falls on other parts of the page with it.

## 6. Paths, the pen and nodes

**Pen (P).** Click to add a corner point; click and drag to pull out Bézier handles. Click the first
point (it turns green) to close the path. **Enter** or switching tool finishes an open path,
**Backspace** removes the last point, **Esc** discards the path. Closed paths get a fill and an
outline, open ones a stroke.

**Curves.** With the Pen tool active, the **Curves** button in the Object card switches on curve mode:
a plain click then makes a smooth point, and the path flows through your points in curves instead of
bending at them in straight lines (the ends of an open path head straight for their one neighbour).
The handles are worked out from the neighbouring points and follow them as you add or remove points,
and the preview line to the pointer curves the way the next click will. Click and drag still pulls out
handles by hand, and a point you pulled keeps them. **Alt-click** flips the mode for one point: a smooth point while Curves is off, a sharp corner while it
is on, so you can mix both without going back to the button. Closing the path makes it smooth all the way
round. The result is an ordinary path, so the Node tool edits it as usual. The button stays on until
you switch it off; it is not kept between sessions.

**Node tool (A).** Click a path to edit its points. Drag a point (its handles come along) or a
handle. On a smooth point the opposite handle turns to stay in line; hold **Alt** to move one handle
on its own. **Double-click** the path's line to add a point there, or **Alt+click**. **C** switches
the selected point between smooth and corner; **Delete** removes it. **Break** (**Ctrl+Shift+K**, or the
button in the Object card) cuts a path at the selected point: an open path becomes two, a closed one
opens. Rectangles and ellipses must be converted before their points can be edited.

**Path operations** (Object card, **Combine and path**), with two or more shapes selected: **Union**, **Subtract** (the
bottom shape minus the others), **Intersect** and **Exclude**. The result is one path with the bottom
shape's style. **Convert to Path** (**Ctrl+Shift+C**) turns rectangles, ellipses and text into
ordinary paths. **Join Paths** (**Ctrl+J**) chains open paths end to end, or closes a single open path.
**Reverse Direction** flips a path's direction.

When an operation cannot do anything, a short message appears at the bottom of the canvas for a few
seconds; click it to dismiss.

## 7. Text

Choose the Text tool (**T**). **Click** to start text on one line, or **drag** a box for text that wraps at
the box's width. Nothing is created until you type the first character, so clicking and walking away
changes nothing. Press **Esc** to finish.

While editing: arrow keys move the caret (**Ctrl** by word), **Home/End** go to the line's ends, **Shift**
extends the selection, **Ctrl+A/C/X/V** work as usual, **Enter** starts a new line. With the mouse,
double-click selects a word and a quick third click selects all of the text. To edit existing text,
double-click it with the Select tool.

Roboto (the default), Liberation Sans and Mono, Tinos and Carlito come with the app, so text looks the same on
every machine. They head the font list; your installed fonts follow.

The Object card has **Font** (size and family), **B**old, **I**talic, **U**nderline, **S**trikethrough,
**x²** superscript, **x₂** subscript, alignment (left, centre, right, justified), and **Text spacing**: line
height (↑) and letter spacing (→, as a percentage of the font size). One-line text keeps its anchor while you
edit: centred text grows both ways, right-aligned text grows to the left.

**Formatting inside a text.** While editing, select some characters and use the family, size, B, I, U, S,
x², x₂ and letter spacing controls of the Object card to change just those. Ctrl+B, Ctrl+I and Ctrl+U switch bold, italic and
underline for the selection, and Ctrl+. and Ctrl+, switch superscript and subscript (smaller letters
raised or lowered; the two cannot both be on).

**Colour inside a text.** While editing, open the colour wheel (middle click, the Menu key then **Colours**;
**Q** types a letter here) and pick a colour: it colours the selected letters, or at a caret the letters you type
next. The colour is applied when you click it, without a preview. When all of the text is selected it becomes
the text's fill instead. Letters without a colour of their own use the fill. Typed text takes the formatting of
the character before it. Alignment and line height apply to the whole text, and so does the stroke.

**Text on a shape.** Double-click a rectangle, an ellipse or a picture with the Select tool, or press **Enter**
with one shape selected (this also works for a path), and type: the text becomes the shape's label, centred in
it and wrapping at its width (inside an ellipse, the largest rectangle that fits). Its colour is chosen to read on
the shape's fill. The label belongs to the shape: it moves, turns, resizes, hides, copies and undoes with it, and
clicking it selects the shape. Its letters grow and shrink with the shape (by the smaller of the width and height
changes, so they never outgrow it; resizing both ways keeps the line breaks). Double-click the label (or press Enter again) to edit it. When you delete the
shape the text stays where it was as ordinary text, and Undo ties it back. A shape has one label.

**Text along an outline (Shift+T).** The Text on path tool puts text on a line. With a rectangle, ellipse,
picture or path selected, picking the tool puts its label along the shape's outline and you type: the letters are
placed on it one by one, turned the way the outline runs there, so a circle, any other shape or a path can carry
text round it. A label that was inside the shape moves to the outline. With nothing selected, the tool first draws
the line, as the Pen does (click for corners, drag for curves; Enter or a click on the first point finishes it),
and the text then follows it. That line draws nothing of its own, so only the text shows; the Node tool edits it
like any path. Click a shape while the tool is active to put text on that one.

While the tool is active, the line shows as a dashed guide with two handles. The round one is where the text
starts: drag it along the line (centred text is centred on it, right-aligned text ends there). The square one,
at the right-hand end of the text, sets how far off the line the text sits: drag it away from the line to lift
the text (outside a clockwise shape), or right across the shape to put the text on the other side or deep inside. **Flip** runs the text the other way
round the line and **Inside** puts the label back in the shape. Each drag and each flip is one undo step.
The letters are spaced along the baseline, so they keep apart round an inside corner (where the line cuts
across) and spread round an outside one; each letter itself stays straight. Clicking the text edits it; the
caret, selection and clicks follow the curve.

With the tool active, the context menu's **Align left, centre and right** put the text against the shape: its left
edge level with the shape's left edge, its middle at the middle of the shape's top, its right edge level with the
shape's right edge. On a line with nothing drawn, Align goes by the page and the other selected objects instead,
and the text counts as the object. If the shape is deleted, the text
keeps its curve, and letters past the end of an open line are left out.

Empty text objects are removed rather than left behind. **Convert to Path** turns text into outlines
(the letters become shapes and can no longer be edited as text); text with letters of several colours
becomes a group with one path for each colour.

## 8. Organising: groups, layers, order and alignment

- **Group** (**Ctrl+G**) and **Ungroup** (**Ctrl+Shift+G**). A plain click on a group's member selects
  the group; a set of objects has one group, so grouping the same objects twice does not nest.
  Ungroup frees the members of the selected groups one level down and, if a group had a clipping
  outline, releases the clip with it, so parts that were hidden by the clip show in full (undo
  restores both). ****Ungroup all**** frees the shapes inside nested groups in one step;
  it has no key by default.
- **Working inside a group.** **Ctrl+click** selects the shape under the pointer even when it sits in
  groups, and Ctrl+Shift+click adds it. **Double-click** a group to go inside it: clicks and the
  rubber band then pick its members, Select All takes all of them, and double-clicking a member that is
  itself a group goes one level deeper. Everything outside the group is drawn faint while you are
  inside, and an **Inside a group: leave** button appears in the Object card. Choosing a tool that
  draws new objects (Rectangle, Ellipse, Line, Pen or a shape) leaves the group first. **Esc**, that button, or a double-click on empty canvas steps back out one level. Clicking an
  object outside the group also leaves it. Double-clicking text edits it, and double-clicking a path
  that is not in a group opens the Node tool, as before.
- **Layers** (context menu, **Layers**): the topmost is listed first. Click one to make it the layer new
  shapes go on, double-click to rename, use the circle to hide or show it, and the buttons to add, reorder or
  delete layers.
- **Lock** (Object card): makes the selection a non-editable group that cannot be picked. **Unlock all** frees
  everything locked on the page.
- **Stacking order** (Object card, **Order**): **Ctrl+F** brings to the front, **Ctrl+B** sends to the back,
  **Ctrl+Shift+F** and **Ctrl+Shift+B** move one step forward or backward. Objects move only among
  their siblings, so a shape inside a group stays in the group.
- **Align and distribute** (Object card). Align puts left edges, centres, right edges, tops, middles or bottoms on one line. Distribute
  (three or more objects) spaces them by equal distances between centres, or by equal space between
  the objects. The **To page** button, lit when on, aligns to the page instead of the selection. These commands have no key
  by default; bind them in Preferences.

## 9. The page, units and snapping

**Document setup** (context menu, **Document**) sets the page: a preset (A5, A4, A3, A2, Letter, Legal, Tabloid), portrait
or landscape, or a custom size, and a unit (px, mm, in, pt). The default is A4 in millimetres. The page
is saved in the document. The page never clips: shapes can sit off it.

**Several pages.** A document can have more than one page. They are all the same size (set in
**Document setup**) and sit one below another on the pasteboard with a gap between them. Objects belong to no
page; the ones whose middle is on a page travel with it. The context menu's **Page** card and the **Page 2 / 5** button
in the status bar offer: Previous and Next Page (they show the page), **Add Page** (a new
empty page after the current one), **Duplicate Page** (a copy with its objects, after the current one),
**Delete Page** (removes the page and the objects on it; the last page cannot be deleted) and **Move Page
Up/Down** (the page takes its objects along). Each is one undo step. Objects that are off the pages, or
in the gap between two, stay where they are. The current page is the one the selection is on, or the one you
went to; **Align to Page**, the rulers' zero, **Fit Page** and the PNG export's "Page" refer to it, and
the view bar's **All pages** shows them all. None of the page commands has a key by default; bind them in
Preferences.

The width and height boxes use the document's unit. The stroke width and corner radius boxes are in pixels
(96 per inch) whatever the page's unit is, so a typical value is a whole number.

**Snapping.** **Grid** (**G**) snaps to a grid whose spacing doubles as you zoom out; **Objects** (**S**)
snaps to the edges and centres of other objects, with pink guide lines showing what a drag locked
onto; **Guides** snaps to the guide lines described below. The three switches are in the status bar and in the
context menu's view bar.
Hold **Ctrl** to bypass snapping for a drag.

**Rulers and guides.** **Rulers** (**Ctrl+R**, or in the view bar's Show group) shows a ruler along the top and left edges of the
canvas, in the page's unit (millimetres on the default page) with zero at the page's top-left corner. A
red mark on each ruler follows the pointer. To make a guide, press on a ruler and drag out onto the page:
dragging from the top ruler makes a horizontal line, from the left ruler a vertical one, and it follows
the pointer until you let go. With the Select tool you can pick up any guide again (the pointer turns into
a double arrow over it) and move it; drop it back on a ruler, or drag it off the canvas, to delete it.
Guides snap to the grid and to other objects while you drag them (hold **Ctrl** to bypass), and objects
snap to guides, with the **Guides** switch in the status bar (also in the view bar's Snap to group) turning
that on and off. **Guide lines** in the view bar's Show group hides or shows them and **Clear guides** deletes
them all.
Guides belong to the document: they are saved with it and each change is an undo step, but they are never
drawn into an export. The rulers' on or off is remembered between sessions. **Tab** hides the rulers
with the other toolbars; the guides stay.

## 10. Importing and exporting

**Place Image** (**Ctrl+Shift+M**, or **Document ▸ Import ▸ Image**) puts a PNG or JPEG picture in the middle of the view at its
own size (one pixel is one unit); a picture bigger than 90% of the page is shrunk to fit. Several files can be
chosen at once. You can also drag picture files from the file manager onto the window (the picture lands where
you drop it; SVG, PDF and `.oxm` files dropped there open as with their own commands) and paste a picture
copied from another program with **Ctrl+V**. The picture is one selected object on the active layer, one
undo step, and moves, scales, rotates, aligns and takes transparency like anything else. JPEGs taken
with a camera are turned upright using their EXIF orientation. GIF and WebP files are refused with a message.

**Import SVG** (**Ctrl+I**) adds a drawing as one group on the active layer, centred in the view, in one
undo step. Anything that could not be reproduced exactly is listed in a dialog afterwards. **Import PDF**
(**Ctrl+Shift+I**) makes each PDF page a page of the document; a picker (also for a one-page PDF) asks which
pages to take and whether to keep the text as text. An empty document takes the PDF's page size (the largest, if the pages differ) and gets exactly the
imported pages; a document that already has something in it keeps its page size and gets them after its last
page. The view goes to the first imported page and nothing is selected; one undo step takes the pages away
again. Text in the PDF arrives as editable text where the PDF says which characters it is: it is set
in the default font, at the original position, and at the size that makes the default font as wide as the
PDF's font was (so a line is about as long as it was, and the words stay about where they were). The
letter shapes, and the bold and italic, differ from the PDF. Lines that sit like a paragraph (the same font, size and
colour, one left edge, right edge or centre, an even line spacing, and each line full) are joined into one
text that wraps, in the box the lines made, with the alignment they had (left, right, centre or justified);
a list, an address or a line the author cut short stays one text per line. Because the default font has
other widths, a paragraph can break its lines in other places than the original. Untick **Keep text as text**
in the page picker for an exact copy made of outlines. Text the PDF gives no characters for (and text that is skewed or
mirrored) stays as outlines, and so does all text in a PDF that was printed with its text already turned
into shapes, which only OCR could read back. Each page is a group clipped to the page, so a click selects the
whole page: **Ctrl+click** a shape to take just that one, double-click to go inside the page, or
Ungroup All Levels to turn the page into loose shapes. The supported subsets are listed in
`crates/oxi-interop/README.md`.

**Export as PNG** (**Ctrl+Shift+P**): choose the area (the page, all objects or the selection), the
resolution (96 to 4800 dpi) and whether the background is transparent. **Export as PDF**
(**Ctrl+Shift+D**) writes one PDF page of true vectors for each page of the document, at its size (A4 comes
out as 595 × 842 pt; objects off the pages are cropped).
**Export as SVG** (**Ctrl+Shift+E**) first asks what to export: **All pages** (the pages one below another
at their true size), **Page N** (the current page at its size) or **Selection** (just the selected objects,
as big as they are, listed only when something is selected). A page export holds the objects that touch the
page and leaves the rest out; what sticks out past the page edge is cropped by the viewer, as on the canvas.
The file is clean SVG 1.1 with layers, groups and gradients, and text
as live text (a viewer without the font substitutes another one; convert text to paths first when the
file must look identical everywhere). Hidden layers, groups and objects are left out of the exports.

### PowerPoint

**Import a template:** **Document ▸ Import ▸ PPTX template**, pick a `.pptx`, then one of its designs from the
previews. The design opens as a new document at the slide's size, in a tab of its own (an untouched empty
document is reused). The template's
own shapes and fixed text form one locked group, and title and body boxes are text placeholders: an empty one
shows its prompt in grey. New pages take the previous page's design, and **Page ▸ Design…** changes the current
page's, carrying typed placeholder text over. The template is saved inside the `.oxm` file.

**Export:** **Document ▸ Export ▸ PPTX** writes one slide per page, with shapes, pictures and text that you can
edit in PowerPoint. With a template, its masters and layouts are written too and each slide is linked to the
design it came from. The reader takes designs only, not the slides already in a `.pptx`. What is approximated
is in [known-limitations.md](known-limitations.md).

## 11. Copy and paste

**Ctrl+C** puts four formats on the system clipboard at once: Oximaroon's own objects, SVG (also as
text), and a transparent PNG, so other programs take whichever suits them. **Ctrl+V** pastes
Oximaroon's objects if they are there, otherwise SVG, including SVG text copied from a browser or a code
editor. Each paste lands on the active layer, slightly down and right of the last, selected.
**Ctrl+Shift+V** pastes exactly in place, and **Ctrl+D** duplicates without touching the clipboard.

## 12. Saving, autosave and recovery

### Tabs

With more than one document open, each has a tab along the very top of the window, showing its file name or
"Untitled". Every tab
keeps its own contents, undo history, selection, current page and view (zoom and position), so
switching back finds everything as you left it.

- **Ctrl+T**, **Ctrl+N** or the **+** button of the tab bar opens an empty document in a new tab. **Ctrl+O**, **Document ▸ Open**,
  dropping an `.oxm` file on the window and restoring a recovered document do the same. An empty,
  untouched, unnamed document is replaced instead, so starting the program and opening a file leaves
  one tab. Opening a file that is already open just shows its tab.
- **Click** a tab to show it; **Ctrl+Tab** and **Ctrl+Shift+Tab** (or **Ctrl+PgDown** and
  **Ctrl+PgUp**) go to the next and previous one.
- **Ctrl+W**, the **×** on a tab or a middle click closes it. A document with unsaved changes is shown
  first and you are asked to save, discard or cancel. A dot in place of the **×** marks a tab with unsaved
  changes. Closing the last tab leaves an empty document.
- **Quit** or closing the window asks nothing: every open document is kept for the next start, and
  starting the program brings the tabs back in the same order with the same tab shown. A document
  with unsaved changes comes back with those changes, still marked unsaved (kept as a snapshot, your
  file is not touched); a document you had saved comes back from its file. An empty, untouched
  document is not kept, and a file that has since been deleted is skipped. The undo history and the
  view (zoom and position) are not kept; each tab opens showing the whole drawing. If snapshots are
  switched off in Preferences, or cannot be written, quitting asks about each unsaved document in
  turn, showing it as it asks; Cancel at any point keeps the program open.
- Hiding the interface with **Tab** hides the tab bar too; the keys above still work.

**Ctrl+S** saves, **Ctrl+Shift+S** saves as. The title shows `*` while there are unsaved changes.
Saving writes a new file beside the old one and renames it, so a failure never leaves a half-written
document.

While a document has unsaved changes, a snapshot is written every few seconds, after a pause in
editing, to `~/.local/state/oximaroon/recovery/`, one snapshot for each open document. A save or closing
a tab removes that document's snapshot; a normal exit keeps them (see Tabs) and the next start restores
them without asking. A document in a tab you are not looking at is
snapshotted when you leave it. If Oximaroon is killed or the machine loses power, the next start
offers **Recover unsaved work** (a normal exit needs no such dialog), with **Restore** and **Discard**
for each snapshot. Restoring opens
the document in a tab, marked as unsaved. The list stays until each snapshot has been restored or
discarded, so a session with several documents comes back as several tabs.

Snapshots can be switched off, or their interval changed (3 to 300 seconds), in Preferences.

## 13. Preferences and shortcuts

**Document ▸ Preferences** (**Ctrl+,**) has two tabs; changes apply at once.

- **General:** the tool dock's side, and whether recovery snapshots are kept (and with them the open documents when you quit) and how often.
- **Shortcuts:** every command with its key, grouped, with a search box. Click a key, then press the
  new combination (**Esc** cancels). If the key is already in use, it moves to the command you chose
  and the dialog says where it came from. **×** removes a key, **Reset** restores one default,
  **Reset all** restores every default. Only your changes are stored, so new defaults reach you in later
  versions.

Settings live in `~/.config/Oximaroon/`. A few keys cannot be changed: **Esc**, the arrow keys,
**Backspace**, **Return**, **Ctrl+Y**, **Ctrl+=**, and **Ctrl+PgDown** and **Ctrl+PgUp** (the second pair
of keys for the next and previous tab).

## 14. Troubleshooting

- **The window is blank or frozen on Wayland.** Qt's Wayland plugin hangs on some setups. Oximaroon
  therefore starts on X11 (through XWayland, which a Wayland session normally provides) unless you
  choose a platform yourself.
- **Running natively on Wayland, or on a system without XWayland.** Set `QT_QPA_PLATFORM=wayland`
  before starting it, for example `QT_QPA_PLATFORM=wayland oximaroon`, or for the Flatpak
  `flatpak run --socket=wayland --env=QT_QPA_PLATFORM=wayland io.github.DzmitryGB.oximaroon`. This
  path has not been tested yet. Expect rough edges: on GNOME the window may get a Qt-drawn title bar
  (the Unite extension's merged title bar needs X11), and fractional display scaling, scrolling and
  fullscreen may behave differently. If the window is blank or frozen, go back to the default.
- **Alt+drag moves the window instead of drawing from the centre or selecting by touch.** Some window
  managers claim Alt+drag. Change the manager's setting, or use a different modifier combination.
- **Text shows the wrong font.** The default fonts are built in. A document that names a font you do not have
  is drawn with a substitute (Calibri, Arial, Times New Roman and Courier New have built-in stand-ins with the
  same widths).
- **The title bar is light.** It belongs to the desktop: on GNOME it follows Settings ▸ Appearance.
- **Something I drew has gone after a crash.** Start the app again and look for the **Recover unsaved
  work** dialog. Snapshots are only written after you have paused for about a second.
- **A button or box does nothing.** Most are inactive when nothing is selected, and Align and
  Distribute are unavailable while the Node tool is active.
- **Slow while panning or zooming.** Oximaroon draws on the CPU. On the reference laptop (a 2017 Core
  i5 with 8 threads) pan and zoom hold 60 frames per second with 10,000 shapes. Much larger drawings,
  or many gradients, cost more; hiding the interface with **Tab** does not change the drawing's cost.

## 15. Shortcut reference

These are the defaults. Every one can be changed in Preferences; the ones marked "none" have no key
until you give them one. Holding Space is also the Hand tool, and the fixed keys from section 13 are not listed.

**File**

| Command | Key |
|---|---|
| Context menu | `Menu` key, or right-click |
| Colour wheel | `Q`, or middle click |
| New | `Ctrl+N` |
| Open… | `Ctrl+O` |
| Save | `Ctrl+S` |
| Save As… | `Ctrl+Shift+S` |
| New Tab | `Ctrl+T` |
| Close (the tab) | `Ctrl+W` |
| Next Tab | `Ctrl+Tab` |
| Previous Tab | `Ctrl+Shift+Tab` |
| Import SVG… | `Ctrl+I` |
| Import PDF… | `Ctrl+Shift+I` |
| Place Image… | `Ctrl+Shift+M` |
| Export as PNG… | `Ctrl+Shift+P` |
| Export as PDF… | `Ctrl+Shift+D` |
| Export as SVG… | `Ctrl+Shift+E` |
| Import PPTX Template… | none |
| Export as PPTX… | none |
| Quit | `Ctrl+Q` |

**Edit**

| Command | Key |
|---|---|
| Undo | `Ctrl+Z` |
| Redo | `Ctrl+Shift+Z` |
| Cut | `Ctrl+X` |
| Copy | `Ctrl+C` |
| Paste | `Ctrl+V` |
| Paste in Place | `Ctrl+Shift+V` |
| Duplicate | `Ctrl+D` |
| Delete | `Del` |
| Select All | `Ctrl+A` |
| Select None | none (bind one in Preferences) |
| Preferences… | `Ctrl+,` |

**Object**

| Command | Key |
|---|---|
| Group | `Ctrl+G` |
| Ungroup | `Ctrl+Shift+G` |
| Ungroup All Levels | (no key by default) |
| Select the shape inside a group | `Ctrl+click` |
| Enter a group / go back out | double-click / `Esc` |
| Bring to Front | `Ctrl+F` |
| Bring Forward | `Ctrl+Shift+F` |
| Send Backward | `Ctrl+Shift+B` |
| Send to Back | `Ctrl+B` |
| Convert to Path | `Ctrl+Shift+C` |
| Join Paths | `Ctrl+J` |
| Break at Node | `Ctrl+Shift+K` |

**Align**

| Command | Key |
|---|---|
| Align Left | none (bind one in Preferences) |
| Align Centre | none (bind one in Preferences) |
| Align Right | none (bind one in Preferences) |
| Align Top | none (bind one in Preferences) |
| Align Middle | none (bind one in Preferences) |
| Align Bottom | none (bind one in Preferences) |
| Distribute Centres Across | none (bind one in Preferences) |
| Distribute Centres Down | none (bind one in Preferences) |
| Distribute Space Between Across | none (bind one in Preferences) |
| Distribute Space Between Down | none (bind one in Preferences) |

**View**

| Command | Key |
|---|---|
| Zoom In | `Ctrl++` |
| Zoom Out | `Ctrl+-` |
| Fit All | `Ctrl+0` |
| Fit Page | `Ctrl+Shift+0` |
| Actual Size | `Ctrl+1` |
| Zoom to Selection | `Ctrl+2` |
| Hide or Show Toolbars and Panels | `Tab` |
| Fullscreen | `F11` |
| Rulers | `Ctrl+R` |
| Show Guides | none |
| Clear Guides | none |
| Snap to Guides | none |
| Snap to Grid | `G` |
| Snap to Objects | `S` |

**Tools**

| Command | Key |
|---|---|
| Select tool | `V` |
| Rectangle tool | `R` |
| Ellipse tool | `E` |
| Line tool | `L` |
| Pen tool | `P` |
| Node tool | `A` |
| Text tool | `T` |
| Gradient tool | `F` |
| Text on path tool | `Shift+T` |
| Shadow tool | `Shift+W` |
| Hand tool | `H` |
| Zoom tool | `Z` |
| Smooth or corner node (Node tool) | `C` |
