//! A page that a document format lays out (words, boxes, lines, pictures, in points from the top left) and that is drawn
//! into pixels here, so that every document format (docx, pptx, xlsx) has only its own reading and laying out to do.
//!
//! The text is drawn by `resvg` as SVG text with the installed fonts; the pictures are laid over afterwards (resvg here
//! reads no raster pictures). Words are measured by a rough table of widths, not by the font: enough for a preview, where
//! a line a little longer or shorter than in Word does not show.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use image::{Rgba, RgbaImage, imageops};

use crate::decode::DecodeError;
use crate::svg;
use crate::xml::escape;

/// A picture on a page: its pixels, or the bytes of its file kept packed and decoded when the page is drawn (a book's, whose layout
/// is kept in memory: a textbook's pictures took 396 MB once decoded, Peekel TV, #235).
#[derive(Debug, Clone)]
pub enum Picture {
    Pixels(Arc<RgbaImage>),
    Packed(Arc<Packed>),
}

/// The file of a picture, and the size it is drawn from: its own once turned as it says, made no larger than the `shrink` it was
/// packed with on its longest side.
#[derive(Debug)]
pub struct Packed {
    file: PictureFile,
    width: u32,
    height: u32,
    max_pixels: u64,
    /// The pixels its header says it has: what decoding it makes, before it is shrunk to `width` x `height`.
    source_pixels: u64,
    /// Names it among the pictures decoded last (`DECODED`); an address could be met again by another picture.
    id: u64,
}

/// The pictures decoded last for a drawing, by their `Packed::id`, the newest first, as long as they weigh no more than
/// `DECODED_BYTES` together: a page drawn again (a spread, a step of zoom) does not decode them again.
static DECODED: Mutex<Vec<(u64, Arc<RgbaImage>)>> = Mutex::new(Vec::new());
const DECODED_BYTES: usize = 48 * 1024 * 1024;

/// Where the file of a packed picture is: kept, or an entry of a ZIP on disk read again each time it is decoded (an EPUB's, a Word
/// file's: a book of 1 GB of pictures keeps none of them).
#[derive(Debug)]
enum PictureFile {
    Bytes(Vec<u8>),
    Entry {
        archive: Arc<crate::archive::Archive<'static>>,
        name: String,
        limit: usize,
    },
}

/// How much of an entry is read for a picture's header, and how much more each time that is not enough (a JPEG's EXIF or ICC
/// profile, a PNG's text before its size is known), before the whole entry is read once.
const HEADS: [usize; 2] = [64 * 1024, 1024 * 1024];

/// A picture's size as decoded (turned as it says) and the size it is drawn from.
type PictureSize = ((u32, u32), (u32, u32));

impl Packed {
    /// The picture of the entry `name` of `archive` (at most `limit` bytes), read only as far as its header (`HEADS`; the whole entry
    /// once when that is not enough) and read again from the archive whenever it is decoded; otherwise as [`Packed::new`].
    pub fn in_archive(
        archive: &Arc<crate::archive::Archive<'static>>,
        name: &str,
        limit: usize,
        max_pixels: u64,
        shrink: u32,
    ) -> Option<Self> {
        let file = || PictureFile::Entry {
            archive: Arc::clone(archive),
            name: name.to_string(),
            limit,
        };
        for size in HEADS {
            let head = archive.head(name, size.min(limit)).ok()?;
            let whole = head.len() < size.min(limit);
            // what is not read yet may hold the rest of its header (a JPEG's frame after a long EXIF, which also tells whether it
            // is decoded smaller)
            match Self::sized(&head, max_pixels, shrink) {
                Ok(sized) => return Some(Self::made(file(), sized, max_pixels)),
                Err(_) if whole || size >= limit => return None,
                Err(_) => {}
            }
        }
        let bytes = archive.read(name, limit).ok()?;
        let sized = Self::sized(&bytes, max_pixels, shrink).ok()?;
        Some(Self::made(file(), sized, max_pixels))
    }

    /// The size of the picture whose file is (or begins with) `bytes` as it is decoded, its size drawn, within `max_pixels` unless
    /// it is a JPEG decoded smaller; `TooLarge` past them.
    fn sized(bytes: &[u8], max_pixels: u64, shrink: u32) -> Result<PictureSize, crate::decode::DecodeError> {
        // a drawing (an SVG): its declared size, drawn at the size it is shrunk to, so never more pixels than that
        if crate::svg::is_drawing(bytes) {
            let (w, h) = crate::svg::declared_size(bytes).ok_or_else(|| {
                crate::decode::DecodeError::Unreadable("the SVG's size is not in its start".to_string())
            })?;
            let side = |v: f32| v.round().clamp(1.0, 100_000.0) as u32;
            let (width, height) = shrunk((side(w), side(h)), shrink);
            return Ok(((width, height), (width, height)));
        }
        let (w, h) = crate::decode::picture_size(bytes, u64::MAX)?;
        let (width, height) = shrunk((w, h), shrink);
        if u64::from(w) * u64::from(h) > max_pixels
            && !(crate::decode::is_reducible_jpeg(bytes)
                && (width, height) != (w, h)
                && w.max(h) >= 2 * width.max(height))
        {
            return Err(crate::decode::DecodeError::TooLarge);
        }
        Ok(((w, h), (width, height)))
    }

    fn made(file: PictureFile, ((w, h), (width, height)): PictureSize, max_pixels: u64) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            file,
            width,
            height,
            max_pixels,
            source_pixels: u64::from(w) * u64::from(h),
            id: NEXT.fetch_add(1, Ordering::Relaxed),
        }
    }

    /// The picture in `bytes`, read as far as its size and how it is turned (its pixels are not decoded); drawn no larger than
    /// `shrink` on its longest side. `None` when it is not a picture that can be read or has more than `max_pixels`, unless it is a
    /// JPEG decoded smaller (`decode::reduced_jpeg`): that one may have as many as any picture (`decode::MAX_PIXELS`), since it is
    /// never decoded whole.
    pub fn new(bytes: Vec<u8>, max_pixels: u64, shrink: u32) -> Option<Self> {
        let sized = Self::sized(&bytes, max_pixels, shrink).ok()?;
        Some(Self::made(PictureFile::Bytes(bytes), sized, max_pixels))
    }

    /// The bytes it keeps: its file, or the name of its entry.
    fn weight(&self) -> usize {
        match &self.file {
            PictureFile::Bytes(bytes) => bytes.len(),
            PictureFile::Entry { name, .. } => name.len(),
        }
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Its pixels at its size, decoded now or kept from a drawing before; `None` when the file turns out to be spoilt past its header.
    pub fn pixels(&self) -> Option<Arc<RgbaImage>> {
        if let Ok(mut decoded) = DECODED.lock()
            && let Some(index) = decoded.iter().position(|(id, _)| *id == self.id)
        {
            let entry = decoded.remove(index);
            let image = Arc::clone(&entry.1);
            decoded.insert(0, entry);
            return Some(image);
        }
        // its file, kept or read again from its archive (let go once decoded)
        let read;
        let bytes: &[u8] = match &self.file {
            PictureFile::Bytes(bytes) => bytes,
            PictureFile::Entry { archive, name, limit } => {
                read = archive.read(name, *limit).ok()?;
                &read
            }
        };
        // a drawing drawn at its size; a large JPEG decoded at a half, a quarter or an eighth of its size; the rest whole, within
        // their limit
        let image = match crate::decode::reduced_jpeg(bytes, u64::MAX, (self.width, self.height)) {
            _ if crate::svg::is_drawing(bytes) => crate::svg::render_data(bytes, (self.width, self.height)).ok()?,
            Some(image) => image,
            None if self.source_pixels <= self.max_pixels => {
                crate::decode::decode_bytes(bytes, self.max_pixels).ok()?
            }
            None => return None,
        };
        let image = if image.dimensions() == (self.width, self.height) {
            image
        } else {
            crate::resize::triangle(&image, self.width, self.height)
        };
        let image = Arc::new(image);
        if let Ok(mut decoded) = DECODED.lock() {
            decoded.insert(0, (self.id, Arc::clone(&image)));
            let mut total = 0;
            decoded.retain(|(_, i)| {
                total += i.as_raw().len();
                total <= DECODED_BYTES
            });
        }
        Some(image)
    }
}

/// Lets go of the pictures kept decoded for drawing (`Packed::pixels`).
pub fn forget_decoded() {
    if let Ok(mut decoded) = DECODED.lock() {
        decoded.clear();
    }
}

/// `(w, h)` made no larger than `side` on its longest side, its proportions kept, at least a pixel each way.
pub(crate) fn shrunk((w, h): (u32, u32), side: u32) -> (u32, u32) {
    if w.max(h) <= side {
        return (w, h);
    }
    let scale = f64::from(side) / f64::from(w.max(h));
    (
        ((f64::from(w) * scale).round() as u32).max(1),
        ((f64::from(h) * scale).round() as u32).max(1),
    )
}

