//! Attributes: the names MathML gives meaning to, and their values parsed and bounded as they are read, so that no layer after
//! this one sees a length that is not finite, a span of billions or a script level of a million.
//!
//! Syntax: MathML Core (2.1.5 "Attributes", 2.1.5.2 "Length"; the CR of 24 June 2025, checked against the Editor's Draft) for
//! what Core keeps; MathML 3 (2.1.5 "MathML Attribute Values", 3.3.6 "mpadded") for the legacy forms that EPUB books carry
//! (named spaces, unitless multiples, `mpadded` pseudo-units, `mathsize` names). A value that does not parse is dropped, as if
//! the attribute were absent (MathML Core: "an invalid value ... is treated as if the attribute were absent").

use crate::limits::{MAX_ATTRIBUTE_CHARS, MAX_LENGTH_EM, MAX_MATH_DEPTH, MAX_SPAN, MIN_MATH_DEPTH};

/// An attribute MathML gives meaning to. Others (`class`, `id`, `style`, `href`, `intent`, ...) are not kept: the caller's
/// style sheets are its own business.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)] // each is the attribute of that name
pub enum Attr {
    Accent,
    AccentUnder,
    ActionType,
    Align,
    Alt,
    AltText,
    Bevelled,
    Close,
    ColumnAlign,
    ColumnLines,
    ColumnSpacing,
    ColumnSpan,
    ColumnWidth,
    DenomAlign,
    Depth,
    Dir,
    Display,
    DisplayStyle,
    Encoding,
    EqualColumns,
    EqualRows,
    Fence,
    Form,
    Frame,
    FrameSpacing,
    GroupAlign,
    Height,
    LargeOp,
    LineBreak,
    LineThickness,
    LQuote,
    LSpace,
    MathBackground,
    MathColor,
    MathSize,
    MathVariant,
    MaxSize,
    MinSize,
    MinLabelSpacing,
    Mode,
    MovableLimits,
    Notation,
    NumAlign,
    Open,
    RowAlign,
    RowLines,
    RowSpacing,
    RowSpan,
    RQuote,
    RSpace,
    ScriptLevel,
    Selection,
    Side,
    Separator,
    Separators,
    Stretchy,
    Symmetric,
    VOffset,
    Width,
}

impl Attr {
    /// The attribute of a name as written in the markup (XML names are case-sensitive; MathML's are all lower case).
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "accent" => Self::Accent,
            "accentunder" => Self::AccentUnder,
            "actiontype" => Self::ActionType,
            "align" => Self::Align,
            "alt" => Self::Alt,
            "alttext" => Self::AltText,
            "bevelled" => Self::Bevelled,
            "close" => Self::Close,
            "columnalign" => Self::ColumnAlign,
            "columnlines" => Self::ColumnLines,
            "columnspacing" => Self::ColumnSpacing,
            "columnspan" => Self::ColumnSpan,
            "columnwidth" => Self::ColumnWidth,
            "denomalign" => Self::DenomAlign,
            "depth" => Self::Depth,
            "dir" => Self::Dir,
            "display" => Self::Display,
            "displaystyle" => Self::DisplayStyle,
            "encoding" => Self::Encoding,
            "equalcolumns" => Self::EqualColumns,
            "equalrows" => Self::EqualRows,
            "fence" => Self::Fence,
            "form" => Self::Form,
            "frame" => Self::Frame,
            "framespacing" => Self::FrameSpacing,
            "groupalign" => Self::GroupAlign,
            "height" => Self::Height,
            "largeop" => Self::LargeOp,
            "linebreak" => Self::LineBreak,
            "linethickness" => Self::LineThickness,
            "lquote" => Self::LQuote,
            "lspace" => Self::LSpace,
            "mathbackground" => Self::MathBackground,
            "mathcolor" => Self::MathColor,
            "mathsize" => Self::MathSize,
            "mathvariant" => Self::MathVariant,
            "maxsize" => Self::MaxSize,
            "minsize" => Self::MinSize,
            "minlabelspacing" => Self::MinLabelSpacing,
            "mode" => Self::Mode,
            "movablelimits" => Self::MovableLimits,
            "notation" => Self::Notation,
            "numalign" => Self::NumAlign,
            "open" => Self::Open,
            "rowalign" => Self::RowAlign,
            "rowlines" => Self::RowLines,
            "rowspacing" => Self::RowSpacing,
            "rowspan" => Self::RowSpan,
            "rquote" => Self::RQuote,
            "rspace" => Self::RSpace,
            "scriptlevel" => Self::ScriptLevel,
            "selection" => Self::Selection,
            "side" => Self::Side,
            "separator" => Self::Separator,
            "separators" => Self::Separators,
            "stretchy" => Self::Stretchy,
            "symmetric" => Self::Symmetric,
            "voffset" => Self::VOffset,
            "width" => Self::Width,
            _ => return None,
        })
    }

    /// What kind of value it takes.
    fn syntax(self) -> Syntax {
        match self {
            Self::Accent
            | Self::AccentUnder
            | Self::Bevelled
            | Self::DisplayStyle
            | Self::EqualColumns
            | Self::EqualRows
            | Self::Fence
            | Self::LargeOp
            | Self::MovableLimits
            | Self::Separator
            | Self::Stretchy
            | Self::Symmetric => Syntax::Bool,
            Self::Depth
            | Self::Height
            | Self::Width
            | Self::LSpace
            | Self::RSpace
            | Self::VOffset
            | Self::MaxSize
            | Self::MinSize
            | Self::MinLabelSpacing
            | Self::LineThickness
            | Self::MathSize => Syntax::Length,
            Self::ColumnSpan | Self::RowSpan => Syntax::Span,
            Self::Selection => Syntax::Index,
            Self::ScriptLevel => Syntax::ScriptLevel,
            Self::MathVariant => Syntax::Variant,
            Self::Form => Syntax::Form,
            Self::Display | Self::Mode => Syntax::Display,
            Self::AltText => Syntax::LongText,
            _ => Syntax::Text,
        }
    }
}

