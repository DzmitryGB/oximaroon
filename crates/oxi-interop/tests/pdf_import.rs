//! PDF import checks. poppler's `pdftoppm` is the independent reader: the same page is
//! rendered by poppler and from the imported document, and the pixels compared. If poppler
//! is not installed the tests that need it say so and pass.

mod common;

use std::path::PathBuf;
use std::process::Command;

use common::*;
use oxi_doc::kurbo::Affine;
use oxi_doc::{Editor, Kind};
use oxi_interop::{import_pdf, pdf_info, PdfImportError, PdfImportOptions};

fn have(tool: &str) -> bool {
    Command::new(tool).arg("-v").output().is_ok()
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("oxi-pdfimp-test-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

/// poppler's render of page `page` (1-based) at 96 dpi: (w, h, RGBA).
fn poppler(pdf: &[u8], page: usize, tag: &str) -> Option<(u32, u32, Vec<u8>)> {
    if !have("pdftoppm") {
        println!("pdftoppm is not installed; skipping");
        return None;
    }
    let file = scratch(&format!("{tag}.pdf"));
    std::fs::write(&file, pdf).unwrap();
    let root = scratch(tag);
    let st = Command::new("pdftoppm")
        .args(["-png", "-singlefile", "-cropbox", "-r", "96", "-f"])
        .arg(page.to_string())
        .arg("-l")
        .arg(page.to_string())
        .arg(&file)
        .arg(&root)
        .status()
        .unwrap();
    assert!(st.success(), "pdftoppm rejected the file");
    let png = std::fs::read(root.with_extension("png")).unwrap();
    let mut r = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .unwrap();
    let mut buf = vec![0; r.output_buffer_size().unwrap()];
    let info = r.next_frame(&mut buf).unwrap();
    let (w, h) = (info.width, info.height);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    match info.color_type {
        png::ColorType::Rgb => buf[..(w * h * 3) as usize]
            .as_chunks::<3>()
            .0
            .iter()
            .for_each(|c| rgba.extend_from_slice(&[c[0], c[1], c[2], 255])),
        png::ColorType::Rgba => rgba.extend_from_slice(&buf[..(w * h * 4) as usize]),
        png::ColorType::Grayscale => buf[..(w * h) as usize]
            .iter()
            .for_each(|g| rgba.extend_from_slice(&[*g, *g, *g, 255])),
        t => panic!("unexpected PNG colour type {t:?}"),
    }
    Some((w, h, rgba))
}

struct Page {
    ed: Editor,
    report: oxi_interop::ImportReport,
}

fn import_page(pdf: &[u8], page: usize) -> Result<Page, PdfImportError> {
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let opts = PdfImportOptions {
        pages: vec![page],
        ..Default::default()
    };
    let imp = import_pdf(&mut ed, layer, pdf, &opts)?;
    Ok(Page {
        ed,
        report: imp.report,
    })
}

/// Write an RGBA image under `target/` for looking at.
fn save_png(name: &str, w: u32, h: u32, rgba: &[u8]) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/pdfimp");
    std::fs::create_dir_all(&dir).unwrap();
    let f = std::fs::File::create(dir.join(name)).unwrap();
    let mut enc = png::Encoder::new(f, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(rgba).unwrap();
}

/// The box around everything that is not white: (x0, y0, x1, y1).
fn ink_box(rgba: &[u8], w: u32, h: u32) -> Option<(u32, u32, u32, u32)> {
    let mut b: Option<(u32, u32, u32, u32)> = None;
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            if rgba[i..i + 3] != [255, 255, 255] {
                let (x0, y0, x1, y1) = b.unwrap_or((x, y, x, y));
                b = Some((x0.min(x), y0.min(y), x1.max(x), y1.max(y)));
            }
        }
    }
    b
}

/// Import page `page` (0-based) and compare it with poppler's render.
fn compare_page(pdf: &[u8], page: usize, tag: &str) -> Option<(Diff, Page)> {
    let (w, h, theirs) = poppler(pdf, page + 1, tag)?;
    let p = import_page(pdf, page).expect("import");
    let ours = render_doc(&p.ed, w, h, 1.0);
    if std::env::var_os("OXIMAROON_PDF_DUMP").is_some() {
        save_png(&format!("{tag}-ours.png"), w, h, &ours);
        save_png(&format!("{tag}-theirs.png"), w, h, &theirs);
    }
    Some((diff(&ours, &theirs, 48), p))
}

// ---- hand-built PDFs ---------------------------------------------------------------------

/// A PDF from raw object bodies: object `n` is `objs[n - 1]`. Object 1 must be the catalog.
fn build(objs: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objs.len() + 1
        )
        .as_bytes(),
    );
    out
}

fn stream(dict: &str, data: &[u8]) -> Vec<u8> {
    let mut v = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
    v.extend_from_slice(data);
    v.extend_from_slice(b"\nendstream");
    v
}

/// What a page needs beyond its content: extra objects (numbered from 6) and page entries.
struct Spec<'a> {
    /// MediaBox, as PDF array text.
    media: &'a str,
    /// Extra page dictionary entries (`/Rotate 90`, `/CropBox [...]`).
    page_extra: &'a str,
    /// Contents of the page's /Resources dictionary.
    resources: &'a str,
    content: &'a str,
    /// Extra objects, numbered 6, 7, ...
    extra: Vec<Vec<u8>>,
}

impl<'a> Default for Spec<'a> {
    fn default() -> Self {
        Spec {
            media: "[0 0 150 150]",
            page_extra: "",
            resources: "",
            content: "",
            extra: vec![],
        }
    }
}

fn one_page(spec: &Spec) -> Vec<u8> {
    let mut objs = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox {} {} /Resources << {} >> /Contents 4 0 R >>",
            spec.media, spec.page_extra, spec.resources
        )
        .into_bytes(),
        stream("", spec.content.as_bytes()),
        b"null".to_vec(),
    ];
    objs.extend(spec.extra.iter().cloned());
    build(&objs)
}

/// Import page 1 of `pdf` and compare it with poppler. `max_pct` is the share of drawn pixels
/// allowed to differ. Returns the page for further checks (None if poppler is missing).
fn check(pdf: &[u8], tag: &str, max_pct: usize) -> Option<Page> {
    let (d, p) = compare_page(pdf, 0, tag)?;
    println!(
        "{tag}: {} of {} drawn pixels differ (worst {})",
        d.differ, d.ink, d.worst
    );
    assert!(d.ink > 500, "{tag}: almost nothing drawn ({})", d.ink);
    assert!(
        d.differ * 100 <= d.ink * max_pct,
        "{tag}: {} of {} drawn pixels differ",
        d.differ,
        d.ink
    );
    p.ed.doc.check_invariants().unwrap();
    Some(p)
}

