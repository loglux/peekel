//! The block layout (`Builder`): paragraphs, pictures, frames and tables put on pages, a region of a table's cell, the words
//! counted in the order of the text.

#[allow(unused_imports)]
use super::*;

/// The least room between a table's last line and the text after it, while the reader's look is asked for (`set_mark_paragraphs`): a
/// book may give 4 px, which on a screen leaves the text touching the table. Not after a picture, whose caption stays by it.
pub(super) const ROOM_AFTER_TABLE: f32 = SIZE;

/// The most frames open at once (`Builder::frames`): a book nesting more has its outer ones kept.
pub(super) const MAX_FRAMES: usize = 16;

/// The height a line across the text (`Block::Rule`) takes, the line in its middle.
pub(super) const RULE_ROOM: f32 = SIZE * 0.5;

/// The share of a page's height below which the text since the last page break (or the start of the part) is too short to end its
/// page at the next break the book asks for, while `set_mark_paragraphs` is on: a book converted from FB2 ends every section with a
/// page break, its notes too, and gave each note of three lines a page of its own (110 such pages in one book).
pub(super) const SHORT_BREAK: f32 = 1.0 / 3.0;

/// How many words `blocks` have in the count of the layout (`Builder::words`, the places of pages) without laying them out: the units
/// of `units_of` before any is cut or broken, so that the place a part of a book starts at is known before it is laid out (`Growing`).
/// `words_in`, for the examples that check a layout's count of words against the text's (`book_words`).
#[doc(hidden)]
pub fn words_of_blocks(blocks: &[Block]) -> usize {
    words_in(blocks)
}

pub(crate) fn words_in(blocks: &[Block]) -> usize {
    blocks
        .iter()
        .map(|block| match block {
            Block::Paragraph { spans, .. } => words_of_spans(spans),
            // each cell once (its header drawn again on a page the table goes on to, and the bars of a row set as a line, are not
            // words of the text)
            Block::Table(table) => table
                .rows
                .iter()
                .flat_map(|r| &r.cells)
                .flat_map(|c| &c.paragraphs)
                .map(|spans| words_of_spans(spans))
                .sum(),
            _ => 0,
        })
        .sum()
}

/// The words of a paragraph's spans as its layout numbers them: a hidden span's text as a space (`shown_text`), and a float set at
/// the edge of its line (`floats_taken`) a word or words of its own, apart from the text it touched (`<span>12</span>Of`: two).
fn words_of_spans(spans: &[Span]) -> usize {
    if floats_taken(spans) {
        words_of(spans.iter().flat_map(|s| {
            let text = shown_text(s);
            if s.float.is_some() {
                [" ", text, " "]
            } else {
                [text, "", ""]
            }
        }))
    } else {
        words_of(spans.iter().map(shown_text))
    }
}

/// Whether the floats of a paragraph's spans are set at the edges of their lines (`floats_of`): it has some, text of its flow
/// beside them, and none too tall for a line.
pub(super) fn floats_taken(spans: &[Span]) -> bool {
    let tall = |s: &Span| s.picture.as_ref().is_some_and(|p| p.height > FLOAT_AT_MOST) || s.formula.is_some();
    spans.iter().any(|s| s.float.is_some())
        // text in the flow beside it (De Gruyter's note's number, floated before the note's paragraph, is alone with a space)
        && spans.iter().any(|s| s.float.is_none() && (!s.text.trim().is_empty() || s.formula.is_some() || s.picture.is_some()))
        && !spans.iter().any(|s| s.float.is_some() && tall(s))
}

/// The text of a span as it counts for words: a hidden one's (`Span::hidden`) as a space, so that a word it is all of is none, and
/// one it is a part of is one (as `Builder::put_line` numbers them).
fn shown_text(span: &Span) -> &str {
    if span.hidden { " " } else { span.text.as_str() }
}

/// A block that floats, as it stands on its page (`Builder::float`): its side, its margin box across, from where to where down.
#[derive(Debug, Clone, Copy)]
pub(super) struct Exclusion {
    pub(super) side: FloatSide,
    pub(super) left: f32,
    pub(super) right: f32,
    pub(super) top: f32,
    pub(super) bottom: f32,
}

/// A float of a paragraph's line (CSS 2.1 §9.5: an inline element with `float`): its units, measured, the edge it goes to, its
/// width, and where it stands in the text, the number of the paragraph's units of the flow before it.
pub(super) struct InlineFloat {
    pub(super) units: Vec<Unit>,
    pub(super) side: FloatSide,
    pub(super) width: f32,
    pub(super) anchor: usize,
    /// The size of its largest letters, in points: a float of larger letters than its paragraph's (an initial letter, Wikisource's
    /// `dropinitial` of 3 em) stands beside as many of its lines as it is tall.
    pub(super) height: f32,
    /// Its margins at its left and right, in points (`Span::float_margins`); with none, a space between it and the text.
    pub(super) margins: [f32; 2],
    /// An initial letter's lines (`Span::initial`): it stands beside so many, its baseline on the last's; 0, as tall as it is.
    pub(super) initial: usize,
}

impl InlineFloat {
    /// What it takes of a line's width: its margins and itself, or itself and a space when it has no margins.
    pub(super) fn taken(&self, space: f32) -> f32 {
        if self.margins == [0.0; 2] {
            self.width + space
        } else {
            self.margins[0] + self.width + self.margins[1]
        }
    }
}

/// The spans of the flow, `spans` with their floats taken out (`Span::float`; `None`: as they are), and the floats, each one's
/// units measured, and its place in the flow; a paragraph all of floats, or a float too tall for a line (`FLOAT_AT_MOST`), is left
/// as it is.
pub(super) fn floats_of(spans: &[Span], style: &Style) -> (Option<Vec<Span>>, Vec<InlineFloat>) {
    if !floats_taken(spans) {
        return (None, Vec::new());
    }
    let space = width(" ", &font_of(&Span::default(), style));
    let mut flow: Vec<Span> = Vec::new();
    let mut floats: Vec<InlineFloat> = Vec::new();
    let mut group: Vec<Span> = Vec::new();
    let close = |group: &mut Vec<Span>, flow: &[Span], floats: &mut Vec<InlineFloat>| {
        if let Some(side) = group.first().and_then(|s| s.float) {
            let mut units = crate::inline::units_unmeasured(group, style);
            for unit in &mut units {
                unit.width = crate::inline::drawn_width(&unit.pieces);
            }
            let width = units.iter().map(|u| u.width).sum::<f32>() + space * units.len().saturating_sub(1) as f32;
            let anchor = crate::inline::units_unmeasured(flow, style).len();
            let height = units
                .iter()
                .flat_map(|u| u.pieces.iter().map(|(_, font, _)| font.size))
                .fold(0.0, f32::max);
            let margins = group.last().map_or([0.0; 2], |s| s.float_margins);
            let initial = group.iter().map(|s| usize::from(s.initial)).max().unwrap_or(0);
            floats.push(InlineFloat {
                units,
                side,
                width,
                anchor,
                height,
                margins,
                initial,
            });
        }
        group.clear();
    };
    for span in spans {
        match span.float {
            Some(side) if group.first().is_none_or(|g| g.float == Some(side)) => group.push(span.clone()),
            Some(_) => {
                close(&mut group, &flow, &mut floats);
                group.push(span.clone());
            }
            None => {
                close(&mut group, &flow, &mut floats);
                flow.push(span.clone());
            }
        }
    }
    close(&mut group, &flow, &mut floats);
    (Some(flow), floats)
}

/// The line of `lines` the unit of the flow numbered `anchor` (counted as `floats_of` counts: a tail or a cut piece is the unit
/// before) stands on; the last line for one past the end.
pub(super) fn line_of(lines: &[Vec<Unit>], anchor: usize) -> usize {
    let mut seen = 0;
    for (index, line) in lines.iter().enumerate() {
        let new = line.iter().filter(|u| !u.tail && !u.more).count();
        if anchor < seen + new {
            return index;
        }
        seen += new;
    }
    lines.len().saturating_sub(1)
}

/// `line` with its floats `here` put among its units where they stand in the text, and where each unit is drawn: the line's own
/// from `x` with `gap` between them (or where `visual` puts them), a float at the left from `edges.0`, at the right ending at
/// `edges.1`, `space` between floats side by side; `first` the number of the flow's first unit on the line (as `line_of` counts);
/// `drops_of` how far each float's baseline is below the line's (an initial letter). Its units, their places, their drops.
fn put_floats(
    line: &[Unit],
    here: &[&InlineFloat],
    visual: Option<Vec<f32>>,
    (x, gap): (f32, f32),
    edges: (f32, f32),
    space: f32,
    (first, drops_of): (usize, &[f32]),
) -> (Vec<Unit>, Vec<f32>, Vec<f32>) {
    // where the line's own units are drawn
    let own: Vec<f32> = visual.unwrap_or_else(|| {
        let mut at = x;
        line.iter()
            .map(|u| {
                let here = at;
                at += u.width + if u.space { gap } else { 0.0 };
                here
            })
            .collect()
    });
    // where each float is drawn, its units side by side
    let (mut left, mut right) = (edges.0, edges.1);
    let mut placed: Vec<Vec<f32>> = Vec::new();
    for float in here {
        let start = match float.side {
            FloatSide::Left => {
                let start = left + float.margins[0];
                left += float.taken(space);
                start
            }
            FloatSide::Right => {
                let start = right - float.margins[1] - float.width;
                right -= float.taken(space);
                start
            }
        };
        let mut at = start;
        placed.push(
            float
                .units
                .iter()
                .map(|u| {
                    let here = at;
                    at += u.width + space;
                    here
                })
                .collect(),
        );
    }
    // the line's units with the floats among them, in the text's order: a float before the first unit of the flow it precedes
    let mut units = Vec::with_capacity(line.len() + here.iter().map(|f| f.units.len()).sum::<usize>());
    let mut places = Vec::with_capacity(units.capacity());
    let mut drops = Vec::with_capacity(units.capacity());
    let mut seen = first;
    let mut floats = here.iter().zip(&placed).zip(drops_of).peekable();
    for (unit, at) in line.iter().zip(&own) {
        let new = !unit.tail && !unit.more;
        while let Some(((float, at), drop)) = floats.peek() {
            if new && float.anchor <= seen {
                units.extend(float.units.iter().cloned());
                places.extend(at.iter().copied());
                drops.extend(std::iter::repeat_n(**drop, float.units.len()));
                floats.next();
            } else {
                break;
            }
        }
        if new {
            seen += 1;
        }
        units.push(unit.clone());
        places.push(*at);
        drops.push(0.0);
    }
    for ((float, at), drop) in floats {
        units.extend(float.units.iter().cloned());
        places.extend(at.iter().copied());
        drops.extend(std::iter::repeat_n(*drop, float.units.len()));
    }
    (units, places, drops)
}

