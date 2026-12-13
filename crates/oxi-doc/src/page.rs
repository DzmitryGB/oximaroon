//! The document's page: the sheet drawn on the pasteboard. It never clips anything; it is
//! the reference for sizes and the default area for export.
//!
//! Sizes are stored in document units (CSS pixels, 96 per inch) so they share a scale with
//! every shape; the unit is only how sizes are shown and typed.

use kurbo::Rect;
use serde::{Deserialize, Serialize};

/// A unit of length for showing and typing sizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Unit {
    Px,
    Mm,
    In,
    Pt,
}

impl Unit {
    pub const ALL: [Unit; 4] = [Unit::Px, Unit::Mm, Unit::In, Unit::Pt];

    /// Document units (px) in one of this unit.
    pub fn px_per_unit(self) -> f64 {
        match self {
            Unit::Px => 1.0,
            Unit::Mm => 96.0 / 25.4,
            Unit::In => 96.0,
            Unit::Pt => 96.0 / 72.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Unit::Px => "px",
            Unit::Mm => "mm",
            Unit::In => "in",
            Unit::Pt => "pt",
        }
    }

    pub fn from_index(i: i32) -> Unit {
        Unit::ALL
            .get(i.max(0) as usize)
            .copied()
            .unwrap_or(Unit::Mm)
    }

    pub fn index(self) -> i32 {
        Unit::ALL.iter().position(|u| *u == self).unwrap_or(1) as i32
    }
}

/// The page: its size in document units, with its top-left corner at the origin, and the
/// unit the document is shown in.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub width: f64,
    pub height: f64,
    pub unit: Unit,
}

impl Page {
    /// A page of `w` by `h` in `unit`.
    pub fn sized(w: f64, h: f64, unit: Unit) -> Page {
        let k = unit.px_per_unit();
        Page {
            width: w * k,
            height: h * k,
            unit,
        }
    }

    pub fn a4() -> Page {
        Page::sized(210.0, 297.0, Unit::Mm)
    }

    pub fn rect(&self) -> Rect {
        Rect::new(0.0, 0.0, self.width, self.height)
    }
}

impl Default for Page {
    fn default() -> Self {
        Page::a4()
    }
}

/// Page sizes in millimetres (portrait): the presets of the document setup.
pub const PRESETS: [(&str, f64, f64); 7] = [
    ("A5", 148.0, 210.0),
    ("A4", 210.0, 297.0),
    ("A3", 297.0, 420.0),
    ("A2", 420.0, 594.0),
    ("Letter", 215.9, 279.4),
    ("Legal", 215.9, 355.6),
    ("Tabloid", 279.4, 431.8),
];