#[test]
fn fills_even_odd_strokes_dashes_and_caps() {
    let pdf = one_page(&Spec {
        content: "0.8 0.2 0.2 rg 10 10 m 70 10 l 70 70 l 10 70 l h 25 25 m 55 25 l 55 55 l 25 55 l h f*
                  0.2 0.3 0.9 rg 80 80 m 140 80 l 140 140 l 80 140 l h 95 95 m 125 95 l 125 125 l 95 125 l h f
                  4 w 1 J 1 j [10 6] 2 d 0 0.5 0 RG 10 140 m 40 85 l 70 140 l S
                  [] 0 d 10 w 2 J 0 j 0.5 0.4 0 RG 85 20 m 140 20 l S
                  3 w 0 J 2 j 4 M 0.2 0.2 0.2 RG 85 40 m 100 70 l 115 40 l S",
        ..Spec::default()
    });
    let Some(p) = check(&pdf, "paths", 3) else {
        return;
    };
    assert!(p.report.notes.is_empty(), "{:?}", p.report.notes);
}

#[test]
fn clipping_is_kept_as_group_clips() {
    let pdf = one_page(&Spec {
        content: "q 20 20 100 100 re W n 1 0 0 rg 0 0 150 150 re f Q
                  q 90 90 m 140 90 l 115 140 l h W n 0 0.6 0 rg 0 0 150 150 re f Q",
        ..Spec::default()
    });
    let Some(p) = check(&pdf, "clips", 2) else {
        return;
    };
    let scene = oxi_doc::build_scene(&p.ed.doc);
    assert!(
        scene.objects.iter().all(|o| o.clips.is_some()),
        "every shape sits in a clip"
    );
    assert_eq!(scene.objects.len(), 2);
}

/// An imported page is a clipped group of clipped groups. Ungroup (one level) and Ungroup All
/// Levels both take it apart so each shape can be edited, without moving anything, and undo
/// brings the page and its clips back.
#[test]
fn an_imported_page_can_be_taken_apart_and_put_back() {
    let pdf = one_page(&Spec {
        content: "q 20 20 100 100 re W n 1 0 0 rg 0 0 150 150 re f Q
                  q 90 90 m 140 90 l 115 140 l h W n 0 0.6 0 rg 0 0 150 150 re f Q",
        ..Spec::default()
    });
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let imp = import_pdf(
        &mut ed,
        layer,
        &pdf,
        &PdfImportOptions {
            pages: vec![0],
            ..Default::default()
        },
    )
    .unwrap();
    let page = imp.pages[0];
    assert!(
        ed.doc.node(page).unwrap().clip.is_some(),
        "the page group is clipped"
    );
    ed.seal();
    let all = |ed: &Editor| {
        let mut shapes: Vec<_> = ed
            .doc
            .subtree_ids(ed.doc.roots()[0])
            .into_iter()
            .filter(|id| {
                !matches!(
                    ed.doc.node(*id).unwrap().kind,
                    oxi_doc::Kind::Group { .. } | oxi_doc::Kind::Layer { .. }
                )
            })
            .collect();
        shapes.sort();
        shapes
    };
    let shapes = all(&ed);
    assert_eq!(shapes.len(), 2);
    // Where each shape is on the page, and what shows of it (clips cut the visible part).
    let place = |ed: &Editor| -> Vec<[f64; 6]> {
        all(ed)
            .iter()
            .map(|id| ed.doc.world_transform(*id).unwrap().as_coeffs())
            .collect()
    };
    let shown = |ed: &Editor| -> Vec<_> {
        all(ed)
            .iter()
            .map(|id| ed.doc.subtree_bounds(*id).unwrap())
            .collect()
    };
    let was = place(&ed);
    let was_shown = shown(&ed);
    let groups_before = ed.doc.subtree_ids(layer).len();

    // One level: the page's members (clip groups) are freed, the page group and its clip are gone.
    let (sel, _) = ed.ungroup(&[page]).unwrap();
    assert!(ed.doc.node(page).is_none());
    assert!(!sel.is_empty());
    ed.undo().unwrap();
    assert!(
        ed.doc.node(page).unwrap().clip.is_some(),
        "undo brings the page group and its clip back"
    );
    assert_eq!(ed.doc.subtree_ids(layer).len(), groups_before);

    // All levels: only the two shapes are left, directly on the layer, where they were.
    let (sel, _) = ed.ungroup_all(&[page]).unwrap();
    assert_eq!(sel.len(), 2);
    assert_eq!(ed.doc.node(layer).unwrap().kind.children(), &sel[..]);
    assert_eq!(all(&ed), shapes);
    assert_eq!(place(&ed), was, "nothing moved");
    for (now, before) in shown(&ed).iter().zip(&was_shown) {
        assert!(
            now.contains_rect(*before),
            "with the clips released a shape shows in full: {now:?} vs {before:?}"
        );
    }
    ed.doc.check_invariants().unwrap();
    ed.undo().unwrap();
    assert_eq!(ed.doc.subtree_ids(layer).len(), groups_before);
    assert_eq!(place(&ed), was);
    assert_eq!(shown(&ed), was_shown, "undo brings the clips back");
    ed.doc.check_invariants().unwrap();
}

#[test]
fn axial_and_radial_shadings_become_gradients() {
    let axial = "<< /PatternType 2 /Shading << /ShadingType 2 /ColorSpace /DeviceRGB \
                 /Coords [10 10 140 10] /Function << /FunctionType 2 /Domain [0 1] \
                 /C0 [1 0 0] /C1 [0 0 1] /N 1 >> /Extend [true true] >> >>";
    let radial = "<< /PatternType 2 /Shading << /ShadingType 3 /ColorSpace /DeviceRGB \
                  /Coords [105 105 0 105 105 40] /Function << /FunctionType 2 /Domain [0 1] \
                  /C0 [1 1 0] /C1 [0 0.5 0] /N 1 >> /Extend [true true] >> >>";
    let pdf = one_page(&Spec {
        resources: "/Pattern << /P1 6 0 R /P2 7 0 R >>",
        content: "/Pattern cs /P1 scn 10 10 130 60 re f
                  /P2 scn 65 75 80 70 re f",
        extra: vec![axial.as_bytes().to_vec(), radial.as_bytes().to_vec()],
        ..Spec::default()
    });
    let Some(p) = check(&pdf, "shadings", 4) else {
        return;
    };
    assert!(p.report.notes.is_empty(), "{:?}", p.report.notes);
}

