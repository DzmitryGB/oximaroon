# Oximaroon — a Fast Vector Editor on Vello

Dec 1, 2026 · @Dz

**Documentation:** [user guide](docs/user-guide.md) · [known limitations](docs/known-limitations.md) · [packaging](packaging/README.md) · [developer notes for the app](crates/oxi-app/README.md)

## About the name

**Oximaroon** is a coined word: **oxi**de + **maroon**.

- **Oxide** and the dark rust-red of **maroon** nod to Rust, the language it is written in, and to the colour of rust on iron.
- The spelling happens to contain the Greek letter **xi** (o-xi-maroon), which gave the logo its mark (`assets/logo/xi.svg`): a serif capital Ξ on a rust-to-maroon background. Its three horizontal bars read like stacked paths, and two anchor-point nodes sit on the middle bar.
- The short form in the code is `oxi` (crates `oxi-doc`, `oxi-render` and so on), and documents use the `.oxm` extension.

## Goals and scope

Build a small, very responsive 2D vector editor in Rust on Vello: a usable MVP (M0–M4), then a polished 0.1 release (M6). The Windows build and PowerPoint paste come after 0.1 (M7).

**Goals**

- Xara-like responsiveness: pan, zoom and drag stay at 60 fps with 10,000 paths on a mid-range x86-64 machine, with no GPU required.
- Optional GPU acceleration through the same renderer interface, chosen at startup or switched at runtime.
- Core editing: shapes, Bézier paths, node editing, fills, strokes, gradients, groups, layers, boolean operations, text.
- Interop: own native format, SVG and PDF import, SVG, PNG and PDF export. Vector paste into PowerPoint on Windows follows after 0.1.
- Linux-first (Debian). A Windows build for the PowerPoint workflow comes after the 0.1 release.

**Non-goals for v1**

- Print workflows (CMYK, spot colours, colour management)
- Raster effects (blur, filters, live effects)
- Animation, real-time collaboration, plugins
- Full-fidelity SVG import: a defined subset only
- Pen-pressure and tablet input

## Architecture and stack

Speed comes from the architecture, not just the rasteriser. The UI thread never waits on rendering: renders run on worker threads, can be cancelled, and redraw only dirty tiles. Every backend sits behind one `Renderer` trait, so CPU, hybrid and GPU are swappable.

&#91;embedded content: architecture · UI, model, scheduler, renderer backends, tile cache\]

Edits flow down to tiles; nothing flows back up to block the UI thread.

| Layer | Choice | Why |
| --- | --- | --- |
| Language | Rust (stable) | Memory safety, fearless threading, and Vello's native ecosystem |
| CPU renderer (default) | vello\_cpu | Multithreaded, SIMD-optimised; needs no GPU |
| GPU renderer (optional) | vello\_hybrid, or classic Vello on GPUs with compute shaders | Same scene description; hybrid also covers weaker GPUs |
| Fallback renderer | tiny-skia | Stable CPU backend if the Vello sparse-strips crates churn |
| Geometry and brushes | kurbo, peniko | Shared with Vello: Bézier maths, flattening, colours, gradients |
| Window and canvas | Qt Quick window; wgpu for GPU rendering | A Qt Quick canvas item shows CPU-rendered tiles; GPU frames render offscreen in wgpu and are copied in, with zero-copy interop after 0.1 |
| UI (panels, menus, dialogs) | Qt 6 Qt Quick (QML) via cxx-qt | Polished look; the bridge is written in Rust; collapsible side panels instead of docking |
| Spatial index | rstar (R-tree) | Fast hit testing and dirty-region queries |
| Booleans | i\_overlay on flattened paths | Robust; curve-preserving booleans (e.g. linesweeper) evaluated later |
| Text | parley (+ fontique) | Linebender text layout and shaping that feeds Vello directly |
| SVG import | usvg | Normalises SVG (CSS, `<use>`, units) into a simple tree |
| PDF export | krilla | Rust PDF writer from the same ecosystem |
| Native file format | JSON (`.oxm`), versioned | Readable, diffable and easy to repair by hand. 100,000 objects open in about 0.25 s (25 MB), so a binary format would buy nothing |
| PDF import | hayro (hayro-interpret) | Rust PDF interpreter from the same author as krilla and vello\_cpu; yields paths, fills and images. Fallback: lopdf plus own content-stream interpreter |
| Clipboard | arboard; Windows clipboard API for EMF | Cross-platform basics; vector paste into PowerPoint comes after 0.1 |
| Profiling | tracing + puffin | Frame-time capture in-app and in CI |

