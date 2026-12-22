//! A book's links and notes: where each link leads, the text of a note shown on a tap (`settle_links`), the languages of blocks.

#[allow(unused_imports)]
use super::*;

/// Where the links of a book lead: the place of each `Block::Anchor` (the number of the words before it, as `LaidPage::place`), and
/// the text of each note a link opens (`Link::note`), up to `MAX_NOTE` letters.
#[derive(Debug, Clone, Default)]
pub struct Links {
    pub anchors: HashMap<Arc<str>, usize>,
    pub notes: HashMap<Arc<str>, String>,
}

/// The most letters of a note shown on a tap; a longer one is cut at a word, with "…", and the reader goes to it for the rest.
pub const MAX_NOTE: usize = 3000;
/// The most blocks a note's text is taken from: a note with no anchor after it (the last of a book) stops there.
pub(super) const MAX_NOTE_BLOCKS: usize = 40;

impl Links {
    /// The places of the anchors of `blocks` (as `words_in` counts) and the texts of the notes: for each anchor a link opens as a note,
    /// the text of the blocks from it up to the next anchor, line of the contents or new page, its paragraphs a line each.
    pub fn of(blocks: &[Block]) -> Links {
        let notes_wanted: std::collections::HashSet<Arc<str>> = spans_of(blocks)
            .filter_map(|s| s.link.as_ref())
            .filter(|l| l.note)
            .map(|l| Arc::clone(&l.to))
            .collect();
        let mut links = Links::default();
        let mut words = 0usize;
        for (i, block) in blocks.iter().enumerate() {
            if let Block::Anchor {
                id,
                text,
                words: inside,
                ..
            } = block
            {
                links.anchors.entry(Arc::clone(id)).or_insert(words + inside);
                if notes_wanted.contains(id) && !links.notes.contains_key(id) {
                    let text = match text {
                        Some(text) => cut_note(clean_note(text)),
                        None => note_text(&blocks[i + 1..]),
                    };
                    links.notes.insert(Arc::clone(id), text);
                }
            }
            words += words_in(std::slice::from_ref(block));
        }
        links
    }
}

/// The spans of `blocks`: of their paragraphs and of the cells of their tables.
pub(super) fn spans_of(blocks: &[Block]) -> impl Iterator<Item = &Span> {
    blocks.iter().flat_map(|b| -> Box<dyn Iterator<Item = &Span> + '_> {
        match b {
            Block::Paragraph { spans, .. } => Box::new(spans.iter()),
            Block::Table(table) => Box::new(
                table
                    .rows
                    .iter()
                    .flat_map(|r| &r.cells)
                    .flat_map(|c| &c.paragraphs)
                    .flatten(),
            ),
            _ => Box::new(std::iter::empty()),
        }
    })
}

/// The text of a note that begins at the start of `blocks` (`Links::of`).
pub(super) fn note_text(blocks: &[Block]) -> String {
    let mut text = String::new();
    for block in blocks.iter().take(MAX_NOTE_BLOCKS) {
        let line = match block {
            // anchors side by side (two places at the start of one paragraph): the note's text is after them all
            Block::Anchor { .. } if text.is_empty() => continue,
            Block::Anchor { .. } | Block::Mark { .. } | Block::NewPage => break,
            Block::Paragraph { spans, .. } => spans.iter().map(|s| s.text.as_str()).collect::<String>(),
            Block::Table(table) => table
                .rows
                .iter()
                .map(|r| r.cells.iter().map(Cell::text).collect::<Vec<_>>().join(" "))
                .collect::<Vec<_>>()
                .join("\n"),
            _ => continue,
        };
        let line = clean_note(&line);
        if line.is_empty() {
            continue;
        }
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&line);
        if text.chars().count() > MAX_NOTE {
            break;
        }
    }
    cut_note(text)
}

