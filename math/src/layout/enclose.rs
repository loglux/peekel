//! `menclose` (MathML 3, 3.3.9; MathML 4, 3.3.9; not in MathML Core, which lays it out as `mrow`): its content as a row, with
//! the notations of its `notation` attribute drawn round it.
//!
//! MathML 3 and 4 name the notations and leave their sizes to the renderer ("paddings on each side of 0.4em in the horizontal
//! direction and .5ex in the vertical direction seem to work well", MathML 4). The sizes here are those of the **MathML in
//! HTML5 Implementation Note** (W3C Math Community Group, editor's draft of October 2017, 3.3.9 "Enclose Expression Inside
//! Notation `<menclose>`"), in TeX's way: ξ8 is the default rule thickness, taken as the font's OverbarRuleThickness, and 3ξ8
//! the gap. Each notation is laid out as if the others were not there and the box is the union of theirs (MathML 4: "they
//! should not nest one inside of the other"). math/docs/menclose.md has the numbers, the choices the note leaves open and the
//! notations not drawn.

use super::radical::Bar;
use super::{Laid, Layout, LayoutError};
use crate::output::drawing::{Item, Rule, Shape, Stroke, Triangle};
use crate::read::{Attr, NodeId};
use crate::style::Style;

/// A notation of `menclose` that is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Notation {
    Left,
    Right,
    Top,
    Bottom,
    RoundedBox,
    Circle,
    HorizontalStrike,
    VerticalStrike,
    UpDiagonalStrike,
    DownDiagonalStrike,
    UpDiagonalArrow,
    PhasorAngle,
    LongDiv,
    Radical,
}

/// The notations an attribute names, each once, in the order drawn: `box`, `actuarial` and `madruwb` as the sides they are
/// (the note: "left right top bottom", "right top", "right bottom"), `northeastarrow` (MathML 4's name) as `updiagonalarrow`
/// (MathML 3's); compared ASCII case-insensitively (MathML 4); an unknown name ignored, as both allow. No attribute, or an
/// empty one, names none: MathML 4 changed the default from MathML 3's `longdiv` to drawing nothing.
pub(crate) fn notations(value: Option<&str>) -> Vec<Notation> {
    use Notation as N;
    let mut found = Vec::new();
    for word in value.unwrap_or("").split_ascii_whitespace() {
        let word = word.to_ascii_lowercase();
        let named: &[Notation] = match word.as_str() {
            "box" => &[N::Left, N::Right, N::Top, N::Bottom],
            "left" => &[N::Left],
            "right" => &[N::Right],
            "top" => &[N::Top],
            "bottom" => &[N::Bottom],
            "actuarial" => &[N::Right, N::Top],
            "madruwb" => &[N::Right, N::Bottom],
            "roundedbox" => &[N::RoundedBox],
            "circle" => &[N::Circle],
            "horizontalstrike" => &[N::HorizontalStrike],
            "verticalstrike" => &[N::VerticalStrike],
            "updiagonalstrike" => &[N::UpDiagonalStrike],
            "downdiagonalstrike" => &[N::DownDiagonalStrike],
            "updiagonalarrow" | "northeastarrow" => &[N::UpDiagonalArrow],
            "phasorangle" => &[N::PhasorAngle],
            "longdiv" => &[N::LongDiv],
            "radical" => &[N::Radical],
            _ => &[],
        };
        for n in named {
            if !found.contains(n) {
                found.push(*n);
            }
        }
    }
    found
}

/// What the notations need round the content: room before it, after it, the height and depth of the whole, and what they
/// paint, placed from the content's left edge on its baseline (y down).
struct Round {
    before: f32,
    after: f32,
    ascent: f32,
    descent: f32,
    items: Vec<Item>,
}

impl Round {
    /// Room for a shape that reaches from `left` to `right` and from `top` to `bottom` (y up, from the content's origin), and
    /// `space` beyond it on every side; `width` is the content's.
    fn reach(&mut self, (left, right, top, bottom): (f32, f32, f32, f32), width: f32, space: f32) {
        self.before = self.before.max(space - left);
        self.after = self.after.max(right + space - width);
        self.ascent = self.ascent.max(top + space);
        self.descent = self.descent.max(space - bottom);
    }
}