#[test]
fn images_and_image_masks_keep_their_orientation_and_colours() {
    let rgb = stream(
        "/Type /XObject /Subtype /Image /Width 2 /Height 2 /ColorSpace /DeviceRGB \
         /BitsPerComponent 8 /Filter /ASCIIHexDecode",
        b"FF0000 00FF00 0000FF FFFF00>",
    );
    // Row 0 is "10", row 1 is "01": a 1 means "not painted" with the default Decode.
    let mask = stream(
        "/Type /XObject /Subtype /Image /Width 2 /Height 2 /ImageMask true \
         /BitsPerComponent 1 /Filter /ASCIIHexDecode",
        b"8040>",
    );
    let pdf = one_page(&Spec {
        resources: "/XObject << /Im1 6 0 R /Mask1 7 0 R >>",
        content: "q 70 0 0 70 5 75 cm /Im1 Do Q
                  0 0.6 0 rg q 70 0 0 70 75 5 cm /Mask1 Do Q",
        extra: vec![rgb, mask],
        ..Spec::default()
    });
    // poppler shows a 2x2 picture as hard pixels where we interpolate, so compare the colour
    // at the centre of each pixel (the same in both) instead of every pixel.
    let Some((w, _, theirs)) = poppler(&pdf, 1, "images") else {
        return;
    };
    let p = import_page(&pdf, 0).unwrap();
    let ours = render_doc(&p.ed, 200, 200, 1.0);
    let at = |img: &[u8], x: f64, y: f64| {
        let i = ((y as u32 * w + x as u32) * 4) as usize;
        [img[i], img[i + 1], img[i + 2]]
    };
    let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(x, y)| x.abs_diff(y) < 40);
    // Picture: 93.3 px square at (6.7, 6.7); mask: 93.3 px square at (100, 100).
    let (c0, c1) = (0.25 * 93.33, 0.75 * 93.33);
    let cells = [
        (6.67 + c0, 6.67 + c0, [255, 0, 0]),
        (6.67 + c1, 6.67 + c0, [0, 255, 0]),
        (6.67 + c0, 6.67 + c1, [0, 0, 255]),
        (6.67 + c1, 6.67 + c1, [255, 255, 0]),
        (100.0 + c0, 100.0 + c0, [255, 255, 255]),
        (100.0 + c1, 100.0 + c0, [0, 153, 0]),
        (100.0 + c0, 100.0 + c1, [0, 153, 0]),
        (100.0 + c1, 100.0 + c1, [255, 255, 255]),
    ];
    for (x, y, want) in cells {
        assert!(
            near(at(&theirs, x, y), want),
            "poppler at ({x:.0}, {y:.0}): {:?}",
            at(&theirs, x, y)
        );
        assert!(
            near(at(&ours, x, y), want),
            "ours at ({x:.0}, {y:.0}): {:?}, want {want:?}",
            at(&ours, x, y)
        );
    }
    let imgs = oxi_doc::build_scene(&p.ed.doc)
        .objects
        .iter()
        .filter(|o| o.image.is_some())
        .count();
    assert_eq!(imgs, 2);
}

#[test]
fn fill_alpha_and_group_opacity() {
    let form = stream(
        "/Type /XObject /Subtype /Form /BBox [0 0 150 150] /Group << /S /Transparency >>",
        b"1 0 0 rg 10 10 70 70 re f 0 0 1 rg 50 50 70 70 re f",
    );
    let pdf = one_page(&Spec {
        resources: "/ExtGState << /Half << /ca 0.5 /CA 0.5 >> >> /XObject << /Fm1 6 0 R >>",
        content: "/Half gs 0 0.6 0 rg 80 10 60 60 re f /Fm1 Do",
        extra: vec![form],
        ..Spec::default()
    });
    // Outside the overlap of the two squares the result is exact; the overlap differs
    // (each square is faded on its own), which is reported.
    let Some(p) = check(&pdf, "alpha", 8) else {
        return;
    };
    assert!(
        p.report.notes.iter().any(|n| n.contains("opacity")),
        "{:?}",
        p.report.notes
    );
}

#[test]
fn what_cannot_be_imported_is_reported_not_dropped_silently() {
    let smask_form = stream(
        "/Type /XObject /Subtype /Form /BBox [0 0 150 150] /Group << /S /Transparency /CS /DeviceGray >>",
        b"0.5 g 0 0 75 150 re f 0.2 g 75 0 75 150 re f",
    );
    let pdf = one_page(&Spec {
        resources: "/ExtGState << /Mul << /BM /Multiply >> \
                    /Mask << /SMask << /Type /Mask /S /Luminosity /G 6 0 R >> >> >>",
        content: "0.9 0.5 0.1 rg 10 10 60 60 re f
                  /Mul gs 0.2 0.5 0.9 rg 40 40 60 60 re f
                  /Mask gs 0.3 0.3 0.3 rg 90 90 50 50 re f",
        extra: vec![smask_form],
        ..Spec::default()
    });
    let p = import_page(&pdf, 0).unwrap();
    let notes = p.report.notes.join(" | ");
    for want in ["blend mode", "soft mask"] {
        assert!(notes.contains(want), "no note about {want:?}: {notes}");
    }
    // The drawing is still there.
    assert!(p.report.shapes >= 3, "{notes}");
}

#[test]
fn rotated_and_cropped_pages_land_on_the_page() {
    let pdf = one_page(&Spec {
        media: "[0 0 300 300]",
        page_extra: "/CropBox [60 40 210 190] /Rotate 90",
        content: "1 0 0 rg 70 50 40 40 re f 0 0 1 rg 150 130 50 50 re f 0 0.7 0 rg 0 0 300 20 re f",
        ..Spec::default()
    });
    // Edges of the rotated squares fall between pixels; poppler snaps, we anti-alias.
    let Some(p) = check(&pdf, "rotate", 7) else {
        return;
    };
    // The out-of-page strip along the bottom is cut away by the page clip.
    let scene = oxi_doc::build_scene(&p.ed.doc);
    assert!(
        scene.objects.iter().all(|o| o.bounds.y0 >= -0.5),
        "nothing sticks out above"
    );
}

