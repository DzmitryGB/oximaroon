//! A shadow in an exported PDF, read back by poppler (`pdftoppm`). The shadow is a picture under
//! the object, which stays vector. Skipped, with a message, if poppler is not installed.

use std::path::PathBuf;
use std::process::Command as Proc;

use oxi_doc::kurbo::{Affine, Rect};
use oxi_doc::*;
use oxi_interop::{export_pdf, PdfOptions};

fn have(tool: &str) -> bool {
    Proc::new(tool).arg("-v").output().is_ok()
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("oxi-pdf-shadow-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

/// Page 1 of `pdf` at 96 dpi as (width, RGB bytes).
fn rasterize(pdf: &[u8], tag: &str) -> Option<(usize, Vec<u8>)> {
    if !have("pdftoppm") {
        println!("pdftoppm is not installed; skipping");
        return None;
    }
    let file = scratch(&format!("{tag}.pdf"));
    std::fs::write(&file, pdf).unwrap();
    let root = scratch(tag);
    let st = Proc::new("pdftoppm")
        .args(["-png", "-singlefile", "-r", "96"])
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
    let f = r.next_frame(&mut buf).unwrap();
    let ch = f.color_type.samples();
    let mut rgb = Vec::new();
    for p in buf[..f.buffer_size()].chunks(ch) {
        rgb.extend_from_slice(&[p[0], p[1], p[2]]);
    }
    Some((f.width as usize, rgb))
}

fn doc_with_shadow(sh: Shadow) -> Editor {
    let mut ed = Editor::new();
    let l = ed.doc.roots()[0];
    let id = ed.doc.alloc_id();
    ed.exec(Command::Add {
        parent: Some(l),
        index: 0,
        subtree: SubTree::single(
            Node::new(
                id,
                Kind::Rect {
                    w: 80.0,
                    h: 80.0,
                    radius: 0.0,
                },
            )
            .with_transform(Affine::translate((40.0, 40.0)))
            .with_style(Style {
                shadow: Some(sh),
                ..Style::fill([220, 40, 40, 255])
            }),
        ),
    })
    .unwrap();
    ed
}

#[test]
fn a_shadow_is_in_the_pdf_where_the_canvas_draws_it_and_the_object_stays_on_top() {
    // The page is the area 20..170 on each side, so the shadow (down and right by 30, blurred by
    // 10) fits on it. The area is in document units; the page is 1 pixel per unit at 96 dpi.
    let ed = doc_with_shadow(Shadow {
        color: [0, 0, 0, 255],
        dx: 30.0,
        dy: 30.0,
        blur: 0.0,
    });
    let opts = PdfOptions {
        areas: vec![Rect::new(20.0, 20.0, 170.0, 170.0)],
        ..Default::default()
    };
    let pdf = export_pdf(&ed.doc, &opts).unwrap();
    let Some((w, rgb)) = rasterize(&pdf, "hard") else {
        return;
    };
    let at = |x: usize, y: usize| {
        let i = (y * w + x) * 3;
        [rgb[i], rgb[i + 1], rgb[i + 2]]
    };
    // Document (80, 80) is the middle of the shape: the object, on top of its own shadow.
    let mid = at(60, 60);
    assert!(
        mid[0] > 180 && mid[1] < 80,
        "the object is red on top: {mid:?}"
    );
    // Document (140, 140) is past the shape's corner (120) and inside the shadow's (150).
    let sh = at(120, 120);
    assert!(
        sh.iter().all(|c| *c < 40),
        "black where only the shadow is: {sh:?}"
    );
    // And white where there is neither.
    assert_eq!(at(5, 5), [255, 255, 255]);
    assert_eq!(at(140, 20), [255, 255, 255]);
}
