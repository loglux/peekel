//! A book as the readers give it to the layout: its blocks (`Block`), paragraphs' spans and styles, tables, boxes, pictures, and
//! a book laid out (`Laid`, its pages, places and formulas); the pictures of a book kept and decoded within limits.

#[allow(unused_imports)]
use super::*;

/// The cover of a book from the bytes of its picture (`decode::cover`), as it is, within the pixels of one picture of a book.
pub(crate) fn cover_picture(bytes: &[u8]) -> Option<RgbaImage> {
    // a drawing (Standard Ebooks' covers are SVG): drawn at its declared size, no larger than a picture of a book is drawn from
    if crate::svg::is_drawing(bytes) {
        let (w, h) = crate::svg::declared_size(bytes)?;
        let side = |v: f32| v.round().clamp(1.0, 100_000.0) as u32;
        let size = crate::page::shrunk((side(w), side(h)), SHRINK);
        return crate::svg::render_data(bytes, size).ok();
    }
    crate::decode::decode_bytes(bytes, MAX_ONE_IMAGE).ok()
}

/// The pictures of a book, read once each, within the limits of a book. Each is kept packed, as its file (`page::Packed`): its header
/// is read for its size, and its pixels are decoded when a page with it is drawn. Decoded, a textbook's pictures took 396 MB of its
/// layout (Peekel TV, #235); a tablet with 2 GB ran out of memory with two such books kept.
#[derive(Debug)]
pub struct Pictures {
    pub(super) read: HashMap<String, Option<Picture>>,
    pub(super) images: usize,
    /// The bytes of picture files that may still be kept (`MAX_ALL_BYTES`).
    pub(super) room: usize,
}

impl Default for Pictures {
    fn default() -> Self {
        Self {
            read: HashMap::new(),
            images: 0,
            room: MAX_ALL_BYTES,
        }
    }
}

impl Pictures {
    /// The picture known as `key` (its id or its path in the book), its bytes given by `bytes` the first time; `None` when it cannot
    /// be read or the limits are met.
    pub fn get(&mut self, key: &str, bytes: impl FnOnce() -> Option<Vec<u8>>) -> Option<Picture> {
        if let Some(known) = self.read.get(key) {
            return known.clone();
        }
        let image = self.read(bytes);
        self.read.insert(key.to_string(), image.clone());
        image
    }

    /// The picture of the entry `name` of `archive`, a ZIP on disk (at most `limit` bytes): only its header is read now, its file again
    /// from the archive whenever its page is drawn (`Packed::in_archive`), so the book keeps none of its pictures' files. `None` as
    /// [`Pictures::get`].
    pub fn get_entry(
        &mut self,
        archive: &Arc<crate::archive::Archive<'static>>,
        name: &str,
        limit: usize,
    ) -> Option<Picture> {
        if let Some(known) = self.read.get(name) {
            return known.clone();
        }
        let image = (self.images < MAX_IMAGES)
            .then(|| Packed::in_archive(archive, name, limit, MAX_ONE_IMAGE, SHRINK))
            .flatten()
            .map(|packed| Picture::Packed(Arc::new(packed)));
        if image.is_some() {
            self.images += 1;
        }
        self.read.insert(name.to_string(), image.clone());
        image
    }

    pub(super) fn read(&mut self, bytes: impl FnOnce() -> Option<Vec<u8>>) -> Option<Picture> {
        if self.images >= MAX_IMAGES {
            return None;
        }
        let bytes = bytes()?;
        if bytes.len() > self.room {
            return None;
        }
        let packed = Packed::new(bytes, MAX_ONE_IMAGE, SHRINK)?;
        let picture = Picture::Packed(Arc::new(packed));
        self.images += 1;
        self.room = self.room.saturating_sub(picture.weight());
        Some(picture)
    }
}

