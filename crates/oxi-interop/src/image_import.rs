//! Placing a picture file (PNG or JPEG) as an image object.
//!
//! PNGs are kept as they are. JPEGs are decoded to pixels (and turned upright when the camera
//! recorded an EXIF orientation) and kept as PNG, which is what an image object stores. The
//! picture is put in the middle of a chosen point at its pixel size (one pixel = one unit),
//! shrunk to fit if it would be bigger than the room given, and selected by the caller.

use std::fmt;

use oxi_doc::kurbo::{Affine, Point, Rect};
use oxi_doc::{Command, Editor, ImageData, Kind, Node, ObjId, Style, SubTree};

#[derive(Debug)]
pub enum ImageImportError {
    /// A format we know but do not read (GIF, WebP, ...), or one we do not know.
    Unsupported(String),
    /// A PNG or JPEG that cannot be decoded, or is too large.
    Unreadable(String),
}

impl fmt::Display for ImageImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImageImportError::Unsupported(m) | ImageImportError::Unreadable(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for ImageImportError {}

pub struct PlaceOptions {
    /// The object's name, usually the file name.
    pub name: String,
    /// Where the middle of the picture goes.
    pub center: Point,
    /// The most room the picture may take (width, height); a bigger one is scaled down to fit,
    /// a smaller one keeps its size.
    pub max_size: Option<(f64, f64)>,
}

/// What kind of picture `bytes` holds, by its first bytes.
fn sniff(bytes: &[u8]) -> Result<&'static str, ImageImportError> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        Ok("png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Ok("jpeg")
    } else if bytes.starts_with(b"GIF8") {
        Err(ImageImportError::Unsupported(
            "GIF images are not supported; convert it to PNG or JPEG first".into(),
        ))
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Err(ImageImportError::Unsupported(
            "WebP images are not supported; convert it to PNG or JPEG first".into(),
        ))
    } else {
        Err(ImageImportError::Unsupported(
            "This is not a PNG or JPEG picture".into(),
        ))
    }
}

/// The EXIF orientation (1 to 8) of a JPEG, 1 when it has none.
pub fn jpeg_orientation(bytes: &[u8]) -> u8 {
    // Walk the marker segments up to the image data; the EXIF block is an APP1 segment that
    // starts with "Exif\0\0" and then a TIFF header.
    let mut i = 2;
    while i + 4 <= bytes.len() && bytes[i] == 0xff {
        let marker = bytes[i + 1];
        if marker == 0xff {
            i += 1;
            continue;
        }
        if marker == 0xda || marker == 0xd9 {
            break;
        }
        let len = usize::from(bytes[i + 2]) << 8 | usize::from(bytes[i + 3]);
        if len < 2 || i + 2 + len > bytes.len() {
            break;
        }
        let seg = &bytes[i + 4..i + 2 + len];
        if marker == 0xe1 && seg.starts_with(b"Exif\0\0") {
            return tiff_orientation(&seg[6..]).unwrap_or(1);
        }
        i += 2 + len;
    }
    1
}

fn tiff_orientation(t: &[u8]) -> Option<u8> {
    let little = match t.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16_at = |o: usize| -> Option<u16> {
        let b = t.get(o..o + 2)?;
        Some(if little {
            u16::from_le_bytes([b[0], b[1]])
        } else {
            u16::from_be_bytes([b[0], b[1]])
        })
    };
    let u32_at = |o: usize| -> Option<u32> {
        let b = t.get(o..o + 4)?;
        Some(if little {
            u32::from_le_bytes([b[0], b[1], b[2], b[3]])
        } else {
            u32::from_be_bytes([b[0], b[1], b[2], b[3]])
        })
    };
    if u16_at(2)? != 42 {
        return None;
    }
    let ifd = u32_at(4)? as usize;
    let n = usize::from(u16_at(ifd)?);
    for k in 0..n {
        let e = ifd + 2 + k * 12;
        if u16_at(e)? == 0x0112 {
            // A SHORT, stored in the first two bytes of the value field.
            let v = u16_at(e + 8)?;
            return u8::try_from(v).ok().filter(|v| (1..=8).contains(v));
        }
    }
    None
}