/// The words of a line of a note's text, one space between them, without the marks of its link back to where it is cited (`↩`,
/// `↑`: a phone draws some as a coloured picture, and in the note shown on a tap they lead nowhere).
pub(super) fn clean_note(text: &str) -> String {
    const BACK: &[char] = &['↩', '↪', '↑', '⤴', '⤶', '⮐', '⬏', '\u{FE0E}', '\u{FE0F}'];
    text.split_whitespace()
        .filter(|w| !w.chars().all(|c| BACK.contains(&c)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// How many words `spans` have in the count of the layout (`words_in`): a reader's place inside a paragraph it is gathering.
pub(crate) fn words_in_spans(spans: &[Span]) -> usize {
    words_of(spans.iter().map(|s| s.text.as_str()))
}

/// A note's text cut at a word after `MAX_NOTE` letters, with "…".
pub(super) fn cut_note(text: String) -> String {
    if text.chars().count() <= MAX_NOTE {
        return text;
    }
    let cut: String = text.chars().take(MAX_NOTE).collect();
    let at = cut.rfind(char::is_whitespace).unwrap_or(cut.len());
    format!("{}…", cut[..at].trim_end())
}

/// `lang` made the language of each paragraph of `blocks` that has none of its own (`Style::lang`): the language of a whole book,
/// for a reader whose markup gives no language a paragraph (FB2's `title-info/lang`, Word's default `w:lang`). An empty one is none.
pub(crate) fn set_lang(blocks: &mut [Block], lang: Option<&str>) {
    let Some(lang) = lang.map(str::trim).filter(|l| !l.is_empty()) else {
        return;
    };
    let lang: Arc<str> = Arc::from(lang);
    for block in blocks {
        if let Block::Paragraph { style, .. } = block
            && style.lang.is_none()
        {
            style.lang = Some(Arc::clone(&lang));
        }
    }
}

/// The links of `blocks` made ready for a layout, by a reader at the end of its reading: an anchor no link leads to taken out (a book
/// may give every paragraph an id), and a link made a note's (`Link::note`) when it leads to an anchor that is a note, or its text
/// is a short mark (`is_note_mark`: `1`, `[12]`, `*`, `†`) and it leads on in the book: the same mark leading back is a note's
/// link to where it is cited, which goes there.
pub fn settle_links(blocks: &mut Vec<Block>) {
    let mut targets: HashMap<Arc<str>, bool> = HashMap::new();
    for span in spans_of(blocks) {
        if let Some(link) = &span.link {
            targets.entry(Arc::clone(&link.to)).or_insert(false);
        }
    }
    blocks.retain(|b| match b {
        Block::Anchor { id, .. } => targets.contains_key(id),
        _ => true,
    });
    // each anchor: whether it is a note's, and the block it is at (the first, for an id given twice)
    let mut at: HashMap<Arc<str>, (bool, usize)> = HashMap::new();
    for (i, block) in blocks.iter().enumerate() {
        if let Block::Anchor { id, note, .. } = block {
            at.entry(Arc::clone(id)).or_insert((*note, i));
        }
    }
    for (i, block) in blocks.iter_mut().enumerate() {
        let settle = |span: &mut Span| {
            if let Some(link) = &span.link
                && !link.note
                && !link.is_web()
                && let Some(&(note, target)) = at.get(&link.to)
                && (note || (target > i && is_note_mark(&span.text)))
            {
                span.link = Some(Arc::new(Link {
                    to: Arc::clone(&link.to),
                    note: true,
                }));
            }
        };
        match block {
            Block::Paragraph { spans, .. } => spans.iter_mut().for_each(settle),
            Block::Table(table) => table
                .rows
                .iter_mut()
                .flat_map(|r| &mut r.cells)
                .flat_map(|c| &mut c.paragraphs)
                .flatten()
                .for_each(settle),
            _ => {}
        }
    }
}

/// Whether the text of a link is a mark of a note: up to four digits, or one to three of `*†‡§¶#`, in brackets or not.
pub(super) fn is_note_mark(text: &str) -> bool {
    let t = text
        .trim()
        .trim_start_matches(['[', '(', '{'])
        .trim_end_matches([']', ')', '}', '.']);
    let digits = !t.is_empty() && t.len() <= 4 && t.chars().all(|c| c.is_ascii_digit());
    let signs = (1..=3).contains(&t.chars().count()) && t.chars().all(|c| "*†‡§¶#".contains(c));
    digits || signs
}