/// A piece of the text of a paragraph in one style.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub mono: bool,
    /// Small and raised: a note's number.
    pub raised: bool,
    /// In a sans-serif face (a book's style sheet asks for one).
    pub sans: bool,
    /// Small capitals: its small letters drawn as capitals a size smaller.
    pub small_caps: bool,
    /// Its size against the paragraph's, when it is not the same (a word a style sheet makes larger or smaller).
    pub scale: Option<f32>,
    /// Small and lowered: a subscript.
    pub lowered: bool,
    pub underline: bool,
    /// Struck through.
    pub strike: bool,
    /// The colour of its letters, when the book gives one; black else.
    pub colour: Option<[u8; 3]>,
    /// The faces it is set in, as a family list (`book_fonts::BookFonts::families_for`: the names its style sheet gives, each as the
    /// book's own face, the installed family or its free stand-ins, then the book's face of its kind), the core's faces of its kind
    /// after them.
    pub face: Option<Arc<str>>,
    /// The space added after each of its letters and after each of its spaces, in its own size of text (`em`; CSS `letter-spacing`
    /// and `word-spacing`): 0 for none (`inline::font_of` makes it points).
    pub letter_spacing: f32,
    pub word_spacing: f32,
    /// A mark with no text where an inline element begins or ends (`epub::Reader::inline`): the room its margin, border and padding
    /// leave on that side, in its size (`em`); given to the piece of text next to it (`inline::units_of`). 0 for any other span.
    pub gap_before: f32,
    pub gap_after: f32,
    /// A formula laid out (`math`), drawn in the place of `text` (which is its text for the words of the page), at the size of
    /// the span; one piece of the line that is never broken.
    pub formula: Option<Arc<crate::math::Laid>>,
    /// A picture in the line (an inline `img` in a sentence: t14's formulas as pictures, "Если [x = 2], то [y = 5]"), drawn in the
    /// place of `text` (the object replacement character), its bottom on the baseline (CSS 2.1 §10.8.1, `vertical-align:
    /// baseline` of a replaced element); one piece of the line that is never broken.
    pub picture: Option<Arc<InlinePicture>>,
    /// Where it leads, when it is the text of a link (`Link`).
    pub link: Option<Arc<Link>>,
    /// Set at an edge of its line, out of the text's flow (CSS's `float` of an inline element: a formula's number, a verse's; CSS 2.1
    /// §9.5), the lines beside it shortened (`Builder::paragraph`).
    pub float: Option<FloatSide>,
    /// The margins at the left and right of the float it is in, in points (its own and those of the inline elements in it: a
    /// negative one moves it into the page's margin, Wikisource's initial letter of a verse).
    pub float_margins: [f32; 2],
    /// An initial letter's lines (`initial-letter`, CSS Inline 3 §7): it stands beside so many lines, its baseline on the last's;
    /// 0 for none.
    pub initial: u8,
    /// Not drawn, though it keeps its place (CSS's `visibility: hidden`: Wikisource's poems indent a line's run-over by the text
    /// before it, hidden); none of its words a word of the page, found or counted.
    pub hidden: bool,
}

/// The edge of its line a span floats to (`Span::float`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloatSide {
    Left,
    Right,
}

/// Where a link of the text leads (`Span::link`), as the reader of its format wrote it: `to` a place of the book, the key of a
/// `Block::Anchor` (an EPUB's part and the id in it, `part.xhtml#id`, or the part alone; an FB2's `#id`), or an address of the web
/// (`http:`, `https:`, `mailto:`), which the core never opens. `note`: a note's number, shown on a tap without leaving the page (FB2's
/// `type="note"`, EPUB's `epub:type="noteref"`, a link to a note, or a short mark such as `1`, `[2]`, `*`: `settle_links`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Link {
    pub to: Arc<str>,
    pub note: bool,
}

impl Link {
    /// Whether it leads out of the book, to an address of the web.
    pub fn is_web(&self) -> bool {
        let to = self.to.trim_start().to_ascii_lowercase();
        ["http:", "https:", "mailto:", "ftp:"].iter().any(|s| to.starts_with(s))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Align {
    #[default]
    Justify,
    Left,
    Center,
    Right,
    /// CSS's `start` and `end`, as a style sheet gives them: left and right in text written left to right, the other way in text
    /// written right to left; resolved by the reader against the direction of the block (`epub::block_style`), so that the layout
    /// never meets them (it takes them as left and right).
    Start,
    End,
}

/// How a paragraph is set.
#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    /// The size, as a multiple of the book's.
    pub scale: f32,
    pub bold: bool,
    pub italic: bool,
    pub align: Align,
    /// Set left only because the book says so or says nothing (a paragraph of an EPUB or a page of HTML): justified all the same when
    /// the reader asks for it (`set_justify`).
    pub loose: bool,
    /// The first line indented: by `indent_by` points when the book gives it, else by the core's `INDENT`.
    pub indent: bool,
    pub indent_by: Option<f32>,
    /// More indent, as a share of the width of the paragraph's lines (a book's `text-indent: 5%`), added to `indent_by` when the page
    /// is laid out.
    pub indent_share: f32,
    /// A paragraph its book sets with no indent and no space above it after another one, so that nothing shows where it begins: given
    /// the core's indent while `set_mark_paragraphs` is on, as Readium CSS makes a paragraph's indent a reader's setting.
    pub unmarked: bool,
    /// Space above and below, in points.
    pub before: f32,
    pub after: f32,
    /// Kept on one page with the line after it (a heading).
    pub keep: bool,
    /// A line of a block of code (`pre`, a listing a style sheet sets in a monospace font): drawn on a backdrop when that is asked for
    /// (`set_code_backdrop`), with the colour the book gives it (`shade`) or the core's own.
    pub code: bool,
    pub shade: Option<[u8; 3]>,
    /// The height of its lines as a multiple of its size, when its book gives one (`line-height`); `LEADING` when not. Kept between
    /// `LEAST_LEADING` and `MOST_LEADING` when laid out.
    pub leading: Option<f32>,
    /// The language of its text, as the book gives it (a BCP 47 tag: `ru`, `en-GB`): EPUB's and HTML's `lang` and `xml:lang`, else the
    /// book's `dc:language`; FB2's `lang`; Word's `w:lang`. Its words are hyphenated by it (`hyphen`); `None` when not known.
    pub lang: Option<Arc<str>>,
    /// Written right to left (EPUB's and HTML's `direction`, `dir`): its lines run from the right, its indent on the right, its words
    /// in the order Unicode's bidirectional algorithm gives (`inline::lines`).
    pub rtl: bool,
    /// The alignment of its last line (CSS's `text-align-last`; `None`, `auto`: its own alignment, a justified one's last line at its
    /// start), as the reader resolved it (left, right, center, justify).
    pub align_last: Option<Align>,
    /// Where its words may be broken with a hyphen (CSS's `hyphens`, `-epub-hyphens`, Adobe's `adobe-hyphenate`): by its language,
    /// as the core does unless its book says otherwise; at its book's own soft hyphens only; nowhere.
    pub hyphens: Hyphens,
}

/// Where a paragraph's words may be broken with a hyphen (`Style::hyphens`, CSS Text 3 §5.4). `Auto` is the core's default, where
/// CSS's initial value is `manual`: a reader justifies its lines, and they want words broken where their language allows (the core
/// did so since #401); a book's `none` or `manual` is kept as it says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Hyphens {
    #[default]
    Auto,
    Manual,
    None,
}

