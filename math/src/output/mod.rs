//! Output: what the caller draws, with no renderer here.
//!
//! - [`drawing`]: a formula laid out ([`crate::layout`]) as positioned glyphs of the math font and filled rectangles (fraction
//!   bars, radical overbars), in em of the formula's size, with its width, ascent and descent so that it sits in a line of text.
//! - [`linear`]: a formula as a line of text with raised and lowered pieces, for a caller that sets text: shown for a formula the
//!   layout cannot lay out yet (math/ARCHITECTURE.md, "Plan") or within the limits, and when there is no math font.

pub mod drawing;
pub mod linear;