/// Where each unit of `line` starts, from `x`, when the line is drawn in an order other than its text's: a paragraph written right
/// to left, or one with a run of the other direction (`Unit::at`, as parley put them). The units drawn left to right by their
/// places, `gap` between two that are apart in the text or follow each other with a space; `None` for a line drawn as its text goes.
/// The places of a line's units as parley put them (`lefts`, from the line's start) from `x`, each moved on by `stretch` for each
/// space to its left on the line (a justified line's spaces stretched: `Builder::paragraph_of`). A space is where a unit a space
/// follows meets the next in the text, on whichever side of it the next is drawn (a line of both directions).
pub(super) fn parley_places(line: &[Unit], lefts: &[f32], x: f32, stretch: f32) -> Vec<f32> {
    // each space's place: the left edge of the unit right of it
    let spaces: Vec<f32> = (0..line.len().saturating_sub(1))
        .filter(|&i| line[i].space)
        .map(|i| lefts[i].max(lefts[i + 1]))
        .collect();
    lefts
        .iter()
        .map(|&left| x + left + stretch * spaces.iter().filter(|&&s| s <= left).count() as f32)
        .collect()
}

pub(super) fn visual_places(line: &[Unit], x: f32, gap: f32, rtl: bool) -> Option<Vec<f32>> {
    if !rtl && line.windows(2).all(|w| w[0].at <= w[1].at) {
        return None;
    }
    let mut order: Vec<usize> = (0..line.len()).collect();
    order.sort_by(|&a, &b| line[a].at.total_cmp(&line[b].at));
    let mut places = vec![0.0; line.len()];
    let mut at = x;
    for (k, &i) in order.iter().enumerate() {
        places[i] = at;
        at += line[i].width;
        if let Some(&next) = order.get(k + 1) {
            let (low, high) = (i.min(next), i.max(next));
            if high != low + 1 || line[low].space {
                at += gap;
            }
        }
    }
    Some(places)
}

/// What blocks laid out in a region of their own made (`Builder::lay_out_region`): their page (what is drawn, their words with their
/// numbers counted from 0, links, formulas, text), how tall they are, how many words they hold, how wide their content is (the right
/// edge of their widest line), and the pixels their pictures decode. Put anywhere, as often as wanted (`Builder::put_region`).
#[derive(Clone)]
pub(super) struct Region {
    pub(super) page: LaidPage,
    pub(super) height: f32,
    pub(super) words: usize,
    pub(super) pixels: u64,
    pub(super) extent: f32,
    /// The left edge of its leftmost word, in points (0 with none): with `extent`, the width of its content, however its lines are
    /// placed across it.
    pub(super) start: f32,
}

impl Region {
    /// The lowest height, no lower than `room`, at which the region can be cut between its lines: under a line of its words, its
    /// formulas and its pictures, none of them crossing it (a table's row broken across pages, `Builder::put_grid`). `None` when even
    /// its first line goes below `room`.
    pub(super) fn cut_within(&self, room: f32) -> Option<f32> {
        let mut spans: Vec<(f32, f32)> = self
            .page
            .words
            .iter()
            .map(|w| (w.rect.top as f32 / UNITS, w.rect.bottom as f32 / UNITS))
            .chain(
                self.page
                    .formulas
                    .iter()
                    .map(|f| (f.rect.top as f32 / UNITS, f.rect.bottom as f32 / UNITS)),
            )
            .chain(self.page.page.picture_spans())
            .collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        // the lines as the stretches no cut may cross, overlapping ones joined
        let mut cut = None;
        let mut reach: Option<f32> = None;
        for (top, bottom) in spans {
            match reach {
                Some(low) if top < low => reach = Some(low.max(bottom)),
                _ => {
                    if let Some(low) = reach
                        && low <= room
                    {
                        cut = Some(low);
                    }
                    reach = Some(bottom);
                }
            }
        }
        if let Some(low) = reach
            && low <= room
        {
            cut = Some(low);
        }
        cut.filter(|c| *c > 0.0)
    }

    /// The region cut in two at the height `at` (`cut_within`): what lies above it, and the rest moved up by `at`. Its words keep their
    /// numbers, counted from the region's first, so that the pieces are counted as the whole is (`Builder::put_region_from`).
    pub(super) fn split(&self, at: f32) -> (Region, Region) {
        let line = (at * UNITS).round() as i32;
        let up = |r: Rect| Rect {
            top: r.top - line,
            bottom: r.bottom - line,
            ..r
        };
        let (top_page, low_page) = self.page.page.clone().split_at(at);
        let mut above = LaidPage {
            page: top_page,
            words: Vec::new(),
            numbers: Vec::new(),
            starts: Vec::new(),
            text: String::new(),
            formulas: Vec::new(),
            links: Vec::new(),
            ..self.page.clone()
        };
        let mut below = LaidPage {
            page: low_page,
            words: Vec::new(),
            numbers: Vec::new(),
            starts: Vec::new(),
            text: String::new(),
            formulas: Vec::new(),
            links: Vec::new(),
            ..self.page.clone()
        };
        for (word, number) in self.page.words.iter().zip(&self.page.numbers) {
            if word.rect.top < line {
                above.words.push(word.clone());
                above.numbers.push(*number);
            } else {
                below.words.push(Word {
                    rect: up(word.rect),
                    ..word.clone()
                });
                below.numbers.push(*number);
            }
        }
        let numbered = |numbers: &[Option<usize>]| {
            let mut seen: Vec<usize> = numbers.iter().flatten().copied().collect();
            seen.dedup();
            seen
        };
        let (mine, theirs) = (numbered(&above.numbers), numbered(&below.numbers));
        for &start in &self.page.starts {
            if theirs.contains(&start) && !mine.contains(&start) {
                below.starts.push(start);
            } else {
                above.starts.push(start);
            }
        }
        for formula in &self.page.formulas {
            if formula.rect.top < line {
                above.formulas.push(formula.clone());
            } else {
                below.formulas.push(Placed {
                    rect: up(formula.rect),
                    ..formula.clone()
                });
            }
        }
        for (rect, link) in &self.page.links {
            if rect.top < line {
                above.links.push((*rect, Arc::clone(link)));
            } else {
                below.links.push((up(*rect), Arc::clone(link)));
            }
        }
        // its text: as many of its words as are counted above, the rest below
        let tokens: Vec<&str> = self.page.text.split_whitespace().collect();
        let split = mine.len().min(tokens.len());
        above.text = tokens[..split].join(" ");
        below.text = tokens[split..].join(" ");
        let words_above = mine.len().min(self.words);
        (
            Region {
                page: above,
                height: at,
                words: words_above,
                pixels: self.pixels,
                ..*self
            },
            Region {
                page: below,
                height: (self.height - at).max(0.0),
                words: self.words - words_above,
                pixels: 0,
                ..*self
            },
        )
    }
}

/// What the laying out has made so far.
pub(super) struct Builder {
    pub(super) pages: Vec<LaidPage>,
    pub(super) page: LaidPage,
    pub(super) y: f32,
    pub(super) contents: Vec<ContentsItem>,
    /// Marks met whose page is the page of the next thing laid out.
    pub(super) pending: Vec<(usize, String)>,
    /// The current page is the cover (no number on it).
    pub(super) cover: bool,
    pub(super) limit: usize,
    /// The page and its margins, in points, for the size of the text.
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) side: f32,
    pub(super) top: f32,
    pub(super) foot: f32,
    /// The words laid out so far (a broken word once).
    pub(super) words: usize,
    /// Whether blocks of code are drawn on a backdrop (`set_code_backdrop`), and the backdrop of the one being laid out: its colour and
    /// its left edge and width.
    pub(super) backdrop: bool,
    pub(super) code: Option<([u8; 3], f32, f32)>,
    /// The backdrop drawn for that block on this page: where it is among the page's items, and its foot.
    pub(super) backdrop_box: Option<(usize, f32)>,
    /// Whether a paragraph set left only by its book is justified all the same (`set_justify`).
    pub(super) justify: bool,
    /// Pictures in lines with no alignment of their book's aligned (`InlinePicture::rise_now`, the look's `pictures`).
    pub(super) pictures: bool,
    /// The floats of the paragraph laid out next (`paragraph`, taken by `paragraph_of`).
    pub(super) floats: Vec<InlineFloat>,
    /// The blocks that float on this page (`float`): the lines beside them are shortened to their bottoms.
    pub(super) excluded: Vec<Exclusion>,
    /// Whether a paragraph with nothing to show where it begins gets the core's indent (`set_mark_paragraphs`).
    pub(super) mark: bool,
    /// The room a paragraph kept with what follows it (a heading, a caption) needs below it: two lines, or the start of a table.
    pub(super) follow: f32,
    /// The insets of the boxes open (`Block::Open`), innermost last: what a paragraph inside them is set in by.
    pub(super) boxes: Vec<Insets>,
    /// Whether each of `boxes` has a frame drawn round it.
    pub(super) framed: Vec<bool>,
    /// The margins waiting to be given (CSS 2.1 §8.3.1: the largest of the positive ones that adjoin, and the most negative of the
    /// negative ones, `negative`; their sum is the space given), from the boxes' tops and bottoms; given before the next thing put
    /// (`give_margin`), dropped at a new page the book asks for.
    pub(super) margin: f32,
    pub(super) negative: f32,
    /// What the sizes of the paragraphs are multiplied by (`size_factor`).
    pub(super) factor: f32,
    /// Where the last table ended, while nothing but space has come after it (for the room after it, `ROOM_AFTER_TABLE`).
    pub(super) after_table: Option<f32>,
    /// A paragraph kept with what follows it (a heading) was the last laid out, nothing but space and marks after it: a picture
    /// that follows may be made smaller to stay on its page (`PICTURE_SQUEEZE`).
    pub(super) after_keep: bool,
    /// Where the text since the last page break the book asked for (or the start of the part) began: the page and the height.
    pub(super) broke_at: (usize, f32),
    /// Whether the next word counted begins a paragraph (`LaidPage::starts`).
    pub(super) starting: bool,
    /// The pixels the pictures of this page decode when it is drawn (`MAX_PAGE_PIXELS`).
    pub(super) page_pixels: u64,
    /// Laying out a table's cell (`lay_out_region`): a word too long for the cell is hyphenated where its language allows, set
    /// justified or not.
    pub(super) in_cell: bool,
    /// The most a picture may be tall: a page's height, in a region (a table's cell, which has no height of its own) the page's
    /// round it.
    pub(super) tallest: f32,
    /// The frames open (boxes with lines or a background), outermost first: where each stands across the page, where its part on this page begins, and
    /// whether its top is on this page.
    pub(super) frames: Vec<OpenFrame>,
}

/// A frame being laid out (`Builder::frames`).
pub(super) struct OpenFrame {
    pub(super) left: f32,
    pub(super) right: f32,
    pub(super) top: f32,
    pub(super) first: bool,
    pub(super) edges: [Option<Edge>; 4],
    pub(super) background: Option<[u8; 3]>,
    /// Where on this page its background goes in the list of what is drawn: under what was put after it opened.
    pub(super) under: usize,
}

