# Changelog

Notable changes to Oximaroon. Fuller notes for each release are in [docs/release-notes](docs/release-notes).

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