impl Style {
    /// A paragraph of the text.
    pub fn body() -> Self {
        Self {
            scale: 1.0,
            bold: false,
            italic: false,
            align: Align::Justify,
            loose: false,
            indent: true,
            indent_by: None,
            indent_share: 0.0,
            unmarked: false,
            before: 0.0,
            after: 0.0,
            keep: false,
            code: false,
            shade: None,
            leading: None,
            lang: None,
            rtl: false,
            align_last: None,
            hyphens: Hyphens::Auto,
        }
    }

    /// A heading of this depth (0 the title of a part or the book, 1 a chapter, deeper smaller).
    pub fn heading(depth: usize) -> Self {
        let scale = match depth {
            0 => 1.6,
            1 => 1.35,
            2 => 1.18,
            _ => 1.05,
        };
        Self {
            scale,
            bold: true,
            align: Align::Center,
            indent: false,
            before: SIZE * 0.6,
            after: SIZE * 0.6,
            keep: true,
            ..Self::body()
        }
    }

    /// A line of a poem, an epigraph and the like: left, not indented (set in by the box it is in).
    pub fn verse() -> Self {
        Self {
            align: Align::Left,
            indent: false,
            ..Self::body()
        }
    }
}

/// A table of a book (`<table>` of an EPUB, an FB2, a page of HTML): its rows in order, set in from the left by `left` points.
#[derive(Debug, Clone, Default)]
pub struct Table {
    pub rows: Vec<Row>,
    pub left: f32,
    /// Drawn with the lines and backgrounds its book gives (`Cell::edges`, `Cell::shade`, `frame`) and no others: a table of an EPUB
    /// with style sheets, as a browser draws it. Otherwise (an FB2, a Word document, a book with no style sheets, which give none) the
    /// core's own: a line round every cell, header cells shaded, a heavier line under the header.
    pub own_lines: bool,
    /// The lines round the whole table its book gives (top, right, bottom, left), with `own_lines`.
    pub frame: [Option<Edge>; 4],
    /// Written right to left (CSS's `direction: rtl`, HTML's `dir="rtl"` of the table or round it): its first column on the right
    /// (CSS 2.1 §17.5: "the columns are ordered right to left").
    pub rtl: bool,
    /// With `own_lines`: its cells apart, each with its own lines, so many points across and down (CSS 2.1 §17.6.1, `border-collapse:
    /// separate` and `border-spacing`); `None` for lines collapsed where the cells meet (§17.6.2), and for the core's own look.
    pub spacing: Option<(f32, f32)>,
}

/// A box drawn round (a `Block::Open` with lines or a background): its padding at the left and right in points (the lines stand
/// that far out from its content, at the insets of its box), and the lines of its sides (top, right, bottom, left).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Frame {
    pub(super) padding: [f32; 2],
    pub(super) edges: [Option<Edge>; 4],
    /// Its own background: drawn under the whole box, its padding and the space between its paragraphs too.
    pub(super) background: Option<[u8; 3]>,
}

/// What a block box of the book is given for itself (`Block::Open`), as its sheets give it (`css::Computed`): the box model of CSS
/// 2.1 §8 and the breaks around it. Margins and padding are top, right, bottom, left, in points and in shares of the containing
/// block's width (the right and left ones).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BoxStyle {
    pub margin: [f32; 4],
    pub margin_share: [f32; 4],
    pub margin_auto: [bool; 4],
    pub padding: [f32; 4],
    pub padding_share: [f32; 4],
    pub edges: [Option<Edge>; 4],
    pub background: Option<[u8; 3]>,
    /// The width of its content (`width` or `max-width`), in points and a share of the containing block's.
    pub width: Option<(f32, f32)>,
    pub break_before: bool,
    pub break_after: bool,
    /// Kept on one page when it fits on one (`break-inside: avoid`, CSS Fragmentation 3 §3.3): begun on the next page when it does
    /// not fit below what is on this one; broken as any other when it is taller than a page.
    pub unbroken: bool,
    /// Set at the left or right of the text, the lines beside it shortened to its bottom (`float`, CSS 2.1 §9.5): laid out at its
    /// own width (`Builder::float`).
    pub float: Option<FloatSide>,
    /// Begun below the floats at its left, its right (`clear`).
    pub clear: [bool; 2],
    /// Its children laid out as a flex container's items (`display: flex`, CSS Flexbox 1), as far as books use it: `None` for a
    /// block.
    pub flex: Option<Flex>,
    /// The least height of its children, its padding above and below with them (`min-height`, CSS 2.1 §10.7, by its `box-sizing`):
    /// in points and as a share of the page's height (`vh`: a page is what a book's reader shows, its viewport).
    pub min_height: Option<(f32, f32)>,
    /// As wide as its content needs at the size its text is laid out at (a flex column's item, `Builder::fitted`): its insets are
    /// not made smaller for a large text. The layout's own, never a reader's.
    pub fitted: bool,
    /// Its width as an item of a flex row before the row's room is shared out (`flex-basis`, CSS Flexbox 1 §7.2.3): points and a share
    /// of the row's width; `None` for `auto` (its `width`, else as wide as its content needs).
    pub basis: Option<(f32, f32)>,
}