/// The left and right insets of a paragraph of `style` in points, the text `full` points wide: what its margins give, never less than
/// what they give without the room a width leaves (`Style::least`, when the text is narrower than the width), nor less than none.
pub(crate) fn inset_points(style: &Insets, full: f32, outside: f32) -> (f32, f32) {
    let [least_left, least_right, least_left_share, least_right_share] = style.least;
    // a negative margin sets a block out past the text's edge (CSS 2.1 §8.3), as far as the page's margin, `outside`, and no further:
    // its text kept on the page
    (
        (style.left + style.left_share * full)
            .max(least_left + least_left_share * full)
            .max(-outside),
        (style.right + style.right_share * full)
            .max(least_right + least_right_share * full)
            .max(-outside),
    )
}

impl Builder {
    /// The left edge of the lines of what is laid out now and their room, by the insets of the boxes it is in (`insets`), made
    /// smaller together when a large text would leave them most of the line.
    pub(super) fn text_span(&self) -> (f32, f32) {
        self.span_of(&self.insets())
    }

    /// The insets of what is laid out now: those of the boxes it is in (`boxes`, `Block::Open`), none outside every box.
    pub(super) fn insets(&self) -> Insets {
        self.boxes.last().copied().unwrap_or_default()
    }

    /// The insets of a table until tables are laid out as boxes (docs/internal/layout.md, step 5): its own at the left (the
    /// reader's, `Table::left`), or, with none, those of the boxes it is in, as they were when a paragraph's own insets came first.
    pub(super) fn table_insets(&self, table: &Table) -> Insets {
        if table.left == 0.0 {
            self.insets()
        } else {
            Insets {
                left: table.left,
                ..Insets::default()
            }
        }
    }

    /// As `text_span`, for insets given.
    pub(super) fn span_of(&self, insets: &Insets) -> (f32, f32) {
        let insets_of = insets;
        let full = self.width - 2.0 * self.side;
        let (left, right) = inset_points(insets, full, self.side);
        let insets = left + right;
        let shrink = if insets > full * MOST_INSET && !insets_of.fitted {
            full * MOST_INSET / insets
        } else {
            1.0
        };
        // a column never narrower than four ems, unless its region is (a table's narrow cell: its text would be pushed out of it)
        (
            self.side + left * shrink,
            (full - insets * shrink).max((SIZE * 4.0).min(full)),
        )
    }

    /// The backdrop of a block of code from `top` down to `bottom` on the current page.
    pub(super) fn shade(&mut self, top: f32, bottom: f32) {
        if let Some((colour, x, w)) = self.code
            && bottom > top
        {
            // one backdrop for the block on this page, grown line by line (a box a line left hairlines of the page between them)
            if let Some((index, foot)) = self.backdrop_box
                && (top - foot).abs() < 0.01
                && self.page.page.grow_rect(index, foot, bottom)
            {
                self.backdrop_box = Some((index, bottom));
                return;
            }
            self.page.page.rect(x, top, w, bottom - top, Some(colour), None);
            self.backdrop_box = self.page.page.last_item().map(|index| (index, bottom));
        }
    }

    /// A page break the book asks for (`Block::Break`): a new page, unless the text since the last one is short and on this page
    /// while `set_mark_paragraphs` is on (`SHORT_BREAK`); then the text goes on, and the next break is measured from here.
    pub(super) fn page_break(&mut self) {
        let (page, y) = self.broke_at;
        let short = page == self.pages.len() && self.y - y < (self.bottom() - self.top) * SHORT_BREAK;
        if self.mark && short {
            self.broke_at = (self.pages.len(), self.y);
            return;
        }
        self.new_page();
        self.broke_at = (self.pages.len(), self.y);
    }

    /// A line across the text, set in by `left` and `right` points (`hr`), not at the top of a page.
    /// A line across the text, set in as a paragraph of `style` is (`insets`), but not narrowed to keep the text's room
    /// (`text_span`), as it holds no text; never shorter than a few points.
    pub(super) fn rule(&mut self) {
        if self.y <= self.top || self.full() {
            return;
        }
        let full = self.width - 2.0 * self.side;
        let (left, right) = inset_points(&self.insets(), full, self.side);
        let width = (full - left - right).max(SIZE);
        let x = self.side + left.min(full - width);
        if self.y + RULE_ROOM > self.bottom() {
            return;
        }
        let y = self.y + RULE_ROOM / 2.0;
        self.page.page.line((x, y), (x + width, y), TABLE_LINE, 0.75);
        self.y += RULE_ROOM;
    }

    /// The backdrop a paragraph of `style` is drawn on: a line of code's while blocks of code are drawn on one (its book's colour or
    /// the core's), the background a book gives a block of text (`background-color` of a box set apart).
    pub(super) fn backdrop_of(&self, style: &Style) -> Option<[u8; 3]> {
        match (style.code, self.backdrop) {
            (true, true) => Some(style.shade.unwrap_or(CODE_SHADE)),
            (true, false) => None,
            (false, _) => style.shade,
        }
    }

    /// What comes next is (or is not) on a backdrop (a block of code, a box of text with a background): a block begins with room
    /// above it on its backdrop, and ends with room below it; the next with another colour or edges is a block of its own.
    pub(super) fn code_or_not(&mut self, style: Option<&Style>) {
        let room = SIZE * CODE_ROOM;
        let wanted = style.and_then(|s| {
            let colour = self.backdrop_of(s)?;
            let (left, width) = self.text_span();
            let pad = SIZE * CODE_SIDE;
            Some((colour, left - pad, width + 2.0 * pad))
        });
        let end = |builder: &mut Self| {
            if builder.y > builder.top && builder.y + room <= builder.bottom() {
                builder.shade(builder.y, builder.y + room);
                builder.y += room;
            }
            builder.code = None;
        };
        match (wanted, self.code) {
            (Some(wanted), Some(now)) if wanted == now => {}
            (Some(wanted), now) => {
                if now.is_some() {
                    end(self);
                }
                self.code = Some(wanted);
                self.backdrop_box = None;
                if self.y > self.top && self.y + room < self.bottom() {
                    self.shade(self.y, self.y + room);
                    self.y += room;
                }
            }
            (None, Some(_)) => end(self),
            (None, None) => {}
        }
    }
    pub(super) fn blank(&self) -> LaidPage {
        LaidPage {
            page: Page::new(self.width, self.height),
            words: Vec::new(),
            numbers: Vec::new(),
            starts: Vec::new(),
            text: String::new(),
            place: self.words,
            numbered: true,
            formulas: Vec::new(),
            links: Vec::new(),
        }
    }

    pub(super) fn full(&self) -> bool {
        self.pages.len() >= self.limit
    }

    /// Starts a new page, unless the current one is empty.
    pub(super) fn new_page(&mut self) {
        if self.page.page.is_empty() {
            // nothing on it yet: it starts where the book is now
            self.page.place = self.words;
            return;
        }
        // the frames open go on to the next page: their part on this one drawn, with no bottom
        self.frames_to(self.y, false);
        for frame in &mut self.frames {
            // its top drawn here only if a part of it was (`draw_frame`); else it is still to come
            frame.first &= self.y - frame.top < 1.0;
            frame.top = self.top;
            frame.under = 0;
        }
        let blank = self.blank();
        let mut done = std::mem::replace(&mut self.page, blank);
        // its number is drawn with it (`drawn`), from where it is in the book
        done.numbered = !self.cover;
        self.backdrop_box = None;
        self.cover = false;
        self.after_table = None;
        self.page_pixels = 0;
        self.pages.push(done);
        self.y = self.top;
        // a float does not cross a page's foot (`float`)
        self.excluded.clear();
    }

    /// A frame opens: it stands as wide as its box's content (the insets of the box innermost) and its padding, its top where the
    /// text is now.
    pub(super) fn frame(&mut self, frame: &Frame) {
        let (x, room) = self.span_of(&self.insets());
        self.frames.push(OpenFrame {
            left: x - frame.padding[0],
            right: x + room + frame.padding[1],
            top: self.y.max(self.top),
            first: true,
            edges: frame.edges,
            background: frame.background,
            under: self.page.page.items_len(),
        });
        // nested more than a page could show: the outermost are kept
        if self.frames.len() > MAX_FRAMES {
            self.frames.remove(0);
        }
    }

    /// The innermost frame closes: its part on this page drawn, with its bottom.
    pub(super) fn frame_end(&mut self) {
        if let Some(frame) = self.frames.pop() {
            self.draw_frame(&frame, self.y.min(self.bottom()), true);
        }
    }

    /// The part on this page of each frame open, down to `bottom` (`last`: with its bottom line).
    pub(super) fn frames_to(&mut self, bottom: f32, last: bool) {
        // the innermost first: an outer frame's background goes in before it in the list, so that the inner's place is kept
        let frames = std::mem::take(&mut self.frames);
        for frame in frames.iter().rev() {
            self.draw_frame(frame, bottom, last);
        }
        self.frames = frames;
    }

    /// The lines of `frame` on this page from its top here down to `bottom`: its top line only where it began, its bottom only where
    /// it ends; nothing for a part with no height (a frame that began at the foot of a page and whose text went on to the next).
    pub(super) fn draw_frame(&mut self, frame: &OpenFrame, bottom: f32, last: bool) {
        if bottom - frame.top < 1.0 {
            return;
        }
        let area = (frame.left, frame.top, frame.right - frame.left, bottom - frame.top);
        if let Some(fill) = frame.background {
            self.page.page.fill_under(frame.under, area, fill);
        }
        let [top, right, end, left] = frame.edges;
        self.edges(
            [top.filter(|_| frame.first), right, end.filter(|_| last), left],
            (frame.left, frame.top, frame.right - frame.left, bottom - frame.top),
        );
    }

    /// The nodes of a box tree (`boxes`), in order: a leaf laid out as its block is (`block`); a box's frame opened, its children
    /// laid out, its frame closed. The same, step by step, as laying out the readers' flat list was: a box opens and closes where its
    /// `Block::Frame` and `Block::FrameEnd` stood.
    /// `blocks` laid out in a region of their own, `width` points wide and as tall as they make it, from its top left: no margins
    /// round it and no page break in it, its words numbered from 0, its text at `scale` of the core's size, the reader's settings
    /// this layout's but that the reader's justification and marks are not asked for (a table's cell is set as its book sets it), a
    /// word too long for it hyphenated. For
    /// what a layout of its own holds inside a page: a table's cell (`docs/internal/layout.md`, step 5). Put where its place is by
    /// `put_region`.
    pub(super) fn lay_out_region(&self, blocks: &[Block], width: f32, scale: f32) -> Region {
        let mut region = Builder::for_region(width, Some(self));
        region.factor = scale;
        region.justify = false;
        region.mark = false;
        region.in_cell = true;
        region.lay_out_nodes(&crate::boxes::tree_of(blocks), blocks);
        let extent = region
            .page
            .words
            .iter()
            .map(|w| w.rect.right as f32 / UNITS)
            .fold(0.0, f32::max);
        let start = region
            .page
            .words
            .iter()
            .map(|w| w.rect.left as f32 / UNITS)
            .fold(f32::INFINITY, f32::min);
        Region {
            height: region.y,
            words: region.words,
            pixels: region.page_pixels,
            extent,
            start: if start.is_finite() { start } else { 0.0 },
            page: region.page,
        }
    }

