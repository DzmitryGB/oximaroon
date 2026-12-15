//! Placing PNG and JPEG pictures.

mod common;
use common::*;
use oxi_doc::kurbo::{Affine, Point};
use oxi_doc::{Editor, Kind, ObjId};
use oxi_interop::image_import::{jpeg_orientation, orient};
use oxi_interop::{decode_image, place_image, ImageImportError, PlaceOptions};

fn png_of(
    w: u32,
    h: u32,
    color: png::ColorType,
    depth: png::BitDepth,
    data: &[u8],
    extra: impl FnOnce(&mut png::Encoder<&mut Vec<u8>>),
) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(color);
    enc.set_depth(depth);
    extra(&mut enc);
    let mut wr = enc.write_header().unwrap();
    wr.write_image_data(data).unwrap();
    drop(wr);
    out
}

fn solid_png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
    let data: Vec<u8> = (0..w * h).flat_map(|_| rgba).collect();
    png_of(
        w,
        h,
        png::ColorType::Rgba,
        png::BitDepth::Eight,
        &data,
        |_| {},
    )
}

fn place(
    ed: &mut Editor,
    bytes: &[u8],
    center: Point,
    max: Option<(f64, f64)>,
) -> Result<ObjId, ImageImportError> {
    let layer = ed.doc.roots()[0];
    place_image(
        ed,
        layer,
        bytes,
        &PlaceOptions {
            name: "pic.png".into(),
            center,
            max_size: max,
        },
    )
    .map(|(id, _)| id)
}

fn size_of(ed: &Editor, id: ObjId) -> (f64, f64) {
    match &ed.doc.node(id).unwrap().kind {
        Kind::Image { w, h, .. } => (*w, *h),
        k => panic!("{k:?}"),
    }
}

#[test]
fn a_png_is_placed_at_its_own_size_around_the_point() {
    let mut ed = Editor::new();
    let id = place(
        &mut ed,
        &solid_png(40, 20, [200, 30, 30, 255]),
        Point::new(300.0, 200.0),
        None,
    )
    .unwrap();
    assert_eq!(size_of(&ed, id), (40.0, 20.0));
    let n = ed.doc.node(id).unwrap();
    assert_eq!(n.name.as_deref(), Some("pic.png"));
    assert_eq!(n.transform, Affine::translate((280.0, 190.0)));
    let b = ed.doc.bounds_of(id).unwrap();
    assert!(
        (b.center().x - 300.0).abs() < 1e-9 && (b.center().y - 200.0).abs() < 1e-9,
        "{b:?}"
    );
    ed.doc.check_invariants().unwrap();
}

#[test]
fn a_big_picture_shrinks_to_the_room_and_a_small_one_does_not_grow() {
    let mut ed = Editor::new();
    let big = place(
        &mut ed,
        &solid_png(400, 200, [1, 2, 3, 255]),
        Point::new(0.0, 0.0),
        Some((100.0, 100.0)),
    )
    .unwrap();
    let (w, h) = size_of(&ed, big);
    assert!(
        (w - 100.0).abs() < 1e-9 && (h - 50.0).abs() < 1e-9,
        "{w} x {h}"
    );
    let tall = place(
        &mut ed,
        &solid_png(10, 500, [1, 2, 3, 255]),
        Point::new(0.0, 0.0),
        Some((100.0, 100.0)),
    )
    .unwrap();
    let (w, h) = size_of(&ed, tall);
    assert!(
        (w - 2.0).abs() < 1e-9 && (h - 100.0).abs() < 1e-9,
        "{w} x {h}"
    );
    let small = place(
        &mut ed,
        &solid_png(30, 30, [1, 2, 3, 255]),
        Point::new(0.0, 0.0),
        Some((100.0, 100.0)),
    )
    .unwrap();
    assert_eq!(size_of(&ed, small), (30.0, 30.0));
}

#[test]
fn placing_is_one_undo_step() {
    let mut ed = Editor::new();
    let before = ed.doc.roots().len();
    let id = place(
        &mut ed,
        &solid_png(8, 8, [9, 9, 9, 255]),
        Point::new(10.0, 10.0),
        None,
    )
    .unwrap();
    assert!(ed.doc.node(id).is_some());
    ed.undo().unwrap();
    assert!(ed.doc.node(id).is_none());
    assert_eq!(ed.doc.roots().len(), before);
    ed.redo().unwrap();
    assert!(ed.doc.node(id).is_some());
}

#[test]
fn what_is_not_a_png_or_jpeg_is_refused_with_a_reason() {
    for (bytes, word) in [
        (b"GIF89a\x01\x00\x01\x00".to_vec(), "GIF"),
        (b"RIFF\x24\x00\x00\x00WEBPVP8 ".to_vec(), "WebP"),
        (b"just some text".to_vec(), "not a PNG or JPEG"),
        (Vec::new(), "not a PNG or JPEG"),
    ] {
        let e = decode_image(&bytes).expect_err("refused");
        assert!(matches!(e, ImageImportError::Unsupported(_)), "{e}");
        assert!(e.to_string().contains(word), "{e}");
    }
    // A PNG header with nothing behind it, and a JPEG start with nothing behind it.
    assert!(matches!(
        decode_image(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0]),
        Err(ImageImportError::Unreadable(_))
    ));
    assert!(matches!(
        decode_image(&[0xff, 0xd8, 0xff, 0xe0, 0, 2]),
        Err(ImageImportError::Unreadable(_))
    ));
    let mut ed = Editor::new();
    assert!(place(&mut ed, b"nope", Point::ZERO, None).is_err());
    assert_eq!(ed.doc.roots().len(), 1, "nothing was added");
}