impl Picture {
    pub fn dimensions(&self) -> (u32, u32) {
        match self {
            Self::Pixels(image) => image.dimensions(),
            Self::Packed(packed) => packed.dimensions(),
        }
    }

    /// The pixels drawing it decodes: a packed picture's as its header says, before it is shrunk; none for pixels already decoded.
    pub fn decoded_pixels(&self) -> u64 {
        match self {
            Self::Pixels(_) => 0,
            Self::Packed(packed) => packed.source_pixels,
        }
    }

    /// Its pixels (decoded now when it is packed); `None` when they cannot be read.
    pub fn pixels(&self) -> Option<Arc<RgbaImage>> {
        match self {
            Self::Pixels(image) => Some(Arc::clone(image)),
            Self::Packed(packed) => packed.pixels(),
        }
    }

    /// The bytes it holds: its pixels, or its file (none of a picture read from its archive when drawn).
    pub fn weight(&self) -> usize {
        match self {
            Self::Pixels(image) => image.as_raw().len(),
            Self::Packed(packed) => packed.weight(),
        }
    }

    /// Where it lies, to count a picture met on several pages once.
    fn address(&self) -> usize {
        match self {
            Self::Pixels(image) => Arc::as_ptr(image) as usize,
            Self::Packed(packed) => Arc::as_ptr(packed) as usize,
        }
    }
}

impl From<Arc<RgbaImage>> for Picture {
    fn from(image: Arc<RgbaImage>) -> Self {
        Self::Pixels(image)
    }
}

/// The longest side of the picture of a page, in pixels.
const SIDE: f32 = 2048.0;
/// The longest side of a page drawn for a box ([`Page::render_within`]): a column of a 4K screen (1920 x 2160) fits.
const MAX_SIDE: f32 = 4096.0;
/// How many times larger than [`Page::render`] draws it a part of a page may be drawn ([`Page::render_part`]): as for a PDF.
const MOST_LARGER: f32 = 16.0;

/// A colour as red, green, blue.
pub type Rgb = [u8; 3];

/// How a piece of text looks.
#[derive(Clone, PartialEq, Debug)]
pub struct Font {
    /// Size in points.
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    /// Struck through.
    pub strike: bool,
    pub colour: Rgb,
    /// The family the document asks for; the fallbacks are added when drawing.
    pub family: Option<String>,
    /// How many of the first families of `family` the document named itself (a book's `font-family`, as `book_fonts::family_list`
    /// takes it): a face of them, or of their free stand-ins, that has not the weight or the slant asked for is made bold or slanted
    /// by hand, as a book's own face is (`measure::synthesis`). 0 for the core's own lists, whose faces have their bold and italic.
    pub named: usize,
    /// The space added after each letter and after each space, in points (CSS Text 3 `letter-spacing` and `word-spacing`): 0 for
    /// none. The measuring (`measure`), the breaking of lines (`inline::lines`) and the drawing (`tspan`) take it alike.
    pub letter_spacing: f32,
    pub word_spacing: f32,
    /// The room before and after this piece of text, in points: an inline element's margin, border and padding on its sides (CSS
    /// 2.1 §10.3.1), on the first and the last piece of its text (`inline::units_of`). Measured (`measure::width`), given to parley
    /// as room of its own (`inline::lines`), and drawn as a move (`tspan`'s `dx`).
    pub before: f32,
    pub after: f32,
}

impl Default for Font {
    fn default() -> Self {
        Self {
            size: 11.0,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            colour: [0, 0, 0],
            family: None,
            named: 0,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            before: 0.0,
            after: 0.0,
        }
    }
}

#[derive(Debug, Clone)]
enum Item {
    /// A line of text: pieces in their own fonts, one after the other, set by the renderer with the real widths.
    Text {
        x: f32,
        baseline: f32,
        runs: Vec<(String, Font)>,
    },
    Rect {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        fill: Option<Rgb>,
        stroke: Option<(Rgb, f32)>,
    },
    Ellipse {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        fill: Option<Rgb>,
        stroke: Option<(Rgb, f32)>,
    },
    Line {
        from: (f32, f32),
        to: (f32, f32),
        colour: Rgb,
        width: f32,
    },
    Picture {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        image: Picture,
    },
    /// A formula laid out (`math`), its baseline's left end at (`x`, `baseline`), at `size` points, in `colour` where it gives
    /// none of its own; cut at `clip` (the column's right edge) when it is wider than its line.
    Formula {
        x: f32,
        baseline: f32,
        size: f32,
        colour: Rgb,
        laid: Arc<crate::math::Laid>,
        clip: Option<f32>,
    },
}

/// `text` with the names of a book's own faces made the same from run to run: their hash is keyed anew in each run
/// (`book_fonts::content_hash`), so that a book cannot take the name of another's face; the file's length after it is kept.
fn steady(text: &str) -> String {
    use crate::book_fonts::PREFIX;
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(PREFIX) {
        let after = &rest[at + PREFIX.len()..];
        let hash = after.char_indices().nth(16).map_or(after.len(), |(i, _)| i);
        out.push_str(&rest[..at + PREFIX.len()]);
        out.push('*');
        rest = &after[hash..];
    }
    out.push_str(rest);
    out
}

/// What is on one page, in points.
#[derive(Debug, Clone)]
pub struct Page {
    pub width: f32,
    pub height: f32,
    items: Vec<Item>,
}

impl Page {
    /// A print of what is drawn on the page (its fonts as `steady` gives them), for a check that two builds lay a book out the same (`examples/book_print.rs`): every
    /// item's kind, place and size (to a hundredth of a point), colours, text and fonts, a picture's size of pixels and a formula's
    /// text; no picture's pixels.
    pub fn print<H: std::hash::Hasher>(&self, out: &mut H) {
        use std::hash::Hash;
        let at = |v: f32| (v * 100.0).round() as i64;
        for item in &self.items {
            match item {
                Item::Text { x, baseline, runs } => {
                    (0u8, at(*x), at(*baseline)).hash(out);
                    for (text, font) in runs {
                        (text, steady(&format!("{font:?}"))).hash(out);
                    }
                }
                Item::Rect {
                    x,
                    y,
                    width,
                    height,
                    fill,
                    stroke,
                }
                | Item::Ellipse {
                    x,
                    y,
                    width,
                    height,
                    fill,
                    stroke,
                } => {
                    let kind = if matches!(item, Item::Rect { .. }) { 1u8 } else { 2 };
                    (kind, at(*x), at(*y), at(*width), at(*height)).hash(out);
                    format!("{fill:?} {stroke:?}").hash(out);
                }
                Item::Line {
                    from,
                    to,
                    colour,
                    width,
                } => {
                    (3u8, at(from.0), at(from.1), at(to.0), at(to.1), at(*width)).hash(out);
                    format!("{colour:?}").hash(out);
                }
                Item::Picture {
                    x,
                    y,
                    width,
                    height,
                    image,
                } => {
                    (4u8, at(*x), at(*y), at(*width), at(*height), image.dimensions()).hash(out);
                }
                Item::Formula {
                    x,
                    baseline,
                    size,
                    colour,
                    laid,
                    clip,
                } => {
                    (5u8, at(*x), at(*baseline), at(*size), clip.map(at), &laid.text).hash(out);
                    format!("{colour:?}").hash(out);
                }
            }
        }
    }

    /// About how many bytes the page holds: its items and their text, and the pixels of its pictures that are not in `seen` yet (a
    /// picture shared by several pages, or met before, is counted once). For the layouts kept in memory (`book`).
    pub(crate) fn weight(&self, seen: &mut std::collections::HashSet<usize>) -> usize {
        self.items
            .iter()
            .map(|item| {
                std::mem::size_of::<Item>()
                    + match item {
                        Item::Text { runs, .. } => runs
                            .iter()
                            .map(|(text, font)| {
                                std::mem::size_of::<(String, Font)>()
                                    + text.len()
                                    + font.family.as_ref().map_or(0, String::len)
                            })
                            .sum(),
                        Item::Picture { image, .. } if seen.insert(image.address()) => image.weight(),
                        Item::Formula { laid, .. } if seen.insert(Arc::as_ptr(laid) as usize) => {
                            laid.drawing.items.len() * std::mem::size_of::<peekel_math::output::drawing::Item>()
                                + laid.text.len()
                        }
                        _ => 0,
                    }
            })
            .sum()
    }
}

