//! The Qt-facing backend: owns the document, the tile pool and the tile
//! bookkeeping; hands finished tiles to the C++ `TileCanvas`.

use core::ffi::c_void;
use core::pin::Pin;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use oxi_doc::boolean::BoolOp;
use oxi_doc::gradient::{GradHandle, GradientKind};
use oxi_doc::handles::{self, DragOpts, Handle};
use oxi_doc::kurbo::{Affine, Point, Rect as KRect};
use oxi_doc::nodes::{NodeHit, NodePath, NodeRef, Side};
use oxi_doc::snap::{self, SnapConfig, Snapped};
use oxi_doc::textsession::TextSession;
use oxi_doc::tools::{self, ShapeOpts, ShapeTool};
use oxi_doc::{
    build_scene, scene_object, Attach, AttachMode, Command, DocError, Editor, Kind, Node, ObjId,
    Paint, Pick, PressAction, RectMode, Selection, Shadow, Stroke, Style, SubTree, Transparency,
    TransparencyMode,
};
use oxi_render::{
    Cancelled, Generation, PageFill, Rect, Renderer, Scene, TileBuf, TileCache, TileKey, TilePool,
    TileRequest, Token, VelloCpuRenderer, TILE_SIZE,
};
use oxi_text::edit::Key as TextKey;
use oxi_text::{Align, Baseline, Prop, TextStyle};

mod agent;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qrectf.h");
        type QRectF = cxx_qt_lib::QRectF;
    }

    unsafe extern "C++" {
        include!("tilecanvas.h");
        include!("titlebar.h");
        fn oxi_dark_title_bars();
        fn oxi_register_types();
        unsafe fn oxi_canvas_set_tile(
            canvas: *mut QObject,
            zoom: i32,
            x: i32,
            y: i32,
            rgba: *const u8,
            owner: *mut u8,
        );
        unsafe fn oxi_canvas_clear(canvas: *mut QObject);
        unsafe fn oxi_canvas_zoom_to_rect(canvas: *mut QObject, x0: f64, y0: f64, x1: f64, y1: f64);
        unsafe fn oxi_canvas_center_on(canvas: *mut QObject, x: f64, y: f64, zoom: i32);
        unsafe fn oxi_canvas_set_limits(canvas: *mut QObject, x0: f64, y0: f64, x1: f64, y1: f64);
        unsafe fn oxi_canvas_set_overlay_tile(
            canvas: *mut QObject,
            x: i32,
            y: i32,
            rgba: *const u8,
            owner: *mut u8,
        );
        unsafe fn oxi_canvas_clear_overlay(canvas: *mut QObject);
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(bool, busy)]
        #[qproperty(i32, object_count, cxx_name = "objectCount")]
        #[qproperty(i32, selection_count, cxx_name = "selectionCount")]
        #[qproperty(f64, sel_x, cxx_name = "selX")]
        #[qproperty(f64, sel_y, cxx_name = "selY")]
        #[qproperty(f64, sel_w, cxx_name = "selW")]
        #[qproperty(f64, sel_h, cxx_name = "selH")]
        // The size of what the selection draws, without strokes: what the width and height boxes show.
        #[qproperty(f64, geom_w, cxx_name = "geomW")]
        #[qproperty(f64, geom_h, cxx_name = "geomH")]
        // The one selected object's angle in degrees, and whether there is exactly one.
        #[qproperty(f64, geom_angle, cxx_name = "geomAngle")]
        #[qproperty(bool, angle_ok, cxx_name = "angleOk")]
        // The page: its size in document pixels, and the unit it is shown in (index into px, mm, in, pt).
        #[qproperty(f64, page_w, cxx_name = "pageW")]
        #[qproperty(f64, page_h, cxx_name = "pageH")]
        #[qproperty(i32, page_unit, cxx_name = "pageUnit")]
        /// How many pages there are, the one being worked on (counting from 0) and where its left
        /// edge is in the document.
        #[qproperty(i32, page_count, cxx_name = "pageCount")]
        #[qproperty(i32, page_index, cxx_name = "pageIndex")]
        #[qproperty(f64, page_y, cxx_name = "pageY")]
        // Counts every edit and every document swap: what the colour palette watches to know the
        // document's colours may have changed.
        #[qproperty(i32, doc_epoch, cxx_name = "docEpoch")]
        #[qproperty(f64, xf_a, cxx_name = "xfA")]
        #[qproperty(f64, xf_b, cxx_name = "xfB")]
        #[qproperty(f64, xf_c, cxx_name = "xfC")]
        #[qproperty(f64, xf_d, cxx_name = "xfD")]
        #[qproperty(f64, xf_e, cxx_name = "xfE")]
        #[qproperty(f64, xf_f, cxx_name = "xfF")]
        #[qproperty(f64, pv_x0, cxx_name = "pvX0")]
        #[qproperty(f64, pv_y0, cxx_name = "pvY0")]
        #[qproperty(f64, pv_x1, cxx_name = "pvX1")]
        #[qproperty(f64, pv_y1, cxx_name = "pvY1")]
        /// Layers, topmost first, as JSON: `[{"id", "name", "visible", "count", "active"}]`.
        /// The pen path being drawn as SVG path data in world coordinates, including the
        /// rubber-band segment to the cursor. Empty when no path is open.
        /// The path under the node tool as JSON, in world coordinates:
        /// `{"subs": [{"closed": bool, "a": [[x, y, inX, inY, outX, outY, smooth], ...]}],
        /// "sel": [subpath, index] | null}`. Empty when the node tool has no path.
        #[qproperty(QString, nodes_json, cxx_name = "nodesJson")]
        #[qproperty(bool, node_selected, cxx_name = "nodeSelected")]
        #[qproperty(bool, node_smooth, cxx_name = "nodeSmooth")]
        #[qproperty(QString, pen_svg, cxx_name = "penSvg")]
        /// Its anchors for drawing markers: `[[x, y, inX, inY, outX, outY], ...]` (absolute).
        #[qproperty(QString, pen_anchors, cxx_name = "penAnchors")]
        #[qproperty(bool, pen_closable, cxx_name = "penClosable")]
        /// Text being edited: whether a session is open, and its frame, selection and caret
        /// as SVG path data in world space.
        /// Rectangle corner radius: of the first selected rectangle (else the radius new ones
        /// get), the radius new rectangles get, and whether the selection holds a rectangle.
        #[qproperty(f64, corner_radius, cxx_name = "cornerRadius")]
        /// Pen tool curve mode: plain clicks make smooth anchors with computed handles.
        #[qproperty(bool, pen_curves, cxx_name = "penCurves")]
        #[qproperty(f64, new_corner_radius, cxx_name = "newCornerRadius")]
        #[qproperty(bool, rect_selected, cxx_name = "rectSelected")]
        /// The selected shape's label: -1 when the selection is not one shape that can carry
        /// text, 0 no label yet, 1 inside the shape, 2 along its outline; and for 2 where the
        /// text starts, how far off the outline it sits, and whether it runs the other way.
        #[qproperty(i32, label_mode, cxx_name = "labelMode")]
        // Where the label tool's handles are, as JSON (empty when the selection has no label along an outline).
        #[qproperty(QString, label_handles, cxx_name = "labelHandles")]
        /// A scale drag is editing rectangles or ellipses live (no stretched overlay): their
        /// corner radius and border must keep their size, which a bitmap cannot show.
        #[qproperty(bool, live_resize, cxx_name = "liveResize")]
        /// A group has been entered (double-click): clicks select its members, not the group.
        #[qproperty(bool, in_group, cxx_name = "inGroup")]
        #[qproperty(bool, text_editing, cxx_name = "textEditing")]
        #[qproperty(QString, text_frame, cxx_name = "textFrame")]
        #[qproperty(QString, text_selection, cxx_name = "textSelection")]
        #[qproperty(QString, text_caret, cxx_name = "textCaret")]
        /// The style of the text being edited, else of the selected text, else of new text:
        /// `{family, size, weight, italic, align, lineHeight, letterSpacing}`.
        #[qproperty(QString, text_style, cxx_name = "textStyle")]
        #[qproperty(QString, layers_json, cxx_name = "layersJson")]
        #[qproperty(QString, style_fill, cxx_name = "styleFill")]
        #[qproperty(bool, style_fill_on, cxx_name = "styleFillOn")]
        #[qproperty(QString, style_fill_gradient, cxx_name = "styleFillGradient")]
        #[qproperty(QString, gradient_handles, cxx_name = "gradientHandles")]
        #[qproperty(QString, style_stroke, cxx_name = "styleStroke")]
        // The line type of the first selected shape's stroke (0 solid, 1 dashed, 2 long dashes,
        // 3 dotted, 4 dash and dot, -1 something else), and the one the next shape gets.
        #[qproperty(i32, style_dash, cxx_name = "styleDash")]
        #[qproperty(i32, new_dash, cxx_name = "newDash")]
        // The colours the next shape is drawn with: the last ones picked (on the palette, in the
        // options bar), as "#rrggbb", and whether each is on.
        #[qproperty(QString, new_fill, cxx_name = "newFill")]
        #[qproperty(bool, new_fill_on, cxx_name = "newFillOn")]
        #[qproperty(QString, new_stroke, cxx_name = "newStroke")]
        #[qproperty(bool, new_stroke_on, cxx_name = "newStrokeOn")]
        #[qproperty(bool, style_stroke_on, cxx_name = "styleStrokeOn")]
        #[qproperty(f64, style_stroke_width, cxx_name = "styleStrokeWidth")]
        /// The selection's transparency as the panel shows it: the kind (0 none, 1 flat,
        /// 2 linear, 3 radial), the first and last values and the linear angle, the values as
        /// percentages (0 solid, 100 invisible).
        #[qproperty(i32, transparency_mode, cxx_name = "transparencyMode")]
        #[qproperty(f64, transparency_start, cxx_name = "transparencyStart")]
        #[qproperty(f64, transparency_end, cxx_name = "transparencyEnd")]
        #[qproperty(f64, transparency_angle, cxx_name = "transparencyAngle")]
        /// The selection's shadow as the card shows it: whether there is one, its offset and blur
        /// radius in page pixels and how dark it is, in percent.
        #[qproperty(bool, shadow_on, cxx_name = "shadowOn")]
        #[qproperty(f64, shadow_x, cxx_name = "shadowX")]
        #[qproperty(f64, shadow_y, cxx_name = "shadowY")]
        #[qproperty(f64, shadow_blur, cxx_name = "shadowBlur")]
        #[qproperty(f64, shadow_opacity, cxx_name = "shadowOpacity")]
        #[qproperty(QString, shadow_colour, cxx_name = "shadowColour")]
        /// Whether a shape with a label is selected, and the colour of that label's text (the colour
        /// wheel's Label target).
        #[qproperty(bool, has_label, cxx_name = "hasLabel")]
        #[qproperty(QString, label_colour, cxx_name = "labelColour")]
        #[qproperty(QString, file_path, cxx_name = "filePath")]
        /// The open documents as a JSON array of `{id, name, path, modified}`, in tab order, and the
        /// position of the one being worked on.
        #[qproperty(QString, tabs_json, cxx_name = "tabsJson")]
        #[qproperty(i32, tab_index, cxx_name = "tabIndex")]
        #[qproperty(QString, import_notes, cxx_name = "importNotes")]
        #[qproperty(bool, modified)]
        #[qproperty(bool, snap_grid, cxx_name = "snapGrid")]
        #[qproperty(bool, snap_objects, cxx_name = "snapObjects")]
        #[qproperty(bool, snap_guides, cxx_name = "snapGuides")]
        #[qproperty(bool, show_guides, cxx_name = "showGuides")]
        /// The document's guides as JSON: `[[1, x], [0, y], ...]` (1 = vertical).
        #[qproperty(QString, guides_json, cxx_name = "guidesJson")]
        #[qproperty(f64, grid_step, cxx_name = "gridStep")]
        #[qproperty(bool, has_guide_x, cxx_name = "hasGuideX")]
        #[qproperty(bool, has_guide_y, cxx_name = "hasGuideY")]
        #[qproperty(f64, guide_x, cxx_name = "guideX")]
        #[qproperty(f64, guide_y, cxx_name = "guideY")]
        #[qproperty(f64, mv_dx, cxx_name = "mvDx")]
        #[qproperty(f64, mv_dy, cxx_name = "mvDy")]
        #[qproperty(bool, can_undo, cxx_name = "canUndo")]
        #[qproperty(bool, can_redo, cxx_name = "canRedo")]
        type Backend = super::BackendRust;

        #[qinvokable]
        #[cxx_name = "attachCanvas"]
        unsafe fn attach_canvas(self: Pin<&mut Backend>, canvas: *mut QObject);

        #[qinvokable]
        #[cxx_name = "loadDemo"]
        fn load_demo(self: Pin<&mut Backend>, objects: i32);

        #[qinvokable]
        #[cxx_name = "updateView"]
        fn update_view(
            self: Pin<&mut Backend>,
            width: f64,
            height: f64,
            pan_x: f64,
            pan_y: f64,
            zoom_index: i32,
            dpr: f64,
        );

        #[qinvokable]
        fn pump(self: Pin<&mut Backend>);

        /// Mouse press at a world point. Returns 1 = drag moves the selection,
        /// 2 = shift-click removed an object, 0 = drag draws a rubber band.
        #[qinvokable]
        fn press(self: Pin<&mut Backend>, x: f64, y: f64, tol: f64, shift: bool, ctrl: bool)
            -> i32;

        #[qinvokable]
        fn marquee(
            self: Pin<&mut Backend>,
            x0: f64,
            y0: f64,
            x1: f64,
            y1: f64,
            touch: bool,
            additive: bool,
        );

        #[qinvokable]
        #[cxx_name = "selectAll"]
        fn select_all(self: Pin<&mut Backend>);

        #[qinvokable]
        #[cxx_name = "clearSelection"]
        fn clear_selection(self: Pin<&mut Backend>);

        /// Start dragging the selection: renders it into the overlay layer and
        /// re-renders the tiles underneath without it.
        #[qinvokable]
        #[cxx_name = "beginMove"]
        fn begin_move(self: Pin<&mut Backend>);

        /// Finish the drag, moving the selection by a world-space delta (one undo step).
        #[qinvokable]
        #[cxx_name = "commitMove"]
        fn commit_move(self: Pin<&mut Backend>, dx: f64, dy: f64);

        /// The transform handle under a world point: 0-7 scale (NW N NE E SE S SW W),
        /// 8 rotate, -1 none. `tol` and `gap` are in world units.
        #[qinvokable]
        #[cxx_name = "hitHandle"]
        fn hit_handle(self: &Backend, x: f64, y: f64, tol: f64, gap: f64) -> i32;

        /// During a handle drag (after `beginMove`): set the transform for dragging
        /// `handle` from one world point to another. `flags`: 1 = constrain (keep
        /// proportions, snap rotation), 2 = scale from the centre. Publishes the result
        /// as `xfA`..`xfF`.
        #[qinvokable]
        #[cxx_name = "updateTransform"]
        fn update_transform(
            self: Pin<&mut Backend>,
            handle: i32,
            from_x: f64,
            from_y: f64,
            to_x: f64,
            to_y: f64,
            flags: i32,
        );

        /// Finish a handle drag, applying the current transform (one undo step).
        #[qinvokable]
        #[cxx_name = "commitTransform"]
        fn commit_transform(self: Pin<&mut Backend>);

        /// Shape tool preview: where a drag of `tool` (0 rectangle, 1 ellipse, 2 line)
        /// from one world point to another would land, published as `pvX0`..`pvY1`
        /// (the box for closed shapes, the end points for a line). `flags` as for
        /// `updateTransform`.
        #[qinvokable]
        #[cxx_name = "updatePreview"]
        fn update_preview(
            self: Pin<&mut Backend>,
            tool: i32,
            x0: f64,
            y0: f64,
            x1: f64,
            y1: f64,
            flags: i32,
        );

        /// Create the shape that dragging `tool` from one world point to another
        /// describes, on the active layer, and select it. One undo step.
        #[qinvokable]
        #[cxx_name = "createShape"]
        fn create_shape(
            self: Pin<&mut Backend>,
            tool: i32,
            x0: f64,
            y0: f64,
            x1: f64,
            y1: f64,
            flags: i32,
        );

        /// During a move drag: the world-space drag so far; publishes the snapped
        /// delta as `mvDx`, `mvDy` (and the guides it snapped to). `bypass` skips snapping.
        #[qinvokable]
        #[cxx_name = "updateMove"]
        fn update_move(self: Pin<&mut Backend>, dx: f64, dy: f64, bypass: bool);

        /// Move the selection by a world-space amount as one undo step (arrow keys).
        #[qinvokable]
        fn nudge(self: Pin<&mut Backend>, dx: f64, dy: f64);

        /// World-space bounds of everything in the document (empty if there is nothing).
        #[qinvokable]
        #[cxx_name = "contentBounds"]
        fn content_bounds(self: &Backend) -> QRectF;

        /// Properties panel: set the fill colour ("#RRGGBB" or "#AARRGGBB") of the
        /// selection, or remove the fill (`on` false). Edits made in a row (a colour
        /// slider drag) undo as one step.
        #[qinvokable]
        #[cxx_name = "setFill"]
        fn set_fill(self: Pin<&mut Backend>, color: &QString, on: bool);

        /// Start and end a live colour preview: the `setFill` / `setStroke` calls between them
        /// are one undo step of their own.
        #[qinvokable]
        #[cxx_name = "sealPreview"]
        fn seal_preview(self: Pin<&mut Backend>);

        /// Take the previewed colour back, leaving no undo or redo step.
        #[qinvokable]
        #[cxx_name = "revertPreview"]
        fn revert_preview(self: Pin<&mut Backend>, stroke: bool);

        /// Take back a previewed gradient, leaving no undo or redo step.
        #[qinvokable]
        #[cxx_name = "revertGradientPreview"]
        fn revert_gradient_preview(self: Pin<&mut Backend>);

        /// Where the undo history is now, for `discardTo` to come back to.
        #[qinvokable]
        #[cxx_name = "historyMark"]
        fn history_mark(self: Pin<&mut Backend>) -> i32;

        /// Undo back to a `historyMark` and forget what was undone.
        #[qinvokable]
        #[cxx_name = "discardTo"]
        fn discard_to(self: Pin<&mut Backend>, mark: i32);

        /// Give the selection a gradient fill, each shape's geometry following its own box.
        /// `kind` is 1 for linear and 2 for radial; `angle` is in degrees (linear only; 0 runs
        /// left to right, 90 top to bottom); `stops` is a JSON array of `{"o": 0..1, "c": "#rrggbb"}`
        /// (or `#aarrggbb`). With `merge` true, edits in a row (a stop being dragged) undo as one
        /// step; otherwise the edit is a step of its own. `styleFillGradient` holds the same JSON
        /// shape as `{"kind", "angle", "stops"}` while the first selected shape has a gradient.
        /// The gradient tool. `gradientPress` at a world point: grabs a handle of the selected
        /// shape's gradient (a click on its line first adds a stop there), else selects the shape
        /// under the point and readies a new gradient drag. Returns 1 for a handle, 2 for a new
        /// gradient, 0 for nothing. `gradientDrag` follows the pointer (`flags`: 1 Shift snaps the
        /// direction to 45 degrees, 2 Alt makes a new gradient radial); `gradientRelease` ends it.
        /// `gradientHandles` holds the handles' world positions as JSON while there is something to show.
        #[qinvokable]
        #[cxx_name = "gradientPress"]
        fn gradient_press(self: Pin<&mut Backend>, x: f64, y: f64, tol: f64) -> i32;

        #[qinvokable]
        #[cxx_name = "gradientDrag"]
        fn gradient_drag(self: Pin<&mut Backend>, x: f64, y: f64, flags: i32);

        #[qinvokable]
        #[cxx_name = "gradientRelease"]
        fn gradient_release(self: Pin<&mut Backend>);

        #[qinvokable]
        #[cxx_name = "setFillGradient"]
        fn set_fill_gradient(
            self: Pin<&mut Backend>,
            kind: i32,
            angle: f64,
            stops: &QString,
            merge: bool,
        );

        #[qinvokable]
        #[cxx_name = "setStroke"]
        fn set_stroke(self: Pin<&mut Backend>, color: &QString, on: bool);

        #[qinvokable]
        #[cxx_name = "setStrokeWidth"]
        fn set_stroke_width(self: Pin<&mut Backend>, width: f64);

        /// The line type of the selection's strokes, and of the next shape's: 0 solid, 1 dashed,
        /// 2 long dashes, 3 dotted, 4 dash and dot. Other values change nothing.
        #[qinvokable]
        #[cxx_name = "setStrokeDash"]
        fn set_stroke_dash(self: Pin<&mut Backend>, kind: i32);

        /// Transparency of the selected shapes. `applyTransparencyMode` takes 0 none, 1 flat,
        /// 2 linear, 3 radial and keeps what carries over; the others set one value, in percent,
        /// on each shape (a slider drag is one undo step). `swapTransparency` exchanges a
        /// gradient's start and end.
        #[qinvokable]
        #[cxx_name = "applyTransparencyMode"]
        fn set_transparency_mode_to(self: Pin<&mut Backend>, mode: i32);

        #[qinvokable]
        #[cxx_name = "applyTransparencyStart"]
        fn set_transparency_start_to(self: Pin<&mut Backend>, percent: f64);

        #[qinvokable]
        #[cxx_name = "applyTransparencyEnd"]
        fn set_transparency_end_to(self: Pin<&mut Backend>, percent: f64);

        #[qinvokable]
        #[cxx_name = "applyTransparencyAngle"]
        fn set_transparency_angle_to(self: Pin<&mut Backend>, degrees: f64);

        #[qinvokable]
        #[cxx_name = "swapTransparency"]
        fn swap_transparency(self: Pin<&mut Backend>);

        /// Shadow of the selected shapes: `applyShadowOn` switches it on (a soft default) or off,
        /// the others set one value on each shape that has one (a drag is one undo step).
        #[qinvokable]
        #[cxx_name = "applyShadowOn"]
        fn set_shadow_on_to(self: Pin<&mut Backend>, on: bool);

        #[qinvokable]
        #[cxx_name = "applyShadowX"]
        fn set_shadow_x_to(self: Pin<&mut Backend>, v: f64);

        #[qinvokable]
        #[cxx_name = "applyShadowY"]
        fn set_shadow_y_to(self: Pin<&mut Backend>, v: f64);

        #[qinvokable]
        #[cxx_name = "applyShadowBlur"]
        fn set_shadow_blur_to(self: Pin<&mut Backend>, v: f64);

        #[qinvokable]
        #[cxx_name = "applyShadowOpacity"]
        fn set_shadow_opacity_to(self: Pin<&mut Backend>, percent: f64);

        /// The shadow's offset in one go (what the Shadow tool's handle sets: the handle's distance
        /// and direction from the shape), making a shadow if there is none.
        #[qinvokable]
        #[cxx_name = "applyShadowOffset"]
        fn set_shadow_offset_to(self: Pin<&mut Backend>, dx: f64, dy: f64);

        /// The shadow's colour (the colour wheel in its shadow mode); `on` false takes the shadow
        /// away. It keeps how dark the shadow is. `revertShadowPreview` takes a previewed colour back.
        #[qinvokable]
        #[cxx_name = "applyShadowColour"]
        fn set_shadow_colour_to(self: Pin<&mut Backend>, color: &QString, on: bool);

        #[qinvokable]
        #[cxx_name = "revertShadowPreview"]
        fn revert_shadow_preview(self: Pin<&mut Backend>);

        /// The colour of the text of the labels of the selected shapes, all of it (the colour wheel in
        /// its Label mode). `revertLabelPreview` takes a previewed colour back.
        #[qinvokable]
        #[cxx_name = "applyLabelColour"]
        fn set_label_colour_to(self: Pin<&mut Backend>, color: &QString);

        #[qinvokable]
        #[cxx_name = "revertLabelPreview"]
        fn revert_label_preview(self: Pin<&mut Backend>);

        /// The Shadow tool: a press on the handle starts moving the shadow (true); a press on a
        /// shape selects it, and one on the empty page deselects (false).
        #[qinvokable]
        #[cxx_name = "shadowToolPress"]
        fn shadow_tool_press(self: Pin<&mut Backend>, x: f64, y: f64, tol: f64) -> bool;

        /// Move the handle to the world point: the shadow's offset is its distance and direction
        /// from the shape's centre.
        #[qinvokable]
        #[cxx_name = "shadowHandleDrag"]
        fn shadow_handle_drag(self: Pin<&mut Backend>, x: f64, y: f64);

        #[qinvokable]
        #[cxx_name = "shadowHandleRelease"]
        fn shadow_handle_release(self: Pin<&mut Backend>);

        /// Pen tool. `penPress` adds an anchor (or closes the path when `x, y` is on the
        /// first anchor, returning true when that finished it); `penDrag` pulls out the
        /// new anchor's handles; `penRelease` ends the drag; `penHover` moves the
        /// rubber-band preview; `penFinish` commits an open path; `penCancel` discards it;
        /// `penBackspace` removes the last anchor. `flags` are the usual modifier bits: Alt flips
        /// curve mode for this one point (smooth with Curves off, a corner with it on).
        #[qinvokable]
        #[cxx_name = "penPress"]
        fn pen_press(self: Pin<&mut Backend>, x: f64, y: f64, tol: f64, flags: i32) -> bool;

        #[qinvokable]
        #[cxx_name = "penDrag"]
        fn pen_drag(self: Pin<&mut Backend>, x: f64, y: f64);

        #[qinvokable]
        #[cxx_name = "penRelease"]
        fn pen_release(self: Pin<&mut Backend>);

        #[qinvokable]
        #[cxx_name = "penHover"]
        fn pen_hover(self: Pin<&mut Backend>, x: f64, y: f64, tol: f64);

        #[qinvokable]
        #[cxx_name = "penFinish"]
        fn pen_finish(self: Pin<&mut Backend>);

        #[qinvokable]
        #[cxx_name = "penCancel"]
        fn pen_cancel(self: Pin<&mut Backend>);

        #[qinvokable]
        #[cxx_name = "penBackspace"]
        fn pen_backspace(self: Pin<&mut Backend>);

        /// Combine the selected shapes into one: 0 union, 1 subtract (the bottom shape minus
        /// the others), 2 intersect, 3 exclude. Returns 0 on success, 1 if fewer than two
        /// shapes are selected, 2 if nothing would be left, 3 for anything else (the
        /// document is untouched in every failure).
        #[qinvokable]
        #[cxx_name = "booleanOp"]
        fn boolean_op(self: Pin<&mut Backend>, op: i32) -> i32;

        /// Group the selected objects (a new group takes the topmost one's place, nothing
        /// moves on the page) and select the group. Returns 0 on success, 1 if there is
        /// nothing to group (fewer than two objects, or they already are one group's contents),
        /// 3 for anything else.
        #[qinvokable]
        #[cxx_name = "groupSelection"]
        fn group_selection(self: Pin<&mut Backend>) -> i32;

        /// Dissolve the selected groups, selecting their members. Groups with a clipping
        /// outline are left alone. Returns 0 on success, 1 if there is no group to dissolve.
        #[qinvokable]
        #[cxx_name = "ungroupSelection"]
        fn ungroup_selection(self: Pin<&mut Backend>) -> i32;
        /// Ungroup, and every group inside the groups too. 0 done, 1 nothing to do, 2 failed.
        #[qinvokable]
        #[cxx_name = "ungroupAllLevels"]
        fn ungroup_all_levels(self: Pin<&mut Backend>) -> i32;
        /// Make the selection a non-editable (locked) group. 0 done, 1 nothing to do (select two
        /// or more objects, or one group), 3 failed.
        #[qinvokable]
        #[cxx_name = "lockSelection"]
        fn lock_selection(self: Pin<&mut Backend>) -> i32;
        /// Unlock every locked group on the current page. 0 done, 1 nothing was locked.
        #[qinvokable]
        #[cxx_name = "unlockPage"]
        fn unlock_page(self: Pin<&mut Backend>) -> i32;
        /// Double-click at a point: enter the group there (its members become directly
        /// selectable), or on empty canvas inside a group, leave one level. True if either happened.
        #[qinvokable]
        #[cxx_name = "enterGroupAt"]
        fn enter_group_at(self: Pin<&mut Backend>, x: f64, y: f64, tol: f64) -> bool;
        /// Leave the entered group (one level). True if there was one.
        #[qinvokable]
        #[cxx_name = "leaveGroup"]
        fn leave_group(self: Pin<&mut Backend>) -> bool;

        /// Restack the selection: 0 to front, 1 forward one step, 2 backward one step, 3 to back.
        /// Returns 0 on success, 1 if it is already there (or nothing arrangeable is selected),
        /// 3 for anything else.
        #[qinvokable]
        fn arrange(self: Pin<&mut Backend>, how: i32) -> i32;
        /// The selected objects' boxes in world space, as a JSON array of `[x0, y0, x1, y1]`
        /// (in selection order). For tests and tooling.
        #[qinvokable]
        #[cxx_name = "selectedBoxes"]
        fn selected_boxes(self: &Backend) -> QString;
        /// Align the selection: how is 0 left, 1 centre, 2 right, 3 top, 4 middle, 5 bottom. It
        /// aligns to the selection's own extent, or to the page when `to_page` is set or only one
        /// object is selected. Returns 0 on success, 1 if nothing moves, 3 for anything else.
        #[qinvokable]
        #[cxx_name = "alignSelection"]
        fn align_selection(self: Pin<&mut Backend>, how: i32, to_page: bool) -> i32;
        /// Spread three or more selected objects evenly: 0 equal distance between centres
        /// horizontally, 1 the same vertically, 2 equal space between horizontally, 3 vertically.
        /// Returns 0 on success, 1 if nothing moves (fewer than three, or already even), 3 otherwise.
        #[qinvokable]
        #[cxx_name = "distributeSelection"]
        fn distribute_selection(self: Pin<&mut Backend>, how: i32) -> i32;

        /// Reverse the direction of the selected paths. Returns 0 on success, 1 if no path
        /// is selected, 3 for anything else.
        #[qinvokable]
        #[cxx_name = "reversePaths"]
        fn reverse_paths(self: Pin<&mut Backend>) -> i32;

        /// Turn the selected rectangles and ellipses into paths. Same return codes.
        #[qinvokable]
        #[cxx_name = "objectsToPaths"]
        fn objects_to_paths(self: Pin<&mut Backend>) -> i32;

        /// Join the selected open paths into one (one path closes itself). Returns 0 on
        /// success, 1 if the selection is not made of open paths, 3 for anything else.
        #[qinvokable]
        #[cxx_name = "joinPaths"]
        fn join_paths(self: Pin<&mut Backend>) -> i32;

        /// Node tool: cut the path at the selected anchor. Returns 0 on success, 1 if no
        /// anchor is selected or it is an end of an open path, 3 for anything else.
        #[qinvokable]
        #[cxx_name = "breakAtNode"]
        fn break_at_node(self: Pin<&mut Backend>) -> i32;

        /// Node tool. `nodePress` returns what it grabbed: 1 an anchor, 2 a handle, 3 a new
        /// anchor inserted on a segment (Alt held in `flags`), 4 a path selected for
        /// editing, 0 nothing. `nodeDrag` then moves the grabbed anchor or handle (Alt in
        /// `flags` drags one handle of a smooth anchor on its own); `nodeRelease` ends it.
        #[qinvokable]
        #[cxx_name = "nodePress"]
        fn node_press(self: Pin<&mut Backend>, x: f64, y: f64, tol: f64, flags: i32) -> i32;

        #[qinvokable]
        #[cxx_name = "nodeDrag"]
        fn node_drag(self: Pin<&mut Backend>, x: f64, y: f64, flags: i32);

        #[qinvokable]
        #[cxx_name = "nodeRelease"]
        fn node_release(self: Pin<&mut Backend>);

        /// Delete the selected anchor.
        #[qinvokable]
        #[cxx_name = "nodeDelete"]
        fn node_delete(self: Pin<&mut Backend>);

        /// Turn the selected anchor from smooth to corner or back.
        #[qinvokable]
        #[cxx_name = "nodeToggleSmooth"]
        fn node_toggle_smooth(self: Pin<&mut Backend>);

        /// Leave node editing (the node tool was deselected).
        #[qinvokable]
        #[cxx_name = "nodeExit"]
        fn node_exit(self: Pin<&mut Backend>);

        /// The node tool was chosen: if one path is selected, edit its nodes right away.
        #[qinvokable]
        #[cxx_name = "nodeEnter"]
        fn node_enter(self: Pin<&mut Backend>);

        /// Node tool, double-click: add an anchor on the edited path's line at this point and
        /// select it. Returns 1 if added, 0 if the point is not on the line (or is on an
        /// existing anchor or handle).
        #[qinvokable]
        #[cxx_name = "nodeAddAt"]
        fn node_add_at(self: Pin<&mut Backend>, x: f64, y: f64, tol: f64) -> i32;

        /// Node tool, right-click: what is under the point. Returns 1 for an anchor (now
        /// selected), 2 for a point on the path's line, 0 for anything else.
        #[qinvokable]
        #[cxx_name = "nodeContext"]
        fn node_context(self: Pin<&mut Backend>, x: f64, y: f64, tol: f64) -> i32;

        /// Add an anchor on the line at this point and cut the path there, as `nodeAddAt`
        /// followed by `breakAtNode`. Returns 0 on success, 1 if the point is not on the line.
        #[qinvokable]
        #[cxx_name = "nodeBreakAt"]
        fn node_break_at(self: Pin<&mut Backend>, x: f64, y: f64, tol: f64) -> i32;

        /// Text tool, mouse down. Returns 1 when it landed on text (now being edited, caret
        /// placed) and 2 when it starts new text (finished by `textEnd`).
        #[qinvokable]
        #[cxx_name = "textPress"]
        fn text_press(self: Pin<&mut Backend>, x: f64, y: f64, tol: f64, flags: i32) -> i32;

        /// Text tool, mouse moved with the button down: extends the selection, or sizes the
        /// box of new area text.
        #[qinvokable]
        #[cxx_name = "textDrag"]
        fn text_drag(self: Pin<&mut Backend>, x: f64, y: f64);

        /// Text tool, mouse up after `textPress` returned 2. A drag makes area text of that
        /// width, a click point text at the click.
        #[qinvokable]
        #[cxx_name = "textEnd"]
        fn text_end(self: Pin<&mut Backend>, x: f64, y: f64, dragged: bool);

        /// Start editing the text object at a point (a double click). False if none is there.
        #[qinvokable]
        #[cxx_name = "textBeginAt"]
        fn text_begin_at(self: Pin<&mut Backend>, x: f64, y: f64, tol: f64) -> bool;
        /// Put the selected shape's label inside it (1) or along its outline (2); with no label
        /// yet, start one that way.
        #[qinvokable]
        #[cxx_name = "applyLabelMode"]
        fn apply_label_mode(self: Pin<&mut Backend>, mode: i32);
        /// The label tool was picked: with one shape selected that can carry text, put its label
        /// along the outline and start editing it (1); otherwise 0 and the caller draws a curve.
        #[qinvokable]
        #[cxx_name = "labelToolEnter"]
        fn label_tool_enter(self: Pin<&mut Backend>) -> i32;
        /// A click with the label tool: 1 placed the caret in the label being edited, 2 began a
        /// label along the outline of the shape under the pointer, 0 nothing there (draw a curve).
        #[qinvokable]
        #[cxx_name = "labelToolPress"]
        fn label_tool_press(self: Pin<&mut Backend>, x: f64, y: f64, tol: f64, flags: i32) -> i32;
        /// The next finished pen path is an invisible line for text to follow, and gets a label.
        #[qinvokable]
        #[cxx_name = "penForLabel"]
        fn pen_for_label(self: Pin<&mut Backend>, on: bool);
        /// Grab a label handle (0 where the text starts, 1 how far off the line it sits).
        #[qinvokable]
        #[cxx_name = "labelHandlePress"]
        fn label_handle_press(self: Pin<&mut Backend>, which: i32, x: f64, y: f64) -> bool;
        /// Drag the grabbed handle to a point; `gap` is how far (in world units) the offset
        /// handle is drawn beyond the text's line.
        #[qinvokable]
        #[cxx_name = "labelHandleDrag"]
        fn label_handle_drag(self: Pin<&mut Backend>, x: f64, y: f64, gap: f64);
        #[qinvokable]
        #[cxx_name = "labelHandleRelease"]
        fn label_handle_release(self: Pin<&mut Backend>);
        /// Run the label the other way along its outline, keeping its place on it.
        #[qinvokable]
        #[cxx_name = "labelFlip"]
        fn label_flip(self: Pin<&mut Backend>);

        /// Place the text along the selected shape's outline against the shape: 0 left (the
        /// outline's leftmost point, text starting there), 1 centre (the middle of the top, text
        /// centred there), 2 right (the rightmost point, text ending there). 0 done, 1 already
        /// there, 3 could not.
        #[qinvokable]
        #[cxx_name = "labelAlign"]
        fn label_align(self: Pin<&mut Backend>, how: i32) -> i32;
        /// Write text on the one selected shape: its label, made or edited. True if editing began.
        #[qinvokable]
        #[cxx_name = "labelSelected"]
        fn label_selected(self: Pin<&mut Backend>) -> bool;

        /// A key for the text being edited. `kind`: 0 insert `text`, 1 backspace, 2 delete,
        /// 3 left, 4 right, 5 word left, 6 word right, 7 up, 8 down, 9 line start, 10 line
        /// end, 11 text start, 12 text end, 13 enter, 14 select all, 15 finish. `flags`: 1 =
        /// Shift (extend the selection).
        #[qinvokable]
        #[cxx_name = "textKey"]
        fn text_key(self: Pin<&mut Backend>, kind: i32, text: &QString, flags: i32) -> bool;

        /// The selected characters of the text being edited.
        #[qinvokable]
        #[cxx_name = "textSelectedText"]
        fn text_selected_text(self: &Backend) -> QString;

        /// Whether all of the edited text is selected (or nothing is being edited).
        #[qinvokable]
        #[cxx_name = "textWholeSelected"]
        fn text_whole_selected(self: &Backend) -> bool;

        /// Close the editing session.
        #[qinvokable]
        #[cxx_name = "textExit"]
        fn text_exit(self: Pin<&mut Backend>);

        /// Change the style of the text being edited, else of the selected text, and the
        /// style new text starts with. `json` holds only the fields to change.
        #[qinvokable]
        #[cxx_name = "textSetStyle"]
        fn text_set_style(self: Pin<&mut Backend>, json: &QString);

        /// Round the corners of the selected rectangles, and of rectangles drawn from now on.
        /// Resize the selection so what it draws (without strokes) is `w` by `h`, keeping its
        /// top-left corner. One undo step; a bad size changes nothing. Returns false if nothing
        /// was changed (so the caller can put the old numbers back in its boxes).
        #[qinvokable]
        #[cxx_name = "applySelectionSize"]
        fn apply_selection_size(self: Pin<&mut Backend>, w: f64, h: f64) -> bool;
        #[qinvokable]
        #[cxx_name = "applySelectionAngle"]
        fn apply_selection_angle(self: Pin<&mut Backend>, degrees: f64) -> bool;

        #[qinvokable]
        #[cxx_name = "applyCornerRadius"]
        fn apply_corner_radius(self: Pin<&mut Backend>, radius: f64);

        /// Where the selected rectangle's corner-radius handle is, as `[x, y]` in world space
        /// (`""` when the selection is not exactly one rectangle, or it is too small on
        /// screen). `scale` is screen pixels per world unit.
        #[qinvokable]
        #[cxx_name = "radiusHandle"]
        fn radius_handle(self: &Backend, scale: f64) -> QString;

        /// Is world point (x, y) on the radius handle?
        #[qinvokable]
        #[cxx_name = "radiusHandleHit"]
        fn radius_handle_hit(self: &Backend, x: f64, y: f64, scale: f64) -> bool;

        /// Start, continue and end a drag of the radius handle. The drag is one undo step.
        #[qinvokable]
        #[cxx_name = "radiusBegin"]
        fn radius_begin(self: Pin<&mut Backend>);

        #[qinvokable]
        #[cxx_name = "radiusDrag"]
        fn radius_drag(self: Pin<&mut Backend>, x: f64, y: f64, scale: f64);

        #[qinvokable]
        #[cxx_name = "radiusEnd"]
        fn radius_end(self: Pin<&mut Backend>);

        /// Installed font families, as a JSON array of names.
        #[qinvokable]
        #[cxx_name = "fontFamilies"]
        fn font_families(self: &Backend) -> QString;

        #[qinvokable]
        #[cxx_name = "shippedFontCount"]
        fn shipped_font_count(self: &Backend) -> i32;

        /// Add an empty layer on top and make it the layer new shapes go on.
        #[qinvokable]
        #[cxx_name = "addLayer"]
        fn add_layer(self: Pin<&mut Backend>);

        /// Delete a layer and everything on it (the last layer can't be deleted).
        #[qinvokable]
        #[cxx_name = "deleteLayer"]
        fn delete_layer(self: Pin<&mut Backend>, id: i64);

        #[qinvokable]
        #[cxx_name = "setLayerVisible"]
        fn set_layer_visible(self: Pin<&mut Backend>, id: i64, visible: bool);

        #[qinvokable]
        #[cxx_name = "renameLayer"]
        fn rename_layer(self: Pin<&mut Backend>, id: i64, name: &QString);

        /// Move a layer up (`delta` > 0) or down in the paint order.
        #[qinvokable]
        #[cxx_name = "moveLayer"]
        fn move_layer(self: Pin<&mut Backend>, id: i64, delta: i32);

        /// Choose the layer new shapes are drawn on.
        #[qinvokable]
        #[cxx_name = "setActiveLayer"]
        fn set_active_layer(self: Pin<&mut Backend>, id: i64);

        /// Start an empty document in a new tab (in this one if it is still untouched).
        #[qinvokable]
        #[cxx_name = "newDocument"]
        fn new_document(self: Pin<&mut Backend>);
        /// Work on the document in tab `index`. Each tab keeps its own undo history, selection,
        /// page and file name; the caller keeps the view (zoom and pan).
        #[qinvokable]
        #[cxx_name = "switchTab"]
        fn switch_tab(self: Pin<&mut Backend>, index: i32);
        /// Close tab `index`, throwing away its unsaved changes (the caller has asked about
        /// them). Closing the only tab leaves an empty document.
        #[qinvokable]
        #[cxx_name = "closeTab"]
        fn close_tab(self: Pin<&mut Backend>, index: i32);
        /// Set the page size (`width` by `height`, in the unit with index `unit`) as one undo step.
        #[qinvokable]
        #[cxx_name = "setPage"]
        fn set_page(self: Pin<&mut Backend>, width: f64, height: f64, unit: i32);
        /// Work on page `i` (counting from 0): what Align to Page, the rulers, Fit Page and the
        /// export of "the page" refer to. The view does not move.
        #[qinvokable]
        #[cxx_name = "goToPage"]
        fn go_to_page(self: Pin<&mut Backend>, index: i32);
        /// What is on each page, as a JSON array (one entry per page) of `[x, y, w, h]` boxes of its
        /// objects, relative to the page's top-left corner. For tests and tooling.
        #[qinvokable]
        #[cxx_name = "pageContents"]
        fn page_contents(self: &Backend) -> QString;
        /// A new empty page after the current one, which becomes the current page. Returns 0, or
        /// 1 if it could not be added.
        #[qinvokable]
        #[cxx_name = "addPage"]
        fn add_page(self: Pin<&mut Backend>) -> i32;
        /// A copy of the current page with its objects, after it; the copy becomes current.
        /// The document's template designs as a JSON array of `{name, image}` (`image` a PNG data
        /// URL, `width` pixels wide; empty without a template), and the one the current page
        /// carries (-1 for none).
        #[qinvokable]
        #[cxx_name = "templateDesigns"]
        fn template_designs(self: Pin<&mut Backend>, width: i32) -> QString;
        /// The same for a `.pptx` file that is about to be imported (`error: ...` if it cannot be
        /// read). Pictures are kept in memory per file content and size, never saved.
        #[qinvokable]
        #[cxx_name = "pptxDesigns"]
        fn pptx_designs(self: Pin<&mut Backend>, path: &QString, width: i32) -> QString;
        #[qinvokable]
        #[cxx_name = "pageDesign"]
        fn page_design(self: &Backend) -> i32;
        /// Put template design `index` on the current page. 0 done, 1 failed.
        #[qinvokable]
        #[cxx_name = "setPageDesign"]
        fn set_page_design(self: Pin<&mut Backend>, index: i32) -> i32;
        #[qinvokable]
        #[cxx_name = "duplicatePage"]
        fn duplicate_page(self: Pin<&mut Backend>) -> i32;
        /// Remove the current page and the objects on it. The last page cannot be removed (the
        /// result is 1).
        #[qinvokable]
        #[cxx_name = "deletePage"]
        fn delete_page(self: Pin<&mut Backend>) -> i32;
        /// Move the current page `by` places along (negative: back), with its objects.
        #[qinvokable]
        #[cxx_name = "movePage"]
        fn move_page(self: Pin<&mut Backend>, by: i32) -> i32;
        /// Document pixels in one of unit `unit`, and its label ("mm").
        #[qinvokable]
        #[cxx_name = "unitPx"]
        fn unit_px(self: &Backend, unit: i32) -> f64;
        #[qinvokable]
        #[cxx_name = "unitLabel"]
        fn unit_label(self: &Backend, unit: i32) -> QString;
        /// The five solid colours most used by the document's shapes (fills and strokes), most used
        /// first, as a JSON array of "#rrggbb" (or "#aarrggbb") strings.
        #[qinvokable]
        #[cxx_name = "documentColors"]
        fn document_colors(self: &Backend) -> QString;
        /// Whether to start with the 10,000-object demo (the self-test and the screenshot hooks).
        #[qinvokable]
        #[cxx_name = "demoRequested"]
        fn demo_requested(self: &Backend) -> bool;
        /// The outline of preset shape tool `tool` (10 and up) filling a `w` by `h` box from (0, 0),
        /// as SVG path data; empty for any other tool. Used for the preview while dragging.
        #[qinvokable]
        #[cxx_name = "presetPath"]
        fn preset_path(self: &Backend, tool: i32, w: f64, h: f64) -> QString;
        /// Whether `OXIMAROON_LOG_WHEEL` is set: every wheel and scroll event the canvas receives is
        /// then printed (angle and pixel deltas, phase, device), to see what a touchpad sends.
        #[qinvokable]
        #[cxx_name = "logWheel"]
        fn log_wheel(self: &Backend) -> bool;

        /// Write a recovery snapshot if the document changed since the last one (and remove the
        /// snapshot when nothing is unsaved). Unless `force`, it waits until the last edit is a
        /// second old, so it never lands in the middle of a drag. Returns whether it wrote one.
        #[qinvokable]
        fn autosave(self: Pin<&mut Backend>, force: bool) -> bool;
        /// Snapshots left by sessions that died, newest first, as a JSON array of
        /// `{id, name, path, savedAt, bytes}`.
        #[qinvokable]
        #[cxx_name = "recoveryEntries"]
        fn recovery_entries(self: &Backend) -> QString;
        /// Replace the document with a snapshot, marked as unsaved, and delete the snapshot.
        /// Returns an error message, or an empty string on success.
        #[qinvokable]
        #[cxx_name = "restoreRecovery"]
        fn restore_recovery(self: Pin<&mut Backend>, id: &QString) -> QString;
        /// Delete one snapshot of a dead session.
        #[qinvokable]
        #[cxx_name = "discardRecovery"]
        fn discard_recovery(self: &Backend, id: &QString);
        /// Keep the open documents for the next start (a clean exit): a snapshot for each one with
        /// unsaved changes and a record of the tabs in order. Returns false when that could not be
        /// done, so the caller should ask about unsaved work instead.
        #[qinvokable]
        #[cxx_name = "saveSession"]
        fn save_session(self: Pin<&mut Backend>) -> bool;
        /// Bring back the tabs a session left when it ended cleanly, in their order, in front of
        /// nothing else (an untouched empty document is replaced). Returns how many were opened.
        #[qinvokable]
        #[cxx_name = "restoreSession"]
        fn restore_session(self: Pin<&mut Backend>) -> i32;
        /// Remove all of this session's snapshots (a clean exit that keeps nothing).
        #[qinvokable]
        #[cxx_name = "clearRecovery"]
        fn clear_recovery(self: Pin<&mut Backend>);

        /// Open a document file. Returns an error message, or an empty string on success.
        #[qinvokable]
        #[cxx_name = "openFile"]
        fn open_file(self: Pin<&mut Backend>, path: &QString) -> QString;

        /// Save the document to `path`. Returns an error message, or an empty string on success.
        #[qinvokable]
        #[cxx_name = "saveFile"]
        fn save_file(self: Pin<&mut Backend>, path: &QString) -> QString;

        /// Snapshot the selection for the clipboard. Returns how many top-level objects it
        /// holds (0 = nothing to copy). `cut` makes the next paste land in place.
        #[qinvokable]
        #[cxx_name = "prepareCopy"]
        fn prepare_copy(self: Pin<&mut Backend>, cut: bool) -> i32;

        /// The prepared snapshot in each clipboard format: Oximaroon's own (JSON), SVG, and a
        /// base64 PNG. SVG and PNG are empty when the snapshot is too big to be worth it.
        #[qinvokable]
        #[cxx_name = "clipNative"]
        fn clip_native(self: &Backend) -> QString;
        #[qinvokable]
        #[cxx_name = "clipSvg"]
        fn clip_svg(self: &Backend) -> QString;
        #[qinvokable]
        #[cxx_name = "clipPng"]
        fn clip_png(self: &Backend) -> QString;

        /// Paste Oximaroon objects (the clipboard's JSON) on top of the active layer, selected.
        /// Plain pastes step 10 units down and right each time; `in_place` does not move them.
        /// Returns an error message or "".
        #[qinvokable]
        fn paste(self: Pin<&mut Backend>, native: &QString, in_place: bool) -> QString;

        /// Paste SVG text like File > Import SVG. Returns an error message or "".
        #[qinvokable]
        #[cxx_name = "pasteSvg"]
        fn paste_svg(self: Pin<&mut Backend>, svg: &QString) -> QString;

        /// Duplicate the selection, 10 units down and right, next to the original.
        #[qinvokable]
        fn duplicate(self: Pin<&mut Backend>) -> i32;

        /// Import an SVG file as a group at the centre of the view, on the active layer.
        /// Returns an error message, or an empty string on success. `importNotes` then holds
        /// what could not be imported exactly (one per line, empty if all was reproduced).
        #[qinvokable]
        #[cxx_name = "importSvg"]
        fn import_svg(self: Pin<&mut Backend>, path: &QString) -> QString;

        /// The guide within `tol` world units of the point (`x`, `y`) (the nearest of them), or -1.
        #[qinvokable]
        #[cxx_name = "guideNear"]
        fn guide_near(self: &Backend, x: f64, y: f64, tol: f64) -> i32;

        /// Start dragging a new guide (`vertical`: x = pos, else y = pos) out of a ruler; it
        /// follows `guideMove`. Returns its index.
        #[qinvokable]
        #[cxx_name = "guideNew"]
        fn guide_new(self: Pin<&mut Backend>, vertical: bool, pos: f64) -> i32;

        /// Start dragging the existing guide `index`.
        #[qinvokable]
        #[cxx_name = "guideGrab"]
        fn guide_grab(self: Pin<&mut Backend>, index: i32) -> bool;

        /// Move the guide being dragged to world position `pos` along its axis, snapped to the grid
        /// and objects unless `bypass`.
        #[qinvokable]
        #[cxx_name = "guideMove"]
        fn guide_move(self: Pin<&mut Backend>, pos: f64, bypass: bool);

        /// Finish the drag. With `remove` the guide is deleted (dropped back on the ruler); a new
        /// guide that is removed leaves no trace in the history.
        #[qinvokable]
        #[cxx_name = "guideEnd"]
        fn guide_end(self: Pin<&mut Backend>, remove: bool);

        /// Delete every guide, as one undo step.
        #[qinvokable]
        #[cxx_name = "deleteAllGuides"]
        fn delete_all_guides(self: Pin<&mut Backend>);

        /// Place a PNG or JPEG file as a picture at the centre of the view, shrunk to fit the
        /// page if it is bigger. Returns an error message, or an empty string on success.
        #[qinvokable]
        #[cxx_name = "placeImage"]
        fn place_image(self: Pin<&mut Backend>, path: &QString) -> QString;

        /// Place a PNG or JPEG file with its middle at the document point (`x`, `y`).
        #[qinvokable]
        #[cxx_name = "placeImageAt"]
        fn place_image_at(self: Pin<&mut Backend>, path: &QString, x: f64, y: f64) -> QString;

        /// Place the picture in `data` (a PNG or JPEG, base64) with its middle at the document
        /// point (`x`, `y`) when `at_point`, else at the centre of the view.
        #[qinvokable]
        #[cxx_name = "placeImageData"]
        fn place_image_data(
            self: Pin<&mut Backend>,
            data: &QString,
            name: &QString,
            at_point: bool,
            x: f64,
            y: f64,
        ) -> QString;

        /// List the pages of a PDF: one "W x H" line (document pixels) per page, or a line
        /// starting with "error:" if the file cannot be read.
        #[qinvokable]
        #[cxx_name = "pdfPageInfo"]
        fn pdf_page_info(self: Pin<&mut Backend>, path: &QString) -> QString;

        /// Import pages of a PDF as one group at the centre of the view. `pages` is a
        /// comma-separated list of 1-based page numbers (empty = the first). With `text`, text
        /// the PDF gives characters for becomes text objects in the default font instead of
        /// outlines (lines that sit like a paragraph become one wrapping text). Returns an error
        /// message or an empty string; `importNotes` then holds what could not be imported.
        #[qinvokable]
        #[cxx_name = "importPdf"]
        fn import_pdf(
            self: Pin<&mut Backend>,
            path: &QString,
            pages: &QString,
            text: bool,
        ) -> QString;

        /// Import a low-fidelity, editable preview of layout `layout_index` (0-based, in the
        /// order `pptxLayoutInfo` lists) from a .pptx template: a page-sized background plus
        /// one outlined rectangle per placeholder (title, body, picture, ...), as one group
        /// at the centre of the view. This is not a rendering of the template's actual look;
        /// it is a stand-in for the layout's structure to build a slide against. Returns an
        /// error message, or an empty string on success.
        #[qinvokable]
        #[cxx_name = "importPptxLayout"]
        fn import_pptx_layout(
            self: Pin<&mut Backend>,
            path: &QString,
            layout_index: i32,
        ) -> QString;

        /// The size an PNG export would have, as "W x H px" (or an explanation why it can't be
        /// exported). `dpi` is dots per inch (96 = one pixel per unit).
        #[qinvokable]
        #[cxx_name = "pngSize"]
        fn png_size(self: &Backend, dpi: f64, area: i32) -> QString;

        /// Export the page (`area` 0), everything (1) or the selection (2) as a PNG. Returns an error
        /// message, or an empty string on success. The document is unchanged.
        #[qinvokable]
        #[cxx_name = "exportPng"]
        fn export_png(
            self: Pin<&mut Backend>,
            path: &QString,
            dpi: f64,
            transparent: bool,
            area: i32,
        ) -> QString;

        /// Export the page (`area` 0) or everything visible (1) as a one-page vector PDF. Returns
        /// an error message, or an empty string on success. The document is unchanged.
        #[qinvokable]
        #[cxx_name = "exportPdf"]
        fn export_pdf(self: Pin<&mut Backend>, path: &QString, area: i32) -> QString;

        /// Export the visible document as SVG to `path`. Returns an error message, or an empty
        /// string on success. The document, its file name and its modified state are unchanged.
        #[qinvokable]
        #[cxx_name = "exportSvg"]
        fn export_svg(self: Pin<&mut Backend>, path: &QString, area: i32) -> QString;

        /// Export every page of the document as a slide of a real, editable `.pptx` to `path`.
        /// Returns an error message, or an empty string on success. The document is unchanged.
        #[qinvokable]
        #[cxx_name = "exportPptx"]
        fn export_pptx(self: Pin<&mut Backend>, path: &QString) -> QString;

        #[qinvokable]
        #[cxx_name = "clearGuides"]
        fn clear_guides(self: Pin<&mut Backend>);

        #[qinvokable]
        #[cxx_name = "deleteSelection"]
        fn delete_selection(self: Pin<&mut Backend>);

        #[qinvokable]
        fn undo(self: Pin<&mut Backend>);

        #[qinvokable]
        fn redo(self: Pin<&mut Backend>);

        #[qinvokable]
        #[cxx_name = "screenshotPath"]
        fn screenshot_path(self: &Backend) -> QString;

        #[qinvokable]
        #[cxx_name = "selfTest"]
        fn self_test(self: &Backend) -> bool;

        #[qinvokable]
        fn stats(self: &Backend) -> QString;

        #[qinvokable]
        #[cxx_name = "screenshotZoom"]
        fn screenshot_zoom(self: &Backend) -> i32;

        #[qinvokable]
        #[cxx_name = "screenshotDrag"]
        fn screenshot_drag(self: &Backend) -> QString;
    }

    impl cxx_qt::Threading for Backend {}
}