/// A flex container (CSS Flexbox 1), the part books use: its items in a column (`flex-direction: column`), else in a row; where they
/// stand along it when there is room (`justify-content`), and across it (`align-items`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Flex {
    pub column: bool,
    /// `row-reverse`, `column-reverse`: a row's items from its end (their words counted in the order of the text).
    pub reverse: bool,
    pub justify: FlexPlace,
    pub align: FlexPlace,
}

/// Where a flex container's items stand (`justify-content`, `align-items`): at the start, the centre, the end, or as wide as the
/// container (`stretch`, `align-items`' own: `justify-content` has none, and takes it as the start).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FlexPlace {
    #[default]
    Start,
    Center,
    End,
    Stretch,
}

/// The insets of a block from the text's sides, what the boxes it is in give, summed (`nested`): more margin on the left and on the
/// right, in points and as a share of the width of the text (a book's `margin-left: 5%`, made a share of the page's text through
/// the boxes it is in), added when the page is laid out; and the insets as they are without the room a book's `width` leaves (`least`:
/// left and right in points, then their shares), the least they are, when that room is less than none (a column `max-width: 40em;
/// margin: auto` on a screen narrower than 40 em).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Insets {
    pub(crate) left: f32,
    pub(crate) right: f32,
    pub(crate) left_share: f32,
    pub(crate) right_share: f32,
    pub(crate) least: [f32; 4],
    /// Inside a box as wide as its content needs at this size of text (`BoxStyle::fitted`): its insets are not made smaller for a
    /// large text (`book::MOST_INSET`), which fits it already.
    pub(crate) fitted: bool,
}

/// The insets inside a box `b` within a block whose insets are `outer`: its margins and padding added, its shares of the containing
/// block's width (the content of `outer`) and its `width` (CSS 2.1 §10.3.3).
pub(crate) fn nested(outer: &Insets, b: &BoxStyle) -> Insets {
    // a share of the containing block's width (the content of the block this one is in), as a share of the text's width and points:
    // the outer block's content is the text less its insets, `(1 - outer shares) * width - outer points`
    let room = (1.0 - outer.left_share - outer.right_share).max(0.0);
    let (left_share, right_share) = (
        b.margin_share[3] + b.padding_share[3],
        b.margin_share[1] + b.padding_share[1],
    );
    let taken = outer.left + outer.right;
    let (mut left, mut right) = (
        outer.left + b.margin[3] + b.padding[3] - left_share * taken,
        outer.right + b.margin[1] + b.padding[1] - right_share * taken,
    );
    // the same without the room widths leave, from the blocks' own least (`Style::least`)
    let [least_left, least_right, least_left_share, least_right_share] = outer.least;
    let (least_room, least_taken) = (
        (1.0 - least_left_share - least_right_share).max(0.0),
        least_left + least_right,
    );
    let least = [
        least_left + b.margin[3] + b.padding[3] - left_share * least_taken,
        least_right + b.margin[1] + b.padding[1] - right_share * least_taken,
        (least_left_share + left_share * least_room).clamp(0.0, 1.0),
        (least_right_share + right_share * least_room).clamp(0.0, 1.0),
    ];
    let (mut left_share, mut right_share) = (
        outer.left_share + left_share * room,
        outer.right_share + right_share * room,
    );
    // a width the book gives: the room it leaves in the containing block (`free`) goes to the `auto` margins, both alike when both are
    // (centred), else to the right one (CSS 2.1 §10.3.3); a width wider than the block takes nothing (the layout keeps each inset at
    // or above its `least`), and the layout keeps the insets within a part of the line as it does every inset (`book::MOST_INSET`)
    if let Some((points, share)) = b.width {
        let own = b.margin_share[3] + b.padding_share[3] + b.margin_share[1] + b.padding_share[1];
        let k = 1.0 - share - own;
        let free_share = k * room;
        let free = -k * taken - points - b.margin[3] - b.padding[3] - b.margin[1] - b.padding[1];
        let (to_left, to_right) = match (b.margin_auto[3], b.margin_auto[1]) {
            (true, true) => (0.5, 0.5),
            (true, false) => (1.0, 0.0),
            _ => (0.0, 1.0),
        };
        left += to_left * free;
        right += to_right * free;
        left_share += to_left * free_share;
        right_share += to_right * free_share;
    }
    Insets {
        left,
        right,
        // a negative share (a negative margin in %) kept: the layout keeps the text on the page (`inset_points`)
        left_share: left_share.clamp(-1.0, 1.0),
        right_share: right_share.clamp(-1.0, 1.0),
        least,
        fitted: outer.fitted || b.fitted,
    }
}