    /// A layout for a region `width` points wide and unbounded below, its words counted from 0, its look `outer`'s (with none, the
    /// core's own).
    pub(super) fn for_region(width: f32, outer: Option<&Builder>) -> Builder {
        Builder {
            pages: Vec::new(),
            page: LaidPage {
                page: Page::new(width, f32::MAX),
                words: Vec::new(),
                numbers: Vec::new(),
                starts: Vec::new(),
                text: String::new(),
                place: outer.map_or(0, |o| o.words),
                numbered: false,
                formulas: Vec::new(),
                links: Vec::new(),
            },
            y: 0.0,
            contents: Vec::new(),
            pending: Vec::new(),
            cover: false,
            limit: 1,
            width,
            height: f32::MAX,
            side: 0.0,
            top: 0.0,
            foot: 0.0,
            words: 0,
            backdrop: outer.is_some_and(|o| o.backdrop),
            justify: outer.is_none_or(|o| o.justify),
            pictures: outer.is_none_or(|o| o.pictures),
            floats: Vec::new(),
            excluded: Vec::new(),
            mark: outer.is_some_and(|o| o.mark),
            factor: outer.map_or(1.0, |o| o.factor),
            after_table: None,
            broke_at: (0, 0.0),
            starting: false,
            page_pixels: 0,
            code: None,
            backdrop_box: None,
            follow: outer.map_or(SIZE * LEADING * 2.0, |o| o.follow),
            margin: 0.0,
            negative: 0.0,
            boxes: Vec::new(),
            framed: Vec::new(),
            after_keep: false,
            in_cell: false,
            tallest: outer.map_or(f32::MAX, |o| (o.bottom() - o.top).min(o.tallest)),
            frames: Vec::new(),
        }
    }

    /// What `lay_out_region` made, put on this page with its top left at (`x`, `y`): its drawing, its words, the starts of its
    /// paragraphs, its links and formulas, all moved there, its text after the page's. When `count`, its words are numbered on from
    /// this layout's count and counted; else (a table's header drawn again on the next page) they have no numbers, begin no
    /// paragraph and report no formula.
    pub(super) fn put_region(&mut self, region: &Region, x: f32, y: f32, count: bool) {
        let base = self.words;
        self.put_region_from(region, x, y, count, base);
        if count {
            self.words += region.words;
        }
    }

    /// `put_region` with its words numbered from `base` and the count of words not moved on: a piece of a cell broken across pages,
    /// its words numbered as in the whole cell (`Region::split`), the count moved on once the whole row is put (`Builder::put_grid`).
    pub(super) fn put_region_from(&mut self, region: &Region, x: f32, y: f32, count: bool, base: usize) {
        let page = region.page.clone();
        let (dx, dy) = ((x * UNITS).round() as i32, (y * UNITS).round() as i32);
        let moved = |r: Rect| Rect {
            left: r.left + dx,
            top: r.top + dy,
            right: r.right + dx,
            bottom: r.bottom + dy,
        };
        self.page.page.append_shifted(page.page, x, y);
        self.page.words.extend(page.words.into_iter().map(|w| Word {
            rect: moved(w.rect),
            ..w
        }));
        self.page
            .numbers
            .extend(page.numbers.into_iter().map(|n| n.filter(|_| count).map(|n| n + base)));
        if count {
            self.page.starts.extend(page.starts.into_iter().map(|s| s + base));
            self.page.formulas.extend(page.formulas.into_iter().map(|f| Placed {
                rect: moved(f.rect),
                id: FormulaId {
                    word: f.id.word + base,
                    ..f.id
                },
                ..f
            }));
        }
        self.page
            .links
            .extend(page.links.into_iter().map(|(r, l)| (moved(r), l)));
        if !page.text.is_empty() {
            if !self.page.text.is_empty() && !self.page.text.ends_with('\n') {
                self.page.text.push(' ');
            }
            self.page.text.push_str(&page.text);
        }
        self.page_pixels += region.pixels;
    }