#[test]
fn every_kind_of_png_is_drawn_with_the_right_colour() {
    // (name, png, expected RGB at the middle)
    let rgb16: Vec<u8> = (0..4)
        .flat_map(|_| [0xff, 0xff, 0x00, 0x00, 0x80, 0x00])
        .collect();
    let cases: Vec<(&str, Vec<u8>, [u8; 3])> = vec![
        ("RGBA", solid_png(2, 2, [250, 10, 10, 255]), [250, 10, 10]),
        (
            "grey with alpha",
            png_of(
                2,
                2,
                png::ColorType::GrayscaleAlpha,
                png::BitDepth::Eight,
                &[100, 255, 100, 255, 100, 255, 100, 255],
                |_| {},
            ),
            [100, 100, 100],
        ),
        (
            "palette",
            png_of(
                2,
                2,
                png::ColorType::Indexed,
                png::BitDepth::Eight,
                &[1, 1, 1, 1],
                |e| {
                    e.set_palette(vec![0, 0, 0, 10, 200, 30]);
                },
            ),
            [10, 200, 30],
        ),
        (
            "16-bit RGB",
            png_of(
                2,
                2,
                png::ColorType::Rgb,
                png::BitDepth::Sixteen,
                &rgb16,
                |_| {},
            ),
            [255, 0, 128],
        ),
        (
            "grey, 1 bit",
            png_of(
                8,
                2,
                png::ColorType::Grayscale,
                png::BitDepth::One,
                &[0xff, 0xff],
                |_| {},
            ),
            [255, 255, 255],
        ),
    ];
    for (name, bytes, want) in cases {
        let mut ed = Editor::new();
        place(&mut ed, &bytes, Point::new(20.0, 20.0), None)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let px = render_doc(&ed, 40, 40, 1.0);
        let i = (20 * 40 + 20) * 4;
        let got = [px[i], px[i + 1], px[i + 2]];
        for c in 0..3 {
            assert!(got[c].abs_diff(want[c]) <= 3, "{name}: {got:?} vs {want:?}");
        }
    }
}

#[test]
fn a_see_through_png_lets_the_page_show() {
    let mut ed = Editor::new();
    place(
        &mut ed,
        &solid_png(10, 10, [255, 0, 0, 0]),
        Point::new(20.0, 20.0),
        None,
    )
    .unwrap();
    let px = render_doc(&ed, 40, 40, 1.0);
    let i = (20 * 40 + 20) * 4;
    assert_eq!(
        &px[i..i + 3],
        &[255, 255, 255],
        "fully transparent over white"
    );
}

// ---- JPEG ----