enum Syntax {
    Bool,
    Length,
    Span,
    Index,
    ScriptLevel,
    Variant,
    Form,
    Display,
    /// Text cut at [`MAX_ATTRIBUTE_CHARS`].
    LongText,
    /// Text refused beyond [`MAX_ATTRIBUTE_CHARS`] (a list cut short would mean something else).
    Text,
}

/// The value of an attribute, parsed.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// `true` or `false`.
    Bool(bool),
    /// A length (MathML Core's `<length-percentage>`, or a MathML 3 legacy form).
    Length(Length),
    /// A `columnspan` (1 to [`MAX_SPAN`]) or `rowspan` (0 to [`MAX_SPAN`]; 0 reaches the table's last row, as HTML's
    /// `rowspan` does).
    Span(u32),
    /// A 1-based index (`maction`'s `selection`).
    Index(u32),
    /// A `scriptlevel`.
    ScriptLevel(ScriptLevel),
    /// A `mathvariant`.
    Variant(MathVariant),
    /// An operator's `form`.
    Form(Form),
    /// `display` (or MathML 3's `mode`) of `math`.
    Display(Display),
    /// Any other value, as written (cut or refused at [`MAX_ATTRIBUTE_CHARS`]).
    Text(Box<str>),
}

/// A length.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Length {
    /// The number, finite; within [`MAX_LENGTH_EM`] em once [`Unit::em_at_16px`] says how big the unit is.
    pub value: f32,
    /// What the number counts.
    pub unit: Unit,
    /// Written with a sign. In `mpadded` (MathML 3, 3.3.6.2) a signed value is an increment of the current dimension.
    pub signed: bool,
}

/// The unit of a [`Length`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)] // the CSS units of the same names
pub enum Unit {
    Em,
    Ex,
    Px,
    In,
    Cm,
    Mm,
    Pt,
    Pc,
    /// Of the default or inherited value (MathML Core: of the parent's font size for `mathsize`, of the default thickness for
    /// `linethickness`, ...).
    Percent,
    /// A number with no unit: a multiple of the default (MathML 3 legacy, `linethickness="2"`, `minsize="2"`).
    Multiple,
    /// `mpadded`'s pseudo-units (MathML 3, 3.3.6.2): a multiple of the content's width, height or depth.
    Width,
    Height,
    Depth,
}

