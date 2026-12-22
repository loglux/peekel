//! A formula laid out, as plain data for the caller to draw with its own means: glyphs of the math font at places, filled
//! rectangles (fraction bars, radical overbars, the border and background of `merror`, `menclose`'s sides), and the few other
//! shapes `menclose` draws (lines, an ellipse and a rounded box stroked, an arrow's head filled), in the order they are
//! painted. No renderer here.
//!
//! Units: em of the formula's font size (the size the caller laid it out at). x grows to the right from the formula's left
//! edge; y grows **down** from its baseline (as on a page), so a glyph above the baseline has a negative y.

use crate::font::GlyphId;
use crate::style::Rgb;

/// A glyph, its baseline's left end at (`x`, `y`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glyph {
    /// The glyph, in the font [`Glyph::font`] names.
    pub id: GlyphId,
    /// Which font: 0 for the math font the formula was laid out with; any other number is the caller's own key of a font it
    /// gave for characters the math font lacks ([`crate::font::MathFont::fallback`]).
    pub font: u16,
    /// Where its origin is, in em.
    pub x: f32,
    /// See [`Glyph::x`].
    pub y: f32,
    /// Its size, as a multiple of the formula's (a script's is smaller).
    pub scale: f32,
    /// Its colour (`mathcolor`); the caller's colour of text when `None`.
    pub colour: Option<Rgb>,
}

/// A filled rectangle, its top left corner at (`x`, `y`), in em.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rule {
    /// Left edge.
    pub x: f32,
    /// Top edge (y grows down).
    pub y: f32,
    /// Width, at least 0.
    pub width: f32,
    /// Height, at least 0.
    pub height: f32,
    /// Its colour; the caller's colour of text when `None`.
    pub colour: Option<Rgb>,
}

/// A shape whose outline is drawn (stroked) with a pen [`Stroke::thickness`] wide, centred on it; in em.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    /// A straight line from (`x1`, `y1`) to (`x2`, `y2`), its ends cut square at the points (SVG's butt cap).
    Line {
        /// Start.
        x1: f32,
        /// See `x1`.
        y1: f32,
        /// End.
        x2: f32,
        /// See `x2`.
        y2: f32,
    },
    /// An ellipse round (`cx`, `cy`) with radii `rx` and `ry`.
    Ellipse {
        /// Centre.
        cx: f32,
        /// See `cx`.
        cy: f32,
        /// Radius along x.
        rx: f32,
        /// Radius along y.
        ry: f32,
    },
    /// A rectangle with its corners rounded by `radius` (top left corner at (`x`, `y`)).
    RoundedBox {
        /// Left edge.
        x: f32,
        /// Top edge (y grows down).
        y: f32,
        /// Width, at least 0.
        width: f32,
        /// Height, at least 0.
        height: f32,
        /// The radius of the corners.
        radius: f32,
    },
}

/// A shape stroked (`menclose`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    /// What is drawn.
    pub shape: Shape,
    /// The pen's width, in em.
    pub thickness: f32,
    /// Its colour; the caller's colour of text when `None`.
    pub colour: Option<Rgb>,
}

/// A filled triangle (the head of `menclose`'s arrow), its corners in em.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Triangle {
    /// The three corners, (x, y).
    pub points: [(f32, f32); 3],
    /// Its colour; the caller's colour of text when `None`.
    pub colour: Option<Rgb>,
}

/// One thing painted.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// A glyph.
    Glyph(Glyph),
    /// A rectangle.
    Rule(Rule),
    /// A shape stroked (boxed: rarer and larger than a glyph, it would make every item larger).
    Stroke(Box<Stroke>),
    /// A triangle filled (boxed, as a stroke).
    Triangle(Box<Triangle>),
}

