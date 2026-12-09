//! PEEKEL: the appearance of an annotation that has none of its own (no `/AP`), made from its dictionary, as PDFium, pdf.js and
//! Windows' renderer make it: squares, circles, ink, lines, polygons and polylines. Such annotations were drawn as nothing
//! (pdf.js's annotation-square-circle-without-appearance.pdf and annotation-ink-without-appearance.pdf, both written by Okular).
//! The appearance is a content stream in the page's space, interpreted as the page's own.

use hayro_syntax::object::{Array, Dict, Name};
use std::fmt::Write;

/// The content stream that draws `annot`, or `None` for a kind not made here or one with nothing to draw.
pub(crate) fn default_appearance(annot: &Dict<'_>) -> Option<Vec<u8>> {
    let kind = annot.get::<Name<'_>>(b"Subtype")?;
    let stroke = colour(annot.get::<Array<'_>>(b"C"));
    let fill = colour(annot.get::<Array<'_>>(b"IC"));
    let border = annot.get::<Dict<'_>>(b"BS");
    let width = border
        .as_ref()
        .and_then(|b| b.get::<f32>(b"W"))
        .or_else(|| {
            let border = numbers(annot.get::<Array<'_>>(b"Border")?);
            border.get(2).copied()
        })
        .unwrap_or(1.0)
        .max(0.0);
    let stroke = stroke.filter(|_| width > 0.0);
    let dash = border
        .as_ref()
        .filter(|b| b.get::<Name<'_>>(b"S").is_some_and(|s| &*s == b"D"))
        .map(|b| b.get::<Array<'_>>(b"D").map(numbers).unwrap_or_else(|| vec![3.0]));

    let mut ops = String::new();
    let _ = write!(ops, "{width} w ");
    if let Some(dash) = &dash {
        let dash: Vec<String> = dash.iter().map(|d| d.to_string()).collect();
        let _ = write!(ops, "[{}] 0 d ", dash.join(" "));
    }
    if let Some(c) = &stroke {
        let _ = write!(ops, "{} ", set_colour(c, true));
    }
    if let Some(c) = &fill {
        let _ = write!(ops, "{} ", set_colour(c, false));
    }

    let closed_paint = match (stroke.is_some(), fill.is_some()) {
        (true, true) => "B",
        (true, false) => "S",
        (false, true) => "f",
        (false, false) => return None,
    };

    match &*kind {
        b"Square" | b"Circle" => {
            let rect = numbers(annot.get::<Array<'_>>(b"Rect")?);
            let [x0, y0, x1, y1] = <[f32; 4]>::try_from(rect.get(..4)?).ok()?;
            // the rectangle less `RD` (the space between it and the shape), less half the border
            let rd = annot.get::<Array<'_>>(b"RD").map(numbers).unwrap_or_default();
            let inset = |i: usize| rd.get(i).copied().unwrap_or(0.0) + width / 2.0;
            let (left, right) = (x0.min(x1) + inset(0), x0.max(x1) - inset(2));
            let (bottom, top) = (y0.min(y1) + inset(3), y0.max(y1) - inset(1));
            if right <= left || top <= bottom {
                return None;
            }
            if &*kind == b"Square" {
                let _ = write!(ops, "{left} {bottom} {} {} re ", right - left, top - bottom);
            } else {
                ellipse(&mut ops, left, bottom, right, top);
            }
            ops.push_str(closed_paint);
        }
        b"Ink" => {
            stroke.as_ref()?;
            ops.push_str("1 J 1 j ");
            let lists = annot.get::<Array<'_>>(b"InkList")?;
            for list in lists.iter::<Array<'_>>() {
                polyline(&mut ops, &numbers(list), false);
            }
            ops.push('S');
        }
        b"Line" => {
            stroke.as_ref()?;
            polyline(&mut ops, &numbers(annot.get::<Array<'_>>(b"L")?), false);
            ops.push('S');
        }
        b"Polygon" => {
            polyline(&mut ops, &numbers(annot.get::<Array<'_>>(b"Vertices")?), true);
            ops.push_str(closed_paint);
        }
        b"PolyLine" => {
            stroke.as_ref()?;
            polyline(&mut ops, &numbers(annot.get::<Array<'_>>(b"Vertices")?), false);
            ops.push('S');
        }
        _ => return None,
    }
    ops.push('\n');
    Some(ops.into_bytes())
}

fn numbers(array: Array<'_>) -> Vec<f32> {
    array.iter::<f32>().filter(|n| n.is_finite()).collect()
}

/// A colour of 1, 3 or 4 components (gray, RGB, CMYK); an empty array is no colour.
fn colour(array: Option<Array<'_>>) -> Option<Vec<f32>> {
    let c = numbers(array?);
    matches!(c.len(), 1 | 3 | 4).then_some(c)
}

fn set_colour(c: &[f32], stroke: bool) -> String {
    let c: Vec<f32> = c.iter().map(|v| v.clamp(0.0, 1.0)).collect();
    let op = match (c.len(), stroke) {
        (1, true) => "G",
        (1, false) => "g",
        (3, true) => "RG",
        (3, false) => "rg",
        (_, true) => "K",
        (_, false) => "k",
    };
    let c: Vec<String> = c.iter().map(|v| v.to_string()).collect();
    format!("{} {op}", c.join(" "))
}

fn polyline(ops: &mut String, points: &[f32], close: bool) {
    for (i, p) in points.chunks_exact(2).enumerate() {
        let _ = write!(ops, "{} {} {} ", p[0], p[1], if i == 0 { "m" } else { "l" });
    }
    if close && points.len() >= 4 {
        ops.push_str("h ");
    }
}

/// An ellipse in the box given, by four Bézier quarters.
fn ellipse(ops: &mut String, left: f32, bottom: f32, right: f32, top: f32) {
    const K: f32 = 0.552_284_8;
    let (cx, cy) = ((left + right) / 2.0, (bottom + top) / 2.0);
    let (rx, ry) = ((right - left) / 2.0, (top - bottom) / 2.0);
    let (kx, ky) = (rx * K, ry * K);
    let _ = write!(
        ops,
        "{} {cy} m {} {} {} {} {cx} {} c {} {} {} {} {} {cy} c {} {} {} {} {cx} {} c {} {} {} {} {} {cy} c h ",
        cx + rx,
        cx + rx, cy + ky, cx + kx, cy + ry, cy + ry,
        cx - kx, cy + ry, cx - rx, cy + ky, cx - rx,
        cx - rx, cy - ky, cx - kx, cy - ry, cy - ry,
        cx + kx, cy - ry, cx + rx, cy - ky, cx + rx,
    );
}
