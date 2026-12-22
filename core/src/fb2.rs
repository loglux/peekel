//! FictionBook (FB2), the XML e-book common in Russian-language collections: one XML file (often in a ZIP, `.fb2.zip`) with the text
//! in sections, the description of the book, and the pictures in it as base64 (`binary`). Read into the blocks of `book`, which lays
//! them out into pages: the cover, the title, the sections (each top one on a new page, its title a line of the contents), paragraphs
//! with emphasis and strong, poems, epigraphs, citations, pictures, and the notes at the end.
//!
//! Limits: the file (`MAX_BYTES`), the XML (`MAX_XML`, and the parser's own on nodes and depth), the pictures (how many, their pixels),
//! the depth of sections that is followed. The encodings read: UTF-8, UTF-16 (with its mark), Windows-1251 (most old Russian FB2) and
//! ISO-8859-1; another is an error that says which.

use std::collections::HashMap;
use std::path::Path;

use base64::Engine;
use image::RgbaImage;
use roxmltree::Node;

use crate::archive::Archive;
use crate::book::{self, Block, SIZE, Span, Style};
use crate::decode::{ContentsItem, DecodeError};
use crate::guard::{read_limited, unreadable};
use crate::page::Picture;
use crate::xml::{attr, child, children};

/// A bigger file is refused before it is read.
pub const MAX_BYTES: u64 = 128 * 1024 * 1024;
/// The largest XML unpacked from a ZIP.
const MAX_XML: usize = 256 * 1024 * 1024;
/// Sections deeper than this are read as if they were at this depth.
const MAX_DEPTH: usize = 32;
/// The most blocks a book makes.
const MAX_BLOCKS: usize = 4_000_000;
/// The longest line of the contents, in characters.
const MAX_TITLE: usize = 200;

/// Whether the name says FB2 (`.fb2`, `.fb2.zip` or `.fbz`), or, for a file with no extension, its first bytes (`sniff`).
pub fn is_fb2(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    name.ends_with(".fb2")
        || name.ends_with(".fb2.zip")
        || name.ends_with(".fbz")
        || matches!(
            crate::sniff::sniffed(path),
            Some(crate::sniff::Sniffed::Fb2 | crate::sniff::Sniffed::Fb2Zip)
        )
}

/// The XML of the book as text: the file itself, or the first `.fb2` in it when it is a ZIP.
fn text_of(path: &Path) -> Result<String, DecodeError> {
    let data = read_limited(path, MAX_BYTES)?;
    if data.starts_with(b"PK") {
        let archive = Archive::new(&data)?;
        let name = archive
            .names()
            .find(|n| n.to_ascii_lowercase().ends_with(".fb2"))
            .map(str::to_string)
            .ok_or_else(|| unreadable("the ZIP has no .fb2 file in it"))?;
        return decode_text(&archive.read(&name, MAX_XML)?);
    }
    decode_text(&data)
}

/// The bytes of an XML file as text, by its byte order mark or the encoding its declaration names.
pub(crate) fn decode_text(data: &[u8]) -> Result<String, DecodeError> {
    if let Some(rest) = data.strip_prefix(b"\xEF\xBB\xBF") {
        return Ok(String::from_utf8_lossy(rest).into_owned());
    }
    for (mark, little) in [(b"\xFF\xFE", true), (b"\xFE\xFF", false)] {
        if let Some(rest) = data.strip_prefix(mark) {
            let units = rest.as_chunks::<2>().0.iter().map(|&pair| {
                if little {
                    u16::from_le_bytes(pair)
                } else {
                    u16::from_be_bytes(pair)
                }
            });
            return Ok(char::decode_utf16(units)
                .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                .collect());
        }
    }
    let encoding = declared_encoding(data).unwrap_or_else(|| guessed_encoding(data).to_string());
    decode_as(data, &encoding)
}

/// The encoding of a file that declares none (XML then says UTF-8): UTF-8 when its bytes are UTF-8, or mostly so (a byte spoilt
/// here and there stays a replacement mark); else, when it has Cyrillic letters of a single-byte encoding, Windows-1251 or KOI8-R.
///
/// Both put the Russian letters in 0xC0 to 0xFF, the capitals and the small letters in opposite halves: Windows-1251 the small
/// ones in 0xE0 to 0xFF, KOI8-R in 0xC0 to 0xDF. Running text has far more small letters than capitals, so the half that has more
/// of these bytes tells the encoding (equal counts go to Windows-1251, the common one). A file with no such bytes stays UTF-8.
fn guessed_encoding(data: &[u8]) -> &'static str {
    let (mut good, mut bad) = (0usize, 0usize);
    for chunk in data.utf8_chunks() {
        good += chunk.valid().chars().filter(|c| !c.is_ascii()).count();
        bad += chunk.invalid().len();
    }
    if bad == 0 || good >= bad {
        return "utf-8";
    }
    let low = data.iter().filter(|&&b| (0xC0..=0xDF).contains(&b)).count();
    let high = data.iter().filter(|&&b| b >= 0xE0).count();
    match (low, high) {
        (0, 0) => "utf-8",
        (low, high) if low > high => "koi8-r",
        _ => "windows-1251",
    }
}

/// `data` (with no byte order mark) in the encoding named `encoding` (lower case): UTF-8, Windows-1251, KOI8-R or ISO-8859-1;
/// another is an error that names it.
pub(crate) fn decode_as(data: &[u8], encoding: &str) -> Result<String, DecodeError> {
    match encoding {
        "utf-8" | "utf8" => Ok(String::from_utf8_lossy(data).into_owned()),
        "windows-1251" | "cp1251" | "cp-1251" | "win-1251" => Ok(data.iter().map(|&b| cp1251(b)).collect()),
        "koi8-r" | "koi8r" | "koi8" | "cp20866" => Ok(data.iter().map(|&b| koi8r(b)).collect()),
        "iso-8859-1" | "latin1" | "latin-1" => Ok(data.iter().map(|&b| char::from(b)).collect()),
        other => Err(unreadable(format!("the encoding {other} is not read"))),
    }
}

/// The `encoding` of the XML declaration at the start, in lower case.
fn declared_encoding(data: &[u8]) -> Option<String> {
    let head = &data[..data.len().min(256)];
    let head: String = head
        .iter()
        .take_while(|&&b| b != b'>')
        .map(|&b| char::from(b))
        .collect();
    if !head.trim_start().starts_with("<?xml") {
        return None;
    }
    let at = head.find("encoding")? + "encoding".len();
    let rest = head[at..].trim_start().strip_prefix('=')?.trim_start();
    let quote = rest.chars().next().filter(|q| *q == '"' || *q == '\'')?;
    let value: String = rest[1..].chars().take_while(|c| *c != quote).collect();
    Some(value.trim().to_ascii_lowercase())
}

/// The letters of Windows-1251 from 0x80 to 0xBF; from 0xC0 on they are А to я in order.
const CP1251_HIGH: [u16; 64] = [
    0x0402, 0x0403, 0x201A, 0x0453, 0x201E, 0x2026, 0x2020, 0x2021, 0x20AC, 0x2030, 0x0409, 0x2039, 0x040A, 0x040C,
    0x040B, 0x040F, 0x0452, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0xFFFD, 0x2122, 0x0459, 0x203A,
    0x045A, 0x045C, 0x045B, 0x045F, 0x00A0, 0x040E, 0x045E, 0x0408, 0x00A4, 0x0490, 0x00A6, 0x00A7, 0x0401, 0x00A9,
    0x0404, 0x00AB, 0x00AC, 0x00AD, 0x00AE, 0x0407, 0x00B0, 0x00B1, 0x0406, 0x0456, 0x0491, 0x00B5, 0x00B6, 0x00B7,
    0x0451, 0x2116, 0x0454, 0x00BB, 0x0458, 0x0405, 0x0455, 0x0457,
];

fn cp1251(b: u8) -> char {
    let code = match b {
        0x00..=0x7F => u32::from(b),
        0x80..=0xBF => u32::from(CP1251_HIGH[usize::from(b - 0x80)]),
        _ => 0x0410 + u32::from(b - 0xC0),
    };
    char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER)
}

/// The characters of KOI8-R (RFC 1489) from 0x80 to 0xBF: lines and blocks for drawing boxes, a few signs, ё and Ё.
const KOI8R_HIGH: [u16; 64] = [
    0x2500, 0x2502, 0x250C, 0x2510, 0x2514, 0x2518, 0x251C, 0x2524, 0x252C, 0x2534, 0x253C, 0x2580, 0x2584, 0x2588,
    0x258C, 0x2590, 0x2591, 0x2592, 0x2593, 0x2320, 0x25A0, 0x2219, 0x221A, 0x2248, 0x2264, 0x2265, 0x00A0, 0x2321,
    0x00B0, 0x00B2, 0x00B7, 0x00F7, 0x2550, 0x2551, 0x2552, 0x0451, 0x2553, 0x2554, 0x2555, 0x2556, 0x2557, 0x2558,
    0x2559, 0x255A, 0x255B, 0x255C, 0x255D, 0x255E, 0x255F, 0x2560, 0x2561, 0x0401, 0x2562, 0x2563, 0x2564, 0x2565,
    0x2566, 0x2567, 0x2568, 0x2569, 0x256A, 0x256B, 0x256C, 0x00A9,
];

