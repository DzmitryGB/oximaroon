# Known limitations

What Oximaroon does not do yet, or does differently from what you might expect. It is before 1.0, so
this list is meant to be honest rather than short. How to use what does
work is in [user-guide.md](user-guide.md).

Entries say what happens and, where there is one, what to do instead.

## Platform

- **Linux on x86-64 only.** There is a .deb for Debian 13 and Ubuntu 25.04 or later (it needs Qt 6.5 or
  newer; Ubuntu 24.04 LTS ships Qt 6.4). A Flatpak builds but is not published or fully tested; there is no AppImage, Windows or macOS build yet. Windows
  and macOS builds are planned for version 1.0.
- **Wayland runs through X11.** The app starts on X11 (XWayland) when there is an X display, so that the
  desktop's own title bar can be used (GNOME extensions that merge it into the top bar work on X11 windows
  only). Set `QT_QPA_PLATFORM=wayland` for native Wayland; a system without XWayland needs it. Native
  Wayland draws and paces frames as well as X11 in the self-test, but the window then has Qt's own title bar and
  has not been tried much beyond that. (The old "hang" came from the splash window: on Wayland the main
  window lost its frame callbacks for one to three seconds while the splash was up, so on Wayland the app now
  starts without the splash.) Some window managers claim Alt+drag for moving windows, which collides with Alt+drag in the
  canvas.
- **CPU rendering only.** A GPU backend was tried and gave no advantage, so there is none. The CPU
  renderer works everywhere and is fast on a modest laptop, but the 4K-display case has not been measured.
- **Dark theme only.** There is no light theme.
- **The title bar is the desktop's.** On GNOME 46 it follows the system appearance, so it stays light on a
  light desktop.

## Menus

- **The ring menus are new.** There is no menu bar. On a small window the cards scroll, and they cover part of
  the drawing while open.
- **The view settings live in the context menu.** Zoom presets in the status bar aside, the rulers, guide lines,
  full screen, hiding the bars and the dock's side are in the view bar that shows while the menu is open (or on
  their keys). The bar covers the top of the drawing while the menu is up, and on a narrow window its groups
  wrap onto a second row.
- **Touch screens and pens** have not been tried with the menus, and they need a right or middle click, the
  Menu key or **Q** to open. Pinching and two-finger panning work on the canvas; a finger picks an object only
  when it lifts or moves, so there is no pick-and-hold.
- **Q types a letter while text is edited**; use a middle click, or the Menu key and then **Colours**.

## Drawing and editing

- **The view is limited** to about 120 pixels beyond the pages and the drawing, so there is no endless
  pasteboard to drift away on; a page that fits the window cannot be scrolled sideways. The wheel
  scrolls and **Ctrl**+wheel zooms (it used to zoom without Ctrl).

- **Gradients are fills only.** The colour wheel and the Gradient tool make and edit linear and radial
  gradients (kind, angle, colour stops, start and end points, centre and axes), but a stroke cannot have
  one. A radial gradient is a circle or an ellipse, not a focal-point gradient. Gradients imported from
  SVG or PDF are kept, drawn and exported as they were; they can be edited with the Gradient tool too.
  The next shape you draw is always a flat colour. The transparency modes (flat, linear, radial) are
  separate: they change opacity, not colour.
- **Pictures are placed, not edited.** PNG and JPEG files can be placed (Document menu, drag and drop, or
  paste), and they can be moved, scaled, rotated, grouped, aligned and given transparency like any object.
  There is no cropping, no colour adjustment and no linking: the picture is stored inside the document as
  PNG, so a JPEG grows when saved. GIF and WebP files are refused, and so are JPEGs in CMYK. A very large
  picture (over 400 million pixels) is refused. There is no colour management: the file's colour profile
  is ignored.
- **Guides are plain lines.** They are straight horizontal or vertical lines pulled out of the rulers;
  there are no angled guides, no typing a guide's exact position, and no guide layers or locking.
  Objects do not snap to the page's edges or centre (put a guide there). The rulers always use the
  page's unit and start at the page's top-left corner, with no movable zero. With the rulers on, zooming
  has a few more slow frames than without (the slowest 1% of frames take about 22 to 30 ms on the
  reference laptop, against about 20 to 22 with them off, in the pacing check's zoom run; panning is
  unaffected); they are off by default. The page has no border or shadow beyond the
  colour change.
- **All pages are the same size.** A document has any number of pages, but one size and orientation for
  all of them (Document setup changes every page), one below another on a shared pasteboard. Objects belong to no
  page: those whose middle is on a page move with it when pages are added, removed or reordered, and the
  rest stay where they are. There are no master pages or page numbers. Importing a PDF whose pages differ in size makes
  every page the size of the largest, with each PDF page at the top-left corner of its own.
