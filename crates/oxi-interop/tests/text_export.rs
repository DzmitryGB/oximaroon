//! Text in exports: PNG and PDF draw the letters as outlines (what the canvas shows), SVG
//! writes live `<text>` that another renderer lays out the same way. Rasterising the PDF uses
//! poppler's `pdftoppm`, resvg reads the SVG; without poppler the PDF checks say so and pass.

mod common;

use std::path::PathBuf;
use std::process::Command;

use common::*;
use oxi_doc::kurbo::Point;
use oxi_doc::tools::text_shape;
use oxi_doc::{Editor, ObjId};
use oxi_interop::{export_pdf, export_png, PdfOptions, PngOptions};
use oxi_text::{Align, TextStyle};

fn have(tool: &str) -> bool {
    Command::new(tool).arg("-v").output().is_ok()
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("oxi-text-test-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

fn decode(png: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut r = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .unwrap();
    let mut buf = vec![0; r.output_buffer_size().unwrap()];
    let f = r.next_frame(&mut buf).unwrap();
    let ch = f.color_type.samples();
    let mut rgba = Vec::new();
    for p in buf[..f.buffer_size()].chunks(ch) {
        rgba.extend_from_slice(&[p[0], p[1], p[2], 255]);
    }
    (f.width, f.height, rgba)
}

fn rasterize(pdf: &[u8], dpi: u32, tag: &str) -> Option<(u32, u32, Vec<u8>)> {
    if !have("pdftoppm") {
        println!("pdftoppm is not installed; skipping");
        return None;
    }
    let file = scratch(&format!("{tag}.pdf"));
    std::fs::write(&file, pdf).unwrap();
    let root = scratch(tag);
    let st = Command::new("pdftoppm")
        .args(["-png", "-singlefile", "-r", &dpi.to_string()])
        .arg(&file)
        .arg(&root)
        .status()
        .unwrap();
    assert!(st.success(), "pdftoppm rejected the file");
    Some(decode(&std::fs::read(root.with_extension("png")).unwrap()))
}

/// A font that is certainly the same one for every reader: an installed family, preferably
/// DejaVu Sans. `None` when no fonts are installed at all.
fn test_family() -> Option<String> {
    let all = oxi_text::font_families();
    all.iter()
        .find(|n| n.as_str() == "DejaVu Sans")
        .or(all.first())
        .cloned()
}

fn doc_with_text(text: &str, style: TextStyle, width: Option<f64>) -> (Editor, ObjId) {
    let mut ed = Editor::new();
    let layer = ed.doc.roots()[0];
    let (id, _) = ed
        .add_shape(layer, text_shape(Point::ZERO, text, style, width))
        .unwrap();
    (ed, id)
}

fn png_of(ed: &Editor, dpi: f64) -> (u32, u32, Vec<u8>) {
    let mut out = Vec::new();
    export_png(
        &ed.doc,
        &PngOptions {
            dpi,
            ..PngOptions::default()
        },
        &mut out,
    )
    .unwrap();
    decode(&out)
}

fn styled(family: &str) -> TextStyle {
    TextStyle {
        family: family.to_string(),
        size: 36.0,
        weight: 700.0,
        ..TextStyle::default()
    }
}

#[test]
fn png_export_draws_the_letters() {
    let Some(fam) = test_family() else { return };
    let (ed, _) = doc_with_text("Hamburgefonstiv", styled(&fam), None);
    let (w, h, px) = png_of(&ed, 96.0);
    assert!(w > 150 && h > 30, "{w}x{h}");
    let ink = px.chunks(4).filter(|p| p[..3] != [255, 255, 255]).count();
    assert!(ink > 600, "only {ink} inked pixels: the text is missing");
    // At twice the resolution the page doubles and stays sharp (more ink, not blurrier boxes).
    let (w2, h2, px2) = png_of(&ed, 192.0);
    assert!(
        (i64::from(w2) - 2 * i64::from(w)).abs() <= 2
            && (i64::from(h2) - 2 * i64::from(h)).abs() <= 2
    );
    let ink2 = px2.chunks(4).filter(|p| p[..3] != [255, 255, 255]).count();
    assert!(ink2 > ink * 3, "{ink} -> {ink2}");
}

#[test]
fn text_is_in_the_pdf_as_vector_outlines() {
    let Some(fam) = test_family() else { return };
    let style = TextStyle {
        align: Align::Center,
        ..styled(&fam)
    };
    let (ed, _) = doc_with_text(
        "Ligatures: office ffi\nAV To kerning\nÄÖÜ ß 日本",
        style,
        Some(420.0),
    );
    let pdf = export_pdf(&ed.doc, &PdfOptions::default()).unwrap();
    for dpi in [96u32, 288] {
        let Some((pw, ph, theirs)) = rasterize(&pdf, dpi, &format!("txt{dpi}")) else {
            return;
        };
        let (w, h, ours) = png_of(&ed, f64::from(dpi));
        assert!(
            pw.abs_diff(w) <= 1 && ph.abs_diff(h) <= 1,
            "page {pw}x{ph} vs png {w}x{h} at {dpi} dpi"
        );
        let n = (pw.min(w) * ph.min(h)) as usize;
        let d = diff(&theirs[..n * 4], &ours[..n * 4], 80);
        println!("{dpi} dpi: {} of {} drawn pixels differ", d.differ, d.ink);
        assert!(d.ink > 1500, "nothing drawn at {dpi} dpi");
        assert!(
            d.differ * 100 <= d.ink * 5,
            "{dpi} dpi: {} of {}",
            d.differ,
            d.ink
        );
    }
    // Outlines, not fonts: the PDF names no font that could go missing on another machine.
    if have("pdffonts") {
        let out = Command::new("pdffonts")
            .arg(scratch("txt96.pdf"))
            .output()
            .unwrap();
        let listing = String::from_utf8_lossy(&out.stdout);
        assert_eq!(listing.lines().count(), 2, "fonts in the PDF:\n{listing}");
    }
}

#[test]
fn svg_live_text_is_laid_out_the_same_by_another_renderer() {
    let Some(fam) = test_family() else { return };
    for (name, text, width, align) in [
        ("point", "Hello, World", None, Align::Start),
        ("lines", "first\nsecond line\nthird", None, Align::Start),
        (
            "centre",
            "short\na much longer line here",
            Some(380.0),
            Align::Center,
        ),
        (
            "wrap",
            "the quick brown fox jumps over the lazy dog",
            Some(220.0),
            Align::Start,
        ),
    ] {
        let style = TextStyle {
            family: fam.clone(),
            size: 28.0,
            align,
            ..TextStyle::default()
        };
        let (ed, id) = doc_with_text(text, style, width);
        let svg = oxi_doc::svg::to_svg(&ed.doc);
        assert!(svg.contains("<text "), "{name}: {svg}");
        let b = ed.doc.bounds_of(id).unwrap();
        let (w, h) = (b.x1.ceil() as u32, b.y1.ceil() as u32);
        let ours = render_doc(&ed, w, h, 1.0);
        let theirs = render_svg(svg.as_bytes(), w, h, 1.0).expect("resvg reads the exported SVG");
        let d = diff(&ours, &theirs, 96);
        println!("{name}: {} of {} drawn pixels differ", d.differ, d.ink);
        assert!(d.ink > 300, "{name}: nothing drawn");
        assert!(
            d.differ * 100 <= d.ink * 8,
            "{name}: {} of {} differ",
            d.differ,
            d.ink
        );
    }
}

#[test]
fn text_survives_a_round_trip_through_svg_as_the_same_looking_letters() {
    let Some(fam) = test_family() else { return };
    let (ed, id) = doc_with_text("Round trip", styled(&fam), None);
    let svg = oxi_doc::svg::to_svg(&ed.doc);
    let back = import(&svg).unwrap();
    let b = ed.doc.bounds_of(id).unwrap();
    let (w, h) = (b.x1.ceil() as u32, b.y1.ceil() as u32);
    let d = diff(
        &render_doc(&ed, w, h, 1.0),
        &render_doc(&back.ed, w, h, 1.0),
        96,
    );
    println!("{} of {} drawn pixels differ", d.differ, d.ink);
    assert!(
        d.ink > 300 && d.differ * 100 <= d.ink * 8,
        "{} of {}",
        d.differ,
        d.ink
    );
}

fn rich(fam: &str, text: &str, f: impl Fn(&mut TextStyle)) -> TextStyle {
    let mut st = TextStyle {
        family: fam.to_string(),
        size: 28.0,
        ..TextStyle::default()
    };
    f(&mut st);
    let _ = text;
    st
}

#[test]
fn svg_rich_text_is_drawn_the_same_by_another_renderer() {
    use oxi_text::Prop;
    let Some(fam) = test_family() else { return };
    let t = "plain bold large italic spaced";
    type Case = (&'static str, Box<dyn Fn(&mut TextStyle)>);
    let cases: Vec<Case> = vec![
        (
            "bold word",
            Box::new(|s| s.set_range(t, 6, 10, &Prop::Weight(900.0))),
        ),
        (
            "larger word",
            Box::new(|s| s.set_range(t, 11, 16, &Prop::Size(48.0))),
        ),
        (
            "italic word",
            Box::new(|s| s.set_range(t, 17, 23, &Prop::Italic(true))),
        ),
        (
            "spaced word",
            Box::new(|s| s.set_range(t, 24, 30, &Prop::LetterSpacing(6.0))),
        ),
        (
            "underlined word",
            Box::new(|s| s.set_range(t, 6, 10, &Prop::Underline(true))),
        ),
        (
            "struck word",
            Box::new(|s| s.set_range(t, 11, 16, &Prop::Strike(true))),
        ),
        (
            "all underlined but one word",
            Box::new(|s| {
                s.set_all(&Prop::Underline(true));
                s.set_range(t, 6, 10, &Prop::Underline(false));
            }),
        ),
        (
            "red word",
            Box::new(|s| s.set_range(t, 6, 10, &Prop::Color(Some([200, 0, 0, 255])))),
        ),
        (
            "see-through blue word",
            Box::new(|s| s.set_range(t, 11, 16, &Prop::Color(Some([0, 0, 220, 128])))),
        ),
        (
            "superscript word",
            Box::new(|s| s.set_range(t, 6, 10, &Prop::Baseline(oxi_text::Baseline::Super))),
        ),
        (
            "subscript word",
            Box::new(|s| s.set_range(t, 6, 10, &Prop::Baseline(oxi_text::Baseline::Sub))),
        ),
        (
            "coloured underlined superscript",
            Box::new(|s| {
                s.set_range(t, 17, 23, &Prop::Baseline(oxi_text::Baseline::Super));
                s.set_range(t, 17, 23, &Prop::Color(Some([0, 120, 0, 255])));
                s.set_range(t, 17, 23, &Prop::Underline(true));
            }),
        ),
        (
            "everything at once",
            Box::new(|s| {
                s.set_range(t, 0, 5, &Prop::Weight(700.0));
                s.set_range(t, 3, 12, &Prop::Italic(true));
                s.set_range(t, 8, 20, &Prop::Underline(true));
                s.set_range(t, 14, 26, &Prop::Strike(true));
            }),
        ),
    ];
    for (name, f) in cases {
        let (ed, id) = doc_with_text(t, rich(&fam, t, |s| f(s)), None);
        let svg = oxi_doc::svg::to_svg(&ed.doc);
        assert!(
            svg.contains("<tspan") || svg.contains("text-decoration"),
            "{name}: {svg}"
        );
        let b = ed.doc.bounds_of(id).unwrap();
        let (w, h) = (b.x1.ceil() as u32 + 4, b.y1.ceil() as u32 + 4);
        let ours = render_doc(&ed, w, h, 1.0);
        let theirs = render_svg(svg.as_bytes(), w, h, 1.0).expect("resvg reads the exported SVG");
        let d = diff(&ours, &theirs, 96);
        println!("{name}: {} of {} drawn pixels differ", d.differ, d.ink);
        assert!(d.ink > 300, "{name}: nothing drawn");
        // The letters match exactly. Underlines and strikethroughs sit about half a pixel apart:
        // the font gives the position of the bar's top (which is where we draw it), and resvg
        // centres the bar on it. A longer bar means more pixels along that one edge.
        let limit = if svg.contains("text-decoration") {
            20
        } else {
            2
        };
        assert!(
            d.differ * 100 <= d.ink * limit,
            "{name}: {} of {} differ\n{svg}",
            d.differ,
            d.ink
        );
    }
}

#[test]
fn rich_text_with_a_multibyte_stretch_exports_whole_characters() {
    use oxi_text::Prop;
    let Some(fam) = test_family() else { return };
    let t = "naïve café 日本";
    let mut st = rich(&fam, t, |_| {});
    st.set_range(t, 2, 4, &Prop::Weight(900.0)); // the ï
    let (ed, _) = doc_with_text(t, st, None);
    let svg = oxi_doc::svg::to_svg(&ed.doc);
    assert!(svg.contains(">ï</tspan>"), "{svg}");
    assert!(svg.contains("na") && svg.contains("ve café 日本"), "{svg}");
}

#[test]
fn rich_text_in_an_exported_svg_comes_back_as_text_that_looks_the_same() {
    use oxi_text::Prop;
    let Some(fam) = test_family() else { return };
    let t = "round trip text";
    let mut st = rich(&fam, t, |_| {});
    st.set_range(t, 6, 10, &Prop::Weight(900.0));
    st.set_range(t, 11, 15, &Prop::Underline(true));
    let (ed, id) = doc_with_text(t, st, None);
    let svg = oxi_doc::svg::to_svg(&ed.doc);
    let back = import(&svg).unwrap();
    let b = ed.doc.bounds_of(id).unwrap();
    let (w, h) = (b.x1.ceil() as u32 + 4, b.y1.ceil() as u32 + 4);
    let d = diff(
        &render_doc(&ed, w, h, 1.0),
        &render_doc(&back.ed, w, h, 1.0),
        96,
    );
    println!("{} of {} drawn pixels differ", d.differ, d.ink);
    assert!(
        d.ink > 300 && d.differ * 100 <= d.ink * 12,
        "{} of {}",
        d.differ,
        d.ink
    );
}

#[test]
fn coloured_letters_are_coloured_in_png_and_pdf() {
    use oxi_text::Prop;
    let Some(fam) = test_family() else { return };
    let t = "Red and Blue text";
    let mut st = styled(&fam);
    st.set_range(t, 0, 3, &Prop::Color(Some([220, 0, 0, 255])));
    st.set_range(t, 8, 12, &Prop::Color(Some([0, 0, 220, 255])));
    st.set_range(t, 13, 17, &Prop::Baseline(oxi_text::Baseline::Super));
    let (ed, _) = doc_with_text(t, st, None);
    let (w, h, px) = png_of(&ed, 96.0);
    let count = |f: &dyn Fn(&[u8]) -> bool| px.chunks(4).filter(|p| f(p)).count();
    let red = count(&|p| p[0] > 150 && p[1] < 80 && p[2] < 80);
    let blue = count(&|p| p[2] > 150 && p[0] < 80 && p[1] < 80);
    let dark = count(&|p| p[0] < 90 && p[1] < 90 && p[2] < 90);
    assert!(
        red > 150 && blue > 200 && dark > 300,
        "red {red} blue {blue} dark {dark}"
    );

    let pdf = export_pdf(&ed.doc, &PdfOptions::default()).unwrap();
    let Some((pw, ph, theirs)) = rasterize(&pdf, 96, "colour") else {
        return;
    };
    assert!(
        pw.abs_diff(w) <= 1 && ph.abs_diff(h) <= 1,
        "{pw}x{ph} vs {w}x{h}"
    );
    let n = (pw.min(w) * ph.min(h)) as usize;
    let d = diff(&theirs[..n * 4], &px[..n * 4], 80);
    println!("pdf vs png: {} of {} drawn pixels differ", d.differ, d.ink);
    assert!(
        d.ink > 500 && d.differ * 100 <= d.ink * 5,
        "{} of {}",
        d.differ,
        d.ink
    );
}