/// The small letters of KOI8-R from 0xC0 to 0xDF (in the order of the Latin letters they sound like); from 0xE0 the same capitals.
const KOI8R_LETTERS: [u16; 32] = [
    0x044E, 0x0430, 0x0431, 0x0446, 0x0434, 0x0435, 0x0444, 0x0433, 0x0445, 0x0438, 0x0439, 0x043A, 0x043B, 0x043C,
    0x043D, 0x043E, 0x043F, 0x044F, 0x0440, 0x0441, 0x0442, 0x0443, 0x0436, 0x0432, 0x044C, 0x044B, 0x0437, 0x0448,
    0x044D, 0x0449, 0x0447, 0x044A,
];

fn koi8r(b: u8) -> char {
    let code = match b {
        0x00..=0x7F => u32::from(b),
        0x80..=0xBF => u32::from(KOI8R_HIGH[usize::from(b - 0x80)]),
        0xC0..=0xDF => u32::from(KOI8R_LETTERS[usize::from(b - 0xC0)]),
        _ => u32::from(KOI8R_LETTERS[usize::from(b - 0xE0)]) - 0x20,
    };
    char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER)
}

/// The text of a node, its white space made single spaces.
pub(crate) fn plain_text(node: Node<'_, '_>) -> String {
    let text: String = node
        .descendants()
        .filter(|n| n.is_text())
        .filter_map(|n| n.text())
        .collect::<Vec<_>>()
        .join(" ");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a reader makes of a cell of a table (`table_of`): its paragraphs, and the lines of its sides and its background its book gives
/// (an EPUB's style sheets; an FB2 gives none).
pub(crate) struct CellRead {
    pub(crate) paragraphs: Vec<Vec<Span>>,
    /// The blocks the reader made of it (an EPUB's), kept for the cell's layout as a box (`book::Cell::blocks`); none: its
    /// paragraphs stand for them.
    pub(crate) blocks: Vec<Block>,
    pub(crate) edges: [Option<book::Edge>; 4],
    pub(crate) shade: Option<[u8; 3]>,
}

impl CellRead {
    /// Paragraphs only, no lines or background of the book's.
    pub(crate) fn plain(paragraphs: Vec<Vec<Span>>) -> Self {
        CellRead {
            paragraphs,
            blocks: Vec::new(),
            edges: [None; 4],
            shade: None,
        }
    }
}

/// The most rows of a table read, and the most a cell spans; a table of more is cut there.
const MAX_ROWS: usize = 5000;
const MAX_SPAN: usize = 1000;

/// A table of an FB2, an EPUB or a page of HTML (`<table>`): its rows in order (those of a table inside a cell are that cell's text),
/// the cells of each (`td`, `th`) with their paragraphs as `paragraphs` reads them from the cell's node (`cell_paragraphs` for an
/// FB2, the reader's own for an EPUB), `colspan` and `rowspan`; a row of `<thead>`, or of header cells only, is a row of its header.
/// A cell's `align` and `valign` (FB2's, and HTML's old attributes), or its row's, place its lines; a style sheet's `text-align` is
/// not read here. At most `MAX_ROWS` rows and `book::MAX_CELLS` cells are read.
pub(crate) fn table_of<'a, 'i>(
    node: Node<'a, 'i>,
    left: f32,
    mut paragraphs: impl FnMut(Node<'a, 'i>) -> CellRead,
) -> book::Table {
    let own = |n: &Node<'_, '_>| n.ancestors().skip(1).find(|a| a.tag_name().name() == "table") == Some(node);
    let mut cells_left = book::MAX_CELLS;
    let rows = node
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "tr" && own(n))
        .take(MAX_ROWS)
        .map_while(|row| {
            let found: Vec<Node<'a, 'i>> = row
                .children()
                .filter(|c| c.is_element() && matches!(c.tag_name().name(), "td" | "th"))
                .collect();
            // a row past the most cells of a table is left out, and those after it
            cells_left = cells_left.checked_sub(found.len())?;
            Some((row, found))
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|(row, found)| {
            let cells: Vec<book::Cell> = found
                .into_iter()
                .map(|c| {
                    let span = |name: &str| {
                        crate::xml::attr(c, name)
                            .and_then(|v| v.trim().parse::<usize>().ok())
                            .map_or(1, |n| n.clamp(1, MAX_SPAN))
                    };
                    let head = c.tag_name().name() == "th";
                    // all its text inside `b` or `strong` (a header the book makes so): bold
                    let bold = head || {
                        let mut texts = c
                            .descendants()
                            .filter(|n| n.is_text() && !n.text().unwrap_or("").trim().is_empty())
                            .peekable();
                        texts.peek().is_some()
                            && texts.all(|t| {
                                t.ancestors()
                                    .take_while(|a| *a != c)
                                    .any(|a| matches!(a.tag_name().name(), "b" | "strong"))
                            })
                    };
                    let read = paragraphs(c);
                    let paragraphs = book::Cell::limited(read.paragraphs);
                    let blocks = if read.blocks.is_empty() {
                        None
                    } else {
                        book::Cell::kept_blocks(read.blocks)
                    }
                    .unwrap_or_else(|| book::Cell::blocks_of(&paragraphs));
                    let align = |v: &str| match v {
                        "left" => Some(book::Align::Left),
                        "center" | "centre" => Some(book::Align::Center),
                        "right" => Some(book::Align::Right),
                        "justify" => Some(book::Align::Justify),
                        _ => None,
                    };
                    let valign = |v: &str| match v {
                        "top" => Some(book::VAlign::Top),
                        "middle" | "center" => Some(book::VAlign::Middle),
                        "bottom" => Some(book::VAlign::Bottom),
                        _ => None,
                    };
                    book::Cell {
                        paragraphs,
                        blocks,
                        columns: span("colspan"),
                        rows: span("rowspan"),
                        head,
                        bold,
                        align: said([c, row], "align", align),
                        valign: said([c, row], "valign", valign).unwrap_or_default(),
                        edges: read.edges,
                        shade: read.shade,
                    }
                })
                .collect();
            let in_head = row.ancestors().any(|a| a.tag_name().name() == "thead");
            book::Row {
                head: in_head || (!cells.is_empty() && cells.iter().all(|c| c.head)),
                cells,
            }
        })
        .collect();
    book::Table {
        rows,
        left,
        ..book::Table::default()
    }
}

/// The value of attribute `name` that `known` knows (given it trimmed, in lower case) of the first of `nodes` that gives one: a
/// cell's own `align`, else its row's.
fn said<T>(nodes: [Node<'_, '_>; 2], name: &str, known: impl Fn(&str) -> Option<T>) -> Option<T> {
    nodes
        .into_iter()
        .find_map(|n| crate::xml::attr(n, name).and_then(|v| known(&v.trim().to_ascii_lowercase())))
}

/// The paragraphs of an FB2's cell: its text in the looks of the elements it is in, as a paragraph's (`Reader::spans`: `strong`,
/// `emphasis`, `code`, `sup`, `sub`, `strikethrough`, a note's link), a new paragraph at each paragraph or line break inside it (`p`,
/// `br`, `empty-line`, a row of a table inside it, ...); a picture in it is left out. Deeper than `MAX_DEPTH`, an element's text is
/// read plain.
pub(crate) fn cell_paragraphs(node: Node<'_, '_>) -> Vec<Vec<Span>> {
    let mut out: Vec<Vec<Span>> = vec![Vec::new()];
    cell_spans(node, &Span::default(), &mut out, 0);
    out
}

fn cell_spans(node: Node<'_, '_>, base: &Span, out: &mut Vec<Vec<Span>>, depth: usize) {
    let add = |out: &mut Vec<Vec<Span>>, text: &str, style: &Span| {
        let Some(paragraph) = out.last_mut() else {
            return;
        };
        match paragraph.last_mut() {
            Some(last) if same_style(last, style) => last.text.push_str(text),
            _ => paragraph.push(Span {
                text: text.to_string(),
                ..style.clone()
            }),
        }
    };
    for c in node.children() {
        if c.is_text() {
            // the pieces of a line follow each other as they are (`word<b>s</b>` is one word)
            add(out, c.text().unwrap_or(""), base);
            continue;
        }
        if !c.is_element() {
            continue;
        }
        let name = c.tag_name().name();
        if matches!(
            name,
            "p" | "div"
                | "br"
                | "li"
                | "tr"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "pre"
                | "blockquote"
                | "empty-line"
        ) {
            out.push(Vec::new());
        }
        if depth >= MAX_DEPTH {
            add(out, &plain_text(c), base);
            continue;
        }
        let mut style = base.clone();
        match name {
            "strong" => style.bold = true,
            "emphasis" => style.italic = !base.italic,
            "code" => style.mono = true,
            "sup" => style.raised = true,
            "sub" => style.lowered = true,
            "strikethrough" => style.strike = true,
            "a" if attr(c, "type") == Some("note") => style.raised = true,
            "image" | "binary" => continue,
            _ => {}
        }
        cell_spans(c, &style, out, depth + 1);
    }
}

/// What reading a book has made, and the pictures it may still decode.
struct Reader<'a, 'i> {
    /// The pictures of the book by their id: the node of the `binary`.
    binaries: HashMap<&'a str, Node<'a, 'i>>,
    pictures: book::Pictures,
    blocks: Vec<Block>,
}

impl<'a, 'i> Reader<'a, 'i> {
    fn push(&mut self, block: Block) {
        if self.blocks.len() < MAX_BLOCKS {
            self.blocks.push(block);
        }
    }

    /// A box opens (`Block::Open`), set in by `left` and `right` points from the one it is in: the layout gives its paragraphs
    /// their insets (`book::Builder::insets_of`), as an EPUB's.
    fn open(&mut self, left: f32, right: f32) {
        self.push(Block::Open(Box::new(book::BoxStyle {
            margin: [0.0, right, 0.0, left],
            ..book::BoxStyle::default()
        })));
    }

    fn close(&mut self) {
        self.push(Block::Close);
    }

    /// Into the box of a run of paragraphs set in by `left` and `right` (`boxed`, whether it is open), opened at the run's first;
    /// what FB2 sets as on the page (an epigraph's author, a subtitle, a title, a citation in an epigraph) stands outside it
    /// (`unboxed`), as the paragraphs' own insets had it. A citation's author is inside its citation's box.
    fn boxed(&mut self, open: &mut bool, left: f32, right: f32) {
        if !*open {
            self.open(left, right);
            *open = true;
        }
    }

    fn unboxed(&mut self, open: &mut bool) {
        if *open {
            self.close();
            *open = false;
        }
    }

    /// The picture a link (`#cover.jpg`) leads to, decoded once; `None` when there is none or it cannot be read, or the limits are met.
    fn picture(&mut self, href: &str) -> Option<Picture> {
        let id = href.trim().trim_start_matches('#');
        let binaries = &self.binaries;
        self.pictures.get(id, || {
            let text = binaries.get(id)?.text()?;
            let compact: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
            base64::engine::general_purpose::STANDARD
                .decode(&compact)
                .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(&compact))
                .ok()
        })
    }

    /// The pieces of a paragraph: its text, with the styles of the elements it is in, and the pictures in it (`image` inside a `p`).
    fn spans<'n>(node: Node<'n, '_>, base: &Span, out: &mut Vec<Inline<'n>>) {
        for c in node.children() {
            if c.is_text() {
                if let Some(text) = c.text() {
                    match out.last_mut() {
                        Some(Inline::Text(last)) if same_style(last, base) => last.text.push_str(text),
                        _ => out.push(Inline::Text(Span {
                            text: text.to_string(),
                            ..base.clone()
                        })),
                    }
                }
                continue;
            }
            if !c.is_element() {
                continue;
            }
            let mut style = base.clone();
            match c.tag_name().name() {
                "strong" => style.bold = true,
                "emphasis" => style.italic = !base.italic,
                "code" => style.mono = true,
                "sup" => style.raised = true,
                "sub" => style.lowered = true,
                "strikethrough" => style.strike = true,
                "a" => {
                    let note = attr(c, "type") == Some("note");
                    style.raised |= note;
                    if let Some(to) = attr(c, "href").map(str::trim).filter(|h| !h.is_empty()) {
                        style.link = Some(std::sync::Arc::new(book::Link { to: to.into(), note }));
                    }
                }
                "image" => {
                    if let Some(href) = attr(c, "href") {
                        out.push(Inline::Picture(href));
                    }
                    continue;
                }
                _ => {}
            }
            Self::spans(c, &style, out);
        }
    }

    /// A paragraph in `style`. A picture inside it is laid out as EPUB's `img` inside a paragraph is: the text before it ends a
    /// paragraph, the picture follows as a block, and the text after it goes on as a paragraph with no indent (a paragraph of a
    /// picture alone is that picture). A paragraph whose text is all `code` (`<p><code>  a line</code></p>`, as converters write a
    /// listing a line a paragraph) is a line of code, as an EPUB's `pre`: left, not stretched nor hyphenated, no indent, its spaces kept.
    fn paragraph(&mut self, node: Node<'_, '_>, style: Style) {
        let mut pieces = Vec::new();
        Self::spans(node, &Span::default(), &mut pieces);
        let texts = || {
            pieces.iter().filter_map(|p| match p {
                Inline::Text(s) if !s.text.trim().is_empty() => Some(s),
                _ => None,
            })
        };
        let code = !style.keep
            && pieces.iter().all(|p| matches!(p, Inline::Text(_)))
            && texts().next().is_some()
            && texts().all(|s| s.mono);
        if code {
            let text: String = pieces
                .iter()
                .filter_map(|p| match p {
                    Inline::Text(s) => Some(s.text.as_str()),
                    Inline::Picture(_) => None,
                })
                .collect();
            let style = Style {
                align: book::Align::Left,
                loose: false,
                indent: false,
                indent_by: None,
                code: true,
                ..style
            };
            for line in text.lines().filter(|l| !l.trim().is_empty()) {
                self.push(Block::Paragraph {
                    spans: vec![Span {
                        text: crate::epub::code_text(line.trim_end()),
                        mono: true,
                        ..Span::default()
                    }],
                    style: style.clone(),
                });
            }
            return;
        }
        let mut style = style;
        let mut spans = Vec::new();
        // each picture, and the end, closes the text before it
        for piece in pieces.into_iter().map(Some).chain([None]) {
            let href = match piece {
                Some(Inline::Text(span)) => {
                    spans.push(span);
                    continue;
                }
                Some(Inline::Picture(href)) => Some(href),
                None => None,
            };
            if spans.iter().any(|s: &Span| !s.text.trim().is_empty()) {
                self.push(Block::Paragraph {
                    spans: std::mem::take(&mut spans),
                    style: style.clone(),
                });
                style.indent = false;
            }
            spans.clear();
            if let Some(href) = href {
                let image = self.picture(href);
                self.push(Block::Picture(image, book::Fit::default()));
                style.indent = false;
            }
        }
    }

    /// The paragraphs of a title, each in the style of a heading of `depth`.
    fn title(&mut self, node: Node<'_, '_>, depth: usize) {
        for c in node.children().filter(|c| c.is_element()) {
            match c.tag_name().name() {
                "empty-line" => self.push(Block::Space(SIZE * 0.6)),
                _ => self.paragraph(c, Style::heading(depth)),
            }
        }
    }

    /// The lines of a poem: its title, its stanzas (their lines a box set in by `left` points), the author and the date.
    fn poem(&mut self, node: Node<'_, '_>, left: f32, italic: bool) {
        for c in node.children().filter(|c| c.is_element()) {
            match c.tag_name().name() {
                "title" => self.title(c, 3),
                "epigraph" => self.epigraph(c),
                "stanza" => {
                    self.push(Block::Space(SIZE * 0.6));
                    let mut open = false;
                    for line in c.children().filter(|l| l.is_element()) {
                        match line.tag_name().name() {
                            "title" => {
                                self.unboxed(&mut open);
                                self.title(line, 3);
                            }
                            "subtitle" => {
                                self.unboxed(&mut open);
                                self.paragraph(line, centred());
                            }
                            _ => {
                                self.boxed(&mut open, left, 0.0);
                                self.paragraph(
                                    line,
                                    Style {
                                        italic,
                                        ..Style::verse()
                                    },
                                );
                            }
                        }
                    }
                    self.unboxed(&mut open);
                }
                "text-author" | "date" => self.paragraph(c, signed()),
                _ => {}
            }
        }
        self.push(Block::Space(SIZE * 0.6));
    }

    /// An epigraph: in italics, set in to the right, its author under it.
    fn epigraph(&mut self, node: Node<'_, '_>) {
        let left = book::PAGE.0 * 0.3;
        let mut open = false;
        for c in node.children().filter(|c| c.is_element()) {
            match c.tag_name().name() {
                "p" => {
                    self.boxed(&mut open, left, 0.0);
                    self.paragraph(
                        c,
                        Style {
                            italic: true,
                            ..Style::verse()
                        },
                    );
                }
                // its lines where the epigraph's are
                "poem" => {
                    self.unboxed(&mut open);
                    self.poem(c, left, true);
                }
                "cite" => {
                    self.unboxed(&mut open);
                    self.cite(c);
                }
                "empty-line" => self.push(Block::Space(SIZE * book::LEADING)),
                "text-author" => {
                    self.unboxed(&mut open);
                    self.paragraph(c, signed());
                }
                _ => {}
            }
        }
        self.unboxed(&mut open);
        self.push(Block::Space(SIZE));
    }

    /// A citation: set in on both sides, its author under it.
    fn cite(&mut self, node: Node<'_, '_>) {
        self.push(Block::Space(SIZE * 0.4));
        let mut open = false;
        for c in node.children().filter(|c| c.is_element()) {
            match c.tag_name().name() {
                "p" => {
                    self.boxed(&mut open, SIZE * 2.0, SIZE * 2.0);
                    self.paragraph(c, Style::body());
                }
                "subtitle" => {
                    self.unboxed(&mut open);
                    self.paragraph(c, centred());
                }
                "poem" => {
                    self.unboxed(&mut open);
                    self.poem(c, SIZE * 5.0, false);
                }
                "empty-line" => self.push(Block::Space(SIZE * book::LEADING)),
                // its author a part of it, at its right edge (as a box holds what is inside it; the author of Peekel, 14 December
                // 2026: "давай по стандарту")
                "text-author" => {
                    self.boxed(&mut open, SIZE * 2.0, SIZE * 2.0);
                    self.paragraph(c, signed());
                }
                "table" => {
                    self.unboxed(&mut open);
                    self.table(c);
                }
                _ => {}
            }
        }
        self.unboxed(&mut open);
        self.push(Block::Space(SIZE * 0.4));
    }

    /// A table, laid out as a grid (`book::Table`).
    fn table(&mut self, node: Node<'_, '_>) {
        self.push(Block::Table(table_of(node, 0.0, |c| {
            CellRead::plain(cell_paragraphs(c))
        })));
    }

    /// A body or a section and what is in it; `depth` 0 for a body. In the notes (`notes`) a section's title is no line of the contents
    /// and starts no page.
    fn section(&mut self, node: Node<'_, '_>, depth: usize, notes: bool) {
        let depth = depth.min(MAX_DEPTH);
        self.anchor(node, notes);
        for c in node.children().filter(|c| c.is_element()) {
            // a section's place is after the page break it begins with; an id deeper in another element (a paragraph of a `cite`, a
            // picture in a paragraph) is placed where that element begins
            if c.tag_name().name() != "section" {
                for d in c.descendants().filter(|d| d.is_element()) {
                    self.anchor(d, notes);
                }
            }
            match c.tag_name().name() {
                "title" => {
                    if notes && depth > 0 {
                        self.paragraph_all(
                            c,
                            Style {
                                bold: true,
                                align: book::Align::Left,
                                indent: false,
                                before: SIZE * 0.5,
                                ..Style::body()
                            },
                        );
                    } else {
                        let title: String = plain_text(c).chars().take(MAX_TITLE).collect();
                        if !title.is_empty() {
                            self.push(Block::Mark {
                                depth: depth.saturating_sub(1),
                                title,
                            });
                        }
                        self.title(c, depth);
                    }
                }
                "epigraph" => self.epigraph(c),
                "annotation" => {
                    for p in c.children().filter(|p| p.is_element()) {
                        self.paragraph(
                            p,
                            Style {
                                italic: true,
                                ..Style::body()
                            },
                        );
                    }
                }
                "image" => {
                    let image = attr(c, "href").and_then(|h| self.picture(h));
                    self.push(Block::Picture(image, book::Fit::default()));
                }
                "section" => {
                    if depth == 0 && !notes {
                        self.push(Block::NewPage);
                    }
                    self.section(c, depth + 1, notes);
                }
                "p" => self.paragraph(c, Style::body()),
                "subtitle" => self.paragraph(c, centred()),
                "empty-line" => self.push(Block::Space(SIZE * book::LEADING)),
                "poem" => self.poem(c, SIZE * 3.0, false),
                "cite" => self.cite(c),
                "table" => self.table(c),
                _ => {}
            }
        }
    }

    /// The place of an element with an id, which a link (`l:href="#id"`) may lead to; in the notes (`notes`), a note's.
    fn anchor(&mut self, node: Node<'_, '_>, notes: bool) {
        if let Some(id) = attr(node, "id").map(str::trim).filter(|id| !id.is_empty()) {
            self.push(Block::Anchor {
                id: format!("#{id}").into(),
                note: notes,
                text: None,
                words: 0,
            });
        }
    }

    /// The paragraphs of a node, all in one style.
    fn paragraph_all(&mut self, node: Node<'_, '_>, style: Style) {
        for p in node.children().filter(|p| p.is_element()) {
            self.paragraph(p, style.clone());
        }
    }
}