- **Few effects.** A shape can have a soft shadow, and that is all: there is no blur of the shape itself,
  no blend modes, masks, patterns, or strokes of varying width. There is no skew handle.
- **Shadows** are one per shape. Their colour is set with the colour wheel's Shadow target (offered only for a shape that has a shadow) or through the agent
  API, and their offset, blur and darkness with the Object card or the Shadow tool. A shadow is drawn behind the whole shape at the shape's own transparency, and in a PDF it is a
  picture of 192 dpi under the shape. A very blurry shadow on a very zoomed view stops growing at 512 px
  beyond the edge of a tile. PowerPoint export carries the shadow of shapes, not of text or pictures.
- **No layer locking.** Layers can be hidden, renamed, reordered and deleted.
- **Rectangles and ellipses must be converted** to paths (Ctrl+Shift+C) before their nodes can be edited.
  The ends of an open path cannot be cut with Break.
- **Align and Distribute are unavailable while the Node tool is active.** Distribute orders objects by
  their centres, so objects that overlap heavily can swap places in the result.
- **Zoom moves in quarter-octave steps**, so 150% does not exist; the nearest steps are 141% and 200%.
- **Pixels for stroke width and corner radius.** The W and H boxes follow the page unit (millimetres by
  default), but the stroke width and corner radius boxes stay in pixels (96 per inch) on purpose: in
  millimetres they would be small fractions such as 0.26 for a one-pixel line.

## Text

