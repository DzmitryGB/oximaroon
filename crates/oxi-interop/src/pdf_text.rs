//! What the PDF importer needs to turn glyph runs into text objects: a stand-in font for the PDF's
//! font, and the geometry of one run of text on the page.

use oxi_doc::kurbo::{Affine, Point, Vec2};

/// Characters a text object cannot hold sensibly (controls other than a space).
pub fn is_plain(c: char) -> bool {
    !c.is_control()
}

/// A PostScript font name without the six capitals and `+` that mark a subset ("ABCDEF+Arial").
pub fn strip_subset(name: &str) -> &str {
    let b = name.as_bytes();
    if b.len() > 7 && b[6] == b'+' && b[..6].iter().all(u8::is_ascii_uppercase) {
        &name[7..]
    } else {
        name
    }
}

/// "OpenSans" to "Open Sans": a space before a capital that follows a lower-case letter.
fn spaced(name: &str) -> String {
    let mut out = String::new();
    let mut prev_lower = false;
    for c in name.chars() {
        if c.is_ascii_uppercase() && prev_lower {
            out.push(' ');
        }
        prev_lower = c.is_ascii_lowercase();
        out.push(c);
    }
    out
}

const KNOWN_SANS: &str = "Arial, Helvetica, Liberation Sans, DejaVu Sans, sans-serif";
const KNOWN_SERIF: &str = "Times New Roman, Times, Liberation Serif, DejaVu Serif, serif";
const KNOWN_MONO: &str = "Courier New, Courier, Liberation Mono, DejaVu Sans Mono, monospace";

/// A family list for a PDF font, best guess first: the font's own name, the usual stand-ins for the
/// common ones, then a generic family chosen from what the font says about itself. The first
/// installed one is used (see `oxi_text::TextStyle::family`).
pub fn family_chain(postscript: Option<&str>, serif: bool, mono: bool) -> String {
    let generic = if mono {
        "monospace"
    } else if serif {
        "serif"
    } else {
        "sans-serif"
    };
    let Some(ps) = postscript.map(strip_subset).filter(|n| !n.is_empty()) else {
        // Type 1 fonts (the standard 14 among them) give no name; most of them are Helvetica
        // or Courier, so those are the stand-ins unless the glyphs say serif.
        return match generic {
            "monospace" => KNOWN_MONO,
            "serif" => KNOWN_SERIF,
            _ => KNOWN_SANS,
        }
        .to_string();
    };
    // "Arial-BoldMT" and "Arial,Bold" both name the family Arial.
    let family = ps.split(['-', ',']).next().unwrap_or(ps);
    let lower = family.to_ascii_lowercase();
    let known =
        if lower.contains("arial") || lower.contains("helvetica") || lower == "liberationsans" {
            Some(KNOWN_SANS)
        } else if lower.starts_with("times") || lower == "liberationserif" {
            Some(KNOWN_SERIF)
        } else if lower.starts_with("courier") || lower == "liberationmono" {
            Some(KNOWN_MONO)
        } else {
            None
        };
    match known {
        Some(list) => list.to_string(),
        // A name with anything but letters, digits and spaces is not worth quoting; the generic
        // family follows it anyway.
        None if family.chars().all(|c| c.is_ascii_alphanumeric()) => {
            format!("{}, {generic}", spaced(family))
        }
        None => generic.to_string(),
    }
}

/// One glyph of a run, placed on the page.
#[derive(Clone, Copy, Debug)]
pub struct Placed {
    /// Where its origin (left end of the baseline) is, in page pixels.
    pub origin: Point,
    /// How far it advances, as a fraction of the font size.
    pub advance: f64,
}

/// A run of upright text on a straight baseline.
#[derive(Clone, Copy, Debug)]
pub struct Baseline {
    /// Unit vector along the baseline.
    pub dir: Vec2,
    pub angle: f64,
    /// The font size in page pixels.
    pub size: f64,
}

/// The baseline direction and font size from the transform that places a glyph (outlines are
/// 1000 units to the em), or `None` for text that is mirrored, skewed or stretched unevenly.
pub fn baseline_of(glyph_to_page: Affine) -> Option<Baseline> {
    let [a, b, c, d, _, _] = glyph_to_page.as_coeffs();
    let em = Vec2::new(a, b) * 1000.0;
    let up = Vec2::new(c, d) * 1000.0;
    let size = em.hypot();
    if !(size.is_finite() && size > 0.5) || up.hypot() < 1e-9 {
        return None;
    }
    // Upright text has its up axis a quarter turn anticlockwise from the baseline on the page
    // (y points down there), which makes the determinant negative.
    if a * d - b * c >= 0.0 {
        return None;
    }
    let square = (em.dot(up) / (size * up.hypot())).abs() < 0.02;
    let even = (up.hypot() / size - 1.0).abs() < 0.02;
    (square && even).then(|| Baseline {
        dir: em / size,
        angle: b.atan2(a),
        size,
    })
}