/// A piece of a paragraph: text in one style, or a picture (the link to its `binary`).
enum Inline<'n> {
    Text(Span),
    Picture(&'n str),
}

/// Whether text in style `b` may join the span `a`: every style but the text the same.
fn same_style(a: &Span, b: &Span) -> bool {
    a.bold == b.bold
        && a.italic == b.italic
        && a.mono == b.mono
        && a.raised == b.raised
        && a.lowered == b.lowered
        && a.strike == b.strike
        && a.link == b.link
}

fn centred() -> Style {
    Style {
        bold: true,
        align: book::Align::Center,
        indent: false,
        before: SIZE * 0.4,
        after: SIZE * 0.4,
        ..Style::body()
    }
}

/// The author of an epigraph or a poem: on the right, in italics.
fn signed() -> Style {
    Style {
        italic: true,
        align: book::Align::Right,
        indent: false,
        ..Style::body()
    }
}

/// The blocks of the book at `path`.
pub fn blocks(path: &Path) -> Result<Vec<Block>, DecodeError> {
    let text = text_of(path)?;
    let mut mended = None;
    let (document, parsed) = crate::xml::parse_or_mend(&text, &mut mended)?;
    let root = document.root_element();
    if root.tag_name().name() != "FictionBook" {
        return Err(unreadable("not a FictionBook file"));
    }
    let mut reader = Reader {
        binaries: children(root, "binary")
            .filter_map(|b| attr(b, "id").map(|id| (id, b)))
            .collect(),
        pictures: book::Pictures::default(),
        blocks: Vec::new(),
    };
    let title_info = child(root, "description").and_then(|d| child(d, "title-info"));
    if let Some(cover) = title_info
        .and_then(|t| child(t, "coverpage"))
        .and_then(|c| child(c, "image"))
        .and_then(|i| attr(i, "href"))
        .and_then(|h| reader.picture(h))
    {
        reader.push(Block::Cover(cover));
    }
    let mut first = true;
    for body in children(root, "body") {
        let notes = !first;
        if notes {
            reader.push(Block::NewPage);
            if child(body, "title").is_none() {
                reader.push(Block::Mark {
                    depth: 0,
                    title: match attr(body, "name") {
                        Some("comments") => "Comments",
                        _ => "Notes",
                    }
                    .to_string(),
                });
            }
        }
        reader.section(body, 0, notes);
        first = false;
    }
    book::settle_links(&mut reader.blocks);
    // the book's language (`title-info/lang`), its words hyphenated by it
    let lang = title_info.and_then(|t| child(t, "lang")).map(plain_text);
    book::set_lang(&mut reader.blocks, lang.as_deref());
    if !reader.blocks.iter().any(|b| matches!(b, Block::Paragraph { .. })) && first {
        return Err(unreadable("the book has no body"));
    }
    if parsed != crate::xml::Parsed::Whole && book::show_mended() {
        // the markup did not parse and was mended (`xml::mend`): said at the start of the text, when the reader asked for it
        // (`book::set_show_mended`); after the cover, the page break a section begins with and the marks of the contents, so that it
        // stands on the text's first page, not on a page of its own
        let at = reader
            .blocks
            .iter()
            .position(|b| {
                !matches!(
                    b,
                    Block::Cover(_) | Block::NewPage | Block::Mark { .. } | Block::Anchor { .. }
                )
            })
            .unwrap_or(reader.blocks.len());
        reader.blocks.insert(at, book::mended_line());
    }
    if parsed == crate::xml::Parsed::Cut && book::show_cut() {
        reader.blocks.push(book::cut_line());
    }
    Ok(reader.blocks)
}

