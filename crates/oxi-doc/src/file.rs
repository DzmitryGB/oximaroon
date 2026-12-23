//! Native file format, v1: a JSON document with a format tag and a version.
//! Nodes are written sorted by id so saves are deterministic.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};

use serde::{Deserialize, Serialize};

use crate::{Document, Kind, Node, ObjId};

/// v1 adds the optional `template` (see [`crate::Template`]) and the per-node `locked` and
/// `placeholder` fields. v0 files are no longer read.
pub const FORMAT_VERSION: u32 = 1;
const FORMAT_TAG: &str = "oximaroon";

#[derive(Debug)]
pub enum FileError {
    Io(std::io::Error),
    Json(serde_json::Error),
    NotADocument,
    /// Written by a newer version of the program.
    Unsupported {
        found: u32,
        supported: u32,
    },
    Corrupt(String),
    /// Written by an older version of the program whose format is no longer read.
    TooOld {
        found: u32,
        required: u32,
    },
}

impl std::fmt::Display for FileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FileError::Io(e) => write!(f, "I/O error: {e}"),
            FileError::Json(e) => write!(f, "malformed file: {e}"),
            FileError::NotADocument => write!(f, "not a Oximaroon document"),
            FileError::Unsupported { found, supported } => {
                write!(
                    f,
                    "file format v{found} is newer than supported v{supported}"
                )
            }
            FileError::TooOld { found, required } => write!(
                f,
                "file format v{found} is no longer supported (v{required} is needed)"
            ),
            FileError::Corrupt(why) => write!(f, "corrupt document: {why}"),
        }
    }
}

impl std::error::Error for FileError {}

impl From<std::io::Error> for FileError {
    fn from(e: std::io::Error) -> Self {
        FileError::Io(e)
    }
}

impl From<serde_json::Error> for FileError {
    fn from(e: serde_json::Error) -> Self {
        FileError::Json(e)
    }
}

#[derive(Serialize, Deserialize)]
struct FileDoc {
    format: String,
    version: u32,
    next_id: u64,
    roots: Vec<ObjId>,
    nodes: Vec<Node>,
    page: crate::Page,
    guides: Vec<crate::Guide>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    template: Option<crate::Template>,
}

#[derive(Deserialize)]
struct Header {
    format: String,
    version: u32,
}

/// The nodes must form a forest under the layers in `roots`: every node is listed exactly once
/// (as a root or as a child of its parent) and can be reached from a root. Anything else would
/// send a walk up or down the tree round in circles, or leave objects nothing can get at.
fn check_tree(nodes: &HashMap<ObjId, Node>, roots: &[ObjId]) -> Result<(), String> {
    let mut seen = HashSet::with_capacity(nodes.len());
    let mut stack = Vec::new();
    for r in roots {
        match nodes.get(r) {
            Some(n) if matches!(n.kind, Kind::Layer { .. }) && n.parent.is_none() => {}
            _ => return Err(format!("root {} is not a top-level layer", r.0)),
        }
        if !seen.insert(*r) {
            return Err(format!("layer {} is listed twice", r.0));
        }
        stack.push(*r);
    }
    while let Some(id) = stack.pop() {
        for c in nodes[&id].kind.children() {
            match nodes.get(c) {
                Some(cn) if cn.parent != Some(id) => {
                    return Err(format!(
                        "{} lists {} as a child, but that names another parent",
                        id.0, c.0
                    ))
                }
                Some(cn) if matches!(cn.kind, Kind::Layer { .. }) => {
                    return Err(format!("layer {} is inside {}", c.0, id.0))
                }
                Some(_) => {}
                None => return Err(format!("{} lists a missing child {}", id.0, c.0)),
            }
            if !seen.insert(*c) {
                return Err(format!("{} is listed twice as a child", c.0));
            }
            stack.push(*c);
        }
    }
    // Sorted, so the same file always gives the same message.
    if let Some(id) = nodes.keys().filter(|id| !seen.contains(id)).min() {
        return Err(format!("{} is not reachable from any layer", id.0));
    }
    if let Some(id) = nodes
        .values()
        .filter(|n| !n.transform.is_finite())
        .map(|n| n.id)
        .min()
    {
        return Err(format!("{} has a transform that is not a number", id.0));
    }
    Ok(())
}

impl Document {
    pub fn save<W: Write>(&self, w: W) -> Result<(), FileError> {
        let mut nodes: Vec<Node> = self.nodes.values().cloned().collect();
        nodes.sort_by_key(|n| n.id);
        let file = FileDoc {
            format: FORMAT_TAG.into(),
            version: FORMAT_VERSION,
            next_id: self.next_id,
            roots: self.roots.clone(),
            nodes,
            page: self.page,
            guides: self.guides.clone(),
            template: self.template.clone(),
        };
        serde_json::to_writer(w, &file)?;
        Ok(())
    }