impl Item {
    /// The item moved by (`dx`, `dy`).
    pub(crate) fn moved(self, dx: f32, dy: f32) -> Self {
        match self {
            Self::Glyph(g) => Self::Glyph(Glyph {
                x: g.x + dx,
                y: g.y + dy,
                ..g
            }),
            Self::Rule(r) => Self::Rule(Rule {
                x: r.x + dx,
                y: r.y + dy,
                ..r
            }),
            Self::Stroke(s) => Self::Stroke(Box::new(Stroke {
                shape: match s.shape {
                    Shape::Line { x1, y1, x2, y2 } => Shape::Line {
                        x1: x1 + dx,
                        y1: y1 + dy,
                        x2: x2 + dx,
                        y2: y2 + dy,
                    },
                    Shape::Ellipse { cx, cy, rx, ry } => Shape::Ellipse {
                        cx: cx + dx,
                        cy: cy + dy,
                        rx,
                        ry,
                    },
                    Shape::RoundedBox {
                        x,
                        y,
                        width,
                        height,
                        radius,
                    } => Shape::RoundedBox {
                        x: x + dx,
                        y: y + dy,
                        width,
                        height,
                        radius,
                    },
                },
                ..*s
            })),
            Self::Triangle(t) => Self::Triangle(Box::new(Triangle {
                points: t.points.map(|(x, y)| (x + dx, y + dy)),
                ..*t
            })),
        }
    }

    /// Where the item starts along x: a glyph's origin, a rectangle's or a shape's left edge (a stroke's pen left out).
    pub fn x(&self) -> f32 {
        match self {
            Self::Glyph(g) => g.x,
            Self::Rule(r) => r.x,
            Self::Stroke(s) => s.shape.left_right().0,
            Self::Triangle(t) => t.points.iter().map(|p| p.0).fold(f32::INFINITY, f32::min),
        }
    }

    /// The right edge of the ink of an item that is not a glyph (whose ink box only the font knows), its pen included.
    pub fn right(&self) -> Option<f32> {
        match self {
            Self::Glyph(_) => None,
            Self::Rule(r) => Some(r.x + r.width),
            Self::Stroke(s) => Some(s.shape.left_right().1 + s.thickness / 2.0),
            Self::Triangle(t) => Some(t.points.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max)),
        }
    }
}

impl Shape {
    /// The left and right ends of the shape along x (the pen left out).
    pub fn left_right(&self) -> (f32, f32) {
        match *self {
            Self::Line { x1, x2, .. } => (x1.min(x2), x1.max(x2)),
            Self::Ellipse { cx, rx, .. } => (cx - rx.abs(), cx + rx.abs()),
            Self::RoundedBox { x, width, .. } => (x, x + width.max(0.0)),
        }
    }
}

/// A formula laid out: its box (width, and how far it reaches above and below its baseline, which sits on the baseline of the
/// line of text it is in) and what is painted in it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawing {
    /// Width, in em.
    pub width: f32,
    /// Height above the baseline, in em.
    pub ascent: f32,
    /// Depth below the baseline, in em.
    pub descent: f32,
    /// What is painted, in order.
    pub items: Vec<Item>,
    /// How its stretchy glyphs were made.
    pub stretches: Stretches,
}

/// How many stretchy glyphs of a formula were made each way, and the glyphs their assemblies drew (for measurements:
/// math/docs/stretchy.md).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stretches {
    /// Glyphs left at their own size (large enough already, or no larger one in the font).
    pub base: usize,
    /// Glyphs drawn as a size variant.
    pub variants: usize,
    /// Glyphs drawn as an assembly.
    pub assemblies: usize,
    /// The glyphs those assemblies drew.
    pub assembly_glyphs: usize,
    /// The glyphs of the largest of them.
    pub largest_assembly: usize,
    /// Assemblies cut at [`crate::limits::MAX_ASSEMBLY_GLYPHS`] (drawn shorter than asked).
    pub cut: usize,
}

impl Drawing {
    /// How many glyphs it draws.
    pub fn glyphs(&self) -> usize {
        self.items.iter().filter(|i| matches!(i, Item::Glyph(_))).count()
    }
}