- **Formatting inside a text has limits.** Font, size, colour, bold, italic, letter spacing, underline,
  strikethrough, superscript and subscript can differ from word to word. Alignment and line height belong to
  the whole text (a line's height follows its tallest stretch). A letter colour is a flat colour: a gradient
  fill or a transparency applies to the whole text, and the stroke is one for the whole text too.
  Underlines and strikethroughs are plain bars at the font's own position and thickness, drawn in the
  stretch's colour; they do not skip descenders, and a bar's position can differ by about half a pixel from
  how another program draws it. Superscripts and subscripts are drawn at 70% of the size, raised or lowered
  by the font's own amount, and cannot be nested. Other programs that read the exported SVG show the
  stretches as they would any styled text, in whatever fonts they have. There are no lists or
  per-paragraph settings.
- **Labels on shapes.** A shape has one label, centred in the shape (a path: in its bounding box), and groups
  take none. A label's text scales with the shape by the smaller of the width and height ratios, so a stretch one
  way rewraps the lines instead of growing the letters, and the size shown in the Object card is the scaled one.
- **Text along an outline** follows the first subpath of the shape only, keeps its letters whole (they are spaced along the
  baseline, so they keep apart round an inside corner, but a tight curve still leaves gaps on the outside of a
  bend), has no underline or strikethrough, and does not wrap. Align on a line with nothing drawn goes by the page
  and the other objects, not by the line. SVG, PDF and PNG get
  its letters as outlines (SVG loses the colours of single stretches); PowerPoint gets a straight text box and a
  note, so use Convert to Path first to keep the look there.
- **Coloured text and Convert to Path.** Text whose letters have different colours becomes a group with one
  path for each colour (one undo step), where plain text becomes a single path.
- **Fonts are not embedded** in documents. A few are built into the app; a document that names a font you do
  not have is drawn with a substitute.
- **Tested with Latin text** (ligatures, kerning, umlauts) and some Japanese in the exports. Right-to-left
  and complex scripts are not tested.
- **Text in exports.** SVG gets live text, so a viewer without the font draws another one; use Convert to
  Path first when a file must look identical everywhere. PNG and PDF get outlines, so PDF text is not
  selectable or searchable.

## Importing

**SVG** is imported through usvg, so everything it reduces to paths comes in faithfully: shapes, solid and
gradient fills and strokes, dashes, clip paths, groups and transforms, PNG and JPEG images. These are
reported in a dialog afterwards, not silently dropped:

| Feature | What happens |
|---|---|
| Masks, filters (blur, shadows) | ignored |
| Blend modes | ignored |
| Pattern fills and strokes | dropped |
| GIF, WebP and SVG-in-SVG images | skipped |
| Gradient spread `reflect` or `repeat` | drawn as `pad` |
| Radial gradient focal point | drawn centred |
| Group opacity over overlapping shapes | each shape is faded separately |
| Content outside the SVG's canvas | shown (a browser would crop it) |

SVG text comes in as outlines, not live text. In a test of 982 icon files, 961 matched a reference
renderer (within anti-aliasing) and the other 19 each used one of the features above.

**PDF** pages arrive as groups of vector shapes in pixels (96 per inch), one per document page (take
one apart with Ctrl+click, a double-click or Ungroup All Levels; ungrouping a clipped group drops its clip).
Text arrives as live text in the default font (the PDF's fonts are never reused or matched), at the
size that makes it as wide as the PDF's font was, one size for all the text in one PDF font; the
letter shapes, kerning, bold, italic and the height of the letters can differ. Text the PDF gives no characters for, text that is
skewed or mirrored, and PDFs whose text was already turned into shapes before printing stay as outlines;
the *Keep text as text* tick in the page picker turns the conversion off. Lines that sit like a paragraph
are joined into one wrapping text; the lines can
break in other places in the default font, and short lines of a list or an address can be taken for a
paragraph when they are spaced like one. Reported
instead of imported exactly: blend modes (drawn normally), soft masks that are more than a flat colour
or a gradient, tiling patterns, mesh and function-based shadings, radial shadings with an inner circle or
offset focus, and group opacity over overlapping shapes. Not supported: optional-content layers,
annotations beyond what the reader draws, and encrypted files that need a password.

An import does not change the page size; the artwork lands on the current page.

## PowerPoint

- **Templates give designs, not content.** The slides already in a `.pptx` are not read. A template with several
  slide masters is resolved against the first one.
- **Designs are approximated.** Effects (shadows, reflections, 3D; a PowerPoint shadow is not read in), pattern fills, picture fills of shapes,
  tables, charts, SmartArt and flipped shapes are not reproduced; gradients and theme colour changes are
  approximated.
- **PPTX export** bakes rotation and skew into shape outlines (not a native PowerPoint rotation), writes
  gradient transparency as one value and drops clip paths. The app does not yet show a report of these.
- **Not checked in PowerPoint itself** by the automated tests.

## Exporting

- **SVG** is SVG 1.1 of every page, the current page or the selection: layers as Inkscape layers, groups,
  `rect`, `ellipse` and `path`, shared gradients. A page is written at its size and keeps objects that
  stick out past its edge (a viewer crops them); there is no choice of "the whole drawing" apart from
  its pages, so what lies only on the pasteboard is not exported. Hidden layers, groups and objects are left out.
- **PNG** from 96 up to 4800 dpi, of the current page, all objects or the selection; the background can be
  transparent.
- **PDF** has one PDF page for each page of the document, the size of the page, with the artwork true
  vector. Objects off the pages are cropped (there is no "everything" option). Gradient spread methods
  other than `pad` come out as `pad`. There is no choice of pages to export, no PDF/A or PDF/X, and no CMYK.
- **No other formats:** no JPEG, WebP or EPS export, and no import of formats other than SVG, PDF, PNG,
  JPEG, PPTX templates and Oximaroon's own.
- **Colour is sRGB.** There is no colour management and no CMYK or spot colours.

## Documents and recovery

- **Documents saved by 0.1.0 do not open.** The format changed (version 1) and there is no converter; export
  from 0.1.0 to SVG first and import that.
- **The `.oxm` format is versioned JSON, but not frozen before 1.0.** Keep a backup of work you care
  about. There is no password or encryption.
- **Autosave** starts after a pause of about a second, so a crash within a second of your last change
  loses that change. A document in a tab you are not looking at is snapshotted when you leave it, not
  while you work in another tab. A snapshot is not a save: closing without saving still asks.
- **Tabs** cannot be reordered or torn off into a window of their own, and there is one window per
  program. The same file cannot be open twice (opening it again shows its tab), so there is no way to
  compare two states of one file. A tab's undo history lasts only while it is open: closing the tab or
  leaving the program loses it, and so does the view (zoom and position) when the tabs are restored.
- **Quitting keeps your work instead of asking** (when snapshots are on). A document with unsaved changes
  comes back unsaved after a restart, never saved for you; close its tab and choose Discard to throw it
  away.
- **Undo does not rewind "next shape" settings.** The colours, line type and radius that the next shape
  gets change when you pick them; undoing a pick restores the selected object but not that setting.

## Shortcuts

- **A few keys cannot be changed:** Esc, the arrow keys, Backspace, Return, Ctrl+Y and Ctrl+=.
- **Qt's alias shortcuts are not bound:** Shift+Del, Ctrl+Ins and Shift+Ins do not cut, copy or paste.
- **Align and Distribute have no default key**; bind them in Preferences.

## Performance

The budgets (pan, zoom and resize at about 60 frames per second with 10,000 shapes; a 100,000-object file
opening in under a second) were measured on a 2017 Core i5-8250U laptop and are checked on every change.
On a slower machine, or with far more objects, expect less. Frame times drift from run to run by a few
milliseconds.

## Reporting a problem

Say what you did, what you expected and what happened, and attach the document if it is not private.
Include the import report if the problem came from an SVG or PDF. Problems that lose work are the
most important ones.