    pub fn load<R: Read>(mut r: R) -> Result<Document, FileError> {
        let mut bytes = Vec::new();
        r.read_to_end(&mut bytes)?;
        // Check the header first so a newer file gets a clear error even if
        // its body no longer parses.
        let header: Header = serde_json::from_slice(&bytes).map_err(|_| FileError::NotADocument)?;
        if header.format != FORMAT_TAG {
            return Err(FileError::NotADocument);
        }
        if header.version > FORMAT_VERSION {
            return Err(FileError::Unsupported {
                found: header.version,
                supported: FORMAT_VERSION,
            });
        }
        if header.version < FORMAT_VERSION {
            return Err(FileError::TooOld {
                found: header.version,
                required: FORMAT_VERSION,
            });
        }
        let file: FileDoc = serde_json::from_slice(&bytes)?;

        let mut nodes = HashMap::with_capacity(file.nodes.len());
        let mut max_id = 0;
        for n in file.nodes {
            max_id = max_id.max(n.id.0);
            let id = n.id;
            if nodes.insert(id, n).is_some() {
                return Err(FileError::Corrupt(format!("duplicate id {}", id.0)));
            }
        }
        check_tree(&nodes, &file.roots).map_err(FileError::Corrupt)?;

        let mut doc = Document {
            nodes,
            roots: file.roots,
            next_id: file.next_id.max(max_id + 1),
            page: file.page,
            guides: crate::guide::cleaned(&file.guides),
            template: file.template,
            ..Document::default()
        };
        doc.rebuild_index();
        Ok(doc)
    }

    /// Deterministic serialized form; equal documents give equal bytes.
    pub fn snapshot(&self) -> Vec<u8> {
        let mut v = Vec::new();
        self.save(&mut v).expect("serialize to memory");
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestNode<'a> = (u64, Option<u64>, Option<&'a [u64]>);

    /// A file with these `(id, parent, children)` nodes; `children: None` makes a rectangle.
    fn file(roots: &[u64], nodes: &[TestNode]) -> Vec<u8> {
        let nodes: Vec<serde_json::Value> = nodes
            .iter()
            .map(|&(id, parent, children)| {
                let kind = match children {
                    Some(c) if parent.is_none() => serde_json::json!({"Layer": {"children": c}}),
                    Some(c) => serde_json::json!({"Group": {"children": c}}),
                    None => serde_json::json!({"Rect": {"w": 1.0, "h": 1.0, "radius": 0.0}}),
                };
                serde_json::json!({
                    "id": id, "parent": parent, "kind": kind,
                    "transform": [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                    "style": {"fill": null, "stroke": null}, "visible": true, "name": null,
                })
            })
            .collect();
        serde_json::to_vec(&serde_json::json!({
            "format": "oximaroon", "version": 1, "next_id": 1, "roots": roots, "nodes": nodes,
            "page": {"width": 100.0, "height": 100.0, "unit": "mm", "count": 1}, "guides": [],
        }))
        .unwrap()
    }

    fn why(bytes: &[u8]) -> String {
        match Document::load(bytes) {
            Err(FileError::Corrupt(why)) => why,
            Err(e) => panic!("{e}"),
            Ok(_) => panic!("loaded"),
        }
    }

    #[test]
    fn a_sound_tree_loads() {
        let f = file(
            &[1],
            &[
                (1, None, Some(&[2])),
                (2, Some(1), Some(&[3])),
                (3, Some(2), None),
            ],
        );
        assert_eq!(Document::load(&f[..]).unwrap().len(), 3);
    }

    #[test]
    fn a_cycle_of_groups_is_refused() {
        let f = file(
            &[1],
            &[
                (1, None, Some(&[])),
                (2, Some(3), Some(&[3, 4])),
                (3, Some(2), Some(&[2])),
                (4, Some(2), None),
            ],
        );
        assert_eq!(why(&f), "2 is not reachable from any layer");
    }

    #[test]
    fn a_child_listed_twice_is_refused() {
        let f = file(&[1], &[(1, None, Some(&[2, 2])), (2, Some(1), None)]);
        assert_eq!(why(&f), "2 is listed twice as a child");
    }

    #[test]
    fn a_node_its_parent_does_not_list_is_refused() {
        let f = file(&[1], &[(1, None, Some(&[])), (2, Some(1), None)]);
        assert_eq!(why(&f), "2 is not reachable from any layer");
    }

    #[test]
    fn a_layer_listed_twice_is_refused() {
        let f = file(&[1, 1], &[(1, None, Some(&[]))]);
        assert_eq!(why(&f), "layer 1 is listed twice");
    }
}
