//! Aligning and distributing objects.
//!
//! Everything works on the objects' bounding boxes in world space (the boxes the selection shows,
//! stroke included), and only ever moves objects: nothing is scaled or rotated.
//!
//! * **Align** puts one edge or centre of every box on the same line: the selection's own extent
//!   (so the leftmost object stays where it is when aligning left), or the page.
//! * **Distribute** spaces three or more objects evenly along one axis, keeping the two outermost
//!   where they are: either the same distance between their *centres*, or the same *gap* between
//!   one object's far edge and the next one's near edge.

use kurbo::{Affine, Rect};

use crate::{Command, DocError, Document, Editor, ObjId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    CenterH,
    Right,
    Top,
    CenterV,
    Bottom,
}

impl Align {
    /// The numbering the UI uses: left, centre, right, top, middle, bottom.
    pub fn from_index(i: i32) -> Option<Align> {
        Some(match i {
            0 => Align::Left,
            1 => Align::CenterH,
            2 => Align::Right,
            3 => Align::Top,
            4 => Align::CenterV,
            5 => Align::Bottom,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Distribute {
    /// Equal distance between centres, left to right.
    CentersH,
    /// Equal distance between centres, top to bottom.
    CentersV,
    /// Equal space between neighbours, left to right.
    GapsH,
    /// Equal space between neighbours, top to bottom.
    GapsV,
}

impl Distribute {
    pub fn from_index(i: i32) -> Option<Distribute> {
        Some(match i {
            0 => Distribute::CentersH,
            1 => Distribute::CentersV,
            2 => Distribute::GapsH,
            3 => Distribute::GapsV,
            _ => return None,
        })
    }
}

/// What to align to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignTo {
    /// The extent of the objects being aligned.
    Selection,
    /// The page.
    Page,
}

/// How far to move each box (dx, dy) so that all line up on `how` within `to`.
pub fn align_offsets(boxes: &[Rect], how: Align, to: Rect) -> Vec<(f64, f64)> {
    boxes
        .iter()
        .map(|b| match how {
            Align::Left => (to.x0 - b.x0, 0.0),
            Align::CenterH => (to.center().x - b.center().x, 0.0),
            Align::Right => (to.x1 - b.x1, 0.0),
            Align::Top => (0.0, to.y0 - b.y0),
            Align::CenterV => (0.0, to.center().y - b.center().y),
            Align::Bottom => (0.0, to.y1 - b.y1),
        })
        .collect()
}

/// How far to move each box so they are spread evenly along an axis. The first and last box by
/// position stay put. Fewer than three boxes need no change.
pub fn distribute_offsets(boxes: &[Rect], how: Distribute) -> Vec<(f64, f64)> {
    let n = boxes.len();
    let mut out = vec![(0.0, 0.0); n];
    if n < 3 {
        return out;
    }
    let horizontal = matches!(how, Distribute::CentersH | Distribute::GapsH);
    // Position along the axis: (near edge, far edge, centre).
    let span = |b: &Rect| {
        if horizontal {
            (b.x0, b.x1, b.center().x)
        } else {
            (b.y0, b.y1, b.center().y)
        }
    };
    let mut order: Vec<usize> = (0..n).collect();
    // By centre, ties by near edge and then by the given order, so the result is stable.
    order.sort_by(|&a, &b| {
        let (sa, sb) = (span(&boxes[a]), span(&boxes[b]));
        sa.2.total_cmp(&sb.2)
            .then(sa.0.total_cmp(&sb.0))
            .then(a.cmp(&b))
    });
    let first = span(&boxes[order[0]]);
    let last = span(&boxes[order[n - 1]]);

    // The new near edge of each box, in `order`.
    let mut near = vec![0.0; n];
    match how {
        Distribute::CentersH | Distribute::CentersV => {
            let step = (last.2 - first.2) / (n - 1) as f64;
            for (k, &i) in order.iter().enumerate() {
                let s = span(&boxes[i]);
                let centre = first.2 + step * k as f64;
                near[k] = centre - (s.1 - s.0) / 2.0;
            }
        }
        Distribute::GapsH | Distribute::GapsV => {
            let sizes: f64 = order
                .iter()
                .map(|&i| {
                    let s = span(&boxes[i]);
                    s.1 - s.0
                })
                .sum();
            let gap = (last.1 - first.0 - sizes) / (n - 1) as f64;
            let mut at = first.0;
            for (k, &i) in order.iter().enumerate() {
                let s = span(&boxes[i]);
                near[k] = at;
                at += (s.1 - s.0) + gap;
            }
        }
    }
    for (k, &i) in order.iter().enumerate() {
        let d = near[k] - span(&boxes[i]).0;
        out[i] = if horizontal { (d, 0.0) } else { (0.0, d) };
    }
    out
}

fn moves(doc: &Document, ids: &[ObjId], offsets: &[(f64, f64)]) -> Option<Command> {
    let mut cmds = Vec::new();
    for (&id, &(dx, dy)) in ids.iter().zip(offsets) {
        // Below a thousandth of a unit there is nothing to see, and no reason to add an undo entry.
        if dx.abs() < 1e-3 && dy.abs() < 1e-3 {
            continue;
        }
        if let Command::Batch(c) = doc.transform_command(&[id], Affine::translate((dx, dy))) {
            cmds.extend(c);
        }
    }
    match cmds.len() {
        0 => None,
        _ => Some(Command::Batch(cmds)),
    }
}

impl Document {
    fn boxes_of(&self, ids: &[ObjId]) -> Result<Vec<Rect>, DocError> {
        ids.iter()
            .map(|&id| {
                self.node(id).ok_or(DocError::NoSuchNode(id))?;
                let b = self.subtree_bounds(id).ok_or(DocError::WrongKind(id))?;
                // A shape's text goes with it: its box takes in the text lying outside it too (a
                // curve with nothing drawn is lined up by its text).
                Ok(self
                    .subtree_ids(id)
                    .into_iter()
                    .filter_map(|i| self.label_of(i))
                    .filter_map(|l| self.subtree_bounds(l))
                    .fold(b, |a, l| a.union(l)))
            })
            .collect()
    }

    /// The moves that align `ids`, or `None` if they already are. Aligning one object only makes
    /// sense against the page, so a single object ignores `to` and uses the page.
    pub fn align_command(
        &self,
        ids: &[ObjId],
        how: Align,
        to: AlignTo,
    ) -> Result<Option<Command>, DocError> {
        let boxes = self.boxes_of(ids)?;
        let target = match (to, boxes.len()) {
            (_, 0) => return Ok(None),
            (AlignTo::Selection, n) if n >= 2 => boxes
                .iter()
                .copied()
                .reduce(|a, b| a.union(b))
                .expect("a box"),
            // The page the objects are on (the nearest, when they are between or off the pages).
            _ => {
                let all = boxes
                    .iter()
                    .copied()
                    .reduce(|a, b| a.union(b))
                    .expect("a box");
                self.page().rect_of(self.page_of(all))
            }
        };
        Ok(moves(self, ids, &align_offsets(&boxes, how, target)))
    }

    /// The moves that spread `ids` evenly, or `None` if they already are (or there are fewer
    /// than three).
    pub fn distribute_command(
        &self,
        ids: &[ObjId],
        how: Distribute,
    ) -> Result<Option<Command>, DocError> {
        let boxes = self.boxes_of(ids)?;
        Ok(moves(self, ids, &distribute_offsets(&boxes, how)))
    }
}

impl Editor {
    /// Align `ids` as one undo step. `NothingToDo` if they already are.
    pub fn align(
        &mut self,
        ids: &[ObjId],
        how: Align,
        to: AlignTo,
    ) -> Result<Option<Rect>, DocError> {
        match self.doc.align_command(ids, how, to)? {
            Some(cmd) => self.exec(cmd),
            None => Err(DocError::NothingToDo),
        }
    }

    /// Spread `ids` evenly as one undo step. `NothingToDo` if they already are, or fewer than
    /// three were given.
    pub fn distribute(&mut self, ids: &[ObjId], how: Distribute) -> Result<Option<Rect>, DocError> {
        match self.doc.distribute_command(ids, how)? {
            Some(cmd) => self.exec(cmd),
            None => Err(DocError::NothingToDo),
        }
    }
}