/// The first page (the cover, or the start of the text): for the quick view and the list of files.
pub fn render_first_page(path: &Path) -> Result<RgbaImage, DecodeError> {
    book::first_page(path, blocks)
}

/// Page `page` (from 0) and the number of pages.
pub fn render_page(path: &Path, page: usize) -> Result<(RgbaImage, usize), DecodeError> {
    book::page(&*book::laid(path, blocks)?, page)
}

/// As [`render_page`], drawn at the size at which it fits the box `max_width` x `max_height` pixels (`book::page_within`).
pub fn render_page_within(
    path: &Path,
    page: usize,
    max_width: usize,
    max_height: usize,
) -> Result<(RgbaImage, usize), DecodeError> {
    book::page_within(&*book::laid(path, blocks)?, page, max_width, max_height)
}

/// The part `part` of page `page` (fractions of the page) drawn alone, exactly `width` x `height` pixels (`book::page_part`).
pub fn render_page_part(
    path: &Path,
    page: usize,
    part: [f64; 4],
    width: u32,
    height: u32,
) -> Result<(RgbaImage, usize), DecodeError> {
    book::page_part(&*book::laid(path, blocks)?, page, part, width, height)
}

/// The text of every page, for a search.
pub fn page_texts(path: &Path) -> Result<Option<Vec<String>>, DecodeError> {
    Ok(book::texts(&*book::laid(path, blocks)?))
}