impl Unit {
    /// How many em the unit is when an em is 16 pixels (CSS's initial font size), for bounding only; `None` for the relative
    /// units, which are bounded by their number ([`MAX_RELATIVE`]).
    pub fn em_at_16px(self) -> Option<f32> {
        Some(match self {
            Self::Em => 1.0,
            // MathML Core leaves ex to the font; half an em is the usual guess (CSS 2's own fallback)
            Self::Ex => 0.5,
            Self::Px => 1.0 / 16.0,
            Self::In => 96.0 / 16.0,
            Self::Cm => 96.0 / 2.54 / 16.0,
            Self::Mm => 96.0 / 25.4 / 16.0,
            Self::Pt => 96.0 / 72.0 / 16.0,
            // a pica is 16 pixels
            Self::Pc => 1.0,
            Self::Percent | Self::Multiple | Self::Width | Self::Height | Self::Depth => return None,
        })
    }

    /// The length in em, roughly (an ex as half an em, a pixel as a sixteenth), for a decision that needs only a size: whether a
    /// space is wide enough to show as a space in a linear text. `None` for the relative units.
    pub fn approx_em(self, value: f32) -> Option<f32> {
        self.em_at_16px().map(|em| value * em)
    }
}

/// The largest number of a relative length: 1 000 em as a percentage of an em (100 000 %), or a multiple of up to 1 000.
pub const MAX_RELATIVE: f32 = MAX_LENGTH_EM * 100.0;

/// A `scriptlevel` (MathML Core 2.1.5.4): set, or changed by a signed number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptLevel {
    /// `scriptlevel="n"`: within [`MIN_MATH_DEPTH`]..=[`MAX_MATH_DEPTH`].
    Set(i32),
    /// `scriptlevel="+n"` or `"-n"`: within the width of that range either way, so that any sum is clamped by the style.
    Add(i32),
}

/// A `mathvariant` (MathML 3, 3.2.2; MathML Core keeps only `normal`, on `mi`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)] // the values of the same names
pub enum MathVariant {
    Normal,
    Bold,
    Italic,
    BoldItalic,
    DoubleStruck,
    BoldFraktur,
    Script,
    BoldScript,
    Fraktur,
    SansSerif,
    BoldSansSerif,
    SansSerifItalic,
    SansSerifBoldItalic,
    Monospace,
    Initial,
    Tailed,
    Looped,
    Stretched,
}

impl MathVariant {
    fn parse(value: &str) -> Option<Self> {
        let value = value.trim().to_ascii_lowercase();
        Some(match value.as_str() {
            "normal" => Self::Normal,
            "bold" => Self::Bold,
            "italic" => Self::Italic,
            "bold-italic" => Self::BoldItalic,
            "double-struck" => Self::DoubleStruck,
            "bold-fraktur" => Self::BoldFraktur,
            "script" => Self::Script,
            "bold-script" => Self::BoldScript,
            "fraktur" => Self::Fraktur,
            "sans-serif" => Self::SansSerif,
            "bold-sans-serif" => Self::BoldSansSerif,
            "sans-serif-italic" => Self::SansSerifItalic,
            "sans-serif-bold-italic" => Self::SansSerifBoldItalic,
            "monospace" => Self::Monospace,
            "initial" => Self::Initial,
            "tailed" => Self::Tailed,
            "looped" => Self::Looped,
            "stretched" => Self::Stretched,
            _ => return None,
        })
    }
}

/// An operator's `form` (MathML Core 3.2.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Form {
    Prefix,
    Infix,
    Postfix,
}

/// How a `math` element is placed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Display {
    /// In the line of text (the default).
    #[default]
    Inline,
    /// A block of its own, centred (`display="block"`, or MathML 3's deprecated `mode="display"`).
    Block,
}

/// The attributes of one element, parsed; at most one of each.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Attrs(Vec<(Attr, Value)>);

impl Attrs {
    /// The value of `attr`, if the element has a valid one.
    pub fn get(&self, attr: Attr) -> Option<&Value> {
        self.0.iter().find(|(a, _)| *a == attr).map(|(_, v)| v)
    }

    /// The value of a text attribute.
    pub fn text(&self, attr: Attr) -> Option<&str> {
        match self.get(attr) {
            Some(Value::Text(text)) => Some(text),
            _ => None,
        }
    }

    /// The value of a boolean attribute.
    pub fn bool(&self, attr: Attr) -> Option<bool> {
        match self.get(attr) {
            Some(Value::Bool(b)) => Some(*b),
            _ => None,
        }
    }

    /// The value of a length attribute.
    pub fn length(&self, attr: Attr) -> Option<Length> {
        match self.get(attr) {
            Some(Value::Length(l)) => Some(*l),
            _ => None,
        }
    }