/// A line its book gives a side of a table's cell or of the table (a `border`): its colour and its width in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edge {
    pub colour: [u8; 3],
    pub width: f32,
}

impl Table {
    /// Whether a cell of it has text but white space.
    pub fn has_text(&self) -> bool {
        self.rows.iter().flat_map(|r| &r.cells).any(|c| !c.is_blank())
    }
}

/// A row of a table; `head` for one of its header (`<thead>`, or a row of header cells only), drawn again at the top of a page the
/// table goes on to.
#[derive(Debug, Clone, Default)]
pub struct Row {
    pub cells: Vec<Cell>,
    pub head: bool,
}

/// A cell of a table: its paragraphs (each starts a new line: a paragraph or a `<br>` of the cell), each the spans of a paragraph of
/// the text (bold, italic, scripts, a formula laid out: `Span`), how many columns and rows it spans (`colspan`, `rowspan`; at least
/// 1), whether it is a header cell (`<th>`: centred), and whether it is set bold (a header cell, or one whose text the book sets
/// bold). The readers keep at most `MAX_CELL_SPANS` spans in a cell (`Cell::limited`).
#[derive(Debug, Clone)]
pub struct Cell {
    pub paragraphs: Vec<Vec<Span>>,
    /// The blocks its reader made of it, as any box's children: paragraphs with their own style, pictures, boxes, a table in it
    /// (an EPUB's, as its `flow` made them; an FB2's and a Word document's, its paragraphs). For the layout of a cell as a box
    /// (`docs/internal/layout.md`, step 5, part 3); laid out today from `paragraphs`, which their reader made of the same text.
    pub blocks: Vec<Block>,
    pub columns: usize,
    pub rows: usize,
    pub head: bool,
    pub bold: bool,
    /// Where its lines stand across it when the book says (`align` of an FB2's `td`): `None` for the core's own way (a header cell
    /// centred, a column of numbers aligned on their last digits, any other cell at the left). `Justify` is set at the left.
    pub align: Option<Align>,
    /// Where its lines stand in a row higher than they are (`valign`).
    pub valign: VAlign,
    /// The lines of its sides (top, right, bottom, left) and its background its book gives, drawn when the table is drawn with its
    /// own lines (`Table::own_lines`).
    pub edges: [Option<Edge>; 4],
    pub shade: Option<[u8; 3]>,
}

/// The spans of a paragraph of a cell with their white space as HTML shows it: a run of it (across spans too) one space, none at the
/// ends; a span left with no text taken out. Any white space, a no-break one too, so that the words are those of the cell's text as
/// the core read it before cells held spans (`split_whitespace`).
pub(super) fn collapsed(spans: Vec<Span>) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::with_capacity(spans.len());
    let mut after_space = true;
    for mut span in spans {
        if span.formula.is_none() && span.picture.is_none() {
            let mut text = String::with_capacity(span.text.len());
            for c in span.text.chars() {
                if c.is_whitespace() {
                    if !after_space {
                        text.push(' ');
                    }
                    after_space = true;
                } else {
                    text.push(c);
                    after_space = false;
                }
            }
            span.text = text;
        } else {
            after_space = false;
        }
        if !span.text.is_empty() {
            out.push(span);
        }
    }
    if let Some(last) = out.last_mut()
        && last.formula.is_none()
        && last.picture.is_none()
        && last.text.ends_with(' ')
    {
        last.text.pop();
        if last.text.is_empty() {
            out.pop();
        }
    }
    out
}

/// The most spans a cell of a table keeps: the rest of its text is joined to its last span, in that span's look, so that no word is
/// lost (a hostile cell of a hundred thousand `<b>` makes one long span, not as many pieces to measure).
pub const MAX_CELL_SPANS: usize = 2000;

/// The most cells a table keeps, all its rows together: a row past them is left out (with its words), as a row past
/// `fb2::MAX_ROWS` is. 64 columns of `MAX_COLUMNS` in 5000 rows would be 320 000 cells, each measured at every size of the text.
pub const MAX_CELLS: usize = 50_000;

impl Cell {
    /// A cell of plain text, a `\n` starting a new paragraph of it, its other fields the core's own (one column and row, at the left
    /// and the top, not bold).
    pub fn plain(text: &str) -> Self {
        let paragraphs: Vec<Vec<Span>> = text
            .split('\n')
            .filter(|line| !line.trim().is_empty())
            .map(|line| {
                vec![Span {
                    text: line.to_string(),
                    ..Span::default()
                }]
            })
            .collect();
        Cell {
            blocks: Cell::blocks_of(&paragraphs),
            paragraphs,
            columns: 1,
            rows: 1,
            head: false,
            bold: false,
            align: None,
            valign: VAlign::Top,
            edges: [None; 4],
            shade: None,
        }
    }

    /// `paragraphs` as blocks (`Cell::blocks`): each a paragraph of the body's style, for a reader whose cells are paragraphs only
    /// (an FB2, a Word document), or a cell whose blocks are too many to keep (`kept_blocks`).
    pub fn blocks_of(paragraphs: &[Vec<Span>]) -> Vec<Block> {
        paragraphs
            .iter()
            .map(|spans| Block::Paragraph {
                spans: spans.clone(),
                style: Style::body(),
            })
            .collect()
    }

