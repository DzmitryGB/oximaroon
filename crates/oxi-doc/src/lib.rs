//! Document core (M1): scene graph with stable object IDs, styles,
//! command-based undo/redo, R-tree hit testing and the native file format.

pub mod align;
pub mod arrange;
pub mod base64;
pub mod boolean;
mod clip;
mod command;
mod doc;
mod file;
pub mod fillrule;
pub mod geom;
pub mod gradient;
mod group;
pub mod guide;
pub mod handles;
mod image;
mod label;
mod layers;
mod model;
pub mod nodes;
mod page;
mod pages;
mod pathops;
pub mod pen;
pub mod recovery;
mod scene;
mod selection;
pub mod snap;
pub mod svg;
mod template;
pub mod textsession;
pub mod tools;

pub use align::{Align, AlignTo, Distribute};
pub use arrange::Arrange;
pub use boolean::BoolOp;
pub use clip::{Clip, ClipError, CLIP_MIME, CLIP_VERSION};
pub use command::{Command, Editor, SubTree};
pub use doc::{DocError, Document};
pub use file::{FileError, FORMAT_VERSION};
pub use guide::{Guide, MAX_GUIDES};
pub use image::{ImageData, MAX_IMAGE_PIXELS, MAX_IMAGE_SIDE};
pub use label::LabelBox;
pub use layers::LayerInfo;
pub use model::{
    Attach, AttachMode, Cap, Dash, GradientStop, Join, Kind, Node, ObjId, Paint, Placeholder,
    Shadow, Stroke, Style, Transparency, TransparencyMode, VAlign, LABEL_PAD,
};
pub use page::{Page, Unit, PAGE_GAP, PRESETS};
pub use scene::{build_scene, resolve_transparency, scene_object};
pub use selection::{Pick, PressAction, RectMode, Selection};
pub use template::{Template, TemplateMaster, TemplatePart};

pub use kurbo;
