//! A presentation template's package, kept with the document: the slide masters, slide layouts
//! (the "slide designs"), themes and the media they use, as the original OOXML parts. A `.pptx`
//! export writes them back verbatim, so PowerPoint offers the same designs the template had.
//! The document never interprets them; the importer fills this in and the exporter reads it.

use serde::{Deserialize, Serialize};

use crate::ObjId;

/// One file of the template package, with its package path (`ppt/slideLayouts/slideLayout1.xml`)
/// and MIME type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplatePart {
    pub path: String,
    pub content_type: String,
    #[serde(with = "b64")]
    pub data: Vec<u8>,
}

/// A slide master the presentation lists, with its `<p:sldMasterId id>`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateMaster {
    pub id: u64,
    pub path: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Template {
    /// Every part to write back, relationships (`.rels`) included.
    pub parts: Vec<TemplatePart>,
    pub masters: Vec<TemplateMaster>,
    /// Layout part paths, in the order the template's own layout list shows them.
    pub layouts: Vec<String>,
    /// Which layout a slide was imported from: the imported group's id, and the layout's path.
    /// Slides are found through the objects on them, so deleting or moving pages leaves the
    /// links right.
    pub links: Vec<(ObjId, String)>,
}

impl Template {
    /// Same package (parts, masters and layouts), ignoring which slides link where.
    pub fn same_package(&self, other: &Template) -> bool {
        self.parts == other.parts && self.masters == other.masters && self.layouts == other.layouts
    }

    /// The layout path linked to `id`, if any.
    pub fn layout_of(&self, id: ObjId) -> Option<&str> {
        self.links
            .iter()
            .find(|(o, _)| *o == id)
            .map(|(_, p)| p.as_str())
    }
}

mod b64 {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&crate::base64::encode(v))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let t = String::deserialize(d)?;
        crate::base64::decode(&t).ok_or_else(|| serde::de::Error::custom("bad base64"))
    }
}