    /// The blocks a reader made of a cell, kept as they are (`Cell::blocks`) when they hold at most `MAX_CELL_SPANS` spans, a table in
    /// them counted with its cells; else `None` (the cell's `paragraphs`, which are limited so, stand for them).
    pub fn kept_blocks(blocks: Vec<Block>) -> Option<Vec<Block>> {
        fn spans(blocks: &[Block]) -> usize {
            blocks
                .iter()
                .map(|b| match b {
                    Block::Paragraph { spans, .. } => spans.len(),
                    Block::Table(t) => t
                        .rows
                        .iter()
                        .flat_map(|r| &r.cells)
                        .map(|c| spans(&c.blocks) + c.paragraphs.iter().map(Vec::len).sum::<usize>())
                        .sum(),
                    _ => 1,
                })
                .sum()
        }
        (spans(&blocks) <= MAX_CELL_SPANS).then_some(blocks)
    }

    /// Its text: the text of its spans, a `\n` between its paragraphs (a formula as its plain text).
    pub fn text(&self) -> String {
        self.paragraphs
            .iter()
            .map(|p| p.iter().map(|s| s.text.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Whether it has no text but white space.
    pub fn is_blank(&self) -> bool {
        self.paragraphs.iter().flatten().all(|s| s.text.trim().is_empty())
    }

    /// Whether every letter of it is bold (a cell with no text is not).
    pub fn all_bold(&self) -> bool {
        let mut texts = self
            .paragraphs
            .iter()
            .flatten()
            .filter(|s| !s.text.trim().is_empty())
            .peekable();
        texts.peek().is_some() && texts.all(|s| s.bold)
    }

    /// `paragraphs` with empty ones left out and at most `MAX_CELL_SPANS` spans in all: the last span kept has the text of all the
    /// spans past it (a space between paragraphs), in the look of the first of them, a formula among them as its text.
    pub fn limited(paragraphs: Vec<Vec<Span>>) -> Vec<Vec<Span>> {
        let mut out: Vec<Vec<Span>> = Vec::new();
        let mut count = 0usize;
        let mut full = false;
        for paragraph in paragraphs {
            let paragraph = collapsed(paragraph);
            if paragraph.is_empty() {
                continue;
            }
            if full {
                if let Some(last) = out.last_mut().and_then(|p| p.last_mut()) {
                    last.text.push(' ');
                    last.text.extend(paragraph.iter().map(|s| s.text.as_str()));
                }
                continue;
            }
            if count + paragraph.len() < MAX_CELL_SPANS {
                count += paragraph.len();
                out.push(paragraph);
                continue;
            }
            let mut spans = paragraph.into_iter();
            let mut kept: Vec<Span> = spans.by_ref().take(MAX_CELL_SPANS - 1 - count).collect();
            if let Some(mut last) = spans.next() {
                last.formula = None;
                last.picture = None;
                last.text.extend(spans.map(|s| s.text));
                kept.push(last);
            }
            out.push(kept);
            full = true;
        }
        out
    }
}

/// Where the lines of a table's cell stand up and down in its row.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum VAlign {
    #[default]
    Top,
    Middle,
    Bottom,
}

/// The size a book gives a picture, as CSS 2.1 §10 reads it of a replaced element: `width` and `height`, `min-` and `max-` of each
/// (or HTML's `width` and `height`), each in points and a share of the width of the text it stands in (the containing block);
/// `None` where it gives none (`auto`; `none` for a `max-`). A height as a share of a height not given is `auto` too.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Fit {
    pub width: Option<(f32, f32)>,
    pub height: Option<f32>,
    pub min_width: Option<(f32, f32)>,
    pub max_width: Option<(f32, f32)>,
    pub min_height: Option<f32>,
    pub max_height: Option<f32>,
    /// A book laid out by CSS (EPUB, HTML): a pixel of its picture is a CSS pixel (`PX`); in one that is not (FB2, Word), which
    /// no standard sizes so, a point, as the core has always drawn them.
    pub css: bool,
}

impl Fit {
    /// The same with each size given as a share of the containing block's width taken as `auto` (as when the width of that block
    /// is what is being measured).
    pub(crate) fn without_shares(&self) -> Fit {
        let own = |v: Option<(f32, f32)>| v.filter(|(_, share)| *share == 0.0);
        Fit {
            width: own(self.width),
            min_width: own(self.min_width),
            max_width: own(self.max_width),
            ..*self
        }
    }
}

/// A picture in a line of text (`Span::picture`): its pixels (`None`: it could not be read, a grey box in its place), its size in
/// em of the span's font, so that it is made larger and smaller with its text (a table's text, the reader's size).
#[derive(Debug, Clone)]
pub struct InlinePicture {
    pub image: Option<Picture>,
    pub width: f32,
    pub height: f32,
    /// How far its bottom stands above the baseline, in em (below it when less than nought): nought for `vertical-align:
    /// baseline`, else as its book aligns it (`epub::reader`, CSS 2.1 §10.8.1).
    pub rise: f32,
    /// Its book gives it no `vertical-align`: the reader may align it (`rise_now`, `set_align_pictures`).
    pub unaligned: bool,
    /// Where its ink is (what is neither white nor clear), from its top, as shares of its height: the rows of a formula set as a
    /// picture, often with white below or above it; `None` when not looked for or not found (its box is taken).
    pub ink: Option<(f32, f32)>,
}

/// The tallest picture in a line the reader aligns of itself (`InlinePicture::rise_now`), in em: a formula or a sign set as a picture
/// is as tall as a line or two of text (t14's: 1.1 em at the median; Kolmogorov's 1.2); taller is an illustration in a line, left on
/// its baseline (LitRes's tests: 13 em).
pub(crate) const ALIGNED_AT_MOST: f32 = 2.5;

/// The tallest float of a line, in em: a label (a formula's number, a verse's); a taller one (a picture) floats beside several lines,
/// a block (`Builder::float`).
pub(crate) const FLOAT_AT_MOST: f32 = 1.5;

impl InlinePicture {
    /// How far its bottom stands above the baseline as it is laid out now, in em: as its book aligns it; one its book gives no
    /// `vertical-align`, no taller than `ALIGNED_AT_MOST`, with its middle at the middle of the small letters (as `middle` would
    /// set it: the baseline raised by half the x-height, half an em's), its ink's middle rather than its box's when its ink is
    /// known (`ink`: the white round a formula drawn as a picture is no part of it), when the layout `align`s such pictures (the reader's
    /// `set_align_pictures`, on by default, in the layout's look). A deliberate difference from CSS, whose pictures stand on the baseline: books whose formulas are pictures with no
    /// alignment (t14, Kolmogorov's "On the profession of a mathematician") show them hung above their lines, as browsers do; the
    /// author, 15 December 2026, after the survey (3 books of 219, the sign of them clear: `docs/internal/layout.md`).
    pub fn rise_now(&self, align: bool) -> f32 {
        if self.unaligned && self.height <= ALIGNED_AT_MOST && align {
            // the middle of its ink (of its box, when its ink is not known) at the middle of the small letters
            let (top, bottom) = self.ink.unwrap_or((0.0, 1.0));
            0.25 - self.height * (1.0 - (top + bottom) / 2.0)
        } else {
            self.rise
        }
    }
}

impl PartialEq for InlinePicture {
    fn eq(&self, other: &Self) -> bool {
        self.width == other.width
            && self.height == other.height
            && self.rise == other.rise
            && self.unaligned == other.unaligned
            && self.ink == other.ink
            && self.image.is_some() == other.image.is_some()
    }
}

/// The size of a picture in a line of text, in points: as a picture between blocks is sized (`replaced_size`), a share of the width
/// of a page's text (a line has no other to give it: one in a table's cell takes it of the page's too), no wider than the text.
pub(crate) fn inline_picture_size(image: Option<&Picture>, fit: &Fit) -> Option<(f32, f32)> {
    let room = PAGE.0 - 2.0 * MARGIN_SIDE;
    // one not read keeps its place, a grey box, when its book gives both its sides
    let own = match image {
        Some(image) => {
            let (w, h) = image.dimensions();
            let pixel = if fit.css { PX } else { 1.0 };
            (w as f32 * pixel, h as f32 * pixel)
        }
        None => match (fit.width, fit.height) {
            (Some((points, share)), Some(h)) => (points + share * room, h),
            _ => return None,
        },
    };
    if own.0 <= 0.0 || own.1 <= 0.0 {
        return None;
    }
    let (w, h) = replaced_size(own, fit, room, 1.0);
    let shrink = (room / w).min(1.0);
    (w > 0.0 && h > 0.0).then_some((w * shrink, h * shrink))
}

/// A CSS pixel in points (1/96 of an inch): the size of a picture's pixel when its book gives it none (CSS Images 3,
/// `image-resolution: 1dppx`), as of the `px` of a length.
pub const PX: f32 = 0.75;

/// A part of a book, in reading order.
#[derive(Debug, Clone)]
pub enum Block {
    Paragraph {
        spans: Vec<Span>,
        style: Style,
    },
    /// A picture in the text, at the size its book gives it (`Fit`; its own, a pixel of it a CSS pixel, when it gives none), up to
    /// the width of the text; `None` when it could not be read.
    Picture(Option<Picture>, Fit),
    /// The cover: a page of its own, the picture as large as the page.
    Cover(Picture),
    /// A table, laid out as a grid (`Builder::table`).
    Table(Table),
    /// Space, in points (an empty line).
    Space(f32),
    /// A line across the text (`hr` of a book with style sheets), set in as a paragraph of the style is (a centred `hr { width: 25%;
    /// margin: auto }`).
    Rule(Style),
    /// A block box opens (an element the book lays out as a block: its own margins, padding, borders, background, width), and the
    /// box closes: the box tree of the layout's design (`boxes`), the blocks between them its children. The layout collapses its
    /// margins, sets its children in by its insets and draws its lines and background round it (`Builder::lay_out_nodes`); its
    /// padding above and below still comes as a `Space` the reader writes.
    Open(Box<BoxStyle>),
    Close,
    /// What follows starts a new page (a chapter).
    NewPage,
    /// A page break a book's style sheet asks for inside a part (`page-break-after: always`): a new page, but not after a short stretch
    /// of text while `set_mark_paragraphs` is on (`SHORT_BREAK`). Not where a part begins.
    Break,
    /// A line of the contents: the next thing laid out is where it leads.
    Mark {
        depth: usize,
        title: String,
    },
    /// A place a link of the text leads to (`Link::to`): the next thing laid out. `note`: the element is a note (an FB2's section of
    /// its notes, an EPUB's `aside` or element of `epub:type` footnote, endnote, rearnote), and `text` its text when the reader took
    /// it from the element itself (an EPUB's note, which its style sheet may hide: it is shown on a tap only); else a note's text is
    /// that of the blocks after the anchor (`Links::of`). `words`: how many words of the paragraph after it come before the place
    /// (an id inside a paragraph: a note's number a note leads back to), 0 for the start of the next block. No room and no word; the
    /// readers keep only those a link leads to (`settle_links`).
    Anchor {
        id: Arc<str>,
        note: bool,
        text: Option<Arc<str>>,
        words: usize,
    },
}

/// One page laid out: what is drawn, its words and where they stand (in `UNITS` of a point), and its text.
#[derive(Debug, Clone)]
pub struct LaidPage {
    pub page: Page,
    pub words: Vec<Word>,
    /// The number of each of `words` in the book's count of words (the count `place` is in, `docs/internal/selection.md`): the head
    /// of a word broken at a line's end and its tail have the same number, as the cut pieces of one word do; the bar of a table's row
    /// set as a line, and a table's header drawn again on the next page, have none.
    pub numbers: Vec<Option<usize>>,
    /// The numbers of the words on the page that begin a paragraph (`paragraph_at`): the first word of a block of text (a paragraph, a
    /// heading, a line of verse, a line of a table of one column, a table's row set as a line) and of each cell of a table set as a
    /// grid. In order.
    pub starts: Vec<usize>,
    pub text: String,
    /// The place of the page in the book: how many words come before it. It does not depend on the size of the text, so the reader's
    /// place is found again when the book is laid out at another size (`page_at`).
    pub place: usize,
    /// Whether its number is drawn at its foot (not on a cover). The number is drawn when the page is, from where the page is in the
    /// book: a part laid out alone (`Growing`) does not know it yet.
    pub numbered: bool,
    /// The formulas laid out that the page draws, in the order drawn (`math/docs/wide.md`).
    pub formulas: Vec<Placed>,
    /// The links of its text, each the box of a stretch of it on a line (a link broken over two lines is two), in the order drawn.
    pub links: Vec<(Rect, Arc<Link>)>,
}

/// A formula of a book, the same at any text size and page shape: the number of the word it is in, in the book's count of words
/// (`reading::Anchor::Flow`'s; a formula is one word with the text that touches it), and which of the formulas of that word it is
/// (0 but where two formulas touch). It changes when the core counts words anew (`reading::COUNT_VERSION`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FormulaId {
    pub word: usize,
    pub index: usize,
}

