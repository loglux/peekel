//! The style MathML Core computes for each element, as code: its user agent style sheet (A. "User Agent Stylesheet") and the
//! presentational hints of the attributes (2.1.5, 2.1.6), for the four properties the layout reads: `math-depth` (4.5),
//! `math-style` (4.3), `math-shift` (4.4) and `font-size` (`font-size: math`, 4.5), plus `color` (`mathcolor`) and
//! `visibility` (`mphantom`).
//!
//! The order is CSS's: a child inherits its parent's computed values; the style sheet's rules for its place set some of them
//! (`mfrac > *`, `msub > :not(:first-child)`, ...); the element's own attributes, presentational hints, win over the style sheet
//! (`displaystyle`, `scriptlevel`, `mathsize`, `mathcolor`). `scriptminsize` and `scriptsizemultiplier` are not read: MathML
//! Core dropped them (WPT `relations/css-styling/legacy-scriptminsize-attribute.html`); [`crate::limits`] bounds the depth.

use crate::font::Constants;
use crate::limits::{MAX_FONT_SCALE, MAX_MATH_DEPTH, MIN_FONT_SCALE, MIN_MATH_DEPTH};
use crate::read::{Attr, Element, Length, Node, ScriptLevel, Unit, Value};

/// A colour as red, green, blue.
pub type Rgb = [u8; 3];

/// The computed style of an element, as far as the layout reads it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// `math-depth`, within [`MIN_MATH_DEPTH`]..=[`MAX_MATH_DEPTH`].
    pub depth: i32,
    /// `math-style: normal` (display style); `false` for `compact`.
    pub display: bool,
    /// `math-shift: compact` ("cramped" in TeX).
    pub cramped: bool,
    /// `font-size`, as a multiple of the formula's (the size the caller gives the `math` element).
    pub scale: f32,
    /// `color`, when `mathcolor` gave one; the caller's colour of text else.
    pub colour: Option<Rgb>,
    /// `visibility: hidden` (inside `mphantom`).
    pub hidden: bool,
}

/// The style of the `math` element (A: `math { math-depth: 0; math-style: compact; math-shift: normal; font-size: inherit }`,
/// `math[display="block"] { math-style: normal }`), with its own attributes. `size` is the formula's font size in CSS pixels.
pub fn root(node: &Node, block: bool, size: f32, constants: &Constants) -> Style {
    let inherited = Style {
        depth: 0,
        display: block,
        cramped: false,
        scale: 1.0,
        colour: None,
        hidden: false,
    };
    let mut style = inherited;
    hints(node, &inherited, &mut style, size, constants);
    // `font-size: inherit` on `math`: its own scriptlevel does not scale it (only mathsize does, through the hints)
    if node.attrs.get(Attr::MathSize).is_none() {
        style.scale = 1.0;
    }
    style
}

/// Where a child stands among its siblings, as the style sheet's selectors see it.
#[derive(Debug, Clone, Copy)]
pub struct Place {
    /// The parent's element.
    pub parent: Element,
    /// The child's index among the parent's children (0 for `:first-child`).
    pub index: usize,
    /// Whether an `mprescripts` comes before it (`mprescripts ~ *`), in an `mmultiscripts`.
    pub after_prescripts: bool,
    /// The parent's `accent` is true (`mover`, `munderover`: MathML Core 3.4.4).
    pub accent: bool,
    /// The parent's `accentunder` is true (`munder`, `munderover`).
    pub accent_under: bool,
}