/// The width of `text` set in `font`, roughly: a table of widths by kind of letter, in units of the size.
pub fn text_width(text: &str, font: &Font) -> f32 {
    let units: f32 =
        text.chars()
            .map(|c| match c {
                ' ' => 0.28,
                'i' | 'j' | 'l' | 't' | 'f' | 'I' | '.' | ',' | ';' | ':' | '\'' | '|' | '!' | '(' | ')' | '['
                | ']' => 0.29,
                'm' | 'w' | 'M' | 'W' | '@' | '%' => 0.86,
                'A'..='Z' => 0.66,
                '0'..='9' => 0.55,
                c if c as u32 >= 0x2E80 => 1.0,                      // CJK
                c if c as u32 >= 0x400 && c as u32 <= 0x4FF => 0.56, // Cyrillic
                _ => 0.5,
            })
            .sum();
    units * font.size * if font.bold { 1.07 } else { 1.0 }
}

fn hex(colour: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", colour[0], colour[1], colour[2])
}

/// A piece of a line's text as it is drawn: its text and font, and whether it is made bold or slanted by hand (a book's face lighter or
/// more upright than the text asks for, `drawn_pieces`).
struct Drawn {
    text: String,
    font: Font,
    embolden: bool,
    slant: bool,
    /// A run whose face has not all its letters, set in the face `letters::face_for` chose: drawn as a text of its own, since usvg
    /// shapes the whole of a text in each of its spans' faces and falls back for the whole of it.
    parted: bool,
}

/// The runs of a line as they are drawn: a run whose face has not all its letters whole in the face `letters::face_for` chooses (one
/// that has every letter of it, of the list's kind first), named first in its list, so that the renderer takes no face of its own
/// choosing and the run stands where `measure` measured it. A piece in a book's own face that is two steps of weight lighter than the bold text asks
/// for (400 for 700) is made bold by a stroke of a 24th of its size round its letters, and one that is upright for italic text is
/// slanted by 12 degrees, as a browser makes them when the book has no such face (CSS Fonts 4, `font-synthesis`); without it a bold
/// italic heading of a book with a bold and an italic face only was drawn italic and not bold. The core's own faces are not made so
/// (they have their bold and italic, or are taken from the system's choice as before).
fn drawn_pieces(runs: &[(String, Font)]) -> Vec<Drawn> {
    let mut out = Vec::new();
    for (text, font) in runs {
        let named = crate::measure::named_families(font);
        let list = family(font.family.as_deref());
        let other = if crate::measure::has_all(text, font) {
            None
        } else {
            crate::letters::face_for(&list, font.bold, font.italic, text)
        };
        match other {
            Some(list) => out.push(drawn(
                text.clone(),
                Font {
                    family: Some(list),
                    ..font.clone()
                },
                true,
                &named,
            )),
            None => out.push(drawn(text.clone(), font.clone(), false, &named)),
        }
    }
    out
}

/// A piece of text in `font` as it is drawn: made bold or slanted by hand when it is in a book's face, or a face of a family the
/// document named (`named`), that has not the weight or the slant asked for (`measure::synthesis`, `drawn_pieces`).
fn drawn(text: String, font: Font, parted: bool, named: &[String]) -> Drawn {
    let (embolden, slant) = crate::measure::synthesis(&font, named);
    Drawn {
        text,
        embolden,
        slant,
        font,
        parted,
    }
}