/// The contents: the titles of the sections and the pages they start on.
pub fn contents(path: &Path) -> Result<Option<Vec<ContentsItem>>, DecodeError> {
    Ok(book::contents(&*book::laid(path, blocks)?))
}

/// Marks the words that `needle` is in on page `page` as [`render_page`] drew it; how many.
pub fn mark_words(path: &Path, page: usize, needle: &str, image: &mut RgbaImage) -> Result<usize, DecodeError> {
    Ok(book::mark_words(&*book::laid(path, blocks)?, page, needle, image))
}

/// The place of page `page` in the text (`book::place_of`), at the size of the text now.
pub fn place_of(path: &Path, page: usize) -> Result<usize, DecodeError> {
    Ok(book::place_of(&*book::laid(path, blocks)?, page))
}

/// The page that place `place` of the text is on, at the size of the text now.
pub fn page_at(path: &Path, place: usize) -> Result<usize, DecodeError> {
    Ok(book::page_at(&*book::laid(path, blocks)?, place))
}

/// What the description of the book says, for its card: title, authors, genres, language, date, series, publisher, year, ISBN, and how
/// many pictures it has.
pub fn properties(path: &Path) -> Vec<(String, String)> {
    text_of(path).map(|text| rows_of(&text)).unwrap_or_default()
}

/// How much of the start of a book is read for its description: it comes first, before the text.
const HEAD: usize = 1024 * 1024;

/// The title and the authors of the book at `path` (either may be `None`), from its description: the start of the file, or of the
/// `.fb2` in it when it is a ZIP (`archive::OnDisk`, not the whole ZIP); the whole book only when the description is not within the
/// first megabyte.
pub fn title_and_author(path: &Path) -> (Option<String>, Option<String>) {
    let rows = match description(path) {
        Some(text) => rows_of(&text),
        None => properties(path),
    };
    let value = |labels: &[&str]| {
        rows.iter()
            .find(|(label, _)| labels.contains(&label.as_str()))
            .map(|(_, value)| value.clone())
    };
    (value(&["Title"]), value(&["Author", "Authors"]))
}

/// The book's annotation, its blurb (`<annotation>` of `title-info`), as XML of its own (`title::description` makes it paragraphs):
/// from the description at the start of the file, or the whole file when that cannot be read so. `None` when it has none.
pub(crate) fn annotation(path: &Path) -> Option<String> {
    let text = match description(path) {
        Some(head) => head,
        None => text_of(path).ok()?,
    };
    let mut mended = None;
    let (document, _) = crate::xml::parse_or_mend(&text, &mut mended).ok()?;
    let annotation = child(document.root_element(), "description")
        .and_then(|d| child(d, "title-info"))
        .and_then(|i| child(i, "annotation"))?;
    Some(crate::title::paragraphs(annotation))
}

/// The cover of the FB2 at `path` (`<coverpage>` of its description), without laying the book out nor parsing it whole: the
/// description from the start of the file (`description`), then the `binary` it names found in the text by its id. `None` when the
/// book has no cover, or it cannot be read, or the limits of a picture are met.
pub fn cover(path: &Path) -> Option<RgbaImage> {
    let id = |text: &str| -> Option<String> {
        let mut mended = None;
        let (document, _) = crate::xml::parse_or_mend(text, &mut mended).ok()?;
        let title_info = child(document.root_element(), "description").and_then(|d| child(d, "title-info"))?;
        let href = child(title_info, "coverpage")
            .and_then(|c| child(c, "image"))
            .and_then(|i| attr(i, "href"))?;
        Some(href.trim().trim_start_matches('#').to_string()).filter(|id| !id.is_empty())
    };
    // a book whose description names no cover is not read further
    let (id, text) = match description(path) {
        Some(head) => (id(&head)?, text_of(path).ok()?),
        None => {
            let text = text_of(path).ok()?;
            (id(&text)?, text)
        }
    };
    let bytes = binary(&text, &id)?;
    book::cover_picture(&bytes)
}

/// The bytes of the `binary` whose id is `id`, found in the text of the book by its tag (`<binary id="cover.jpg" ...>`), not by
/// parsing it.
fn binary(text: &str, id: &str) -> Option<Vec<u8>> {
    let mut rest = text;
    while let Some(start) = rest.find("<binary") {
        rest = &rest[start + 7..];
        let end = rest.find('>')?;
        let (tag, after) = (&rest[..end], &rest[end + 1..]);
        // the tag alone, parsed: its attributes as XML has them (quotes, spaces, a prefix)
        let named = crate::xml::parse(&format!("<binary{}/>", tag.trim_end_matches('/')))
            .is_ok_and(|t| attr(t.root_element(), "id") == Some(id));
        if named {
            let body = &after[..after.find("</binary>")?];
            let compact: Vec<u8> = body.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
            return base64::engine::general_purpose::STANDARD
                .decode(&compact)
                .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(&compact))
                .ok();
        }
    }
    None
}

/// The description of the book alone, a document of its own: the start of the file (or of the `.fb2` in a ZIP, `archive::OnDisk`) up
/// to `</description>`, closed with the root. `None` when the description is not within the first `HEAD` bytes.
fn description(path: &Path) -> Option<String> {
    let head = || -> Option<Vec<u8>> {
        use std::io::Read;
        let mut file = std::fs::File::open(path).ok()?;
        let mut magic = [0u8; 2];
        file.read_exact(&mut magic).ok()?;
        if &magic == b"PK" {
            let mut zip = crate::archive::OnDisk::open(path).ok()?;
            let name = zip
                .names()
                .find(|n| n.to_ascii_lowercase().ends_with(".fb2"))
                .map(str::to_string)?;
            return zip.head(&name, HEAD).ok();
        }
        let mut head = magic.to_vec();
        file.take(HEAD as u64 - 2).read_to_end(&mut head).ok()?;
        Some(head)
    };
    // the description closed, then the root: a whole document of its own (an encoding that is not ASCII-like, UTF-16, is read whole)
    head().and_then(|head| {
        let end = head.windows(14).position(|w| w == b"</description>")? + 14;
        let mut part = head[..end].to_vec();
        part.extend_from_slice(b"</FictionBook>");
        decode_text(&part).ok()
    })
}

