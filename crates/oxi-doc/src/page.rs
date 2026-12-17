//! The document's page: the sheet drawn on the pasteboard. It never clips anything; it is
//! the reference for sizes and the default area for export.
//!
//! Sizes are stored in document units (CSS pixels, 96 per inch) so they share a scale with
//! every shape; the unit is only how sizes are shown and typed.

use kurbo::{Point, Rect};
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

/// The space between neighbouring pages on the pasteboard, in document units.
pub const PAGE_GAP: f64 = 48.0;

/// The pages: one size for all of them, in document units, and the unit the document is shown
/// in. They sit one below another on the pasteboard, the first with its top-left corner at the
/// origin, `PAGE_GAP` apart. The pasteboard is shared: objects belong to no page, but the
/// ones whose middle is on a page travel with it when pages are added, removed or reordered.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub width: f64,
    pub height: f64,
    pub unit: Unit,
    /// How many pages there are (at least one).
    pub count: u32,
}

impl Page {
    /// A page of `w` by `h` in `unit`.
    pub fn sized(w: f64, h: f64, unit: Unit) -> Page {
        let k = unit.px_per_unit();
        Page {
            width: w * k,
            height: h * k,
            unit,
            count: 1,
        }
    }

    pub fn a4() -> Page {
        Page::sized(210.0, 297.0, Unit::Mm)
    }

    /// How far apart the top edges of neighbouring pages are.
    pub fn step(&self) -> f64 {
        self.height + PAGE_GAP
    }

    /// The area of page `i` (counting from 0; past the last, where it would be).
    pub fn rect_of(&self, i: usize) -> Rect {
        let y = i as f64 * self.step();
        Rect::new(0.0, y, self.width, y + self.height)
    }

    /// The area of every page, in order.
    pub fn rects(&self) -> impl Iterator<Item = Rect> + '_ {
        (0..self.count as usize).map(|i| self.rect_of(i))
    }

    /// The area from the first page's top edge to the last page's bottom edge.
    pub fn span(&self) -> Rect {
        Rect::new(
            0.0,
            0.0,
            self.width,
            self.rect_of(self.count.max(1) as usize - 1).y1,
        )
    }

    /// The page that has `p` on it, if any.
    pub fn index_at(&self, p: Point) -> Option<usize> {
        self.rects().position(|r| r.contains(p))
    }

    /// The page closest to `p` in the stack of pages (the one it is on, or the nearest above
    /// or below it): what "the page this is on" means for something in the gap or off the
    /// page.
    pub fn nearest(&self, p: Point) -> usize {
        let k = ((p.y - self.height / 2.0) / self.step()).round();
        (k.max(0.0) as usize).min(self.count.max(1) as usize - 1)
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