/// The style of a child `node` at `place` whose parent's style is `parent`. `size` is the formula's font size in CSS pixels.
pub fn child(parent: &Style, place: Place, node: &Node, size: f32, constants: &Constants) -> Style {
    use Element as E;
    let mut style = *parent;
    // the user agent style sheet (A), by the parent and the child's place
    let first = place.index == 0;
    // `:nth-child(even)` counts from 1
    let nth_even = place.index % 2 == 1;
    match place.parent {
        E::Mfrac => {
            // mfrac > * { math-depth: auto-add; math-style: compact } mfrac > :nth-child(2) { math-shift: compact }
            if !parent.display {
                style.depth = parent.depth.saturating_add(1);
            }
            style.display = false;
            if place.index == 1 {
                style.cramped = true;
            }
        }
        E::Mroot if !first => {
            style.depth = parent.depth.saturating_add(2);
            style.display = false;
        }
        E::Msub | E::Msup | E::Msubsup | E::Mmultiscripts | E::Munder | E::Mover | E::Munderover if !first => {
            style.depth = parent.depth.saturating_add(1);
            style.display = false;
        }
        _ => {}
    }
    match place.parent {
        E::Msub | E::Msubsup if place.index == 1 => style.cramped = true,
        // mmultiscripts > :nth-child(even), mprescripts ~ :nth-child(odd) compact; mprescripts ~ :nth-child(even) inherit
        E::Mmultiscripts if !place.after_prescripts && nth_even => style.cramped = true,
        E::Mmultiscripts if place.after_prescripts => style.cramped = if nth_even { parent.cramped } else { true },
        _ => {}
    }
    // munder[accentunder="true" i] > :nth-child(2), mover[accent="true" i] > :nth-child(2),
    // munderover[accentunder="true" i] > :nth-child(2), munderover[accent="true" i] > :nth-child(3) { font-size: inherit }
    // (3.4.4: an accent is not made smaller, though its math-depth is added to)
    let accent_script = match place.parent {
        E::Munder => place.index == 1 && place.accent_under,
        E::Mover => place.index == 1 && place.accent,
        E::Munderover => (place.index == 1 && place.accent_under) || (place.index == 2 && place.accent),
        _ => false,
    };
    // mover[accent="true" i] > :first-child, munderover[accent="true" i] > :first-child { math-shift: compact }
    if matches!(place.parent, E::Mover | E::Munderover) && first && place.accent {
        style.cramped = true;
    }
    // rules on the element itself: mroot, msqrt { math-shift: compact }; mphantom { visibility: hidden }
    if matches!(node.element, E::Msqrt | E::Mroot) {
        style.cramped = true;
    }
    if node.element == E::Mphantom {
        style.hidden = true;
    }
    // mtable { math-style: compact } (3.5.1; MathML 3, 3.5.1.2: displaystyle false in the cells unless the table says)
    if node.element == E::Mtable {
        style.display = false;
    }
    hints(node, parent, &mut style, size, constants);
    style.depth = style.depth.clamp(MIN_MATH_DEPTH, MAX_MATH_DEPTH);
    // font-size: math (the universal rule), unless mathsize gave a size or the element is an accent (font-size: inherit)
    if node.attrs.get(Attr::MathSize).is_none() && accent_script {
        style.scale = parent.scale;
    } else if node.attrs.get(Attr::MathSize).is_none() {
        style.scale =
            (parent.scale * scale_factor(parent.depth, style.depth, constants)).clamp(MIN_FONT_SCALE, MAX_FONT_SCALE);
    }
    style
}

/// The presentational hints of `node`'s attributes (2.1.5, 2.1.6) over `style`, the parent's style being `parent`: they win
/// over the style sheet.
fn hints(node: &Node, parent: &Style, style: &mut Style, size: f32, constants: &Constants) {
    if let Some(display) = node.attrs.bool(Attr::DisplayStyle) {
        style.display = display;
    }
    if let Some(Value::ScriptLevel(level)) = node.attrs.get(Attr::ScriptLevel) {
        style.depth = match *level {
            ScriptLevel::Set(n) => n,
            ScriptLevel::Add(n) => parent.depth.saturating_add(n),
        }
        .clamp(MIN_MATH_DEPTH, MAX_MATH_DEPTH);
    }
    if let Some(length) = node.attrs.length(Attr::MathSize) {
        // a font size is relative to the parent's (em, ex, %) or absolute (px and the others), never negative
        let em = font_length(length, parent.scale, size, constants);
        style.scale = match em {
            Some(scale) if scale > 0.0 => scale.clamp(MIN_FONT_SCALE, MAX_FONT_SCALE),
            _ => parent.scale,
        };
    }
    if let Some(colour) = node.attrs.text(Attr::MathColor).and_then(parse_colour) {
        style.colour = Some(colour);
    }
}

/// A `font-size` of `length` as a multiple of the formula's size, the parent's being `parent_scale`: `em` and `%` of the
/// parent's, `ex` of the font's x-height at the parent's size, the absolute units at `size` CSS pixels for the formula's
/// size; a unitless multiple (MathML 3 legacy) of the parent's. `None` for the pseudo-units of `mpadded`.
fn font_length(length: Length, parent_scale: f32, size: f32, constants: &Constants) -> Option<f32> {
    let v = length.value;
    Some(match length.unit {
        Unit::Em | Unit::Multiple => v * parent_scale,
        Unit::Percent => v / 100.0 * parent_scale,
        Unit::Ex => v * constants.x_height * parent_scale,
        Unit::Width | Unit::Height | Unit::Depth => return None,
        absolute => absolute.em_at_16px().map(|em| v * em * 16.0 / size.max(1.0))?,
    })
}