/// The spacing of a piece of text as SVG writes it (`Font::letter_spacing`, `Font::word_spacing`): none when it is 0.
fn spacing(font: &Font) -> String {
    let mut out = String::new();
    if font.letter_spacing != 0.0 {
        out += &format!(r#" letter-spacing="{:.3}""#, font.letter_spacing);
    }
    if font.word_spacing != 0.0 {
        out += &format!(r#" word-spacing="{:.3}""#, font.word_spacing);
    }
    out
}

/// The `tspan` of a piece of text, moved on by `dx` points first (the room after the piece before it and before this one,
/// `Font::before`, `Font::after`).
fn tspan(piece: &Drawn, dx: f32) -> String {
    let font = &piece.font;
    format!(
        r#"<tspan{} font-size="{:.2}" fill="{}" font-family="{}"{}{}{}{}{}>{}</tspan>"#,
        if dx != 0.0 {
            format!(r#" dx="{dx:.3}""#)
        } else {
            String::new()
        },
        font.size,
        hex(font.colour),
        family(font.family.as_deref()),
        if font.bold { r#" font-weight="bold""# } else { "" },
        if font.italic { r#" font-style="italic""# } else { "" },
        match (font.underline, font.strike) {
            (true, true) => r#" text-decoration="underline line-through""#,
            (true, false) => r#" text-decoration="underline""#,
            (false, true) => r#" text-decoration="line-through""#,
            (false, false) => "",
        },
        if piece.embolden {
            format!(
                r#" stroke="{}" stroke-width="{:.3}" stroke-linejoin="round""#,
                hex(font.colour),
                font.size / 24.0
            )
        } else {
            String::new()
        },
        spacing(font),
        escape(&piece.text)
    )
}

/// The SVG of a formula laid out: each glyph a path of its outline in font units, placed and scaled (y up in the font, down on
/// the page), each rule a rectangle.
fn formula_svg(laid: &crate::math::Laid, (x, baseline): (f32, f32), size: f32, colour: Rgb) -> String {
    use peekel_math::output::drawing::Item as Drawn;
    let mut out = String::new();
    let upem = laid.font.units_per_em();
    for item in &laid.drawing.items {
        match item {
            Drawn::Glyph(g) => {
                // a glyph of a font of text the math font took a token's characters from, or of the math font
                let other = (g.font != 0).then(|| laid.font.fallback(g.font)).flatten();
                let (path, upem) = match &other {
                    Some(font) => (font.outline(g.id), font.units_per_em()),
                    None if g.font == 0 => (laid.font.outline(g.id), upem),
                    None => (None, upem),
                };
                let Some(path) = path else {
                    continue;
                };
                let k = size * g.scale / upem;
                out += &format!(
                    r#"<path transform="translate({:.3} {:.3}) scale({k:.5} {:.5})" fill="{}" d="{path}"/>"#,
                    x + g.x * size,
                    baseline + g.y * size,
                    -k,
                    hex(g.colour.unwrap_or(colour)),
                );
            }
            Drawn::Rule(r) => {
                out += &format!(
                    r#"<rect x="{:.3}" y="{:.3}" width="{:.3}" height="{:.3}" fill="{}"/>"#,
                    x + r.x * size,
                    baseline + r.y * size,
                    (r.width * size).max(0.0),
                    (r.height * size).max(0.0),
                    hex(r.colour.unwrap_or(colour)),
                );
            }
            Drawn::Stroke(s) => {
                use peekel_math::output::drawing::Shape;
                let (px, py) = (|v: f32| x + v * size, |v: f32| baseline + v * size);
                let shape = match s.shape {
                    Shape::Line { x1, y1, x2, y2 } => format!(
                        r#"<line x1="{:.3}" y1="{:.3}" x2="{:.3}" y2="{:.3}""#,
                        px(x1),
                        py(y1),
                        px(x2),
                        py(y2)
                    ),
                    Shape::Ellipse { cx, cy, rx, ry } => format!(
                        r#"<ellipse cx="{:.3}" cy="{:.3}" rx="{:.3}" ry="{:.3}""#,
                        px(cx),
                        py(cy),
                        (rx * size).abs(),
                        (ry * size).abs()
                    ),
                    Shape::RoundedBox {
                        x: bx,
                        y: by,
                        width,
                        height,
                        radius,
                    } => format!(
                        r#"<rect x="{:.3}" y="{:.3}" width="{:.3}" height="{:.3}" rx="{:.3}""#,
                        px(bx),
                        py(by),
                        (width * size).max(0.0),
                        (height * size).max(0.0),
                        (radius * size).max(0.0)
                    ),
                };
                out += &format!(
                    r#"{shape} fill="none" stroke="{}" stroke-width="{:.3}"/>"#,
                    hex(s.colour.unwrap_or(colour)),
                    (s.thickness * size).max(0.0)
                );
            }
            Drawn::Triangle(t) => {
                let [(x1, y1), (x2, y2), (x3, y3)] = t.points;
                out += &format!(
                    r#"<path d="M{:.3} {:.3}L{:.3} {:.3}L{:.3} {:.3}Z" fill="{}"/>"#,
                    x + x1 * size,
                    baseline + y1 * size,
                    x + x2 * size,
                    baseline + y2 * size,
                    x + x3 * size,
                    baseline + y3 * size,
                    hex(t.colour.unwrap_or(colour)),
                );
            }
        }
    }
    out
}

/// How far before the column's edge a formula cut there fades out, in em of its size: the cut reads as one, not as a letter
/// sliced through.
pub(crate) const CUT_FADE: f32 = 1.0;

/// The SVG of a formula cut at `right` (an `x`, the column's edge): drawn through a mask that is opaque up to `CUT_FADE` em before
/// the edge, fades to nothing at it, and ends there; `n` names the mask on the page.
fn cut_formula_svg(
    laid: &crate::math::Laid,
    (x, baseline): (f32, f32),
    size: f32,
    colour: Rgb,
    right: f32,
    n: usize,
) -> String {
    let d = &laid.drawing;
    // the mask's box: from an em left of the formula to the edge, an em above and below its box for ink that leaves it
    let (left, top) = (x - size, baseline - d.ascent * size - size);
    let (w, h) = ((right - left).max(0.0), (d.ascent + d.descent + 2.0) * size);
    let fade = (CUT_FADE * size).min((right - x).max(0.0) / 4.0);
    format!(
        r##"<defs><linearGradient id="cut-fade-{n}" gradientUnits="userSpaceOnUse" x1="{:.3}" y1="0" x2="{right:.3}" y2="0"><stop offset="0" stop-color="#ffffff"/><stop offset="1" stop-color="#000000"/></linearGradient><mask id="cut-{n}" maskUnits="userSpaceOnUse" x="{left:.3}" y="{top:.3}" width="{w:.3}" height="{h:.3}"><rect x="{left:.3}" y="{top:.3}" width="{w:.3}" height="{h:.3}" fill="url(#cut-fade-{n})"/></mask></defs><g mask="url(#cut-{n})">{}</g>"##,
        right - fade,
        formula_svg(laid, (x, baseline), size, colour)
    )
}

/// A formula alone on white (`reading::formula_picture`): `em` pixels to its em, `pad` em round its box, in `colour` where it
/// gives none; the caller keeps the picture within its limits.
pub(crate) fn formula_picture(
    laid: &Arc<crate::math::Laid>,
    colour: Rgb,
    em: f32,
    pad: f32,
) -> Result<RgbaImage, DecodeError> {
    let d = &laid.drawing;
    let mut page = Page::new(d.width + 2.0 * pad, d.ascent + d.descent + 2.0 * pad);
    page.formula(pad, pad + d.ascent, 1.0, colour, laid, None);
    // drawn to its pixels exactly, each side scaled on its own: a picture a few pixels high has its height rounded (20 for 19.6),
    // and the whole page's way (the aspect kept) would leave the formula narrower with empty bands beside it
    let (width, height) = (page.width.max(1.0), page.height.max(1.0));
    let (px_w, px_h) = ((width * em).round().max(1.0), (height * em).round().max(1.0));
    page.paint(
        [0.0, 0.0, width, height],
        (px_w, px_h),
        (px_w / width, px_h / height),
        false,
    )
}

/// A family name, or a list of them (`Georgia, Times New Roman, serif`), made safe to put in an attribute (quotes and markup out), with
/// the fallbacks. Kept for each list met on this thread: a word is measured, drawn and given to parley by it, and the making of the
/// list (`fontset::expand`) was most of the time of finding a word's face (step 4 of `docs/internal/layout.md`).
pub(crate) fn family(name: Option<&str>) -> String {
    thread_local! {
        static MADE: std::cell::RefCell<std::collections::HashMap<String, String>> =
            std::cell::RefCell::new(std::collections::HashMap::new());
    }
    let name = name.unwrap_or("");
    if let Some(made) = MADE.with(|m| m.borrow().get(name).cloned()) {
        return made;
    }
    let made = family_made(name);
    MADE.with(|m| {
        let mut m = m.borrow_mut();
        // a book of many lists does not keep them all
        if m.len() > 4096 {
            m.clear();
        }
        m.insert(name.to_string(), made.clone());
    });
    made
}

/// `family` made.
fn family_made(name: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-' || *c == ',')
        .collect();
    let clean = clean.trim();
    // each family followed by the free font of its width, for a machine that has not the original (`fontset`)
    if clean.is_empty() {
        crate::fontset::expand("Segoe UI, Arial, sans-serif")
    } else {
        crate::fontset::expand(&format!("{clean}, Segoe UI, Arial, sans-serif"))
    }
}

impl Page {
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            width,
            height,
            items: Vec::new(),
        }
    }

    /// The items of `other` put on this page, moved by (`dx`, `dy`) points, after its own: what a part laid out in a region of its
    /// own (a table's cell, `book::Builder::region`) draws, put where its place is. A formula's clip moves with it.
    pub(crate) fn append_shifted(&mut self, other: Page, dx: f32, dy: f32) {
        self.items.extend(other.items.into_iter().map(|item| match item {
            Item::Text { x, baseline, runs } => Item::Text {
                x: x + dx,
                baseline: baseline + dy,
                runs,
            },
            Item::Rect {
                x,
                y,
                width,
                height,
                fill,
                stroke,
            } => Item::Rect {
                x: x + dx,
                y: y + dy,
                width,
                height,
                fill,
                stroke,
            },
            Item::Ellipse {
                x,
                y,
                width,
                height,
                fill,
                stroke,
            } => Item::Ellipse {
                x: x + dx,
                y: y + dy,
                width,
                height,
                fill,
                stroke,
            },
            Item::Line {
                from,
                to,
                colour,
                width,
            } => Item::Line {
                from: (from.0 + dx, from.1 + dy),
                to: (to.0 + dx, to.1 + dy),
                colour,
                width,
            },
            Item::Picture {
                x,
                y,
                width,
                height,
                image,
            } => Item::Picture {
                x: x + dx,
                y: y + dy,
                width,
                height,
                image,
            },
            Item::Formula {
                x,
                baseline,
                size,
                colour,
                laid,
                clip,
            } => Item::Formula {
                x: x + dx,
                baseline: baseline + dy,
                size,
                colour,
                laid,
                clip: clip.map(|c| c + dx),
            },
        }));
    }

    /// The heights each picture on the page covers, top and bottom in points (a cell's region is not cut across one: `book::Region::
    /// cut_within`).
    pub(crate) fn picture_spans(&self) -> Vec<(f32, f32)> {
        self.items
            .iter()
            .filter_map(|item| match item {
                Item::Picture { y, height, .. } => Some((*y, y + height)),
                _ => None,
            })
            .collect()
    }

    /// The page cut in two at the height `at` (points from its top): what lies above it, and what lies below it moved up by `at` (a
    /// table's cell broken across pages, `book::Region::split`). A line of text or a formula goes by its baseline, a picture or an
    /// ellipse by its top; a rectangle or a line across `at` (a block's background or border inside the cell) is cut in two there.
    pub(crate) fn split_at(self, at: f32) -> (Page, Page) {
        let mut above = Page {
            width: self.width,
            height: at,
            items: Vec::new(),
        };
        let mut below = Page {
            width: self.width,
            height: (self.height - at).max(0.0),
            items: Vec::new(),
        };
        let mut lower = Vec::new();
        for item in self.items {
            match item {
                Item::Text { baseline, .. } | Item::Formula { baseline, .. } if baseline <= at => {
                    above.items.push(item)
                }
                Item::Text { .. } | Item::Formula { .. } => lower.push(item),
                Item::Picture { y, .. } | Item::Ellipse { y, .. } if y < at => above.items.push(item),
                Item::Picture { .. } | Item::Ellipse { .. } => lower.push(item),
                Item::Rect {
                    x,
                    y,
                    width,
                    height,
                    fill,
                    stroke,
                } => {
                    if y + height <= at {
                        above.items.push(item);
                    } else if y >= at {
                        lower.push(item);
                    } else {
                        above.items.push(Item::Rect {
                            x,
                            y,
                            width,
                            height: at - y,
                            fill,
                            stroke,
                        });
                        lower.push(Item::Rect {
                            x,
                            y: at,
                            width,
                            height: y + height - at,
                            fill,
                            stroke,
                        });
                    }
                }
                Item::Line {
                    from,
                    to,
                    colour,
                    width,
                } => {
                    let (high, low) = (from.1.min(to.1), from.1.max(to.1));
                    if low <= at {
                        above.items.push(item);
                    } else if high >= at {
                        lower.push(item);
                    } else {
                        // where it crosses `at`
                        let t = (at - from.1) / (to.1 - from.1);
                        let cross = (from.0 + (to.0 - from.0) * t, at);
                        let (first, last) = if from.1 < to.1 { (from, to) } else { (to, from) };
                        above.items.push(Item::Line {
                            from: first,
                            to: cross,
                            colour,
                            width,
                        });
                        lower.push(Item::Line {
                            from: cross,
                            to: last,
                            colour,
                            width,
                        });
                    }
                }
            }
        }
        below.append_shifted(
            Page {
                width: self.width,
                height: self.height,
                items: lower,
            },
            0.0,
            -at,
        );
        (above, below)
    }

    /// A piece of text whose baseline starts at (`x`, `baseline`).
    pub fn text(&mut self, x: f32, baseline: f32, text: &str, font: &Font) {
        self.runs(x, baseline, vec![(text.to_string(), font.clone())]);
    }

    /// A line whose baseline starts at (`x`, `baseline`) made of pieces, each in its own font.
    pub fn runs(&mut self, x: f32, baseline: f32, runs: Vec<(String, Font)>) {
        if runs.iter().any(|(text, _)| !text.trim().is_empty()) {
            self.items.push(Item::Text { x, baseline, runs });
        }
    }

    pub fn rect(&mut self, x: f32, y: f32, width: f32, height: f32, fill: Option<Rgb>, stroke: Option<(Rgb, f32)>) {
        self.items.push(Item::Rect {
            x,
            y,
            width,
            height,
            fill,
            stroke,
        });
    }

    /// How many items the page has: where one put now will stand (`fill_under`).
    pub(crate) fn items_len(&self) -> usize {
        self.items.len()
    }

    /// A box filled with `fill` put under what was put on the page from item `at` on (a framed block's background, known only when
    /// its text is laid out); at the end when `at` is past it.
    pub(crate) fn fill_under(&mut self, at: usize, (x, y, width, height): (f32, f32, f32, f32), fill: Rgb) {
        let rect = Item::Rect {
            x,
            y,
            width,
            height,
            fill: Some(fill),
            stroke: None,
        };
        self.items.insert(at.min(self.items.len()), rect);
    }

    /// How many formulas laid out the page draws.
    pub fn formulas(&self) -> usize {
        self.items.iter().filter(|i| matches!(i, Item::Formula { .. })).count()
    }

    /// The texts drawn, each piece as it is drawn (a word's head with its hyphen), in the order drawn: for tests.
    #[cfg(test)]
    pub(crate) fn texts(&self) -> Vec<String> {
        self.items
            .iter()
            .filter_map(|item| match item {
                Item::Text { runs, .. } => Some(runs.iter().map(|(t, _)| t.as_str()).collect()),
                _ => None,
            })
            .collect()
    }

    /// How many boxes filled with `colour` the page has (for tests).
    #[cfg(test)]
    pub(crate) fn filled(&self, colour: Rgb) -> usize {
        self.items
            .iter()
            .filter(|i| matches!(i, Item::Rect { fill: Some(c), .. } if *c == colour))
            .count()
    }

    /// Whether a piece of text the page draws is one `test` takes, by its text and its font (for tests).
    #[cfg(test)]
    pub(crate) fn has_text_with(&self, test: impl Fn(&str, &Font) -> bool) -> bool {
        self.items.iter().any(|i| match i {
            Item::Text { runs, .. } => runs.iter().any(|(text, font)| test(text, font)),
            _ => false,
        })
    }

    /// How many lines of `width` the page has (for tests).
    #[cfg(test)]
    pub(crate) fn lines_of(&self, width: f32) -> usize {
        self.items
            .iter()
            .filter(|i| matches!(i, Item::Line { width: w, .. } if *w == width))
            .count()
    }

    /// Where the last item put on the page is in its list (to grow a box drawn under what follows it, `grow_rect`).
    pub(crate) fn last_item(&self) -> Option<usize> {
        self.items.len().checked_sub(1)
    }

    /// The box `index` made to reach down to `bottom`, when it is a box whose foot is `foot` (one backdrop for a block of lines, not a
    /// box a line, whose edges would leave hairlines of the page between them); whether it was.
    pub(crate) fn grow_rect(&mut self, index: usize, foot: f32, bottom: f32) -> bool {
        match self.items.get_mut(index) {
            Some(Item::Rect { y, height, .. }) if (*y + *height - foot).abs() < 0.01 && bottom >= foot => {
                *height = bottom - *y;
                true
            }
            _ => false,
        }
    }

    /// An ellipse inside this box.
    pub fn ellipse(&mut self, x: f32, y: f32, width: f32, height: f32, fill: Option<Rgb>, stroke: Option<(Rgb, f32)>) {
        self.items.push(Item::Ellipse {
            x,
            y,
            width,
            height,
            fill,
            stroke,
        });
    }

    pub fn line(&mut self, from: (f32, f32), to: (f32, f32), colour: Rgb, width: f32) {
        self.items.push(Item::Line {
            from,
            to,
            colour,
            width,
        });
    }

    /// A formula laid out, its baseline's left end at (`x`, `baseline`), at `size` points, in `colour` where it gives none; cut
    /// at `clip` (an `x`), fading out over the last `CUT_FADE` em before it, when it is given.
    pub fn formula(
        &mut self,
        x: f32,
        baseline: f32,
        size: f32,
        colour: Rgb,
        laid: &Arc<crate::math::Laid>,
        clip: Option<f32>,
    ) {
        self.items.push(Item::Formula {
            x,
            baseline,
            size,
            colour,
            laid: Arc::clone(laid),
            clip,
        });
    }

    /// A picture laid over the page in this box.
    pub fn picture(&mut self, x: f32, y: f32, width: f32, height: f32, image: impl Into<Picture>) {
        self.items.push(Item::Picture {
            x,
            y,
            width,
            height,
            image: image.into(),
        });
    }

    /// Whether anything is on the page.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The page on white, its longest side `SIDE` pixels.
    pub fn render(&self) -> Result<RgbaImage, DecodeError> {
        let (width, height) = (self.width.max(1.0), self.height.max(1.0));
        self.render_scaled(SIDE / width.max(height))
    }

    /// The page on white at the size at which it fits the box `max_width` x `max_height` pixels: smaller than [`Page::render`] for
    /// a small box, larger for a large one (text and lines are drawn anew at any size; the pictures in it are scaled), its longest
    /// side within 1 and `MAX_SIDE` pixels.
    pub fn render_within(&self, max_width: usize, max_height: usize) -> Result<RgbaImage, DecodeError> {
        let (width, height) = (self.width.max(1.0), self.height.max(1.0));
        let fit = (max_width.max(1) as f32 / width).min(max_height.max(1) as f32 / height);
        let longest = width.max(height);
        self.render_scaled(fit.clamp(1.0 / longest, MAX_SIDE / longest))
    }

    /// The part `part` of the page (x, y, width, height in fractions of the page, each 0 to 1, kept within it) drawn alone on white,
    /// exactly `width` x `height` pixels: text and lines drawn anew at that size, the part of each picture in it scaled, nothing
    /// else drawn. A reader's loupe on a laid-out book. Neither side over `MAX_SIDE`, nor the part more than `MOST_LARGER` times
    /// larger than [`Page::render`] draws it (`TooLarge`).
    pub fn render_part(&self, part: [f64; 4], width: u32, height: u32) -> Result<RgbaImage, DecodeError> {
        let (page_w, page_h) = (self.width.max(1.0), self.height.max(1.0));
        let x0 = part[0].clamp(0.0, 1.0) as f32;
        let y0 = part[1].clamp(0.0, 1.0) as f32;
        let x1 = (part[0] + part[2]).clamp(0.0, 1.0) as f32;
        let y1 = (part[1] + part[3]).clamp(0.0, 1.0) as f32;
        let (view_w, view_h) = ((x1 - x0) * page_w, (y1 - y0) * page_h);
        if !(view_w > 0.0 && view_h > 0.0) {
            return Err(DecodeError::NoRoom);
        }
        let (px_w, px_h) = (width.max(1) as f32, height.max(1) as f32);
        // `render` draws SIDE pixels on the longest side
        let most = SIDE / page_w.max(page_h) * MOST_LARGER;
        if px_w > MAX_SIDE || px_h > MAX_SIDE || px_w / view_w > most || px_h / view_h > most {
            return Err(DecodeError::TooLarge);
        }
        self.paint(
            [x0 * page_w, y0 * page_h, view_w, view_h],
            (px_w, px_h),
            (px_w / view_w, px_h / view_h),
            false,
        )
    }

    /// The page on white, `scale` pixels to a point.
    fn render_scaled(&self, scale: f32) -> Result<RgbaImage, DecodeError> {
        let (width, height) = (self.width.max(1.0), self.height.max(1.0));
        let (px_w, px_h) = ((width * scale).round().max(1.0), (height * scale).round().max(1.0));
        self.paint([0.0, 0.0, width, height], (px_w, px_h), (scale, scale), true)
    }

    /// The part `view` of the page (x, y, width, height in points) on white, `px` (width, height) pixels, `scale` pixels to a point
    /// across and down; `whole` for the whole page, drawn as it always was.
    fn paint(&self, view: [f32; 4], px: (f32, f32), scale: (f32, f32), whole: bool) -> Result<RgbaImage, DecodeError> {
        let [view_x, view_y, width, height] = view;
        let (px_w, px_h) = px;
        let (scale_x, scale_y) = scale;
        let mut body = String::new();
        // the formulas cut at the column's edge so far (the names of their masks)
        let mut cuts = 0usize;
        for item in &self.items {
            match item {
                Item::Text { x, baseline, runs } => {
                    // a part leaves out the lines far from it (their letters are most of the work), with room for a letter's
                    // reach above and below its baseline and for the rough measure of its width
                    if !whole {
                        let size = runs.iter().map(|(_, font)| font.size).fold(0.0_f32, f32::max);
                        let long: f32 = runs.iter().map(|(text, font)| text_width(text, font)).sum();
                        let off = *baseline - 2.0 * size > view_y + height
                            || *baseline + size < view_y
                            || *x - size > view_x + width
                            || *x + 1.5 * long + 2.0 * size < view_x;
                        if off {
                            continue;
                        }
                    }
                    let pieces = drawn_pieces(runs);
                    if pieces.iter().any(|p| p.slant || p.parted) {
                        // each piece stands where the ones before it were measured to end, as the layout measured them, a text of
                        // its own; a piece slanted by hand is skewed about its own start
                        let mut next = *x;
                        for piece in &pieces {
                            // its room before it left (`measure::width` holds it and the room after it)
                            let at = next + piece.font.before;
                            body += &if piece.slant {
                                format!(
                                    r#"<text x="0" y="0" transform="translate({at:.2} {baseline:.2}) skewX(-12)" xml:space="preserve">"#
                                )
                            } else {
                                format!(r#"<text x="{at:.2}" y="{baseline:.2}" xml:space="preserve">"#)
                            };
                            body += &tspan(piece, 0.0);
                            body += "</text>";
                            next += crate::measure::width(&piece.text, &piece.font);
                        }
                    } else {
                        body += &format!(r#"<text x="{x:.2}" y="{baseline:.2}" xml:space="preserve">"#);
                        let mut room = 0.0;
                        for piece in &pieces {
                            body += &tspan(piece, room + piece.font.before);
                            room = piece.font.after;
                        }
                        body += "</text>";
                    }
                }
                Item::Rect {
                    x,
                    y,
                    width,
                    height,
                    fill,
                    stroke,
                } => {
                    let fill = fill.map_or("none".to_string(), hex);
                    let stroke = stroke.map_or(String::new(), |(c, w)| {
                        format!(r#" stroke="{}" stroke-width="{w:.2}""#, hex(c))
                    });
                    body += &format!(
                        r#"<rect x="{x:.2}" y="{y:.2}" width="{:.2}" height="{:.2}" fill="{fill}"{stroke}/>"#,
                        width.max(0.0),
                        height.max(0.0)
                    );
                }
                Item::Ellipse {
                    x,
                    y,
                    width,
                    height,
                    fill,
                    stroke,
                } => {
                    let fill = fill.map_or("none".to_string(), hex);
                    let stroke = stroke.map_or(String::new(), |(c, w)| {
                        format!(r#" stroke="{}" stroke-width="{w:.2}""#, hex(c))
                    });
                    body += &format!(
                        r#"<ellipse cx="{:.2}" cy="{:.2}" rx="{:.2}" ry="{:.2}" fill="{fill}"{stroke}/>"#,
                        x + width / 2.0,
                        y + height / 2.0,
                        (width / 2.0).max(0.0),
                        (height / 2.0).max(0.0)
                    );
                }
                Item::Line {
                    from,
                    to,
                    colour,
                    width,
                } => {
                    body += &format!(
                        r#"<line x1="{:.2}" y1="{:.2}" x2="{:.2}" y2="{:.2}" stroke="{}" stroke-width="{width:.2}"/>"#,
                        from.0,
                        from.1,
                        to.0,
                        to.1,
                        hex(*colour)
                    );
                }
                Item::Formula {
                    x,
                    baseline,
                    size,
                    colour,
                    laid,
                    clip,
                } => {
                    let d = &laid.drawing;
                    let end = clip.map_or(*x + d.width * size, |c| c.min(*x + d.width * size));
                    let off = *baseline - d.ascent * size > view_y + height
                        || *baseline + d.descent * size < view_y
                        || *x > view_x + width
                        || end < view_x;
                    if !whole && off {
                        continue;
                    }
                    match clip {
                        Some(right) => {
                            cuts += 1;
                            body += &cut_formula_svg(laid, (*x, *baseline), *size, *colour, *right, cuts);
                        }
                        None => body += &formula_svg(laid, (*x, *baseline), *size, *colour),
                    }
                }
                Item::Picture { .. } => {}
            }
        }
        // the whole page as it always was; a part from its corner, each side scaled on its own
        let markup = if whole {
            format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="{px_w}" height="{px_h}" viewBox="0 0 {width:.2} {height:.2}"><rect width="100%" height="100%" fill="#ffffff"/>{body}</svg>"##
            )
        } else {
            format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="{px_w}" height="{px_h}" viewBox="{view_x:.3} {view_y:.3} {width:.3} {height:.3}" preserveAspectRatio="none"><rect x="{view_x:.3}" y="{view_y:.3}" width="{width:.3}" height="{height:.3}" fill="#ffffff"/>{body}</svg>"##
            )
        };
        // a book's own faces the page names are added to the fonts it is drawn with (`book_fonts`)
        let fonts = crate::book_fonts::database_for(self.items.iter().flat_map(|item| match item {
            Item::Text { runs, .. } => runs.iter().filter_map(|(_, font)| font.family.as_deref()).collect(),
            _ => Vec::new(),
        }));
        let mut canvas = svg::render_exact_in(&markup, fonts)?;
        let (canvas_w, canvas_h) = (canvas.width() as f32, canvas.height() as f32);
        for item in &self.items {
            if let Item::Picture {
                x,
                y,
                width,
                height,
                image,
            } = item
            {
                let (w, h) = ((width * scale_x).round().max(1.0), (height * scale_y).round().max(1.0));
                let (ox, oy) = (((x - view_x) * scale_x).round(), ((y - view_y) * scale_y).round());
                // a picture off the part is not drawn
                if ox >= canvas_w || oy >= canvas_h || ox + w <= 0.0 || oy + h <= 0.0 {
                    continue;
                }
                let inside = ox >= 0.0 && oy >= 0.0 && ox + w <= canvas_w && oy + h <= canvas_h;
                if inside && (w > 8192.0 || h > 8192.0) {
                    continue;
                }
                // a packed picture spoilt past its header is left out
                let Some(image) = image.pixels() else {
                    continue;
                };
                // what is clear in the picture lets the white of the page through
                if inside || whole {
                    if w > 8192.0 || h > 8192.0 {
                        continue;
                    }
                    let scaled = crate::resize::triangle(&image, w as u32, h as u32);
                    imageops::overlay(&mut canvas, &scaled, ox as i64, oy as i64);
                    continue;
                }
                // only the piece of the picture within the part, scaled to where it lands (never the whole picture at that size)
                let (left, top) = (ox.max(0.0), oy.max(0.0));
                let (right, bottom) = ((ox + w).min(canvas_w), (oy + h).min(canvas_h));
                let (iw, ih) = (image.width() as f32, image.height() as f32);
                let src_x = ((left - ox) / w * iw).floor().clamp(0.0, iw - 1.0);
                let src_y = ((top - oy) / h * ih).floor().clamp(0.0, ih - 1.0);
                let src_w = (((right - ox) / w * iw).ceil() - src_x).clamp(1.0, iw - src_x);
                let src_h = (((bottom - oy) / h * ih).ceil() - src_y).clamp(1.0, ih - src_y);
                let piece =
                    imageops::crop_imm(&*image, src_x as u32, src_y as u32, src_w as u32, src_h as u32).to_image();
                // where the piece's own edges land (it starts at a whole pixel of the picture)
                let at_x = (ox + src_x / iw * w).round();
                let at_y = (oy + src_y / ih * h).round();
                let piece_w = (src_w / iw * w).round().max(1.0);
                let piece_h = (src_h / ih * h).round().max(1.0);
                let scaled = crate::resize::triangle(&piece, piece_w as u32, piece_h as u32);
                imageops::overlay(&mut canvas, &scaled, at_x as i64, at_y as i64);
            }
        }
        // the page is opaque
        for p in canvas.pixels_mut() {
            *p = Rgba([p.0[0], p.0[1], p.0[2], 255]);
        }
        Ok(canvas)
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)] // a test that cannot make its fixture should stop at once
mod tests {
    use super::*;

    #[test]
    fn a_book_face_lighter_or_more_upright_than_asked_is_made_bold_or_slanted() {
        let Some(font) = crate::book_fonts::tests::a_font() else {
            return;
        };
        // the serif face of this machine: upright, of a normal weight
        let Some(name) = crate::book_fonts::keep(font) else {
            return;
        };
        let asked = |bold, italic| Font {
            family: Some(format!("{name}, Georgia, serif")),
            bold,
            italic,
            ..Font::default()
        };
        let piece = |bold, italic| {
            let pieces = drawn_pieces(&[("Word".to_string(), asked(bold, italic))]);
            assert_eq!(pieces.len(), 1);
            let p = &pieces[0];
            (p.embolden, p.slant)
        };
        assert_eq!(piece(false, false), (false, false));
        assert_eq!(piece(true, false), (true, false));
        assert_eq!(piece(false, true), (false, true));
        assert_eq!(piece(true, true), (true, true));
        // the core's own faces are never made so
        let core = drawn_pieces(&[(
            "Word".to_string(),
            Font {
                bold: true,
                italic: true,
                ..Font::default()
            },
        )]);
        assert!(!core[0].embolden && !core[0].slant);
        // a word made bold by hand is as wide as it is (the stroke painted, not advanced), and drawn
        let plain = crate::measure::width("Word", &asked(false, false));
        let made_bold = crate::measure::width("Word", &asked(true, false));
        assert!((made_bold - plain).abs() < 0.01, "{plain} {made_bold}");
        let mut page = Page::new(200.0, 100.0);
        page.text(10.0, 50.0, "Word", &asked(true, true));
        assert!(page.render().is_ok());
    }

    #[test]
    fn words_are_measured_roughly_and_bold_is_wider() {
        let plain = Font::default();
        let bold = Font {
            bold: true,
            ..Font::default()
        };
        assert!(text_width("iiii", &plain) < text_width("MMMM", &plain));
        assert!(text_width("word", &bold) > text_width("word", &plain));
        assert_eq!(text_width("", &plain), 0.0);
    }

    #[test]
    fn a_page_is_drawn_with_its_box_text_and_picture() {
        let mut page = Page::new(200.0, 100.0);
        assert!(page.is_empty());
        page.rect(10.0, 10.0, 60.0, 30.0, Some([255, 0, 0]), None);
        page.text(
            80.0,
            40.0,
            "Hi <&> \"there\"",
            &Font {
                size: 18.0,
                ..Font::default()
            },
        );
        page.picture(
            150.0,
            60.0,
            30.0,
            30.0,
            Arc::new(RgbaImage::from_pixel(4, 4, Rgba([0, 0, 255, 255]))),
        );
        let img = page.render().expect("renders");
        assert_eq!(img.dimensions(), (2048, 1024));
        assert_eq!(img.get_pixel(1000, 100).0, [255, 255, 255, 255]);
        let [r, g, b, _] = img.get_pixel(400, 200).0;
        assert!(r > 240 && g < 20 && b < 20, "red box: {r} {g} {b}");
        let [r, g, b, _] = img.get_pixel(1600, 750).0;
        assert!(b > 240 && r < 20 && g < 20, "picture: {r} {g} {b}");
        let dark = (800..1600)
            .flat_map(|x| (250..420).map(move |y| (x, y)))
            .filter(|&(x, y)| img.get_pixel(x, y).0[0] < 80)
            .count();
        assert!(dark > 1000, "{dark} dark pixels of text");
    }

    #[test]
    fn a_part_of_a_page_is_the_same_place_with_the_piece_of_a_picture_in_it() {
        // a page of 200 x 100 points: text on the left, a picture of two colours (red above, blue below) on the right
        let mut page = Page::new(200.0, 100.0);
        page.text(
            10.0,
            40.0,
            "Small print",
            &Font {
                size: 12.0,
                ..Font::default()
            },
        );
        let mut picture = RgbaImage::from_pixel(40, 40, Rgba([255, 0, 0, 255]));
        for y in 20..40 {
            for x in 0..40 {
                picture.put_pixel(x, y, Rgba([0, 0, 255, 255]));
            }
        }
        page.picture(120.0, 30.0, 60.0, 60.0, Arc::new(picture));
        let whole = page.render().expect("renders");
        assert_eq!(whole.dimensions(), (2048, 1024));
        // the right half of the page, over half the picture's height: at the page's own size it is the place cut from the page
        let part = [0.5, 0.5, 0.5, 0.5];
        let drawn = page.render_part(part, 1024, 512).expect("a part");
        let cut = imageops::crop_imm(&whole, 1024, 512, 1024, 512).to_image();
        let apart: u64 = drawn
            .as_raw()
            .iter()
            .zip(cut.as_raw())
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum();
        assert!(apart / (1024 * 512 * 4) < 4, "mean {}", apart / (1024 * 512 * 4));
        // the piece of the picture is where it is on the page: red above its middle (y 60 points), blue below
        let [r, _, b, _] = drawn.get_pixel(1536 - 1024, 563 - 512).0;
        assert!(r > 240 && b < 20, "red: {r} {b}");
        let [r, _, b, _] = drawn.get_pixel(1536 - 1024, 700 - 512).0;
        assert!(b > 240 && r < 20, "blue: {r} {b}");
        // four times larger: the same colours at the same places
        let large = page.render_part(part, 4096, 2048).expect("a part");
        assert_eq!(large.dimensions(), (4096, 2048));
        assert!(large.get_pixel(2048, 204).0[0] > 240, "red at four times");
        assert!(large.get_pixel(2048, 752).0[2] > 240, "blue at four times");
        // the text drawn anew: the left half of the page has print
        let left = page.render_part([0.0, 0.25, 0.5, 0.5], 1024, 512).expect("a part");
        assert!(left.pixels().any(|p| p.0[0] < 80), "print");
        // past the limits, and no room
        assert!(matches!(page.render_part(part, 5000, 100), Err(DecodeError::TooLarge)));
        assert!(matches!(
            page.render_part([0.5, 0.5, 0.0, 0.5], 10, 10),
            Err(DecodeError::NoRoom)
        ));
    }

    fn picture_file(name: &str) -> Vec<u8> {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests")
                .join("images")
                .join(name),
        )
        .expect("a picture of the tests")
    }

    #[test]
    fn a_packed_picture_has_the_size_it_decodes_to_turned_as_it_says() {
        for n in 1..=8 {
            let bytes = picture_file(&format!("exif-{n}.jpg"));
            let decoded = crate::decode::decode_bytes(&bytes, u64::MAX).expect("decodes");
            let packed = Packed::new(bytes, u64::MAX, 100_000).expect("packed");
            assert_eq!(packed.dimensions(), decoded.dimensions(), "exif-{n}");
            assert_eq!(packed.pixels().expect("decoded").as_raw(), decoded.as_raw(), "exif-{n}");
        }
        // made no larger than it was packed with, its proportions kept
        let bytes = picture_file("growth.png");
        let (w, h) = crate::decode::decode_bytes(&bytes, u64::MAX)
            .expect("decodes")
            .dimensions();
        let small = Packed::new(bytes.clone(), u64::MAX, 50).expect("packed");
        assert_eq!(small.dimensions(), shrunk((w, h), 50));
        assert!(small.dimensions().0.max(small.dimensions().1) == 50);
        assert_eq!(small.pixels().expect("decoded").dimensions(), small.dimensions());
        // more pixels than allowed: not packed
        assert!(Packed::new(bytes, u64::from(w) * u64::from(h) - 1, 50).is_none());
        assert!(Packed::new(b"not a picture".to_vec(), u64::MAX, 50).is_none());
    }

    #[test]
    fn a_large_jpeg_is_decoded_smaller_turned_as_it_says_and_may_pass_the_limit_of_one_decoded_whole() {
        for n in 1..=8 {
            let bytes = picture_file(&format!("exif-{n}.jpg"));
            let whole = crate::decode::decode_bytes(&bytes, u64::MAX).expect("decodes");
            // a quarter of the picture covers what it is drawn at: decoded at a quarter, as whole and shrunk would give it
            let side = whole.width().max(whole.height()) / 4;
            let packed = Packed::new(bytes.clone(), u64::MAX, side).expect("packed");
            let (w, h) = packed.dimensions();
            let reduced = crate::decode::reduced_jpeg(&bytes, u64::MAX, (w, h)).expect("decoded smaller");
            assert_eq!(reduced.dimensions(), (w, h), "exif-{n}");
            let shrunk = crate::resize::triangle(&whole, w, h);
            let drawn = packed.pixels().expect("decoded");
            let diff: u64 = drawn
                .as_raw()
                .iter()
                .zip(shrunk.as_raw())
                .map(|(a, b)| u64::from(a.abs_diff(*b)))
                .sum();
            assert!(diff / drawn.as_raw().len() as u64 <= 12, "exif-{n}: {diff}");
            // past the pixels of one picture decoded whole, a JPEG decoded smaller is still packed; a PNG is not
            assert!(Packed::new(bytes, 1, side).is_some(), "exif-{n}");
        }
        let png = picture_file("growth.png");
        assert!(Packed::new(png, 1, 10).is_none());
    }

    #[test]
    fn a_picture_in_a_zip_on_disk_is_read_as_far_as_its_header_and_again_when_drawn() {
        let jpeg = picture_file("exif-6.jpg");
        // the same JPEG with a comment of 200 KB and one of 2 MB before its frame: its header is past the first reads (`HEADS`)
        let padded = |size: usize| {
            let mut out = jpeg[..2].to_vec();
            for _ in 0..size / 60_000 + 1 {
                out.extend([0xFF, 0xFE]);
                out.extend(60_002u16.to_be_bytes());
                out.extend(vec![b'x'; 60_000]);
            }
            out.extend(&jpeg[2..]);
            out
        };
        let (far, farther) = (padded(200_000), padded(2_000_000));
        let png = picture_file("growth.png");
        let data = crate::archive::tests::zip(&[
            ("a.jpg", &jpeg, false),
            ("far.jpg", &far, true),
            ("farther.jpg", &farther, false),
            ("b.png", &png, true),
            ("cut.png", &png[..png.len() / 2], false),
            ("not.jpg", b"not a picture at all", false),
        ]);
        let dir = std::env::temp_dir().join(format!("peekel-page-zip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a temp folder");
        let path = dir.join("book.zip");
        std::fs::write(&path, &data).expect("written");
        let archive = Arc::new(crate::archive::Archive::open(&path).expect("opens"));
        for (name, bytes) in [
            ("a.jpg", &jpeg),
            ("far.jpg", &far),
            ("farther.jpg", &farther),
            ("b.png", &png),
        ] {
            let kept = Packed::new(bytes.clone(), u64::MAX, 30).expect("packed");
            let entry = Packed::in_archive(&archive, name, 64 << 20, u64::MAX, 30).expect(name);
            assert_eq!(entry.dimensions(), kept.dimensions(), "{name}");
            // it keeps no file, and draws as the one kept
            assert!(
                Picture::Packed(Arc::new(
                    Packed::in_archive(&archive, name, 64 << 20, u64::MAX, 30).expect(name)
                ))
                .weight()
                    < 100
            );
            assert_eq!(
                entry.pixels().expect("drawn").as_raw(),
                kept.pixels().expect("drawn").as_raw(),
                "{name}"
            );
        }
        // past the limit of its file, spoilt past its header, not a picture, not there
        assert!(Packed::in_archive(&archive, "far.jpg", 100_000, u64::MAX, 30).is_none());
        let cut = Packed::in_archive(&archive, "cut.png", 64 << 20, u64::MAX, 30).expect("its header reads");
        assert!(cut.pixels().is_none());
        assert!(Packed::in_archive(&archive, "not.jpg", 64 << 20, u64::MAX, 30).is_none());
        assert!(Packed::in_archive(&archive, "none.jpg", 64 << 20, u64::MAX, 30).is_none());
        drop(archive);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_jpeg_that_says_it_is_huge_but_holds_little_is_left_out_without_harm() {
        // exif-1.jpg (40 x 20) with its frame said to be 12 000 x 8 333 (100 million pixels), and 65 535 x 65 535 (past them)
        let bytes = picture_file("exif-1.jpg");
        let sof = bytes
            .windows(2)
            .position(|w| w == [0xFF, 0xC0])
            .expect("a baseline frame");
        for (w, h, packed) in [(12_000u16, 8_333u16, true), (65_535, 65_535, false)] {
            let mut said = bytes.clone();
            said[sof + 5..sof + 7].copy_from_slice(&h.to_be_bytes());
            said[sof + 7..sof + 9].copy_from_slice(&w.to_be_bytes());
            let picture = Packed::new(said, 40_000_000, 1600);
            assert_eq!(picture.is_some(), packed, "{w} x {h}");
            if let Some(picture) = picture {
                // its data are far too short: drawn smaller, what it holds is drawn at its size (zune-jpeg fills the rest), or it is
                // left out; never decoded whole
                if let Some(image) = picture.pixels() {
                    assert_eq!(image.dimensions(), picture.dimensions());
                }
            }
        }
    }

    #[test]
    fn a_page_draws_a_packed_picture_as_its_pixels_and_leaves_out_one_spoilt_past_its_header() {
        let bytes = picture_file("growth.png");
        let pixels = Arc::new(crate::decode::decode_bytes(&bytes, u64::MAX).expect("decodes"));
        let draw = |picture: Picture| {
            let mut page = Page::new(200.0, 100.0);
            page.picture(20.0, 10.0, 120.0, 80.0, picture);
            page.render().expect("renders")
        };
        let packed = Picture::Packed(Arc::new(Packed::new(bytes.clone(), u64::MAX, 100_000).expect("packed")));
        assert!(packed.weight() < Picture::Pixels(Arc::clone(&pixels)).weight());
        let from_pixels = draw(Picture::Pixels(pixels));
        assert_eq!(draw(packed.clone()).as_raw(), from_pixels.as_raw());
        // drawn again: the same, from the pixels kept
        assert_eq!(draw(packed).as_raw(), from_pixels.as_raw());

        // the header whole, the rest cut: packed, then left out of the drawing, which is white
        let cut = bytes[..bytes.len() / 2].to_vec();
        let spoilt = Packed::new(cut, u64::MAX, 100_000).expect("its header is read");
        assert!(spoilt.pixels().is_none());
        let page = draw(Picture::Packed(Arc::new(spoilt)));
        assert!(page.pixels().all(|p| p.0 == [255, 255, 255, 255]));
    }

    #[test]
    fn menclose_draws_its_lines_ellipse_rounded_box_and_arrow() {
        let Some(font) = crate::math_font::tests::font_of("STIXTwoMath-Regular.otf") else {
            return;
        };
        let markup = r#"<math xmlns="http://www.w3.org/1998/Math/MathML"><menclose notation="box roundedbox circle updiagonalstrike updiagonalarrow"><mi>x</mi></menclose></math>"#;
        let document = crate::xml::parse(markup).expect("the markup");
        let math = crate::math::read(document.root_element()).expect("read");
        let face = font.face().expect("the face");
        let drawing = peekel_math::layout(&math, &face, 16.0).expect("laid out");
        let width = drawing.width;
        let laid = crate::math::Laid {
            drawing,
            font: Arc::new(font),
            text: "x".to_string(),
            ink_right: width,
        };
        let svg = formula_svg(&laid, (0.0, 20.0), 20.0, [0, 0, 0]);
        for shape in ["<line ", "<ellipse ", r#"" rx=""#, "<path d=\"M", "<rect "] {
            assert!(svg.contains(shape), "{shape} in {svg}");
        }
        assert!(svg.contains(r##"fill="none" stroke="#000000""##));
    }

    #[test]
    fn a_token_the_math_font_lacks_is_drawn_from_a_font_of_text() {
        let Some(font) = crate::math_font::tests::font_of("STIXTwoMath-Regular.otf") else {
            return;
        };
        // a Chinese word STIX Two Math has not: from the face the core's own order finds for it, when one is installed
        let markup =
            r#"<math xmlns="http://www.w3.org/1998/Math/MathML"><mi>x</mi><mo>=</mo><mtext>速度</mtext></math>"#;
        let document = crate::xml::parse(markup).expect("the markup");
        let math = crate::math::read(document.root_element()).expect("read");
        let font = Arc::new(font);
        let face = font.face().expect("the face");
        let installed = crate::letters::face_for("STIX Two Math, serif", false, false, "速度").is_some();
        let drawing = match peekel_math::layout(&math, &face, 16.0) {
            Ok(drawing) => drawing,
            Err(e) => {
                assert!(!installed, "{e}");
                assert_eq!(e, peekel_math::LayoutError::MissingGlyph('速'));
                return;
            }
        };
        let keys: Vec<u16> = drawing
            .items
            .iter()
            .filter_map(|i| match i {
                peekel_math::output::drawing::Item::Glyph(g) => Some(g.font),
                _ => None,
            })
            .collect();
        assert_eq!(keys.iter().filter(|k| **k == 0).count(), 2, "{keys:?}");
        assert_eq!(keys.iter().filter(|k| **k == 1).count(), 2, "{keys:?}");
        let other = font.fallback(1).expect("the font of text");
        assert_ne!(other.family, "STIX Two Math");
        let width = drawing.width;
        let laid = crate::math::Laid {
            drawing,
            font: Arc::clone(&font),
            text: "x=".to_string(),
            ink_right: width,
        };
        // four glyphs drawn: x and = from the math font, the two characters from the other
        let svg = formula_svg(&laid, (0.0, 20.0), 20.0, [0, 0, 0]);
        assert_eq!(svg.matches("<path ").count(), 4, "{svg}");
    }
}