    /// Sets `attr` to `value`, replacing what it had.
    pub fn set(&mut self, attr: Attr, value: Value) {
        self.remove(attr);
        self.0.push((attr, value));
    }

    /// Removes `attr`.
    pub fn remove(&mut self, attr: Attr) {
        self.0.retain(|(a, _)| *a != attr);
    }

    /// Every attribute and its value.
    pub fn iter(&self) -> impl Iterator<Item = &(Attr, Value)> {
        self.0.iter()
    }

    /// Reads one attribute of the markup: kept when MathML gives the name a meaning, the value parses and the element has no
    /// value of it yet (XML has no repeated attributes; a caller that sends them gets the first).
    pub fn add(&mut self, name: &str, value: &str) {
        let Some(attr) = Attr::from_name(name) else {
            return;
        };
        if self.get(attr).is_some() {
            return;
        }
        if let Some(value) = parse(attr, value) {
            self.0.push((attr, value));
        }
    }
}

/// The value of `attr` written as `value`, or `None` when it is not valid.
pub fn parse(attr: Attr, value: &str) -> Option<Value> {
    match attr.syntax() {
        Syntax::Bool => parse_bool(value).map(Value::Bool),
        Syntax::Length => parse_length(value).map(Value::Length),
        // HTML's rules, which MathML Core takes: a `colspan` of 0 is 1; a `rowspan` of 0 reaches the last row
        Syntax::Span if attr == Attr::RowSpan => parse_unsigned(value).map(|n| Value::Span(n.min(MAX_SPAN))),
        Syntax::Span => parse_unsigned(value).map(|n| Value::Span(n.clamp(1, MAX_SPAN))),
        Syntax::Index => parse_unsigned(value).filter(|n| *n >= 1).map(Value::Index),
        Syntax::ScriptLevel => parse_script_level(value).map(Value::ScriptLevel),
        Syntax::Variant => MathVariant::parse(value).map(Value::Variant),
        Syntax::Form => match value.trim().to_ascii_lowercase().as_str() {
            "prefix" => Some(Value::Form(Form::Prefix)),
            "infix" => Some(Value::Form(Form::Infix)),
            "postfix" => Some(Value::Form(Form::Postfix)),
            _ => None,
        },
        Syntax::Display => match value.trim().to_ascii_lowercase().as_str() {
            "block" | "display" => Some(Value::Display(Display::Block)),
            "inline" => Some(Value::Display(Display::Inline)),
            _ => None,
        },
        Syntax::LongText => Some(Value::Text(cut(value).into())),
        Syntax::Text => (value.chars().count() <= MAX_ATTRIBUTE_CHARS).then(|| Value::Text(value.into())),
    }
}