use cxx_qt_lib::{QRectF, QString};
use qobject::QObject;

/// Longest time the backend held the GUI thread, in nanoseconds (for the self-test).
static MAX_UPDATE_VIEW_NS: AtomicU64 = AtomicU64::new(0);
static MAX_PUMP_NS: AtomicU64 = AtomicU64::new(0);
static MAX_SCENE_BUILD_NS: AtomicU64 = AtomicU64::new(0);
static MAX_TILES_PER_PUMP: AtomicU64 = AtomicU64::new(0);

/// The pasteboard around the page: a little lighter than the options bar (`Theme.window`).
const PASTEBOARD: [u8; 3] = [0x2b, 0x2d, 0x33];
const WORLD_W: f64 = 6000.0;
const WORLD_H: f64 = 4000.0;

/// Hand a tile to the canvas without copying: the canvas keeps a reference to the
/// pixels and releases it through [`oxi_release_tile`].
///
/// # Safety
/// `canvas` must be a live `TileCanvas` (or null-checked by the caller).
unsafe fn give_tile(canvas: *mut QObject, key: TileKey, tile: &Arc<TileBuf>) {
    let owner = Arc::into_raw(tile.clone());
    unsafe {
        qobject::oxi_canvas_set_tile(
            canvas,
            key.zoom_level,
            key.x,
            key.y,
            (*owner).rgba.as_ptr(),
            owner as *mut u8,
        )
    };
}

/// Like [`give_tile`], for the drag overlay layer.
///
/// # Safety
/// `canvas` must be a live `TileCanvas`.
unsafe fn give_overlay_tile(canvas: *mut QObject, key: TileKey, tile: &Arc<TileBuf>) {
    let owner = Arc::into_raw(tile.clone());
    unsafe {
        qobject::oxi_canvas_set_overlay_tile(
            canvas,
            key.x,
            key.y,
            (*owner).rgba.as_ptr(),
            owner as *mut u8,
        )
    };
}

/// Called by the canvas when it is done with a tile's pixels.
///
/// # Safety
/// `owner` must come from the `Arc::into_raw` in [`give_tile`], released exactly once.
#[no_mangle]
pub unsafe extern "C" fn oxi_release_tile(owner: *mut c_void) {
    drop(unsafe { Arc::from_raw(owner as *const TileBuf) });
}

/// Test-only renderer that sleeps before each tile (`OXIMAROON_DELAY_MS`).
struct SlowRenderer(VelloCpuRenderer, std::time::Duration);

impl Renderer for SlowRenderer {
    fn name(&self) -> &'static str {
        "vello_cpu (slowed)"
    }

    fn render_tile(
        &mut self,
        scene: &Scene,
        req: &TileRequest,
        token: &Token,
        out: &mut TileBuf,
    ) -> Result<(), Cancelled> {
        std::thread::sleep(self.1);
        self.0.render_tile(scene, req, token, out)
    }
}

/// World units -> device pixels, 4 zoom levels per octave.
/// The line types of the stroke menu, as dash and gap lengths in line widths (a line thinner
/// than 1 counts as 1, so hairlines still get visible dashes). Solid has none.
const DASH_PRESETS: [&[f64]; 5] = [
    &[],
    &[4.0, 3.0],
    &[8.0, 4.0],
    &[1.0, 2.0],
    &[4.0, 2.0, 1.0, 2.0],
];

/// The dash of line type `kind` for a stroke `width` wide (`None` for solid or an unknown type).
fn dash_for(kind: i32, width: f64) -> Option<oxi_doc::Dash> {
    let unit = width.max(1.0);
    let p = DASH_PRESETS.get(usize::try_from(kind).ok()?)?;
    (!p.is_empty()).then(|| oxi_doc::Dash {
        pattern: p.iter().map(|v| v * unit).collect(),
        offset: 0.0,
    })
}

/// Which line type a stroke has: an index into `DASH_PRESETS`, or -1 for any other dashes.
fn dash_kind(k: &Stroke) -> i32 {
    let Some(d) = &k.dash else { return 0 };
    let unit = k.width.max(1.0);
    for (i, p) in DASH_PRESETS.iter().enumerate().skip(1) {
        if d.pattern.len() == p.len()
            && d.pattern
                .iter()
                .zip(p.iter())
                .all(|(a, b)| (a / unit - b).abs() < 0.05)
        {
            return i as i32;
        }
    }
    -1
}

/// "#RRGGBB" or "#AARRGGBB" (what QML colours print as) to RGBA bytes.
/// How far the Shadow tool's handle is from the shape's centre, for each unit of the shadow's offset.
const SHADOW_HANDLE_REACH: f64 = 2.0;

fn parse_color(s: &str) -> Option<[u8; 4]> {
    let h = s.strip_prefix('#')?;
    let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    match h.len() {
        6 => Some([byte(0)?, byte(2)?, byte(4)?, 255]),
        8 => Some([byte(2)?, byte(4)?, byte(6)?, byte(0)?]),
        _ => None,
    }
}

/// A guide being dragged: its place in the list, whether this drag made it, and whether it has
/// moved yet.
#[derive(Clone, Copy)]
struct GuideDrag {
    index: usize,
    is_new: bool,
    moved: bool,
}

/// Edits of one guide drag all merge into one undo step under this key.
const GUIDE_KEY: u64 = 0x0067_7569_6465;

/// What a drag of the gradient tool is doing.
#[derive(Clone)]
enum GradDrag {
    /// Moving one handle (or stop) of the gradient on `id`.
    Handle { id: ObjId, handle: GradHandle },
    /// Dragging out a new gradient on `id` from `start`, with these colour stops.
    Create {
        id: ObjId,
        start: Point,
        stops: Vec<oxi_doc::GradientStop>,
    },
}

/// `to`, turned so that the line from `from` to it runs at a multiple of 45 degrees.
fn snap_45(from: Point, to: Point) -> Point {
    let d = to - from;
    let len = d.hypot();
    if len < 1e-9 {
        return to;
    }
    let step = std::f64::consts::FRAC_PI_4;
    let a = (d.y.atan2(d.x) / step).round() * step;
    from + oxi_doc::kurbo::Vec2::new(a.cos(), a.sin()) * len
}

/// The stops a panel sends: `[{"o": 0.0, "c": "#rrggbb"}, ...]`. `None` when it is not that.
fn parse_stops(json: &str) -> Option<Vec<oxi_doc::GradientStop>> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let a = v.as_array()?;
    let mut out = Vec::with_capacity(a.len());
    for s in a.iter().take(64) {
        out.push(oxi_doc::GradientStop {
            offset: s.get("o")?.as_f64()? as f32,
            color: parse_color(s.get("c")?.as_str()?)?,
        });
    }
    Some(out)
}

/// What the panel is told about a gradient fill: `{"kind", "angle", "stops"}` as JSON.
fn gradient_json(info: &oxi_doc::gradient::GradientInfo) -> String {
    serde_json::json!({
        "kind": match info.kind {
            GradientKind::Linear => "linear",
            GradientKind::Radial => "radial",
        },
        "angle": (info.angle * 100.0).round() / 100.0,
        "stops": info.stops.iter().map(|s| serde_json::json!({
            "o": s.offset,
            "c": color_string(s.color),
        })).collect::<Vec<_>>(),
    })
    .to_string()
}

/// RGBA bytes as "#RRGGBB", or "#AARRGGBB" when not opaque.
fn color_string(c: [u8; 4]) -> String {
    if c[3] == 255 {
        format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
    } else {
        format!("#{:02x}{:02x}{:02x}{:02x}", c[3], c[0], c[1], c[2])
    }
}

/// Copies of more objects than this are put on the clipboard as Oximaroon objects only: turning
/// them into SVG or PNG would stall the copy for little gain.
const CLIP_SVG_LIMIT: usize = 200_000;
const CLIP_PNG_LIMIT: usize = 20_000;

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

fn level_scale(zi: i32) -> f32 {
    2f32.powf(zi as f32 / 4.0)
}

