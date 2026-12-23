//! The short forms used on the wire: colours as "#rrggbb", paths as SVG path data.

use oxi_doc::kurbo::{Affine, BezPath, Point};
use oxi_doc::{GradientStop, Paint};
use serde_json::{json, Value};

use crate::fields::Fields;

const MAX_PATH_DATA: usize = 4_000_000;
const MAX_STOPS: usize = 256;

/// Three decimals are finer than anything visible and keep replies short.
pub(crate) fn round(x: f64) -> f64 {
    let r = (x * 1000.0).round() / 1000.0;
    if r == 0.0 {
        0.0
    } else {
        r
    }
}

pub(crate) fn hex([r, g, b, a]: [u8; 4]) -> String {
    if a == 255 {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
    }
}

pub(crate) fn color(v: &Value) -> Result<[u8; 4], String> {
    let bad = || format!("{v} is not a colour (\"#rrggbb\" or \"#rrggbbaa\")");
    let digits = v
        .as_str()
        .and_then(|s| s.strip_prefix('#'))
        .ok_or_else(bad)?;
    if !matches!(digits.len(), 6 | 8) || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad());
    }
    let mut out = [255; 4];
    for (i, c) in out.iter_mut().enumerate().take(digits.len() / 2) {
        *c = u8::from_str_radix(&digits[i * 2..i * 2 + 2], 16).map_err(|_| bad())?;
    }
    Ok(out)
}

fn point(v: Option<Value>, name: &str) -> Result<Point, String> {
    match v.as_ref().and_then(Value::as_array).map(Vec::as_slice) {
        Some([x, y]) => x.as_f64().zip(y.as_f64()).map(|(x, y)| Point::new(x, y)),
        _ => None,
    }
    .ok_or_else(|| format!("a gradient needs \"{name}\": [x, y]"))
}

pub(crate) fn affine(v: &Value) -> Result<Affine, String> {
    let c: Option<Vec<f64>> = v
        .as_array()
        .and_then(|a| a.iter().map(Value::as_f64).collect());
    match c.as_deref() {
        Some(&[a, b, c, d, e, f]) => Ok(Affine::new([a, b, c, d, e, f])),
        _ => Err("a transform is six numbers".into()),
    }
}

/// A colour, or a gradient object.
pub(crate) fn paint(v: Value) -> Result<Paint, String> {
    if v.is_string() {
        return color(&v).map(Paint::Solid);
    }
    let mut f = Fields::new(v, "a gradient")?;
    let kind = f.string("type")?.unwrap_or_default();
    let stops = f.array("stops")?.ok_or("a gradient needs \"stops\"")?;
    if !(1..=MAX_STOPS).contains(&stops.len()) {
        return Err(format!("a gradient has 1 to {MAX_STOPS} stops"));
    }
    let stops = stops
        .iter()
        .map(|s| match s.as_array().map(Vec::as_slice) {
            Some([offset, c]) => Ok(GradientStop {
                offset: offset
                    .as_f64()
                    .filter(|o| (0.0..=1.0).contains(o))
                    .ok_or("a stop's offset is 0 to 1")? as f32,
                color: color(c)?,
            }),
            _ => Err("a stop is [offset, colour]".to_string()),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let transform = match f.take("transform") {
        Some(v) => affine(&v)?,
        None => Affine::IDENTITY,
    };
    let paint = match kind.as_str() {
        "linear" => Paint::Linear {
            p0: point(f.take("from"), "from")?,
            p1: point(f.take("to"), "to")?,
            transform,
            stops,
        },
        "radial" => Paint::Radial {
            center: point(f.take("center"), "center")?,
            radius: f
                .size("radius")?
                .ok_or("a radial gradient needs \"radius\"")?,
            transform,
            stops,
        },
        _ => return Err("a gradient's \"type\" is \"linear\" or \"radial\"".into()),
    };
    f.finish()?;
    Ok(paint)
}

pub(crate) fn paint_value(p: &Paint) -> Value {
    let xy = |p: Point| json!([round(p.x), round(p.y)]);
    let stops = |s: &[GradientStop]| -> Vec<Value> {
        s.iter()
            .map(|s| json!([round(f64::from(s.offset)), hex(s.color)]))
            .collect()
    };
    let (mut v, transform) = match p {
        Paint::Solid(c) => return json!(hex(*c)),
        Paint::Linear {
            p0,
            p1,
            transform,
            stops: s,
        } => (
            json!({"type": "linear", "from": xy(*p0), "to": xy(*p1), "stops": stops(s)}),
            transform,
        ),
        Paint::Radial {
            center,
            radius,
            transform,
            stops: s,
        } => (
            json!({"type": "radial", "center": xy(*center), "radius": round(*radius), "stops": stops(s)}),
            transform,
        ),
    };
    if *transform != Affine::IDENTITY {
        v["transform"] = json!(transform.as_coeffs());
    }
    v
}

/// SVG path data, as in the `d` attribute.
pub(crate) fn path(d: &str) -> Result<BezPath, String> {
    if d.len() > MAX_PATH_DATA {
        return Err("the path data is too long".into());
    }
    let p = BezPath::from_svg(d).map_err(|e| format!("bad path data: {e}"))?;
    if p.elements().is_empty() {
        return Err("the path is empty".into());
    }
    let b = p.control_box();
    if ![b.x0, b.y0, b.x1, b.y1]
        .iter()
        .all(|x| x.is_finite() && x.abs() <= 1e7)
    {
        return Err("the path reaches too far".into());
    }
    Ok(p)
}
