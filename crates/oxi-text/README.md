# oxi-text

Text layout and editing for Oximaroon: parley shapes and breaks lines, fontique finds the installed
fonts and skrifa turns glyphs into outlines. Everything the rest of the program draws or exports is the
`BezPath` outline in `TextLayout`, so the canvas, PNG and PDF show the same letters.

## Formatting inside a text

A `TextStyle` holds the formatting of the whole text (family, size, weight, italic, line height, letter
spacing, alignment, underline, strikethrough) and a list of `Run`s on top of it: byte ranges whose own
`RunStyle` overrides some of those properties. `runs.rs` keeps that list tidy, so equal formatting always
looks equal: sorted, no overlaps, no runs that say nothing, equal neighbours merged, overrides that match
the whole text's own value dropped. `set_range` changes a property for characters, `set_all` for the whole
text (and forgets what runs said about it), and `splice` carries the runs across an edit: the new characters
take the formatting of the first replaced character, or of the one before the insertion point, with the
formatting chosen at a caret laid over it. Runs are written to the document only when there are any, and
files without them load as before.

Layout pushes each run to parley as a ranged property. Underline and strikethrough are drawn as bars
into the outline, per glyph run, at the font's own position and thickness (the position the font gives is
the bar's top; resvg centres the bar on it, which is about half a pixel apart). A bar winds the way the
font's glyphs do, so it fills together with them instead of cutting a hole where it crosses a letter.