pub struct BackendRust {
    /// Template design pictures already drawn (JSON per content and size); in memory only.
    design_previews: HashMap<u64, String>,
    busy: bool,
    object_count: i32,
    selection_count: i32,
    sel_x: f64,
    sel_y: f64,
    sel_w: f64,
    sel_h: f64,
    geom_w: f64,
    geom_h: f64,
    geom_angle: f64,
    angle_ok: bool,
    page_w: f64,
    page_h: f64,
    page_unit: i32,
    page_count: i32,
    page_index: i32,
    page_y: f64,
    doc_epoch: i32,
    /// Counts edits and document swaps; `doc_epoch` (the property) follows it in `sync`. Kept apart
    /// because setting a property only signals when its own field changes.
    edits: i32,
    /// The page the tiles in the cache were drawn with.
    page_fill: Option<PageFill>,
    /// The page being worked on (counting from 0) and the one the selection was last seen on, so
    /// that selecting something on another page moves the work there, once.
    current_page: usize,
    selection_page: Option<usize>,
    pv_x0: f64,
    pv_y0: f64,
    pv_x1: f64,
    pv_y1: f64,
    nodes_json: QString,
    node_selected: bool,
    node_smooth: bool,
    /// The path the node tool is editing, its selected anchor, and what a drag grabbed.
    node_obj: Option<oxi_doc::ObjId>,
    node_sel: Option<NodeRef>,
    node_grab: Option<NodeGrab>,
    node_last: Point,
    pen_svg: QString,
    pen_anchors: QString,
    pen_closable: bool,
    corner_radius: f64,
    new_corner_radius: f64,
    pen_curves: bool,
    rect_selected: bool,
    label_mode: i32,
    label_handles: QString,
    /// The next pen path is a line for text to follow (see `pen_for_label`).
    pen_for_label: bool,
    /// The label handle being dragged and where its drag began.
    label_grab: Option<LabelGrab>,
    live_resize: bool,
    /// The selected shapes as they were when a live resize drag began, and whether it has
    /// edited the document yet.
    live: Option<Vec<Node>>,
    live_edited: bool,
    in_group: bool,
    /// The group entered with a double-click, if any (per document; dropped when it goes away).
    scope: Option<ObjId>,
    /// The group the render scene is dimmed around (everything outside it is drawn faint), or
    /// `None` when nothing is dimmed. Follows `scope`; `sync` brings the two together.
    dimmed_for: Option<ObjId>,
    text_editing: bool,
    text_frame: QString,
    text_selection: QString,
    text_caret: QString,
    text_style: QString,
    /// The open text editing session, how the mouse went down (1 on text, 2 new text), where,
    /// and the style new text starts with.
    text: Option<TextSession>,
    text_mode: i32,
    text_press: Point,
    /// Presses on the text being edited: when the last one was, and how many in a row (a double
    /// click selects a word, a triple click all of it).
    text_click: Option<(Instant, Point)>,
    text_clicks: u32,
    text_default: TextStyle,
    /// The path being drawn with the pen, and the anchor whose handles a drag is pulling.
    pen: oxi_doc::pen::PenPath,
    pen_dragging: Option<usize>,
    layers_json: QString,
    /// The layer new shapes go on; the top layer if unset or gone.
    active_layer: Option<oxi_doc::ObjId>,
    style_fill: QString,
    style_fill_on: bool,
    style_fill_gradient: QString,
    gradient_handles: QString,
    grad_drag: Option<GradDrag>,
    /// The centre of the shape whose shadow the Shadow tool's handle is moving.
    shadow_drag: Option<Point>,
    /// Where the handle is now, waiting for the tiles of the last step to be drawn.
    shadow_pending: Option<Point>,
    guide_drag: Option<GuideDrag>,
    style_dash: i32,
    new_dash: i32,
    new_fill: QString,
    new_fill_on: bool,
    new_stroke: QString,
    new_stroke_on: bool,
    style_stroke: QString,
    style_stroke_on: bool,
    style_stroke_width: f64,
    transparency_mode: i32,
    transparency_start: f64,
    transparency_end: f64,
    transparency_angle: f64,
    shadow_on: bool,
    shadow_x: f64,
    shadow_y: f64,
    shadow_blur: f64,
    shadow_opacity: f64,
    shadow_colour: QString,
    has_label: bool,
    label_colour: QString,
    file_path: QString,
    tabs_json: QString,
    tab_index: i32,
    /// The open documents in tab order. The one being worked on lives in the fields of this struct
    /// (`editor`, `selection`, `file_path` and so on); the others are parked in their entry.
    tabs: Vec<TabEntry>,
    tab_active: usize,
    next_tab_id: u64,
    import_notes: QString,
    /// The last thing copied, ready to be turned into clipboard formats.
    clip: Option<oxi_doc::Clip>,
    /// Pastes since the last copy (-1 after a cut, so the first paste is in place).
    paste_step: i32,
    modified: bool,
    /// `Editor::state_id` when the document was last opened or saved.
    saved_state: u64,
    /// Where recovery snapshots are kept (None when no home folder is known).
    recovery_dir: Option<std::path::PathBuf>,
    /// `Editor::state_id` of the last snapshot written for this document.
    autosaved_state: Option<u64>,
    /// When the document last changed, so autosave can wait for a pause.
    last_edit: Instant,
    snap_grid: bool,
    snap_objects: bool,
    snap_guides: bool,
    show_guides: bool,
    guides_json: QString,
    grid_step: f64,
    has_guide_x: bool,
    has_guide_y: bool,
    guide_x: f64,
    guide_y: f64,
    mv_dx: f64,
    mv_dy: f64,
    can_undo: bool,
    can_redo: bool,
    xf_a: f64,
    xf_b: f64,
    xf_c: f64,
    xf_d: f64,
    xf_e: f64,
    xf_f: f64,
    canvas: *mut QObject,
    editor: Option<Editor>,
    selection: Selection,
    /// The whole document as a render scene.
    full_scene: Option<Arc<Scene>>,
    /// Position of each object in `full_scene` (by id), for patching after an edit.
    full_index: HashMap<u64, usize>,
    /// `Document::structure_epoch` that `full_scene` reflects. A different value means
    /// objects were added, removed, reordered or shown or hidden, so patching is not
    /// enough and the scene is rebuilt.
    scene_epoch: u64,
    /// What background tiles render: the full scene, or the scene minus the selection while dragging.
    scene: Option<Arc<Scene>>,
    /// The selection alone, rendered into the overlay layer while dragging.
    overlay_scene: Option<Arc<Scene>>,
    move_active: bool,
    /// Selection bounds when the current drag began (the box the handles sit on).
    move_box: Option<KRect>,
    /// World-space transform of the current handle drag.
    xform: Affine,
    pool: Option<TilePool>,
    gen: Generation,
    cache: TileCache,
    /// Tiles the canvas currently holds (for the current view).
    delivered: HashSet<TileKey>,
    inflight: HashSet<TileKey>,
    zoom_key: i32,
    view: View,
    /// The box last given to the canvas as the limit of the view.
    sent_limits: Option<[f64; 4]>,
}

/// `updateTransform` flags: keep proportions or snap angles / scale about the centre.
/// The key a number from the QML key handler stands for.
fn text_key_of(kind: i32, text: &str) -> Option<TextKey> {
    Some(match kind {
        0 => TextKey::Insert(text.to_string()),
        1 => TextKey::Backspace,
        2 => TextKey::Delete,
        3 => TextKey::Left,
        4 => TextKey::Right,
        5 => TextKey::WordLeft,
        6 => TextKey::WordRight,
        7 => TextKey::Up,
        8 => TextKey::Down,
        9 => TextKey::Home,
        10 => TextKey::End,
        11 => TextKey::TextStart,
        12 => TextKey::TextEnd,
        13 => TextKey::Enter,
        14 => TextKey::SelectAll,
        _ => return None,
    })
}

fn align_name(a: Align) -> &'static str {
    match a {
        Align::Start => "start",
        Align::Center => "center",
        Align::End => "end",
        Align::Justify => "justify",
    }
}

fn baseline_name(b: Baseline) -> &'static str {
    match b {
        Baseline::Normal => "normal",
        Baseline::Super => "super",
        Baseline::Sub => "sub",
    }
}

fn text_style_json(s: &TextStyle, marks: (Option<[u8; 4]>, Baseline)) -> String {
    serde_json::json!({
        "family": s.family,
        "size": s.size,
        "weight": s.weight,
        "italic": s.italic,
        "align": align_name(s.align),
        "lineHeight": s.line_height,
        "letterSpacing": s.letter_spacing,
        "underline": s.underline,
        "strike": s.strike,
        "baseline": baseline_name(marks.1),
        // The colour of the letters being edited when it is not the object's own fill.
        "color": marks.0.map(color_string).unwrap_or_default(),
    })
    .to_string()
}

/// The formatting properties present in `v` (a JSON object): the ones that can differ inside a
/// text. Absent or malformed ones are left out.
fn props_of(v: &serde_json::Value) -> Vec<Prop> {
    let num = |k: &str| v.get(k).and_then(|x| x.as_f64()).filter(|x| x.is_finite());
    let flag = |k: &str| v.get(k).and_then(|x| x.as_bool());
    let mut out = Vec::new();
    if let Some(f) = v.get("family").and_then(|x| x.as_str()) {
        out.push(Prop::Family(f.to_string()));
    }
    if let Some(x) = num("size") {
        out.push(Prop::Size(x));
    }
    if let Some(x) = num("weight") {
        out.push(Prop::Weight(x as f32));
    }
    if let Some(b) = flag("italic") {
        out.push(Prop::Italic(b));
    }
    if let Some(x) = num("letterSpacing") {
        out.push(Prop::LetterSpacing(x));
    }
    if let Some(b) = flag("underline") {
        out.push(Prop::Underline(b));
    }
    if let Some(b) = flag("strike") {
        out.push(Prop::Strike(b));
    }
    match v.get("baseline").and_then(|x| x.as_str()) {
        Some("super") => out.push(Prop::Baseline(Baseline::Super)),
        Some("sub") => out.push(Prop::Baseline(Baseline::Sub)),
        Some("normal") => out.push(Prop::Baseline(Baseline::Normal)),
        _ => {}
    }
    out
}

/// Apply the properties of the whole text that never differ inside it (alignment, line height)
/// present in `v`; absent or malformed ones are left.
fn apply_whole_only(s: &mut TextStyle, v: &serde_json::Value) {
    if let Some(x) = v
        .get("lineHeight")
        .and_then(|x| x.as_f64())
        .filter(|x| x.is_finite())
    {
        s.line_height = x.clamp(0.5, 5.0);
    }
    if let Some(a) = v.get("align").and_then(|x| x.as_str()) {
        s.align = match a {
            "center" => Align::Center,
            "end" => Align::End,
            "justify" => Align::Justify,
            _ => Align::Start,
        };
    }
}

/// Apply everything present in `v` to the whole of `s`: stretches that said otherwise give way.
fn apply_style_change(s: &mut TextStyle, v: &serde_json::Value) {
    for p in props_of(v) {
        s.set_all(&p);
    }
    apply_whole_only(s, v);
}

/// The radius handle sits this many screen pixels beyond the end of the corner arc, and is
/// grabbed within this many pixels.
/// Merge key of the edits one live resize drag makes.
const LIVE_RUN: u64 = 0x4C49_5645;
/// Merge keys of the edits made by dragging the label controls: a run of changes to one of
/// them is one undo step, and changes to different ones are separate steps.
/// A label along an outline, as the label tool sees it.
struct AlongInfo {
    target: ObjId,
    /// `None` while the label has no text yet.
    label: Option<ObjId>,
    path: oxi_text::Along,
    start: f64,
    dist: f64,
    reverse: bool,
}

/// Where a label handle drag began: which handle, the label's start then, and how far along its
/// outline the pointer was.
#[derive(Clone, Copy)]
struct LabelGrab {
    which: i32,
    start0: f64,
    s_grab: f64,
}

const LABEL_START_RUN: u64 = 0x4C41_4245;
const LABEL_DIST_RUN: u64 = 0x4C41_4246;
const RADIUS_GAP_PX: f64 = 16.0;
const RADIUS_TOL_PX: f64 = 8.0;

const FLAG_CONSTRAIN: i32 = 1;
const FLAG_FROM_CENTER: i32 = 2;
/// Skip snapping for this update (the user is holding the bypass key).
const FLAG_BYPASS: i32 = 4;

/// Snap attraction distance and the closest grid lines are allowed to get, in logical pixels.
const SNAP_TOLERANCE_PX: f64 = 6.0;
const GRID_MIN_PX: f64 = 8.0;
/// Base grid spacing in world units.
const GRID_SIZE: f64 = 10.0;

/// Overlay tiles share the tile pool but are keyed far away from real zoom keys.
const OVERLAY_KEY_OFFSET: i32 = 1_000_000_000;

fn is_overlay(key: &TileKey) -> bool {
    key.zoom_level > OVERLAY_KEY_OFFSET / 2
}

/// World-space rectangle covered by a tile key (background or overlay).
/// How much of everything outside the entered group still shows.
const OUTSIDE_DIM: f32 = 0.3;

/// Draw `o` faint if it is not inside the entered group `scope`.
fn dim_outside(doc: &oxi_doc::Document, scope: ObjId, o: &mut oxi_render::PathObj) {
    if !doc.is_inside(ObjId(o.id), scope) {
        o.alpha = Some(o.alpha.map_or(oxi_render::Alpha::Flat(OUTSIDE_DIM), |a| {
            a.scaled(OUTSIDE_DIM)
        }));
    }
}

fn tile_world_rect(key: &TileKey) -> KRect {
    let zk = if is_overlay(key) {
        key.zoom_level - OVERLAY_KEY_OFFSET
    } else {
        key.zoom_level
    };
    let zi = (zk as f64 / 1000.0).round() as i32;
    let dpr = (zk - zi * 1000) as f64 / 100.0;
    let size = TILE_SIZE as f64 / (level_scale(zi) as f64 * dpr);
    KRect::new(
        key.x as f64 * size,
        key.y as f64 * size,
        (key.x + 1) as f64 * size,
        (key.y + 1) as f64 * size,
    )
}

/// What a node-tool drag has hold of.
#[derive(Clone, Copy)]
enum NodeGrab {
    Anchor(NodeRef),
    Handle(NodeRef, Side),
}

/// What an import produced, for `finish_import`.
struct Imported {
    /// What to select afterwards.
    select: Vec<ObjId>,
    /// A page to go to (the imported pages are pages of the document).
    go_to_page: Option<usize>,
    dirty: Option<KRect>,
    report: oxi_interop::ImportReport,
}

/// What the QML side shows about the document; applied through the property setters.
struct Snapshot {
    objects: i32,
    selected: i32,
    bounds: Option<KRect>,
    geom: Option<KRect>,
    angle: Option<f64>,
    page: oxi_doc::Page,
    can_undo: bool,
    can_redo: bool,
    modified: bool,
    style: Option<Style>,
    layers: String,
    nodes: (String, bool, bool),
    busy: bool,
}

/// One open document. `parked` is `None` for the one being worked on, whose state is in the
/// fields of [`BackendRust`].
struct TabEntry {
    /// Stays with the document while it is open; names its recovery snapshot.
    id: u64,
    parked: Option<Parked>,
}

/// What belongs to a document while another one is being worked on.
struct Parked {
    editor: Editor,
    selection: Selection,
    file_path: QString,
    saved_state: u64,
    autosaved_state: Option<u64>,
    last_edit: Instant,
    current_page: usize,
    selection_page: Option<usize>,
    active_layer: Option<oxi_doc::ObjId>,
}