#[test]
fn flat_and_gradient_soft_masks_are_folded_into_the_paint() {
    // A luminosity mask that is one flat grey fades the shape; one that is a white-to-black
    // gradient makes the shape fade out along it. Both are exact, and neither is reported.
    let flat = stream(
        "/Type /XObject /Subtype /Form /BBox [0 0 150 150] /Group << /S /Transparency /CS /DeviceGray >>",
        b"0.5 g 0 0 150 150 re f",
    );
    let grad = stream(
        "/Type /XObject /Subtype /Form /BBox [0 0 150 150] \
         /Group << /S /Transparency /CS /DeviceGray >> \
         /Resources << /Pattern << /P1 8 0 R >> >>",
        b"/Pattern cs /P1 scn 0 0 150 150 re f",
    );
    let shading = "<< /PatternType 2 /Shading << /ShadingType 2 /ColorSpace /DeviceGray \
                   /Coords [10 0 140 0] /Function << /FunctionType 2 /Domain [0 1] \
                   /C0 [1] /C1 [0] /N 1 >> /Extend [true true] >> >>";
    let pdf = one_page(&Spec {
        resources: "/ExtGState << /Flat << /SMask << /Type /Mask /S /Luminosity /G 6 0 R >> >> \
                    /Grad << /SMask << /Type /Mask /S /Luminosity /G 7 0 R >> >> >>",
        content: "q /Flat gs 0.8 0.1 0.1 rg 10 80 130 60 re f Q
                  q /Grad gs 0.1 0.2 0.8 rg 10 10 130 60 re f Q",
        extra: vec![flat, grad, shading.as_bytes().to_vec()],
        ..Spec::default()
    });
    let Some(p) = check(&pdf, "softmask", 3) else {
        return;
    };
    assert!(p.report.notes.is_empty(), "{:?}", p.report.notes);
}

#[test]
fn gradient_transparency_survives_a_round_trip_through_pdf() {
    // Gradient stops with partial opacity become a colour shading plus a soft mask in the PDF.
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="160" height="120">
      <defs>
        <linearGradient id="a" x1="0" x2="1"><stop offset="0" stop-color="#d00" stop-opacity="1"/><stop offset="1" stop-color="#d00" stop-opacity="0.1"/></linearGradient>
        <radialGradient id="b"><stop offset="0" stop-color="#06c" stop-opacity="0.9"/><stop offset="1" stop-color="#0c6" stop-opacity="0.2"/></radialGradient>
      </defs>
      <rect width="160" height="120" fill="#fff"/>
      <rect x="10" y="10" width="140" height="45" fill="url(#a)"/>
      <circle cx="80" cy="85" r="30" fill="url(#b)"/>
    </svg>"##;
    let imp = import(svg).unwrap();
    let pdf = oxi_interop::export_pdf(&imp.ed.doc, &oxi_interop::PdfOptions::default()).unwrap();
    let Some(p) = check(&pdf, "gradalpha", 4) else {
        return;
    };
    assert!(p.report.notes.is_empty(), "{:?}", p.report.notes);
}

// ---- pages, errors, undo -------------------------------------------------------------------

fn multi_page() -> Vec<u8> {
    let sizes = [(150, 100), (100, 150), (150, 150)];
    let contents = [
        "1 0 0 rg 10 10 130 80 re f",
        "0 0.6 0 rg 10 10 80 130 re f",
        "0 0 1 rg 10 10 130 130 re f",
    ];
    let mut objs = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R 5 0 R 7 0 R] /Count 3 >>".to_vec(),
    ];
    for (i, (w, h)) in sizes.iter().enumerate() {
        let content = 4 + 2 * i;
        objs.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Contents {content} 0 R >>"
            )
            .into_bytes(),
        );
        objs.push(stream("", contents[i].as_bytes()));
    }
    build(&objs)
}

#[test]
fn pdf_pages_become_document_pages_one_below_another() {
    let pdf = multi_page();
    let info = pdf_info(&pdf).unwrap();
    assert_eq!(info.pages.len(), 3);
    assert!((info.pages[0].0 - 200.0).abs() < 1e-9 && (info.pages[0].1 - 133.3333).abs() < 1e-3);

    // Into an empty document: it takes the PDF's size (the largest of the pages) and exactly
    // the chosen pages, in the order chosen.
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let opts = PdfImportOptions {
        pages: vec![2, 0],
        ..Default::default()
    };
    let imp = import_pdf(&mut ed, layer, &pdf, &opts).unwrap();
    let page = ed.doc.page();
    assert_eq!(page.count, 2);
    assert!(
        (page.width - 200.0).abs() < 1e-6 && (page.height - 200.0).abs() < 1e-6,
        "{page:?}"
    );
    assert_eq!((imp.first_page, imp.pages.len()), (0, 2));
    // Each group sits at the top-left corner of its own page.
    for (k, id) in imp.pages.iter().enumerate() {
        let at = ed.doc.node(*id).unwrap().transform.translation();
        let want = page.rect_of(k);
        assert!(
            (at.x - want.x0).abs() < 1e-9 && (at.y - want.y0).abs() < 1e-9,
            "page {k}: {at:?} vs {want:?}"
        );
    }
    assert!((page.rect_of(1).y0 - (200.0 + 48.0)).abs() < 1e-9);
    assert_eq!(
        ed.doc.page_items().iter().map(Vec::len).collect::<Vec<_>>(),
        [1, 1],
        "one imported page on each document page"
    );
    // The first chosen page is the third (blue), the second chosen the first (red).
    let scene = oxi_doc::build_scene(&ed.doc);
    let colours: Vec<_> = scene
        .objects
        .iter()
        .filter_map(|o| match &o.fill {
            Some(oxi_render::Paint::Solid(c)) => Some(*c),
            _ => None,
        })
        .collect();
    assert_eq!(colours.len(), 2);
    assert!(colours[0][2] > 200 && colours[0][0] < 50, "{colours:?}");
    assert!(colours[1][0] > 200 && colours[1][2] < 50, "{colours:?}");
    // One undo step removes everything, the page size included.
    ed.undo().unwrap();
    assert_eq!(ed.doc.len(), 1);
    assert_eq!(ed.doc.page(), oxi_doc::Page::a4());
    assert!(!ed.can_undo());

    // Into a document that has something in it: the pages are added after the last one, at the
    // document's size.
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    import_pdf(
        &mut ed,
        layer,
        &pdf,
        &PdfImportOptions {
            pages: vec![0],
            ..Default::default()
        },
    )
    .unwrap();
    let first = ed.doc.page();
    assert_eq!(first.count, 1);
    let imp = import_pdf(
        &mut ed,
        layer,
        &pdf,
        &PdfImportOptions {
            pages: vec![1, 1],
            ..Default::default()
        },
    )
    .unwrap();
    let page = ed.doc.page();
    assert_eq!((page.count, imp.first_page), (3, 1));
    assert!(
        (page.width - first.width).abs() < 1e-9 && (page.height - first.height).abs() < 1e-9,
        "the size of the document stays"
    );
    for (k, id) in imp.pages.iter().enumerate() {
        let at = ed.doc.node(*id).unwrap().transform.translation();
        let want = page.rect_of(1 + k);
        assert!(
            (at.x - want.x0).abs() < 1e-9 && (at.y - want.y0).abs() < 1e-9,
            "page {k}: {at:?} vs {want:?}"
        );
    }
    ed.undo().unwrap();
    assert_eq!(
        ed.doc.page(),
        first,
        "undo takes the added pages away again"
    );
}