    pub(super) fn lay_out_nodes(&mut self, nodes: &[crate::boxes::Node<'_>], blocks: &[Block]) {
        use crate::boxes::Node;
        for node in nodes {
            if self.full() {
                return;
            }
            match node {
                Node::Leaf(index) => {
                    let Some(block) = blocks.get(*index) else { continue };
                    // what follows it in the part, past spaces, marks and the starts and ends of boxes with no frame (a frame's start
                    // or end is no block that can be kept with)
                    let (mut depth, mut out) = (0usize, 0usize);
                    let next = blocks[index + 1..].iter().find(|b| match b {
                        Block::Space(_) | Block::Mark { .. } | Block::Anchor { .. } => false,
                        Block::Open(style)
                            if !(style.edges.iter().any(Option::is_some) || style.background.is_some()) =>
                        {
                            depth += 1;
                            false
                        }
                        Block::Close if depth > 0 => {
                            depth -= 1;
                            false
                        }
                        Block::Close => {
                            // the end of a box this one is in
                            out += 1;
                            self.framed.len().checked_sub(out).is_some_and(|i| self.framed[i])
                        }
                        _ => true,
                    });
                    self.block(block, next);
                }
                Node::Box(inner) if inner.style.float.is_some() && self.height != f32::MAX => {
                    if let Some(side) = inner.style.float {
                        self.float(inner, side, blocks);
                    }
                }
                Node::Box(inner) => {
                    let style = inner.style;
                    // below the floats it clears (`clear`)
                    let floor = self.below_floats(style.clear);
                    if floor > self.y {
                        self.y = floor;
                        self.margin = 0.0;
                        self.negative = 0.0;
                    }
                    // its margins collapse with those that adjoin them: above, with the margin waiting; below, with its last
                    // child's (a box left open by the part gives none below)
                    self.adjoin(style.margin[0]);
                    // one its book keeps whole (`break-inside: avoid`): begun on the next page when it does not fit below what is on
                    // this one but fits on a page; not in a region (a table's cell), which has no pages
                    if style.unbroken && self.height != f32::MAX && !self.page.page.is_empty() {
                        let height = self.height_of(node, blocks);
                        if height <= self.bottom() - self.top
                            && self.y + self.margin + self.negative + height > self.bottom()
                        {
                            self.new_page();
                            if self.full() {
                                return;
                            }
                        }
                    }
                    let outer = self.boxes.last().copied().unwrap_or_default();
                    self.boxes.push(nested(&outer, style));
                    // a box with lines or a background drawn round it (a frame): round its padding, at its insets
                    let framed = style.edges.iter().any(Option::is_some) || style.background.is_some();
                    self.framed.push(framed);
                    let frame = framed.then(|| Frame {
                        padding: [style.padding[3], style.padding[1]],
                        edges: style.edges,
                        background: style.background,
                    });
                    if let Some(frame) = &frame {
                        self.open_frame(frame);
                    }
                    // a flex container's items (CSS Flexbox 1, the part books use): in a column, as wide as their content and placed
                    // across it (`align-items`), their margins kept apart (§4.2: they do not collapse); a row's are laid out as blocks
                    let column = style.flex.filter(|f| f.column);
                    let fitted: Vec<Option<BoxStyle>> = match column {
                        Some(flex) if flex.align != FlexPlace::Stretch => inner
                            .children
                            .iter()
                            .map(|c| self.fitted(c, flex.align, blocks))
                            .collect(),
                        _ => Vec::new(),
                    };
                    let items: Vec<crate::boxes::Node<'_>> = if fitted.iter().any(Option::is_some) {
                        inner
                            .children
                            .iter()
                            .zip(&fitted)
                            .map(|(child, fit)| match (child, fit) {
                                (crate::boxes::Node::Box(b), Some(style)) => {
                                    crate::boxes::Node::Box(crate::boxes::BlockBox { style, ..b.clone() })
                                }
                                _ => child.clone(),
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };
                    let children = if items.is_empty() {
                        &inner.children[..]
                    } else {
                        &items[..]
                    };
                    // a least height (`min-height`, CSS 2.1 §10.7) on a page: the room its children leave below them, before them as
                    // much as a flex column puts there (`justify-content`), no further than the page's foot (a box is not carried
                    // blank onto a page of its own); the margins below its last child kept inside it (§8.3.1)
                    let least = style
                        .min_height
                        .filter(|_| self.height != f32::MAX)
                        .map(|(points, share)| {
                            self.give_margin();
                            let least = points + share * (self.bottom() - self.top);
                            let content = self.items_height(children, blocks, column.is_some());
                            let extra = (least - content).min(self.bottom() - self.y - content).max(0.0);
                            let before = match column.map(|f| f.justify) {
                                Some(FlexPlace::Center) => extra / 2.0,
                                Some(FlexPlace::End) => extra,
                                _ => 0.0,
                            };
                            self.y += before;
                            (self.pages.len(), self.y - before + content + extra)
                        });
                    match style.flex.filter(|f| !f.column) {
                        Some(row) => self.flex_row(children, blocks, row),
                        None => self.lay_out_items(children, blocks, column.is_some()),
                    }
                    if let Some((page, end)) = least {
                        self.give_margin();
                        if self.pages.len() == page && self.y < end {
                            self.y = end;
                        }
                    }
                    self.framed.pop();
                    self.boxes.pop();
                    if inner.closed {
                        if let Some(frame) = &frame {
                            if self.full() {
                                return;
                            }
                            self.close_frame(frame.edges[2].is_some());
                        }
                        self.adjoin(style.margin[2]);
                    }
                }
            }
        }
    }

    /// `items` laid out, a flex column's (`flex`) with their margins kept apart (CSS Flexbox 1 §4.2), else as any blocks.
    pub(super) fn lay_out_items(&mut self, items: &[crate::boxes::Node<'_>], blocks: &[Block], flex: bool) {
        if !flex {
            self.lay_out_nodes(items, blocks);
            return;
        }
        self.give_margin();
        for item in items {
            if self.full() {
                return;
            }
            self.lay_out_nodes(std::slice::from_ref(item), blocks);
            self.give_margin();
        }
    }

    /// The items of a flex row (CSS Flexbox 1 §9, the part books use: one line, no `flex-grow`): side by side, each as wide as its
    /// `flex-basis` (a share of the row's width), else its `width`, else its content needs (§9.2, max-content: its words' extent, its
    /// picture's width); when they are wider than the row together, each made narrower by its share of their widths (§9.7,
    /// `flex-shrink: 1`), no narrower than two ems; the room left put as `justify-content` says, each placed across the row by
    /// `align-items`; from the row's end with `row-reverse`. Their words are counted in the order of the text. A row that does not fit
    /// below what is on the page goes to the next; one taller than a page, or of items too many to stand at two ems, is laid out as
    /// blocks, one under another. An item's padding and lines are not drawn (as a float's).
    pub(super) fn flex_row(&mut self, items: &[crate::boxes::Node<'_>], blocks: &[Block], flex: Flex) {
        use crate::boxes::Node;
        // what is drawn is an item; a mark, an anchor, a space (no box's content, §4: white space is no item) is laid out before the row
        let drawn = |node: &&Node<'_>| match node {
            Node::Box(_) => true,
            Node::Leaf(i) => !matches!(
                blocks.get(*i),
                None | Some(
                    Block::Space(_) | Block::Mark { .. } | Block::Anchor { .. } | Block::Open(_) | Block::Close
                )
            ),
        };
        let rest: Vec<Node<'_>> = items.iter().filter(|n| !drawn(n)).cloned().collect();
        self.lay_out_nodes(&rest, blocks);
        let items: Vec<Node<'_>> = items.iter().filter(drawn).cloned().collect();
        let items = &items[..];
        self.give_margin();
        let (left, room) = self.text_span();
        let least = 2.0 * SIZE;
        // each item: its content (its children, or itself when it is no box), its margins at the left and right, above and below
        let parts: Vec<(&[Node<'_>], [f32; 4], Option<&BoxStyle>)> = items
            .iter()
            .map(|item| match item {
                Node::Box(inner) => {
                    let st = inner.style;
                    let side = |i: usize| st.margin[i] + st.margin_share[i] * room;
                    (
                        &inner.children[..],
                        [st.margin[0], side(1), st.margin[2], side(3)],
                        Some(st),
                    )
                }
                Node::Leaf(_) => (std::slice::from_ref(item), [0.0; 4], None),
            })
            .collect();
        if parts.is_empty() || parts.len() as f32 * least > room {
            self.lay_out_items(items, blocks, false);
            return;
        }
        // their widths before the row's room is shared out (§9.2)
        let bases: Vec<f32> = parts
            .iter()
            .map(|(content, margins, style)| {
                let given = style
                    .and_then(|st| st.basis.or(st.width))
                    .map(|(points, share)| points + share * room);
                let width = given.unwrap_or_else(|| {
                    let picture = content.iter().find_map(|node| match node {
                        Node::Leaf(i) => match blocks.get(*i) {
                            Some(Block::Picture(image, fit)) => self.picture_size(image.as_ref(), fit).map(|(w, _)| w),
                            _ => None,
                        },
                        Node::Box(_) => None,
                    });
                    picture.unwrap_or_else(|| {
                        let wide = self.region_of_nodes(content, blocks, room);
                        if wide.extent > 0.0 { wide.extent + 1.0 } else { room }
                    })
                });
                width.clamp(least, (room - margins[1] - margins[3]).max(least))
            })
            .collect();
        let taken: f32 = bases.iter().sum::<f32>() + parts.iter().map(|(_, m, _)| m[1] + m[3]).sum::<f32>();
        let free = room - taken;
        // too wide together: each narrower by its share (§9.7, scaled by its width), no narrower than `least`
        let widths: Vec<f32> = if free < 0.0 {
            let sum: f32 = bases.iter().sum();
            bases
                .iter()
                .map(|b| (b + free * b / sum.max(f32::EPSILON)).max(least))
                .collect()
        } else {
            bases
        };
        let free =
            (room - widths.iter().sum::<f32>() - parts.iter().map(|(_, m, _)| m[1] + m[3]).sum::<f32>()).max(0.0);
        let regions: Vec<Region> = parts
            .iter()
            .zip(&widths)
            .map(|((content, _, _), width)| self.region_of_nodes(content, blocks, *width))
            .collect();
        let high = |i: usize| parts[i].1[0] + regions[i].height + parts[i].1[2];
        let height = (0..parts.len()).map(high).fold(0.0, f32::max);
        if height > self.bottom() - self.top {
            self.lay_out_items(items, blocks, false);
            return;
        }
        if self.y + height > self.bottom() && !self.page.page.is_empty() {
            self.new_page();
            if self.full() {
                return;
            }
        }
        // where each stands across the row, from its start (its end with `row-reverse`)
        let start = match flex.justify {
            FlexPlace::Center => free / 2.0,
            FlexPlace::End => free,
            _ => 0.0,
        };
        let mut xs = Vec::with_capacity(parts.len());
        let mut x = start;
        for (i, (_, margins, _)) in parts.iter().enumerate() {
            let (before, after) = if flex.reverse {
                (margins[1], margins[3])
            } else {
                (margins[3], margins[1])
            };
            let at = x + before;
            xs.push(if flex.reverse {
                left + room - at - widths[i]
            } else {
                left + at
            });
            x = at + widths[i] + after;
        }
        let top = self.y;
        for (i, region) in regions.iter().enumerate() {
            let room_across = height - high(i);
            let down = match flex.align {
                FlexPlace::Center => room_across / 2.0,
                FlexPlace::End => room_across,
                _ => 0.0,
            };
            self.put_region(region, xs[i], top + parts[i].1[0] + down, true);
        }
        self.y = top + height;
    }

    /// How tall `items` are when laid out at this point's width and insets (`lay_out_items`), in a region of their own.
    pub(super) fn items_height(&self, items: &[crate::boxes::Node<'_>], blocks: &[Block], flex: bool) -> f32 {
        let mut region = Builder::for_region(self.width, Some(self));
        region.side = self.side;
        region.mark = false;
        region.in_cell = self.in_cell;
        region.boxes = self.boxes.clone();
        region.framed = self.framed.clone();
        region.lay_out_items(items, blocks, flex);
        region.give_margin();
        region.y
    }

    /// The style of an item of a flex column placed across it (`align`, `align-items` but `stretch`): as wide as its content needs
    /// (CSS Flexbox 1 §9.4: its max-content width), no wider than its own `width` or `max-width` and the column, at the column's start,
    /// centre or end (as `auto` margins place a block of a width, `book::nested`); `None` for an item that is no box (a paragraph
    /// alone, laid out as the column is wide), one that floats, or one already of a width with `auto` margins.
    pub(super) fn fitted(&self, item: &crate::boxes::Node<'_>, align: FlexPlace, blocks: &[Block]) -> Option<BoxStyle> {
        let crate::boxes::Node::Box(inner) = item else {
            return None;
        };
        let style = inner.style;
        if style.float.is_some() || (style.width.is_some() && (style.margin_auto[1] || style.margin_auto[3])) {
            return None;
        }
        let (_, room) = self.text_span();
        let sides =
            |i: usize| style.margin[i] + style.padding[i] + (style.margin_share[i] + style.padding_share[i]) * room;
        let most = (room - sides(1) - sides(3)).max(SIZE);
        let most = style
            .width
            .map_or(most, |(points, share)| (points + share * room).clamp(SIZE, most));
        let wide = self.region_of_nodes(&inner.children, blocks, most);
        let width = if wide.extent > 0.0 {
            (wide.extent + 1.0).min(most)
        } else {
            most
        };
        let mut fitted = style.clone();
        fitted.width = Some((width, 0.0));
        fitted.fitted = true;
        fitted.margin_auto[3] = matches!(align, FlexPlace::Center | FlexPlace::End);
        fitted.margin_auto[1] = matches!(align, FlexPlace::Center | FlexPlace::Start);
        Some(fitted)
    }

    /// How tall `node` is when laid out at this point's width and insets: in a region of its own, below no margin (nor its own
    /// below, which a page's foot takes), as this layout
    /// sets text (justified or not, its size); for a box kept whole (`BoxStyle::unbroken`).
    pub(super) fn height_of(&self, node: &crate::boxes::Node<'_>, blocks: &[Block]) -> f32 {
        let mut region = Builder::for_region(self.width, Some(self));
        region.side = self.side;
        region.mark = false;
        region.in_cell = self.in_cell;
        region.boxes = self.boxes.clone();
        region.framed = self.framed.clone();
        region.lay_out_nodes(std::slice::from_ref(node), blocks);
        region.y
    }

    /// A block that floats (CSS 2.1 §9.5), `inner` its box: laid out in a region of its own, as wide as its book gives (`width`) or
    /// as its content needs (shrink to fit, §10.3.5: its words' extent, its picture's width) within the room; put at the `side` of the
    /// text, as high as it may be below the floats it cannot stand beside (§9.5.1), on the next page when it does not fit on this one;
    /// kept (`excluded`) so that the lines beside it are shortened to its bottom. Its words numbered where it stands in the text.
    pub(super) fn float(&mut self, inner: &crate::boxes::BlockBox<'_>, side: FloatSide, blocks: &[Block]) {
        let style = inner.style;
        self.give_margin();
        let (left, room) = self.text_span();
        let side_margin = |i: usize| style.margin[i] + style.margin_share[i] * room;
        let (margin_left, margin_right) = (side_margin(3), side_margin(1));
        let most = (room - margin_left - margin_right).max(SIZE);
        // its width: its book's, else what its content needs
        let width = match style.width {
            Some((points, share)) => (points + share * room).clamp(SIZE, most),
            None => {
                let picture = inner.children.iter().find_map(|node| match node {
                    crate::boxes::Node::Leaf(i) => match blocks.get(*i) {
                        Some(Block::Picture(image, fit)) => self.picture_size(image.as_ref(), fit).map(|(w, _)| w),
                        _ => None,
                    },
                    crate::boxes::Node::Box(_) => None,
                });
                match picture {
                    Some(w) => w.min(most),
                    None => {
                        let wide = self.region_of_nodes(&inner.children, blocks, most);
                        if wide.extent > 0.0 {
                            (wide.extent + 1.0).min(most)
                        } else {
                            most
                        }
                    }
                }
            }
        };
        let region = self.region_of_nodes(&inner.children, blocks, width);
        let (margin_top, margin_bottom) = (style.margin[0], style.margin[2]);
        let height = margin_top + region.height + margin_bottom;
        // as high as it may: below the floats beside which it has no room
        let mut y = self.y;
        for _ in 0..16 {
            let (taken_left, taken_right) = self.beside(y, y + height, left, left + room);
            if room - taken_left - taken_right >= width + margin_left + margin_right {
                break;
            }
            match self
                .excluded
                .iter()
                .filter(|e| e.top < y + height && e.bottom > y)
                .map(|e| e.bottom)
                .reduce(f32::min)
            {
                Some(next) => y = next,
                None => break,
            }
        }
        // one that does not fit below on this page goes on to the next, if it fits on a page
        if y + height > self.bottom() && !self.page.page.is_empty() && height <= self.bottom() - self.top {
            self.new_page();
            if self.full() {
                return;
            }
            y = self.y;
        }
        let (taken_left, taken_right) = self.beside(y, y + height, left, left + room);
        let x = match side {
            FloatSide::Left => left + taken_left + margin_left,
            FloatSide::Right => left + room - taken_right - margin_right - width,
        };
        self.put_region(&region, x, y + margin_top, true);
        self.excluded.push(Exclusion {
            side,
            left: x - margin_left,
            right: x + width + margin_right,
            top: y,
            bottom: y + height,
        });
    }

    /// `nodes` laid out in a region of their own `width` points wide, as this layout sets text (a float's content: `float`).
    pub(super) fn region_of_nodes(&self, nodes: &[crate::boxes::Node<'_>], blocks: &[Block], width: f32) -> Region {
        let mut region = Builder::for_region(width, Some(self));
        region.mark = false;
        region.lay_out_nodes(nodes, blocks);
        let extent = region
            .page
            .words
            .iter()
            .map(|w| w.rect.right as f32 / UNITS)
            .fold(0.0, f32::max);
        let start = region
            .page
            .words
            .iter()
            .map(|w| w.rect.left as f32 / UNITS)
            .fold(f32::INFINITY, f32::min);
        Region {
            height: region.y,
            words: region.words,
            pixels: region.page_pixels,
            extent,
            start: if start.is_finite() { start } else { 0.0 },
            page: region.page,
        }
    }

    /// What the floats of the page take of a line from `top` to `bottom` whose room runs from `left` to `right`: at its left, at its
    /// right, in points.
    pub(super) fn beside(&self, top: f32, bottom: f32, left: f32, right: f32) -> (f32, f32) {
        let (mut at_left, mut at_right) = (0.0f32, 0.0f32);
        for e in self.excluded.iter().filter(|e| e.top < bottom && e.bottom > top) {
            match e.side {
                FloatSide::Left => at_left = at_left.max(e.right - left),
                FloatSide::Right => at_right = at_right.max(right - e.left),
            }
        }
        (at_left.max(0.0), at_right.max(0.0))
    }

    /// The bottom of the floats of the page at the sides `clear` names (left, right): where a block that clears them begins.
    pub(super) fn below_floats(&self, clear: [bool; 2]) -> f32 {
        self.excluded
            .iter()
            .filter(|e| match e.side {
                FloatSide::Left => clear[0],
                FloatSide::Right => clear[1],
            })
            .map(|e| e.bottom)
            .fold(0.0, f32::max)
    }

    /// A frame opens (a box with lines or a background): the margins waiting given first when a line above keeps
    /// them from those inside.
    pub(super) fn open_frame(&mut self, frame: &Frame) {
        if frame.edges[0].is_some() {
            self.give_margin();
        }
        self.code_or_not(None);
        self.frame(frame);
        self.after_keep = false;
    }

    /// The innermost frame closes, the margins waiting inside it given first when it has a line below (`line`).
    pub(super) fn close_frame(&mut self, line: bool) {
        if line {
            self.give_margin();
        }
        self.code_or_not(None);
        self.frame_end();
        self.after_keep = false;
    }

    /// A margin adjoining those waiting (CSS 2.1 §8.3.1): a positive one kept if it is the largest, a negative one if it is the most
    /// negative.
    pub(super) fn adjoin(&mut self, points: f32) {
        if points >= 0.0 {
            self.margin = self.margin.max(points);
        } else {
            self.negative = self.negative.min(points);
        }
    }

    /// The margins waiting given: space below what is on the page (none at its top, as a space there); their sum (`adjoin`) taken
    /// back when it is negative, what follows drawn closer to what is above it (no higher than the page's top).
    pub(super) fn give_margin(&mut self) {
        let points = std::mem::take(&mut self.margin) + std::mem::take(&mut self.negative);
        if points > 0.0 && self.y > self.top {
            let to = (self.y + points).min(self.bottom());
            self.shade(self.y, to);
            self.y += points;
        } else if points < 0.0 && self.y > self.top {
            self.y = (self.y + points).max(self.top);
        }
    }

    /// One block laid out (a leaf of the box tree), `next` the block after it past spaces and marks, if one is.
    pub(super) fn block(&mut self, block: &Block, next: Option<&Block>) {
        match block {
            // the margins waiting go before what is put (a space too: a box's padding, which keeps them from what is inside it)
            Block::Paragraph { .. }
            | Block::Picture(..)
            | Block::Cover(_)
            | Block::Table(_)
            | Block::Rule(_)
            | Block::Space(_) => self.give_margin(),
            Block::NewPage => {
                self.margin = 0.0;
                self.negative = 0.0;
            }
            _ => {}
        }
        // what a paragraph kept with what follows it needs below it: two lines of text, or the header and first row of a table
        if let Block::Paragraph { style, .. } = block
            && style.keep
        {
            self.follow = match next {
                Some(Block::Table(table)) => self.table_start(table),
                Some(Block::Picture(image, fit)) => self.picture_start(image.as_ref(), fit),
                _ => SIZE * LEADING * 2.0,
            };
        }
        // a space and a mark of the contents keep a block of code going (an empty line of it)
        match block {
            Block::Paragraph { style, .. } => self.code_or_not(Some(style)),
            Block::Space(_) | Block::Mark { .. } | Block::Anchor { .. } | Block::Open(_) | Block::Close => {}
            _ => self.code_or_not(None),
        }
        // a picture, a table or a rule does not stand beside a float: below it (as a box that makes its own context, CSS 2.1 §9.5)
        if matches!(block, Block::Picture(..) | Block::Table(_) | Block::Rule(_)) {
            let floor = self.below_floats([true, true]);
            if floor > self.y {
                self.y = floor;
            }
        }
        match block {
            Block::Paragraph { spans, style } => self.paragraph(spans, style),
            Block::Picture(image, fit) => self.picture(image.as_ref(), fit),
            Block::Cover(image) => self.cover(image),
            Block::Table(table) => self.table(table),
            Block::Space(points) => {
                if self.y > self.top {
                    let to = (self.y + points).min(self.bottom());
                    self.shade(self.y, to);
                    self.y += points;
                }
            }
            Block::Rule(_) => self.rule(),
            Block::NewPage => self.new_page(),
            Block::Break => self.page_break(),
            Block::Mark { depth, title } => self.pending.push((*depth, title.clone())),
            Block::Anchor { .. } | Block::Open(_) | Block::Close => {}
        }
        self.after_keep = match block {
            Block::Paragraph { style, .. } => style.keep,
            Block::Space(_) | Block::Mark { .. } | Block::Anchor { .. } | Block::Open(_) | Block::Close => {
                self.after_keep
            }
            _ => false,
        };
    }

    /// The marks waiting lead to the current page.
    pub(super) fn place_marks(&mut self) {
        let page = self.pages.len();
        for (depth, title) in self.pending.drain(..) {
            self.contents.push(ContentsItem {
                depth,
                title,
                page: Some(page),
            });
        }
    }

    pub(super) fn bottom(&self) -> f32 {
        self.height - self.foot
    }

    /// The indent of the first line of a paragraph of `style`, in points: what the book gives (a negative one, a hanging indent, no
    /// further left than the page's margin), else the core's.
    pub(super) fn indent_of(&self, style: &Style) -> f32 {
        let (left, room) = self.text_span();
        match (style.indent, style.indent_by) {
            (false, _) if style.unmarked && self.mark => INDENT * SIZE * style.scale,
            (false, _) => 0.0,
            (true, Some(points)) => (points + style.indent_share * room).clamp(self.side - left, room * 0.5),
            (true, None) => INDENT * SIZE * style.scale,
        }
    }

    pub(super) fn paragraph(&mut self, spans: &[Span], style: &Style) {
        // room after a table, when the book gives less (Peekel TV, #235: the textbook's 4 px left the text touching the table's lines)
        if let Some(end) = self.after_table.take()
            && self.mark
            && self.y > self.top
        {
            self.y = self.y.max(end + ROOM_AFTER_TABLE);
        }
        // the book's sizes made the reader's (`size_factor`)
        let sized;
        let style = if (self.factor - 1.0).abs() > 0.001 {
            sized = Style {
                scale: style.scale * self.factor,
                indent_by: style.indent_by.map(|i| i * self.factor),
                ..style.clone()
            };
            &sized
        } else {
            style
        };
        let (_, room) = self.text_span();
        let indent = self.indent_of(style);
        // its floats out of its flow (CSS 2.1 §9.5): set at the edge of their lines in `paragraph_of`
        let (flow, floats) = floats_of(spans, style);
        let spans = flow.as_deref().unwrap_or(spans);
        // a word wider than its line is cut by parley where the line ends (`inline::lines`), not here
        let mut units = crate::inline::units_unmeasured(spans, style);
        // a formula wider than its line made smaller: the first unit's line has the indent, a later one may start a line
        for (i, unit) in units.iter_mut().enumerate() {
            fit_formulas(unit, if i == 0 { room - indent } else { room });
        }
        self.floats = floats;
        let insets = self.insets();
        self.paragraph_of(units, spans.iter().all(|s| s.mono), style, &insets, true);
    }

    /// A paragraph of units already made (`units_of`; a table's row set as a line, `table`); `mono` when all of it is monospace.
    /// `insets`: those it is set in by (a paragraph's boxes', a table's set as text: `table_insets`).
    pub(super) fn paragraph_of(
        &mut self,
        units: Vec<Unit>,
        mono: bool,
        style: &Style,
        insets: &Insets,
        by_parley: bool,
    ) {
        let floats = std::mem::take(&mut self.floats);
        let justified;
        let style = if self.justify && style.loose && style.align == Align::Left {
            justified = Style {
                align: Align::Justify,
                ..style.clone()
            };
            &justified
        } else {
            style
        };
        let (left, room) = self.span_of(insets);
        let size = SIZE * style.scale;
        let indent = self.indent_of(style);
        if units.is_empty() {
            return;
        }
        // a space of the text's font; a line of code (all monospace) has the monospace one, so its columns stay
        let text = Span {
            mono,
            ..Span::default()
        };
        let space = width(" ", &font_of(&text, style));
        let justify = style.align == Align::Justify;
        // a paragraph's lines broken by parley; a table's row set as a line by the core's own breaker until tables are boxes (step 5)
        // the floats' lines: each float on the line its place in the text falls on, that line as much shorter (CSS 2.1 §9.5.1,
        // rule 8: as high as it may), the lines broken again until each float stays on its line
        let mut on_line: Vec<usize> = vec![0; floats.len()];
        let mut cut: Vec<f32> = Vec::new();
        // what the blocks that float beside it take of each line, at its left and right, as its lines will stand from where it
        // begins, each the paragraph's own height (`float`, `beside`)
        let leading = size * leading_of(style);
        let first_y = self.y + if self.y > self.top { style.before } else { 0.0 };
        let below = self.excluded.iter().map(|e| e.bottom).fold(first_y, f32::max);
        let beside: Vec<(f32, f32)> = (0..((below - first_y) / leading).ceil().max(0.0) as usize)
            .map(|i| {
                let top = first_y + i as f32 * leading;
                self.beside(top, top + leading, left, left + room)
            })
            .collect();
        let base = |i: usize| -> f32 {
            let (l, r) = beside.get(i).copied().unwrap_or((0.0, 0.0));
            (if i == 0 { room - indent } else { room }) - l - r
        };
        let around: Vec<f32> = (0..beside.len()).map(|i| base(i).max(space)).collect();
        // the lines a float stands beside: one, or as many as its letters are tall (an initial letter)
        let lines_of = |float: &InlineFloat| match float.initial {
            0 => ((float.height - 0.5) / leading).ceil().max(1.0) as usize,
            lines => lines,
        };
        let by_parley = if by_parley {
            let break_with = |narrow: &[f32]| {
                crate::inline::lines::lines(
                    &units,
                    (room - indent, room),
                    &crate::inline::lines::How {
                        justify,
                        lang: style.lang.as_deref(),
                        rtl: style.rtl,
                        hyphens: style.hyphens,
                        // in a table's cell, a word wider than the cell (its room) may be broken with a hyphen, as the old cells did
                        long: self.in_cell.then_some(room),
                        narrow,
                    },
                    space,
                    &font_of(&text, style),
                )
            };
            // what the floats take from each line, the most seen: only ever more, so the lines settle
            let mut lines = break_with(&around);
            for _ in 0..4 {
                let Some(laid) = &lines else { break };
                on_line = floats.iter().map(|f| line_of(laid, f.anchor)).collect();
                let mut take = vec![
                    0.0f32;
                    on_line
                        .iter()
                        .zip(&floats)
                        .map(|(l, f)| l + lines_of(f))
                        .max()
                        .unwrap_or(0)
                ];
                for (float, &line) in floats.iter().zip(&on_line) {
                    for t in &mut take[line..line + lines_of(float)] {
                        *t += float.taken(space);
                    }
                }
                if take
                    .iter()
                    .enumerate()
                    .all(|(l, &t)| t <= cut.get(l).copied().unwrap_or(0.0) + 0.01)
                {
                    break;
                }
                if cut.len() < take.len() {
                    cut.resize(take.len(), 0.0);
                }
                for (l, t) in take.iter().enumerate() {
                    cut[l] = cut[l].max(*t);
                }
                let narrow: Vec<f32> = (0..cut.len().max(around.len()))
                    .map(|i| (base(i) - cut.get(i).copied().unwrap_or(0.0)).max(space))
                    .collect();
                lines = break_with(&narrow);
            }
            // each float on the line its place stands on in the lines as last broken (a line the floats did not settle on in
            // four tries keeps the width it was given: the float may stand a little into it)
            if let Some(laid) = &lines {
                on_line = floats.iter().map(|f| line_of(laid, f.anchor)).collect();
            }
            lines
        } else {
            None
        };
        let lines = match by_parley {
            Some(lines) => lines,
            None => {
                // the core's own breaker: a row set as a line, or a paragraph with no face to shape it in (its units measured
                // now, by the rough table, and cut where a line ends)
                let mut measured = Vec::with_capacity(units.len());
                for mut unit in units {
                    if unit.width == 0.0 {
                        unit.width = crate::inline::drawn_width(&unit.pieces);
                    }
                    cut_unit(unit, room - indent, &mut measured);
                }
                break_lines(measured, (room - indent, room), justify, space)
            }
        };

        let line_height = size * leading_of(style);
        if self.y > self.top {
            self.y += style.before;
        }
        // a heading is not left alone at the foot of a page: it goes with the next line
        let needed = lines.len() as f32 * line_height + if style.keep { self.follow } else { 0.0 };
        if style.keep && self.y + needed > self.bottom() && !self.page.page.is_empty() {
            self.new_page();
        }
        let count = lines.len();
        // a float taller than the paragraph's lines (an initial letter of a verse that is a paragraph of one line, Wikisource's)
        // goes on shortening the lines below it, in the paragraphs after it: kept as a block that floats is (`excluded`)
        let mut stays: Vec<(usize, Exclusion)> = Vec::new();
        // the number of the flow's first unit on each line (as `line_of` counts), for the floats put among its units
        let starts: Vec<usize> = lines
            .iter()
            .scan(0, |seen, line| {
                let first = *seen;
                *seen += line.iter().filter(|u| !u.tail && !u.more).count();
                Some(first)
            })
            .collect();
        self.starting = true;
        for (index, line) in lines.iter().enumerate() {
            if self.full() {
                return;
            }
            // a line with a formula taller or deeper than the line's room above and below its baseline is made as much taller (a
            // browser's line box grows the same way); a line without one keeps its height
            let (reach_above, reach_below) = formula_reach(line, size, self.pictures);
            // the text where the core's own leading puts it, moved down by half of what a book's taller line adds (up by half of
            // what a shorter takes), so that the room is shared above and below the text as CSS shares it (half-leading, §10.8.1)
            let above = size * 1.02 + (line_height - size * LEADING) / 2.0;
            let extra_above = (reach_above - above).max(0.0);
            let extra_below = (reach_below - (line_height - above)).max(0.0);
            let line_height = line_height + extra_above + extra_below;
            if self.y + line_height > self.bottom() && !self.page.page.is_empty() {
                self.new_page();
                if self.full() {
                    return;
                }
            }
            self.place_marks();
            // the floats on this line, at its left and right, and what they take of it
            let here: Vec<&InlineFloat> = floats
                .iter()
                .zip(&on_line)
                .filter(|(_, l)| **l == index)
                .map(|(f, _)| f)
                .collect();
            // and those that began on a line above and stand beside this one too
            let taken = |side: FloatSide| -> f32 {
                floats
                    .iter()
                    .zip(&on_line)
                    .filter(|(f, l)| f.side == side && **l <= index && index < **l + lines_of(f))
                    .map(|(f, _)| f.taken(space))
                    .sum()
            };
            let (left_taken, right_taken) = (taken(FloatSide::Left), taken(FloatSide::Right));
            // and the blocks that float beside it
            let (left_beside, right_beside) = beside.get(index).copied().unwrap_or((0.0, 0.0));
            for float in here.iter().filter(|f| lines_of(f) > 1) {
                let (from, to) = match float.side {
                    FloatSide::Left => (left + left_beside, left + left_beside + float.taken(space)),
                    FloatSide::Right => (
                        left + room - right_beside - float.taken(space),
                        left + room - right_beside,
                    ),
                };
                stays.push((
                    self.pages.len(),
                    Exclusion {
                        side: float.side,
                        left: from,
                        right: to,
                        top: self.y,
                        bottom: self.y + lines_of(float) as f32 * leading,
                    },
                ));
            }
            let line_room =
                if index == 0 { room - indent } else { room } - left_taken - right_taken - left_beside - right_beside;
            // the first line's indent at its start: the left, or the right of a paragraph written right to left (`line_room`)
            let start_x = left + left_beside + left_taken + if index == 0 && !style.rtl { indent } else { 0.0 };
            let gaps = line[..line.len().saturating_sub(1)].iter().filter(|u| u.space).count();
            // where parley put each unit, when it broke the line: its width the right edge of its last unit (the hyphen of a word cut
            // at its end in it); else the core's sum, for text with no face (`break_lines`)
            // (from the leftmost unit: parley may set a line written right to left off from its start, at the right of the width it
            // broke it to; the core aligns it)
            let lefts: Option<Vec<f32>> = line.iter().map(|u| u.left).collect::<Option<Vec<f32>>>().map(|lefts| {
                let low = lefts.iter().copied().fold(f32::INFINITY, f32::min);
                lefts.iter().map(|l| l - low).collect()
            });
            let natural: f32 = match &lefts {
                Some(lefts) => lefts
                    .iter()
                    .zip(line.iter())
                    .map(|(l, u)| l + u.width)
                    .fold(0.0, f32::max),
                None => line.iter().map(|u| u.width).sum::<f32>() + gaps as f32 * space,
            };
            let last = index + 1 == count;
            let mut gap = space;
            let mut x = start_x;
            // the last line as `text-align-last` sets it, when the book gives it; else as the others, a justified one's at its start
            let (align, stretch) = match (last, style.align_last) {
                (true, Some(align)) => (align, align == Align::Justify),
                _ => (style.align, !last),
            };
            match align {
                Align::Justify if stretch && gaps > 0 => {
                    let stretched = space + (line_room - natural) / gaps as f32;
                    if stretched <= space * MOST_STRETCH {
                        gap = stretched.max(space);
                    } else if style.rtl {
                        x += (line_room - natural).max(0.0);
                    }
                }
                // the last line of a justified paragraph at its start: the right of one written right to left
                Align::Justify if style.rtl => x += (line_room - natural).max(0.0),
                Align::Center => x += ((line_room - natural) / 2.0).max(0.0),
                Align::Right => x += (line_room - natural).max(0.0),
                _ => {}
            }
            // a line of code on its backdrop, drawn under its text
            self.shade(self.y, self.y + line_height);
            let visual = match &lefts {
                Some(lefts) => Some(parley_places(line, lefts, x, gap - space)),
                None => visual_places(line, x, gap, style.rtl),
            };
            // with floats: they are put among its units where they stand in the text (their words numbered in the text's order),
            // drawn at the line's edges
            let with_floats;
            let (line, visual, drops) = if here.is_empty() {
                (&line[..], visual, None)
            } else {
                // a float as tall as several lines: its top at the line's top, its baseline its letters' ascent below it
                let drops: Vec<f32> = here
                    .iter()
                    .map(|f| match (f.initial, lines_of(f)) {
                        // an initial letter: its baseline on its last line's (CSS Inline 3 §7.6.1)
                        (lines, _) if lines > 1 => (lines - 1) as f32 * leading,
                        (_, lines) if lines > 1 => f.height * 0.8 - above - extra_above,
                        _ => 0.0,
                    })
                    .collect();
                with_floats = put_floats(
                    line,
                    &here,
                    visual,
                    (x, gap),
                    (left + left_beside, left + room - right_beside),
                    space,
                    (starts[index], &drops),
                );
                (
                    &with_floats.0[..],
                    Some(with_floats.1.clone()),
                    Some(with_floats.2.clone()),
                )
            };
            let words_of_line = self.put_line(
                line,
                (x, self.y + above + extra_above),
                gap,
                size,
                left + room,
                (visual.as_deref(), drops.as_deref()),
            );
            if !words_of_line.is_empty() {
                if !self.page.text.is_empty() && !self.page.text.ends_with('\n') {
                    self.page.text.push(' ');
                }
                self.page.text.push_str(&words_of_line.join(" "));
            }
            self.y += line_height;
        }
        // what of a float stands below the paragraph's last line, on the page it is on
        for (page, stay) in stays {
            if page == self.pages.len() && stay.bottom > self.y {
                self.excluded.push(stay);
            }
        }
        self.page.text.push('\n');
        self.y += style.after;
    }

    /// Draws a line of units from `x` on `baseline`, `gap` between the units a space follows, at the size `size` (for a raised piece
    /// and the boxes of the words), `right` the edge of its column (a formula wider than its line is cut there); keeps each word
    /// and its box, and counts the words. The words for the page's text: a broken word once, whole, where its head is (or where
    /// its tail starts a page).
    pub(super) fn put_line(
        &mut self,
        line: &[Unit],
        (mut x, line_baseline): (f32, f32),
        gap: f32,
        size: f32,
        right: f32,
        (visual, drops): (Option<&[f32]>, Option<&[f32]>),
    ) -> Vec<String> {
        let mut words_of_line: Vec<String> = Vec::new();
        for (i, unit) in line.iter().enumerate() {
            // its baseline: the line's, or lower by its drop (a float's letter taller than the line: `put_floats`)
            let baseline = line_baseline + drops.and_then(|d| d.get(i)).copied().unwrap_or(0.0);
            // the units in their order in the text (their numbers, the page's text), each drawn where its visual order puts it
            if let Some(&at) = visual.and_then(|v| v.get(i)) {
                x = at;
            }
            let mut px = x;
            let mut placed: Vec<Placed> = Vec::new();
            for (text, font, raised) in &unit.pieces {
                let lift = lift_of(raised, size);
                let w = piece_width(text, font, raised);
                match &raised.formula {
                    // hidden: its place kept, nothing drawn
                    _ if raised.hidden => {}
                    Some(laid) => {
                        let drawn = raised.formula_size(font.size);
                        let baseline = baseline - lift;
                        // after the room before it (`Font::before`), its width without the room after it
                        let (px, w) = (px + font.before, w - font.before - font.after);
                        // made as small as it may be and its ink still wider than its line: cut at the column's edge (room
                        // its box ends in may pass it)
                        let cut = px + laid.ink_right * drawn > right + CUT_SLACK;
                        let end = (px + w).min(right.max(px));
                        self.page
                            .page
                            .formula(px, baseline, drawn, font.colour, laid, cut.then_some(right));
                        placed.push(Placed {
                            id: FormulaId {
                                word: 0,
                                index: placed.len(),
                            },
                            rect: Rect {
                                left: (px * UNITS) as i32,
                                top: ((baseline - laid.drawing.ascent * drawn) * UNITS) as i32,
                                right: (end * UNITS).ceil() as i32,
                                bottom: ((baseline + laid.drawing.descent * drawn) * UNITS).ceil() as i32,
                            },
                            cut,
                            fit: raised.fit(),
                            size: drawn,
                            colour: font.colour,
                            laid: Arc::clone(laid),
                        });
                    }
                    None => match &raised.picture {
                        Some(picture) => {
                            // its bottom on the baseline; a picture that would make the page decode more than its pixels keeps
                            // its place as a grey box, as between blocks
                            let (pw, ph) = (picture.width * font.size, picture.height * font.size);
                            let px = px + font.before;
                            let top = baseline - lift - picture.rise_now(self.pictures) * font.size - ph;
                            let image = picture.image.as_ref().filter(|i| {
                                let pixels = self.page_pixels.saturating_add(i.decoded_pixels());
                                pixels <= MAX_PAGE_PIXELS && {
                                    self.page_pixels = pixels;
                                    true
                                }
                            });
                            match image {
                                Some(image) => self.page.page.picture(px, top, pw, ph, image.clone()),
                                None => self.page.page.rect(
                                    px,
                                    top,
                                    pw,
                                    ph,
                                    Some([235, 235, 235]),
                                    Some(([170, 170, 170], 0.75)),
                                ),
                            }
                        }
                        None => self.page.page.text(px, baseline - lift, text, font),
                    },
                }
                if let Some(link) = raised.link.as_ref().filter(|_| !raised.hidden) {
                    self.link_box(link, (px, px + w), baseline, size);
                }
                px += w;
            }
            let first_of_page = self.page.words.is_empty();
            // a hidden one keeps its place, but is no word: none of the page's text, nor found, nor counted
            let hidden = unit.is_hidden();
            let word = if hidden { String::new() } else { unit.word() };
            if !hidden && (!unit.tail || first_of_page) {
                words_of_line.push(word.clone());
            }
            // the number of the word in the book's count: a new word takes the next; a tail or a cut piece is the word before
            let number = if unit.is_bar() || hidden {
                None
            } else if !unit.tail && !unit.more {
                self.words += 1;
                if std::mem::take(&mut self.starting) {
                    self.page.starts.push(self.words - 1);
                }
                Some(self.words - 1)
            } else {
                self.words.checked_sub(1)
            };
            self.page.numbers.push(number);
            // a formula's place, by the number of its word (one with no number, of a table's header drawn again, is not reported)
            if let Some(word) = number {
                self.page.formulas.extend(placed.into_iter().map(|mut p| {
                    p.id.word = word;
                    p
                }));
            }
            // the box of a word with a formula cut at the column's edge ends there
            let end = if unit.has_formula() {
                (x + unit.width).min(right.max(x))
            } else {
                x + unit.width
            };
            // the box of its letters: the line's size, or a floated letter's when it is larger than text in a line may be (an
            // initial letter)
            let letters = unit.pieces.iter().map(|(_, font, _)| font.size).fold(size, f32::max);
            let size = if letters > size * 1.7 { letters } else { size };
            // the room an inline element leaves beside its text (`Font::before`, `after`) is no part of the word's letters
            let before = unit.pieces.first().map_or(0.0, |(_, font, _)| font.before);
            let after = unit.pieces.last().map_or(0.0, |(_, font, _)| font.after);
            self.page.words.push(Word {
                text: word,
                rect: Rect {
                    left: ((x + before) * UNITS) as i32,
                    top: ((baseline - size * 0.82) * UNITS) as i32,
                    right: ((end - after).max(x + before) * UNITS).ceil() as i32,
                    bottom: ((baseline + size * 0.24) * UNITS).ceil() as i32,
                },
            });
            x += unit.width;
            if unit.space && i + 1 < line.len() {
                x += gap;
            }
        }
        words_of_line
    }

    /// Keeps the box of a piece of a link's text, from `x.0` to `x.1` on a line of `size` points on `baseline`: joined to the box
    /// before it when that is of the same link on the same line (the space between its words taken in).
    pub(super) fn link_box(&mut self, link: &Arc<Link>, x: (f32, f32), baseline: f32, size: f32) {
        let rect = Rect {
            left: (x.0 * UNITS) as i32,
            top: ((baseline - size * 0.82) * UNITS) as i32,
            right: (x.1 * UNITS).ceil() as i32,
            bottom: ((baseline + size * 0.24) * UNITS).ceil() as i32,
        };
        if let Some((last, last_link)) = self.page.links.last_mut()
            && last_link == link
            && last.top == rect.top
            && last.right <= rect.left
            && rect.left - last.right <= (size * UNITS) as i32
        {
            last.right = rect.right;
            return;
        }
        self.page.links.push((rect, Arc::clone(link)));
    }

    /// The size a picture is laid out at: its own (a pixel a point), made smaller to the width of the text and the height of a
    /// page; a grey box of half the width for one that could not be read. `None` for one of no size.
    pub(super) fn picture_size(&self, image: Option<&Picture>, fit: &Fit) -> Option<(f32, f32)> {
        let room = self.width - 2.0 * self.side;
        let tall = (self.bottom() - self.top).min(self.tallest);
        // its own size, a pixel a CSS pixel in a book of CSS (`Fit::css`), as large as the paragraphs' sizes are made (`factor`); one not read, a box of half the
        // text's width
        let (own_w, own_h) = image.map_or((room / 2.0, room / 4.0), |i| {
            let (w, h) = i.dimensions();
            let pixel = if fit.css { PX } else { 1.0 };
            (w as f32 * pixel * self.factor, h as f32 * pixel * self.factor)
        });
        if own_w <= 0.0 || own_h <= 0.0 {
            return None;
        }
        let (w, h) = replaced_size((own_w, own_h), fit, room, self.factor);
        if !(w > 0.0 && h > 0.0) {
            return None;
        }
        // never wider than the text nor taller than the page
        let shrink = (room / w).min(tall / h).min(1.0);
        Some((w * shrink, h * shrink))
    }

    /// The room a heading needs below it to be kept with the picture that follows it and the two lines after that: the picture
    /// made as small as `PICTURE_SQUEEZE` (it is, when that is all the page has left: `picture`).
    pub(super) fn picture_start(&self, image: Option<&Picture>, fit: &Fit) -> f32 {
        self.picture_size(image, fit).map_or(SIZE * LEADING * 2.0, |(_, h)| {
            SIZE * 0.5 + h * PICTURE_SQUEEZE + SIZE * LEADING * 2.0
        })
    }

    pub(super) fn picture(&mut self, image: Option<&Picture>, fit: &Fit) {
        self.after_table = None;
        let room = self.width - 2.0 * self.side;
        let Some((mut w, mut h)) = self.picture_size(image, fit) else {
            return;
        };
        // half a line above and below it between the blocks of the text; none in a table's cell, whose padding is round it
        let gap = if self.in_cell { 0.0 } else { SIZE * 0.5 };
        // just after a heading, made smaller to stay with it rather than leave it alone at the foot of the page (Alice's chapter
        // headings, each with a picture that takes most of a page)
        // (two lines left below it, so that the heading, the picture and the text they begin stay together)
        let lines = SIZE * LEADING * 2.0;
        if self.after_keep && self.y + gap + h + lines > self.bottom() {
            let fit = (self.bottom() - self.y - gap - lines) / h;
            if fit >= PICTURE_SQUEEZE {
                w *= fit;
                h *= fit;
            }
        }
        if self.y + gap + h > self.bottom() && !self.page.page.is_empty() {
            self.new_page();
        }
        if self.full() {
            return;
        }
        self.place_marks();
        if self.y > self.top {
            self.y += gap;
        }
        let x = self.side + (room - w) / 2.0;
        // a picture that would make the page decode more than its pixels keeps its place as a grey box
        let image = image.filter(|i| {
            let pixels = self.page_pixels.saturating_add(i.decoded_pixels());
            pixels <= MAX_PAGE_PIXELS && {
                self.page_pixels = pixels;
                true
            }
        });
        match image {
            Some(image) => self.page.page.picture(x, self.y, w, h, image.clone()),
            None => self
                .page
                .page
                .rect(x, self.y, w, h, Some([235, 235, 235]), Some(([170, 170, 170], 0.75))),
        }
        self.y += h + gap;
    }

    pub(super) fn cover(&mut self, image: &Picture) {
        self.new_page();
        if self.full() {
            return;
        }
        self.place_marks();
        let (w, h) = image.dimensions();
        let (w, h) = (w as f32, h as f32);
        if w > 0.0 && h > 0.0 {
            let scale = (self.width / w).min(self.height / h);
            let (w, h) = (w * scale, h * scale);
            self.page
                .page
                .picture((self.width - w) / 2.0, (self.height - h) / 2.0, w, h, image.clone());
            self.cover = true;
        }
        self.new_page();
    }
}