/// A formula as a page draws it (`LaidPage::formulas`): where, how large, and the drawing, which the page's picture shares.
#[derive(Debug, Clone)]
pub struct Placed {
    pub id: FormulaId,
    /// The part of it drawn, in `UNITS` of a point: up to the column's edge when it is cut there.
    pub rect: Rect,
    /// Wider than its line even at `math::MIN_FIT_SCALE` of its size: drawn so, and cut at the edge of the column.
    pub cut: bool,
    /// What its size was multiplied by to fit its line: 1, or down to `math::MIN_FIT_SCALE`.
    pub fit: f32,
    /// The size it is drawn at, in points (its em: the text's size times `fit`).
    pub size: f32,
    /// The colour it is drawn in where it gives none of its own (the text's).
    pub colour: [u8; 3],
    pub laid: Arc<crate::math::Laid>,
}

/// A book laid out into pages.
#[derive(Debug, Clone)]
pub struct Laid {
    pub pages: Vec<LaidPage>,
    pub contents: Vec<ContentsItem>,
    /// The size of its pages, in points (`PAGE` made smaller for a larger text).
    pub size: (f32, f32),
    /// The margin at the foot of its pages, in points, where the number is drawn.
    pub foot: f32,
    /// The first page of each part of the book (`parts`: what follows a `Block::NewPage`), in order.
    pub parts: Vec<usize>,
    /// Where its links lead (`Links::of`); empty for a part laid out alone.
    pub links: Links,
}

impl Laid {
    /// About how many bytes the layout holds (`Page::weight`, the words and the text of the pages; a picture once).
    pub fn weight(&self) -> usize {
        let mut seen = std::collections::HashSet::new();
        self.pages
            .iter()
            .map(|p| {
                std::mem::size_of::<LaidPage>()
                    + p.page.weight(&mut seen)
                    + p.words
                        .iter()
                        .map(|w| std::mem::size_of::<Word>() + w.text.len())
                        .sum::<usize>()
                    + p.numbers.len() * std::mem::size_of::<Option<usize>>()
                    + p.starts.len() * std::mem::size_of::<usize>()
                    + p.formulas.len() * std::mem::size_of::<Placed>()
                    + p.text.len()
            })
            .sum()
    }

    /// The size the rectangles of the words are counted in.
    pub fn units(&self) -> (u32, u32) {
        ((self.size.0 * UNITS) as u32, (self.size.1 * UNITS) as u32)
    }
}
