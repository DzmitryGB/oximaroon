<p align="center"><img src="assets/logo/xi.svg" alt="Oximaroon logo" width="128"></p>

# Oximaroon

[![CI](https://github.com/DzmitryGB/oximaroon/actions/workflows/ci.yml/badge.svg)](https://github.com/DzmitryGB/oximaroon/actions/workflows/ci.yml)

**Website: [oximaroon.org](https://oximaroon.org)**

A fast 2D vector editor for Linux, written in Rust. It draws shapes, Bézier paths and text, imports SVG,
PDF and PowerPoint templates, exports SVG, PNG, PDF and PPTX, and renders on the CPU, so it needs no graphics
card. Its menus are rings around the middle of the drawing, and an AI agent can work on the open document
with you. Pan, zoom and drag stay smooth with thousands of objects on a modest laptop.

> **Status: release 0.2.0.** The file format changed since 0.1.0: documents saved by 0.1.0 do not open in
> 0.2 (see [known limitations](docs/known-limitations.md)). Linux on x86-64 only for now.

<p align="center"><img src="docs/screenshots/context-menu.png" alt="The context menu: four dark quadrants around the middle of the drawing, the Object card open beside them and the view bar along the top" width="900"></p>

## Menus where you are working

There is no menu bar, options bar or side panel: the drawing has the whole window.

- **Right-click** (or the keyboard's Menu key) for the context menu: four quadrants, **Document**, **Object**,
  **Page** and **Layers**, each with a card beside the ring. The Object card opens by itself when something is
  selected and shows only what applies to it. Undo, Redo and Colours sit in the middle.
- **Middle-click** (or **Q**) for the colour wheel: hues around a clear centre, so you see the object change as
  you point. A click opens ten shades; white, black and "none" are one click. Fill or stroke, a hex field, the
  document's own colours and gradient stops are in a bar along the top.
- The scroll wheel works both menus, so a mouse needs little travel; on a keyboard or touchpad, **Q** and the
  Menu key get you in.

<p align="center"><img src="docs/screenshots/colour-wheel.png" alt="The colour wheel over the drawing, with the bar of colour controls along the top" width="900"></p>

## Work with an AI agent

While Oximaroon runs, `oximaroon ctl` lets a program, such as an AI agent, read the document on screen, change
it, look at the result and do most of what the menus do. Changes appear at once, each request is one step of
Undo, and nothing is written to disk unless asked. The connection is a local socket that only your own user
can open; `OXIMAROON_NO_AGENT=1` switches it off. See [the guide for agents](docs/agent-api.md).

<p align="center"><img src="docs/screenshots/ai-agent.png" alt="A spiral that an AI agent drew in the open document, with the agent's reply over the window" width="900"></p>

## PowerPoint templates and export

**Import a `.pptx` template** and pick one of its slide designs from a gallery of previews: it opens as a new document,
with the template's own artwork locked behind your work and its title and body boxes ready to type in. New
pages take the same design, and **Design** changes it. **Export as PPTX** writes one slide per page as
editable shapes and text, with the template's own masters and layouts, so the result behaves like a
presentation made from that template. It is an approximation, not a full PowerPoint renderer: see
[known limitations](docs/known-limitations.md).

## Fonts included

Text looks the same on every machine, because these fonts are built into the app and head the font list. Your
installed fonts follow them.

| Font | Use | Licence |
|---|---|---|
| Roboto | the default | Apache-2.0 |
| Liberation Sans | same widths as Arial | SIL OFL 1.1 |
| Liberation Mono | same widths as Courier New | SIL OFL 1.1 |
| Tinos | same widths as Times New Roman | SIL OFL 1.1 |
| Carlito | same widths as Calibri | SIL OFL 1.1 |

A document that asks for Arial, Courier New, Times New Roman or Calibri uses the real font if you have it,
and the stand-in if not. The licence files are in `crates/oxi-text/fonts/` and are included in the packages.

## What it does

- **Draw:** rectangles (with rounded corners), ellipses, lines, a menu of ready-made shapes (triangle,
  pentagon, hexagon, star, heart, arrow and more), a pen for Bézier paths, and a node tool to reshape them.
- **Style:** solid colours, linear and radial gradients with on-canvas handles, flat, linear and radial
  transparency, soft shadows, strokes with joins, caps and dash patterns, and a colour palette that includes the colours
  your document already uses.
- **Text:** one-line and wrapping text, alignment including justified, and formatting inside a text (bold,
  italic, underline, strikethrough, colour, superscript and subscript). Convert text to paths when you need
  outlines.
- **Organise:** groups you can go inside, layers, stacking order, align and distribute, snapping to a grid
  and to objects, rulers and guides pulled from them, and path operations (union, subtract, intersect,
  exclude, join, break).
- **Documents:** PowerPoint templates and PPTX export (above), several pages one below another, several documents in tabs, millimetres or other units,
  autosave and crash recovery, and a readable JSON file format (`.oxm`).
- **Import and export:** SVG, PNG and JPEG in; PDF in page by page, with text kept as editable text; slide
  designs from a `.pptx` template. SVG, PNG, PDF and PPTX out. Copy and paste to and from other programs, with vector paste as SVG.
- **Comfortable:** dark theme, a tool dock that can sit on any side, ring menus that show only what applies,
  the fonts it needs built in, `Tab` to hide all the chrome, touchpad and touch-screen zoom and scroll, and shortcuts you can
  change.

## Install

Download a `.deb` package or a tarball from the
[0.2.0 release](https://github.com/DzmitryGB/oximaroon/releases/tag/v0.2.0), or build from source.

**Debian 13, Ubuntu 25.04 or later (a `.deb`):**

```
sudo apt install ./oximaroon_0.2.0-1_amd64.deb
```

To build the package yourself instead, run `packaging/deb/build.sh`; it writes `target/deb/`. apt pulls in Qt 6. Ubuntu 24.04 LTS ships Qt 6.4, which is too old: the app needs Qt 6.5 or newer.

**From source:** you need a recent stable Rust toolchain, Qt 6.5 or newer with Qt Quick (`qmake6` on your `PATH`), CMake and a C++ compiler. On
Debian: `sudo apt install qt6-base-dev qt6-declarative-dev cmake`. Then:

```
cargo run --release -p oxi-app
```

`crates/oxi-app/README.md` lists the build requirements in full. A Flatpak is being prepared
(`packaging/flatpak/`) but is not published yet. See [packaging](packaging/README.md).

## Getting started

Start Oximaroon from your applications menu, or run `oximaroon` (or `oximaroon drawing.oxm` to open a
document). Press **R** and drag to draw a rectangle, right-click for the menu, **Ctrl+S** to save. The [user guide](docs/user-guide.md)
walks through the window, every tool and the shortcuts.

## Documentation

The same documents are on the website, [oximaroon.org](https://oximaroon.org), as pages.

- [User guide](docs/user-guide.md): using the app, with a shortcut reference
- [Changelog](CHANGELOG.md): what changed in each version
- [Working on the open document from a program](docs/agent-api.md): `oximaroon ctl`, for scripts and AI agents
- [Known limitations](docs/known-limitations.md): what it cannot do yet, and how to report a problem
- [Design and roadmap](docs/roadmap.md): architecture, milestones, performance budgets and what is left
- [Packaging](packaging/README.md): the `.deb`, the tarball and the Flatpak
- [Developer notes for the app](crates/oxi-app/README.md): how the Qt shell and the Rust core fit together

## How it stays fast

The UI thread never waits on rendering. Edits are commands that mark dirty regions; worker threads render
256-pixel tiles into a cache and are cancelled when newer work arrives. While you drag, only the moving
selection is redrawn. Rendering uses [vello\_cpu](https://github.com/linebender/vello) behind a small
`Renderer` trait.

The performance budgets (for example, no more than 16 ms per frame while panning 10,000 paths, and a
100,000-object file opening in under a second) are checked by `scripts/perf.sh` and by scripted UI scenarios in
CI. They are measured on an Intel Core i5-8250U laptop, the slowest machine the project targets. A GPU backend
was built and benchmarked, and was no faster for this workload, so rendering stays on the CPU; the details are
in the [roadmap](docs/roadmap.md).

## Built with

Rust, Qt 6 (Qt Quick, through [cxx-qt](https://github.com/KDAB/cxx-qt)), and the Linebender crates (vello\_cpu,
kurbo, peniko, parley, fontique), together with usvg for SVG import, krilla for PDF export, hayro for PDF
import, i\_overlay for path operations, and rstar for hit testing. Every crate and its licence is listed in
the package's `THIRD-PARTY.txt`.

## The name

**Oximaroon** is a coined word: **oxi**de + **maroon**, a nod to Rust, the language it is written in, and to
the colour of rust on iron. Spelled out, it contains the Greek letter **xi**, which became the logo: a capital
Ξ on a rust-to-maroon background, with two anchor-point nodes on its middle bar. In the code the short form is
`oxi` (crates `oxi-doc`, `oxi-render` and so on), and documents use the `.oxm` extension.

## Credits and contributions

Oximaroon is built by two collaborators working together in Claude Code sessions: **Dzmitry Batrakou** and
**Claude** (by Anthropic). Each of Claude's commits carries a `Co-Authored-By` trailer, so the git
history is the exact record of who did what and when.

| | Dzmitry Batrakou | Claude |
| --- | --- | --- |
| Role | Project owner and product lead | Implementer and verifier |
| Direction | The idea, the plan, the goals and non-goals, the choice of Vello and Qt, the reference hardware and the performance budgets; every call on scope and order (the GPU backend dropped after testing found no advantage, Windows and PowerPoint after 0.1) | Proposed designs and trade-offs when asked, and reported the risks and limits found along the way |
| Interface | The design: the floating tool dock with a placement setting, the combined options bar with the menus in its first row, the dark theme, Tab and F11 to hide the chrome, Alt for touch-select and Shift for additive, the transparency and fill/stroke controls, the corner-radius handle, text anchoring, and many details of look and wording | Built each piece in Qt Quick and Rust, and kept it quick (frame pacing is measured on every change) |
| Code | Reviewed, ran and steered every step, and decided what to build next | Wrote the implementation since the first commit: the renderer and tile pool, the document core with undo, selection, handles, path and node editing, booleans, text, SVG, PDF and PNG import and export, the clipboard, and the Qt shell |
| Testing | Hands-on testing on the real machine: the real window, touch input, the GNOME desktop and the title-bar extension; the bug reports that automated checks had missed | Unit and integration tests, scripted UI scenarios driven with synthetic input, benchmarks against the budgets, and pixel comparisons against resvg and poppler |

Neither side stands alone: the code is only as good as the direction and the hands-on testing it got, and the
direction only reached a working editor because it was built and checked. What the automated checks cannot
judge, such as how an interaction feels, is Dzmitry's call.

Oximaroon also stands on other people's work: the Linebender projects (Vello, kurbo, peniko, parley,
fontique), Qt and cxx-qt, usvg, krilla and hayro, i\_overlay, rstar, and the other crates in
`Cargo.lock`. Thank you to their authors.

## Licence

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT licence](LICENSE-MIT) at your
option. Qt is used under the LGPLv3 and linked dynamically, so the project's own licence stays a free choice.
Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by
you, as defined in the Apache-2.0 licence, shall be dual licensed as above, without any additional terms or
conditions.