/// `rgba` (w x h) turned upright for EXIF orientation `o`; returns the pixels and the new size.
pub fn orient(rgba: &[u8], w: usize, h: usize, o: u8) -> (Vec<u8>, usize, usize) {
    if o <= 1 || o > 8 {
        return (rgba.to_vec(), w, h);
    }
    // Orientations 5 to 8 swap the axes.
    let (ow, oh) = if o >= 5 { (h, w) } else { (w, h) };
    let mut out = vec![0u8; ow * oh * 4];
    for y in 0..h {
        for x in 0..w {
            // Where this source pixel lands in the upright picture.
            let (dx, dy) = match o {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (h - 1 - y, x),
                7 => (h - 1 - y, w - 1 - x),
                _ => (y, w - 1 - x),
            };
            let s = (y * w + x) * 4;
            let d = (dy * ow + dx) * 4;
            out[d..d + 4].copy_from_slice(&rgba[s..s + 4]);
        }
    }
    (out, ow, oh)
}

fn decode_jpeg(bytes: &[u8]) -> Result<ImageData, ImageImportError> {
    let bad = |m: String| ImageImportError::Unreadable(m);
    let mut dec =
        zune_jpeg::JpegDecoder::new(zune_jpeg::zune_core::bytestream::ZCursor::new(bytes));
    let px = dec
        .decode()
        .map_err(|e| bad(format!("This JPEG cannot be read: {e:?}")))?;
    let info = dec
        .info()
        .ok_or_else(|| bad("This JPEG cannot be read".into()))?;
    let (w, h) = (usize::from(info.width), usize::from(info.height));
    let rgba: Vec<u8> = match px.len() {
        n if n == w * h * 3 => px
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        n if n == w * h => px.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        _ => {
            return Err(bad(
                "This JPEG uses a colour format that is not supported (CMYK?)".into(),
            ))
        }
    };
    let (rgba, w, h) = orient(&rgba, w, h, jpeg_orientation(bytes));
    ImageData::from_rgba(w as u32, h as u32, &rgba).map_err(bad)
}

/// Decode a PNG or JPEG file's bytes into an image object's data.
pub fn decode_image(bytes: &[u8]) -> Result<ImageData, ImageImportError> {
    match sniff(bytes)? {
        "png" => ImageData::from_png(bytes.to_vec())
            .map_err(|e| ImageImportError::Unreadable(format!("This PNG cannot be read: {e}"))),
        _ => decode_jpeg(bytes),
    }
}

/// Add the picture in `bytes` to `parent` as a new image object, as one undo step. Returns its
/// id and the area to redraw.
pub fn place_image(
    ed: &mut Editor,
    parent: ObjId,
    bytes: &[u8],
    opts: &PlaceOptions,
) -> Result<(ObjId, Option<Rect>), ImageImportError> {
    let image = decode_image(bytes)?;
    let (w0, h0) = (f64::from(image.width()), f64::from(image.height()));
    let k = opts
        .max_size
        .map_or(1.0, |(mw, mh)| (mw / w0).min(mh / h0).min(1.0));
    let k = if k.is_finite() && k > 0.0 { k } else { 1.0 };
    let (w, h) = (w0 * k, h0 * k);
    ed.seal();
    let id = ed.doc.alloc_id();
    let index = ed.doc.node(parent).map_or(0, |n| n.kind.children().len());
    let mut node = Node::new(id, Kind::Image { w, h, image })
        .with_transform(Affine::translate((
            opts.center.x - w / 2.0,
            opts.center.y - h / 2.0,
        )))
        .with_style(Style::default());
    if !opts.name.is_empty() {
        node.name = Some(opts.name.clone());
    }
    let dirty = ed
        .exec(Command::Add {
            parent: Some(parent),
            index,
            subtree: SubTree::single(node),
        })
        .map_err(|e| ImageImportError::Unreadable(e.to_string()))?;
    Ok((id, dirty))
}
