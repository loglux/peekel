//! `mpadded` (MathML Core 3.3.6, with MathML 3's legacy lengths) and `merror` (3.3.5: a row in a border of one red pixel on
//! light yellow).
//!
//! MathML 3 (3.3.6.2) reads `mpadded`'s attributes otherwise than Core: a sign makes a value an increment of the content's
//! dimension (`width="+2em"`), a pseudo-unit a multiple of one (`0.5height`), a percentage a part of the same dimension. Core
//! takes `+2em` as `2em` and ignores the rest. EPUB's books are MathML 3, so its reading is kept here (math/docs/layout.md);
//! a plain length means the same in both.

use super::{Laid, Layout, LayoutError, Stretch};
use crate::output::drawing::{Item, Rule};
use crate::read::{Attr, Length, NodeId, Unit};
use crate::style::Style;

/// The colours of `merror` (A: `merror { border: 1px solid red; background-color: lightYellow }`).
const ERROR_BORDER: [u8; 3] = [255, 0, 0];
const ERROR_BACKGROUND: [u8; 3] = [255, 255, 224];

impl Layout<'_> {
    /// An attribute of `mpadded` as a dimension in em, `own` being the inner box's value of the same dimension; `None` when
    /// absent or not valid.
    fn padded_length(&self, length: Option<Length>, own: f32, inner: &Laid, scale: f32) -> Option<f32> {
        let l = length?;
        let v = l.value;
        let value = match l.unit {
            Unit::Width => v * inner.width,
            Unit::Height => v * inner.ascent,
            Unit::Depth => v * inner.descent,
            Unit::Percent => v / 100.0 * own,
            Unit::Multiple => v * own,
            _ => self.length(l, scale)?,
        };
        // a signed value is an increment of the dimension (MathML 3), the sign already in `value`
        Some(if l.signed { own + value } else { value })
    }

    /// Lays out `mpadded` `id` (3.3.6.2): its children as a row (the inner box), in a box of the requested width, height and
    /// depth, the inner box moved right by `lspace` and up by `voffset`.
    pub fn padded(&mut self, id: NodeId, style: &Style, stretch: Option<Stretch>) -> Result<Laid, LayoutError> {
        let inner = self.row_in(id, style, stretch)?;
        let attrs = &self.get(id).attrs;
        let get = |attr| attrs.length(attr);
        let s = style.scale;
        let width = self
            .padded_length(get(Attr::Width), inner.width, &inner, s)
            .unwrap_or(inner.width);
        let height = self
            .padded_length(get(Attr::Height), inner.ascent, &inner, s)
            .unwrap_or(inner.ascent)
            .max(0.0);
        // 3.3.6.1 says "the requested depth is the inner line-ascent" when depth is absent: a slip of the text for
        // line-descent (the same paragraph for height says line-ascent; Chromium takes the descent)
        let depth = self
            .padded_length(get(Attr::Depth), inner.descent, &inner, s)
            .unwrap_or(inner.descent)
            .max(0.0);
        let lspace = self
            .padded_length(get(Attr::LSpace), 0.0, &inner, s)
            .unwrap_or(0.0)
            .max(0.0);
        let voffset = self.padded_length(get(Attr::VOffset), 0.0, &inner, s).unwrap_or(0.0);
        let mut laid = Laid::sized(width, height, depth);
        laid.put(inner, lspace, voffset);
        Ok(laid)
    }

    /// Lays out `merror` `id`: a row inside a border of one pixel, on its background.
    pub fn error(&mut self, id: NodeId, style: &Style, stretch: Option<Stretch>) -> Result<Laid, LayoutError> {
        let inner = self.row_in(id, style, stretch)?;
        let px = self.pixel();
        let (width, ascent, descent) = (inner.width + 2.0 * px, inner.ascent + px, inner.descent + px);
        let mut laid = Laid::sized(width, ascent, descent);
        if !style.hidden {
            let rect = |x: f32, y: f32, w: f32, h: f32, colour| {
                Item::Rule(Rule {
                    x,
                    y,
                    width: w.max(0.0),
                    height: h.max(0.0),
                    colour: Some(colour),
                })
            };
            let height = ascent + descent;
            laid.items.push(rect(0.0, -ascent, width, height, ERROR_BACKGROUND));
            laid.put(inner, px, 0.0);
            laid.items.push(rect(0.0, -ascent, width, px, ERROR_BORDER));
            laid.items.push(rect(0.0, descent - px, width, px, ERROR_BORDER));
            laid.items.push(rect(0.0, -ascent, px, height, ERROR_BORDER));
            laid.items.push(rect(width - px, -ascent, px, height, ERROR_BORDER));
        }
        Ok(laid)
    }
}