#[test]
fn bad_input_and_bad_choices_are_refused_without_changing_the_document() {
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let before = ed.doc.len();
    let o = PdfImportOptions::default();
    assert!(matches!(
        import_pdf(&mut ed, layer, b"definitely not a pdf", &o),
        Err(PdfImportError::Parse(_))
    ));
    assert!(matches!(
        import_pdf(&mut ed, layer, b"", &o),
        Err(PdfImportError::Parse(_))
    ));
    let pdf = multi_page();
    let bad = PdfImportOptions {
        pages: vec![3],
        ..Default::default()
    };
    assert!(matches!(
        import_pdf(&mut ed, layer, &pdf, &bad),
        Err(PdfImportError::NoSuchPage(4, 3))
    ));
    // A page that draws nothing.
    let blank = one_page(&Spec::default());
    assert!(matches!(
        import_pdf(&mut ed, layer, &blank, &o),
        Err(PdfImportError::Empty)
    ));
    assert_eq!(ed.doc.len(), before, "failed imports leave nothing behind");
    assert!(!ed.can_undo(), "and no undo entry");
    // A truncated file does not crash (it may import what is readable, or be refused).
    let cut = &pdf[..pdf.len() / 2];
    let _ = import_pdf(&mut ed, layer, cut, &o);
}

// ---- real files ----------------------------------------------------------------------------

#[test]
fn oxi_exports_come_back_the_way_they_went_out() {
    // Our own PDF export, read back by our PDF import: shapes, strokes, gradients, clips.
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="240" height="160">
      <defs>
        <linearGradient id="g" x1="0" x2="1"><stop offset="0" stop-color="#fc0"/><stop offset="1" stop-color="#c06"/></linearGradient>
        <clipPath id="c"><circle cx="150" cy="80" r="55"/></clipPath>
      </defs>
      <rect width="240" height="160" fill="#eef"/>
      <rect x="15" y="15" width="100" height="70" rx="10" fill="url(#g)" stroke="#222" stroke-width="5" stroke-dasharray="9 5"/>
      <g clip-path="url(#c)"><rect x="90" y="20" width="120" height="120" fill="#39c"/><circle cx="170" cy="60" r="30" fill="#fff" fill-opacity="0.6"/></g>
      <path d="M20 140 C60 90 100 150 140 120" fill="none" stroke="#080" stroke-width="6" stroke-linecap="round"/>
    </svg>"##;
    let imp = import(svg).unwrap();
    let pdf = oxi_interop::export_pdf(&imp.ed.doc, &oxi_interop::PdfOptions::default()).unwrap();
    let Some(p) = check(&pdf, "roundtrip", 3) else {
        return;
    };
    assert!(p.report.notes.is_empty(), "{:?}", p.report.notes);
}

#[test]
fn a_real_page_with_logos_text_and_halftones() {
    let f = "/usr/share/cups/data/default-testpage.pdf";
    let Ok(data) = std::fs::read(f) else {
        println!("{f} is not installed; skipping");
        return;
    };
    // Text is drawn with hayro's stand-in fonts rather than poppler's, so edges differ.
    let Some(p) = check(&data, "testpage", 8) else {
        return;
    };
    println!(
        "test page: {} shapes, notes {:?}",
        p.report.shapes, p.report.notes
    );
}

#[test]
fn one_page_of_a_twenty_page_vector_pdf_imports_quickly() {
    // 20 pages of 3,000 small curves each; importing one must stay well under two seconds.
    let mut objs = vec![b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()];
    let kids: Vec<String> = (0..20).map(|i| format!("{} 0 R", 3 + 2 * i)).collect();
    objs.push(format!("<< /Type /Pages /Kids [{}] /Count 20 >>", kids.join(" ")).into_bytes());
    for page in 0..20 {
        let mut c = String::new();
        for i in 0..3000 {
            let (x, y) = ((i % 60) as f32 * 9.0 + 5.0, (i / 60) as f32 * 11.0 + 5.0);
            let g = ((i * 7 + page * 13) % 100) as f32 / 100.0;
            c += &format!(
                "{g} 0.4 0.6 rg {x} {y} m {} {y} {} {} {} {} c h f\n",
                x + 6.0,
                x + 8.0,
                y + 4.0,
                x + 3.0,
                y + 8.0
            );
        }
        objs.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 560 560] /Contents {} 0 R >>",
                4 + 2 * page
            )
            .into_bytes(),
        );
        objs.push(stream("", c.as_bytes()));
    }
    let pdf = build(&objs);
    let t = std::time::Instant::now();
    let p = import_page(&pdf, 9).unwrap();
    let took = t.elapsed();
    println!("page 10 of 20: {} shapes in {took:?}", p.report.shapes);
    assert_eq!(p.report.shapes, 3000);
    assert!(took.as_secs_f64() < 2.0, "took {took:?}");
    // The page list alone is quick too.
    let t = std::time::Instant::now();
    assert_eq!(pdf_info(&pdf).unwrap().pages.len(), 20);
    assert!(t.elapsed().as_secs_f64() < 1.0);
}

// ---- corpus --------------------------------------------------------------------------------

fn collect_ext(dir: &std::path::Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            collect_ext(&p, ext, out);
        } else if p.extension().is_some_and(|e| e == ext) {
            out.push(p);
        }
    }
}

/// Re-write a PDF through another producer (`pdftocairo -pdf` or Ghostscript), so the same page
/// arrives with a different content-stream style.
fn rewrite(data: &[u8], how: &str, tag: &str) -> Option<Vec<u8>> {
    let src = scratch(&format!("{tag}-{how}-in.pdf"));
    let dst = scratch(&format!("{tag}-{how}-out.pdf"));
    std::fs::write(&src, data).unwrap();
    let ok = match how {
        "cairo" if have("pdftocairo") => Command::new("pdftocairo")
            .args(["-pdf"])
            .arg(&src)
            .arg(&dst)
            .status()
            .ok()?
            .success(),
        "gs" if have("gs") => Command::new("gs")
            .args(["-q", "-dNOPAUSE", "-dBATCH", "-sDEVICE=pdfwrite", "-o"])
            .arg(&dst)
            .arg(&src)
            .status()
            .ok()?
            .success(),
        _ => return None,
    };
    ok.then(|| std::fs::read(&dst).ok()).flatten()
}