/// MathML Core 4.5: the factor by which `font-size: math` scales the font from the parent's `math-depth` `from` to the
/// element's `to`, with the font's `scriptPercentScaleDown` and `scriptScriptPercentScaleDown` (the layout has a MATH table:
/// [`Constants::read`] took the fallbacks 0.71 and 0.5041 for a font that has not).
pub fn scale_factor(from: i32, to: i32, constants: &Constants) -> f32 {
    const C: f32 = 0.71;
    if from == to {
        return 1.0;
    }
    let (a, b, invert) = if to < from { (to, from, true) } else { (from, to, false) };
    let mut e = b - a;
    let mut s = 1.0f32;
    let (script, script_script) = (
        constants.script_percent_scale_down,
        constants.script_script_percent_scale_down,
    );
    if a <= 0 && b >= 2 {
        s *= script_script;
        e -= 2;
    } else if a == 1 {
        if script > 0.0 {
            s *= script_script / script;
        }
        e -= 1;
    } else if b == 1 {
        s *= script;
        e -= 1;
    }
    s *= C.powi(e);
    if !(s > 0.0 && s.is_finite()) {
        return 1.0;
    }
    if invert { 1.0 / s } else { s }
}

/// A colour of `mathcolor` or `mathbackground` (2.1.5: a CSS `<color>`): `#rgb`, `#rrggbb` and the sixteen basic colour
/// keywords of CSS (with `orange` and `transparent`, which is no colour); anything else is ignored, as an invalid value is.
pub fn parse_colour(text: &str) -> Option<Rgb> {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix('#') {
        let digit = |c: char| c.to_digit(16).map(|d| d as u8);
        let digits: Vec<u8> = hex.chars().map(digit).collect::<Option<Vec<u8>>>()?;
        return match digits.as_slice() {
            [r, g, b] => Some([r * 17, g * 17, b * 17]),
            [r1, r2, g1, g2, b1, b2] => Some([r1 * 16 + r2, g1 * 16 + g2, b1 * 16 + b2]),
            _ => None,
        };
    }
    let named = [
        ("black", [0, 0, 0]),
        ("silver", [192, 192, 192]),
        ("gray", [128, 128, 128]),
        ("grey", [128, 128, 128]),
        ("white", [255, 255, 255]),
        ("maroon", [128, 0, 0]),
        ("red", [255, 0, 0]),
        ("purple", [128, 0, 128]),
        ("fuchsia", [255, 0, 255]),
        ("green", [0, 128, 0]),
        ("lime", [0, 255, 0]),
        ("olive", [128, 128, 0]),
        ("yellow", [255, 255, 0]),
        ("navy", [0, 0, 128]),
        ("blue", [0, 0, 255]),
        ("teal", [0, 128, 128]),
        ("aqua", [0, 255, 255]),
        ("orange", [255, 165, 0]),
        ("lightyellow", [255, 255, 224]),
    ];
    named
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(text))
        .map(|(_, rgb)| *rgb)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::{Constant, Constants, test_font::TestFont};

    fn constants(script: f32, script_script: f32) -> Constants {
        let font = TestFont::new()
            .with(Constant::ScriptPercentScaleDown, script)
            .with(Constant::ScriptScriptPercentScaleDown, script_script);
        Constants::read(&font).unwrap()
    }

    #[test]
    fn the_scale_factor_of_core_4_5() {
        // the font's percentages: 80 and 40 (WPT's scriptpercentscaledown80-scriptscriptpercentscaledown40)
        let c = constants(80.0, 40.0);
        let close = |a: f32, b: f32| (a - b).abs() < 1e-6;
        assert!(close(scale_factor(0, 0, &c), 1.0));
        assert!(close(scale_factor(0, 1, &c), 0.8));
        assert!(close(scale_factor(0, 2, &c), 0.4));
        assert!(close(scale_factor(1, 2, &c), 0.5));
        assert!(close(scale_factor(0, 3, &c), 0.4 * 0.71));
        assert!(close(scale_factor(2, 3, &c), 0.71));
        assert!(close(scale_factor(2, 0, &c), 1.0 / 0.4));
        assert!(close(scale_factor(-1, 0, &c), 0.71));
        assert!(close(scale_factor(0, -1, &c), 1.0 / 0.71));
        // no percentages in the font (0): Core's fallbacks 0.71 and 0.5041
        let none = constants(0.0, 0.0);
        assert!(close(scale_factor(0, 1, &none), 0.71));
        assert!(close(scale_factor(0, 2, &none), 0.5041));
    }

    #[test]
    fn colours() {
        assert_eq!(parse_colour("#f00"), Some([255, 0, 0]));
        assert_eq!(parse_colour(" #00FF7f "), Some([0, 255, 127]));
        assert_eq!(parse_colour("Blue"), Some([0, 0, 255]));
        assert_eq!(parse_colour("#12345"), None);
        assert_eq!(parse_colour("rgb(1,2,3)"), None);
        assert_eq!(parse_colour("#ggg"), None);
    }
}
