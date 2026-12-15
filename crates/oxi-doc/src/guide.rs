//! Guides: straight lines across the page that objects and other guides snap to. They belong to
//! the document (saved, undoable) but are never drawn by the renderer or exported.

use serde::{Deserialize, Serialize};

use crate::Document;

/// The most guides a document keeps; a bigger list is cut at this length.
pub const MAX_GUIDES: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Guide {
    /// A vertical guide is the line `x = pos`, a horizontal one the line `y = pos`.
    pub vertical: bool,
    /// World units.
    pub pos: f64,
}

/// `guides` without anything that is not a finite number and without repeats (two guides on
/// the same line count as one), at most [`MAX_GUIDES`] long, in the order given.
pub fn cleaned(guides: &[Guide]) -> Vec<Guide> {
    let mut out: Vec<Guide> = Vec::with_capacity(guides.len().min(MAX_GUIDES));
    for g in guides {
        if !g.pos.is_finite() || g.pos.abs() > 1e9 {
            continue;
        }
        if out
            .iter()
            .any(|o| o.vertical == g.vertical && (o.pos - g.pos).abs() < 1e-6)
        {
            continue;
        }
        if out.len() == MAX_GUIDES {
            break;
        }
        out.push(*g);
    }
    out
}

impl Document {
    pub fn guides(&self) -> &[Guide] {
        &self.guides
    }
}