#[test]
fn real_pdfs_from_several_producers_import_and_look_the_same_as_poppler() {
    if !have("pdftoppm") {
        println!("pdftoppm is not installed; skipping");
        return;
    }
    // Sources: PDFs on this machine (and any in OXIMAROON_PDF_CORPUS, `:`-separated), each also
    // rewritten by cairo and Ghostscript; and Oximaroon's own export of system icons.
    let mut files = Vec::new();
    collect_ext(
        std::path::Path::new("/usr/share/cups/data"),
        "pdf",
        &mut files,
    );
    collect_ext(std::path::Path::new("/usr/share/doc"), "pdf", &mut files);
    for d in std::env::var("OXIMAROON_PDF_CORPUS")
        .unwrap_or_default()
        .split(':')
        .filter(|d| !d.is_empty())
    {
        collect_ext(std::path::Path::new(d), "pdf", &mut files);
    }
    let mut docs: Vec<(String, Vec<u8>)> = Vec::new();
    for f in &files {
        let Ok(data) = std::fs::read(f) else { continue };
        let name = f.file_stem().unwrap().to_string_lossy().to_string();
        for how in ["cairo", "gs"] {
            if let Some(d) = rewrite(&data, how, &name) {
                docs.push((format!("{name} via {how}"), d));
            }
        }
        docs.push((name, data));
    }
    let mut icons = Vec::new();
    collect_ext(std::path::Path::new("/usr/share/icons"), "svg", &mut icons);
    let max: usize = std::env::var("OXIMAROON_PDF_MAX")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(60);
    let stride = icons.len().checked_div(max).unwrap_or(1).max(1);
    for p in icons.iter().step_by(stride) {
        let Ok(svg) = std::fs::read(p) else { continue };
        let Ok(imp) = import_bytes(&svg) else {
            continue;
        };
        let Ok(pdf) = oxi_interop::export_pdf(&imp.ed.doc, &oxi_interop::PdfOptions::default())
        else {
            continue;
        };
        docs.push((
            format!("icon {}", p.file_name().unwrap().to_string_lossy()),
            pdf,
        ));
    }
    if docs.is_empty() {
        println!("no PDFs to check");
        return;
    }

    let (mut ok, mut blank, mut failed) = (0usize, 0usize, Vec::new());
    let mut worst: Vec<(f64, String)> = Vec::new();
    let mut misplaced = Vec::new();
    // The share of differing ink of the pages that have no text object (drawn shapes only).
    let mut untexted: Vec<f64> = Vec::new();
    let mut notes: std::collections::BTreeMap<String, usize> = Default::default();
    for (i, (name, data)) in docs.iter().enumerate() {
        let tag = format!("c{i}");
        match import_page(data, 0) {
            Err(PdfImportError::Empty | PdfImportError::NoPages) => {
                blank += 1;
                continue;
            }
            Err(e) => {
                failed.push(format!("{name}: {e}"));
                continue;
            }
            Ok(p) => {
                for n in &p.report.notes {
                    let key = n
                        .split_once(": ")
                        .map_or(n.as_str(), |(_, k)| k)
                        .to_string();
                    *notes.entry(key).or_default() += 1;
                }
                let Some((w, h, theirs)) = poppler(data, 1, &tag) else {
                    continue;
                };
                let ours = render_doc(&p.ed, w, h, 1.0);
                let d = diff(&ours, &theirs, 48);
                let share = d.differ as f64 / d.ink.max(1) as f64;
                if std::env::var_os("OXIMAROON_PDF_DUMP").is_some() {
                    save_png(&format!("{tag}-ours.png"), w, h, &ours);
                    save_png(&format!("{tag}-theirs.png"), w, h, &theirs);
                }
                // Where the drawing sits must agree even when glyph shapes do not.
                match (ink_box(&ours, w, h), ink_box(&theirs, w, h)) {
                    (Some(a), Some(b)) => {
                        let off = [
                            a.0.abs_diff(b.0),
                            a.1.abs_diff(b.1),
                            a.2.abs_diff(b.2),
                            a.3.abs_diff(b.3),
                        ];
                        // The default font's letters are lower or taller than the PDF's, as the
                        // size is fitted to the width: a little more room above and below.
                        if off.iter().zip([4, 8, 4, 8]).any(|(d, max)| *d > max) {
                            misplaced.push(format!("{name}: {a:?} vs {b:?}"));
                        }
                    }
                    (None, None) => {}
                    _ => misplaced.push(format!("{name}: one side is blank")),
                }
                if texts(&p.ed).is_empty() {
                    untexted.push(share);
                }
                worst.push((share, format!("{name} [{tag}] ({} of {})", d.differ, d.ink)));
                ok += 1;
            }
        }
    }
    worst.sort_by(|a, b| b.0.total_cmp(&a.0));
    let within = |pct: f64| worst.iter().filter(|(s, _)| *s <= pct / 100.0).count();
    println!(
        "{} PDFs: {} imported ({} within 2%, {} within 5%, {} within 10%), {} blank, {} failed",
        docs.len(),
        ok,
        within(2.0),
        within(5.0),
        within(10.0),
        blank,
        failed.len()
    );
    for (s, n) in worst.iter().take(12) {
        println!("  {:5.1}%  {n}", s * 100.0);
    }
    for (n, c) in &notes {
        println!("  note x{c}: {n}");
    }
    assert!(failed.is_empty(), "failed to import: {failed:?}");
    // Text-heavy pages differ in glyph shapes (default font against the PDF's), but
    // every page must put its ink in the same place, and the rest must match closely.
    assert!(
        misplaced.is_empty(),
        "drawing in a different place: {misplaced:?}"
    );
    // Pages with text are set in the default font, whose letters cannot cover the PDF's pixel for
    // pixel (the check above is what holds them to account), so the pixel match is asked of the
    // pages that are drawn shapes only.
    let close = untexted.iter().filter(|s| **s <= 0.10).count();
    println!(
        "{} pages without text, {close} of them within 10%",
        untexted.len()
    );
    assert!(
        close * 10 >= untexted.len() * 6,
        "fewer than 60% of the pages without text within 10%: {close} of {}",
        untexted.len()
    );
}

// ---- text -----------------------------------------------------------------------------------

fn text_pdf(content: &str) -> Vec<u8> {
    one_page(&Spec {
        media: "[0 0 300 200]",
        resources: "/Font << /F1 6 0 R /F2 7 0 R >>",
        content,
        extra: vec![
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier-Bold >>".to_vec(),
        ],
        ..Spec::default()
    })
}