/// `value` cut at [`MAX_ATTRIBUTE_CHARS`] characters.
fn cut(value: &str) -> &str {
    match value.char_indices().nth(MAX_ATTRIBUTE_CHARS) {
        Some((at, _)) => value.get(..at).unwrap_or(value),
        None => value,
    }
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// A non-negative integer (HTML's rules for spans: digits only, a leading `+` allowed); one too large for `u32` is the
/// largest, which the caller clamps.
fn parse_unsigned(value: &str) -> Option<u32> {
    let digits = value.trim();
    let digits = digits.strip_prefix('+').unwrap_or(digits);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(digits.parse::<u32>().unwrap_or(u32::MAX))
}

/// MathML Core 2.1.5.4: an optional sign and digits. Without a sign the level is set (clamped to the range of `math-depth`);
/// with one it is changed, by at most the width of that range.
fn parse_script_level(value: &str) -> Option<ScriptLevel> {
    let value = value.trim();
    let (sign, digits) = match value.as_bytes().first() {
        Some(b'+') => (Some(1), value.get(1..)?),
        Some(b'-') => (Some(-1), value.get(1..)?),
        _ => (None, value),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let span = MAX_MATH_DEPTH - MIN_MATH_DEPTH;
    // digits only: a number too large for i64 is larger than any limit
    let n = i32::try_from(digits.parse::<i64>().unwrap_or(i64::MAX).min(i64::from(span))).unwrap_or(span);
    Some(match sign {
        None => ScriptLevel::Set(n.clamp(MIN_MATH_DEPTH, MAX_MATH_DEPTH)),
        Some(sign) => ScriptLevel::Add(sign * n),
    })
}

/// The named spaces of MathML 3 (2.1.5.2), in eighteenths of an em; MathML Core dropped them, EPUB books still write them.
const NAMED_SPACES: [(&str, f32); 14] = [
    ("veryverythinmathspace", 1.0),
    ("verythinmathspace", 2.0),
    ("thinmathspace", 3.0),
    ("mediummathspace", 4.0),
    ("thickmathspace", 5.0),
    ("verythickmathspace", 6.0),
    ("veryverythickmathspace", 7.0),
    ("negativeveryverythinmathspace", -1.0),
    ("negativeverythinmathspace", -2.0),
    ("negativethinmathspace", -3.0),
    ("negativemediummathspace", -4.0),
    ("negativethickmathspace", -5.0),
    ("negativeverythickmathspace", -6.0),
    ("negativeveryverythickmathspace", -7.0),
];

/// A length: a CSS length or percentage (MathML Core), a named space, a unitless multiple or an `mpadded` pseudo-unit (MathML 3).
/// `linethickness`'s and `mathsize`'s names (`thin`, `big`, ...) are kept as text by the caller's legacy step, not here: this
/// takes numbers only.
pub fn parse_length(value: &str) -> Option<Length> {
    let value = value.trim();
    let lower = value.to_ascii_lowercase();
    if let Some((_, eighteenths)) = NAMED_SPACES.iter().find(|(name, _)| *name == lower) {
        return Some(Length {
            value: eighteenths / 18.0,
            unit: Unit::Em,
            signed: false,
        });
    }
    let signed = lower.starts_with(['+', '-']);
    let number_end = lower
        .char_indices()
        .find(|&(i, c)| !(c.is_ascii_digit() || c == '.' || ((c == '+' || c == '-') && i == 0)))
        .map_or(lower.len(), |(i, _)| i);
    let (number, unit) = lower.split_at(number_end);
    // `f32::from_str` would take `inf`, `nan` and exponents; only digits with one point are a number here
    if number.matches('.').count() > 1 || !number.bytes().any(|b| b.is_ascii_digit()) {
        return None;
    }
    let value: f32 = number.parse().ok()?;
    let unit = match unit.trim() {
        "em" => Unit::Em,
        "ex" => Unit::Ex,
        "px" => Unit::Px,
        "in" => Unit::In,
        "cm" => Unit::Cm,
        "mm" => Unit::Mm,
        "pt" => Unit::Pt,
        "pc" => Unit::Pc,
        "%" => Unit::Percent,
        "" => Unit::Multiple,
        "width" => Unit::Width,
        "height" => Unit::Height,
        "depth" => Unit::Depth,
        // a named space as a multiple, as MathML 3 allows in mpadded ("2thinmathspace")
        named => {
            let (_, eighteenths) = NAMED_SPACES.iter().find(|(name, _)| *name == named)?;
            return bounded(value * eighteenths / 18.0, Unit::Em, signed);
        }
    };
    bounded(value, unit, signed)
}

/// A length within [`MAX_LENGTH_EM`] (or [`MAX_RELATIVE`] for a relative unit), or `None` when it is not finite.
fn bounded(value: f32, unit: Unit, signed: bool) -> Option<Length> {
    if !value.is_finite() {
        return None;
    }
    let max = match unit.em_at_16px() {
        Some(em) => MAX_LENGTH_EM / em,
        None if unit == Unit::Percent => MAX_RELATIVE,
        None => MAX_LENGTH_EM,
    };
    Some(Length {
        value: value.clamp(-max, max),
        unit,
        signed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn length(value: &str) -> Option<(f32, Unit, bool)> {
        parse_length(value).map(|l| (l.value, l.unit, l.signed))
    }

    #[test]
    fn lengths() {
        assert_eq!(length("2em"), Some((2.0, Unit::Em, false)));
        assert_eq!(length(" 3.26pt "), Some((3.26, Unit::Pt, false)));
        assert_eq!(length("-.5ex"), Some((-0.5, Unit::Ex, true)));
        assert_eq!(length("+1width"), Some((1.0, Unit::Width, true)));
        assert_eq!(length("150%"), Some((150.0, Unit::Percent, false)));
        assert_eq!(length("2"), Some((2.0, Unit::Multiple, false)));
        assert_eq!(length("thinmathspace"), Some((3.0 / 18.0, Unit::Em, false)));
        assert_eq!(length("negativemediummathspace"), Some((-4.0 / 18.0, Unit::Em, false)));
        assert_eq!(length("2thickmathspace"), Some((10.0 / 18.0, Unit::Em, false)));
    }

    #[test]
    fn bad_lengths_are_refused() {
        for bad in [
            "", "em", "inf", "infem", "NaN", "nanpx", "1e40em", "1.2.3em", "--1em", "1 em x", "1furlong", "+", ".",
        ] {
            assert_eq!(parse_length(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn huge_lengths_are_cut() {
        let l = parse_length("999999999999999999999999999999em").map(|l| l.value);
        assert_eq!(l, Some(MAX_LENGTH_EM));
        assert_eq!(parse_length("-1000000px").map(|l| l.value), Some(-MAX_LENGTH_EM * 16.0));
        assert_eq!(parse_length("1e9%").map(|l| l.value), None);
        assert_eq!(parse_length("999999999%").map(|l| l.value), Some(MAX_RELATIVE));
        // a number too long for f32 is infinite: refused
        let long = format!("{}em", "9".repeat(60));
        assert_eq!(parse_length(&long), None);
    }

    #[test]
    fn spans_and_levels() {
        assert_eq!(parse(Attr::ColumnSpan, "4"), Some(Value::Span(4)));
        assert_eq!(parse(Attr::ColumnSpan, "4000000000"), Some(Value::Span(MAX_SPAN)));
        assert_eq!(
            parse(Attr::ColumnSpan, "99999999999999999999"),
            Some(Value::Span(MAX_SPAN))
        );
        assert_eq!(parse(Attr::ColumnSpan, "0"), Some(Value::Span(1)));
        assert_eq!(parse(Attr::RowSpan, "0"), Some(Value::Span(0)));
        assert_eq!(parse(Attr::RowSpan, "-3"), None);
        assert_eq!(parse(Attr::RowSpan, "x"), None);
        assert_eq!(
            parse(Attr::ScriptLevel, "2"),
            Some(Value::ScriptLevel(ScriptLevel::Set(2)))
        );
        assert_eq!(
            parse(Attr::ScriptLevel, "+1"),
            Some(Value::ScriptLevel(ScriptLevel::Add(1)))
        );
        assert_eq!(
            parse(Attr::ScriptLevel, "-1000000000000000000000"),
            Some(Value::ScriptLevel(ScriptLevel::Add(-24)))
        );
        assert_eq!(
            parse(Attr::ScriptLevel, "1000"),
            Some(Value::ScriptLevel(ScriptLevel::Set(MAX_MATH_DEPTH)))
        );
        assert_eq!(parse(Attr::ScriptLevel, "+"), None);
        assert_eq!(parse(Attr::ScriptLevel, "1.5"), None);
    }

    #[test]
    fn keywords() {
        assert_eq!(
            parse(Attr::MathVariant, "Bold-Script"),
            Some(Value::Variant(MathVariant::BoldScript))
        );
        assert_eq!(parse(Attr::MathVariant, "boldscript"), None);
        assert_eq!(parse(Attr::Stretchy, "TRUE"), Some(Value::Bool(true)));
        assert_eq!(parse(Attr::Stretchy, "yes"), None);
        assert_eq!(parse(Attr::Display, "block"), Some(Value::Display(Display::Block)));
        assert_eq!(parse(Attr::Mode, "display"), Some(Value::Display(Display::Block)));
        assert_eq!(parse(Attr::Form, "prefix"), Some(Value::Form(Form::Prefix)));
    }

    #[test]
    fn long_text() {
        let long = "x".repeat(MAX_ATTRIBUTE_CHARS + 10);
        assert_eq!(parse(Attr::ColumnAlign, &long), None);
        match parse(Attr::AltText, &long) {
            Some(Value::Text(t)) => assert_eq!(t.chars().count(), MAX_ATTRIBUTE_CHARS),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn attrs_keep_the_first() {
        let mut attrs = Attrs::default();
        attrs.add("open", "[");
        attrs.add("open", "{");
        attrs.add("class", "x");
        attrs.add("stretchy", "maybe");
        assert_eq!(attrs.text(Attr::Open), Some("["));
        assert_eq!(attrs.iter().count(), 1);
    }
}