/// A 16 x 8 grey JPEG built by hand: the left block 200, the right one 60. Both blocks are flat, so
/// each holds only a DC value; the Huffman tables have just the symbols used.
fn tiny_jpeg(exif_orientation: Option<(u8, bool)>) -> Vec<u8> {
    let mut j = vec![0xff, 0xd8];
    if let Some((o, little)) = exif_orientation {
        j.extend(exif_segment(o, little));
    }
    j.extend([0xff, 0xdb, 0x00, 0x43, 0x00]);
    j.extend([8u8; 64]);
    j.extend([
        0xff, 0xc0, 0x00, 0x0b, 0x08, 0x00, 0x08, 0x00, 0x10, 0x01, 0x01, 0x11, 0x00,
    ]);
    // DC table: two codes of length 2, for categories 7 and 8.
    j.extend([0xff, 0xc4, 0x00, 0x15, 0x00]);
    j.extend([0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    j.extend([7, 8]);
    // AC table: one code of length 1, end of block.
    j.extend([0xff, 0xc4, 0x00, 0x14, 0x10]);
    j.extend([1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    j.extend([0]);
    j.extend([0xff, 0xda, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3f, 0x00]);
    j.extend([0x24, 0x17, 0x37]);
    j.extend([0xff, 0xd9]);
    j
}

fn exif_segment(o: u8, little: bool) -> Vec<u8> {
    let w16 = |v: u16| {
        if little {
            v.to_le_bytes()
        } else {
            v.to_be_bytes()
        }
    };
    let w32 = |v: u32| {
        if little {
            v.to_le_bytes()
        } else {
            v.to_be_bytes()
        }
    };
    let mut t = Vec::new();
    t.extend(if little { *b"II" } else { *b"MM" });
    t.extend(w16(42));
    t.extend(w32(8));
    t.extend(w16(1));
    t.extend(w16(0x0112));
    t.extend(w16(3));
    t.extend(w32(1));
    t.extend(w16(u16::from(o)));
    t.extend([0, 0]);
    t.extend(w32(0));
    let mut seg = vec![0xff, 0xe1];
    let len = (2 + 6 + t.len()) as u16;
    seg.extend(len.to_be_bytes());
    seg.extend(b"Exif\0\0");
    seg.extend(t);
    seg
}

fn grey(px: &[u8], w: usize, x: usize, y: usize) -> u8 {
    px[(y * w + x) * 4]
}

#[test]
fn the_hand_made_jpeg_decodes_to_its_two_blocks() {
    let img = decode_image(&tiny_jpeg(None)).unwrap();
    assert_eq!((img.width(), img.height()), (16, 8));
    let mut ed = Editor::new();
    place(&mut ed, &tiny_jpeg(None), Point::new(8.0, 4.0), None).unwrap();
    let px = render_doc(&ed, 16, 8, 1.0);
    assert!(
        grey(&px, 16, 3, 4).abs_diff(200) <= 4,
        "{}",
        grey(&px, 16, 3, 4)
    );
    assert!(
        grey(&px, 16, 12, 4).abs_diff(60) <= 4,
        "{}",
        grey(&px, 16, 12, 4)
    );
}

#[test]
fn exif_orientation_is_read_in_both_byte_orders() {
    for little in [true, false] {
        for o in 1..=8u8 {
            assert_eq!(
                jpeg_orientation(&tiny_jpeg(Some((o, little)))),
                o,
                "orientation {o}, little {little}"
            );
        }
    }
    assert_eq!(jpeg_orientation(&tiny_jpeg(None)), 1);
    assert_eq!(
        jpeg_orientation(&[0xff, 0xd8, 0xff, 0xe1, 0x00]),
        1,
        "cut short"
    );
    assert_eq!(jpeg_orientation(b"not a jpeg"), 1);
    // A value outside 1..=8 counts as none.
    assert_eq!(jpeg_orientation(&tiny_jpeg(Some((9, true)))), 1);
    assert_eq!(jpeg_orientation(&tiny_jpeg(Some((0, true)))), 1);
}

#[test]
fn an_oriented_jpeg_is_turned_upright() {
    // Source 16 x 8: left half 200, right half 60. Where its first pixel and the end of its first row
    // land is what the EXIF table says each orientation means.
    let (w, h) = (16usize, 8usize);
    for (o, tl, row_end, size) in [
        (1u8, (0, 0), (w - 1, 0), (w, h)),
        (2, (w - 1, 0), (0, 0), (w, h)),
        (3, (w - 1, h - 1), (0, h - 1), (w, h)),
        (4, (0, h - 1), (w - 1, h - 1), (w, h)),
        (5, (0, 0), (0, w - 1), (h, w)),
        (6, (h - 1, 0), (h - 1, w - 1), (h, w)),
        (7, (h - 1, w - 1), (h - 1, 0), (h, w)),
        (8, (0, w - 1), (0, 0), (h, w)),
    ] {
        let img = decode_image(&tiny_jpeg(Some((o, true)))).unwrap();
        assert_eq!(
            (img.width() as usize, img.height() as usize),
            size,
            "orientation {o}"
        );
        let mut ed = Editor::new();
        place(
            &mut ed,
            &tiny_jpeg(Some((o, true))),
            Point::new(size.0 as f64 / 2.0, size.1 as f64 / 2.0),
            None,
        )
        .unwrap();
        let px = render_doc(&ed, size.0 as u32, size.1 as u32, 1.0);
        // The first pixel of the source is on the left (light), the end of its first row on the right (dark).
        let first = grey(&px, size.0, tl.0, tl.1);
        let last = grey(&px, size.0, row_end.0, row_end.1);
        assert!(
            first.abs_diff(200) <= 6,
            "orientation {o}: first pixel at {tl:?} is {first}"
        );
        assert!(
            last.abs_diff(60) <= 6,
            "orientation {o}: row end at {row_end:?} is {last}"
        );
    }
}

#[test]
fn orient_keeps_every_pixel_exactly_once() {
    let (w, h) = (3usize, 2usize);
    let src: Vec<u8> = (0..w * h).flat_map(|i| [i as u8, 0, 0, 255]).collect();
    for o in 1..=8u8 {
        let (out, ow, oh) = orient(&src, w, h, o);
        assert_eq!(ow * oh, w * h);
        assert_eq!(out.len(), src.len());
        let mut seen: Vec<u8> = out.chunks(4).map(|p| p[0]).collect();
        seen.sort_unstable();
        assert_eq!(seen, (0..6u8).collect::<Vec<_>>(), "orientation {o}");
    }
    // Four quarter turns bring it back.
    let (a, aw, ah) = orient(&src, w, h, 6);
    let (b, bw, bh) = orient(&a, aw, ah, 6);
    let (c, cw, ch) = orient(&b, bw, bh, 6);
    let (d, dw, dh) = orient(&c, cw, ch, 6);
    assert_eq!((dw, dh), (w, h));
    assert_eq!(d, src);
}
