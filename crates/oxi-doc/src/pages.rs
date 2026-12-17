//! Working with the pages: resizing them all, adding, duplicating, removing and moving one.
//!
//! The pages sit one below another on a shared pasteboard (see [`Page`]). An object belongs to
//! a page when the middle of its box is on that page; it then travels with the page when the
//! stack changes. Everything else on the pasteboard stays where it is. Each operation is one undo
//! step.

use std::collections::HashMap;

use kurbo::{Affine, Rect, Vec2};

use crate::{Clip, Command, DocError, Document, Editor, ObjId, Page};

impl Document {
    /// The top-level objects (the children of the layers) on each page, in paint order.
    pub fn page_items(&self) -> Vec<Vec<ObjId>> {
        let page = self.page();
        let mut out = vec![Vec::new(); page.count as usize];
        for layer in self.roots() {
            let Some(n) = self.node(*layer) else { continue };
            for &id in n.kind.children() {
                let Some(b) = self.subtree_bounds(id) else {
                    continue;
                };
                if let Some(i) = page.index_at(b.center()) {
                    out[i].push(id);
                }
            }
        }
        out
    }

    /// The page the middle of `r` is on, or the nearest one.
    pub fn page_of(&self, r: Rect) -> usize {
        self.page().nearest(r.center())
    }
}

/// Moves of `items` down by `dy` along the stack of pages.
fn shift(doc: &Document, items: &[ObjId], dy: f64) -> Vec<Command> {
    if dy.abs() < 1e-9 || items.is_empty() {
        return Vec::new();
    }
    match doc.transform_command(items, Affine::translate((0.0, dy))) {
        Command::Batch(c) => c,
        c => vec![c],
    }
}

impl Editor {
    /// Run `cmds` as one undo step and say what to repaint (everything the stack covers).
    fn run_pages(&mut self, cmds: Vec<Command>) -> Result<Option<Rect>, DocError> {
        let dirty = self.exec(Command::Batch(cmds))?;
        Ok(dirty.map(|d| d.union(self.doc.page().span())))
    }

    /// Give every page a new size and unit, keeping the objects on each page where they are
    /// on it (the pages further along move apart or together, and their objects with them).
    /// The number of pages does not change.
    pub fn set_page_size(&mut self, size: Page) -> Result<Option<Rect>, DocError> {
        let old = self.doc.page();
        let new = Page {
            count: old.count,
            ..size
        };
        if new == old {
            return Ok(None);
        }
        let mut cmds = vec![Command::SetPage(new)];
        for (i, items) in self.doc.page_items().iter().enumerate().skip(1) {
            cmds.extend(shift(
                &self.doc,
                items,
                i as f64 * (new.step() - old.step()),
            ));
        }
        self.run_pages(cmds)
    }

    /// A new empty page at index `at` (0 to the number of pages), the later pages moving along.
    pub fn add_page(&mut self, at: usize) -> Result<Option<Rect>, DocError> {
        let old = self.doc.page();
        let at = at.min(old.count as usize);
        let mut cmds = vec![Command::SetPage(Page {
            count: old.count + 1,
            ..old
        })];
        for items in self.doc.page_items().iter().skip(at) {
            cmds.extend(shift(&self.doc, items, old.step()));
        }
        self.run_pages(cmds)
    }

    /// A copy of page `i`, with its objects, as the page after it. Returns the new objects.
    pub fn duplicate_page(&mut self, i: usize) -> Result<(Vec<ObjId>, Option<Rect>), DocError> {
        let old = self.doc.page();
        if i >= old.count as usize {
            return Err(DocError::BadIndex);
        }
        let items = self.doc.page_items();
        let mut cmds = vec![Command::SetPage(Page {
            count: old.count + 1,
            ..old
        })];
        for later in items.iter().skip(i + 1) {
            cmds.extend(shift(&self.doc, later, old.step()));
        }
        // Each layer's share of the page is copied into the same layer.
        let mut by_layer: Vec<(ObjId, Vec<ObjId>)> = Vec::new();
        for &id in &items[i] {
            let Some(layer) = self.doc.node(id).and_then(|n| n.parent) else {
                continue;
            };
            match by_layer.iter_mut().find(|(l, _)| *l == layer) {
                Some((_, v)) => v.push(id),
                None => by_layer.push((layer, vec![id])),
            }
        }
        let mut fresh = Vec::new();
        for (layer, ids) in by_layer {
            if let Some(clip) = Clip::copy(&self.doc, &ids) {
                let (new, adds) = self.paste_commands(&clip, layer, Vec2::new(0.0, old.step()))?;
                fresh.extend(new);
                cmds.extend(adds);
            }
        }
        let dirty = self.run_pages(cmds)?;
        Ok((fresh, dirty))
    }

    /// Remove page `i` and the objects on it; the later pages move up. The last page cannot be
    /// removed.
    pub fn delete_page(&mut self, i: usize) -> Result<Option<Rect>, DocError> {
        let old = self.doc.page();
        if old.count < 2 {
            return Err(DocError::NothingToDo);
        }
        if i >= old.count as usize {
            return Err(DocError::BadIndex);
        }
        let items = self.doc.page_items();
        let mut cmds = vec![Command::SetPage(Page {
            count: old.count - 1,
            ..old
        })];
        cmds.extend(items[i].iter().map(|&id| Command::Remove { id }));
        for later in items.iter().skip(i + 1) {
            cmds.extend(shift(&self.doc, later, -old.step()));
        }
        self.run_pages(cmds)
    }

    /// Move page `from` (with its objects) to index `to`; the pages between shift by one.
    pub fn move_page(&mut self, from: usize, to: usize) -> Result<Option<Rect>, DocError> {
        let old = self.doc.page();
        let n = old.count as usize;
        if from >= n || to >= n {
            return Err(DocError::BadIndex);
        }
        if from == to {
            return Ok(None);
        }
        let items = self.doc.page_items();
        // Where each page ends up.
        let place: HashMap<usize, usize> = (0..n)
            .map(|p| {
                let q = if p == from {
                    to
                } else if from < to && p > from && p <= to {
                    p - 1
                } else if to < from && p >= to && p < from {
                    p + 1
                } else {
                    p
                };
                (p, q)
            })
            .collect();
        let mut cmds = Vec::new();
        for (p, its) in items.iter().enumerate() {
            cmds.extend(shift(
                &self.doc,
                its,
                (place[&p] as f64 - p as f64) * old.step(),
            ));
        }
        self.run_pages(cmds)
    }
}