/// The rows of the description of the book whose XML is `text`.
fn rows_of(text: &str) -> Vec<(String, String)> {
    let mut mended = None;
    let Ok((document, _)) = crate::xml::parse_or_mend(text, &mut mended) else {
        return Vec::new();
    };
    let root = document.root_element();
    let mut rows: Vec<(String, String)> = Vec::new();
    let mut push = |label: &str, value: String| {
        let value: String = value.chars().take(MAX_TITLE).collect();
        if !value.trim().is_empty() {
            rows.push((label.to_string(), value));
        }
    };
    let description = child(root, "description");
    if let Some(info) = description.and_then(|d| child(d, "title-info")) {
        push("Title", child(info, "book-title").map(plain_text).unwrap_or_default());
        let authors: Vec<String> = children(info, "author")
            .map(|a| {
                ["first-name", "middle-name", "last-name", "nickname"]
                    .iter()
                    .filter_map(|n| child(a, n).map(plain_text))
                    .filter(|s| !s.is_empty())
                    .take(3)
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .filter(|a| !a.is_empty())
            .collect();
        push(if authors.len() > 1 { "Authors" } else { "Author" }, authors.join(", "));
        let genres: Vec<String> = children(info, "genre").map(plain_text).collect();
        push("Genre", genres.join(", "));
        push("Language", child(info, "lang").map(plain_text).unwrap_or_default());
        push("Date", child(info, "date").map(plain_text).unwrap_or_default());
        if let Some(sequence) = child(info, "sequence") {
            let name = attr(sequence, "name").unwrap_or("");
            let number = attr(sequence, "number").map_or(String::new(), |n| format!(", {n}"));
            push("Series", format!("{name}{number}"));
        }
    }
    if let Some(publish) = description.and_then(|d| child(d, "publish-info")) {
        push(
            "Publisher",
            child(publish, "publisher").map(plain_text).unwrap_or_default(),
        );
        push("Year", child(publish, "year").map(plain_text).unwrap_or_default());
        push("ISBN", child(publish, "isbn").map(plain_text).unwrap_or_default());
    }
    let pictures = children(root, "binary").count();
    if pictures > 0 {
        push("Pictures", pictures.to_string());
    }
    rows
}

#[cfg(test)]
#[allow(clippy::expect_used)] // a test that cannot make its fixture should stop at once
mod tests {
    use super::*;
    use std::io::Write;

    /// A folder of its own for the files of one test.
    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("peekel-fb2-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a temp folder");
        dir
    }

    #[test]
    fn a_book_whose_markup_is_broken_is_read_mended_and_says_so_only_when_asked() {
        // a converter's FB2: a title never closed, closed by its section's end; a bare `&`
        let text = format!(
            r#"<?xml version="1.0" encoding="utf-8"?><FictionBook {NS}><description><title-info><book-title>B</book-title>
</title-info></description><body><section><title><p>One</p></section><section><p>R&D two</p></section></body></FictionBook>"#
        );
        let path = folder("mended").join("broken.fb2");
        std::fs::write(&path, text).expect("written");
        let texts = |blocks: &[Block]| -> Vec<String> {
            blocks
                .iter()
                .filter_map(|b| match b {
                    Block::Paragraph { spans, .. } => Some(spans.iter().map(|s| s.text.as_str()).collect()),
                    _ => None,
                })
                .collect()
        };
        let quiet = texts(&blocks(&path).expect("read mended"));
        assert!(
            quiet.iter().any(|t| t == "One") && quiet.iter().any(|t| t == "R&D two"),
            "{quiet:?}"
        );
        assert!(!quiet.iter().any(|t| t.contains("errors in its markup")));
        book::set_show_mended(true);
        let told = blocks(&path).map(|b| texts(&b));
        book::set_show_mended(false);
        let told = told.expect("read mended");
        assert!(told[0].contains("errors in its markup"), "{told:?}");
        assert_eq!(&told[1..], &quiet[..]);
        // no page break between the line and the text: it stands on the text's first page
        book::set_show_mended(true);
        let laid = book::laid(&path, blocks);
        book::set_show_mended(false);
        let laid = laid.expect("laid out");
        let first = &laid.pages[0].text;
        assert!(
            first.contains("errors in its markup") && first.contains("One"),
            "{first:?}"
        );
        let _ = std::fs::remove_file(&path);
    }

    fn png(width: u32, height: u32) -> String {
        let image = RgbaImage::from_pixel(width, height, image::Rgba([30, 90, 200, 255]));
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
            .expect("a PNG");
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    const NS: &str = r#"xmlns="http://www.gribuser.ru/xml/fictionbook/2.0" xmlns:l="http://www.w3.org/1999/xlink""#;

    fn book(body: &str) -> String {
        format!(
            r##"<?xml version="1.0" encoding="utf-8"?>
<FictionBook {NS}>
<description><title-info><genre>prose</genre><author><first-name>Anna</first-name><last-name>Writer</last-name></author>
<book-title>A Test Book</book-title><coverpage><image l:href="#cover.png"/></coverpage><lang>en</lang>
<sequence name="Tests" number="2"/></title-info>
<publish-info><publisher>Nobody</publisher><year>2026</year></publish-info></description>
<body><title><p>Anna Writer</p><p>A Test Book</p></title>{body}</body>
<body name="notes"><section id="n1"><title><p>1</p></title><p>The note.</p></section></body>
<binary id="cover.png" content-type="image/png">{}</binary>
</FictionBook>"##,
            png(60, 90)
        )
    }

    fn chapters() -> String {
        let text = "It was a quiet morning and the words went on. ".repeat(60);
        format!(
            r##"<section><title><p>Chapter One</p></title><epigraph><p>A saying.</p><text-author>Someone</text-author></epigraph>
<p>{text}</p><p>A <emphasis>word</emphasis> and a <strong>strong</strong> one<a l:href="#n1" type="note">1</a>.</p>
<poem><stanza><v>A line of verse,</v><v>and another.</v></stanza></poem></section>
<section><title><p>Chapter Two</p></title><p>The needle is here.</p><image l:href="#cover.png"/></section>"##
        )
    }

    /// The book's language (`title-info/lang`) is every paragraph's, so that its words are hyphenated by it.
    #[test]
    fn the_books_language_is_its_paragraphs() {
        let dir = folder("lang");
        let path = dir.join("lang.fb2");
        std::fs::write(&path, book(&chapters())).expect("the book written");
        let blocks = blocks(&path).expect("the book read");
        let langs: Vec<Option<&str>> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph { style, .. } => Some(style.lang.as_deref()),
                _ => None,
            })
            .collect();
        assert!(!langs.is_empty());
        assert!(langs.iter().all(|l| *l == Some("en")), "{langs:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A note's number shows its note on a tap; a link to a section goes to its page; an address of the web is given as it is.
    #[test]
    fn the_links_of_a_book_lead_to_its_notes_its_places_and_the_web() {
        use crate::reading::{Target, follow, link_at, links};
        let dir = folder("links");
        let path = dir.join("links.fb2");
        let far = r##"<section id="far"><title><p>Chapter Three</p></title>
<p>See <a l:href="#far">this place</a> and <a l:href="https://example.org/">a site</a>.</p></section>"##;
        std::fs::write(&path, book(&format!("{}{far}", chapters()))).expect("written");
        let size = (600, 900);
        let texts = page_texts(&path).expect("reads").expect("has text");
        let all: Vec<(usize, crate::reading::LinkBox)> = (0..texts.len())
            .flat_map(|p| links(&path, p, size).expect("links").into_iter().map(move |l| (p, l)))
            .collect();
        let tos: Vec<(&str, bool, bool)> = all.iter().map(|(_, l)| (l.to.as_str(), l.note, l.web)).collect();
        assert_eq!(
            tos,
            [
                ("#n1", true, false),
                ("#far", false, false),
                ("https://example.org/", false, true)
            ]
        );
        let (page, note) = &all[0];
        assert!(texts[*page].contains("strong"), "{:?}", texts[*page]);
        let middle = (
            note.drawn.x + note.drawn.width / 2,
            note.drawn.y + note.drawn.height / 2,
        );
        assert_eq!(
            link_at(&path, *page, size, middle.0, middle.1).expect("reads").as_ref(),
            Some(note)
        );
        match follow(&path, "#n1", true).expect("reads") {
            Some(Target::Note { text, page: Some(at) }) => {
                assert!(text.contains("The note."), "{text}");
                assert!(texts[at].contains("The note."));
            }
            other => panic!("{other:?}"),
        }
        match follow(&path, "#far", false).expect("reads") {
            Some(Target::Page { page, .. }) => assert!(texts[page].contains("Chapter Three"), "{:?}", texts[page]),
            other => panic!("{other:?}"),
        }
        assert_eq!(
            follow(&path, "https://example.org/", false).expect("reads"),
            Some(Target::Web("https://example.org/".into()))
        );
        assert_eq!(follow(&path, "#nowhere", false).expect("reads"), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_book_is_laid_out_with_its_cover_contents_and_notes() {
        let dir = folder("book");
        let path = dir.join("test.fb2");
        std::fs::write(&path, book(&chapters())).expect("written");
        let (cover, count) = render_page(&path, 0).expect("the cover");
        assert!(count >= 5, "{count} pages");
        // the cover fills the page: blue in the middle
        let [r, g, b, _] = cover.get_pixel(cover.width() / 2, cover.height() / 2).0;
        assert!(b > 150 && r < 80 && g < 130, "{r} {g} {b}");
        let contents = contents(&path).expect("reads").expect("has contents");
        let titles: Vec<&str> = contents.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(
            titles,
            ["Anna Writer A Test Book", "Chapter One", "Chapter Two", "Notes"]
        );
        let texts = page_texts(&path).expect("reads").expect("has text");
        let two = contents[2].page.expect("a page");
        assert!(texts[two].contains("The needle is here."), "{:?}", texts[two]);
        assert!(texts.last().is_some_and(|t| t.contains("The note.")));
        let (mut page, _) = render_page(&path, two).expect("the page");
        assert_eq!(mark_words(&path, two, "needle", &mut page).expect("marks"), 1);
        let first = render_first_page(&path).expect("the first page");
        assert_eq!(first.dimensions(), cover.dimensions());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_card_says_what_the_description_does() {
        let dir = folder("card");
        let path = dir.join("card.fb2");
        std::fs::write(&path, book("<section><p>Text.</p></section>")).expect("written");
        let rows = properties(&path);
        let get = |label: &str| rows.iter().find(|(l, _)| l == label).map(|(_, v)| v.as_str());
        assert_eq!(get("Title"), Some("A Test Book"));
        assert_eq!(get("Author"), Some("Anna Writer"));
        assert_eq!(get("Language"), Some("en"));
        assert_eq!(get("Series"), Some("Tests, 2"));
        assert_eq!(get("Publisher"), Some("Nobody"));
        assert_eq!(get("Pictures"), Some("1"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn windows_1251_and_a_zip_are_read() {
        let dir = folder("encodings");
        let russian = "Глава первая. Съешь же ещё этих мягких французских булок, да выпей чаю. Ёж, «кавычки» — тире.";
        let xml = format!(
            r#"<?xml version="1.0" encoding="windows-1251"?><FictionBook {NS}><body><section><p>{russian}</p></section></body></FictionBook>"#
        );
        let encoded: Vec<u8> = xml
            .chars()
            .map(|c| {
                (0u8..=255)
                    .find(|&b| cp1251(b) == c)
                    .expect("every letter is in Windows-1251")
            })
            .collect();
        let path = dir.join("cp1251.fb2");
        std::fs::write(&path, &encoded).expect("written");
        let texts = page_texts(&path).expect("reads").expect("has text");
        assert!(texts[0].contains("Съешь же ещё"), "{:?}", texts[0]);
        assert!(texts[0].contains("«кавычки» — тире."), "{:?}", texts[0]);

        let zipped = dir.join("book.fb2.zip");
        let mut file = std::fs::File::create(&zipped).expect("created");
        file.write_all(&crate::archive::tests::zip(&[("inner.fb2", &encoded, true)]))
            .expect("written");
        drop(file);
        assert!(is_fb2(&zipped));
        let texts = page_texts(&zipped).expect("reads").expect("has text");
        assert!(texts[0].contains("Ёж"), "{:?}", texts[0]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_damaged_or_hostile_file_is_an_error_and_not_a_crash() {
        let dir = folder("hostile");
        // a book cut short: read mended (`xml::mend`), its elements closed where the file ends, and said so at its end
        let cut = dir.join("cut.fb2");
        std::fs::write(&cut, &book(&chapters()).as_bytes()[..900]).expect("written");
        assert!(render_first_page(&cut).is_ok());
        let last = blocks(&cut).expect("read").into_iter().rev().find_map(|b| match b {
            Block::Paragraph { spans, .. } => Some(spans.into_iter().map(|s| s.text).collect::<String>()),
            _ => None,
        });
        assert!(last.is_some_and(|t| t.contains("not to have been downloaded whole")));
        book::set_show_cut(false);
        let hidden = blocks(&cut).map(|b| {
            b.iter().any(|b| matches!(b, Block::Paragraph { spans, .. } if spans.iter().any(|s| s.text.contains("downloaded whole"))))
        });
        book::set_show_cut(true);
        assert_eq!(hidden.ok(), Some(false));
        let cases: [(&str, Vec<u8>); 4] = [
            ("other.fb2", b"<?xml version=\"1.0\"?><html><body/></html>".to_vec()),
            (
                "mac-cyrillic.fb2",
                b"<?xml version=\"1.0\" encoding=\"x-mac-cyrillic\"?><FictionBook/>".to_vec(),
            ),
            ("empty.fb2", Vec::new()),
            ("bad-zip.fb2.zip", b"PK\x03\x04 not really a zip".to_vec()),
        ];
        for (name, data) in cases {
            let path = dir.join(name);
            std::fs::write(&path, data).expect("written");
            assert!(render_page(&path, 0).is_err(), "{name}");
            assert!(render_first_page(&path).is_err(), "{name}");
        }
        // sections nested far deeper than anyone writes, and a picture that is no picture: read, with limits
        let deep = format!(
            "{}<p>Deep.</p><image l:href=\"#nothing\"/>{}",
            "<section>".repeat(500),
            "</section>".repeat(500)
        );
        let path = dir.join("deep.fb2");
        std::fs::write(&path, book(&deep)).expect("written");
        let texts = page_texts(&path).expect("reads").expect("has text");
        assert!(texts.iter().any(|t| t.contains("Deep.")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_name_says_fb2() {
        assert!(is_fb2(Path::new("a/Book.FB2")));
        assert!(is_fb2(Path::new("book.fb2.zip")));
        assert!(is_fb2(Path::new("book.fbz")));
        assert!(!is_fb2(Path::new("book.zip")));
        assert!(!is_fb2(Path::new("book.epub")));
    }

    #[test]
    fn a_table_is_read_with_its_header_its_spans_and_its_cells_lines() {
        let xml = r#"<table><thead><tr><th>Set</th><th colspan="2">Combinations</th></tr></thead>
<tbody><tr><td rowspan="2"><b>Digits</b></td><td>1 <i>million</i></td><td>100 mil<b>lion</b></td></tr>
<tr><td><p>Two</p><p>lines</p></td><td>with<br/>a break<table><tr><td>inner</td></tr></table></td></tr>
<tr><td colspan="999999">wide</td><td rowspan="x">bad span</td></tr></tbody></table>"#;
        let document = crate::xml::parse(xml).expect("parses");
        let table = table_of(document.root_element(), 4.0, |c| CellRead::plain(cell_paragraphs(c)));
        assert_eq!(table.left, 4.0);
        type Seen<'t> = (&'t str, usize, usize, bool, bool);
        let texts: Vec<Vec<String>> = table
            .rows
            .iter()
            .map(|r| r.cells.iter().map(book::Cell::text).collect())
            .collect();
        let rows: Vec<Vec<Seen<'_>>> = table
            .rows
            .iter()
            .zip(&texts)
            .map(|(r, texts)| {
                r.cells
                    .iter()
                    .zip(texts)
                    .map(|(c, t)| (t.as_str(), c.columns, c.rows, c.head, c.bold))
                    .collect()
            })
            .collect();
        assert_eq!(
            rows,
            [
                vec![("Set", 1, 1, true, true), ("Combinations", 2, 1, true, true)],
                vec![
                    ("Digits", 1, 2, false, true),
                    ("1 million", 1, 1, false, false),
                    ("100 million", 1, 1, false, false)
                ],
                // the inner table's rows are not rows of this one; its text is the cell's
                vec![
                    ("Two\nlines", 1, 1, false, false),
                    ("with\na break\ninner", 1, 1, false, false)
                ],
                vec![("wide", MAX_SPAN, 1, false, false), ("bad span", 1, 1, false, false)],
            ]
        );
        assert_eq!(
            table.rows.iter().map(|r| r.head).collect::<Vec<_>>(),
            [true, false, false, false]
        );
    }

    /// The blocks of a book whose body is `body`, written to a file of test `name`.
    fn blocks_of(name: &str, body: &str) -> Vec<Block> {
        let dir = folder(name);
        let path = dir.join("book.fb2");
        std::fs::write(&path, book(body)).expect("written");
        let blocks = blocks(&path).expect("reads");
        let _ = std::fs::remove_dir_all(dir);
        blocks
    }

    #[test]
    fn epigraphs_citations_and_stanzas_are_boxes_set_in_and_a_citations_author_is_inside_its_box() {
        let blocks = blocks_of(
            "fb2-boxes",
            "<section><title><p>One</p></title>\
             <epigraph><p>Epigraph line.</p><text-author>Epigraph author</text-author></epigraph>\
             <cite><p>Cited line.</p><text-author>Cite author</text-author></cite>\
             <poem><stanza><title><p>Stanza title</p></title><v>A verse.</v></stanza></poem>\
             <p>Plain.</p></section>",
        );
        // each paragraph with the box it is in (its left and right margins)
        let mut boxes: Vec<[f32; 2]> = Vec::new();
        let mut placed: Vec<(String, Option<[f32; 2]>)> = Vec::new();
        for block in &blocks {
            match block {
                Block::Open(b) => boxes.push([b.margin[3], b.margin[1]]),
                Block::Close => {
                    boxes.pop();
                }
                Block::Paragraph { spans, .. } => {
                    placed.push((spans.iter().map(|s| s.text.as_str()).collect(), boxes.last().copied()));
                }
                _ => {}
            }
        }
        let inside = |text: &str| placed.iter().find(|(t, _)| t == text).map(|(_, b)| *b).expect(text);
        assert_eq!(inside("Epigraph line."), Some([book::PAGE.0 * 0.3, 0.0]));
        assert_eq!(inside("Cited line."), Some([SIZE * 2.0, SIZE * 2.0]));
        // a citation's author inside it, at its right edge
        assert_eq!(inside("Cite author"), Some([SIZE * 2.0, SIZE * 2.0]));
        assert_eq!(inside("A verse."), Some([SIZE * 3.0, 0.0]));
        // as on the page, as their insets had them: the authors, a stanza's title, the text
        for text in ["Epigraph author", "Stanza title", "Plain."] {
            assert_eq!(inside(text), None, "{text}");
        }
    }

    /// The spans of the paragraphs that hold `text`.
    fn spans_with(blocks: &[Block], text: &str) -> Vec<Span> {
        blocks
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph { spans, .. } if spans.iter().any(|s| s.text.contains(text)) => Some(spans.clone()),
                _ => None,
            })
            .flatten()
            .collect()
    }

    #[test]
    fn strikethrough_sub_and_sup_are_set_as_in_an_epub() {
        let blocks = blocks_of(
            "styles",
            "<section><p>Plain <strikethrough>struck</strikethrough> H<sub>2</sub>O x<sup>3</sup> \
             <strong><sub>both</sub></strong> end.</p></section>",
        );
        let spans = spans_with(&blocks, "Plain");
        let span = |text: &str| spans.iter().find(|s| s.text == text).expect(text).clone();
        assert!(span("struck").strike && !span("struck").lowered);
        assert!(span("2").lowered && !span("2").raised);
        assert!(span("3").raised && !span("3").lowered);
        assert!(span("both").lowered && span("both").bold);
        // the text around them in one plain span each, not joined to the styled ones
        assert!(
            spans
                .iter()
                .any(|s| s.text == " end." && !s.strike && !s.lowered && !s.raised)
        );
    }

    #[test]
    fn a_picture_inside_a_paragraph_is_laid_out_between_its_two_halves() {
        let blocks = blocks_of(
            "inline",
            r##"<section><p>Before the icon <image l:href="#cover.png"/> and after it.</p>
<p>Only <image l:href="#nothing"/></p></section>"##,
        );
        let at = blocks
            .iter()
            .position(|b| matches!(b, Block::Paragraph { spans, .. } if spans[0].text.starts_with("Before")))
            .expect("the first half");
        match &blocks[at..at + 5] {
            [
                Block::Paragraph { style: first, .. },
                Block::Picture(Some(picture), _),
                Block::Paragraph { spans, style: after },
                Block::Paragraph { spans: only, .. },
                Block::Picture(None, _),
            ] => {
                assert!(first.indent && !after.indent);
                assert_eq!(picture.dimensions(), (60, 90));
                assert!(spans[0].text.contains("and after it."));
                assert_eq!(only[0].text.trim(), "Only");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_paragraph_of_a_picture_alone_is_that_picture_and_one_of_code_alone_a_line_of_code() {
        // as pandoc, asciidoctor and other converters write a figure and a listing
        let blocks = blocks_of(
            "alone",
            r##"<section><p>Text before.</p><p><image l:href="#cover.png"/></p><subtitle><image l:href="#cover.png"/></subtitle>
<p><code>    indented   code</code></p><p>Some <code>code</code> in prose.</p></section>"##,
        );
        let at = blocks
            .iter()
            .position(|b| matches!(b, Block::Paragraph { spans, .. } if spans[0].text == "Text before."))
            .expect("the text");
        match &blocks[at + 1..at + 5] {
            [
                Block::Picture(Some(_), _),
                Block::Picture(Some(_), _),
                Block::Paragraph { spans: code, style },
                Block::Paragraph {
                    spans: prose,
                    style: body,
                },
            ] => {
                assert_eq!(code.len(), 1);
                assert!(code[0].mono);
                // the leading spaces kept as figure spaces, the spaces inside kept
                assert!(
                    code[0].text.starts_with("\u{2007}\u{2007}\u{2007}\u{2007}indented"),
                    "{:?}",
                    code[0].text
                );
                assert!(style.code && !style.indent && style.align == book::Align::Left);
                assert!(prose.iter().any(|s| s.mono) && !body.code && body.indent);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_cells_align_and_valign_are_read_from_it_or_its_row() {
        let xml = r#"<table><tr align="right"><td>row's</td><td align="center" valign="middle">own</td>
<td align="left" valign="bottom">left</td><td align="nonsense">bad</td></tr><tr><td>none</td></tr></table>"#;
        let document = crate::xml::parse(xml).expect("parses");
        let table = table_of(document.root_element(), 0.0, |c| CellRead::plain(cell_paragraphs(c)));
        let seen: Vec<(Option<book::Align>, book::VAlign)> = table
            .rows
            .iter()
            .flat_map(|r| r.cells.iter().map(|c| (c.align, c.valign)))
            .collect();
        use book::{Align, VAlign};
        assert_eq!(
            seen,
            [
                (Some(Align::Right), VAlign::Top),
                (Some(Align::Center), VAlign::Middle),
                (Some(Align::Left), VAlign::Bottom),
                // a value not known falls to the row's
                (Some(Align::Right), VAlign::Top),
                (None, VAlign::Top),
            ]
        );
    }

    #[test]
    fn a_cell_keeps_the_look_of_its_words() {
        let xml = r#"<table><tr><td><strong>Bold</strong> and <emphasis>italic</emphasis> x<sup>2</sup> H<sub>2</sub>O
<code>mono</code></td><td>  spaced
   out  </td></tr></table>"#;
        let document = crate::xml::parse(xml).expect("parses");
        let table = table_of(document.root_element(), 0.0, |c| CellRead::plain(cell_paragraphs(c)));
        let cell = &table.rows[0].cells[0];
        assert_eq!(cell.text(), "Bold and italic x2 H2O mono");
        let spans = &cell.paragraphs[0];
        let has = |text: &str, test: fn(&Span) -> bool| spans.iter().any(|s| s.text == text && test(s));
        assert!(has("Bold", |s| s.bold));
        assert!(has("italic", |s| s.italic));
        assert!(has("2", |s| s.raised) && has("2", |s| s.lowered));
        assert!(has("mono", |s| s.mono));
        // white space as HTML shows it: one space, none at the ends
        assert_eq!(table.rows[0].cells[1].text(), "spaced out");
    }

    #[test]
    fn a_hostile_table_is_cut_at_its_limits() {
        // more cells than a table keeps: the rows past them are left out
        let row = format!("<tr>{}</tr>", "<td>a</td>".repeat(500));
        let xml = format!("<table>{}</table>", row.repeat(book::MAX_CELLS / 500 + 3));
        let document = crate::xml::parse(&xml).expect("parses");
        let table = table_of(document.root_element(), 0.0, |c| CellRead::plain(cell_paragraphs(c)));
        let cells: usize = table.rows.iter().map(|r| r.cells.len()).sum();
        assert_eq!(cells, book::MAX_CELLS);
        // a cell of more spans than a cell keeps: its words all there, in at most as many spans
        let words = "<strong>w</strong> <emphasis>w</emphasis> ".repeat(book::MAX_CELL_SPANS * 2);
        let xml = format!("<table><tr><td>{words}</td><td>b</td></tr></table>");
        let document = crate::xml::parse(&xml).expect("parses");
        let table = table_of(document.root_element(), 0.0, |c| CellRead::plain(cell_paragraphs(c)));
        let cell = &table.rows[0].cells[0];
        assert!(cell.paragraphs.iter().map(Vec::len).sum::<usize>() <= book::MAX_CELL_SPANS);
        assert_eq!(cell.text().split_whitespace().count(), book::MAX_CELL_SPANS * 4);
        // nested deep: read, no crash
        let xml = format!("{}x{}", "<table><tr><td>".repeat(200), "</td></tr></table>".repeat(200));
        let document = crate::xml::parse(&xml).expect("parses");
        let table = table_of(document.root_element(), 0.0, |c| CellRead::plain(cell_paragraphs(c)));
        assert_eq!(table.rows[0].cells[0].text(), "x");
    }

    #[test]
    fn koi8_r_is_read_and_an_undeclared_single_byte_russian_file_is_told_by_its_letters() {
        let russian = "Глава первая. Съешь же ещё этих мягких французских булок, да выпей чаю. Ёж.";
        let encode = |text: &str, of: fn(u8) -> char| -> Vec<u8> {
            text.chars()
                .map(|c| {
                    (0u8..=255)
                        .find(|&b| of(b) == c)
                        .expect("every letter is in the encoding")
                })
                .collect()
        };
        // the letters of KOI8-R in their order there (RFC 1489), small then capital
        let small: String = (0xC0..=0xDF).map(koi8r).collect();
        assert_eq!(small, "юабцдефгхийклмнопярстужвьызшэщчъ");
        let capital: String = (0xE0..=0xFF).map(koi8r).collect();
        assert_eq!(capital, small.to_uppercase());
        assert_eq!((koi8r(0xA3), koi8r(0xB3)), ('ё', 'Ё'));

        let declared = |encoding: &str| format!(r#"<?xml version="1.0" encoding="{encoding}"?><p>{russian}</p>"#);
        let undeclared = format!("<p>{russian}</p>");
        for (xml, of) in [
            (declared("KOI8-R"), koi8r as fn(u8) -> char),
            (undeclared.clone(), koi8r),
            (undeclared.clone(), cp1251),
        ] {
            let text = decode_text(&encode(&xml, of)).expect("read");
            assert!(text.contains(russian), "{text}");
        }
        // UTF-8 stays UTF-8: valid, or with a byte spoilt
        let mut spoilt = undeclared.clone().into_bytes();
        spoilt.insert(10, 0xFF);
        let text = decode_text(&spoilt).expect("read");
        assert!(text.contains("Съешь же ещё") && text.contains('\u{FFFD}'), "{text}");
        assert_eq!(decode_text(undeclared.as_bytes()).expect("read"), undeclared);
        // bytes that are no UTF-8 and have no Russian letters: UTF-8 with replacement marks, as before
        assert_eq!(decode_text(b"a\x80b").expect("read"), "a\u{FFFD}b");

        // a whole book in KOI8-R with no declaration, through the layout
        let dir = folder("koi8");
        let path = dir.join("koi8.fb2");
        let xml = format!("<FictionBook {NS}><body><section><p>{russian}</p></section></body></FictionBook>");
        std::fs::write(&path, encode(&xml, koi8r)).expect("written");
        let texts = page_texts(&path).expect("reads").expect("has text");
        assert!(texts[0].contains("французских булок"), "{:?}", texts[0]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