/// The name a tab shows: the file's name, or "Untitled".
fn tab_name(path: &str) -> String {
    std::path::Path::new(path).file_name().map_or_else(
        || "Untitled".to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

#[derive(Default, Clone, Copy)]
struct View {
    width: f64,
    height: f64,
    pan_x: f64,
    pan_y: f64,
    zoom_index: i32,
    dpr: f64,
}

impl Default for BackendRust {
    fn default() -> Self {
        Self {
            busy: false,
            object_count: 0,
            selection_count: 0,
            sel_x: 0.0,
            sel_y: 0.0,
            sel_w: 0.0,
            sel_h: 0.0,
            geom_w: 0.0,
            geom_h: 0.0,
            geom_angle: 0.0,
            angle_ok: false,
            page_w: 0.0,
            page_h: 0.0,
            page_unit: 1,
            page_count: 1,
            page_index: 0,
            page_y: 0.0,
            page_fill: None,
            current_page: 0,
            selection_page: None,
            doc_epoch: 0,
            edits: 0,
            pv_x0: 0.0,
            pv_y0: 0.0,
            pv_x1: 0.0,
            pv_y1: 0.0,
            nodes_json: QString::default(),
            node_selected: false,
            node_smooth: false,
            node_obj: None,
            node_sel: None,
            node_grab: None,
            node_last: Point::ZERO,
            pen_svg: QString::default(),
            pen_anchors: QString::default(),
            pen_closable: false,
            corner_radius: 0.0,
            new_corner_radius: 0.0,
            pen_curves: false,
            rect_selected: false,
            label_mode: -1,
            label_handles: QString::default(),
            pen_for_label: false,
            label_grab: None,
            live_resize: false,
            live: None,
            live_edited: false,
            in_group: false,
            scope: None,
            dimmed_for: None,
            text_editing: false,
            text_frame: QString::default(),
            text_selection: QString::default(),
            text_caret: QString::default(),
            text_style: QString::default(),
            text: None,
            text_mode: 0,
            text_press: Point::ZERO,
            text_click: None,
            text_clicks: 0,
            text_default: TextStyle::default(),
            pen: oxi_doc::pen::PenPath::new(),
            pen_dragging: None,
            layers_json: QString::default(),
            active_layer: None,
            style_dash: 0,
            new_dash: 0,
            new_fill: QString::from(color_string(tools::DEFAULT_FILL).as_str()),
            new_fill_on: true,
            new_stroke: QString::from(color_string(tools::DEFAULT_STROKE).as_str()),
            new_stroke_on: true,
            style_fill: QString::default(),
            style_fill_on: false,
            style_fill_gradient: QString::default(),
            gradient_handles: QString::default(),
            grad_drag: None,
            shadow_drag: None,
            shadow_pending: None,
            guide_drag: None,
            style_stroke: QString::default(),
            style_stroke_on: false,
            style_stroke_width: 1.0,
            transparency_mode: 0,
            transparency_start: 0.0,
            transparency_end: 0.0,
            transparency_angle: 0.0,
            shadow_on: false,
            shadow_x: 0.0,
            shadow_y: 0.0,
            shadow_blur: 0.0,
            shadow_opacity: 0.0,
            shadow_colour: QString::default(),
            has_label: false,
            label_colour: QString::default(),
            file_path: QString::default(),
            tabs_json: QString::from("[]"),
            tab_index: 0,
            tabs: vec![TabEntry {
                id: 1,
                parked: None,
            }],
            tab_active: 0,
            next_tab_id: 2,
            import_notes: QString::default(),
            clip: None,
            paste_step: 0,
            modified: false,
            saved_state: 0,
            recovery_dir: oxi_doc::recovery::default_dir(),
            autosaved_state: None,
            last_edit: Instant::now(),
            snap_grid: false,
            snap_objects: true,
            snap_guides: true,
            show_guides: true,
            guides_json: QString::from("[]"),
            grid_step: 10.0,
            has_guide_x: false,
            has_guide_y: false,
            guide_x: 0.0,
            guide_y: 0.0,
            mv_dx: 0.0,
            mv_dy: 0.0,
            can_undo: false,
            can_redo: false,
            xf_a: 1.0,
            xf_b: 0.0,
            xf_c: 0.0,
            xf_d: 1.0,
            xf_e: 0.0,
            xf_f: 0.0,
            canvas: std::ptr::null_mut(),
            editor: None,
            selection: Selection::new(),
            full_scene: None,
            full_index: HashMap::new(),
            scene_epoch: 0,
            scene: None,
            overlay_scene: None,
            move_active: false,
            move_box: None,
            xform: Affine::IDENTITY,
            pool: None,
            gen: Generation::new(),
            cache: TileCache::new(256 * 1024 * 1024),
            delivered: HashSet::new(),
            inflight: HashSet::new(),
            zoom_key: 0,
            view: View::default(),
            sent_limits: None,
            design_previews: HashMap::new(),
        }
    }
}

// The raw canvas pointer is only ever touched on the Qt GUI thread.
unsafe impl Send for BackendRust {}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn f(&mut self) -> f64 {
        (self.next() >> 40) as f64 / (1u64 << 24) as f64
    }
}

/// A random demo document: coloured rectangles and ellipses, some with gradients and outlines.
fn demo_document(n: usize) -> Editor {
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    // The page covers the whole demo world, so the demo is as it always was: white throughout.
    ed.exec(Command::SetPage(oxi_doc::Page {
        width: WORLD_W,
        height: WORLD_H,
        unit: oxi_doc::Unit::Px,
        count: 1,
    }))
    .expect("set demo page");
    let mut rng = Rng(0x2A5A_0001_BEEF_CAFE);
    let mut cmds = Vec::with_capacity(n);
    for i in 0..n {
        let id = ed.doc.alloc_id();
        let kind = if i % 2 == 0 {
            Kind::Rect {
                w: 8.0 + rng.f() * 70.0,
                h: 8.0 + rng.f() * 70.0,
                radius: rng.f() * 8.0,
            }
        } else {
            Kind::Ellipse {
                rx: 5.0 + rng.f() * 40.0,
                ry: 5.0 + rng.f() * 40.0,
            }
        };
        let c = [
            (rng.next() % 200) as u8 + 30,
            (rng.next() % 200) as u8 + 30,
            (rng.next() % 200) as u8 + 30,
            255,
        ];
        let fill = if i % 3 == 0 {
            Paint::Linear {
                transform: Affine::IDENTITY,
                p0: oxi_doc::kurbo::Point::new(-20.0, -20.0),
                p1: oxi_doc::kurbo::Point::new(60.0, 60.0),
                stops: vec![
                    oxi_doc::GradientStop {
                        offset: 0.0,
                        color: c,
                    },
                    oxi_doc::GradientStop {
                        offset: 1.0,
                        color: [c[2], c[0], c[1], 255],
                    },
                ],
            }
        } else {
            Paint::Solid(c)
        };
        let stroke = (i % 4 == 0).then(|| Stroke::solid([30, 30, 30, 255], 1.5));
        let node = Node::new(id, kind)
            .with_transform(
                Affine::translate((rng.f() * WORLD_W, rng.f() * WORLD_H))
                    * Affine::rotate(rng.f() * std::f64::consts::TAU),
            )
            .with_style(Style {
                fill: Some(fill),
                stroke,
                ..Default::default()
            });
        cmds.push(Command::Add {
            parent: Some(layer),
            index: i,
            subtree: SubTree::single(node),
        });
    }
    ed.exec(Command::Batch(cmds)).expect("build demo document");
    ed
}

/// A list of template designs as the JSON the design dialog reads: name and PNG data URL.
fn designs_json(previews: Vec<(String, Vec<u8>)>) -> String {
    let list: Vec<serde_json::Value> = previews
        .into_iter()
        .map(|(name, png)| {
            serde_json::json!({
                "name": name,
                "image": format!("data:image/png;base64,{}", oxi_doc::base64::encode(&png)),
            })
        })
        .collect();
    serde_json::to_string(&list).unwrap_or_default()
}

impl BackendRust {
    /// Keep template design pictures for next time (a few templates at most).
    fn remember_previews(&mut self, key: u64, json: String) {
        if self.design_previews.len() >= 4 {
            self.design_previews.clear();
        }
        self.design_previews.insert(key, json);
    }

    fn snapshot(&self) -> Snapshot {
        let ed = self.editor.as_ref();
        Snapshot {
            objects: self
                .full_scene
                .as_ref()
                .map_or(0, |s| s.objects.len() as i32),
            selected: self.selection.len() as i32,
            bounds: ed.and_then(|e| self.selection.bounds(&e.doc)),
            geom: ed.and_then(|e| e.doc.geometry_bounds(self.selection.ids())),
            angle: ed.and_then(|e| e.doc.rotation_degrees(self.selection.ids())),
            page: ed.map_or_else(oxi_doc::Page::default, |e| e.doc.page()),
            can_undo: ed.is_some_and(|e| e.can_undo()),
            can_redo: ed.is_some_and(|e| e.can_redo()),
            modified: ed.is_some_and(|e| e.state_id() != self.saved_state),
            style: ed.and_then(|e| e.doc.first_style(self.selection.ids())),
            layers: ed.map_or_else(|| "[]".to_string(), |e| self.layers_json_for(e)),
            nodes: self.nodes_state(),
            busy: !self.inflight.is_empty(),
        }
    }

    /// Logical pixels per world unit at the current zoom.
    fn px_per_unit(&self) -> f64 {
        level_scale(self.view.zoom_index) as f64
    }

    /// The part of the document currently on screen, in world units.
    fn visible_world_rect(&self) -> KRect {
        let v = &self.view;
        let dev = (level_scale(v.zoom_index) as f64 * v.dpr).max(1e-9); // device px per world unit
        KRect::new(
            v.pan_x / dev,
            v.pan_y / dev,
            (v.pan_x + v.width) / dev,
            (v.pan_y + v.height) / dev,
        )
    }

    /// The snapping settings now in force; `bypass` turns snapping off for one update.
    fn snap_config(&self, bypass: bool) -> SnapConfig {
        if bypass {
            return SnapConfig::OFF;
        }
        let ppu = self.px_per_unit();
        SnapConfig {
            grid: self
                .snap_grid
                .then(|| snap::effective_grid(GRID_SIZE, ppu, GRID_MIN_PX)),
            objects: self.snap_objects,
            guides: self.snap_guides && self.show_guides,
            tol: SNAP_TOLERANCE_PX / ppu.max(1e-9),
            region: Some(self.visible_world_rect()),
        }
    }

    /// Ids of the shapes being dragged: they must not attract themselves.
    fn dragged_ids(&self) -> HashSet<oxi_doc::ObjId> {
        self.editor
            .as_ref()
            .map(|e| self.selection.shape_ids(&e.doc).into_iter().collect())
            .unwrap_or_default()
    }

    /// Snap a point in world space (no exclusions).
    fn snap_world_point(&self, p: Point, bypass: bool) -> Snapped {
        match &self.editor {
            Some(ed) => snap::snap_point(&ed.doc, p, &self.snap_config(bypass), &HashSet::new()),
            None => Snapped::default(),
        }
    }

    /// Both ends of a shape drag after snapping, and the snap of the moving end.
    fn snapped_drag(
        &self,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        bypass: bool,
    ) -> (Point, Point, Snapped) {
        let (a, b) = (Point::new(x0, y0), Point::new(x1, y1));
        let sa = self.snap_world_point(a, bypass);
        let sb = self.snap_world_point(b, bypass);
        (
            Point::new(a.x + sa.dx, a.y + sa.dy),
            Point::new(b.x + sb.dx, b.y + sb.dy),
            sb,
        )
    }

    /// Tell the canvas how far the view may go: the pages and the drawing, with a margin of its own.
    fn update_view_limits(&mut self) {
        let Some(ed) = self.editor.as_ref() else {
            return;
        };
        let pages = ed.doc.page().span();
        let all = ed.doc.extent().map_or(pages, |e| e.union(pages));
        let lim = [all.x0, all.y0, all.x1, all.y1];
        if self.sent_limits != Some(lim) && !self.canvas.is_null() {
            self.sent_limits = Some(lim);
            unsafe { qobject::oxi_canvas_set_limits(self.canvas, lim[0], lim[1], lim[2], lim[3]) };
        }
    }

    /// The recovery snapshot of the document in tab `id`.
    fn recovery_session_for(&self, id: u64) -> Option<oxi_doc::recovery::Session> {
        self.recovery_dir
            .clone()
            .map(|d| oxi_doc::recovery::Session::new(d, std::process::id(), id))
    }

    /// The recovery snapshot of the document being worked on.
    fn recovery_session(&self) -> Option<oxi_doc::recovery::Session> {
        self.recovery_session_for(self.tabs[self.tab_active].id)
    }

    /// Forget the snapshot of the document being worked on: it is saved, replaced or closed.
    fn drop_recovery(&mut self) {
        self.autosaved_state = None;
        if let Some(r) = self.recovery_session() {
            r.clear();
        }
    }

    /// Make `ed` the document being worked on, in place of the current one.
    fn install_editor(&mut self, ed: Editor) {
        self.drop_recovery();
        self.saved_state = ed.state_id();
        self.active_layer = None;
        self.current_page = 0;
        self.selection_page = None;
        self.editor = Some(ed);
        self.selection.clear();
        self.scope = None;
        self.dimmed_for = None;
        self.show_document();
    }

    /// The document in the live fields changed: drop whatever was in progress or drawn for the
    /// one before it and draw this one.
    fn show_document(&mut self) {
        self.edits = self.edits.wrapping_add(1);
        // Interactions belong to the document they began on (object ids repeat between documents).
        self.pen = oxi_doc::pen::PenPath::new();
        self.pen_dragging = None;
        self.node_obj = None;
        self.node_sel = None;
        self.node_grab = None;
        self.live = None;
        self.live_edited = false;
        self.grad_drag = None;
        self.guide_drag = None;
        self.move_active = false;
        self.move_box = None;
        self.overlay_scene = None;
        self.rebuild_scene();
        self.gen.bump(); // abandon anything rendering for the old scene
        self.cache = TileCache::new(256 * 1024 * 1024);
        self.delivered.clear();
        self.inflight.clear();
        if !self.canvas.is_null() {
            unsafe {
                qobject::oxi_canvas_clear(self.canvas);
                qobject::oxi_canvas_clear_overlay(self.canvas);
            }
        }
        self.request_tiles();
    }

    /// Is the document being worked on untouched: no file, nothing changed since it began?
    /// Opening something replaces such a document instead of adding a tab.
    fn is_pristine(&self) -> bool {
        self.file_path.is_empty()
            && self
                .editor
                .as_ref()
                .is_none_or(|e| e.state_id() == self.saved_state)
    }

    /// Put the document being worked on away in its tab, leaving the live fields without one.
    /// Unsaved work gets its recovery snapshot first, since nothing will touch it until it is
    /// shown again.
    fn park_active(&mut self) {
        self.end_text();
        if let (Some(ed), Some(r)) = (self.editor.as_ref(), self.recovery_session()) {
            let state = ed.state_id();
            if state != self.saved_state && self.autosaved_state != Some(state) {
                let path = String::from(&self.file_path);
                if r.write(&ed.doc, (!path.is_empty()).then_some(path.as_str()))
                    .is_ok()
                {
                    self.autosaved_state = Some(state);
                }
            }
        }
        let Some(editor) = self.editor.take() else {
            return;
        };
        let parked = Parked {
            editor,
            selection: std::mem::take(&mut self.selection),
            file_path: self.file_path.clone(),
            saved_state: self.saved_state,
            autosaved_state: self.autosaved_state,
            last_edit: self.last_edit,
            current_page: self.current_page,
            selection_page: self.selection_page,
            active_layer: self.active_layer,
        };
        self.tabs[self.tab_active].parked = Some(parked);
    }

    /// Make tab `index` the one being worked on, the live fields being free. Returns its file
    /// path, which the caller sets as the `filePath` property.
    fn unpark(&mut self, index: usize) -> QString {
        let p = self.tabs[index]
            .parked
            .take()
            .expect("only a parked tab is brought back");
        self.tab_active = index;
        self.editor = Some(p.editor);
        self.scope = None;
        self.dimmed_for = None;
        self.selection = p.selection;
        self.saved_state = p.saved_state;
        self.autosaved_state = p.autosaved_state;
        self.last_edit = p.last_edit;
        self.current_page = p.current_page;
        self.selection_page = p.selection_page;
        self.active_layer = p.active_layer;
        self.show_document();
        p.file_path
    }

    /// Show `ed` in a tab of its own, or in this one if it is untouched. Returns whether a tab
    /// was added.
    fn open_in_tab(&mut self, ed: Editor) -> bool {
        let add = !self.is_pristine();
        if add {
            self.park_active();
            let id = self.next_tab_id;
            self.next_tab_id += 1;
            self.tabs.push(TabEntry { id, parked: None });
            self.tab_active = self.tabs.len() - 1;
            self.autosaved_state = None;
        }
        self.install_editor(ed);
        add
    }

    /// The open documents as JSON: id, name, path and whether there are unsaved changes.
    fn tabs_text(&self) -> String {
        let list: Vec<serde_json::Value> = self
            .tabs
            .iter()
            .map(|t| {
                let (path, modified) = match &t.parked {
                    Some(p) => (
                        String::from(&p.file_path),
                        p.editor.state_id() != p.saved_state,
                    ),
                    None => (
                        String::from(&self.file_path),
                        self.editor
                            .as_ref()
                            .is_some_and(|e| e.state_id() != self.saved_state),
                    ),
                };
                serde_json::json!({
                    "id": t.id,
                    "active": t.parked.is_none(),
                    "name": tab_name(&path),
                    "path": path,
                    "modified": modified,
                })
            })
            .collect();
        serde_json::Value::Array(list).to_string()
    }

    /// The path the node tool edits, with its anchors and handles in world space, and the
    /// transform that maps them back. `None` if the object is gone, isn't a path, or its
    /// transform can't be inverted.
    fn node_world(&self, id: oxi_doc::ObjId) -> Option<(NodePath, Affine)> {
        let ed = self.editor.as_ref()?;
        let Kind::Path(bez) = &ed.doc.node(id)?.kind else {
            return None;
        };
        let w = ed.doc.world_transform(id)?;
        (w.determinant().abs() > 1e-12).then(|| (NodePath::from_bezpath(bez).transformed(w), w))
    }

    /// Change the edited path through `f` (working in world space), as an undoable edit.
    /// `merge` folds a run of drag steps into one undo step. Returns whether `f` changed
    /// anything.
    fn edit_nodes(&mut self, merge: bool, f: impl FnOnce(&mut NodePath) -> bool) -> bool {
        let Some(id) = self.node_obj else {
            return false;
        };
        let Some((mut np, w)) = self.node_world(id) else {
            return false;
        };
        if !f(&mut np) {
            return false;
        }
        let local = np.transformed(w.inverse()).to_bezpath();
        let Some(ed) = self.editor.as_mut() else {
            return false;
        };
        let cmd = Command::SetKind {
            id,
            kind: Kind::Path(local),
        };
        let dirty = if merge {
            let key = 0x6e6f_6465_u64 ^ id.0.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            ed.exec_merging(cmd, key)
        } else {
            ed.seal();
            ed.exec(cmd)
        };
        let dirty = dirty.ok().flatten();
        self.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
        true
    }

    /// What the node tool shows: the path as JSON, whether an anchor is selected, and
    /// whether that anchor is smooth.
    fn nodes_state(&self) -> (String, bool, bool) {
        let none = (String::new(), false, false);
        let Some((np, _)) = self.node_obj.and_then(|id| self.node_world(id)) else {
            return none;
        };
        let sel = self.node_sel.filter(|n| np.anchor(*n).is_some());
        let subs: Vec<_> = np
            .subpaths
            .iter()
            .enumerate()
            .map(|(sub, sp)| {
                let anchors: Vec<_> = sp
                    .anchors
                    .iter()
                    .enumerate()
                    .map(|(idx, a)| {
                        let (i, o) = (a.control_in(), a.control_out());
                        serde_json::json!([
                            a.pos.x,
                            a.pos.y,
                            i.x,
                            i.y,
                            o.x,
                            o.y,
                            np.is_smooth(NodeRef { sub, idx })
                        ])
                    })
                    .collect();
                serde_json::json!({ "closed": sp.closed, "a": anchors })
            })
            .collect();
        let json = serde_json::json!({
            "subs": subs,
            "sel": sel.map(|n| [n.sub, n.idx]),
        });
        (
            json.to_string(),
            sel.is_some(),
            sel.is_some_and(|n| np.is_smooth(n)),
        )
    }

    /// Handle a press under the node tool; see `node_press` for the return value.
    /// Split the edited path's nearest segment (within `tol` of `p`) with a new smooth anchor that
    /// leaves the shape unchanged. One undo step. Returns the new anchor.
    fn insert_node_at(&mut self, p: Point, tol: f64) -> Option<NodeRef> {
        let (np, _) = self.node_obj.and_then(|id| self.node_world(id))?;
        let h = np.nearest_segment(p).filter(|h| h.distance <= tol)?;
        let mut added = None;
        self.edit_nodes(false, |np| {
            added = np.insert_at(h.sub, h.seg, h.t);
            // A node on a straight edge starts smooth: handles on both sides, along the edge, so
            // the shape does not change but there is something to drag out. (On a curve the new
            // node is smooth already.)
            if let Some(n) = added {
                if !np.is_smooth(n) {
                    np.set_smooth(n, true);
                }
            }
            added.is_some()
        });
        added
    }

    /// Cut the edited path at the selected anchor. 0 done, 1 nothing to cut there, 3 failed.
    fn break_selected(&mut self) -> i32 {
        let (Some(id), Some(n)) = (self.node_obj, self.node_sel) else {
            return 1;
        };
        let Some(ed) = self.editor.as_mut() else {
            return 3;
        };
        ed.seal();
        match ed.break_path(id, n) {
            Ok((_, dirty)) => {
                // Anchor numbering changed (a closed path is rotated), so drop the anchor.
                self.node_sel = None;
                self.node_grab = None;
                self.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
                0
            }
            Err(oxi_doc::DocError::NothingToDo) => 1,
            Err(_) => 3,
        }
    }

    fn node_press_at(&mut self, p: Point, tol: f64, flags: i32) -> i32 {
        if let Some((np, _)) = self.node_obj.and_then(|id| self.node_world(id)) {
            match np.hit(p, tol) {
                Some(NodeHit::Handle(n, side)) => {
                    self.node_sel = Some(n);
                    self.node_grab = Some(NodeGrab::Handle(n, side));
                    return 2;
                }
                Some(NodeHit::Anchor(n)) => {
                    self.node_sel = Some(n);
                    self.node_grab = Some(NodeGrab::Anchor(n));
                    self.node_last = p;
                    return 1;
                }
                None => {}
            }
            // Alt on a segment splits it and grabs the new anchor.
            if flags & FLAG_FROM_CENTER != 0 {
                if let Some(n) = self.insert_node_at(p, tol) {
                    self.node_sel = Some(n);
                    self.node_grab = Some(NodeGrab::Anchor(n));
                    self.node_last = p;
                    return 3;
                }
            }
        }
        // Otherwise pick the object under the cursor.
        let hit = self
            .editor
            .as_ref()
            .and_then(|e| e.doc.hit_test(p, tol).map(|id| (id, e.doc.node(id))))
            .map(|(id, n)| (id, n.is_some_and(|n| matches!(n.kind, Kind::Path(_)))));
        self.node_sel = None;
        match hit {
            Some((id, is_path)) => {
                self.selection.set(&[id]);
                self.node_obj = is_path.then_some(id);
                if is_path {
                    4
                } else {
                    0
                }
            }
            None => {
                self.node_obj = None;
                self.selection.clear();
                0
            }
        }
    }

    /// The layer new shapes go on: the chosen one if it still exists, else the top layer.
    /// Put `clip` on top of `parent`, select it and repaint. Returns an error message or "".
    fn place_clip(
        &mut self,
        clip: &oxi_doc::Clip,
        parent: oxi_doc::ObjId,
        offset: f64,
    ) -> Result<usize, String> {
        let Some(ed) = self.editor.as_mut() else {
            return Err("Nothing to paste into".into());
        };
        ed.seal();
        let (roots, dirty) = ed
            .paste_clip(clip, parent, oxi_doc::kurbo::Vec2::new(offset, offset))
            .map_err(|e| format!("Could not paste: {e:?}"))?;
        self.node_obj = None;
        self.node_sel = None;
        self.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
        self.rebuild_scene();
        self.selection.set(&roots);
        self.request_tiles();
        Ok(roots.len())
    }

    /// The centre of what is on screen, in document units.
    fn view_centre(&self) -> Point {
        let v = self.view;
        let k = f64::from(level_scale(v.zoom_index)) * v.dpr.max(1e-9);
        Point::new(
            (v.pan_x + v.width * 0.5) / k,
            (v.pan_y + v.height * 0.5) / k,
        )
    }

    fn target_layer(&self) -> Option<oxi_doc::ObjId> {
        let ed = self.editor.as_ref()?;
        self.active_layer
            .filter(|l| ed.doc.roots().contains(l))
            .or_else(|| ed.doc.roots().last().copied())
    }

    /// The layers panel's data, topmost layer first.
    fn layers_json_for(&self, ed: &Editor) -> String {
        let active = self.target_layer();
        let rows: Vec<_> = ed
            .doc
            .layers()
            .into_iter()
            .rev()
            .map(|l| {
                serde_json::json!({
                    "id": l.id.0,
                    "name": l.name,
                    "visible": l.visible,
                    "count": l.count,
                    "active": Some(l.id) == active,
                })
            })
            .collect();
        serde_json::Value::Array(rows).to_string()
    }

    /// Run a layer edit. The paint order or visibility of whole layers can change, so the
    /// render scene is rebuilt rather than patched, and the selection is dropped.
    fn layer_edit(&mut self, f: impl FnOnce(&mut Editor) -> Option<Option<KRect>>) {
        let Some(ed) = self.editor.as_mut() else {
            return;
        };
        let Some(dirty) = f(ed) else { return };
        self.selection.clear();
        self.rebuild_scene();
        if let Some(d) = dirty {
            self.invalidate(d.inflate(2.0, 2.0));
        }
        self.request_tiles();
    }

    /// End any run of merged edits (the selection is changing, so the next style edit
    /// is a new undo step).
    /// The one selected shape whose fill is a gradient, if that is what is selected.
    fn gradient_target(&self) -> Option<ObjId> {
        let ids = self.selection.ids();
        let [id] = ids else { return None };
        self.editor.as_ref()?.doc.gradient_world(*id).map(|_| *id)
    }

    /// The gradient's handles for the canvas, in world space: `{"kind", "a", "b", "c", "stops"}`
    /// or an empty string.
    fn gradient_handles_json(&self) -> String {
        let Some((id, ed)) = self.gradient_target().zip(self.editor.as_ref()) else {
            return String::new();
        };
        let Some(g) = ed.doc.gradient_world(id) else {
            return String::new();
        };
        let pt = |p: Point| serde_json::json!([p.x, p.y]);
        serde_json::json!({
            "kind": match g.kind {
                GradientKind::Linear => "linear",
                GradientKind::Radial => "radial",
            },
            "a": pt(g.a),
            "b": pt(g.b),
            "c": pt(g.c),
            "stops": g.stops.iter().map(|s| serde_json::json!({
                "p": pt(g.stop_point(s.offset)),
                "c": color_string(s.color),
                "o": s.offset,
            })).collect::<Vec<_>>(),
        })
        .to_string()
    }

    /// Replace the guide list as part of the current drag (merged into one undo step).
    fn set_guides_merging(&mut self, list: Vec<oxi_doc::Guide>) {
        if let Some(ed) = self.editor.as_mut() {
            let _ = ed.exec_merging(Command::SetGuides(list), GUIDE_KEY);
        }
        self.after_edit(None);
    }

    fn seal_history(&mut self) {
        if let Some(ed) = self.editor.as_mut() {
            ed.seal();
        }
    }

    /// The style the text panel shows: of the text being edited, else of the first selected
    /// text, else the one new text starts with.
    fn current_text_style(&self) -> TextStyle {
        let Some(ed) = &self.editor else {
            return self.text_default.clone();
        };
        if let Some(s) = &self.text {
            return s.style(ed);
        }
        for id in self.selection.ids() {
            if let Some(Kind::Text { style, .. }) = ed.doc.node(*id).map(|n| &n.kind) {
                return style.clone();
            }
        }
        self.text_default.clone()
    }

    /// The colour (`None`: the object's fill) and baseline of the letters being edited.
    fn current_text_marks(&self) -> (Option<[u8; 4]>, Baseline) {
        match (&self.text, &self.editor) {
            (Some(s), Some(ed)) => s.marks(ed),
            _ => (None, Baseline::Normal),
        }
    }

    /// End the text session, if any. Text left with nothing in it is removed (see
    /// `TextSession::finish`), and the canvas and selection follow.
    fn end_text(&mut self) {
        let Some(mut session) = self.text.take() else {
            return;
        };
        self.text_click = None;
        self.text_clicks = 0;
        if let Some(ed) = self.editor.as_mut() {
            if let Some(d) = session.finish(ed) {
                self.after_edit(Some(d.inflate(4.0, 4.0)));
            }
        }
    }

    /// Count a press on the text being edited: 1 for a single click, 2 for a double, 3 for a
    /// triple (and it stays 3 after that). A press counts as part of the run when it comes soon
    /// after the last one and lands about where it did.
    fn count_text_click(&mut self, p: Point, tol: f64) -> u32 {
        let now = Instant::now();
        let again = matches!(self.text_click,
            Some((t, q)) if now.duration_since(t).as_millis() < 450 && (p - q).hypot() <= tol.max(1.0) * 2.0);
        self.text_clicks = if again {
            (self.text_clicks + 1).min(3)
        } else {
            1
        };
        self.text_click = Some((now, p));
        self.text_clicks
    }

    /// Start editing the text object `id`, caret at `at` (or the end), and select it.
    fn begin_text_edit(&mut self, id: ObjId, at: Option<Point>) -> bool {
        let Some(ed) = self.editor.as_mut() else {
            return false;
        };
        let Some(mut session) = TextSession::edit(ed, id) else {
            return false;
        };
        if let Some(p) = at {
            session.place_caret(ed, p, false);
        }
        self.end_text();
        self.text = Some(session);
        self.select_text_owner(id);
        true
    }

    /// Select what the text `id` belongs to: a label is part of its shape, so the shape is
    /// what shows as selected while its label is edited.
    fn select_text_owner(&mut self, id: ObjId) {
        let owner = self
            .editor
            .as_ref()
            .and_then(|ed| ed.doc.label_target(id))
            .unwrap_or(id);
        self.selection.set(&[owner]);
    }

    /// The selected shape's label along its outline (or the one about to be made, while nothing
    /// is typed yet): the shape, the label if it exists, the outline as it runs with the label's
    /// start, distance and direction, and those three.
    fn label_along_of(&self) -> Option<AlongInfo> {
        let ed = self.editor.as_ref()?;
        let [id] = self.selection.ids() else {
            return None;
        };
        let (label, mode) = match ed.doc.label_of(*id) {
            Some(l) => (Some(l), ed.doc.node(l)?.attach.clone()?.mode),
            None => {
                let (target, mode) = self.text.as_ref()?.pending_label()?;
                (target == *id).then_some((None, mode))?
            }
        };
        let AttachMode::Along {
            start,
            dist,
            reverse,
        } = mode
        else {
            return None;
        };
        let path = ed.doc.label_path(*id, start, dist, reverse)?;
        Some(AlongInfo {
            target: *id,
            label,
            path,
            start,
            dist,
            reverse,
        })
    }

    /// Where the label tool's handles are: the point on the outline where the text starts, the
    /// direction away from the page's inside (where an offset lifts the text), the text's
    /// baseline there, and the outline itself thinned to a few hundred points.
    fn label_handles_json(&self) -> String {
        let Some(AlongInfo {
            path: a,
            start,
            dist,
            label,
            target,
            ..
        }) = self.label_along_of()
        else {
            return String::new();
        };
        // A curve with nothing drawn but its text: Align then goes by the page and other objects,
        // not by the curve the text runs along.
        let bare = self
            .editor
            .as_ref()
            .and_then(|ed| ed.doc.node(target))
            .is_some_and(|n| n.style.fill.is_none() && n.style.stroke.is_none());
        // Where the text ends along the line (the offset handle sits there, off its last letter).
        let (extent, body) = label
            .and_then(|l| self.editor.as_ref()?.doc.node(l))
            .and_then(|n| match &n.kind {
                Kind::Text { text, style, .. } => {
                    let w = oxi_text::layout(text, style, None).width;
                    let right = match style.align {
                        Align::Start | Align::Justify => w,
                        Align::Center => w / 2.0,
                        Align::End => 0.0,
                    };
                    Some((right, style.size * oxi_text::BODY))
                }
                _ => None,
            })
            .unwrap_or((0.0, 0.0));
        let s = if a.closed {
            start
        } else {
            start.clamp(0.0, a.length())
        };
        let Some((p, angle)) = a.at(s) else {
            return String::new();
        };
        let up = (angle.sin(), -angle.cos());
        // The text runs along the baseline, which is shorter than the path on the inside of a bend and
        // longer on the outside, so its end is `extent` further along that.
        let track = a.track(body);
        let u_end = track.u_of(s) + extent;
        let u_end = if a.closed {
            u_end
        } else {
            u_end.clamp(0.0, track.len())
        };
        let (pe, angle_e) = track.at(u_end).unwrap_or((p, angle));
        let eup = (angle_e.sin(), -angle_e.cos());
        let pts = a.points();
        let step = pts.len().div_ceil(300).max(1);
        let mut line: Vec<[f64; 2]> = pts.iter().step_by(step).map(|q| [q.x, q.y]).collect();
        if let Some(last) = pts.last().filter(|_| (pts.len() - 1) % step != 0) {
            line.push([last.x, last.y]);
        }
        serde_json::json!({
            "p": [p.x, p.y],
            "up": [up.0, up.1],
            "end": [pe.x, pe.y],
            "eup": [eup.0, eup.1],
            "dist": dist,
            "bare": bare,
            "line": line,
        })
        .to_string()
    }

    /// Put the label of `target` along its outline (making one, or switching the one it has
    /// from inside the shape) and begin editing it. False if the shape cannot carry text.
    fn label_along_begin(&mut self, target: ObjId) -> bool {
        let Some(ed) = self.editor.as_mut() else {
            return false;
        };
        if ed
            .doc
            .node(target)
            .is_none_or(|n| n.kind.label_frame().is_none())
        {
            return false;
        }
        let along = AttachMode::Along {
            start: 0.0,
            dist: 0.0,
            reverse: false,
        };
        let Some(label) = ed.doc.label_of(target) else {
            return self.label_begin_mode(target, along);
        };
        // Already being edited along the outline (a double click on it came first): keep that
        // session, with its caret and selection.
        let along_now = matches!(
            ed.doc
                .node(label)
                .and_then(|n| n.attach.as_ref())
                .map(|a| a.mode),
            Some(AttachMode::Along { .. })
        );
        if along_now && self.text.as_ref().and_then(|s| s.object()) == Some(label) {
            return true;
        }
        if let Some(Attach {
            mode: AttachMode::Inside { .. },
            ..
        }) = ed.doc.node(label).and_then(|n| n.attach.clone())
        {
            ed.seal();
            let cmd = ed
                .doc
                .set_attach_command(label, Some(Attach::new(target, along)));
            let dirty = ed.exec(cmd).ok().flatten();
            self.after_edit(dirty.map(|d| d.inflate(4.0, 4.0)));
        }
        self.begin_text_edit(label, None)
    }

    /// Like `label_begin_at`, but along the outline, and for paths too.
    fn label_along_at(&mut self, p: Point, tol: f64) -> bool {
        let scope = self.live_scope();
        let Some(ed) = self.editor.as_ref() else {
            return false;
        };
        let Some(h) = ed.doc.hit_test(p, tol) else {
            return false;
        };
        let pick = match scope {
            Some(s) if ed.doc.is_inside(h, s) => Pick::In(s),
            _ => Pick::Outermost,
        };
        let target = ed.doc.pick_target(h, pick);
        self.label_along_begin(target)
    }

    /// Double-click on a rectangle, ellipse or picture: write a label on it (a path is edited with
    /// the Node tool instead; see `label_selected`). What is picked follows the entered group.
    fn label_begin_at(&mut self, p: Point, tol: f64) -> bool {
        let scope = self.live_scope();
        let Some(ed) = self.editor.as_ref() else {
            return false;
        };
        let Some(h) = ed.doc.hit_test(p, tol) else {
            return false;
        };
        let pick = match scope {
            Some(s) if ed.doc.is_inside(h, s) => Pick::In(s),
            _ => Pick::Outermost,
        };
        let target = ed.doc.pick_target(h, pick);
        match ed.doc.node(target).map(|n| &n.kind) {
            Some(Kind::Rect { .. } | Kind::Ellipse { .. } | Kind::Image { .. }) => {
                self.label_begin(target)
            }
            _ => false,
        }
    }

    /// Edit the label of `target`, or start one: inside the shape, or along a path's line.
    fn label_begin(&mut self, target: ObjId) -> bool {
        let along = matches!(
            self.editor
                .as_ref()
                .and_then(|ed| ed.doc.node(target))
                .map(|n| &n.kind),
            Some(Kind::Path(_))
        );
        let mode = if along {
            AttachMode::Along {
                start: 0.0,
                dist: 0.0,
                reverse: false,
            }
        } else {
            AttachMode::default()
        };
        self.label_begin_mode(target, mode)
    }

    /// Edit the label of `target`, or start one in the given mode.
    fn label_begin_mode(&mut self, target: ObjId, mode: AttachMode) -> bool {
        let Some(ed) = self.editor.as_mut() else {
            return false;
        };
        if let Some(label) = ed.doc.label_of(target) {
            return self.begin_text_edit(label, None);
        }
        let Some(session) = TextSession::start_label(ed, target, self.text_default.clone(), mode)
        else {
            return false;
        };
        self.end_text();
        self.text = Some(session);
        self.selection.set(&[target]);
        true
    }

    /// The one selected rectangle whose radius the on-canvas handle edits.
    fn radius_target(&self) -> Option<ObjId> {
        let ed = self.editor.as_ref()?;
        match self.selection.ids() {
            [id] if matches!(ed.doc.node(*id)?.kind, Kind::Rect { .. }) => Some(*id),
            _ => None,
        }
    }

    /// Is everything selected a rectangle or an ellipse (so a scale drag can resize it live)?
    fn live_eligible(&self) -> bool {
        let Some(ed) = &self.editor else {
            return false;
        };
        !self.selection.is_empty()
            && self.selection.ids().iter().all(|id| {
                matches!(
                    ed.doc.node(*id).map(|n| &n.kind),
                    Some(Kind::Rect { .. } | Kind::Ellipse { .. })
                )
            })
    }

    /// Switch a scale drag from the stretched overlay to editing the shapes themselves: show
    /// them again in the tiles, and remember what they looked like to start from each frame.
    fn start_live(&mut self) {
        let Some(ed) = self.editor.as_mut() else {
            return;
        };
        ed.seal();
        let originals = self
            .selection
            .ids()
            .iter()
            .filter_map(|id| ed.doc.node(*id).cloned())
            .collect();
        self.live = Some(originals);
        self.live_edited = false;
        self.move_active = false;
        self.overlay_scene = None;
        self.scene = self.full_scene.clone();
    }

    /// Apply the drag's current transform to the original shapes. Absolute, so frames do not
    /// pile up, and all of them are one undo step.
    fn apply_live(&mut self) {
        let xf = self.xform;
        if xf == Affine::IDENTITY && !self.live_edited {
            return;
        }
        let dirty = {
            let (Some(ed), Some(originals)) = (self.editor.as_mut(), self.live.as_ref()) else {
                return;
            };
            let cmd = ed.doc.transform_command_from(originals, xf);
            ed.exec_merging(cmd, LIVE_RUN).ok().flatten()
        };
        self.live_edited = true;
        if dirty.is_some() {
            self.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
        }
    }

    /// The entered group changed: build the scene again with everything outside it faint (or
    /// back to normal) and draw every tile again.
    fn scope_changed(&mut self) {
        self.rebuild_scene();
        self.invalidate(KRect::new(-1e12, -1e12, 1e12, 1e12));
        self.request_tiles();
    }

    /// The entered group, if it still exists and still is a group (undo or delete can take it
    /// away, and then clicks are back to normal).
    fn live_scope(&mut self) -> Option<ObjId> {
        let s = self.scope?;
        let alive = self
            .editor
            .as_ref()
            .and_then(|e| e.doc.node(s))
            .is_some_and(|n| matches!(n.kind, Kind::Group { .. }));
        if !alive {
            self.scope = None;
        }
        self.scope
    }

    /// Step out of the entered group into the group around it, if any, and select the group
    /// that was left. False if no group was entered.
    fn leave_scope(&mut self) -> bool {
        let Some(s) = self.live_scope() else {
            return false;
        };
        let outer = self
            .editor
            .as_ref()
            .and_then(|e| e.doc.node(s))
            .and_then(|n| n.parent)
            .filter(|p| {
                self.editor
                    .as_ref()
                    .and_then(|e| e.doc.node(*p))
                    .is_some_and(|n| matches!(n.kind, Kind::Group { .. }))
            });
        self.scope = outer;
        self.selection.set(&[s]);
        true
    }

    /// The text object under `p`, if the topmost thing there is text.
    fn text_at(&self, p: Point, tol: f64) -> Option<ObjId> {
        let ed = self.editor.as_ref()?;
        let id = ed.doc.hit_test(p, tol)?;
        matches!(ed.doc.node(id)?.kind, Kind::Text { .. }).then_some(id)
    }

    /// Rebuild the whole render scene from the document.
    fn rebuild_scene(&mut self) {
        let Some(ed) = &self.editor else { return };
        let t0 = Instant::now();
        let mut scene = build_scene(&ed.doc);
        if let Some(scope) = self.dimmed_for {
            for o in Arc::make_mut(&mut scene.objects).iter_mut() {
                let obj = Arc::make_mut(o);
                dim_outside(&ed.doc, scope, obj);
            }
        }
        self.full_index = scene
            .objects
            .iter()
            .enumerate()
            .map(|(i, o)| (o.id, i))
            .collect();
        self.scene_epoch = ed.doc.structure_epoch();
        MAX_SCENE_BUILD_NS.fetch_max(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
        self.set_full_scene(scene);
    }

    fn set_full_scene(&mut self, scene: Scene) {
        let scene = Arc::new(scene);
        self.full_scene = Some(scene.clone());
        if !self.move_active {
            self.scene = Some(scene);
        }
    }

    /// A new object was added on top of the last layer: append it to the render scene
    /// instead of rebuilding everything. Returns false if the scene needs a rebuild.
    fn append_to_scene(&mut self, id: oxi_doc::ObjId) -> bool {
        let (Some(ed), Some(full)) = (&self.editor, self.full_scene.clone()) else {
            return false;
        };
        let on_top_layer = ed.doc.roots().last().is_some_and(|l| {
            ed.doc
                .node(*l)
                .is_some_and(|n| n.kind.children().last() == Some(&id))
        }) && ed.doc.node(id).and_then(|n| n.parent)
            == ed.doc.roots().last().copied();
        if !on_top_layer || ed.doc.structure_epoch() != self.scene_epoch + 1 {
            return false;
        }
        let mut objects = full.objects.clone();
        let list = Arc::make_mut(&mut objects);
        if let Some(mut o) = scene_object(&ed.doc, id) {
            if let Some(scope) = self.dimmed_for {
                dim_outside(&ed.doc, scope, &mut o);
            }
            self.full_index.insert(o.id, list.len());
            list.push(Arc::new(o));
        }
        self.scene_epoch = ed.doc.structure_epoch();
        self.set_full_scene(Scene {
            objects,
            hidden: Arc::default(),
        });
        true
    }

    /// Bring the render scene up to date after an edit. Edits that only change
    /// existing objects (move, restyle) patch just the shapes inside the dirty
    /// rectangle; adding or removing objects rebuilds everything.
    fn update_scene(&mut self, dirty: Option<KRect>) {
        let Some(ed) = &self.editor else { return };
        let (Some(full), Some(dirty)) = (self.full_scene.clone(), dirty) else {
            return self.rebuild_scene();
        };
        if ed.doc.structure_epoch() != self.scene_epoch {
            return self.rebuild_scene();
        }
        let t0 = Instant::now();
        let mut objects = full.objects.clone();
        let list = Arc::make_mut(&mut objects); // copies pointers only, never geometry
        for id in ed.doc.query_rect(dirty) {
            if let (Some(&i), Some(mut o)) = (self.full_index.get(&id.0), scene_object(&ed.doc, id))
            {
                if let Some(scope) = self.dimmed_for {
                    dim_outside(&ed.doc, scope, &mut o);
                }
                list[i] = Arc::new(o);
            }
        }
        MAX_SCENE_BUILD_NS.fetch_max(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
        self.set_full_scene(Scene {
            objects,
            hidden: Arc::default(),
        });
    }

    /// Forget every cached or in-flight tile that touches `rect` (world space), so it
    /// is rendered again from the current scene. The canvas keeps showing the old
    /// image until the replacement arrives, so nothing flashes.
    fn invalidate(&mut self, rect: KRect) {
        let hits = |k: &TileKey| {
            let t = tile_world_rect(k);
            t.x0 < rect.x1 && rect.x0 < t.x1 && t.y0 < rect.y1 && rect.y0 < t.y1
        };
        self.cache.retain(|k| !hits(k));
        self.delivered.retain(|k| !hits(k));
        // Anything still rendering may carry the old content.
        self.gen.bump();
        self.inflight.clear();
    }

    /// Request (or redeliver from cache) every tile the current view needs.
    fn request_tiles(&mut self) {
        let View {
            width,
            height,
            pan_x,
            pan_y,
            zoom_index,
            dpr,
        } = self.view;
        let (Some(scene), Some(pool)) = (self.scene.clone(), self.pool.as_ref()) else {
            return;
        };
        if width < 1.0 || height < 1.0 || self.canvas.is_null() {
            return;
        }
        // A new page size or unit repaints every tile (the white and the pasteboard move).
        let fill = self.editor.as_ref().map(|e| {
            let page = e.doc.page();
            let r = page.rect_of(0);
            PageFill {
                rect: Rect {
                    x0: r.x0 as f32,
                    y0: r.y0 as f32,
                    x1: r.x1 as f32,
                    y1: r.y1 as f32,
                },
                count: page.count,
                step: page.step() as f32,
                pasteboard: PASTEBOARD,
            }
        });
        if fill != self.page_fill {
            self.page_fill = fill;
            self.gen.bump();
            self.cache = TileCache::new(256 * 1024 * 1024);
            self.delivered.clear();
            self.inflight.clear();
            if !self.canvas.is_null() {
                unsafe { qobject::oxi_canvas_clear(self.canvas) };
            }
        }
        let zoom_key = zoom_index * 1000 + (dpr * 100.0).round() as i32;
        if zoom_key != self.zoom_key {
            // New zoom or DPR: everything in flight is stale, and the canvas dropped its tiles.
            self.gen.bump();
            self.zoom_key = zoom_key;
            self.delivered.clear();
            self.inflight.clear();
        }
        let scale = level_scale(zoom_index) * dpr as f32;
        let ts = TILE_SIZE as f64;
        let tx0 = (pan_x / ts).floor() as i32;
        let tx1 = ((pan_x + width) / ts).floor() as i32;
        let ty0 = (pan_y / ts).floor() as i32;
        let ty1 = ((pan_y + height) / ts).floor() as i32;
        // Forget bookkeeping for tiles the canvas pruned (outside the view +-2 tiles).
        self.delivered
            .retain(|k| k.x >= tx0 - 2 && k.x <= tx1 + 2 && k.y >= ty0 - 2 && k.y <= ty1 + 2);
        for ty in ty0..=ty1 {
            for tx in tx0..=tx1 {
                let key = TileKey {
                    zoom_level: zoom_key,
                    x: tx,
                    y: ty,
                };
                if self.delivered.contains(&key) || self.inflight.contains(&key) {
                    continue;
                }
                if let Some(tile) = self.cache.get(&key) {
                    unsafe { give_tile(self.canvas, key, &tile) };
                    self.delivered.insert(key);
                } else {
                    pool.submit(
                        scene.clone(),
                        TileRequest::new(key, scale).with_page(self.page_fill),
                        self.gen.token(),
                    );
                    self.inflight.insert(key);
                }
            }
        }
    }

    /// Render the selection into the overlay layer, for the tiles that cover it. The
    /// range extends one view-size beyond the window so a drag can slide it into view.
    fn request_overlay(&mut self, bounds: KRect) {
        let View {
            width,
            height,
            pan_x,
            pan_y,
            zoom_index,
            dpr,
        } = self.view;
        let (Some(scene), Some(pool)) = (self.overlay_scene.clone(), self.pool.as_ref()) else {
            return;
        };
        let scale = level_scale(zoom_index) * dpr as f32;
        let ts = TILE_SIZE as f64;
        let s = scale as f64;
        let range = |lo: f64, hi: f64| ((lo / ts).floor() as i32, (hi / ts).floor() as i32);
        let (sx0, sx1) = range(bounds.x0 * s, bounds.x1 * s);
        let (sy0, sy1) = range(bounds.y0 * s, bounds.y1 * s);
        let (vx0, vx1) = range(pan_x - width, pan_x + 2.0 * width);
        let (vy0, vy1) = range(pan_y - height, pan_y + 2.0 * height);
        let (x0, x1, y0, y1) = (sx0.max(vx0), sx1.min(vx1), sy0.max(vy0), sy1.min(vy1));
        let zoom_key = zoom_index * 1000 + (dpr * 100.0).round() as i32;
        let mut n = 0;
        for ty in y0..=y1 {
            for tx in x0..=x1 {
                if n >= 600 {
                    return;
                }
                n += 1;
                let key = TileKey {
                    zoom_level: zoom_key + OVERLAY_KEY_OFFSET,
                    x: tx,
                    y: ty,
                };
                pool.submit(
                    scene.clone(),
                    TileRequest::new(key, scale).as_layer(),
                    self.gen.token(),
                );
                self.inflight.insert(key);
            }
        }
    }

    /// The box of the selection with what it draws beyond its shape: shadows.
    fn selection_ink_bounds(&self) -> Option<KRect> {
        let ed = self.editor.as_ref()?;
        self.selection
            .ids()
            .iter()
            .filter_map(|id| ed.doc.subtree_ink_bounds(*id))
            .chain(self.selection.bounds(&ed.doc))
            .reduce(|a, b| a.union(b))
    }

    /// Leave drag mode: background tiles render the full scene again.
    fn end_move(&mut self) {
        self.move_active = false;
        self.overlay_scene = None;
        self.scene = self.full_scene.clone();
    }

    /// After an edit: new scene, re-render what changed, refresh the selection.
    /// Run a path-rewriting edit on the selection and report the result code shared by the
    /// path commands: 0 done, 1 not applicable, 3 anything else. An edit may name a new
    /// object, which then becomes the selection. Node editing is left because the path
    /// being edited may be gone.
    fn rewrite_selection_impl(
        &mut self,
        edit: impl FnOnce(&mut Editor, &[ObjId]) -> Result<(Option<KRect>, Option<ObjId>), DocError>,
    ) -> i32 {
        let ids = self.selection.ids().to_vec();
        let Some(ed) = self.editor.as_mut() else {
            return 3;
        };
        ed.seal();
        match edit(ed, &ids) {
            Ok((dirty, new)) => {
                self.node_obj = None;
                self.node_sel = None;
                self.node_grab = None;
                self.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
                if let Some(id) = new {
                    self.selection.set(&[id]);
                }
                0
            }
            Err(DocError::NothingToDo | DocError::WrongKind(_)) => 1,
            Err(_) => 3,
        }
    }

    /// `shape` with the colours last picked: a closed shape gets the fill (or none) and the stroke
    /// (or none); an open path or a line is only ever a stroke, so it takes just the stroke colour.
    fn with_picked_colours(&self, mut shape: tools::NewShape) -> tools::NewShape {
        let fill = parse_color(&self.new_fill.to_string());
        let stroke = parse_color(&self.new_stroke.to_string());
        let closed = shape.style.fill.is_some();
        if closed {
            if !self.new_fill_on {
                shape.style.fill = None;
            } else if let Some(c) = fill {
                shape.style.fill = Some(Paint::Solid(c));
            }
        }
        if closed && !self.new_stroke_on {
            shape.style.stroke = None;
        } else if let Some(k) = shape.style.stroke.as_mut() {
            if let Some(c) = stroke {
                k.paint = Paint::Solid(c);
            }
            k.dash = dash_for(self.new_dash, k.width);
        }
        shape
    }

    fn after_edit(&mut self, dirty: Option<KRect>) {
        self.last_edit = Instant::now();
        self.edits = self.edits.wrapping_add(1);
        self.update_scene(dirty);
        if let Some(d) = dirty {
            self.invalidate(d);
        }
        if let Some(ed) = &self.editor {
            self.selection.retain_existing(&ed.doc);
        }
        self.request_tiles();
    }
}

impl qobject::Backend {
    fn rewrite_selection(
        mut self: Pin<&mut Self>,
        edit: impl FnOnce(&mut Editor, &[ObjId]) -> Result<(Option<KRect>, Option<ObjId>), DocError>,
    ) -> i32 {
        let status = self
            .as_mut()
            .rust_mut()
            .get_mut()
            .rewrite_selection_impl(edit);
        self.sync();
        status
    }

    /// # Safety
    /// `canvas` must be a live `TileCanvas` (or null) that outlives this backend's use of it.
    pub unsafe fn attach_canvas(mut self: Pin<&mut Self>, canvas: *mut QObject) {
        self.as_mut().rust_mut().canvas = canvas;
        self.as_mut().rust_mut().sent_limits = None;
        if self.pool.is_some() {
            return;
        }
        agent::start(&self);
        // Wake the GUI thread when a worker finishes a tile (coalesced).
        let qt: CxxQtThread<qobject::Backend> = self.qt_thread();
        let pending = Arc::new(AtomicBool::new(false));
        let notify: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            if !pending.swap(true, Ordering::AcqRel) {
                let pending = pending.clone();
                let _ = qt.queue(move |backend| {
                    pending.store(false, Ordering::Release);
                    backend.pump();
                });
            }
        });
        // Leave headroom for the GUI thread: workers that saturate every core starve it.
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        let threads = std::env::var("OXIMAROON_THREADS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or_else(|| cores.saturating_sub(1).max(1));
        // Debug knob: slow every tile down to make the zoom preview easy to see.
        let delay = std::env::var("OXIMAROON_DELAY_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .map(std::time::Duration::from_millis);
        let make = move || -> Box<dyn Renderer> {
            match delay {
                Some(d) => Box::new(SlowRenderer(VelloCpuRenderer::new(), d)),
                None => Box::new(VelloCpuRenderer::new()),
            }
        };
        let pool = TilePool::with_notifier(threads, make, notify);
        self.as_mut().rust_mut().pool = Some(pool);
    }

    pub fn load_demo(mut self: Pin<&mut Self>, objects: i32) {
        let ed = demo_document(objects.max(0) as usize);
        self.as_mut().rust_mut().get_mut().install_editor(ed);
        self.sync();
    }

    /// Apply a style change to the selection as a merging edit: a run of changes of the
    /// same `kind` on the same objects (a slider drag) is one undo step.
    fn restyle(self: Pin<&mut Self>, kind: u64, f: impl Fn(&mut Style)) {
        self.restyle_on(None, kind, f);
    }

    /// `restyle` of the selection, or of `ids` when given (a label being edited is not what is
    /// selected: its shape is, but the colour belongs to the text).
    fn restyle_on(
        mut self: Pin<&mut Self>,
        ids: Option<Vec<ObjId>>,
        kind: u64,
        f: impl Fn(&mut Style),
    ) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            if this.selection.is_empty() || this.move_active {
                return;
            }
            let ids = ids.unwrap_or_else(|| this.selection.ids().to_vec());
            let Some(ed) = this.editor.as_mut() else {
                return;
            };
            let cmd = ed.doc.restyle_command(&ids, f);
            if matches!(&cmd, Command::Batch(c) if c.is_empty()) {
                return;
            }
            // Same kind on the same objects: same run.
            let key = ids.iter().fold(0xcbf2_9ce4_8422_2325 ^ kind, |h, id| {
                (h ^ id.0).wrapping_mul(0x0100_0000_01b3)
            });
            let dirty = ed.exec_merging(cmd, key).ok().flatten();
            this.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
        }
        self.sync();
    }

    pub fn seal_preview(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().get_mut().seal_history();
    }

    pub fn revert_preview(self: Pin<&mut Self>, stroke: bool) {
        // The same key `set_fill` (1) and `set_stroke` (2) merge their edits under.
        self.discard_run_of(if stroke { 2 } else { 1 });
    }

    pub fn revert_gradient_preview(self: Pin<&mut Self>) {
        // The key `set_fill_gradient` merges under.
        self.discard_run_of(20);
    }

    pub fn history_mark(mut self: Pin<&mut Self>) -> i32 {
        let this = self.as_mut().rust_mut().get_mut();
        this.seal_history();
        this.editor.as_ref().map_or(0, |ed| ed.undo_depth() as i32)
    }

    pub fn discard_to(mut self: Pin<&mut Self>, mark: i32) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            let Some(ed) = this.editor.as_mut() else {
                return;
            };
            let Ok(dirty) = ed.discard_to(mark.max(0) as usize) else {
                return;
            };
            if let Some(area) = dirty.into_iter().reduce(|a, b| a.union(b)) {
                this.after_edit(Some(area.inflate(4.0, 4.0)));
            }
        }
        self.sync();
    }

    fn discard_run_of(mut self: Pin<&mut Self>, kind: u64) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            let key = this
                .selection
                .ids()
                .iter()
                .fold(0xcbf2_9ce4_8422_2325 ^ kind, |h, id| {
                    (h ^ id.0).wrapping_mul(0x0100_0000_01b3)
                });
            let Some(ed) = this.editor.as_mut() else {
                return;
            };
            let Ok(Some(dirty)) = ed.discard_run(key) else {
                return;
            };
            this.after_edit(dirty.map(|d| d.inflate(4.0, 4.0)));
        }
        self.sync();
    }

    pub fn set_fill(mut self: Pin<&mut Self>, color: &QString, on: bool) {
        let Some(c) = parse_color(&String::from(color)) else {
            return;
        };
        // What the next shape is filled with, selected or not.
        self.as_mut()
            .set_new_fill(QString::from(color_string(c).as_str()));
        self.as_mut().set_new_fill_on(on);
        if on {
            // Typing in a text: the colour goes onto the selected letters, or at a caret onto the
            // ones typed next. Only when all of the text is selected is it the object's fill.
            let routed = {
                let this = self.as_mut().rust_mut().get_mut();
                match (this.text.as_mut(), this.editor.as_mut()) {
                    (Some(sess), Some(ed)) => sess.set_color(ed, c).ok().flatten(),
                    _ => None,
                }
            };
            if let Some(dirty) = routed {
                if dirty.is_some() {
                    self.as_mut()
                        .rust_mut()
                        .get_mut()
                        .after_edit(dirty.map(|d| d.inflate(4.0, 4.0)));
                }
                self.sync();
                return;
            }
        }
        // The text being edited, if any: for a label that is not what is selected.
        let editing: Option<Vec<ObjId>> = self
            .text
            .as_ref()
            .and_then(|t| t.object())
            .map(|id| vec![id]);
        self.as_mut().restyle_on(editing.clone(), 1, move |s| {
            s.fill = on.then_some(Paint::Solid(c));
        });
        // A text given one colour for all of it loses the patches of other colours, in the same
        // undo step as the fill (the same merge key as `restyle` uses).
        if on {
            let this = self.as_mut().rust_mut().get_mut();
            let ids = editing.unwrap_or_else(|| this.selection.ids().to_vec());
            if let Some(ed) = this.editor.as_mut() {
                if let Some(cmd) = ed.clear_text_colours_command(&ids) {
                    let key = ids.iter().fold(0xcbf2_9ce4_8422_2325 ^ 1, |h, id| {
                        (h ^ id.0).wrapping_mul(0x0100_0000_01b3)
                    });
                    let dirty = ed.exec_merging(cmd, key).ok().flatten();
                    this.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
                }
            }
            self.sync();
        }
    }

    pub fn gradient_press(mut self: Pin<&mut Self>, x: f64, y: f64, tol: f64) -> i32 {
        let p = Point::new(x, y);
        let code = {
            let this = self.as_mut().rust_mut().get_mut();
            this.seal_history();
            this.grad_drag = None;
            let Some(ed) = this.editor.as_mut() else {
                return 0;
            };
            // 1. A handle of the gradient already showing, else a click on its line adds a stop.
            let shown = this
                .selection
                .ids()
                .first()
                .copied()
                .filter(|_| this.selection.ids().len() == 1)
                .and_then(|id| ed.doc.gradient_world(id).map(|g| (id, g)));
            if let Some((id, g)) = shown {
                // Ends and axes come first in the list, so on a tie they beat a stop under them.
                let mut best: Option<(f64, GradHandle)> = None;
                for (h, hp) in g.handles() {
                    let d = (hp - p).hypot();
                    if d <= tol && best.is_none_or(|(bd, _)| d < bd - 1e-9) {
                        best = Some((d, h));
                    }
                }
                if let Some((_, h)) = best {
                    this.grad_drag = Some(GradDrag::Handle { id, handle: h });
                    1
                } else if g.distance_to_track(p) <= tol {
                    let t = g.along(p).unwrap_or(0.5).clamp(0.0, 1.0) as f32;
                    let (g2, idx) = g.with_stop_at(t);
                    if let Some(cmd) = ed.doc.set_gradient_world_command(id, &g2) {
                        let dirty = ed.exec(cmd).ok().flatten();
                        this.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
                    }
                    this.grad_drag = Some(GradDrag::Handle {
                        id,
                        handle: GradHandle::Stop(idx),
                    });
                    1
                } else {
                    0
                }
            } else {
                0
            }
        };
        if code == 1 {
            self.sync();
            return 1;
        }
        // 2. Otherwise the shape under the pointer is selected and a drag makes it a gradient.
        let started = {
            let this = self.as_mut().rust_mut().get_mut();
            let Some(ed) = this.editor.as_ref() else {
                return 0;
            };
            match ed.doc.hit_test(p, tol) {
                Some(id) => {
                    this.selection.set(&[id]);
                    let stops = ed
                        .doc
                        .gradient_start_stops(id, oxi_doc::tools::DEFAULT_FILL);
                    this.grad_drag = Some(GradDrag::Create {
                        id,
                        start: p,
                        stops,
                    });
                    true
                }
                None => {
                    this.selection.set(&[]);
                    false
                }
            }
        };
        self.sync();
        if started {
            2
        } else {
            0
        }
    }

    pub fn gradient_drag(mut self: Pin<&mut Self>, x: f64, y: f64, flags: i32) {
        let to = Point::new(x, y);
        {
            let this = self.as_mut().rust_mut().get_mut();
            let Some(drag) = this.grad_drag.clone() else {
                return;
            };
            let Some(ed) = this.editor.as_mut() else {
                return;
            };
            let (id, g) = match drag {
                GradDrag::Handle { id, handle } => {
                    let Some(g) = ed.doc.gradient_world(id) else {
                        return;
                    };
                    let mut to = to;
                    if flags & 1 != 0 {
                        // Shift: keep the line at a multiple of 45 degrees from the handle's partner.
                        let from = match handle {
                            GradHandle::Start => Some(g.b),
                            GradHandle::End | GradHandle::AxisX | GradHandle::AxisY => Some(g.a),
                            _ => None,
                        };
                        if let Some(f) = from {
                            to = snap_45(f, to);
                        }
                    }
                    (id, g.moved(handle, to))
                }
                GradDrag::Create { id, start, stops } => {
                    if (to - start).hypot() < 1e-6 {
                        return;
                    }
                    let to = if flags & 1 != 0 {
                        snap_45(start, to)
                    } else {
                        to
                    };
                    let kind = if flags & 2 != 0 {
                        GradientKind::Radial
                    } else {
                        GradientKind::Linear
                    };
                    (
                        id,
                        oxi_doc::gradient::Geometry::from_drag(kind, start, to, &stops),
                    )
                }
            };
            let Some(cmd) = ed.doc.set_gradient_world_command(id, &g) else {
                return;
            };
            let key = id.0.wrapping_mul(0x0100_0000_01b3) ^ 0xcbf2_9ce4_8422_2325 ^ 30;
            let dirty = ed.exec_merging(cmd, key).ok().flatten();
            this.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
        }
        self.sync();
    }

    pub fn gradient_release(mut self: Pin<&mut Self>) {
        let this = self.as_mut().rust_mut().get_mut();
        this.seal_history();
        this.grad_drag = None;
    }

    pub fn set_fill_gradient(
        mut self: Pin<&mut Self>,
        kind: i32,
        angle: f64,
        stops: &QString,
        merge: bool,
    ) {
        let kind = match kind {
            1 => GradientKind::Linear,
            2 => GradientKind::Radial,
            _ => return,
        };
        let Some(stops) = parse_stops(&String::from(stops)) else {
            return;
        };
        let angle = if angle.is_finite() { angle } else { 0.0 };
        if !merge {
            self.as_mut().rust_mut().get_mut().seal_history();
        }
        {
            let this = self.as_mut().rust_mut().get_mut();
            if this.selection.is_empty() || this.move_active {
                return;
            }
            let Some(ed) = this.editor.as_mut() else {
                return;
            };
            let cmd = ed
                .doc
                .gradient_fill_command(this.selection.ids(), kind, angle, &stops);
            if matches!(&cmd, Command::Batch(c) if c.is_empty()) {
                return;
            }
            // A different key from the solid-colour edits, so the two never merge.
            let key = this
                .selection
                .ids()
                .iter()
                .fold(0xcbf2_9ce4_8422_2325 ^ 20, |h, id| {
                    (h ^ id.0).wrapping_mul(0x0100_0000_01b3)
                });
            // Always keyed: the first edit of a drag (merge false, history sealed above) starts a
            // step that the rest of the drag (merge true) then joins.
            let dirty = ed.exec_merging(cmd, key).ok().flatten();
            this.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
        }
        self.sync();
    }

    pub fn set_stroke(mut self: Pin<&mut Self>, color: &QString, on: bool) {
        let Some(c) = parse_color(&String::from(color)) else {
            return;
        };
        self.as_mut()
            .set_new_stroke(QString::from(color_string(c).as_str()));
        self.as_mut().set_new_stroke_on(on);
        self.restyle(2, move |s| {
            if !on {
                s.stroke = None;
            } else if let Some(k) = s.stroke.as_mut() {
                k.paint = Paint::Solid(c);
            } else {
                s.stroke = Some(Stroke::solid(c, 1.0));
            }
        });
    }

    /// A discrete transparency change (a different kind, a swap): sealed off from what came
    /// before so it is an undo step of its own, then applied as a merging edit under `kind`.
    fn restyle_transparency(
        mut self: Pin<&mut Self>,
        kind: u64,
        f: impl Fn(Transparency) -> Transparency,
    ) {
        self.as_mut().rust_mut().get_mut().seal_history();
        self.restyle(kind, move |s| s.transparency = f(s.transparency));
    }

    pub fn set_transparency_mode_to(self: Pin<&mut Self>, mode: i32) {
        let mode = match mode {
            0 => TransparencyMode::None,
            1 => TransparencyMode::Flat,
            2 => TransparencyMode::Linear,
            3 => TransparencyMode::Radial,
            _ => return,
        };
        self.restyle_transparency(10, move |t| t.to_mode(mode));
    }

    pub fn set_transparency_start_to(self: Pin<&mut Self>, percent: f64) {
        self.restyle(11, move |s| {
            s.transparency = s.transparency.with_start(percent / 100.0);
        });
    }

    pub fn set_transparency_end_to(self: Pin<&mut Self>, percent: f64) {
        self.restyle(12, move |s| {
            s.transparency = s.transparency.with_end(percent / 100.0);
        });
    }

    pub fn set_transparency_angle_to(self: Pin<&mut Self>, degrees: f64) {
        self.restyle(13, move |s| {
            s.transparency = s.transparency.with_angle(degrees);
        });
    }

    pub fn swap_transparency(self: Pin<&mut Self>) {
        self.restyle_transparency(14, Transparency::swapped);
    }

    pub fn set_shadow_on_to(mut self: Pin<&mut Self>, on: bool) {
        self.as_mut().rust_mut().get_mut().seal_history();
        self.restyle(30, move |s| {
            s.shadow = on.then(|| s.shadow.unwrap_or_else(Shadow::soft));
        });
    }

    /// Change one part of the shadow of each selected shape that has one.
    fn restyle_shadow(self: Pin<&mut Self>, kind: u64, f: impl Fn(&mut Shadow)) {
        self.restyle(kind, move |s| {
            if let Some(sh) = s.shadow.as_mut() {
                f(sh);
            }
        });
    }

    pub fn set_shadow_x_to(self: Pin<&mut Self>, v: f64) {
        self.restyle_shadow(31, move |sh| sh.dx = v);
    }

    pub fn set_shadow_y_to(self: Pin<&mut Self>, v: f64) {
        self.restyle_shadow(32, move |sh| sh.dy = v);
    }

    pub fn set_shadow_blur_to(self: Pin<&mut Self>, v: f64) {
        self.restyle_shadow(33, move |sh| sh.blur = v.max(0.0));
    }

    pub fn set_shadow_offset_to(self: Pin<&mut Self>, dx: f64, dy: f64) {
        if !dx.is_finite() || !dy.is_finite() {
            return;
        }
        self.restyle(36, move |s| {
            let mut sh = s.shadow.unwrap_or_else(Shadow::soft);
            sh.dx = dx;
            sh.dy = dy;
            s.shadow = Some(sh);
        });
    }

    pub fn set_shadow_colour_to(self: Pin<&mut Self>, color: &QString, on: bool) {
        let Some(c) = parse_color(&String::from(color)) else {
            return;
        };
        // Colours a shadow that is there and never makes one (the Object card and the Shadow tool do):
        // of several shapes, the ones without a shadow stay as they are.
        self.restyle(35, move |s| {
            s.shadow = if on {
                s.shadow.map(|mut sh| {
                    // The colour's own alpha is not used: how dark the shadow is stays what it was.
                    sh.color = [c[0], c[1], c[2], sh.color[3]];
                    sh
                })
            } else {
                None
            };
        });
    }

    pub fn revert_shadow_preview(self: Pin<&mut Self>) {
        self.discard_run_of(35);
    }

    /// The labels of the selected shapes.
    fn selected_labels(&self) -> Vec<ObjId> {
        self.editor
            .as_ref()
            .map(|ed| self.selection.labels(&ed.doc))
            .unwrap_or_default()
    }

    /// The run key the label colour's edits merge under: one preview after another is one undo step.
    fn label_run_key(ids: &[ObjId]) -> u64 {
        ids.iter().fold(0xcbf2_9ce4_8422_2325 ^ 37, |h, id| {
            (h ^ id.0).wrapping_mul(0x0100_0000_01b3)
        })
    }

    pub fn set_label_colour_to(mut self: Pin<&mut Self>, color: &QString) {
        let Some(c) = parse_color(&String::from(color)) else {
            return;
        };
        let labels = self.selected_labels();
        if labels.is_empty() {
            return;
        }
        self.as_mut()
            .restyle_on(Some(labels.clone()), 37, move |s| {
                s.fill = Some(Paint::Solid(c));
            });
        // A label given one colour for all of it loses the patches of other colours, in the same
        // undo step.
        let this = self.as_mut().rust_mut().get_mut();
        if let Some(ed) = this.editor.as_mut() {
            if let Some(cmd) = ed.clear_text_colours_command(&labels) {
                let dirty = ed
                    .exec_merging(cmd, Self::label_run_key(&labels))
                    .ok()
                    .flatten();
                this.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
            }
        }
        self.sync();
    }

    pub fn revert_label_preview(mut self: Pin<&mut Self>) {
        let labels = self.selected_labels();
        {
            let this = self.as_mut().rust_mut().get_mut();
            let key = Self::label_run_key(&labels);
            let Some(ed) = this.editor.as_mut() else {
                return;
            };
            let Ok(Some(dirty)) = ed.discard_run(key) else {
                return;
            };
            this.after_edit(dirty.map(|d| d.inflate(4.0, 4.0)));
        }
        self.sync();
    }

    pub fn shadow_tool_press(mut self: Pin<&mut Self>, x: f64, y: f64, tol: f64) -> bool {
        let grabbed = {
            let this = self.as_mut().rust_mut().get_mut();
            this.seal_history();
            this.shadow_drag = None;
            let Some(ed) = this.editor.as_ref() else {
                return false;
            };
            let p = Point::new(x, y);
            // The handle of the shape already selected, if the press is on it.
            let handle = match this.selection.ids() {
                [id] => ed
                    .doc
                    .subtree_bounds(*id)
                    .zip(ed.doc.node(*id))
                    .map(|(b, n)| {
                        let off = n.style.shadow.map_or(oxi_doc::kurbo::Vec2::ZERO, |s| {
                            oxi_doc::kurbo::Vec2::new(s.dx, s.dy)
                        });
                        (b.center(), b.center() + off * SHADOW_HANDLE_REACH)
                    }),
                _ => None,
            };
            match handle {
                Some((c, h)) if (h - p).hypot() <= tol => {
                    this.shadow_drag = Some(c);
                    true
                }
                _ => {
                    // Anywhere else: the shape under the pointer is the one to give a shadow.
                    let hit = ed
                        .doc
                        .hit_test(p, tol)
                        .map(|h| ed.doc.pick_target(h, Pick::Outermost));
                    match hit {
                        Some(id) => this.selection.set(&[id]),
                        None => this.selection.clear(),
                    }
                    false
                }
            }
        };
        if !grabbed {
            self.as_mut().sync();
        }
        grabbed
    }

    /// The handle follows the pointer as fast as the tiles can be drawn, not faster: every step
    /// cancels the tiles still being drawn, so with a step for each mouse move none would finish
    /// until the pointer stopped, and some would show the new shadow while others showed the old.
    /// A move that comes while tiles are still being drawn is kept and made when they are done.
    pub fn shadow_handle_drag(mut self: Pin<&mut Self>, x: f64, y: f64) {
        if self.shadow_drag.is_none() {
            return;
        }
        let this = self.as_mut().rust_mut().get_mut();
        if !this.inflight.is_empty() {
            this.shadow_pending = Some(Point::new(x, y));
            return;
        }
        this.shadow_pending = None;
        self.shadow_handle_to(x, y);
    }

    /// Make the move kept by `shadow_handle_drag`, if there is one.
    fn flush_shadow_pending(mut self: Pin<&mut Self>) {
        let this = self.as_mut().rust_mut().get_mut();
        if this.shadow_drag.is_none() || !this.inflight.is_empty() {
            return;
        }
        if let Some(p) = this.shadow_pending.take() {
            self.shadow_handle_to(p.x, p.y);
        }
    }

    fn shadow_handle_to(self: Pin<&mut Self>, x: f64, y: f64) {
        let Some(c) = self.shadow_drag else {
            return;
        };
        // The shadow moves by a fraction of what the handle does, for finer control. It does not go
        // so far that the blur's reach runs away.
        let mut v = (Point::new(x, y) - c) / SHADOW_HANDLE_REACH;
        let len = v.hypot();
        if len > 300.0 {
            v *= 300.0 / len;
        }
        self.set_shadow_offset_to(v.x, v.y);
    }

    pub fn shadow_handle_release(mut self: Pin<&mut Self>) {
        // Where the pointer was left is where the shadow ends up.
        if let Some(p) = self.as_mut().rust_mut().get_mut().shadow_pending.take() {
            self.as_mut().shadow_handle_to(p.x, p.y);
        }
        let this = self.as_mut().rust_mut().get_mut();
        this.shadow_drag = None;
        this.seal_history();
    }

    pub fn set_shadow_opacity_to(self: Pin<&mut Self>, percent: f64) {
        self.restyle_shadow(34, move |sh| {
            sh.color[3] = (percent.clamp(0.0, 100.0) * 2.55).round() as u8;
        });
    }

    pub fn set_stroke_dash(mut self: Pin<&mut Self>, kind: i32) {
        if !(0..DASH_PRESETS.len() as i32).contains(&kind) {
            return;
        }
        self.as_mut().set_new_dash(kind);
        self.restyle(4, move |s| {
            if let Some(k) = s.stroke.as_mut() {
                k.dash = dash_for(kind, k.width);
            }
        });
    }

    pub fn set_stroke_width(self: Pin<&mut Self>, width: f64) {
        let w = width.clamp(0.0, 10_000.0);
        self.restyle(3, move |s| {
            if let Some(k) = s.stroke.as_mut() {
                // Dashes are measured in line widths: they grow and shrink with the line.
                if let Some(d) = k.dash.as_mut() {
                    let f = w.max(1.0) / k.width.max(1.0);
                    d.pattern.iter_mut().for_each(|v| *v *= f);
                }
                k.width = w;
            }
        });
    }

    /// Publish the pen path (with a rubber band to `cursor`, if given) to the UI.
    fn pen_refresh(mut self: Pin<&mut Self>, cursor: Option<Point>, tol: f64) {
        let (svg, anchors, closable) = {
            let pen = &self.pen;
            let svg = match cursor {
                Some(c) if !pen.is_empty() && !pen.closed => pen.preview(c).to_svg(),
                _ => pen.to_bezpath().to_svg(),
            };
            let anchors: Vec<[f64; 6]> = pen
                .anchors
                .iter()
                .map(|a| {
                    let (i, o) = (a.control_in(), a.control_out());
                    [a.pos.x, a.pos.y, i.x, i.y, o.x, o.y]
                })
                .collect();
            let closable = cursor.is_some_and(|c| pen.hits_start(c, tol));
            (
                svg,
                serde_json::to_string(&anchors).unwrap_or_default(),
                closable,
            )
        };
        self.as_mut().set_pen_svg(QString::from(svg.as_str()));
        self.as_mut()
            .set_pen_anchors(QString::from(anchors.as_str()));
        self.as_mut().set_pen_closable(closable);
    }

    /// Add the finished pen path to the document and select it.
    fn pen_commit(mut self: Pin<&mut Self>) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            let path = std::mem::take(&mut this.pen);
            this.pen_dragging = None;
            let for_label = std::mem::take(&mut this.pen_for_label);
            let (Some(mut shape), Some(layer)) = (
                tools::shape_from_pen(&path).map(|s| this.with_picked_colours(s)),
                this.target_layer(),
            ) else {
                return;
            };
            if for_label {
                // A line for text to follow draws nothing of its own.
                shape.style.fill = None;
                shape.style.stroke = None;
            }
            let Some(ed) = this.editor.as_mut() else {
                return;
            };
            let Ok((id, dirty)) = ed.add_shape(layer, shape) else {
                return;
            };
            this.selection.set(&[id]);
            if !this.append_to_scene(id) {
                this.rebuild_scene();
            }
            if let Some(d) = dirty {
                this.invalidate(d.inflate(2.0, 2.0));
            }
            this.request_tiles();
            if for_label {
                let along = AttachMode::Along {
                    start: 0.0,
                    dist: 0.0,
                    reverse: false,
                };
                this.label_begin_mode(id, along);
            }
        }
        self.as_mut().pen_refresh(None, 0.0);
        self.sync();
    }

    pub fn pen_press(mut self: Pin<&mut Self>, x: f64, y: f64, tol: f64, flags: i32) -> bool {
        let p = Point::new(x, y);
        let closes = self.pen.hits_start(p, tol);
        if closes {
            self.as_mut().rust_mut().get_mut().pen.close();
            self.as_mut().pen_commit();
            return true;
        }
        {
            let this = self.as_mut().rust_mut().get_mut();
            this.pen.curves = this.pen_curves;
            // Alt flips the mode for this one point: a smooth point with Curves off, a corner with it on.
            let smooth = this.pen_curves != (flags & FLAG_FROM_CENTER != 0);
            let i = this.pen.push_with(p, smooth);
            this.pen_dragging = Some(i);
        }
        self.pen_refresh(Some(p), tol);
        false
    }

    pub fn pen_drag(mut self: Pin<&mut Self>, x: f64, y: f64) {
        let cursor = Point::new(x, y);
        {
            let this = self.as_mut().rust_mut().get_mut();
            let Some(i) = this.pen_dragging else { return };
            let drag = cursor - this.pen.anchors[i].pos;
            this.pen.set_drag(i, drag);
        }
        self.pen_refresh(Some(cursor), 0.0);
    }

    pub fn pen_release(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().get_mut().pen_dragging = None;
    }

    pub fn pen_hover(mut self: Pin<&mut Self>, x: f64, y: f64, tol: f64) {
        {
            // The mode may have been switched since the last click: the rubber band follows it.
            let this = self.as_mut().rust_mut().get_mut();
            this.pen.curves = this.pen_curves;
        }
        if !self.pen.is_empty() {
            self.pen_refresh(Some(Point::new(x, y)), tol);
        }
    }

    pub fn pen_finish(self: Pin<&mut Self>) {
        if self.pen.is_valid() {
            self.pen_commit();
        } else {
            self.pen_cancel();
        }
    }

    pub fn pen_cancel(mut self: Pin<&mut Self>) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            this.pen = oxi_doc::pen::PenPath::new();
            this.pen_dragging = None;
        }
        self.pen_refresh(None, 0.0);
    }

    pub fn pen_backspace(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().get_mut().pen.pop();
        self.pen_refresh(None, 0.0);
    }

    pub fn boolean_op(mut self: Pin<&mut Self>, op: i32) -> i32 {
        let Some(op) = BoolOp::from_index(op) else {
            return 3;
        };
        let status = {
            let this = self.as_mut().rust_mut().get_mut();
            let ids = this.selection.ids().to_vec();
            let Some(ed) = this.editor.as_mut() else {
                return 3;
            };
            ed.seal();
            match ed.boolean_op(&ids, op) {
                Ok((id, dirty)) => {
                    // The operands are gone: leave node editing and select the result.
                    this.node_obj = None;
                    this.node_sel = None;
                    this.node_grab = None;
                    this.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
                    this.selection.set(&[id]);
                    0
                }
                Err(oxi_doc::DocError::TooFewShapes) => 1,
                Err(oxi_doc::DocError::EmptyResult) => 2,
                Err(_) => 3,
            }
        };
        self.sync();
        status
    }

    pub fn group_selection(self: Pin<&mut Self>) -> i32 {
        self.rewrite_selection(|ed, ids| ed.group(ids).map(|(g, d)| (d, Some(g))))
    }

    pub fn ungroup_selection(mut self: Pin<&mut Self>) -> i32 {
        let mut freed = Vec::new();
        let status = self.as_mut().rewrite_selection(|ed, ids| {
            ed.ungroup(ids).map(|(sel, d)| {
                freed = sel;
                (d, None)
            })
        });
        if status == 0 {
            self.as_mut().rust_mut().get_mut().selection.set(&freed);
            self.sync();
        }
        status
    }

    pub fn ungroup_all_levels(mut self: Pin<&mut Self>) -> i32 {
        let mut freed = Vec::new();
        let status = self.as_mut().rewrite_selection(|ed, ids| {
            ed.ungroup_all(ids).map(|(sel, d)| {
                freed = sel;
                (d, None)
            })
        });
        if status == 0 {
            self.as_mut().rust_mut().get_mut().selection.set(&freed);
            self.sync();
        }
        status
    }

    pub fn lock_selection(mut self: Pin<&mut Self>) -> i32 {
        let status = self
            .as_mut()
            .rewrite_selection(|ed, ids| ed.lock_as_group(ids).map(|(_, d)| (d, None)));
        if status == 0 {
            // A locked group cannot be picked: nothing stays selected.
            self.as_mut().rust_mut().get_mut().selection.clear();
            self.sync();
        }
        status
    }

    pub fn unlock_page(mut self: Pin<&mut Self>) -> i32 {
        let status = {
            let this = self.as_mut().rust_mut().get_mut();
            let page = this.current_page;
            let Some(ed) = this.editor.as_mut() else {
                return 3;
            };
            ed.seal();
            match ed.unlock_page(page) {
                Ok(dirty) => {
                    this.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
                    0
                }
                Err(DocError::NothingToDo) => 1,
                Err(_) => 3,
            }
        };
        self.sync();
        status
    }

    pub fn enter_group_at(mut self: Pin<&mut Self>, x: f64, y: f64, tol: f64) -> bool {
        let did = {
            let this = self.as_mut().rust_mut().get_mut();
            this.seal_history();
            let scope = this.live_scope();
            let Some(ed) = this.editor.as_ref() else {
                return false;
            };
            match ed.doc.hit_test(Point::new(x, y), tol) {
                // Empty canvas inside a group: step out one level.
                None => scope.is_some() && this.leave_scope(),
                Some(h) => {
                    let pick = match scope {
                        Some(s) if ed.doc.is_inside(h, s) => Pick::In(s),
                        _ => Pick::Outermost,
                    };
                    let target = ed.doc.pick_target(h, pick);
                    let is_group = ed
                        .doc
                        .node(target)
                        .is_some_and(|n| matches!(n.kind, Kind::Group { .. }));
                    if is_group {
                        // Inside, the member under the pointer is selected.
                        let member = ed.doc.pick_target(h, Pick::In(target));
                        this.scope = Some(target);
                        this.selection.set(&[member]);
                    }
                    is_group
                }
            }
        };
        if did {
            self.sync();
        }
        did
    }

    pub fn leave_group(mut self: Pin<&mut Self>) -> bool {
        let did = {
            let this = self.as_mut().rust_mut().get_mut();
            this.seal_history();
            this.live_scope().is_some() && this.leave_scope()
        };
        if did {
            self.sync();
        }
        did
    }

    pub fn arrange(self: Pin<&mut Self>, how: i32) -> i32 {
        let Some(how) = oxi_doc::arrange::Arrange::from_index(how) else {
            return 3;
        };
        self.rewrite_selection(|ed, ids| ed.arrange(ids, how).map(|d| (d, None)))
    }

    pub fn selected_boxes(&self) -> QString {
        let boxes: Vec<[f64; 4]> = self
            .editor
            .as_ref()
            .map(|ed| {
                self.selection
                    .ids()
                    .iter()
                    .filter_map(|id| ed.doc.subtree_bounds(*id))
                    .map(|r| [r.x0, r.y0, r.x1, r.y1])
                    .collect()
            })
            .unwrap_or_default();
        QString::from(serde_json::json!(boxes).to_string().as_str())
    }

    pub fn align_selection(self: Pin<&mut Self>, how: i32, to_page: bool) -> i32 {
        let Some(how) = oxi_doc::align::Align::from_index(how) else {
            return 3;
        };
        let to = if to_page {
            oxi_doc::align::AlignTo::Page
        } else {
            oxi_doc::align::AlignTo::Selection
        };
        self.rewrite_selection(|ed, ids| ed.align(ids, how, to).map(|d| (d, None)))
    }

    pub fn distribute_selection(self: Pin<&mut Self>, how: i32) -> i32 {
        let Some(how) = oxi_doc::align::Distribute::from_index(how) else {
            return 3;
        };
        self.rewrite_selection(|ed, ids| ed.distribute(ids, how).map(|d| (d, None)))
    }

    pub fn reverse_paths(self: Pin<&mut Self>) -> i32 {
        self.rewrite_selection(|ed, ids| ed.reverse_paths(ids).map(|d| (d, None)))
    }

    pub fn objects_to_paths(mut self: Pin<&mut Self>) -> i32 {
        // A text with letters of several colours becomes a group of paths: select those.
        let mut selected: Vec<ObjId> = Vec::new();
        let status = self.as_mut().rewrite_selection(|ed, ids| {
            ed.objects_to_paths_ex(ids).map(|(sel, d)| {
                selected = sel;
                (d, None)
            })
        });
        if status == 0 && !selected.is_empty() {
            self.as_mut().rust_mut().get_mut().selection.set(&selected);
            self.sync();
        }
        status
    }

    pub fn join_paths(self: Pin<&mut Self>) -> i32 {
        self.rewrite_selection(|ed, ids| ed.join_paths(ids).map(|(id, d)| (d, Some(id))))
    }

    pub fn break_at_node(mut self: Pin<&mut Self>) -> i32 {
        let status = self.as_mut().rust_mut().get_mut().break_selected();
        self.sync();
        status
    }

    pub fn node_enter(mut self: Pin<&mut Self>) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            let one_path = match (this.selection.ids(), this.editor.as_ref()) {
                ([id], Some(ed))
                    if matches!(ed.doc.node(*id).map(|n| &n.kind), Some(Kind::Path(_))) =>
                {
                    Some(*id)
                }
                _ => None,
            };
            if one_path.is_some() {
                this.node_obj = one_path;
                this.node_sel = None;
                this.node_grab = None;
            }
        }
        self.sync();
    }

    pub fn node_add_at(mut self: Pin<&mut Self>, x: f64, y: f64, tol: f64) -> i32 {
        let added = {
            let this = self.as_mut().rust_mut().get_mut();
            let p = Point::new(x, y);
            let on_existing = this
                .node_obj
                .and_then(|id| this.node_world(id))
                .is_none_or(|(np, _)| np.hit(p, tol).is_some());
            if on_existing {
                false
            } else if let Some(n) = this.insert_node_at(p, tol) {
                this.node_sel = Some(n);
                this.node_grab = None;
                true
            } else {
                false
            }
        };
        self.sync();
        i32::from(added)
    }

    pub fn node_context(mut self: Pin<&mut Self>, x: f64, y: f64, tol: f64) -> i32 {
        let r = {
            let this = self.as_mut().rust_mut().get_mut();
            let p = Point::new(x, y);
            match this.node_obj.and_then(|id| this.node_world(id)) {
                None => {
                    // Nothing being edited: a right-click picks the path under it, as a click does.
                    this.node_grab = None;
                    this.node_press_at(p, tol, 0);
                    0
                }
                Some((np, _)) => match np.hit(p, tol) {
                    Some(NodeHit::Anchor(n)) => {
                        this.node_sel = Some(n);
                        1
                    }
                    Some(NodeHit::Handle(..)) => 0,
                    None if np.nearest_segment(p).is_some_and(|h| h.distance <= tol) => 2,
                    None => 0,
                },
            }
        };
        self.sync();
        r
    }

    pub fn node_break_at(mut self: Pin<&mut Self>, x: f64, y: f64, tol: f64) -> i32 {
        let status = {
            let this = self.as_mut().rust_mut().get_mut();
            match this.insert_node_at(Point::new(x, y), tol) {
                Some(n) => {
                    this.node_sel = Some(n);
                    this.break_selected()
                }
                None => 1,
            }
        };
        self.sync();
        status
    }

    pub fn node_press(mut self: Pin<&mut Self>, x: f64, y: f64, tol: f64, flags: i32) -> i32 {
        let r = {
            let this = self.as_mut().rust_mut().get_mut();
            this.node_grab = None;
            this.seal_history();
            this.node_press_at(Point::new(x, y), tol, flags)
        };
        self.sync();
        r
    }

    pub fn node_drag(mut self: Pin<&mut Self>, x: f64, y: f64, flags: i32) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            let p = Point::new(x, y);
            match this.node_grab {
                Some(NodeGrab::Anchor(n)) => {
                    let d = p - this.node_last;
                    this.node_last = p;
                    this.edit_nodes(true, |np| {
                        np.move_anchor(n, d);
                        true
                    });
                }
                Some(NodeGrab::Handle(n, side)) => {
                    let independent = flags & FLAG_FROM_CENTER != 0;
                    this.edit_nodes(true, |np| {
                        np.set_handle(n, side, p, independent);
                        true
                    });
                }
                None => {}
            }
        }
        self.sync();
    }

    pub fn node_release(mut self: Pin<&mut Self>) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            this.node_grab = None;
            this.seal_history();
        }
        self.sync();
    }

    pub fn node_delete(mut self: Pin<&mut Self>) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            if let Some(n) = this.node_sel {
                if this.edit_nodes(false, |np| np.delete_anchor(n)) {
                    this.node_sel = None;
                }
            }
        }
        self.sync();
    }

    pub fn node_toggle_smooth(mut self: Pin<&mut Self>) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            if let Some(n) = this.node_sel {
                this.edit_nodes(false, |np| {
                    let smooth = np.is_smooth(n);
                    np.set_smooth(n, !smooth);
                    true
                });
            }
        }
        self.sync();
    }

    pub fn node_exit(mut self: Pin<&mut Self>) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            this.node_obj = None;
            this.node_sel = None;
            this.node_grab = None;
        }
        self.sync();
    }

    /// Bring the text properties up to date: end a session whose object is gone (an undo took
    /// it away), and publish the frame, selection, caret and style.
    fn text_refresh(mut self: Pin<&mut Self>) {
        let (editing, frame, selection, caret, style) = {
            let this = self.as_mut().rust_mut().get_mut();
            let alive = match (this.text.as_mut(), this.editor.as_ref()) {
                (Some(s), Some(ed)) => s.refresh(ed),
                _ => false,
            };
            if !alive {
                this.text = None;
            }
            let overlay = match (&this.text, &this.editor) {
                (Some(s), Some(ed)) => s.overlay(ed),
                _ => Default::default(),
            };
            let style = text_style_json(&this.current_text_style(), this.current_text_marks());
            (
                this.text.is_some(),
                overlay.frame,
                overlay.selection,
                overlay.caret,
                style,
            )
        };
        if self.text_editing != editing {
            self.as_mut().set_text_editing(editing);
        }
        for (current, new, set) in [
            (
                self.text_frame.to_string(),
                &frame,
                Self::set_text_frame as fn(Pin<&mut Self>, QString),
            ),
            (
                self.text_selection.to_string(),
                &selection,
                Self::set_text_selection,
            ),
            (self.text_caret.to_string(), &caret, Self::set_text_caret),
            (self.text_style.to_string(), &style, Self::set_text_style),
        ] {
            if &current != new {
                set(self.as_mut(), QString::from(new.as_str()));
            }
        }
    }

    /// Publish what the selected shape's label looks like (see `label_mode`).
    fn label_refresh(mut self: Pin<&mut Self>) {
        let mode = match (self.editor.as_ref(), self.selection.ids()) {
            (Some(ed), [id]) => match ed.doc.node(*id).map(|n| &n.kind) {
                Some(
                    Kind::Rect { .. } | Kind::Ellipse { .. } | Kind::Image { .. } | Kind::Path(_),
                ) => {
                    let attach = ed
                        .doc
                        .label_of(*id)
                        .and_then(|l| ed.doc.node(l))
                        .and_then(|n| n.attach.as_ref());
                    match attach.map(|a| a.mode) {
                        None => 0,
                        Some(AttachMode::Inside { .. }) => 1,
                        Some(AttachMode::Along { .. }) => 2,
                    }
                }
                _ => -1,
            },
            _ => -1,
        };
        if self.label_mode != mode {
            self.as_mut().set_label_mode(mode);
        }
        let handles = self.label_handles_json();
        if self.label_handles.to_string() != handles {
            self.as_mut()
                .set_label_handles(QString::from(handles.as_str()));
        }
    }

    pub fn label_tool_enter(mut self: Pin<&mut Self>) -> i32 {
        let began = {
            let this = self.as_mut().rust_mut().get_mut();
            match this.selection.ids() {
                [id] => {
                    let id = *id;
                    this.label_along_begin(id)
                }
                _ => false,
            }
        };
        self.sync();
        i32::from(began)
    }

    pub fn label_tool_press(mut self: Pin<&mut Self>, x: f64, y: f64, tol: f64, flags: i32) -> i32 {
        let p = Point::new(x, y);
        let editing_it = {
            let this = self.as_ref();
            let hit = this.text_at(p, tol);
            hit.is_some() && hit == this.text.as_ref().and_then(|s| s.object())
        };
        if editing_it {
            return self.text_press(x, y, tol, flags);
        }
        let began = self.as_mut().rust_mut().get_mut().label_along_at(p, tol);
        self.sync();
        if began {
            2
        } else {
            0
        }
    }

    pub fn pen_for_label(mut self: Pin<&mut Self>, on: bool) {
        self.as_mut().rust_mut().get_mut().pen_for_label = on;
    }

    pub fn label_handle_press(mut self: Pin<&mut Self>, which: i32, x: f64, y: f64) -> bool {
        let this = self.as_mut().rust_mut().get_mut();
        let Some(AlongInfo { path: a, start, .. }) = this.label_along_of() else {
            return false;
        };
        let (s_grab, _) = a.with(0.0, 0.0).unmap(Point::new(x, y));
        if !(0..=1).contains(&which) {
            return false;
        }
        if let Some(ed) = this.editor.as_mut() {
            ed.seal();
        }
        this.label_grab = Some(LabelGrab {
            which,
            start0: start,
            s_grab,
        });
        true
    }

    pub fn label_handle_drag(self: Pin<&mut Self>, x: f64, y: f64, gap: f64) {
        let Some(grab) = self.label_grab else {
            return;
        };
        let Some(AlongInfo { path: a, .. }) = self.label_along_of() else {
            return;
        };
        let a = a.with(0.0, 0.0);
        let len = a.length();
        let (s, _) = a.unmap(Point::new(x, y));
        if grab.which == 0 {
            let moved = s - grab.s_grab;
            let start = if a.closed {
                let moved = (moved + len / 2.0).rem_euclid(len) - len / 2.0;
                (grab.start0 + moved).rem_euclid(len)
            } else {
                (grab.start0 + moved).clamp(0.0, len)
            };
            self.edit_along(Some(LABEL_START_RUN), |st, _, _| *st = start);
        } else {
            // How far the pointer is from the line, across the line where the handle was grabbed, not
            // from whatever part of the outline is nearest (which, past the middle of a shape, is its
            // other side): so the text can be pushed right across a shape and out the other side.
            let Some((q, angle)) = a.at(grab.s_grab) else {
                return;
            };
            let below = (x - q.x) * -angle.sin() + (y - q.y) * angle.cos();
            // The handle is drawn `gap` above the text's baseline: the baseline goes under it.
            let dist = -below - gap;
            self.edit_along(Some(LABEL_DIST_RUN), |_, d, _| *d = dist);
        }
    }

    pub fn label_handle_release(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().get_mut().label_grab = None;
    }

    pub fn label_align(mut self: Pin<&mut Self>, how: i32) -> i32 {
        if !(0..=2).contains(&how) {
            return 3;
        }
        let Some(AlongInfo {
            path: a,
            start,
            label,
            ..
        }) = self.label_along_of()
        else {
            return 3;
        };
        let pts = a.points();
        if pts.is_empty() {
            return 3;
        }
        let (min_x, max_x) = pts
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                (lo.min(p.x), hi.max(p.x))
            });
        let cx = (min_x + max_x) / 2.0;
        let s = match how {
            0 => a.arc_of_min(|p| p.x),
            2 => a.arc_of_min(|p| -p.x),
            // The top of the outline where it crosses the middle (the middle of a flat top, not its corner).
            _ => a.arc_of_top_at(cx).unwrap_or_else(|| a.arc_of_min(|p| p.y)),
        };
        let (name, want) = [
            ("start", Align::Start),
            ("center", Align::Center),
            ("end", Align::End),
        ][how as usize];
        // Left and right line up the text's own box with the shape's: the left edge of the letters
        // with the shape's left edge, the right edge with the right one. That puts the text a
        // little before the extreme point (the letters stand off the outline), upright as it was
        // and running the way it did, not turned sideways down the side of the shape.
        let s = if how == 1 {
            s
        } else {
            label
                .and_then(|l| self.editor.as_ref()?.doc.node(l))
                .and_then(|n| match &n.kind {
                    Kind::Text { text, style, .. } if !text.is_empty() => {
                        Some((text.clone(), style.clone()))
                    }
                    _ => None,
                })
                .and_then(|(text, mut style)| {
                    let dist = a.dist;
                    style.align = want;
                    let mut edge = |at: f64| {
                        style.along = Some(a.with(at, dist));
                        let b = oxi_doc::kurbo::Shape::bounding_box(
                            &oxi_text::layout(&text, &style, None).outline,
                        );
                        if how == 0 {
                            b.x0
                        } else {
                            b.x1
                        }
                    };
                    let target = if how == 0 { min_x } else { max_x };
                    let len = a.length();
                    // Look either side of the anchor for where the edge meets the shape's edge,
                    // nearest first, and refine by halving.
                    let steps = 240;
                    let at = |i: i32| s + f64::from(i) * len / f64::from(steps);
                    let wrap = |v: f64| {
                        if a.closed {
                            v.rem_euclid(len)
                        } else {
                            v.clamp(0.0, len)
                        }
                    };
                    let mut best: Option<f64> = None;
                    for k in 0..steps / 2 {
                        for sign in [1, -1] {
                            let (i0, i1) = (sign * k, sign * (k + 1));
                            let (f0, f1) =
                                (edge(wrap(at(i0))) - target, edge(wrap(at(i1))) - target);
                            if f0 == 0.0 || f0.signum() != f1.signum() {
                                let (mut lo, mut hi) = (at(i0), at(i1));
                                let flo = f0;
                                for _ in 0..30 {
                                    let mid = (lo + hi) / 2.0;
                                    if (edge(wrap(mid)) - target).signum() == flo.signum() {
                                        lo = mid;
                                    } else {
                                        hi = mid;
                                    }
                                }
                                best = Some(wrap((lo + hi) / 2.0));
                                break;
                            }
                        }
                        if best.is_some() {
                            break;
                        }
                    }
                    best
                })
                .unwrap_or(s)
        };
        let same_align = label
            .and_then(|l| self.editor.as_ref()?.doc.node(l))
            .is_some_and(|n| matches!(&n.kind, Kind::Text { style, .. } if style.align == want));
        if same_align && (s - start).abs() < 0.5 {
            return 1;
        }
        let json = serde_json::json!({ "align": name }).to_string();
        self.as_mut().text_set_style(&QString::from(json.as_str()));
        self.as_mut().edit_along(None, move |st, _, _| *st = s);
        self.sync();
        0
    }

    pub fn label_flip(self: Pin<&mut Self>) {
        let Some(AlongInfo { path: a, .. }) = self.label_along_of() else {
            return;
        };
        let (len, closed) = (a.length(), a.closed);
        self.edit_along(None, move |start, _, reverse| {
            // The same place on the outline, from the other end.
            *start = if closed {
                (len - *start).rem_euclid(len)
            } else {
                (len - *start).clamp(0.0, len)
            };
            *reverse = !*reverse;
        });
    }

    /// Publish the corner radius of the first selected rectangle (the panel shows it), or the
    /// radius new rectangles get when none is selected. Looks at the first few selected
    /// objects only, so a huge selection costs nothing.
    fn corner_refresh(mut self: Pin<&mut Self>) {
        let found = self.editor.as_ref().and_then(|ed| {
            self.selection
                .ids()
                .iter()
                .take(64)
                .find_map(|id| match ed.doc.node(*id)?.kind {
                    Kind::Rect { radius, .. } => Some(radius),
                    _ => None,
                })
        });
        let shown = found.unwrap_or(self.new_corner_radius);
        if (self.corner_radius - shown).abs() > 1e-9 {
            self.as_mut().set_corner_radius(shown);
        }
        if self.rect_selected != found.is_some() {
            self.as_mut().set_rect_selected(found.is_some());
        }
    }

    pub fn radius_handle(&self, scale: f64) -> QString {
        let handle = self
            .radius_target()
            .zip(self.editor.as_ref())
            .and_then(|(id, ed)| handles::radius_handle(&ed.doc, id, RADIUS_GAP_PX, scale));
        match handle {
            Some(h) => QString::from(format!("[{}, {}]", h.pos.x, h.pos.y).as_str()),
            None => QString::default(),
        }
    }

    pub fn radius_handle_hit(&self, x: f64, y: f64, scale: f64) -> bool {
        let handle = self
            .radius_target()
            .zip(self.editor.as_ref())
            .and_then(|(id, ed)| handles::radius_handle(&ed.doc, id, RADIUS_GAP_PX, scale));
        let p = Point::new(x, y);
        let Some(h) = handle else {
            return false;
        };
        let d = (h.pos - p).hypot();
        if d * scale > RADIUS_TOL_PX {
            return false;
        }
        // Where the two handles are close (a large radius on a near-square rectangle puts this
        // one beside the top-middle scale handle), the click belongs to whichever centre is nearer.
        let nearest_scale = self
            .editor
            .as_ref()
            .and_then(|ed| self.selection.bounds(&ed.doc))
            .map(|b| {
                (0..8u8)
                    .map(|i| (handles::handle_point(b, Handle::Scale(i), 0.0) - p).hypot())
                    .fold(f64::INFINITY, f64::min)
            })
            .unwrap_or(f64::INFINITY);
        d <= nearest_scale
    }

    pub fn radius_begin(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().get_mut().seal_history();
    }

    pub fn radius_drag(mut self: Pin<&mut Self>, x: f64, y: f64, scale: f64) {
        let radius = {
            let this = self.as_mut().rust_mut().get_mut();
            let Some(id) = this.radius_target() else {
                return;
            };
            let Some(ed) = this.editor.as_mut() else {
                return;
            };
            let Some(r) =
                handles::radius_from_point(&ed.doc, id, Point::new(x, y), RADIUS_GAP_PX, scale)
            else {
                return;
            };
            let dirty = ed.set_corner_radius(&[id], r).ok().flatten();
            this.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
            r
        };
        // Rectangles drawn next start with the radius just set, as with the panel box.
        if (self.new_corner_radius - radius).abs() > 1e-9 {
            self.as_mut().set_new_corner_radius(radius);
        }
        self.sync();
    }

    pub fn radius_end(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().get_mut().seal_history();
    }

    pub fn apply_selection_size(mut self: Pin<&mut Self>, w: f64, h: f64) -> bool {
        let changed = {
            let this = self.as_mut().rust_mut().get_mut();
            let ids = this.selection.ids().to_vec();
            let Some(ed) = this.editor.as_mut() else {
                return false;
            };
            match ed.doc.resize_command(&ids, w, h) {
                Some(cmd) => {
                    let dirty = ed.exec(cmd).ok().flatten();
                    ed.seal();
                    this.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
                    true
                }
                None => false,
            }
        };
        self.sync();
        changed
    }

    pub fn apply_selection_angle(mut self: Pin<&mut Self>, degrees: f64) -> bool {
        let changed = {
            let this = self.as_mut().rust_mut().get_mut();
            let ids = this.selection.ids().to_vec();
            let Some(ed) = this.editor.as_mut() else {
                return false;
            };
            match ed.doc.rotate_to_command(&ids, degrees) {
                Some(cmd) => {
                    let dirty = ed.exec(cmd).ok().flatten();
                    ed.seal();
                    this.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
                    true
                }
                None => false,
            }
        };
        self.sync();
        changed
    }

    pub fn apply_corner_radius(mut self: Pin<&mut Self>, radius: f64) {
        let radius = if radius.is_finite() {
            radius.max(0.0)
        } else {
            0.0
        };
        if (self.new_corner_radius - radius).abs() > 1e-9 {
            self.as_mut().set_new_corner_radius(radius);
        }
        {
            let this = self.as_mut().rust_mut().get_mut();
            if let Some(ed) = this.editor.as_mut() {
                if let Ok(dirty) = ed.set_corner_radius(this.selection.ids(), radius) {
                    this.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
                }
            }
        }
        self.sync();
    }

    pub fn text_press(mut self: Pin<&mut Self>, x: f64, y: f64, tol: f64, flags: i32) -> i32 {
        let mode = {
            let this = self.as_mut().rust_mut().get_mut();
            let p = Point::new(x, y);
            this.text_press = p;
            let extend = flags & FLAG_CONSTRAIN != 0;
            let hit = this.text_at(p, tol);
            let editing_it = hit.is_some() && hit == this.text.as_ref().and_then(|s| s.object());
            if editing_it {
                let clicks = if extend {
                    1
                } else {
                    this.count_text_click(p, tol)
                };
                if let (Some(s), Some(ed)) = (this.text.as_mut(), this.editor.as_mut()) {
                    match clicks {
                        1 => s.place_caret(ed, p, extend),
                        2 => s.select_word_at(ed, p),
                        _ => s.select_all(ed),
                    }
                }
                1
            } else if let Some(id) = hit {
                if this.begin_text_edit(id, Some(p)) {
                    this.count_text_click(p, tol);
                    1
                } else {
                    2
                }
            } else {
                this.end_text();
                2
            }
        };
        self.as_mut().rust_mut().get_mut().text_mode = mode;
        self.sync();
        mode
    }

    pub fn text_drag(mut self: Pin<&mut Self>, x: f64, y: f64) {
        let (mode, press) = {
            let this = self.as_ref();
            (this.text_mode, this.text_press)
        };
        if mode == 1 {
            let this = self.as_mut().rust_mut().get_mut();
            // A drag that follows a double or triple click would only shrink the selection it made.
            if this.text_clicks < 2 {
                if let (Some(s), Some(ed)) = (this.text.as_mut(), this.editor.as_mut()) {
                    s.place_caret(ed, Point::new(x, y), true);
                }
            }
        } else if mode == 2 {
            self.as_mut().set_pv_x0(press.x.min(x));
            self.as_mut().set_pv_y0(press.y.min(y));
            self.as_mut().set_pv_x1(press.x.max(x));
            self.as_mut().set_pv_y1(press.y.max(y));
        }
        self.sync();
    }

    pub fn text_end(mut self: Pin<&mut Self>, x: f64, y: f64, dragged: bool) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            if this.text_mode == 2 {
                let a = this.text_press;
                let style = this.text_default.clone();
                let width = (x - a.x).abs();
                let (at, wrap) = if dragged && width >= 8.0 {
                    (Point::new(a.x.min(x), a.y.min(y)), Some(width))
                } else {
                    // A click: the baseline of the first line sits at the click.
                    let ascent = oxi_text::layout("", &style, None)
                        .line_infos()
                        .first()
                        .map_or(0.0, |l| l.baseline);
                    (Point::new(a.x, a.y - ascent), None)
                };
                if let Some(ed) = this.editor.as_mut() {
                    this.text = Some(TextSession::start_new(ed, at, wrap, style));
                }
            }
            this.text_mode = 0;
        }
        self.sync();
    }

    pub fn text_begin_at(mut self: Pin<&mut Self>, x: f64, y: f64, tol: f64) -> bool {
        let ok = {
            let this = self.as_mut().rust_mut().get_mut();
            let p = Point::new(x, y);
            match this.text_at(p, tol) {
                Some(id) => {
                    let same = this.text.as_ref().and_then(|s| s.object()) == Some(id);
                    // The press that started this double click may already have selected the word
                    // (Text tool); do not start the session over, which would collapse it.
                    let ok = if same {
                        if this.text_clicks < 2 {
                            if let (Some(s), Some(ed)) = (this.text.as_mut(), this.editor.as_mut())
                            {
                                s.select_word_at(ed, p);
                            }
                        }
                        true
                    } else {
                        this.begin_text_edit(id, Some(p))
                    };
                    if ok {
                        // Entering with a double click: the word is selected, and one more quick
                        // click selects all.
                        if !same {
                            if let (Some(s), Some(ed)) = (this.text.as_mut(), this.editor.as_mut())
                            {
                                s.select_word_at(ed, p);
                            }
                        }
                        this.text_clicks = 2;
                        this.text_click = Some((Instant::now(), p));
                    }
                    ok
                }
                None => this.label_begin_at(p, tol),
            }
        };
        self.sync();
        ok
    }

    /// Put the selected shape's label inside it (1) or along its outline (2); with no label yet,
    /// start one that way.
    pub fn apply_label_mode(mut self: Pin<&mut Self>, mode: i32) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            if let [id] = this.selection.ids() {
                let id = *id;
                let new = match mode {
                    1 => Some(AttachMode::default()),
                    2 => Some(AttachMode::Along {
                        start: 0.0,
                        dist: 0.0,
                        reverse: false,
                    }),
                    _ => None,
                };
                if let (Some(new), Some(ed)) = (new, this.editor.as_mut()) {
                    match ed.doc.label_of(id) {
                        Some(label) => {
                            let attach = Attach::new(id, new);
                            ed.seal();
                            let cmd = ed.doc.set_attach_command(label, Some(attach));
                            let dirty = ed.exec(cmd).ok().flatten();
                            this.after_edit(dirty.map(|d| d.inflate(4.0, 4.0)));
                        }
                        None => {
                            this.label_begin_mode(id, new);
                        }
                    }
                }
            }
        }
        self.sync();
    }

    /// Change the start, distance or direction of the selected shape's label along its outline.
    /// With a merge key a run of calls (a dragged handle) is one undo step; without, each is.
    /// A label with no text yet has no node to change: the session that will make it is told.
    fn edit_along(
        mut self: Pin<&mut Self>,
        run: Option<u64>,
        f: impl FnOnce(&mut f64, &mut f64, &mut bool),
    ) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            let Some(AlongInfo {
                target,
                label,
                mut start,
                mut dist,
                mut reverse,
                ..
            }) = this.label_along_of()
            else {
                return;
            };
            f(&mut start, &mut dist, &mut reverse);
            let mode = AttachMode::Along {
                start: if start.is_finite() { start } else { 0.0 },
                dist: if dist.is_finite() { dist } else { 0.0 },
                reverse,
            };
            match label {
                Some(label) => {
                    let Some(ed) = this.editor.as_mut() else {
                        return;
                    };
                    let cmd = Command::SetAttach {
                        id: label,
                        attach: Some(Attach::new(target, mode)),
                    };
                    let dirty = match run {
                        Some(key) => ed.exec_merging(cmd, key),
                        None => {
                            ed.seal();
                            ed.exec(cmd)
                        }
                    }
                    .ok()
                    .flatten();
                    this.after_edit(dirty.map(|d| d.inflate(4.0, 4.0)));
                }
                None => {
                    if let Some(s) = this.text.as_mut() {
                        s.set_pending_mode(mode);
                    }
                }
            }
        }
        self.sync();
    }

    /// Write text on the selected shape (a rectangle, ellipse, picture or path): a label in its
    /// frame, or edit the one it has. True if a session started.
    pub fn label_selected(mut self: Pin<&mut Self>) -> bool {
        let ok = {
            let this = self.as_mut().rust_mut().get_mut();
            match this.selection.ids() {
                [id] => {
                    let id = *id;
                    this.label_begin(id)
                }
                _ => false,
            }
        };
        self.sync();
        ok
    }

    pub fn text_key(mut self: Pin<&mut Self>, kind: i32, text: &QString, flags: i32) -> bool {
        if kind == 15 {
            self.text_exit();
            return true;
        }
        let Some(key) = text_key_of(kind, &text.to_string()) else {
            return false;
        };
        let handled = {
            let this = self.as_mut().rust_mut().get_mut();
            let layer = this.target_layer();
            let result = match (this.text.as_mut(), this.editor.as_mut(), layer) {
                (Some(s), Some(ed), Some(layer)) => {
                    Some(s.key(ed, layer, key, flags & FLAG_CONSTRAIN != 0))
                }
                _ => None,
            };
            match result {
                Some(Ok(r)) => {
                    if let Some(id) = r.created {
                        this.select_text_owner(id);
                        if !this.append_to_scene(id) {
                            this.rebuild_scene();
                        }
                        if let Some(d) = r.dirty {
                            this.invalidate(d.inflate(4.0, 4.0));
                        }
                        this.request_tiles();
                    } else if r.changed {
                        this.after_edit(r.dirty.map(|d| d.inflate(4.0, 4.0)));
                    }
                    true
                }
                _ => false,
            }
        };
        self.sync();
        handled
    }

    pub fn text_selected_text(&self) -> QString {
        let s = match (&self.text, &self.editor) {
            (Some(s), Some(ed)) => s.selected_text(ed),
            _ => String::new(),
        };
        QString::from(s.as_str())
    }

    pub fn text_whole_selected(&self) -> bool {
        match (&self.text, &self.editor) {
            (Some(s), Some(ed)) => s.all_selected(ed),
            _ => true,
        }
    }

    pub fn text_exit(mut self: Pin<&mut Self>) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            this.end_text();
            this.text_mode = 0;
            this.seal_history();
        }
        self.sync();
    }

    pub fn text_set_style(mut self: Pin<&mut Self>, json: &QString) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&json.to_string()) else {
                return;
            };
            let change = |s: &mut TextStyle| apply_style_change(s, &v);
            // What the next new text starts with follows the last choice, except for formatting
            // that went onto some characters of a text that already exists.
            if this.text.as_ref().is_some_and(|t| t.object().is_some()) {
                apply_whole_only(&mut this.text_default, &v);
            } else {
                change(&mut this.text_default);
            }
            let dirty = if let (Some(sess), Some(ed)) = (this.text.as_mut(), this.editor.as_mut()) {
                // While typing, a property applies to the selected characters (or, at a caret, to
                // what is typed next); alignment and line height belong to the whole text.
                let mut dirty = sess
                    .set_style(ed, |s| apply_whole_only(s, &v))
                    .ok()
                    .flatten();
                for p in props_of(&v) {
                    let d = sess.set_prop(ed, &p).ok().flatten();
                    dirty = match (dirty, d) {
                        (Some(a), Some(b)) => Some(a.union(b)),
                        (a, b) => a.or(b),
                    };
                }
                dirty
            } else if let Some(ed) = this.editor.as_mut() {
                let mut dirty = ed.restyle_text(this.selection.ids(), change).ok().flatten();
                // Raising or lowering is a stretch property: here it goes over all the letters.
                for p in props_of(&v)
                    .into_iter()
                    .filter(|p| matches!(p, Prop::Baseline(_)))
                {
                    for id in this.selection.ids().to_vec() {
                        let len = match ed.doc.node(id).map(|n| &n.kind) {
                            Some(Kind::Text { text, .. }) => text.len(),
                            _ => continue,
                        };
                        let d = ed.restyle_text_range(id, 0, len, &p).ok().flatten();
                        dirty = match (dirty, d) {
                            (Some(a), Some(b)) => Some(a.union(b)),
                            (a, b) => a.or(b),
                        };
                    }
                }
                dirty
            } else {
                None
            };
            if dirty.is_some() {
                this.after_edit(dirty.map(|d| d.inflate(4.0, 4.0)));
            }
        }
        self.sync();
    }

    pub fn font_families(&self) -> QString {
        // The fonts that ship with the app lead the list; the rest keep their order.
        let mut names = oxi_text::font_families();
        names.sort_by_key(|n| !oxi_text::SHIPPED_FAMILIES.contains(&n.as_str()));
        QString::from(serde_json::to_string(&names).unwrap_or_default().as_str())
    }

    /// How many names at the head of `font_families` are fonts that ship with the app.
    pub fn shipped_font_count(&self) -> i32 {
        let names = oxi_text::font_families();
        names
            .iter()
            .filter(|n| oxi_text::SHIPPED_FAMILIES.contains(&n.as_str()))
            .count() as i32
    }

    pub fn add_layer(mut self: Pin<&mut Self>) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            let mut added = None;
            this.layer_edit(|ed| {
                let id = ed.add_layer().ok()?;
                added = Some(id);
                Some(None)
            });
            if added.is_some() {
                this.active_layer = added;
            }
        }
        self.sync();
    }

    pub fn delete_layer(mut self: Pin<&mut Self>, id: i64) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            let id = oxi_doc::ObjId(id as u64);
            this.layer_edit(|ed| {
                let cmd = ed.doc.remove_layer_command(id)?;
                Some(ed.exec(cmd).ok().flatten())
            });
        }
        self.sync();
    }

    pub fn set_layer_visible(mut self: Pin<&mut Self>, id: i64, visible: bool) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            let id = oxi_doc::ObjId(id as u64);
            this.layer_edit(|ed| {
                if ed.doc.node(id)?.visible == visible {
                    return None;
                }
                Some(ed.exec(Command::SetVisible { id, visible }).ok().flatten())
            });
        }
        self.sync();
    }

    pub fn rename_layer(mut self: Pin<&mut Self>, id: i64, name: &QString) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            let id = oxi_doc::ObjId(id as u64);
            let trimmed = String::from(name).trim().to_string();
            let name = (!trimmed.is_empty()).then_some(trimmed);
            // Renaming repaints nothing, so leave the scene and the selection alone.
            if let Some(ed) = this.editor.as_mut() {
                if ed.doc.node(id).is_some_and(|n| n.name != name) {
                    let _ = ed.exec(Command::SetName { id, name });
                }
            }
        }
        self.sync();
    }

    pub fn move_layer(mut self: Pin<&mut Self>, id: i64, delta: i32) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            let id = oxi_doc::ObjId(id as u64);
            this.layer_edit(|ed| {
                let cmd = ed.doc.move_layer_command(id, delta)?;
                Some(ed.exec(cmd).ok().flatten())
            });
        }
        self.sync();
    }

    pub fn set_active_layer(mut self: Pin<&mut Self>, id: i64) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            let id = oxi_doc::ObjId(id as u64);
            if this
                .editor
                .as_ref()
                .is_some_and(|e| e.doc.roots().contains(&id))
            {
                this.active_layer = Some(id);
            }
        }
        self.sync();
    }

    pub fn set_page(mut self: Pin<&mut Self>, width: f64, height: f64, unit: i32) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            let unit = oxi_doc::Unit::from_index(unit);
            if width > 0.0 && height > 0.0 && width.is_finite() && height.is_finite() {
                // Sizes are limited the way PDF pages are: 200 inches on a side.
                let page = oxi_doc::Page::sized(width, height, unit);
                let page = oxi_doc::Page {
                    width: page.width.clamp(1.0, 19_200.0),
                    height: page.height.clamp(1.0, 19_200.0),
                    unit,
                    count: 1,
                };
                let dirty = this
                    .editor
                    .as_mut()
                    .and_then(|ed| ed.set_page_size(page).ok().flatten());
                this.after_edit(dirty);
            } else {
                this.after_edit(None);
            }
        }
        self.sync();
    }

    pub fn page_contents(&self) -> QString {
        let Some(ed) = self.editor.as_ref() else {
            return QString::from("[]");
        };
        let page = ed.doc.page();
        let pages: Vec<Vec<[f64; 4]>> = ed
            .doc
            .page_items()
            .iter()
            .enumerate()
            .map(|(i, items)| {
                let o = page.rect_of(i);
                items
                    .iter()
                    .filter_map(|id| ed.doc.subtree_bounds(*id))
                    .map(|b| {
                        [b.x0 - o.x0, b.y0 - o.y0, b.width(), b.height()]
                            .map(|v| (v * 10.0).round() / 10.0)
                    })
                    .collect()
            })
            .collect();
        QString::from(serde_json::to_string(&pages).unwrap_or_default().as_str())
    }

    pub fn go_to_page(mut self: Pin<&mut Self>, index: i32) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            let count = this
                .editor
                .as_ref()
                .map_or(1, |e| e.doc.page().count as usize);
            this.current_page = (index.max(0) as usize).min(count - 1);
        }
        self.sync();
    }

    /// Run a page operation on the current page: `f` gets the editor and the current page and
    /// returns what to repaint and the page to work on afterwards. The objects that were on the
    /// page can be gone or moved, so the selection is cleared.
    fn page_edit(
        mut self: Pin<&mut Self>,
        f: impl FnOnce(
            &mut Editor,
            usize,
        ) -> Result<(Option<oxi_doc::kurbo::Rect>, usize), oxi_doc::DocError>,
    ) -> i32 {
        let status = {
            let this = self.as_mut().rust_mut().get_mut();
            if this.text.is_some() {
                this.end_text();
            }
            let at = this.current_page;
            let Some(ed) = this.editor.as_mut() else {
                return 1;
            };
            match f(ed, at) {
                Ok((dirty, next)) => {
                    this.current_page = next;
                    this.selection.clear();
                    this.after_edit(dirty);
                    0
                }
                Err(_) => 1,
            }
        };
        self.sync();
        status
    }

    /// A new page takes the design (template layout) of the page before it.
    pub fn add_page(self: Pin<&mut Self>) -> i32 {
        self.page_edit(|ed, at| {
            let dirty = ed.add_page(at + 1)?;
            let _ = oxi_interop::design_for_new_page(ed, at + 1);
            Ok((dirty.map(|d| d.union(ed.doc.page().span())), at + 1))
        })
    }

    pub fn duplicate_page(self: Pin<&mut Self>) -> i32 {
        self.page_edit(|ed, at| {
            let dirty = ed.duplicate_page(at)?.1;
            oxi_interop::copy_page_design(ed, at, at + 1);
            Ok((dirty, at + 1))
        })
    }

    pub fn template_designs(mut self: Pin<&mut Self>, width: i32) -> QString {
        let width = width.clamp(16, 1024) as u32;
        let this = self.as_mut().rust_mut().get_mut();
        let Some(ed) = this.editor.as_ref() else {
            return QString::from("[]");
        };
        let Some(tpl) = ed.doc.template() else {
            return QString::from("[]");
        };
        // What the pictures depend on: the template's content, the slide size and the width.
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for p in &tpl.parts {
            (&p.path, &p.data).hash(&mut h);
        }
        let pg = ed.doc.page();
        (pg.width.to_bits(), pg.height.to_bits(), width).hash(&mut h);
        let key = h.finish();
        if let Some(json) = this.design_previews.get(&key) {
            return QString::from(json.as_str());
        }
        let json = designs_json(oxi_interop::template_design_previews(&ed.doc, width));
        this.remember_previews(key, json.clone());
        QString::from(json.as_str())
    }

    pub fn pptx_designs(mut self: Pin<&mut Self>, path: &QString, width: i32) -> QString {
        let width = width.clamp(16, 1024) as u32;
        let data = match std::fs::read(String::from(path)) {
            Ok(d) => d,
            Err(e) => return QString::from(format!("error: Could not read the file: {e}")),
        };
        let this = self.as_mut().rust_mut().get_mut();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (&data, width).hash(&mut h);
        let key = h.finish();
        if let Some(json) = this.design_previews.get(&key) {
            return QString::from(json.as_str());
        }
        match oxi_interop::pptx_design_previews(&data, width) {
            Ok(previews) => {
                let json = designs_json(previews);
                this.remember_previews(key, json.clone());
                QString::from(json.as_str())
            }
            Err(e) => QString::from(format!("error: {e}")),
        }
    }

    pub fn page_design(&self) -> i32 {
        self.editor
            .as_ref()
            .and_then(|ed| oxi_interop::page_design_index(&ed.doc, self.current_page))
            .map_or(-1, |i| i as i32)
    }

    pub fn set_page_design(self: Pin<&mut Self>, index: i32) -> i32 {
        let Ok(index) = usize::try_from(index) else {
            return 1;
        };
        self.page_edit(|ed, at| {
            let dirty = oxi_interop::set_page_design(ed, at, index)
                .map_err(|_| oxi_doc::DocError::NothingToDo)?;
            Ok((dirty, at))
        })
    }

    pub fn delete_page(self: Pin<&mut Self>) -> i32 {
        self.page_edit(|ed, at| {
            let dirty = ed.delete_page(at)?;
            Ok((dirty, at.min(ed.doc.page().count as usize - 1)))
        })
    }

    pub fn move_page(self: Pin<&mut Self>, by: i32) -> i32 {
        self.page_edit(|ed, at| {
            let last = ed.doc.page().count as i64 - 1;
            let to = (at as i64 + i64::from(by)).clamp(0, last) as usize;
            Ok((ed.move_page(at, to)?, to))
        })
    }

    pub fn unit_px(&self, unit: i32) -> f64 {
        oxi_doc::Unit::from_index(unit).px_per_unit()
    }

    pub fn document_colors(&self) -> QString {
        const LIMIT: usize = 5;
        let Some(ed) = self.editor.as_ref() else {
            return QString::from("[]");
        };
        // Each colour with how many times a shape is filled or stroked with it, in order of first use.
        let mut uses: Vec<([u8; 4], usize)> = Vec::new();
        let mut index = std::collections::HashMap::new();
        for root in ed.doc.roots() {
            for id in ed.doc.subtree_ids(*root) {
                let Some(n) = ed.doc.node(id) else { continue };
                if n.kind.is_container() {
                    continue;
                }
                let fill = match &n.style.fill {
                    Some(Paint::Solid(c)) => Some(*c),
                    _ => None,
                };
                let stroke = match n.style.stroke.as_ref().map(|k| &k.paint) {
                    Some(Paint::Solid(c)) => Some(*c),
                    _ => None,
                };
                for c in [fill, stroke].into_iter().flatten() {
                    let slot = *index.entry(c).or_insert_with(|| {
                        uses.push((c, 0));
                        uses.len() - 1
                    });
                    uses[slot].1 += 1;
                }
            }
        }
        // Most used first; a tie keeps the order of first use (the sort is stable).
        uses.sort_by_key(|u| std::cmp::Reverse(u.1));
        let out: Vec<String> = uses
            .into_iter()
            .take(LIMIT)
            .map(|(c, _)| color_string(c))
            .collect();
        QString::from(serde_json::json!(out).to_string().as_str())
    }

    pub fn unit_label(&self, unit: i32) -> QString {
        QString::from(oxi_doc::Unit::from_index(unit).label())
    }

    pub fn preset_path(&self, tool: i32, w: f64, h: f64) -> QString {
        match tools::Preset::from_index(tool) {
            Some(p) if w > 0.0 && h > 0.0 => QString::from(p.path(w, h).to_svg().as_str()),
            _ => QString::default(),
        }
    }

    pub fn log_wheel(&self) -> bool {
        std::env::var_os("OXIMAROON_LOG_WHEEL").is_some()
    }

    pub fn demo_requested(&self) -> bool {
        self.self_test()
            || std::env::var_os("OXIMAROON_DEMO").is_some()
            || !String::from(self.screenshot_drag()).is_empty()
    }

    pub fn new_document(mut self: Pin<&mut Self>) {
        self.as_mut()
            .rust_mut()
            .get_mut()
            .open_in_tab(Editor::new());
        self.as_mut().set_file_path(QString::default());
        self.sync();
    }

    pub fn open_file(mut self: Pin<&mut Self>, path: &QString) -> QString {
        let p = String::from(path);
        // A file that is already open is shown, not opened a second time.
        let same = |q: &str| match (std::fs::canonicalize(q), std::fs::canonicalize(&p)) {
            (Ok(a), Ok(b)) => a == b,
            _ => q == p,
        };
        let open = {
            let this = self.as_mut().rust_mut().get_mut();
            let at = |i: usize| match &this.tabs[i].parked {
                Some(t) => String::from(&t.file_path),
                None => String::from(&this.file_path),
            };
            (0..this.tabs.len()).find(|&i| {
                let q = at(i);
                !q.is_empty() && same(&q)
            })
        };
        if let Some(i) = open {
            self.switch_tab(i as i32);
            return QString::default();
        }
        let loaded = std::fs::File::open(&p)
            .map_err(oxi_doc::FileError::Io)
            .and_then(|f| oxi_doc::Document::load(std::io::BufReader::new(f)));
        match loaded {
            Ok(doc) => {
                self.as_mut()
                    .rust_mut()
                    .get_mut()
                    .open_in_tab(Editor::from_document(doc));
                self.as_mut().set_file_path(path.clone());
                self.sync();
                QString::default()
            }
            Err(e) => QString::from(format!("Could not open {p}: {e}").as_str()),
        }
    }

    pub fn switch_tab(mut self: Pin<&mut Self>, index: i32) {
        let path = {
            let this = self.as_mut().rust_mut().get_mut();
            let i = index.max(0) as usize;
            if i >= this.tabs.len() || i == this.tab_active {
                return;
            }
            this.park_active();
            this.unpark(i)
        };
        self.as_mut().set_file_path(path);
        self.sync();
    }

    pub fn close_tab(mut self: Pin<&mut Self>, index: i32) {
        let path = {
            let this = self.as_mut().rust_mut().get_mut();
            let i = index.max(0) as usize;
            if i >= this.tabs.len() {
                return;
            }
            if i != this.tab_active {
                // A tab that is put away: its snapshot goes, the live document stays as it is.
                if let Some(r) = this.recovery_session_for(this.tabs[i].id) {
                    r.clear();
                }
                this.tabs.remove(i);
                if i < this.tab_active {
                    this.tab_active -= 1;
                }
                None
            } else if this.tabs.len() == 1 {
                // The last document is replaced by an empty one.
                this.end_text();
                this.install_editor(Editor::new());
                Some(QString::default())
            } else {
                this.end_text();
                this.drop_recovery();
                this.editor = None;
                this.tabs.remove(i);
                let next = i.min(this.tabs.len() - 1);
                Some(this.unpark(next))
            }
        };
        if let Some(path) = path {
            self.as_mut().set_file_path(path);
        }
        self.sync();
    }

    pub fn autosave(mut self: Pin<&mut Self>, force: bool) -> bool {
        let this = self.as_mut().rust_mut().get_mut();
        let Some(ed) = this.editor.as_ref() else {
            return false;
        };
        let state = ed.state_id();
        if state == this.saved_state {
            // Nothing unsaved: no snapshot should exist.
            if this.autosaved_state.is_some() {
                this.drop_recovery();
            }
            return false;
        }
        if this.autosaved_state == Some(state) {
            return false;
        }
        if !force && this.last_edit.elapsed() < std::time::Duration::from_secs(1) {
            return false;
        }
        let Some(session) = this.recovery_session() else {
            return false;
        };
        let original = String::from(&this.file_path);
        let original = (!original.is_empty()).then_some(original);
        match session.write(&ed.doc, original.as_deref()) {
            Ok(()) => {
                this.autosaved_state = Some(state);
                true
            }
            Err(e) => {
                eprintln!("autosave failed: {e}");
                false
            }
        }
    }

    pub fn recovery_entries(&self) -> QString {
        let Some(dir) = self.recovery_dir.as_deref() else {
            return QString::from("[]");
        };
        let list: Vec<serde_json::Value> =
            oxi_doc::recovery::scan(dir, oxi_doc::recovery::process_is_oximaroon)
                .into_iter()
                .map(|e| {
                    let name = e
                        .original
                        .as_deref()
                        .and_then(|p| std::path::Path::new(p).file_name())
                        .map_or_else(
                            || "Untitled".to_string(),
                            |n| n.to_string_lossy().into_owned(),
                        );
                    serde_json::json!({
                        "id": e.id,
                        "name": name,
                        "path": e.original,
                        "savedAt": e.saved_at,
                        "bytes": e.bytes,
                    })
                })
                .collect();
        QString::from(serde_json::Value::Array(list).to_string().as_str())
    }

    pub fn restore_recovery(mut self: Pin<&mut Self>, id: &QString) -> QString {
        let id = String::from(id);
        let Some(dir) = self.recovery_dir.clone() else {
            return QString::from("No recovery folder");
        };
        let original = oxi_doc::recovery::scan(&dir, oxi_doc::recovery::process_is_oximaroon)
            .into_iter()
            .find(|e| e.id == id)
            .and_then(|e| e.original);
        let doc = match oxi_doc::recovery::load(&dir, &id) {
            Ok(d) => d,
            Err(e) => return QString::from(format!("Could not restore: {e}").as_str()),
        };
        self.as_mut()
            .rust_mut()
            .get_mut()
            .open_in_tab(Editor::from_document(doc));
        // The restored work is unsaved by definition, whatever the file on disk holds.
        self.as_mut().rust_mut().get_mut().saved_state = u64::MAX;
        self.as_mut()
            .set_file_path(original.as_deref().map(QString::from).unwrap_or_default());
        oxi_doc::recovery::discard(&dir, &id);
        self.sync();
        QString::default()
    }

    pub fn discard_recovery(&self, id: &QString) {
        if let Some(dir) = self.recovery_dir.as_deref() {
            oxi_doc::recovery::discard(dir, &String::from(id));
        }
    }

    pub fn save_session(mut self: Pin<&mut Self>) -> bool {
        let this = self.as_mut().rust_mut().get_mut();
        this.end_text();
        let Some(dir) = this.recovery_dir.clone() else {
            return false;
        };
        let pid = std::process::id();
        let mut kept = Vec::new();
        let mut active = 0;
        for i in 0..this.tabs.len() {
            let id = this.tabs[i].id;
            let (ed, saved, snapped, path) = match &this.tabs[i].parked {
                Some(p) => (
                    Some(&p.editor),
                    p.saved_state,
                    p.autosaved_state,
                    String::from(&p.file_path),
                ),
                None => (
                    this.editor.as_ref(),
                    this.saved_state,
                    this.autosaved_state,
                    String::from(&this.file_path),
                ),
            };
            let Some(ed) = ed else { continue };
            let state = ed.state_id();
            let modified = state != saved;
            if path.is_empty() && !modified {
                continue; // an empty, untouched document is not worth bringing back
            }
            let original = (!path.is_empty()).then_some(path.as_str());
            if modified && snapped != Some(state) {
                let Some(r) = this.recovery_session_for(id) else {
                    return false;
                };
                if r.write(&ed.doc, original).is_err() {
                    return false;
                }
            }
            if i == this.tab_active {
                active = kept.len();
            }
            kept.push(oxi_doc::recovery::SessionTab {
                snapshot: modified.then(|| format!("{pid}-{id}")),
                path: original.map(str::to_owned),
            });
        }
        if kept.is_empty() {
            // Nothing worth keeping: leave nothing behind.
            oxi_doc::recovery::clear_process(&dir, pid);
            return true;
        }
        oxi_doc::recovery::write_session(&dir, pid, active, kept).is_ok()
    }

    pub fn restore_session(mut self: Pin<&mut Self>) -> i32 {
        let Some(dir) = self.recovery_dir.clone() else {
            return 0;
        };
        let sessions =
            oxi_doc::recovery::scan_sessions(&dir, oxi_doc::recovery::process_is_oximaroon);
        let mut restored = 0;
        let mut show = None;
        for s in &sessions {
            for (k, t) in s.tabs.iter().enumerate() {
                let opened = match (&t.snapshot, &t.path) {
                    (Some(id), _) => oxi_doc::recovery::load(&dir, id).ok().map(|d| (d, true)),
                    (None, Some(p)) => std::fs::File::open(p)
                        .map_err(oxi_doc::FileError::Io)
                        .and_then(|f| oxi_doc::Document::load(std::io::BufReader::new(f)))
                        .ok()
                        .map(|d| (d, false)),
                    (None, None) => None,
                };
                // A file that is gone, or a snapshot that cannot be read, is simply not brought back.
                let Some((doc, unsaved)) = opened else {
                    continue;
                };
                {
                    let this = self.as_mut().rust_mut().get_mut();
                    this.open_in_tab(Editor::from_document(doc));
                    if unsaved {
                        // The restored work is unsaved by definition, whatever the file on disk holds.
                        this.saved_state = u64::MAX;
                    }
                    if k == s.active {
                        show = Some(this.tab_active);
                    }
                }
                self.as_mut()
                    .set_file_path(t.path.as_deref().map(QString::from).unwrap_or_default());
                restored += 1;
            }
            oxi_doc::recovery::discard_session(&dir, s.pid);
            for t in &s.tabs {
                if let Some(id) = &t.snapshot {
                    oxi_doc::recovery::discard(&dir, id);
                }
            }
        }
        if let Some(i) = show {
            self.as_mut().switch_tab(i as i32);
        }
        self.sync();
        restored
    }

    pub fn clear_recovery(mut self: Pin<&mut Self>) {
        let this = self.as_mut().rust_mut().get_mut();
        this.autosaved_state = None;
        if let Some(dir) = this.recovery_dir.as_deref() {
            oxi_doc::recovery::clear_process(dir, std::process::id());
        }
    }

    pub fn import_svg(self: Pin<&mut Self>, path: &QString) -> QString {
        let p = String::from(path);
        let data = match std::fs::read(&p) {
            Ok(d) => d,
            Err(e) => return QString::from(format!("Could not read the file: {e}")),
        };
        let name = std::path::Path::new(&p)
            .file_name()
            .map_or_else(|| "SVG".to_string(), |n| n.to_string_lossy().into_owned());
        self.import_svg_data(&data, name)
    }

    fn guides_text(&self) -> String {
        let Some(ed) = self.editor.as_ref() else {
            return "[]".into();
        };
        let mut out = String::from("[");
        for (i, g) in ed.doc.guides().iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!("[{},{}]", u8::from(g.vertical), g.pos));
        }
        out.push(']');
        out
    }

    pub fn guide_near(&self, x: f64, y: f64, tol: f64) -> i32 {
        let Some(ed) = self.editor.as_ref() else {
            return -1;
        };
        if !self.show_guides {
            return -1;
        }
        let mut best: Option<(usize, f64)> = None;
        for (i, g) in ed.doc.guides().iter().enumerate() {
            let d = (g.pos - if g.vertical { x } else { y }).abs();
            if d <= tol && best.is_none_or(|(_, bd)| d < bd) {
                best = Some((i, d));
            }
        }
        best.map_or(-1, |(i, _)| i as i32)
    }

    pub fn guide_new(mut self: Pin<&mut Self>, vertical: bool, pos: f64) -> i32 {
        let index = {
            let this = self.as_mut().rust_mut().get_mut();
            let Some(ed) = this.editor.as_ref() else {
                return -1;
            };
            if !pos.is_finite() {
                return -1;
            }
            let mut list = ed.doc.guides().to_vec();
            if list.len() >= oxi_doc::MAX_GUIDES {
                return -1;
            }
            this.seal_history();
            list.push(oxi_doc::Guide { vertical, pos });
            let index = list.len() - 1;
            this.set_guides_merging(list);
            this.show_guides = true;
            this.guide_drag = Some(GuideDrag {
                index,
                is_new: true,
                moved: false,
            });
            index as i32
        };
        self.as_mut().set_show_guides(true);
        self.sync();
        index
    }

    pub fn guide_grab(mut self: Pin<&mut Self>, index: i32) -> bool {
        let this = self.as_mut().rust_mut().get_mut();
        let Some(ed) = this.editor.as_ref() else {
            return false;
        };
        let Ok(index) = usize::try_from(index) else {
            return false;
        };
        if index >= ed.doc.guides().len() {
            return false;
        }
        this.seal_history();
        this.guide_drag = Some(GuideDrag {
            index,
            is_new: false,
            moved: false,
        });
        true
    }

    pub fn guide_move(mut self: Pin<&mut Self>, pos: f64, bypass: bool) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            let Some(mut drag) = this.guide_drag else {
                return;
            };
            let Some(ed) = this.editor.as_ref() else {
                return;
            };
            let mut list = ed.doc.guides().to_vec();
            let Some(g) = list.get(drag.index).copied() else {
                return;
            };
            if !pos.is_finite() {
                return;
            }
            // Snap along the guide's own axis to the grid and objects (not to guides).
            let mut cfg = this.snap_config(bypass);
            cfg.guides = false;
            let p = if g.vertical {
                Point::new(pos, 0.0)
            } else {
                Point::new(0.0, pos)
            };
            let s = if cfg.is_off() {
                Snapped::default()
            } else {
                snap::snap_point(&ed.doc, p, &cfg, &HashSet::new())
            };
            let pos = pos + if g.vertical { s.dx } else { s.dy };
            if (pos - g.pos).abs() < 1e-9 {
                return;
            }
            list[drag.index].pos = pos;
            drag.moved = true;
            this.guide_drag = Some(drag);
            this.set_guides_merging(list);
        }
        self.sync();
    }

    pub fn guide_end(mut self: Pin<&mut Self>, remove: bool) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            let Some(drag) = this.guide_drag.take() else {
                return;
            };
            if remove {
                if drag.is_new {
                    // Never was: take the whole gesture back.
                    if let Some(ed) = this.editor.as_mut() {
                        let _ = ed.undo();
                    }
                } else {
                    // Put it back where it was, then delete it as a single step.
                    if drag.moved {
                        if let Some(ed) = this.editor.as_mut() {
                            let _ = ed.undo();
                        }
                    }
                    this.seal_history();
                    if let Some(ed) = this.editor.as_mut() {
                        let mut list = ed.doc.guides().to_vec();
                        if drag.index < list.len() {
                            list.remove(drag.index);
                            let _ = ed.exec(Command::SetGuides(list));
                        }
                    }
                }
                this.after_edit(None);
            }
            this.seal_history();
        }
        self.sync();
    }

    pub fn delete_all_guides(mut self: Pin<&mut Self>) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            let Some(ed) = this.editor.as_mut() else {
                return;
            };
            if ed.doc.guides().is_empty() {
                return;
            }
            ed.seal();
            let _ = ed.exec(Command::SetGuides(Vec::new()));
            this.after_edit(None);
        }
        self.sync();
    }

    pub fn place_image(self: Pin<&mut Self>, path: &QString) -> QString {
        let p = String::from(path);
        let data = match std::fs::read(&p) {
            Ok(d) => d,
            Err(e) => return QString::from(format!("Could not read the file: {e}")),
        };
        let name = std::path::Path::new(&p).file_name().map_or_else(
            || "Picture".to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        self.place_image_bytes(&data, name, None)
    }

    pub fn place_image_at(self: Pin<&mut Self>, path: &QString, x: f64, y: f64) -> QString {
        let p = String::from(path);
        let data = match std::fs::read(&p) {
            Ok(d) => d,
            Err(e) => return QString::from(format!("Could not read the file: {e}")),
        };
        let name = std::path::Path::new(&p).file_name().map_or_else(
            || "Picture".to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        self.place_image_bytes(&data, name, Some(Point::new(x, y)))
    }

    pub fn place_image_data(
        self: Pin<&mut Self>,
        data: &QString,
        name: &QString,
        at_point: bool,
        x: f64,
        y: f64,
    ) -> QString {
        let Some(bytes) = oxi_doc::base64::decode(&String::from(data)) else {
            return QString::from("The picture data is not valid");
        };
        let name = String::from(name);
        let name = if name.is_empty() {
            "Picture".to_string()
        } else {
            name
        };
        self.place_image_bytes(&bytes, name, at_point.then(|| Point::new(x, y)))
    }

    /// Place a PNG or JPEG as one selected image object, in one undo step, at `at` or the
    /// centre of the view. A picture bigger than 90% of the page is shrunk to fit it.
    fn place_image_bytes(
        mut self: Pin<&mut Self>,
        bytes: &[u8],
        name: String,
        at: Option<Point>,
    ) -> QString {
        let result = {
            let this = self.as_mut().rust_mut().get_mut();
            let centre = at.unwrap_or_else(|| this.view_centre());
            let (Some(layer), Some(ed)) = (this.target_layer(), this.editor.as_mut()) else {
                return QString::from("Nothing to place the picture into");
            };
            let page = ed.doc.page().rect_of(this.current_page);
            let opts = oxi_interop::PlaceOptions {
                name,
                center: centre,
                max_size: Some((page.width() * 0.9, page.height() * 0.9)),
            };
            oxi_interop::place_image(ed, layer, bytes, &opts).map_err(|e| e.to_string())
        };
        match result {
            Ok((id, dirty)) => {
                let this = self.as_mut().rust_mut().get_mut();
                this.node_obj = None;
                this.node_sel = None;
                this.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
                this.rebuild_scene();
                this.selection.set(&[id]);
                this.request_tiles();
                self.as_mut().set_import_notes(QString::default());
                self.sync();
                QString::default()
            }
            Err(e) => QString::from(e),
        }
    }

    /// Place an SVG at the centre of the view as one group, selected, in one undo step.
    fn import_svg_data(mut self: Pin<&mut Self>, data: &[u8], name: String) -> QString {
        let result = {
            let this = self.as_mut().rust_mut().get_mut();
            let centre = this.view_centre();
            let (Some(layer), Some(ed)) = (this.target_layer(), this.editor.as_mut()) else {
                return QString::from("Nothing to import into");
            };
            ed.seal();
            let opts = oxi_interop::ImportOptions {
                name,
                origin: Point::ZERO,
                center: Some(centre),
                system_fonts: true,
            };
            oxi_interop::import_svg(ed, layer, data, &opts)
                .map(|imp| Imported {
                    select: vec![imp.root],
                    go_to_page: None,
                    dirty: imp.dirty,
                    report: imp.report,
                })
                .map_err(|e| e.to_string())
        };
        self.finish_import(result)
    }

    pub fn pdf_page_info(self: Pin<&mut Self>, path: &QString) -> QString {
        let data = match std::fs::read(String::from(path)) {
            Ok(d) => d,
            Err(e) => return QString::from(format!("error: Could not read the file: {e}")),
        };
        match oxi_interop::pdf_info(&data) {
            Ok(info) => {
                let lines: Vec<String> = info
                    .pages
                    .iter()
                    .map(|(w, h)| format!("{:.0} x {:.0}", w, h))
                    .collect();
                QString::from(lines.join("\n"))
            }
            Err(e) => QString::from(format!("error: {e}")),
        }
    }

    pub fn import_pdf(
        mut self: Pin<&mut Self>,
        path: &QString,
        pages: &QString,
        text: bool,
    ) -> QString {
        let p = String::from(path);
        let data = match std::fs::read(&p) {
            Ok(d) => d,
            Err(e) => return QString::from(format!("Could not read the file: {e}")),
        };
        let chosen: Vec<usize> = String::from(pages)
            .split(',')
            .filter_map(|t| t.trim().parse::<usize>().ok())
            .filter(|n| *n >= 1)
            .map(|n| n - 1)
            .collect();
        let result = {
            let this = self.as_mut().rust_mut().get_mut();
            let (Some(layer), Some(ed)) = (this.target_layer(), this.editor.as_mut()) else {
                return QString::from("Nothing to import into");
            };
            ed.seal();
            let opts = oxi_interop::PdfImportOptions {
                pages: chosen,
                text,
            };
            // The imported pages are pages of the document: go to the first of them, with
            // nothing selected.
            oxi_interop::import_pdf(ed, layer, &data, &opts)
                .map(|imp| Imported {
                    select: Vec::new(),
                    go_to_page: Some(imp.first_page),
                    dirty: imp.dirty,
                    report: imp.report,
                })
                .map_err(|e| e.to_string())
        };
        self.finish_import(result)
    }

    pub fn import_pptx_layout(
        mut self: Pin<&mut Self>,
        path: &QString,
        layout_index: i32,
    ) -> QString {
        let data = match std::fs::read(String::from(path)) {
            Ok(d) => d,
            Err(e) => return QString::from(format!("Could not read the file: {e}")),
        };
        let info = match oxi_interop::pptx_info(&data) {
            Ok(i) => i,
            Err(e) => return QString::from(e.to_string()),
        };
        let Ok(idx) = usize::try_from(layout_index) else {
            return QString::from("No such layout");
        };
        // A template starts a document of its own, at the slide's size. It is built aside, so a
        // failed import opens no tab.
        let mut fresh = Editor::new();
        let layer = fresh.doc.roots()[0];
        let empty_state = fresh.state_id();
        let result = {
            oxi_interop::import_pptx_layout_preview(&mut fresh, layer, &data, &info, idx)
                .map(|imp| Imported {
                    // The template group is locked, so nothing is selected.
                    select: Vec::new(),
                    go_to_page: Some(imp.page),
                    dirty: imp.dirty,
                    report: oxi_interop::ImportReport {
                        notes: vec![
                            "This reproduces the layout's shapes, text and colours as closely \
                             as a pure-Rust reader can manage, not a full OOXML renderer: \
                             effects, pattern fills and tables/charts are not reproduced."
                                .to_string(),
                        ],
                        ..Default::default()
                    },
                })
                .map_err(|e| e.to_string())
        };
        if result.is_ok() {
            let this = self.as_mut().rust_mut().get_mut();
            this.open_in_tab(fresh);
            // Unsaved: the file holds none of it yet.
            this.saved_state = empty_state;
            self.as_mut().set_file_path(QString::default());
        }
        self.finish_import(result)
    }

    /// After an import: refresh, select what came in (or go to its page) and publish what was
    /// not reproduced.
    fn finish_import(mut self: Pin<&mut Self>, result: Result<Imported, String>) -> QString {
        match result {
            Ok(imp) => {
                let this = self.as_mut().rust_mut().get_mut();
                this.node_obj = None;
                this.node_sel = None;
                this.after_edit(imp.dirty.map(|d| d.inflate(2.0, 2.0)));
                this.rebuild_scene();
                this.selection.set(&imp.select);
                if let Some(page) = imp.go_to_page {
                    this.current_page = page;
                }
                this.request_tiles();
                let mut text = String::new();
                for n in &imp.report.notes {
                    text.push_str(n);
                    text.push('\n');
                }
                self.as_mut()
                    .set_import_notes(QString::from(text.trim_end()));
                self.sync();
                QString::default()
            }
            Err(e) => QString::from(e),
        }
    }

    pub fn prepare_copy(mut self: Pin<&mut Self>, cut: bool) -> i32 {
        let this = self.as_mut().rust_mut().get_mut();
        let clip = this
            .editor
            .as_ref()
            .and_then(|ed| oxi_doc::Clip::copy(&ed.doc, this.selection.ids()));
        let n = clip.as_ref().map_or(0, oxi_doc::Clip::len);
        if clip.is_some() {
            this.clip = clip;
            this.paste_step = if cut { -1 } else { 0 };
        }
        n as i32
    }

    /// The prepared clip as a throwaway document, laid out as it was copied.
    fn clip_document(&self) -> Option<Editor> {
        let clip = self.clip.as_ref()?;
        let mut ed = Editor::new();
        let layer = *ed.doc.roots().first()?;
        ed.paste_clip(clip, layer, oxi_doc::kurbo::Vec2::ZERO)
            .ok()?;
        Some(ed)
    }

    pub fn clip_native(&self) -> QString {
        self.clip
            .as_ref()
            .map_or_else(QString::default, |c| QString::from(c.to_json()))
    }

    pub fn clip_svg(&self) -> QString {
        // Writing a huge selection as SVG would stall the copy for no practical gain.
        match self.clip.as_ref() {
            Some(c) if c.node_count() <= CLIP_SVG_LIMIT => {}
            _ => return QString::default(),
        }
        self.clip_document().map_or_else(QString::default, |ed| {
            QString::from(oxi_doc::svg::to_svg(&ed.doc))
        })
    }

    pub fn clip_png(&self) -> QString {
        match self.clip.as_ref() {
            Some(c) if c.node_count() <= CLIP_PNG_LIMIT => {}
            _ => return QString::default(),
        }
        let Some(ed) = self.clip_document() else {
            return QString::default();
        };
        let Some(area) = oxi_interop::content_area(&ed.doc) else {
            return QString::default();
        };
        // 2x for sharp pasting into other programs, but never beyond 4096 px on a side.
        let side = area.width().max(area.height()).max(1.0);
        let dpi = (4096.0 * 96.0 / side).clamp(1.0, 192.0);
        let opts = oxi_interop::PngOptions {
            dpi,
            background: oxi_interop::Background::Transparent,
            area: Some(area),
        };
        let mut out = Vec::new();
        match oxi_interop::export_png(&ed.doc, &opts, &mut out) {
            Ok(_) => QString::from(base64(&out)),
            Err(_) => QString::default(),
        }
    }

    pub fn paste(mut self: Pin<&mut Self>, native: &QString, in_place: bool) -> QString {
        let clip = match oxi_doc::Clip::from_json(&String::from(native)) {
            Ok(c) => c,
            Err(e) => return QString::from(e.to_string()),
        };
        let result = {
            let this = self.as_mut().rust_mut().get_mut();
            let Some(layer) = this.target_layer() else {
                return QString::from("Nothing to paste into");
            };
            let offset = if in_place {
                0.0
            } else {
                10.0 * f64::from(this.paste_step + 1)
            };
            let r = this.place_clip(&clip, layer, offset);
            if r.is_ok() && !in_place {
                this.paste_step += 1;
            }
            r
        };
        self.sync();
        match result {
            Ok(_) => QString::default(),
            Err(e) => QString::from(e),
        }
    }

    pub fn paste_svg(self: Pin<&mut Self>, svg: &QString) -> QString {
        let text = String::from(svg);
        if !text.contains("<svg") {
            return QString::from("The clipboard text is not an SVG image");
        }
        self.import_svg_data(text.as_bytes(), "Pasted SVG".to_string())
    }

    pub fn duplicate(mut self: Pin<&mut Self>) -> i32 {
        let n = {
            let this = self.as_mut().rust_mut().get_mut();
            let Some(ed) = this.editor.as_ref() else {
                return 0;
            };
            let Some(clip) = oxi_doc::Clip::copy(&ed.doc, this.selection.ids()) else {
                return 0;
            };
            // Next to the original: in the first object's parent, on top.
            let parent = this
                .selection
                .ids()
                .iter()
                .find_map(|id| ed.doc.node(*id).and_then(|n| n.parent))
                .filter(|p| ed.doc.node(*p).is_some_and(|n| n.kind.is_container()))
                .or_else(|| this.target_layer());
            let Some(parent) = parent else {
                return 0;
            };
            this.place_clip(&clip, parent, 10.0).unwrap_or(0)
        };
        self.sync();
        n as i32
    }

    /// The area a PNG export covers: the selection's bounds or everything visible.
    /// The part of the document an export covers: the page (`area` 0), the selection (2, or
    /// everything if nothing is selected) or everything visible (anything else).
    fn png_area(&self, area: i32) -> Option<oxi_doc::kurbo::Rect> {
        let ed = self.editor.as_ref()?;
        if area == 0 {
            return Some(ed.doc.page().rect_of(self.current_page));
        }
        if area == 2 && !self.selection.is_empty() {
            self.selection
                .ids()
                .iter()
                .filter_map(|id| ed.doc.subtree_ink_bounds(*id))
                .reduce(|a, b| a.union(b))
                .map(|b| {
                    oxi_doc::kurbo::Rect::new(b.x0.floor(), b.y0.floor(), b.x1.ceil(), b.y1.ceil())
                })
        } else {
            oxi_interop::content_area(&ed.doc)
        }
    }

    pub fn png_size(&self, dpi: f64, area: i32) -> QString {
        let Some(area) = self.png_area(area) else {
            return QString::from("Nothing to export");
        };
        match oxi_interop::pixel_size(area, dpi) {
            Ok((w, h)) => QString::from(format!("{w} × {h} px")),
            Err(e) => QString::from(e.to_string()),
        }
    }

    pub fn export_png(
        self: Pin<&mut Self>,
        path: &QString,
        dpi: f64,
        transparent: bool,
        area: i32,
    ) -> QString {
        let Some(ed) = self.editor.as_ref() else {
            return QString::from("Nothing to export");
        };
        let Some(area) = self.png_area(area) else {
            return QString::from("There is nothing visible to export");
        };
        let opts = oxi_interop::PngOptions {
            dpi,
            background: if transparent {
                oxi_interop::Background::Transparent
            } else {
                oxi_interop::Background::White
            },
            area: Some(area),
        };
        let p = String::from(path);
        // Beside the target, then renamed: a failure never leaves half a file behind.
        let tmp = format!("{p}.tmp");
        let result = std::fs::File::create(&tmp)
            .map_err(|e| e.to_string())
            .and_then(|f| {
                oxi_interop::export_png(&ed.doc, &opts, std::io::BufWriter::new(f))
                    .map_err(|e| e.to_string())
            })
            .and_then(|_| std::fs::rename(&tmp, &p).map_err(|e| e.to_string()));
        match result {
            Ok(()) => QString::default(),
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                QString::from(e)
            }
        }
    }

    pub fn export_pdf(self: Pin<&mut Self>, path: &QString, area: i32) -> QString {
        let Some(ed) = self.editor.as_ref() else {
            return QString::from("Nothing to export");
        };
        let p = String::from(path);
        let title = std::path::Path::new(&p)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned());
        let opts = oxi_interop::PdfOptions {
            title,
            // Every page at its true size (A4 comes out 595 x 842 pt), or everything visible.
            areas: if area == 0 {
                ed.doc.page().rects().collect()
            } else {
                Vec::new()
            },
            ..Default::default()
        };
        let pdf = match oxi_interop::export_pdf(&ed.doc, &opts) {
            Ok(b) => b,
            Err(e) => return QString::from(e.to_string()),
        };
        // Beside the target, then renamed: a failure never leaves half a file behind.
        let tmp = format!("{p}.tmp");
        let result = std::fs::write(&tmp, pdf)
            .and_then(|()| std::fs::rename(&tmp, &p))
            .map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                e.to_string()
            });
        match result {
            Ok(()) => QString::default(),
            Err(e) => QString::from(e),
        }
    }

    /// `area`: 0 every page, 1 the current page, 2 the selection.
    pub fn export_svg(self: Pin<&mut Self>, path: &QString, area: i32) -> QString {
        let Some(ed) = self.editor.as_ref() else {
            return QString::from("Nothing to export");
        };
        let ids = self.selection.ids();
        let area = match area {
            0 => oxi_doc::svg::SvgArea::Pages,
            1 => oxi_doc::svg::SvgArea::Page(self.current_page),
            _ if ids.is_empty() => return QString::from("Nothing is selected"),
            _ => oxi_doc::svg::SvgArea::Selection(ids),
        };
        let svg = oxi_doc::svg::to_svg_area(&ed.doc, area);
        let p = String::from(path);
        // Beside the target, then renamed: a failure never leaves half a file behind.
        let tmp = format!("{p}.tmp");
        let result = std::fs::write(&tmp, svg)
            .and_then(|()| std::fs::rename(&tmp, &p))
            .map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                e.to_string()
            });
        match result {
            Ok(()) => QString::default(),
            Err(e) => QString::from(e),
        }
    }

    pub fn export_pptx(self: Pin<&mut Self>, path: &QString) -> QString {
        let Some(ed) = self.editor.as_ref() else {
            return QString::from("Nothing to export");
        };
        let (pptx, _report) = match oxi_interop::export_pptx(&ed.doc) {
            Ok(r) => r,
            Err(e) => return QString::from(e.to_string()),
        };
        let p = String::from(path);
        // Beside the target, then renamed: a failure never leaves half a file behind.
        let tmp = format!("{p}.tmp");
        let result = std::fs::write(&tmp, pptx)
            .and_then(|()| std::fs::rename(&tmp, &p))
            .map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                e.to_string()
            });
        match result {
            Ok(()) => QString::default(),
            Err(e) => QString::from(e),
        }
    }

    pub fn save_file(mut self: Pin<&mut Self>, path: &QString) -> QString {
        let p = String::from(path);
        let Some(ed) = self.editor.as_ref() else {
            return QString::from("Nothing to save");
        };
        // Write beside the target and rename, so a failure never leaves a half-written file.
        let tmp = format!("{p}.tmp");
        let result = (|| -> Result<(), String> {
            let f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
            let mut w = std::io::BufWriter::new(f);
            ed.doc.save(&mut w).map_err(|e| e.to_string())?;
            std::io::Write::flush(&mut w).map_err(|e| e.to_string())?;
            w.into_inner()
                .map_err(|e| e.to_string())?
                .sync_all()
                .map_err(|e| e.to_string())?;
            std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
        })();
        match result {
            Ok(()) => {
                let state = ed.state_id();
                let this = self.as_mut().rust_mut().get_mut();
                this.saved_state = state;
                this.drop_recovery();
                self.as_mut().set_file_path(path.clone());
                self.sync();
                QString::default()
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                QString::from(format!("Could not save {p}: {e}").as_str())
            }
        }
    }

    /// Push the backend state into the QML-visible properties.
    fn sync(mut self: Pin<&mut Self>) {
        let entered = {
            let this = self.as_mut().rust_mut().get_mut();
            let scope = this.live_scope();
            if scope != this.dimmed_for {
                // Entering, leaving or changing group: draw everything outside it faint (or not).
                this.dimmed_for = scope;
                this.scope_changed();
            }
            scope.is_some()
        };
        if self.in_group != entered {
            self.as_mut().set_in_group(entered);
        }
        self.as_mut().text_refresh();
        self.as_mut().rust_mut().get_mut().update_view_limits();
        self.as_mut().corner_refresh();
        self.as_mut().label_refresh();
        let snap = self.snapshot();
        self.as_mut().set_object_count(snap.objects);
        self.as_mut().set_selection_count(snap.selected);
        let (x, y, w, h) = snap.bounds.map_or((0.0, 0.0, 0.0, 0.0), |b| {
            (b.x0, b.y0, b.width(), b.height())
        });
        self.as_mut().set_sel_x(x);
        self.as_mut().set_sel_y(y);
        self.as_mut().set_sel_w(w);
        self.as_mut().set_sel_h(h);
        let (gw, gh) = snap.geom.map_or((0.0, 0.0), |g| (g.width(), g.height()));
        self.as_mut().set_geom_w(gw);
        self.as_mut().set_geom_h(gh);
        self.as_mut().set_geom_angle(snap.angle.unwrap_or(0.0));
        self.as_mut().set_angle_ok(snap.angle.is_some());
        let page = snap.page;
        // Selecting something on another page moves the work there; the page is also kept
        // within the pages that exist (after an undo of an added page, say).
        let index = {
            let this = self.as_mut().rust_mut().get_mut();
            let last = page.count.max(1) as usize - 1;
            let on = snap.bounds.map(|b| page.nearest(b.center()));
            if on != this.selection_page {
                this.selection_page = on;
                if let Some(p) = on {
                    this.current_page = p;
                }
            }
            this.current_page = this.current_page.min(last);
            this.current_page
        };
        self.as_mut().set_page_w(page.width);
        self.as_mut().set_page_h(page.height);
        self.as_mut().set_page_unit(page.unit.index());
        self.as_mut().set_page_count(page.count as i32);
        self.as_mut().set_page_index(index as i32);
        self.as_mut().set_page_y(page.rect_of(index).y0);
        let epoch = self.edits;
        self.as_mut().set_doc_epoch(epoch);
        self.as_mut().set_can_undo(snap.can_undo);
        self.as_mut().set_can_redo(snap.can_redo);
        self.as_mut().set_modified(snap.modified);
        let (tabs, at) = {
            let this = &*self;
            (this.tabs_text(), this.tab_active as i32)
        };
        self.as_mut().set_tabs_json(QString::from(tabs.as_str()));
        self.as_mut().set_tab_index(at);
        self.as_mut()
            .set_layers_json(QString::from(snap.layers.as_str()));
        self.as_mut()
            .set_nodes_json(QString::from(snap.nodes.0.as_str()));
        self.as_mut().set_node_selected(snap.nodes.1);
        self.as_mut().set_node_smooth(snap.nodes.2);
        let gj = self.guides_text();
        self.as_mut().set_guides_json(QString::from(gj.as_str()));
        let gh = self.gradient_handles_json();
        self.as_mut()
            .set_gradient_handles(QString::from(gh.as_str()));
        // The label of the first selected shape that has one: whether there is one, and its colour.
        {
            let (has, colour) = {
                let this = &*self;
                let label = this.selected_labels().first().copied();
                let colour = label
                    .zip(this.editor.as_ref())
                    .and_then(|(l, ed)| ed.doc.node(l))
                    .and_then(|n| match &n.style.fill {
                        Some(Paint::Solid(c)) => {
                            Some(format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]))
                        }
                        _ => None,
                    })
                    .unwrap_or_default();
                (label.is_some(), colour)
            };
            if self.has_label != has {
                self.as_mut().set_has_label(has);
            }
            if has && self.label_colour.to_string() != colour {
                self.as_mut()
                    .set_label_colour(QString::from(colour.as_str()));
            }
        }
        // The panel shows the first shape's style; with nothing selected it keeps the last.
        if let Some(st) = &snap.style {
            let (fill, fill_on) = match &st.fill {
                Some(p) => (
                    color_string(p.primary_color().unwrap_or([0, 0, 0, 255])),
                    true,
                ),
                None => (self.style_fill.to_string(), false),
            };
            let (stroke, stroke_on, width) = match &st.stroke {
                Some(k) => (
                    color_string(k.paint.primary_color().unwrap_or([0, 0, 0, 255])),
                    true,
                    k.width,
                ),
                None => (
                    self.style_stroke.to_string(),
                    false,
                    self.style_stroke_width,
                ),
            };
            self.as_mut().set_style_fill(QString::from(fill.as_str()));
            self.as_mut().set_style_fill_on(fill_on);
            let grad = st
                .fill
                .as_ref()
                .and_then(oxi_doc::gradient::describe)
                .map(|g| gradient_json(&g))
                .unwrap_or_default();
            self.as_mut()
                .set_style_fill_gradient(QString::from(grad.as_str()));
            self.as_mut()
                .set_style_stroke(QString::from(stroke.as_str()));
            self.as_mut().set_style_stroke_on(stroke_on);
            self.as_mut().set_style_stroke_width(width);
            if let Some(k) = &st.stroke {
                self.as_mut().set_style_dash(dash_kind(k));
            }
            let t = st.transparency;
            self.as_mut().set_transparency_mode(match t.mode() {
                TransparencyMode::None => 0,
                TransparencyMode::Flat => 1,
                TransparencyMode::Linear => 2,
                TransparencyMode::Radial => 3,
            });
            self.as_mut().set_transparency_start(t.start() * 100.0);
            self.as_mut().set_transparency_end(t.end() * 100.0);
            self.as_mut().set_transparency_angle(t.angle());
            let sh = st.shadow;
            self.as_mut().set_shadow_on(sh.is_some());
            if let Some(sh) = sh {
                self.as_mut().set_shadow_x(sh.dx);
                self.as_mut().set_shadow_y(sh.dy);
                self.as_mut().set_shadow_blur(sh.blur);
                self.as_mut()
                    .set_shadow_opacity((f64::from(sh.color[3]) / 2.55).round());
                self.as_mut().set_shadow_colour(QString::from(
                    format!("#{:02x}{:02x}{:02x}", sh.color[0], sh.color[1], sh.color[2]).as_str(),
                ));
            }
        }
        self.as_mut().set_busy(snap.busy);
    }

    pub fn press(
        mut self: Pin<&mut Self>,
        x: f64,
        y: f64,
        tol: f64,
        shift: bool,
        ctrl: bool,
    ) -> i32 {
        let this = self.as_mut().rust_mut().get_mut();
        this.seal_history();
        let scope = this.live_scope();
        let Some(ed) = this.editor.as_ref() else {
            return 0;
        };
        let p = Point::new(x, y);
        let hit = ed.doc.hit_test(p, tol);
        let inside = |s: ObjId| hit.is_some_and(|h| ed.doc.is_inside(h, s));
        // Ctrl+click takes the shape itself; inside an entered group a click takes its members;
        // otherwise a click takes the outermost group.
        let pick = match scope {
            _ if ctrl => Pick::Deepest,
            Some(s) if inside(s) => Pick::In(s),
            _ => Pick::Outermost,
        };
        // Clicking an object outside the entered group leaves it (empty canvas does not).
        let leaves = scope.is_some_and(|s| hit.is_some() && !inside(s));
        let action = this.selection.press_with(&ed.doc, p, tol, shift, pick);
        if leaves {
            this.scope = None;
        }
        self.as_mut().sync();
        match action {
            PressAction::Marquee => 0,
            PressAction::Move => 1,
            PressAction::Deselected => 2,
        }
    }

    pub fn marquee(
        mut self: Pin<&mut Self>,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        touch: bool,
        additive: bool,
    ) {
        let this = self.as_mut().rust_mut().get_mut();
        this.seal_history();
        let pick = this.live_scope().map_or(Pick::Outermost, Pick::In);
        let Some(ed) = this.editor.as_ref() else {
            return;
        };
        let r = KRect::new(x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1));
        let mode = if touch {
            RectMode::Touch
        } else {
            RectMode::Contain
        };
        this.selection
            .select_rect_with(&ed.doc, r, mode, additive, pick);
        self.sync();
    }

    pub fn select_all(mut self: Pin<&mut Self>) {
        let this = self.as_mut().rust_mut().get_mut();
        this.seal_history();
        let scope = this.live_scope();
        if let Some(ed) = this.editor.as_ref() {
            this.selection.select_all_in(&ed.doc, scope);
        }
        self.sync();
    }

    pub fn clear_selection(mut self: Pin<&mut Self>) {
        let this = self.as_mut().rust_mut().get_mut();
        this.seal_history();
        this.selection.clear();
        self.sync();
    }

    pub fn begin_move(mut self: Pin<&mut Self>) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            let (Some(ed), Some(full)) = (this.editor.as_ref(), this.full_scene.clone()) else {
                return;
            };
            if this.selection.is_empty() || this.move_active {
                return;
            }
            let Some(bounds) = this.selection.bounds(&ed.doc) else {
                return;
            };
            // The tiles to redraw without the selection, and to draw it in on its own layer, are those
            // its shadow reaches as well: a tile only the shadow is in would keep its old picture,
            // and the shadow there would stay put while the shape moves.
            let ink = this.selection_ink_bounds().unwrap_or(bounds);
            let ids: HashSet<u64> = this
                .selection
                .shape_ids(&ed.doc)
                .into_iter()
                .map(|i| i.0)
                .collect();
            // Overlay = the selected objects, in paint order; background = everything but them.
            let mut at: Vec<usize> = ids
                .iter()
                .filter_map(|i| this.full_index.get(i).copied())
                .collect();
            at.sort_unstable();
            let moving: Vec<_> = at.iter().map(|&i| full.objects[i].clone()).collect();
            this.overlay_scene = Some(Arc::new(Scene {
                objects: Arc::new(moving),
                hidden: Arc::default(),
            }));
            this.scene = Some(Arc::new(full.with_hidden(ids)));
            this.move_active = true;
            this.move_box = Some(bounds);
            this.xform = Affine::IDENTITY;
            // Re-render the tiles under the selection without it, then draw it on its own layer.
            this.invalidate(ink.inflate(2.0, 2.0));
            this.request_overlay(ink.inflate(2.0, 2.0));
            this.request_tiles();
        }
        self.sync();
    }

    pub fn commit_move(mut self: Pin<&mut Self>, dx: f64, dy: f64) {
        self.as_mut()
            .finish_drag(Affine::translate((dx, dy)), dx.hypot(dy) < 1e-9);
    }

    pub fn commit_transform(mut self: Pin<&mut Self>) {
        let xf = self.xform;
        self.as_mut().finish_drag(xf, xf == Affine::IDENTITY);
    }

    /// End a drag: apply `xf` to the selection as one undo step, or, if nothing
    /// changed, restore the tiles hidden while it was dragged.
    fn finish_drag(mut self: Pin<&mut Self>, xf: Affine, unchanged: bool) {
        let was_live = {
            let this = self.as_mut().rust_mut().get_mut();
            if !this.move_active && this.live.is_none() {
                return;
            }
            let live = this.live.take().is_some();
            let bounds = this.selection_ink_bounds();
            this.end_move();
            this.move_box = None;
            this.xform = Affine::IDENTITY;
            if live {
                // The shapes were edited as the drag went; an unchanged or aborted drag takes
                // the whole run back, anything else just ends it.
                let mut dirty = None;
                if let Some(ed) = this.editor.as_mut() {
                    if (unchanged || !xf.is_finite()) && this.live_edited {
                        dirty = ed.undo().ok().flatten();
                    }
                    ed.seal();
                }
                this.live_edited = false;
                if dirty.is_some() {
                    this.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
                }
            } else if unchanged || !xf.is_finite() {
                if let Some(b) = bounds {
                    this.after_edit(Some(b.inflate(2.0, 2.0)));
                }
            } else if let Some(ed) = this.editor.as_mut() {
                let cmd = ed.doc.transform_command(this.selection.ids(), xf);
                let dirty = ed.exec(cmd).ok().flatten();
                this.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
            }
            live
        };
        if was_live {
            self.as_mut().set_live_resize(false);
        }
        self.as_mut().publish_transform();
        self.as_mut().clear_guides();
        self.sync();
    }

    fn set_guides(mut self: Pin<&mut Self>, s: &Snapped) {
        self.as_mut().set_has_guide_x(s.guide_x.is_some());
        self.as_mut().set_has_guide_y(s.guide_y.is_some());
        if let Some(x) = s.guide_x {
            self.as_mut().set_guide_x(x);
        }
        if let Some(y) = s.guide_y {
            self.as_mut().set_guide_y(y);
        }
    }

    pub fn clear_guides(self: Pin<&mut Self>) {
        self.set_guides(&Snapped::default());
    }

    pub fn update_move(mut self: Pin<&mut Self>, dx: f64, dy: f64, bypass: bool) {
        let snapped = {
            let this = self.as_ref();
            match (&this.editor, this.move_box) {
                (Some(ed), Some(b)) if this.move_active => snap::snap_box(
                    &ed.doc,
                    b + oxi_doc::kurbo::Vec2::new(dx, dy),
                    &this.snap_config(bypass),
                    &this.dragged_ids(),
                ),
                _ => Snapped::default(),
            }
        };
        self.as_mut().set_mv_dx(dx + snapped.dx);
        self.as_mut().set_mv_dy(dy + snapped.dy);
        self.set_guides(&snapped);
    }

    /// Mirror `xform` into the `xfA`..`xfF` properties for the QML overlay.
    fn publish_transform(mut self: Pin<&mut Self>) {
        let [a, b, c, d, e, f] = self.xform.as_coeffs();
        self.as_mut().set_xf_a(a);
        self.as_mut().set_xf_b(b);
        self.as_mut().set_xf_c(c);
        self.as_mut().set_xf_d(d);
        self.as_mut().set_xf_e(e);
        self.as_mut().set_xf_f(f);
    }

    pub fn hit_handle(&self, x: f64, y: f64, tol: f64, gap: f64) -> i32 {
        let Some(ed) = self.editor.as_ref() else {
            return -1;
        };
        let Some(b) = self.selection.bounds(&ed.doc) else {
            return -1;
        };
        handles::hit_handle(b, Point::new(x, y), tol, gap).map_or(-1, Handle::index)
    }

    pub fn update_transform(
        mut self: Pin<&mut Self>,
        handle: i32,
        from_x: f64,
        from_y: f64,
        to_x: f64,
        to_y: f64,
        flags: i32,
    ) {
        let mut guides = Snapped::default();
        let mut started_live = false;
        {
            let this = self.as_mut().rust_mut().get_mut();
            let (Some(b), Some(h)) = (this.move_box, Handle::from_index(handle)) else {
                return;
            };
            if !this.move_active && this.live.is_none() {
                return;
            }
            let opts = DragOpts {
                constrain: flags & FLAG_CONSTRAIN != 0,
                from_center: flags & FLAG_FROM_CENTER != 0,
            };
            let (from, mut to) = (Point::new(from_x, from_y), Point::new(to_x, to_y));
            // Scaling: snap where the dragged handle itself ends up, on the axes it moves.
            if let (Handle::Scale(i), Some(ed)) = (h, this.editor.as_ref()) {
                let target = handles::handle_point(b, h, 0.0) + (to - from);
                let cfg = this.snap_config(flags & FLAG_BYPASS != 0);
                let s = snap::snap_point(&ed.doc, target, &cfg, &this.dragged_ids());
                let (moves_x, moves_y) = (i % 4 != 1, i % 4 != 3);
                if moves_x {
                    to.x += s.dx;
                    guides.guide_x = s.guide_x;
                }
                if moves_y {
                    to.y += s.dy;
                    guides.guide_y = s.guide_y;
                }
            }
            this.xform = handles::drag_transform(b, h, from, to, opts);
            if matches!(h, Handle::Scale(_))
                && this.live.is_none()
                && this.move_active
                && this.live_eligible()
            {
                this.start_live();
                started_live = true;
            }
            this.apply_live();
        }
        if started_live {
            self.as_mut().set_live_resize(true);
        }
        self.as_mut().set_guides(&guides);
        self.as_mut().publish_transform();
        if self.live.is_some() {
            self.sync(); // the shapes themselves changed: refresh the selection's size and style
        }
    }

    pub fn update_preview(
        mut self: Pin<&mut Self>,
        tool: i32,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        flags: i32,
    ) {
        let Some(tool) = ShapeTool::from_index(tool) else {
            return;
        };
        let opts = ShapeOpts {
            constrain: flags & FLAG_CONSTRAIN != 0,
            from_center: flags & FLAG_FROM_CENTER != 0,
        };
        let (a, b, snapped) = self.snapped_drag(x0, y0, x1, y1, flags & FLAG_BYPASS != 0);
        let (p, q) = if tool == ShapeTool::Line {
            tools::drag_line(a, b, opts)
        } else {
            let r = tools::drag_box(tool, a, b, opts);
            (Point::new(r.x0, r.y0), Point::new(r.x1, r.y1))
        };
        self.as_mut().set_pv_x0(p.x);
        self.as_mut().set_pv_y0(p.y);
        self.as_mut().set_pv_x1(q.x);
        self.as_mut().set_pv_y1(q.y);
        self.set_guides(&snapped);
    }

    pub fn create_shape(
        mut self: Pin<&mut Self>,
        tool: i32,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        flags: i32,
    ) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            let Some(tool) = ShapeTool::from_index(tool) else {
                return;
            };
            let opts = ShapeOpts {
                constrain: flags & FLAG_CONSTRAIN != 0,
                from_center: flags & FLAG_FROM_CENTER != 0,
            };
            let Some(shape) =
                tools::shape_from_drag(tool, Point::new(x0, y0), Point::new(x1, y1), opts)
            else {
                return;
            };
            let shape = tools::with_corner_radius(shape, this.new_corner_radius);
            let shape = this.with_picked_colours(shape);
            let Some(layer) = this.target_layer() else {
                return;
            };
            let Some(ed) = this.editor.as_mut() else {
                return;
            };
            let Ok((id, dirty)) = ed.add_shape(layer, shape) else {
                return;
            };
            this.selection.set(&[id]);
            if !this.append_to_scene(id) {
                this.rebuild_scene();
            }
            if let Some(d) = dirty {
                this.invalidate(d.inflate(2.0, 2.0));
            }
            this.request_tiles();
        }
        self.as_mut().clear_guides();
        self.sync();
    }

    pub fn nudge(mut self: Pin<&mut Self>, dx: f64, dy: f64) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            if this.move_active || this.selection.is_empty() {
                return;
            }
            if let Some(ed) = this.editor.as_mut() {
                let cmd = ed.doc.move_command(this.selection.ids(), dx, dy);
                let dirty = ed.exec(cmd).ok().flatten();
                this.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
            }
        }
        self.sync();
    }

    pub fn content_bounds(&self) -> QRectF {
        let all = self.editor.as_ref().and_then(|ed| {
            ed.doc
                .roots()
                .iter()
                .filter_map(|l| ed.doc.subtree_ink_bounds(*l))
                .reduce(|a, b| a.union(b))
        });
        all.map_or(QRectF::default(), |b| {
            QRectF::new(b.x0, b.y0, b.width(), b.height())
        })
    }

    pub fn delete_selection(mut self: Pin<&mut Self>) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            if let Some(ed) = this.editor.as_mut() {
                if !this.selection.is_empty() {
                    let cmd = ed.doc.delete_command(this.selection.ids());
                    let dirty = ed.exec(cmd).ok().flatten();
                    this.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
                }
            }
        }
        self.sync();
    }

    pub fn undo(mut self: Pin<&mut Self>) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            if let Some(ed) = this.editor.as_mut() {
                let dirty = ed.undo().ok().flatten();
                this.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
            }
        }
        self.sync();
    }

    pub fn redo(mut self: Pin<&mut Self>) {
        {
            let this = self.as_mut().rust_mut().get_mut();
            if let Some(ed) = this.editor.as_mut() {
                let dirty = ed.redo().ok().flatten();
                this.after_edit(dirty.map(|d| d.inflate(2.0, 2.0)));
            }
        }
        self.sync();
    }

    pub fn update_view(
        mut self: Pin<&mut Self>,
        width: f64,
        height: f64,
        pan_x: f64,
        pan_y: f64,
        zoom_index: i32,
        dpr: f64,
    ) {
        let t0 = Instant::now();
        let busy = {
            let this = self.as_mut().rust_mut().get_mut();
            this.view = View {
                width,
                height,
                pan_x,
                pan_y,
                zoom_index,
                dpr,
            };
            this.request_tiles();
            !this.inflight.is_empty()
        };
        let step = snap::effective_grid(GRID_SIZE, level_scale(zoom_index) as f64, GRID_MIN_PX);
        self.as_mut().set_grid_step(step);
        self.as_mut().set_busy(busy);
        MAX_UPDATE_VIEW_NS.fetch_max(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
    }

    pub fn pump(mut self: Pin<&mut Self>) {
        let t0 = Instant::now();
        let busy = {
            let this = self.as_mut().rust_mut().get_mut();
            let Some(pool) = this.pool.as_ref() else {
                return;
            };
            let mut n = 0u64;
            while let Some(r) = pool.try_recv() {
                n += 1;
                let key = r.req.key;
                // A tile that finished just before an edit made it stale may still be waiting in the
                // queue. It shows the document as it was (a moved shadow missing from it), and being
                // cached it would never be drawn again, so it is dropped. Not even `inflight` is
                // touched: that entry, if any, belongs to the newer request for the same tile.
                if r.token.is_cancelled() {
                    continue;
                }
                this.inflight.remove(&key);
                let Ok(buf) = r.tile else { continue };
                let buf = Arc::new(buf);
                if is_overlay(&key) {
                    // Overlay tiles are never cached; they only matter for the current drag.
                    if this.move_active
                        && key.zoom_level - OVERLAY_KEY_OFFSET == this.zoom_key
                        && !this.canvas.is_null()
                    {
                        unsafe { give_overlay_tile(this.canvas, key, &buf) };
                    }
                    continue;
                }
                this.cache.insert(key, buf.clone());
                if key.zoom_level == this.zoom_key && !this.canvas.is_null() {
                    unsafe { give_tile(this.canvas, key, &buf) };
                    this.delivered.insert(key);
                }
            }
            MAX_TILES_PER_PUMP.fetch_max(n, Ordering::Relaxed);
            !this.inflight.is_empty()
        };
        self.as_mut().flush_shadow_pending();
        let busy = busy || !self.inflight.is_empty();
        self.as_mut().set_busy(busy);
        MAX_PUMP_NS.fetch_max(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
    }

    pub fn screenshot_path(&self) -> QString {
        QString::from(
            std::env::var("OXIMAROON_SCREENSHOT")
                .unwrap_or_default()
                .as_str(),
        )
    }

    pub fn screenshot_drag(&self) -> QString {
        QString::from(
            std::env::var("OXIMAROON_SHOT_DRAG")
                .unwrap_or_default()
                .as_str(),
        )
    }

    pub fn screenshot_zoom(&self) -> i32 {
        std::env::var("OXIMAROON_SHOT_ZOOM")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    }

    pub fn self_test(&self) -> bool {
        std::env::var_os("OXIMAROON_SELFTEST").is_some()
    }

    pub fn stats(&self) -> QString {
        let ms = |a: &AtomicU64| a.load(Ordering::Relaxed) as f64 / 1e6;
        QString::from(
            format!(
                "backend GUI-thread max: updateView {:.2} ms, pump {:.2} ms ({} tiles/pump), scene rebuild {:.2} ms",
                ms(&MAX_UPDATE_VIEW_NS),
                ms(&MAX_PUMP_NS),
                MAX_TILES_PER_PUMP.load(Ordering::Relaxed),
                ms(&MAX_SCENE_BUILD_NS)
            )
            .as_str(),
        )
    }
}