impl Layout<'_> {
    /// Lays out `menclose` `id`: its children as a row, round it what its `notation` names.
    pub fn enclose(&mut self, id: NodeId, style: &Style) -> Result<Laid, LayoutError> {
        let content = self.row(id, style)?;
        let notations = notations(self.get(id).attrs.text(Attr::Notation));
        if notations.is_empty() {
            return Ok(content);
        }
        let c = self.constants;
        let s = style.scale;
        // ξ8, the note's default rule thickness ("we actually let ξ8 be OverbarRuleThickness")
        let t = c.overbar_rule_thickness * s;
        let (w, a, d) = (content.width, content.ascent, content.descent);
        let colour = style.colour;
        let mut round = Round {
            before: 0.0,
            after: 0.0,
            ascent: a,
            descent: d,
            items: Vec::new(),
        };
        // a rectangle from x0 to x1 and from y0 up to y1 (y up)
        let rule = |x0: f32, x1: f32, y0: f32, y1: f32| {
            Item::Rule(Rule {
                x: x0.min(x1),
                y: -y0.max(y1),
                width: (x1 - x0).abs(),
                height: (y1 - y0).abs(),
                colour,
            })
        };
        let line = |x1: f32, y1: f32, x2: f32, y2: f32| {
            Item::Stroke(Box::new(Stroke {
                shape: Shape::Line {
                    x1,
                    y1: -y1,
                    x2,
                    y2: -y2,
                },
                thickness: t,
                colour,
            }))
        };
        // the sides' bars reach past the content by the gaps and rules of the over- and underbar (the note's "left")
        let over = a + c.overbar_vertical_gap * s;
        let under = d + c.underbar_vertical_gap * s;
        let over_rule = c.overbar_rule_thickness * s;
        let under_rule = c.underbar_rule_thickness * s;
        for notation in notations {
            match notation {
                // a bar ξ8 thick, 3ξ8 from the content, ξ8 of room beyond it
                Notation::Left | Notation::Right => {
                    let x = if notation == Notation::Left {
                        -4.0 * t
                    } else {
                        w + 3.0 * t
                    };
                    let (top, bottom) = (over + over_rule, -(under + under_rule));
                    round.items.push(rule(x, x + t, bottom, top));
                    round.reach((x, x + t, top, bottom), w, 0.0);
                    round.before = round.before.max(if notation == Notation::Left { 5.0 * t } else { 0.0 });
                    round.after = round.after.max(if notation == Notation::Right { 5.0 * t } else { 0.0 });
                }
                // the overbar, 4ξ8 longer than the content each side, OverbarExtraAscender above it
                Notation::Top => {
                    round.items.push(rule(-4.0 * t, w + 4.0 * t, over, over + over_rule));
                    round.reach((-4.0 * t, w + 4.0 * t, over + over_rule, -d), w, 0.0);
                    round.ascent = round.ascent.max(over + over_rule + c.overbar_extra_ascender * s);
                }
                Notation::Bottom => {
                    round
                        .items
                        .push(rule(-4.0 * t, w + 4.0 * t, -under, -(under + under_rule)));
                    round.reach((-4.0 * t, w + 4.0 * t, a, -(under + under_rule)), w, 0.0);
                    round.descent = round.descent.max(under + under_rule + c.underbar_extra_descender * s);
                }
                // the box 7ξ8/2 out from the content, corners of 3ξ8, a pen of ξ8; ξ8 of room beyond its ink
                Notation::RoundedBox => {
                    let out = 3.5 * t;
                    round.items.push(Item::Stroke(Box::new(Stroke {
                        shape: Shape::RoundedBox {
                            x: -out,
                            y: -(a + out),
                            width: w + 2.0 * out,
                            height: a + d + 2.0 * out,
                            radius: 3.0 * t,
                        },
                        thickness: t,
                        colour,
                    })));
                    let pen = out + t / 2.0;
                    round.reach((-pen, w + pen, a + pen, -(d + pen)), w, t);
                }
                // an ellipse through the corners of the content's box (radii √2/2 of its width and height), a pen of ξ8
                Notation::Circle => {
                    let (rx, ry) = (
                        w * std::f32::consts::FRAC_1_SQRT_2,
                        (a + d) * std::f32::consts::FRAC_1_SQRT_2,
                    );
                    let (cx, cy) = (w / 2.0, (a - d) / 2.0);
                    round.items.push(Item::Stroke(Box::new(Stroke {
                        shape: Shape::Ellipse { cx, cy: -cy, rx, ry },
                        thickness: t,
                        colour,
                    })));
                    let pen = t / 2.0;
                    round.reach((cx - rx - pen, cx + rx + pen, cy + ry + pen, cy - ry - pen), w, t);
                }
                // strikes over the content, ξ8 thick; the box grows by ξ8/2 for the diagonal ones' ends
                Notation::HorizontalStrike => {
                    round
                        .items
                        .push(rule(0.0, w, (a - d) / 2.0 - t / 2.0, (a - d) / 2.0 + t / 2.0))
                }
                Notation::VerticalStrike => round.items.push(rule(w / 2.0 - t / 2.0, w / 2.0 + t / 2.0, -d, a)),
                Notation::UpDiagonalStrike | Notation::DownDiagonalStrike => {
                    let item = if notation == Notation::UpDiagonalStrike {
                        line(0.0, -d, w, a)
                    } else {
                        line(0.0, a, w, -d)
                    };
                    round.items.push(item);
                    round.reach((0.0, w, a, -d), w, t / 2.0);
                }
                Notation::UpDiagonalArrow => arrow(&mut round, (w, a, d), t, colour),
                Notation::PhasorAngle => {
                    // an angle sign: a line under the content 3ξ8 below it, and one rising from its left end to 3ξ8 above
                    // the content, as steep as two up for one across, ending 3ξ8 before it
                    let gap = 3.0 * t;
                    let (top, bottom) = (a + gap, -(d + gap));
                    let start = -gap - (top - bottom) / 2.0;
                    round.items.push(line(start - t / 2.0, bottom, w + gap, bottom));
                    round.items.push(line(start, bottom, -gap, top));
                    round.reach((start - t / 2.0, w + gap, top, bottom - t / 2.0), w, t);
                }
                Notation::LongDiv | Notation::Radical => {
                    // laid out round a box of the content's size, then put where the content is
                    let mut stand_in = Laid::sized(w, a, d);
                    stand_in.ink_ascent = content.ink_ascent;
                    stand_in.ink_descent = content.ink_descent;
                    let laid = if notation == Notation::Radical {
                        self.radical(stand_in, style)?
                    } else {
                        // the note: drawn as msqrt with U+0029 for the radical sign, a rule of ξ8, a gap of 3ξ8, ξ8 above
                        let bar = Bar {
                            gap: 3.0 * t,
                            rule: t,
                            extra: t,
                        };
                        self.radical_with(')', bar, stand_in, style)?
                    };
                    let sign = laid.width - w;
                    round.before = round.before.max(sign);
                    round.ascent = round.ascent.max(laid.ascent);
                    round.descent = round.descent.max(laid.descent);
                    round
                        .items
                        .extend(laid.items.into_iter().map(|item| item.moved(-sign, 0.0)));
                }
            }
        }
        let Round {
            before,
            after,
            ascent,
            descent,
            items,
        } = round;
        let mut laid = Laid::sized(before + w + after, ascent, descent);
        if !style.hidden {
            laid.items.extend(items.into_iter().map(|item| item.moved(before, 0.0)));
        }
        laid.put(content, before, 0.0);
        Ok(laid)
    }
}

