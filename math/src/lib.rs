//! MathML for Peekel: formulas read, laid out and handed over as positioned glyphs, by our own code, to MathML Core with the
//! MathML 3 legacy that EPUB books carry.
//!
//! Three layers, each a module, each knowing nothing of the one after it:
//! - [`read`]: MathML 3, 4 or Core markup, given as events, into a MathML Core tree within the limits of [`limits`]; the
//!   legacy markup Core dropped rewritten on the way ([`read::legacy`]).
//! - [`layout`]: the tree and the math font ([`font::MathFont`], its MATH table) into a [`Drawing`], with the style MathML
//!   Core computes ([`style`]), the operator dictionary ([`operator`]) and `mathvariant` as characters ([`variant`]).
//! - [`output`]: what the caller draws: positioned glyphs and rules ([`output::drawing`]), or the linear text of a formula
//!   ([`output::linear`]) for one the layout cannot lay out, with no renderer of its own.
//!
//! The crate depends on no other: no XML library (the caller walks its own tree and sends events), no font library (the caller
//! reads its font and answers [`font::MathFont`]), nothing of the program that uses it. math/ARCHITECTURE.md has the authorities (which specification
//! decides what), what is taken from where and under which licence, and the plan.
//!
//! The rules here are those of a reader of files that may be made to hurt, enforced by the attributes below: safe code only; no
//! `unwrap`, `expect`, `panic!`, `todo!`, `unimplemented!`, `unreachable!` or indexing that can panic outside tests (slices are
//! read with `get`); every size the markup controls bounded ([`limits`]) before anything is built on it; errors are values
//! ([`read::ReadError`]); every public item documented.

#![forbid(unsafe_code)]
#![deny(
    missing_docs,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]
#![cfg_attr(
    test,
    allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)
)]

pub mod font;
pub mod layout;
pub mod limits;
pub mod operator;
pub mod output;
pub mod read;
pub mod style;
#[cfg(test)]
mod test_markup;
pub mod variant;

pub use font::{GlyphId, MathFont};
pub use layout::{LayoutError, layout};
pub use output::drawing::Drawing;
pub use output::linear::{Look, Piece, Position, linear};
pub use read::{Math, ReadError, Reader};