/// The text objects of an imported page: (text, size, family, weight, transform, letter spacing).
fn texts(ed: &Editor) -> Vec<(String, f64, String, f32, Affine, f64)> {
    let root = ed.doc.roots()[0];
    ed.doc
        .subtree_ids(root)
        .into_iter()
        .filter_map(|id| ed.doc.node(id))
        .filter_map(|n| match &n.kind {
            Kind::Text { text, style, .. } => Some((
                text.clone(),
                style.size,
                style.family.clone(),
                style.weight,
                n.transform,
                style.letter_spacing,
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn text_becomes_text_objects_in_the_default_font_at_the_original_place() {
    // 24 pt Helvetica at (20, 140) from the bottom, a 12 pt bold Courier line below it, and a
    // line that the PDF writes in two pieces.
    let pdf = text_pdf(
        "BT /F1 24 Tf 20 140 Td (Hello world) Tj ET\n\
         BT /F2 12 Tf 20 100 Td (Courier bold) Tj ET\n\
         BT /F1 12 Tf 20 60 Td (split ) Tj (in two) Tj ET",
    );
    let page = import_page(&pdf, 0).unwrap();
    let mut t = texts(&page.ed);
    t.sort_by(|a, b| a.4.translation().y.total_cmp(&b.4.translation().y));
    assert_eq!(t.len(), 3, "{t:?}");
    // Top to bottom on the page: Hello world, Courier bold, split in two.
    assert_eq!(t[0].0, "Hello world");
    assert_eq!(t[1].0, "Courier bold");
    assert_eq!(t[2].0, "split in two");
    // The default font for all of them, whatever the PDF's fonts were.
    assert!(t.iter().all(|t| t.2.is_empty()), "{t:?}");
    // The size is the PDF's (24 pt = 32 px, 12 pt = 16 px) times what makes the default font as
    // wide as the PDF's; the same for the two lines in one font, so they keep their 2 : 1.
    assert!(
        (t[0].1 / t[2].1 - 2.0).abs() < 0.01,
        "{} {}",
        t[0].1,
        t[2].1
    );
    assert!((16.0..48.0).contains(&t[0].1), "{}", t[0].1);
    assert!((8.0..24.0).contains(&t[1].1), "{}", t[1].1);
    // The line starts at x = 20 pt = 26.7 px, and the baseline is 140 pt from the bottom
    // (60 pt from the top = 80 px): the node's origin sits an ascent above that.
    assert!((t[0].4.translation().x - 20.0 * 96.0 / 72.0).abs() < 0.5);
    let ascent = oxi_text::layout(
        "Hello world",
        &oxi_text::TextStyle {
            size: t[0].1,
            line_height: 1.2,
            ..Default::default()
        },
        None,
    )
    .baseline;
    assert!(
        (t[0].4.translation().y + ascent - 80.0).abs() < 0.5,
        "{}",
        t[0].4.translation().y
    );
    page.ed.doc.check_invariants().unwrap();
    assert!(page.report.notes.is_empty(), "{:?}", page.report.notes);
}

#[test]
fn text_import_can_be_switched_off_and_odd_text_stays_outlines() {
    let pdf = text_pdf(
        "BT /F1 24 Tf 20 140 Td (Hello) Tj ET\n\
         BT /F1 24 Tf 0.8 0.6 -0.6 0.8 120 60 Tm (turned) Tj ET\n\
         BT /F1 24 Tf 1 0 0.4 1 20 20 Tm (skewed) Tj ET",
    );
    // Straight text is text; text turned by an angle is text too (the node rotates); skewed text
    // cannot be, and stays outlines.
    let page = import_page(&pdf, 0).unwrap();
    let t = texts(&page.ed);
    assert_eq!(t.len(), 2, "{t:?}");
    let turned = t.iter().find(|t| t.0 == "turned").unwrap();
    // The page's y axis points down, so a turn anticlockwise on the page is a negative angle.
    let c = turned.4.as_coeffs();
    assert!((c[1].atan2(c[0]) + 0.6f64.atan2(0.8)).abs() < 0.01, "{c:?}");

    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let opts = PdfImportOptions {
        text: false,
        ..Default::default()
    };
    import_pdf(&mut ed, layer, &pdf, &opts).unwrap();
    assert!(texts(&ed).is_empty());
    ed.doc.check_invariants().unwrap();
}

/// The text objects of an imported page: (text, wrap width, alignment, line height, size).
fn boxes(ed: &Editor) -> Vec<(String, Option<f64>, oxi_text::Align, f64, f64)> {
    let root = ed.doc.roots()[0];
    ed.doc
        .subtree_ids(root)
        .into_iter()
        .filter_map(|id| ed.doc.node(id))
        .filter_map(|n| match &n.kind {
            Kind::Text { text, style, width } => Some((
                text.clone(),
                *width,
                style.align,
                style.line_height,
                style.size,
            )),
            _ => None,
        })
        .collect()
}

const PARAGRAPH: &str =
    "BT /F1 12 Tf 20 160 Td (The quick brown fox jumps over the lazy dog and) Tj ET\n\
     BT /F1 12 Tf 20 145.6 Td (keeps running through the green field until the) Tj ET\n\
     BT /F1 12 Tf 20 131.2 Td (evening comes.) Tj ET";

#[test]
fn lines_that_make_a_paragraph_become_one_wrapping_text() {
    use oxi_text::Align;
    let page = import_page(&text_pdf(PARAGRAPH), 0).unwrap();
    let b = boxes(&page.ed);
    assert_eq!(b.len(), 1, "{b:?}");
    let (text, width, align, line_height, size) = &b[0];
    assert_eq!(
        text,
        "The quick brown fox jumps over the lazy dog and keeps running through the green field until the evening comes."
    );
    assert_eq!(*align, Align::Start);
    // As wide as the widest line was (the lines are about 250 pt, so 330 px), and as far apart
    // as they were: 14.4 pt is 19.2 px, whatever size the default font needed.
    let w = width.expect("a paragraph wraps");
    assert!((300.0..360.0).contains(&w), "{w}");
    assert!(
        (line_height * size - 19.2).abs() < 0.5,
        "{line_height} {size}"
    );
    page.ed.doc.check_invariants().unwrap();
}

#[test]
fn separate_items_and_lines_that_do_not_line_up_stay_separate() {
    // A list (twice the font size between the lines), then lines that start in other places, then
    // two different sizes.
    let list = "BT /F1 12 Tf 20 160 Td (First item of the list) Tj ET\n\
         BT /F1 12 Tf 20 136 Td (Second item) Tj ET\n\
         BT /F1 12 Tf 20 112 Td (Third) Tj ET";
    let b = boxes(&import_page(&text_pdf(list), 0).unwrap().ed);
    assert_eq!(b.len(), 3, "{b:?}");
    let ragged = "BT /F1 12 Tf 20 160 Td (A line that starts at the margin and goes on) Tj ET\n\
         BT /F1 12 Tf 60 145.6 Td (and one that starts well in from it) Tj ET";
    let b = boxes(&import_page(&text_pdf(ragged), 0).unwrap().ed);
    assert_eq!(b.len(), 2, "{b:?}");
    let sizes = "BT /F1 12 Tf 20 160 Td (A line of the body text that goes on) Tj ET\n\
         BT /F1 10 Tf 20 145.6 Td (and a smaller one right below it) Tj ET";
    let b = boxes(&import_page(&text_pdf(sizes), 0).unwrap().ed);
    assert_eq!(b.len(), 2, "{b:?}");
}

#[test]
fn a_short_line_followed_by_a_word_that_would_have_fitted_ends_the_paragraph() {
    // Two full lines, a short one that the author broke on purpose, then a line that starts with
    // a word the short one had room for: two paragraphs.
    let pdf = text_pdf(
        "BT /F1 12 Tf 20 160 Td (The quick brown fox jumps over the lazy dog and) Tj ET\n\
         BT /F1 12 Tf 20 145.6 Td (keeps running through the green field until the) Tj ET\n\
         BT /F1 12 Tf 20 131.2 Td (evening comes.) Tj ET\n\
         BT /F1 12 Tf 20 116.8 Td (Then it is night.) Tj ET",
    );
    let b = boxes(&import_page(&pdf, 0).unwrap().ed);
    assert_eq!(b.len(), 2, "{b:?}");
    assert!(b[0].0.ends_with("evening comes."), "{b:?}");
    assert_eq!(b[1].0, "Then it is night.");
}

#[test]
fn a_line_that_changes_font_part_way_does_not_merge_its_pieces_into_the_next_paragraph() {
    // "Run the" in Helvetica, "cmd" in Courier, then the rest of the line in Helvetica again; the
    // line below starts where that rest does (x = 98.03 pt), so the two would pass for the first
    // two lines of a paragraph. But the rest is the tail of a line that changed font, so it is
    // left where it was.
    let tail = "tool to start the whole thing off now";
    let pdf = text_pdf(&format!(
        "BT /F1 12 Tf 20 160 Td (Run the) Tj /F2 12 Tf ( cmd ) Tj /F1 12 Tf ({tail}) Tj ET\n\
         BT /F1 12 Tf 98.03 145.6 Td ({tail}) Tj ET",
    ));
    let t = texts(&import_page(&pdf, 0).unwrap().ed);
    assert!(
        t.iter().all(|t| t.0.matches(tail).count() <= 1),
        "the tail and the line below were joined: {t:?}"
    );
    assert_eq!(t.len(), 4, "{t:?}");
}

#[test]
fn lines_of_monospaced_text_stay_separate_lines_in_the_monospace_font() {
    // Code: three lines one under the other, all starting at the margin. The author ended each
    // line, so they are not one wrapping paragraph.
    let pdf = text_pdf(
        "BT /F2 12 Tf 20 160 Td (mimic one) Tj ET\n\
         BT /F2 12 Tf 20 145.6 Td (mimic two two) Tj ET\n\
         BT /F2 12 Tf 20 131.2 Td (mimic three) Tj ET",
    );
    let t = texts(&import_page(&pdf, 0).unwrap().ed);
    assert_eq!(t.len(), 3, "{t:?}");
    assert!(t.iter().all(|t| t.2 == "monospace"), "{t:?}");
}

#[test]
fn spaces_in_code_are_kept_before_the_font_has_shown_a_wide_letter() {
    // Courier: "il" at x = 20, then "x" five character widths (36 pt) after it ends. The font's
    // first wide letter only comes on the next line.
    let pdf = text_pdf(
        "BT /F2 12 Tf 20 160 Td (il) Tj 50.4 0 Td (x) Tj ET\n\
         BT /F2 12 Tf 20 120 Td (mmm) Tj ET",
    );
    let t = texts(&import_page(&pdf, 0).unwrap().ed);
    assert!(t.iter().any(|t| t.0 == "il     x"), "{t:?}");
}

#[test]
fn text_objects_land_where_the_pdfs_text_was() {
    // The default font differs in the shapes of the letters and, with the size fitted to the width,
    // in their height; but the line must start and end where it did and sit on the same baseline.
    let pdf = text_pdf("BT /F1 24 Tf 20 140 Td (Hello world) Tj ET");
    if !have("pdftoppm") {
        return;
    }
    let (w, h, theirs) = poppler(&pdf, 1, "text-as-text").unwrap();
    let ours = render_doc(&import_page(&pdf, 0).unwrap().ed, w, h, 1.0);
    let (a, b) = (
        ink_box(&ours, w, h).unwrap(),
        ink_box(&theirs, w, h).unwrap(),
    );
    println!("{a:?} vs {b:?}");
    assert!(
        a.0.abs_diff(b.0) <= 4 && a.2.abs_diff(b.2) <= 4,
        "{a:?} {b:?}"
    );
    assert!(a.3.abs_diff(b.3) <= 3, "{a:?} {b:?}");
    assert!(a.1.abs_diff(b.1) <= 10, "{a:?} {b:?}");
}

/// Look at a real file: `OXIMAROON_PDF_FILE=a.pdf cargo test -p oxi-interop --test pdf_import
/// look_at_a_file -- --ignored --nocapture` writes page 1 imported with and without text objects to
/// `target/pdfimp/`, next to poppler's.
#[test]
#[ignore = "needs OXIMAROON_PDF_FILE"]
fn look_at_a_file() {
    let Some(file) = std::env::var_os("OXIMAROON_PDF_FILE") else {
        return;
    };
    let pdf = std::fs::read(file).unwrap();
    let Some((w, h, theirs)) = poppler(&pdf, 1, "look") else {
        return;
    };
    save_png("look-poppler.png", w, h, &theirs);
    for (name, text) in [("text", true), ("outlines", false)] {
        let mut ed = Editor::new();
        let layer = ed.doc.roots()[0];
        let opts = PdfImportOptions {
            text,
            ..Default::default()
        };
        let imp = import_pdf(&mut ed, layer, &pdf, &opts).unwrap();
        println!(
            "{name}: {} shapes, notes {:?}",
            imp.report.shapes, imp.report.notes
        );
        save_png(
            &format!("look-{name}.png"),
            w,
            h,
            &render_doc(&ed, w, h, 1.0),
        );
    }
}