/// How far `p` is from the baseline line through `origin`, measured across it.
pub fn across(base: &Baseline, origin: Point, p: Point) -> f64 {
    let d = p - origin;
    d.x * -base.dir.y + d.y * base.dir.x
}

/// How far along the baseline `p` is from `origin`.
pub fn along(base: &Baseline, origin: Point, p: Point) -> f64 {
    (p - origin).dot(base.dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subset_prefixes_come_off() {
        assert_eq!(strip_subset("ABCDEF+Arial-BoldMT"), "Arial-BoldMT");
        assert_eq!(strip_subset("Arial"), "Arial");
        assert_eq!(strip_subset("abcdef+Arial"), "abcdef+Arial");
        assert_eq!(strip_subset("ABCDE+Arial"), "ABCDE+Arial");
    }

    #[test]
    fn the_common_fonts_get_their_usual_stand_ins() {
        assert!(family_chain(Some("ABCDEF+Arial-BoldMT"), false, false).starts_with("Arial, "));
        assert!(family_chain(Some("Helvetica"), false, false).contains("Liberation Sans"));
        assert!(family_chain(Some("TimesNewRomanPSMT"), true, false).ends_with("serif"));
        assert!(family_chain(Some("Courier"), false, true).ends_with("monospace"));
    }

    #[test]
    fn other_fonts_keep_their_name_then_a_generic_family() {
        assert_eq!(
            family_chain(Some("XYZABC+OpenSans-Regular"), false, false),
            "Open Sans, sans-serif"
        );
        assert_eq!(
            family_chain(Some("Garamond"), true, false),
            "Garamond, serif"
        );
        assert_eq!(family_chain(Some("Fira Code"), false, true), "monospace");
        // No name at all (Type 1 fonts): the standard stand-ins for what the glyphs suggest.
        assert!(family_chain(None, true, false).starts_with("Times New Roman"));
        assert!(family_chain(None, false, false).starts_with("Arial"));
        assert!(family_chain(Some(""), false, true).starts_with("Courier New"));
    }

    #[test]
    fn a_baseline_comes_from_an_upright_unmirrored_transform() {
        // 12 px text on a y-down page: the em runs right, the up axis points up the page.
        let t = Affine::new([0.012, 0.0, 0.0, -0.012, 100.0, 50.0]);
        let b = baseline_of(t).unwrap();
        assert!((b.size - 12.0).abs() < 1e-9 && b.dir.x > 0.999 && b.angle.abs() < 1e-9);
        // Turned a quarter anticlockwise: the baseline runs up the page.
        let t = Affine::rotate(-std::f64::consts::FRAC_PI_2) * t;
        let b = baseline_of(t).unwrap();
        assert!(
            (b.dir.y + 1.0).abs() < 1e-9 && (b.angle + std::f64::consts::FRAC_PI_2).abs() < 1e-9
        );
        // Mirrored, skewed or stretched text is not text.
        assert!(baseline_of(Affine::new([0.012, 0.0, 0.0, 0.012, 0.0, 0.0])).is_none());
        assert!(baseline_of(Affine::new([0.012, 0.0, 0.004, -0.012, 0.0, 0.0])).is_none());
        assert!(baseline_of(Affine::new([0.012, 0.0, 0.0, -0.006, 0.0, 0.0])).is_none());
    }

    #[test]
    fn along_and_across_are_measured_from_the_baseline() {
        let b = baseline_of(
            Affine::new([0.0, 0.01, 0.01, 0.0, 0.0, 0.0]) * Affine::scale_non_uniform(1.0, -1.0),
        );
        // Whatever that is, the helpers stay consistent with its direction.
        if let Some(b) = b {
            let o = Point::new(5.0, 5.0);
            let p = o + b.dir * 7.0;
            assert!((along(&b, o, p) - 7.0).abs() < 1e-9 && across(&b, o, p).abs() < 1e-9);
        }
        let b = baseline_of(Affine::new([0.01, 0.0, 0.0, -0.01, 0.0, 0.0])).unwrap();
        let o = Point::new(10.0, 10.0);
        assert!((along(&b, o, Point::new(14.0, 13.0)) - 4.0).abs() < 1e-9);
        assert!((across(&b, o, Point::new(14.0, 13.0)) - 3.0).abs() < 1e-9);
    }
}