The crate choices reflect the ecosystem as of mid-2026. Confirm versions and maturity during M0.

**Render pipeline rules**

1. The document is a compact scene graph with stable object IDs, not an SVG DOM.
2. Each edit is a command: it updates the model, pushes undo, and marks the dirty rectangles.
3. The scheduler bumps a generation counter. Any in-flight render with an older generation is abandoned.
4. Workers render dirty tiles (256 px) at the current zoom into a tile cache keyed by zoom level and position.
5. While dragging, the moving selection renders to its own layer over the cached background. The background is not redrawn.
6. On zoom, the cached tiles are scaled immediately as a preview, then replaced progressively at full quality.
7. Flattened geometry is cached per object per zoom tolerance and rebuilt only when that object changes.

## Milestones and deliverables

There are nine milestones, done in order. M0 is a go/no-go gate on Vello's performance: if it fails, change the backend before investing in M1. M0–M4 together make the MVP, and M6 ends with release 0.1. The Windows build and PowerPoint paste (M7) come after that release. Each milestone ends with a tagged build and a benchmark run.

### M0 — Renderer spike

- [ ] Bare test window via winit + wgpu (the UI toolkit doesn't affect render speed). *Skipped: the GPU backend is not planned for 0.1.*
- [ ] `Renderer` trait with vello\_cpu and Vello GPU backends, switchable at runtime. *Skipped with the GPU backend; the CPU renderer is the only one.*
- [x] Tile cache, dirty regions, generation-based cancellable rendering on a worker pool
- [x] Benchmark harness: 5k–50k random paths, scripted pan/zoom/drag, frame-time report

**Accept when:** pan and zoom hold 60 fps at 1080p with 10k paths on the CPU backend on the reference laptop (i5-8250U), and the UI thread never blocks for more than 4 ms. **Gate:** if this fails after tuning, switch the default backend to tiny-skia or Skia before M1.

**GPU backend spike (branch `gpu`, not merged):** a `vello_hybrid`/wgpu `Renderer` backend was built and benchmarked against the CPU backend (`oxi-bench`, 50k paths, 8 threads). It is slower at steady state, not faster: cold p50 18.8 ms vs 12.6 ms CPU, drag p50 7.1 ms vs 1.5 ms CPU. The cause is that every tile does a fully synchronous GPU round trip (`submit` → `map_async` → `poll`), and that fixed per-call latency dominates over the actual raster work for small (256×256) tiles. Sharing one GPU device/pipeline across worker threads (instead of one per thread) cut the one-time startup cost (~1.4 s → ~0.25 s) but did not close the steady-state gap. Varying the tile size confirmed the cause: smaller/more tiles make the GPU/CPU gap far worse (up to 34× slower at 64 px tiles), while one full-frame tile (no tiling) shrinks the gap to ~1.1–1.3× — at the cost of losing per-tile parallelism and dirty-region redraws for both backends. **Conclusion:** the GPU backend is not a net win on this workload and hardware; it is kept on the `gpu` branch for reference, not merged into main. The real fix is architectural — either batch several tiles into one GPU submission/readback, or skip CPU readback entirely via zero-copy display interop (see risks below) — not something to chase inside the current per-tile `Renderer` trait design.

### M1 — Document core and Qt shell

- [x] Scene graph: groups, layers, paths, parametric rectangles and ellipses, transforms
- [x] Styles: solid fill, linear and radial gradients, stroke width, joins, caps, dashes
- [x] Transparency: flat, linear (start, end, angle) and radial (centre, edge, following the shape), with a swap button; applies to fill and stroke together; in the canvas, PNG, SVG and PDF
- [x] Command-based undo and redo
- [x] R-tree hit testing and dirty-rectangle queries
- [x] Native file format v0, versioned, with save and load
- [x] Qt 6 Qt Quick shell via cxx-qt: main window, menus, and a canvas item showing CPU-rendered tiles
- [x] Build: Cargo with cxx-qt-build against a pinned Qt 6 LTS; CI for Linux (Windows CI joins in M7)

> **Qt version note:** the app's QML uses `QtCore`'s `Settings` type, added only in Qt 6.5. Distro
> packages can be older (e.g. Ubuntu 24.04 ships 6.4.2); if so, install Qt 6.5+ locally, e.g. with
> `aqtinstall` into `~/Qt/<version>/gcc_64`, and build with `QMAKE=~/Qt/<version>/gcc_64/bin/qmake
> cargo build --release -p oxi-app`. `scripts/oximaroon.sh` auto-prefers a `~/Qt` install's runtime
> libraries over the system ones, and exits with a clear error (instead of a cryptic QML
> "is not a type" failure) if the Qt it would load is still too old.

**Accept when:** a 100k-object file opens in under 1 s, a click hit-test takes under 1 ms, 1,000 undo steps round-trip exactly, and save/load round-trip tests pass. The Qt shell shows the canvas and handles window resizing and DPI changes with no visible stutter.

### M2 — Tools and UI panels

- [x] Collapsible QML side panels: layers, properties, colour picker; toolbar and menus
- [x] Selection: click, rubber-band, move, scale and rotate handles
- [x] Rectangle, ellipse and line tools
- [x] Snapping to grid and object bounds
- [x] Keyboard shortcuts and a hand/zoom tool
- [x] Stacking order: bring to front / send to back (Ctrl+F, Ctrl+B), one step forward / backward with Shift

**Accept when:** a simple diagram can be drawn and arranged end to end, and dragging 1,000 selected objects holds 60 fps.

### M3 — Path editing

- [x] Pen tool for Bézier paths
- [x] Node editing: add, delete, smooth/corner conversion, handle dragging
- [x] Boolean ops: union, subtract, intersect, exclude (i\_overlay on flattened paths, then a curve refit)
- [x] Join and break paths, reverse direction, object-to-path conversion

**Accept when:** a reference logo can be recreated by hand, and booleans give correct results on a 200-shape test corpus.

### M4 — Interop: MVP complete

- [x] SVG export, clean and readable
- [x] SVG import of a documented subset via usvg
- [x] PNG export at any DPI through vello\_cpu
- [x] PDF export through krilla
- [x] Clipboard: internal copy/paste, plus SVG and PNG out to other apps

**Accept when:** 50 sample SVGs (Inkscape, Figma, icon sets) import without visible differences within the subset, and exports open correctly in Inkscape and Firefox (PowerPoint is checked in M7).

### M4b — PDF import

- [x] Page picker for multi-page PDFs, with each page imported as a group
- [x] Paths, fills, strokes, dashes, clipping and transforms from content streams
- [x] Embedded raster images placed as image objects
- [x] Text imported as outlines (live text follows once M5 lands)
- [x] Unsupported features (shadings, blend modes, patterns) reported in an import log rather than silently dropped

**Accept when:** 30 sample PDFs (exports from Inkscape, Illustrator, LibreOffice, PowerPoint and a CAD tool) import with matching geometry, and a 20-page vector PDF imports one page in under 2 s on the reference laptop.

### M5 — Text

- [x] Point text and area text laid out with parley, with font selection via fontique
- [x] On-canvas text editing: caret, selection, basic styling
- [x] Convert text to outlines
- [x] Text in SVG and PDF export (live text in SVG, outlines in PNG and PDF)

**Accept when:** Latin text with ligatures and kerning edits smoothly, and it exports either as live text or as outlines.

### M6 — Polish and release 0.1

- [x] Autosave and crash recovery
- [x] Preferences and customisable shortcuts
- [x] Performance regression checks in CI
- [x] Packaging: .deb (`packaging/deb/build.sh`; see `packaging/README.md`, which also lists what publishing through apt needs)
- [ ] Packaging: Flatpak on the KDE runtime (which provides Qt), before the 0.1 release
- [ ] Packaging: an apt repository for the .deb (needs a Maintainer address, a signing key and a release workflow; see `packaging/README.md`), if it can be done before the release
- [x] Multiple pages in one document: all pages share one size and orientation and sit one below another on the shared pasteboard; the Page menu and a page button in the status pill add, duplicate, delete, reorder and go to pages, and objects on a page travel with it. The current page drives the rulers' zero, Align to Page, Fit Page and the PNG export; PDF export writes every page; undo covers each page change. The file format holds the page count directly, with no migration.
- [x] PDF import places each PDF page on a page of its own: an empty document takes the PDF's size and exactly its pages, any other gets them after the last page.
- [ ] Pages, still to do: a choice of pages for the PDF export, and SVG export of one page (it still writes all of the drawing).
- [ ] Tabs for several documents: the window holds several open documents, each with its own undo history, view, selection and file name; a tab bar with close, a new tab and an unsaved-changes dot; Ctrl+Tab and Ctrl+PageUp/PageDown to switch; Open and drag and drop open in a new tab; closing one asks to save only that document; autosave and crash recovery cover every open document and restore them as tabs.
- [ ] Release housekeeping: update the third-party notices with each crate's full copyright text (`cargo-about`), run the trademark searches (WIPO, TMview, USPTO) and register `oximaroon.com` and the GitHub name
- [x] User guide and a known-limitations list (`docs/user-guide.md`, `docs/known-limitations.md`)

**Accept when:** a week of daily use passes without data loss (including with several documents and several pages open), every performance budget passes in CI, and the Flatpak and the .deb both install and start on a clean machine.

### M7 — Windows build and PowerPoint paste (after 0.1)

- [ ] Windows build and installer, bundling Qt (windeployqt), and Windows CI alongside Linux
- [ ] EMF writer for paths, fills and strokes
- [ ] Clipboard offers EMF, SVG and PNG together
- [ ] Check that exported SVG, PNG and PDF open in PowerPoint (Insert → Pictures)

**Accept when:** pasting into PowerPoint 365 gives a vector picture, and Ungroup yields editable shapes.

## Risks and mitigations

The biggest risk is Vello's newer crates still moving. The `Renderer` trait and the M0 gate keep that from sinking the project.

| Risk | Impact | Mitigation |
| --- | --- | --- |
| vello\_cpu / vello\_hybrid APIs change or are not production-ready | High | Pin versions; isolate behind the `Renderer` trait; tiny-skia fallback; decide at the M0 gate |
| GPU driver bugs through wgpu on Linux | Medium | CPU is the default; GPU is opt-in, with automatic fallback on device loss |
| Curve booleans fail on edge cases | Medium | Flatten, boolean with i\_overlay, then refit curves; evaluate curve-native booleans after 0.1 |
| SVG import scope creep | Medium | usvg normalises the input; publish a supported subset; import is lossy by design |
| On-canvas text editing turns out bigger than expected | Medium | Latin and basic shaping only in v1; no text on a path; keep the first version small |
| Vector paste into PowerPoint only works on Windows | Low | M7 Windows build, after 0.1; on Linux, export SVG and use Insert, then Convert to Shape |
| Scope creep | High | Hold the non-goals list; the MVP cut-line is M4; new ideas go to a post-0.1 backlog |
| Qt and cxx-qt add build and packaging complexity | Medium | Pin a Qt 6 LTS release; CI builds Linux from M1 and Windows joins in M7; use the KDE Flatpak runtime |
| PDF content varies widely (shadings, fonts, broken files) | Medium | Import geometry first, text as outlines; log what is skipped; build the test corpus from real-world exports |
| wgpu and Qt Quick can't easily share GPU textures | Medium | CPU backend is the default; GPU frames render offscreen and are copied in; zero-copy Vulkan interop after 0.1 |

**Risks of zero-copy wgpu/Qt Quick interop specifically** (the mitigation above, needed to make the GPU backend worth shipping; none of this is implemented yet):

- **No off-the-shelf path.** wgpu has no supported way to hand a texture to Qt Quick's scene graph; it needs `wgpu-hal`'s unsafe escape hatches to export a raw `VkImage`/device-memory handle, and C++ code in `tilecanvas.cpp` to wrap it as a native `QSGTexture`. This is bespoke, unsafe, low-level plumbing with no reference implementation to copy from.
- **Backend lock-in.** It only works if wgpu and Qt Quick's `QRhi` negotiate the *same* native graphics API on the *same* device (realistically Vulkan on Linux). That constrains `QSG_RHI_BACKEND` and removes Qt's and wgpu's own ability to fall back to another backend (GL, software) independently; a user or driver combination that forces a mismatch breaks the GPU path entirely, with no graceful degradation short of disabling it.
- **Synchronisation moves, it doesn't disappear.** Today each tile blocks on the CPU with `map_async`/`poll`. Zero-copy removes that, but Qt must instead wait on a GPU fence/semaphore from wgpu before it samples the shared texture, or it will display a partially-rendered frame (a tear, not a crash, but still a correctness bug) — this cross-API fence handoff is exactly the kind of thing that is easy to get subtly wrong.
- **Breaks the `Renderer` trait's test story.** The trait exists so CPU, hybrid and reference backends can be pixel-compared via a plain `TileBuf` (see the GPU-backend tests in `oxi-render`). A GPU-resident texture can't be returned as a `TileBuf`, so the live-display path would need to diverge from the tested/benchmarked path — weakening exactly the test coverage that currently catches regressions.
- **Driver and platform fragility.** External-memory/Vulkan-interop extensions are not uniformly supported across GPU vendors and driver versions (notably weaker on some integrated/older GPUs, which `vello_hybrid` is otherwise meant to cover); this could reintroduce "GPU driver bugs through wgpu on Linux" (the row above) in a harder-to-diagnose form, and complicates the "automatic fallback on device loss" mitigation already in place.
- **Maintenance cost.** This is C++/Rust FFI plus unsafe native-handle interop in the hottest path of the renderer — the opposite of the "memory safety, fearless threading" rationale for choosing Rust in the first place, and a larger ongoing maintenance burden than the rest of the `Renderer` trait design.

## Performance budgets and benchmarks

Every budget below is checked by `scripts/perf.sh`, which runs the benchmarks (`oxi-bench` for frames, `docbench` for the document core), fails if a budget is missed, and compares the numbers with `perf/baseline.json`, failing on a regression of more than 10% (and more than 0.5 ms, so tiny values do not flap). Each benchmark runs five times (nine when recording a baseline) and the best value counts, because noise on a laptop only ever makes a run slower.

- **On the reference laptop:** `scripts/perf.sh` is the gate. Run it before a release or after anything near the renderer or the document core. `scripts/perf.sh --update` records a new baseline after a deliberate change; the baseline stores the CPU it was measured on and is skipped on any other CPU.
- **In CI** (`.github/workflows/ci.yml`): the `core` job runs format, lint, tests and `scripts/perf.sh --slack 4 --no-baseline` on every push and pull request. Shared runners are several times slower and noisier than the laptop, so CI only checks the budgets with 4x slack, which still catches an algorithmic slowdown, and keeps the numbers as an artifact. The `app` job builds the Qt app and runs `scripts/scenarios.sh` (every scripted scenario, then frame pacing with an 80 ms limit);.
- **The app itself:** `scripts/scenarios.sh` drives the release app with real clicks and key presses; on the laptop it also requires the best p99 of pan, zoom and resize to stay under 25 ms (`PACING_P99_MS`).

The tile cache cap is a unit test in `oxi-render` (it never holds more than its cap and drops the oldest tile first), and PDF page import is timed in `docbench` (a 5,000-shape page, budget 2 s; it takes about 40 ms). The 4K GPU case is not checked, because the GPU backend was skipped.

**Reference hardware**

- **Budget machine:** Intel Core i5-8250U (4 cores/8 threads, AVX2) with Intel UHD Graphics 620. Every budget must pass here, CPU backend first. It also checks that vello\_hybrid runs on a weak integrated GPU.
- **High-end machine:** Intel Xeon W-2223 with an NVIDIA GeForce RTX 3060. Used for the GPU backend, 4K displays and stress scenes.

| Metric | Budget | Measured with |
| --- | --- | --- |
| Pan/zoom frame, 1080p, 10k paths, CPU backend | ≤ 16 ms first frame; full quality ≤ 100 ms | Scripted pan/zoom trace, frame-time histogram |
| Drag 1,000 selected objects | ≤ 16 ms per frame | Scripted drag trace |
| Longest UI-thread block | ≤ 4 ms | tracing spans on the event loop |
| Click hit-test, 100k objects | ≤ 1 ms | criterion microbenchmark |
| Open a 100k-object native file | ≤ 1 s | Load benchmark |
| Undo or redo one step | ≤ 10 ms | Command replay benchmark |
| Tile cache memory | Capped; default 256 MB | Allocator stats |
| Pan/zoom frame, 4K, 50k paths, GPU backend (RTX 3060) | ≤ 16 ms | Scripted pan/zoom trace on the high-end machine |
| Import one page of a 20-page vector PDF | ≤ 2 s | Import benchmark on the reference laptop |

**Benchmark corpus**

- Synthetic: random paths (5k–50k), gradient-heavy scenes, dense small text, deep group nesting
- Real-world: icon sets, a detailed map SVG, a technical drawing, and an Inkscape illustration
- Each backend runs the same scripts, so CPU and GPU results stay comparable

## Licensing

Oximaroon is dual-licensed under either the [MIT licence](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE), at your option, the same pair most of the Rust and Linebender ecosystem uses. Both allow personal and commercial use and modification as long as the copyright notice and licence text are kept; Apache 2.0 adds an explicit patent grant.

Every planned dependency is permissively licensed (MIT and/or Apache 2.0) except Qt, which is LGPLv3. Linking Qt dynamically keeps the project's own licence a free choice, and the packages ship Qt's licence text and notices. Run `cargo-deny` in CI to catch a copyleft or unknown licence entering the dependency tree, and ship a generated third-party notices file.

## Credits and contributions

Oximaroon is built by two collaborators working together in Claude Code sessions: **Dzmitry Batrakou** and **Claude** (Sonnet 5.5, by Anthropic). Each of Claude's commits carries a `Co-Authored-By` trailer, so the git history is the exact record of who did what and when.

| | Dzmitry Batrakou | Claude |
| --- | --- | --- |
| Role | Project owner and product lead | Implementer and verifier |
| Direction | The idea, this plan, the goals and non-goals, the choice of Vello and Qt, the reference hardware and the performance budgets; every call on scope and order (the GPU backend skipped for now, Windows and PowerPoint after 0.1) | Proposed designs and trade-offs when asked, and reported the risks and limits found along the way |
| Interface | The design: the floating tool dock with a placement setting, the combined options bar with the menus in its first row, the dark theme, Tab and F11 to hide the chrome, Alt for touch-select and Shift for additive, the transparency and fill/stroke controls, the corner-radius handle, text anchoring, and many details of look and wording | Built each piece in Qt Quick and Rust, and kept it quick (frame pacing is measured on every change) |
| Code | Reviewed, ran and steered every step, and decided what to build next | Wrote the implementation since the first commit: the renderer and tile pool, the document core with undo, selection, handles, path and node editing, booleans, text, SVG, PDF and PNG import and export, the clipboard, and the Qt shell |
| Testing | Hands-on testing on the real machine: the real window, touch input, the GNOME desktop and the title-bar extension; the bug reports that automated checks had missed | Unit and integration tests, scripted UI scenarios driven with synthetic input, benchmarks against the budgets, and pixel comparisons against resvg and poppler |

Neither side stands alone: the code is only as good as the direction and the hands-on testing it got, and the direction only reached a working editor because it was built and checked. What the automated checks cannot judge, such as how an interaction feels, is Dzmitry's call.

Oximaroon also stands on other people's work: the Linebender projects (Vello, kurbo, peniko, parley, fontique), Qt and cxx-qt, usvg and resvg, krilla and hayro, i_overlay, rstar, and the other crates in `Cargo.lock`. Thank you to their authors.

## Licence

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT licence](LICENSE-MIT) at your option. Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 licence, shall be dual licensed as above, without any additional terms or conditions.