/// `updiagonalarrow`: a line from the content's bottom left corner to its top right one, ξ8 thick, and a head beyond that
/// corner, 5ξ8 long and 4ξ8 wide (our sizes: the note has no arrow).
fn arrow(round: &mut Round, (w, a, d): (f32, f32, f32), t: f32, colour: Option<crate::style::Rgb>) {
    let (dx, dy) = (w, a + d);
    let length = (dx * dx + dy * dy).sqrt();
    let (ux, uy) = if length > 0.0 {
        (dx / length, dy / length)
    } else {
        (0.0, 1.0)
    };
    let (head, half) = (5.0 * t, 2.0 * t);
    let tip = (w + ux * head, a + uy * head);
    // the shaft ends inside the head, so that no gap shows between them
    round.items.push(Item::Stroke(Box::new(Stroke {
        shape: Shape::Line {
            x1: 0.0,
            y1: d,
            x2: w + ux * head / 2.0,
            y2: -(a + uy * head / 2.0),
        },
        thickness: t,
        colour,
    })));
    let (left, right) = ((w - uy * half, a + ux * half), (w + uy * half, a - ux * half));
    round.items.push(Item::Triangle(Box::new(Triangle {
        points: [(tip.0, -tip.1), (left.0, -left.1), (right.0, -right.1)],
        colour,
    })));
    let xs = [tip.0, left.0, right.0, 0.0];
    let ys = [tip.1, left.1, right.1, -d];
    let min = |v: &[f32]| v.iter().copied().fold(f32::INFINITY, f32::min);
    let max = |v: &[f32]| v.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    round.reach((min(&xs), max(&xs), max(&ys), min(&ys)), w, t / 2.0);
}
