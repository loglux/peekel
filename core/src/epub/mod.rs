//! EPUB, the e-book of most shops and libraries: a ZIP with a package file (OPF: the description of the book, the list of its parts,
//! their order) and the text as XHTML files, one a chapter or so. Read into the blocks of `book`, as FB2 is, and laid out the same way:
//! the cover, each part of the order on a new page, headings, paragraphs with emphasis and strong, lists, quotations, preformatted
//! text, tables, pictures. The contents come from the book's own (`nav.xhtml` of EPUB 3, `toc.ncx` of EPUB 2), and lead to a part or
//! to a place inside one. The style sheets a part links and holds go through the cascade (`css`): each element's display, margins,
//! indent, alignment, background and whether it is set in a monospace font (many books mark their listings so and not with `pre`).
//! A part with no sheet at all keeps the look of the books here (`css::PLAIN_SHEET`).
//!
//! A book with DRM (`META-INF/rights.xml`, or `encryption.xml` naming a cipher that is not the obfuscation of fonts) is not opened:
//! its text cannot be read without the shop's key, and the card says so. Limits: the file (`MAX_BYTES`), each part unpacked
//! (`MAX_PART`), the parts of the order, the depth of the markup followed, the lines of the contents, and the pictures (`book`).
//!
//! An XHTML file is XML, but one with HTML's named entities (`&nbsp;`) and a DOCTYPE that the XML parser refuses (`xml::parse` takes no
//! DTD, so entities cannot multiply): the DOCTYPE is cut out and the entities of HTML that books use are put as their letters.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;

use image::RgbaImage;
use peekel_math::{Piece, Position};
use roxmltree::Node;

use crate::archive::Archive;
use crate::book::{self, Align, Block, Fit, SIZE, Span, Style};
use crate::book_fonts;
use crate::css::{self, Cascade, Computed, Display, Marker, Origin, Shift};
use crate::decode::{ContentsItem, DecodeError};
use crate::fb2::CellRead;
use crate::fb2::{decode_text, plain_text};
use crate::guard::{read_limited, unreadable};
use crate::xml::{attr, child, children, descendant, resolve};

/// A bigger file is refused before it is read: as large as a PDF (`pdf::MAX_BYTES`). The book is never read whole: its parts and
/// pictures are unpacked from the file one by one (`Archive::open`), each within its own limit.
pub const MAX_BYTES: u64 = 1024 * 1024 * 1024;
/// The largest part unpacked: an XHTML file, the package, the contents.
const MAX_PART: usize = 64 * 1024 * 1024;
/// The largest picture file unpacked.
const MAX_PICTURE: usize = 64 * 1024 * 1024;
/// The most letters (not counting spaces) of a first part whose picture is taken for the cover when the package names none.
const MAX_COVER_TEXT: usize = 100;
/// Parts of the order read at most.
const MAX_SPINE: usize = 5_000;
/// Elements nested deeper than this are read as plain text.
const MAX_DEPTH: usize = 64;
/// Lines of the contents read at most, and the longest one, in characters.
const MAX_TOC: usize = 20_000;
const MAX_TITLE: usize = 200;
/// The longest paragraph before a table taken for its caption (`Reader::keep_caption`), in letters.
const MAX_CAPTION: usize = 200;
/// The most blocks a book makes.
const MAX_BLOCKS: usize = 4_000_000;
/// The pictures of the book an inline drawing names, stored in it, together at most this many bytes (`Reader::drawing`).
const MAX_DRAWING_PICTURES: usize = 24 * 1024 * 1024;
/// Style sheets read at most, and the largest one read.
const MAX_SHEETS: usize = 100;
const MAX_SHEET: usize = 4 * 1024 * 1024;
/// The namespace of EPUB's own elements and attributes (`epub:switch`, `epub:type`).
const OPS: &str = "http://www.idpf.org/2007/ops";
/// MathML's namespace, as `epub:case` names it in `required-namespace`.
const MATHML: &str = "http://www.w3.org/1998/Math/MathML";

mod looks;
mod package;
mod reader;
#[allow(unused_imports)]
pub use looks::*;
#[allow(unused_imports)]
pub use package::*;
#[allow(unused_imports)]
pub use reader::*;

/// The blocks of the book at `path`.
pub fn blocks(path: &Path) -> Result<Vec<Block>, DecodeError> {
    read_spine(path, Which::Whole, usize::MAX).map(|(blocks, _)| blocks)
}

/// The blocks of the items `items` of an EPUB book's spine alone, as the whole book has them (each begins on a new page) but for what
/// `book::settle_links` makes of links out of them: for a book opened again at a place inside it, its index kept
/// (`book::set_index_dir`; `docs/internal/layout.md`, "Reading by parts", step 3, B).
pub fn window_blocks(path: &Path, items: std::ops::Range<usize>) -> Result<Vec<Block>, DecodeError> {
    read_spine(path, Which::Items(items), usize::MAX).map(|(blocks, _)| blocks)
}

/// What of a book's spine is read (`read_spine`).
enum Which {
    /// All of it; its index kept (`book::save_index`).
    Whole,
    /// Its start (`start_blocks`).
    Start,
    /// These items (`window_blocks`).
    Items(std::ops::Range<usize>),
}

/// The blocks of the start of an EPUB book: its spine's items read in order until two of them are and the letters of its paragraphs
/// reach `book::EVEN_SIZE_LETTERS` (the book's even size is of so many), and whether that is the whole book. For a book opened at its
/// start, shown before the rest is read (`book::open_at`; `docs/internal/layout.md`, "reading it by parts", step 2). Its blocks are
/// those of the whole book's start, as `blocks` reads them, but for what `book::settle_links` makes of links into the parts not read.
pub fn start_blocks(path: &Path) -> Result<(Vec<Block>, bool), DecodeError> {
    read_spine(path, Which::Start, 1)
}

/// The blocks of the book at `path` (`blocks`), or of its start only (`start_blocks`), and whether they are of all of it.
fn read_spine(path: &Path, which: Which, threads: usize) -> Result<(Vec<Block>, bool), DecodeError> {
    let start = matches!(which, Which::Start);
    if std::fs::metadata(path).map_err(unreadable)?.len() > MAX_BYTES {
        return Err(DecodeError::FileTooLarge(MAX_BYTES));
    }
    let shared = std::sync::Arc::new(Archive::open(path)?);
    let archive = &*shared;
    if !is_epub_archive(archive) && !archive.contains("META-INF/container.xml") {
        return Err(unreadable("not an EPUB book"));
    }
    if protected(archive) {
        return Err(unreadable("the book is protected by DRM: its text cannot be read"));
    }
    let package = package(archive)?;
    if package.spine.is_empty() {
        return Err(unreadable("the book has no text in its order"));
    }
    let toc = toc(archive, &package);
    let new_reader = || {
        let mut reader = Reader::new(Source::Archive(archive), false);
        reader.on_disk = Some(std::sync::Arc::clone(&shared));
        reader.lang = package.lang.as_deref().map(std::sync::Arc::from);
        reader.fonts = book_fonts::BookFonts::new(
            hidden_fonts(archive),
            book_fonts::Keys::new(package.unique_id.as_deref(), &package.identifiers),
        );
        reader
    };
    let lines_of = |path: &String| {
        // a part that the contents do not name gets no line; with no contents at all, each part is named by its heading
        let mut lines: Vec<TocLine> = toc.iter().filter(|l| &l.path == path).cloned().collect();
        if toc.is_empty()
            && let Some(title) = heading_line(archive, path)
        {
            lines.push(TocLine {
                path: path.clone(),
                fragment: None,
                depth: 0,
                title,
            });
        }
        lines
    };
    let mut reader = new_reader();
    let at_start = !matches!(&which, Which::Items(items) if items.start > 0);
    if at_start
        && let Some(cover) = &package.cover
        && let Some(image) = reader
            .pictures
            .lock()
            .ok()
            .and_then(|mut pictures| pictures.get_entry(&shared, cover, MAX_PICTURE))
    {
        reader.push(Block::Cover(image));
    }
    let cover = package.cover.as_deref();
    // the whole book: its parts read at once, on threads of their own; the start alone, in turn (`start_blocks`)
    let items = match &which {
        Which::Items(items) => items.start.min(package.spine.len())..items.end.min(package.spine.len()),
        _ => 0..package.spine.len(),
    };
    // where each item begins in the blocks, for the index of the whole book (the cover is the first item's)
    let mut starts = Vec::new();
    if !start {
        // each item's size as the archive says it, for the largest to be read first
        let sizes: HashMap<String, u64> = archive
            .entries()
            .map(|(name, _, size)| (name.to_lowercase(), size))
            .collect();
        let sizes: Vec<u64> = package.spine[items.clone()]
            .iter()
            .map(|p| sizes.get(&p.to_lowercase()).copied().unwrap_or(0))
            .collect();
        for blocks in read_parts(
            (&package.spine[items.clone()], &sizes),
            items.start,
            (&new_reader, &lines_of),
            cover,
            &reader.pictures,
            threads,
        ) {
            starts.push(if starts.is_empty() { 0 } else { reader.blocks.len() });
            let mut blocks = blocks.into_iter();
            // the new page each part begins with, as after blocks before it, not before the first
            let first = blocks
                .next()
                .filter(|b| !reader.blocks.is_empty() || !matches!(b, Block::NewPage));
            for block in first.into_iter().chain(blocks) {
                reader.push(block);
            }
        }
    }
    if let Which::Items(_) = which {
        book::settle_links(&mut reader.blocks);
        return Ok((reader.blocks, false));
    }
    if matches!(which, Which::Whole) && package.spine.len() >= 2 && reader.blocks.len() < MAX_BLOCKS {
        book::save_index(path, &book::index_of(&reader.blocks, &starts));
    }
    let (mut letters, mut counted) = (0usize, 0usize);
    for (index, path) in package.spine.iter().enumerate().filter(|_| start) {
        let lines = lines_of(path);
        reader.part(path, lines, if index < 3 { cover } else { None });
        // the start of the book: two parts or more, and the letters its even size is taken from
        if start && index >= 1 && index + 1 < package.spine.len() {
            for block in &reader.blocks[counted..] {
                if let Block::Paragraph { spans, .. } = block {
                    letters += spans.iter().map(|s| s.text.chars().count()).sum::<usize>();
                }
            }
            counted = reader.blocks.len();
            if letters >= book::EVEN_SIZE_LETTERS {
                book::settle_links(&mut reader.blocks);
                return Ok((reader.blocks, false));
            }
        }
    }
    book::settle_links(&mut reader.blocks);
    if !reader.blocks.iter().any(|b| {
        matches!(b, Block::Paragraph { .. } | Block::Picture(..) | Block::Cover(_))
            || matches!(b, Block::Table(t) if t.has_text())
    }) {
        return Err(unreadable("the book has no text"));
    }
    Ok((reader.blocks, true))
}

/// How `read_parts` makes a reader for a part: as the book's first reader is made.
type NewReader<'f, 'r, 'a> = dyn Fn() -> Reader<'r, 'a> + Sync + 'f;

/// How `read_parts` finds the lines of the contents that lead to a part.
type LinesOf<'f> = dyn Fn(&String) -> Vec<TocLine> + Sync + 'f;

/// The blocks of each part of `spine`, in its order: read at once by readers on at most `threads` threads of their own
/// (`guard::threads`: as many as can run, no more than the parts; `guard::spawn_scoped_worker`, within the stacks' budget), the largest parts by `sizes` taken
/// first,
/// each part by a reader as `new_reader` makes it, the pictures of the book shared (`pictures`, within its limits), as if parts were
/// before it (`Reader::after_text`). A part no thread read (none could be made) is read here, after them.
fn read_parts<'r, 'a>(
    (spine, sizes): (&[String], &[u64]),
    first: usize,
    (new_reader, lines_of): (&NewReader<'_, 'r, 'a>, &LinesOf<'_>),
    cover: Option<&str>,
    pictures: &std::sync::Arc<std::sync::Mutex<book::Pictures>>,
    threads: usize,
) -> Vec<Vec<Block>> {
    let read_one = |reader: &mut Reader<'r, 'a>, index: usize, path: &String| {
        reader.blocks.clear();
        reader.after_text = true;
        reader.part(path, lines_of(path), if first + index < 3 { cover } else { None });
        std::mem::take(&mut reader.blocks)
    };
    let next = std::sync::atomic::AtomicUsize::new(0);
    let threads = crate::guard::threads(spine.len()).min(threads.max(1));
    // the largest first, so that the last one read is a small one, not the largest begun last (a book's one item of half of it)
    let mut order: Vec<usize> = (0..spine.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(sizes.get(i).copied().unwrap_or(0)));
    #[cfg(test)]
    let math_font = crate::math_font::chosen_for_thread();
    let mut read: Vec<Option<Vec<Block>>> = (0..spine.len()).map(|_| None).collect();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .filter_map(|_| {
                crate::guard::spawn_scoped_worker(scope, "book part", || {
                    #[cfg(test)]
                    if let Some(font) = math_font.clone() {
                        crate::math_font::choose_for_thread(font);
                    }
                    let mut reader = new_reader();
                    reader.pictures = std::sync::Arc::clone(pictures);
                    let mut out = Vec::new();
                    loop {
                        let taken = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some((index, path)) = order.get(taken).and_then(|&i| Some((i, spine.get(i)?))) else {
                            break;
                        };
                        out.push((index, read_one(&mut reader, index, path)));
                    }
                    out
                })
                .ok()
            })
            .collect();
        for (index, blocks) in handles.into_iter().filter_map(|h| h.join().ok().flatten()).flatten() {
            if let Some(slot) = read.get_mut(index) {
                *slot = Some(blocks);
            }
        }
    });
    let mut reader = None;
    spine
        .iter()
        .zip(read)
        .enumerate()
        .map(|(index, (path, blocks))| {
            blocks.unwrap_or_else(|| {
                let reader = reader.get_or_insert_with(|| {
                    let mut reader = new_reader();
                    reader.pictures = std::sync::Arc::clone(pictures);
                    reader
                });
                read_one(reader, index, path)
            })
        })
        .collect()
}

/// The blocks of a page of HTML made XML (`html`), whose file is `name` in `folder`: its body read as a part of a book is, its headings
/// the contents, its pictures from the folder (or from the links themselves), its style from its `style` elements and the style
/// sheets it links to in the folder.
pub(crate) fn page_blocks(xml: &str, folder: &Path, name: &str) -> Result<Vec<Block>, DecodeError> {
    let document = crate::xml::parse(xml)?;
    let root = document.root_element();
    let mut reader = Reader::new(Source::Folder(folder), true);
    let body = descendant(root, "body").unwrap_or(root);
    reader.read_body(root, body, name);
    book::settle_links(&mut reader.blocks);
    if !reader.blocks.iter().any(|b| {
        matches!(b, Block::Paragraph { .. } | Block::Picture(..)) || matches!(b, Block::Table(t) if t.has_text())
    }) {
        return Err(unreadable("the page has no text"));
    }
    Ok(reader.blocks)
}

/// The first heading of a part, for a book with no contents of its own.
fn heading_line(archive: &Archive<'_>, path: &str) -> Option<String> {
    let text = part(archive, path).ok()?;
    let mut mended = None;
    let (document, _) = crate::xml::parse_or_mend(&text, &mut mended).ok()?;
    let heading = document
        .descendants()
        .find(|n| n.is_element() && matches!(n.tag_name().name(), "h1" | "h2" | "h3"))?;
    let title: String = plain_text(heading).chars().take(MAX_TITLE).collect();
    (!title.is_empty()).then_some(title)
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

/// The contents: the book's own, with the pages its lines lead to.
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

/// What the package says of the book, for its card; and whether it is locked by DRM.
pub fn properties(archive: &Archive<'_>) -> Vec<(String, String)> {
    let mut rows = match package(archive) {
        Ok(package) => {
            let mut rows = package.rows;
            if package.pictures > 0 {
                rows.push(("Pictures".to_string(), package.pictures.to_string()));
            }
            rows
        }
        Err(_) => Vec::new(),
    };
    if protected(archive) {
        rows.push((
            "Protected".to_string(),
            "by DRM: the text cannot be read without the shop's key".to_string(),
        ));
    }
    rows
}

#[cfg(test)]
#[allow(clippy::expect_used)] // a test that cannot make its fixture should stop at once
mod tests {
    use super::*;

    #[test]
    fn the_letters_of_a_block_are_each_once_in_the_order_of_their_code() {
        let document =
            roxmltree::Document::parse("<p>zebra <b>Ärger</b> 42 ÿ — été Zz <i>жёлтый Ж</i> αβγ Ω 漢字 ٣ ж z</p>")
                .expect("XML");
        // letters of blocks of code points met in any order, the same letter again, digits not ASCII, and signs that are not letters
        let mut want: Vec<char> = "zebra Ärger 42 ÿ — été Zz жёлтый Ж αβγ Ω 漢字 ٣ ж z"
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect();
        want.sort_unstable();
        want.dedup();
        assert_eq!(
            &*letters_of(document.root_element()),
            want.into_iter().collect::<String>()
        );
    }
    use std::sync::Arc;

    /// A note's number (`noteref`, or a short mark) opens its note, one the book hides (`aside`) too; a link goes to a place of a part
    /// or to a part; an address of the web is given as it is.
    #[test]
    fn the_links_of_a_book_lead_to_its_notes_its_places_and_the_web() {
        use crate::reading::{Target, follow, links};
        let opf = r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Links</dc:title><dc:identifier id="uid">l</dc:identifier></metadata>
<manifest><item id="a" href="text/one.xhtml" media-type="application/xhtml+xml"/>
<item id="b" href="text/notes.xhtml" media-type="application/xhtml+xml"/></manifest>
<spine><itemref idref="a"/><itemref idref="b"/></spine></package>"#;
        let page = |body: &str| {
            format!(
                r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>x</title>
<style>aside {{ display: none }}</style></head><body>{body}</body></html>"#
            )
        };
        let one = page(
            r##"<p>A word<a epub:type="noteref" href="notes.xhtml#n1">1</a> and another<a href="#n2">2</a>, a <a href="#far">far place</a>,
<a href="notes.xhtml">the notes</a> and <a href="https://example.org/">a site</a>.</p>
<aside epub:type="footnote" id="n2"><p>The hidden note.</p></aside><p id="far">Far away.</p>"##,
        );
        let notes = page(r#"<h1>Notes</h1><p id="n1">1. The first note.</p>"#);
        let files: Vec<(&str, &[u8], bool)> = vec![
            ("mimetype", b"application/epub+zip", false),
            ("META-INF/container.xml", CONTAINER.as_bytes(), true),
            ("OEBPS/content.opf", opf.as_bytes(), true),
            ("OEBPS/text/one.xhtml", one.as_bytes(), true),
            ("OEBPS/text/notes.xhtml", notes.as_bytes(), true),
        ];
        let path = folder("links").join("links.epub");
        std::fs::write(&path, crate::archive::tests::zip(&files)).expect("written");
        let found = links(&path, 0, (600, 900)).expect("links");
        let tos: Vec<(&str, bool, bool)> = found.iter().map(|l| (l.to.as_str(), l.note, l.web)).collect();
        assert_eq!(
            tos,
            [
                ("OEBPS/text/notes.xhtml#n1", true, false),
                ("OEBPS/text/one.xhtml#n2", true, false),
                ("OEBPS/text/one.xhtml#far", false, false),
                ("OEBPS/text/notes.xhtml", false, false),
                ("https://example.org/", false, true),
            ]
        );
        let texts = crate::decode::page_texts(&path).expect("reads").expect("has text");
        assert!(texts.iter().all(|t| !t.contains("hidden note")), "{texts:?}");
        let note = |to: &str| match follow(&path, to, true).expect("reads") {
            Some(Target::Note { text, .. }) => text,
            other => panic!("{other:?}"),
        };
        assert_eq!(note("OEBPS/text/notes.xhtml#n1"), "1. The first note.");
        assert_eq!(note("OEBPS/text/one.xhtml#n2"), "The hidden note.");
        let page_of = |to: &str| match follow(&path, to, false).expect("reads") {
            Some(Target::Page { page, .. }) => page,
            other => panic!("{other:?}"),
        };
        assert!(texts[page_of("OEBPS/text/one.xhtml#far")].contains("Far away."));
        assert!(texts[page_of("OEBPS/text/notes.xhtml")].starts_with("Notes"));
        // an id the part does not have: the part
        assert_eq!(
            page_of("OEBPS/text/notes.xhtml#gone"),
            page_of("OEBPS/text/notes.xhtml")
        );
        assert_eq!(
            follow(&path, "https://example.org/", false).expect("reads"),
            Some(Target::Web("https://example.org/".into()))
        );
    }

    /// A note's link back to its number leads to the page the number is on, not to where its long paragraph begins; the note
    /// shown on a tap has no mark of that link (`↩`).
    #[test]
    fn a_notes_way_back_leads_to_its_number_and_its_text_has_no_arrow() {
        use crate::reading::{Target, follow};
        let opf = r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Back</dc:title><dc:identifier id="uid">b</dc:identifier></metadata>
<manifest><item id="a" href="one.xhtml" media-type="application/xhtml+xml"/>
<item id="b" href="notes.xhtml" media-type="application/xhtml+xml"/></manifest>
<spine><itemref idref="a"/><itemref idref="b"/></spine></package>"#;
        let page = |body: &str| {
            format!(
                r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>x</title></head><body>{body}</body></html>"#
            )
        };
        let long = "The words of a long paragraph go on and on. ".repeat(300);
        let one = page(&format!(
            r##"<p>{long} Marker<a id="ref1" epub:type="noteref" href="notes.xhtml#n1">1</a> ends it.</p>"##
        ));
        let notes = page(
            r##"<ol><li id="n1" epub:type="endnote"><p>The note. <a href="one.xhtml#ref1" epub:type="backlink">↩︎</a></p></li></ol>"##,
        );
        let files: Vec<(&str, &[u8], bool)> = vec![
            ("mimetype", b"application/epub+zip", false),
            ("META-INF/container.xml", CONTAINER.as_bytes(), true),
            ("OEBPS/content.opf", opf.as_bytes(), true),
            ("OEBPS/one.xhtml", one.as_bytes(), true),
            ("OEBPS/notes.xhtml", notes.as_bytes(), true),
        ];
        let path = folder("back").join("back.epub");
        std::fs::write(&path, crate::archive::tests::zip(&files)).expect("written");
        let texts = crate::decode::page_texts(&path).expect("reads").expect("has text");
        assert!(texts.len() > 3, "{} pages", texts.len());
        match follow(&path, "OEBPS/notes.xhtml#n1", true).expect("reads") {
            Some(Target::Note { text, .. }) => assert_eq!(text, "The note."),
            other => panic!("{other:?}"),
        }
        match follow(&path, "OEBPS/one.xhtml#ref1", false).expect("reads") {
            Some(Target::Page { page, .. }) => assert!(texts[page].contains("Marker"), "{page}: {:?}", texts[page]),
            other => panic!("{other:?}"),
        }
    }

    /// A table is right to left when it is written so: its own `dir`, or the direction of what it stands in
    #[test]
    fn a_table_is_right_to_left_by_its_dir_or_the_text_round_it() {
        let rtl_of = |html: &str| -> Vec<bool> {
            styled(None, html)
                .iter()
                .filter_map(|b| match b {
                    Block::Table(t) => Some(t.rtl),
                    _ => None,
                })
                .collect()
        };
        let row = "<tr><td>a</td><td>b</td></tr>";
        assert_eq!(rtl_of(&format!("<table>{row}</table>")), [false]);
        assert_eq!(rtl_of(&format!(r#"<table dir="rtl">{row}</table>"#)), [true]);
        assert_eq!(rtl_of(&format!(r#"<div dir="rtl"><table>{row}</table></div>"#)), [true]);
        assert_eq!(
            rtl_of(&format!(r#"<div dir="rtl"><table dir="ltr">{row}</table></div>"#)),
            [false]
        );
    }

    /// Hidden text (`visibility: hidden`: Wikisource's run-over lines of a poem, indented by the text before them, hidden) keeps
    /// its place but is not drawn, nor a word of the page, found or counted; a child `visible` again is drawn
    #[test]
    fn hidden_text_keeps_its_place_and_is_no_word() {
        let css = ".h { visibility: hidden } .v { visibility: visible }";
        let shown = styled(Some(css), r#"<p>Alpha <span>secret <b>seen</b> words</span> omega</p>"#);
        let hidden = styled(
            Some(css),
            r#"<p>Alpha <span class="h">secret <b class="v">seen</b> words</span> omega</p>"#,
        );
        let (a, b) = (book::lay_out(&shown, usize::MAX), book::lay_out(&hidden, usize::MAX));
        let (a, b) = (&a.pages[0], &b.pages[0]);
        let place = |page: &crate::book::LaidPage, word: &str| {
            page.words
                .iter()
                .find(|w| w.text == word)
                .map(|w| w.rect.left)
                .expect("the word")
        };
        // "omega" where it was: the hidden words keep their place
        assert_eq!(place(a, "omega"), place(b, "omega"));
        assert!(!b.text.contains("secret") && !b.text.contains("words"), "{:?}", b.text);
        assert!(b.text.contains("seen"), "{:?}", b.text);
        assert!(b.words.iter().all(|w| w.text != "secret"));
        // the count of the text's words is that of the page's: Alpha, seen, omega
        assert_eq!(book::words_of_blocks(&hidden), 3);
        assert_eq!(b.numbers.iter().flatten().count(), 3);
    }

    /// A label that floats (CSS 2.1 §9.5: De Gruyter's formulas' numbers at the right, a verse's at the left) is set at the edge of
    /// the line it stands in, the line as much shorter; its words keep their place in the count, in the text's order
    #[test]
    fn a_floated_label_stands_at_the_edge_of_its_line() {
        let blocks = styled(
            Some(".r { float: right } .l { float: left }"),
            r#"<p>The equation of the line <span class="r">(2.3)</span> holds for every value we take in this chapter and the next, as the reader will see when we come to it.</p>
               <p><span class="l">12</span>Of man's first disobedience, and the fruit of that forbidden tree</p>"#,
        );
        let laid = book::lay_out(&blocks, usize::MAX);
        let page = &laid.pages[0];
        let word = |text: &str| page.words.iter().position(|w| w.text == text).expect("the word");
        let right_edge = page.words.iter().map(|w| w.rect.right).max().unwrap_or(0);
        let left_edge = page.words.iter().map(|w| w.rect.left).min().unwrap_or(0);
        let (number, the) = (&page.words[word("(2.3)")], &page.words[word("The")]);
        // at the right of the first line, with it
        assert!(
            right_edge - number.rect.right <= 4,
            "{} {}",
            number.rect.right,
            right_edge
        );
        assert_eq!(number.rect.top, the.rect.top);
        // the verse's number at the left, the verse after it on its line
        let (twelve, of) = (&page.words[word("12")], &page.words[word("Of")]);
        assert!(twelve.rect.left - left_edge <= 4, "{} {}", twelve.rect.left, left_edge);
        assert_eq!(twelve.rect.top, of.rect.top);
        assert!(of.rect.left > twelve.rect.right);
        // every word numbered once, in the text's order
        let numbers: Vec<usize> = page.numbers.iter().flatten().copied().collect();
        assert_eq!(numbers.len(), book::words_of_blocks(&blocks));
        assert!(numbers.windows(2).all(|w| w[0] < w[1]), "{numbers:?}");
        assert!(numbers[word("(2.3)")] > numbers[word("line")] && numbers[word("(2.3)")] < numbers[word("holds")]);
        // a float with no text beside it (De Gruyter's note's number, then the note's paragraph) stays where it is, counted
        let blocks = styled(
            Some(".l { float: left }"),
            r#"<div><span class="l">3</span> <p>The pair is admissible.</p></div>"#,
        );
        let laid = book::lay_out(&blocks, usize::MAX);
        assert!(laid.pages[0].words.iter().any(|w| w.text == "3"));
        assert_eq!(
            laid.pages[0].numbers.iter().flatten().count(),
            book::words_of_blocks(&blocks)
        );
    }

    /// A letter that floats and is larger than its paragraph's (an initial letter: Wikisource's `dropinitial` of 3 em) stands beside
    /// as many of its lines as it is tall, its top at the first line's top; the lines below it begin at the left again
    #[test]
    fn a_large_floated_letter_stands_beside_several_lines() {
        let text = "pril is the cruellest month, breeding lilacs out of the dead land, mixing memory and desire, stirring dull roots with spring rain. ".repeat(3);
        let blocks = styled(
            Some(".d { float: left; font-size: 3em; line-height: 1em }"),
            &format!(r#"<p><span class="d">A</span>{text}</p>"#),
        );
        let laid = book::lay_out(&blocks, usize::MAX);
        let page = &laid.pages[0];
        let a = page.words.iter().find(|w| w.text == "A").expect("the letter").rect;
        let mut tops: Vec<i32> = page
            .words
            .iter()
            .filter(|w| w.text != "A")
            .map(|w| w.rect.top)
            .collect();
        tops.dedup();
        let starts: Vec<i32> = tops
            .iter()
            .map(|t| {
                page.words
                    .iter()
                    .filter(|w| w.rect.top == *t && w.text != "A")
                    .map(|w| w.rect.left)
                    .min()
                    .unwrap_or(0)
            })
            .collect();
        // the first three lines begin right of the letter, the fourth at the left again
        assert!(starts[..3].iter().all(|s| *s >= a.right), "{starts:?} {a:?}");
        assert!(starts[3] < a.right, "{starts:?} {a:?}");
        // its top at about the first line's
        assert!((a.top - tops[0]).abs() < 6 * 4, "{a:?} {tops:?}");
        let numbers: Vec<usize> = page.numbers.iter().flatten().copied().collect();
        assert_eq!(numbers.len(), book::words_of_blocks(&blocks));
    }

    /// A paragraph's first letter by `::first-letter` with `initial-letter: 3` (CSS Inline 3 §7): with the quotation mark before it, at
    /// the left, beside three lines; the fourth at the left again
    #[test]
    fn a_first_letter_with_initial_letter_stands_beside_its_lines() {
        let text = "nce upon a time there was a reader of books who read them on a tablet and on a television, and wanted their letters as their printers set them. ".repeat(3);
        let blocks = styled(
            Some("p::first-letter { initial-letter: 3 }"),
            &format!("<p>\u{201c}O{text}</p>"),
        );
        let laid = book::lay_out(&blocks, usize::MAX);
        let page = &laid.pages[0];
        let letter = page
            .words
            .iter()
            .find(|w| w.text == "\u{201c}O")
            .expect("the letter with its mark")
            .rect;
        let mut tops: Vec<i32> = page
            .words
            .iter()
            .filter(|w| !w.text.ends_with('O'))
            .map(|w| w.rect.top)
            .collect();
        tops.dedup();
        let starts: Vec<i32> = tops
            .iter()
            .map(|t| {
                page.words
                    .iter()
                    .filter(|w| w.rect.top == *t && !w.text.ends_with('O'))
                    .map(|w| w.rect.left)
                    .min()
                    .unwrap_or(0)
            })
            .collect();
        assert!(starts[..3].iter().all(|s| *s >= letter.right), "{starts:?} {letter:?}");
        assert!(starts[3] < letter.right, "{starts:?} {letter:?}");
        assert_eq!(page.numbers.iter().flatten().count(), book::words_of_blocks(&blocks));
    }

    /// An initial letter of a verse, each of whose lines is a paragraph (Wikisource's The Waste Land: its `dropinitial`), goes on
    /// shortening the lines below it in the paragraphs after its own, as a block that floats does (CSS 2.1 §9.5)
    #[test]
    fn an_initial_letter_of_a_verse_stands_beside_its_next_lines() {
        let css = ".dropinitial { float: left } .dropinitial-initial { font-size: 3em; line-height: 1em }";
        let body = r#"<div><span class="ws-poem-line"><span class="dropinitial"><span class="dropinitial-initial">A</span></span>pril is the cruellest month, breeding<br/></span><span class="ws-poem-line">Lilacs out of the dead land, mixing<br/></span><span class="ws-poem-line">Memory and desire, stirring<br/></span><span class="ws-poem-line">Dull roots with spring rain.<br/></span></div>"#;
        let blocks = styled(Some(css), body);
        let laid = book::lay_out(&blocks, usize::MAX);
        let at = |text: &str| {
            laid.pages[0]
                .words
                .iter()
                .find(|w| w.text == text)
                .expect("the word")
                .rect
        };
        let a = at("A");
        assert!(at("pril").left >= a.right && at("Lilacs").left >= a.right && at("Memory").left >= a.right);
        assert!(at("Dull").left < a.right, "{:?} {a:?}", at("Dull"));
    }

    /// A block that floats (CSS 2.1 §9.5: a picture at the left) has the lines beside it shortened, those below it whole; a block
    /// that clears it begins below it; its words numbered where it stands in the text
    #[test]
    fn the_lines_beside_a_floated_block_are_shortened_to_its_bottom() {
        let long = "word ".repeat(120);
        let blocks = styled(
            Some(".f { float: left; width: 30%; margin-right: 1em } .c { clear: both }"),
            &format!(
                r#"<div class="f"><p>Side note text here.</p><p>More of it.</p><p>And more.</p></div><p>First {long}</p><p class="c">Cleared paragraph.</p>"#
            ),
        );
        let laid = book::lay_out(&blocks, usize::MAX);
        let page = &laid.pages[0];
        let at = |text: &str| page.words.iter().find(|w| w.text == text).expect("the word").rect;
        let (note, first, cleared) = (at("Side"), at("First"), at("Cleared"));
        let float_bottom = page
            .words
            .iter()
            .filter(|w| w.text == "And" || w.text == "more.")
            .map(|w| w.rect.bottom)
            .max()
            .unwrap_or(0);
        // the paragraph's first line beside the float, to its right, on its first line's height
        assert!(first.left > note.right, "{first:?} {note:?}");
        assert!((first.top - note.top).abs() < 40, "{first:?} {note:?}");
        // a line below the float begins at the left edge again
        let left_edge = note.left;
        assert!(
            page.words
                .iter()
                .any(|w| w.text == "word" && w.rect.top > float_bottom && (w.rect.left - left_edge).abs() < 8),
            "no line below the float at the left"
        );
        // the cleared paragraph below the float
        assert!(cleared.top >= float_bottom, "{cleared:?} {float_bottom}");
        // every word numbered once, in the text's order
        let numbers: Vec<usize> = laid
            .pages
            .iter()
            .flat_map(|p| p.numbers.iter().flatten().copied())
            .collect();
        assert_eq!(numbers.len(), book::words_of_blocks(&blocks));
        assert!(numbers.windows(2).all(|w| w[0] < w[1]));
    }

    /// A small picture in a line its book gives no `vertical-align` (t14's formulas) is aligned by the reader, its middle at the
    /// middle of the small letters, unless the reader asks for the book's look; one the book aligns, and a tall one, as the book says
    #[test]
    fn a_small_picture_with_no_alignment_is_aligned_by_the_reader() {
        let blocks = styled(
            Some("img { width: 20px; height: 20px } img.big { height: 200px } img.b { vertical-align: baseline }"),
            r#"<p>a <img src="a.png"/> b <img class="big" src="b.png"/> c <img class="b" src="c.png"/> d</p>"#,
        );
        let pictures: Vec<std::sync::Arc<book::InlinePicture>> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph { spans, .. } => Some(spans),
                _ => None,
            })
            .flatten()
            .filter_map(|s| s.picture.clone())
            .collect();
        assert_eq!(pictures.len(), 3, "{blocks:?}");
        assert!(pictures[0].unaligned && pictures[1].unaligned && !pictures[2].unaligned);
        // 15 points in text of 11.5: its middle half an x-height (a quarter em) above the baseline
        let small = pictures[0].rise_now(true);
        assert!((small - (0.25 - pictures[0].height / 2.0)).abs() < 1e-4, "{small}");
        assert_eq!(pictures[1].rise_now(true), 0.0);
        assert_eq!(pictures[2].rise_now(true), 0.0);
        // the reader's "as in the book"
        assert_eq!(pictures[0].rise_now(false), 0.0);
    }

    /// A picture in a line stands as its book's `vertical-align` says (CSS 2.1 §10.8.1): Springer's and A Tangled Tale's `middle`
    /// (its middle at the baseline raised by half the x-height), Spiegelhalter's lengths (`-3px`: lowered), its bottom on the
    /// baseline when the book gives none
    #[test]
    fn a_picture_in_a_line_stands_as_its_vertical_align_says() {
        let blocks = styled(
            Some("img { width: 20px; height: 20px } img.m { vertical-align: middle } img.d { vertical-align: -3px }"),
            r#"<p>a <img class="m" src="a.png"/> b <img class="d" src="b.png"/> c <img src="c.png"/> d</p>"#,
        );
        let rises: Vec<f32> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph { spans, .. } => Some(spans),
                _ => None,
            })
            .flatten()
            .filter_map(|s| s.picture.as_ref().map(|p| p.rise))
            .collect();
        assert_eq!(rises.len(), 3, "{blocks:?}");
        // 15 points high in text of 11.5: middle, its bottom 7.5 - 2.875 points below the baseline
        assert!((rises[0] - (SIZE * 0.25 - 15.0 / 2.0) / SIZE).abs() < 1e-4, "{rises:?}");
        assert!((rises[1] + 3.0 * 0.75 / SIZE).abs() < 1e-4, "{rises:?}");
        assert_eq!(rises[2], 0.0);
    }

    /// A picture in a sentence (text beside it in its paragraph, t14's formulas as pictures wrapped in a `span`) is a piece of the
    /// paragraph's line; one alone in its paragraph (a no-break space beside it) a block, as before
    #[test]
    fn a_picture_in_a_sentence_is_a_piece_of_its_line_and_one_alone_a_block() {
        let blocks = styled(
            Some("img.f { width: 41px; height: 14px }"),
            r#"<p>If <span><img class="f" src="a.png"/></span>, then.</p><p><span><img class="f" src="b.png"/></span>&#160;</p>"#,
        );
        let pictures_in_lines: Vec<&Span> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph { spans, .. } => Some(spans),
                _ => None,
            })
            .flatten()
            .filter(|s| s.picture.is_some())
            .collect();
        assert_eq!(pictures_in_lines.len(), 1, "{blocks:?}");
        assert_eq!(pictures_in_lines[0].text, "\u{fffc}");
        assert_eq!(
            blocks.iter().filter(|b| matches!(b, Block::Picture(..))).count(),
            1,
            "{blocks:?}"
        );
    }

    /// A picture in a table's cell is among the cell's blocks, at the size its book gives it, and laid out in the cell (t14's
    /// formulas as pictures, which the reader left out when a cell held only text)
    #[test]
    fn a_picture_in_a_cell_is_kept_and_laid_out_there() {
        let blocks = styled(
            Some("img.f { width: 41px; height: 14px }"),
            r#"<table><tr><td><p>x</p></td><td><p><img class="f" src="a.png"/></p></td></tr></table>"#,
        );
        let Some(Block::Table(table)) = blocks.iter().find(|b| matches!(b, Block::Table(_))) else {
            panic!("{blocks:?}")
        };
        let cell = &table.rows[0].cells[1];
        let fits: Vec<Fit> = cell
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Picture(_, fit) => Some(*fit),
                _ => None,
            })
            .collect();
        assert_eq!(fits.len(), 1, "{:?}", cell.blocks);
        assert_eq!(fits[0].width, Some((41.0 * 0.75, 0.0)));
    }

    /// A picture is given the size its book's style sheets give it, and where they give none HTML's `width` and `height`; a share
    /// of the width is kept as one (t14's formulas in the cells of a table: `img.frame-13 { height: 14px; width: 41px }`)
    #[test]
    fn a_picture_is_given_the_size_its_book_gives_it() {
        let blocks = styled(
            Some("img.f { width: 41px; height: 14px } img.w { max-width: 50% } img.r { width: 2em }"),
            r#"<p><img class="f" src="a.png" width="99" height="99"/></p><p><img src="b.png" width="120"/></p>
<p><img class="w" src="c.png"/></p><p><img class="r" src="d.png" height="30%"/></p>"#,
        );
        let fits: Vec<Fit> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Picture(_, fit) => Some(*fit),
                _ => None,
            })
            .collect();
        assert_eq!(fits.len(), 4, "{blocks:?}");
        // the sheets above the attributes; a pixel a CSS pixel
        assert_eq!(
            (fits[0].width, fits[0].height),
            (Some((41.0 * 0.75, 0.0)), Some(14.0 * 0.75))
        );
        assert_eq!((fits[1].width, fits[1].height), (Some((90.0, 0.0)), None));
        assert_eq!(fits[2].max_width, Some((0.0, 0.5)));
        // an em of the text it stands in; a height as a share is `auto`
        assert_eq!(fits[3].width, Some((2.0 * SIZE, 0.0)));
        assert_eq!(fits[3].height, None);
    }

    /// A book's pictures and its cover may be drawings (Standard Ebooks' EPUB 3 books): each is read for its size and drawn as a
    /// picture, and the cover of the library is drawn too.
    #[test]
    fn a_books_drawings_are_its_pictures_and_its_cover() {
        let opf = r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Drawn</dc:title><dc:identifier id="uid">d</dc:identifier></metadata>
<manifest><item id="a" href="one.xhtml" media-type="application/xhtml+xml"/>
<item id="c" href="cover.svg" media-type="image/svg+xml" properties="cover-image"/>
<item id="f" href="figure.svg" media-type="image/svg+xml"/></manifest>
<spine><itemref idref="a"/></spine></package>"#;
        let one = r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>x</title></head><body><p>Before.</p>
<img src="figure.svg" alt="A red band."/><p>After.</p></body></html>"#;
        let drawing = |fill: &str| {
            format!(
                r#"<?xml version="1.0" encoding="utf-8"?>
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 200"><rect width="300" height="200" fill="{fill}"/></svg>"#
            )
        };
        let (blue, red) = (drawing("#0000c8"), drawing("#c80000"));
        let files: Vec<(&str, &[u8], bool)> = vec![
            ("mimetype", b"application/epub+zip", false),
            ("META-INF/container.xml", CONTAINER.as_bytes(), true),
            ("OEBPS/content.opf", opf.as_bytes(), true),
            ("OEBPS/one.xhtml", one.as_bytes(), true),
            ("OEBPS/cover.svg", blue.as_bytes(), true),
            ("OEBPS/figure.svg", red.as_bytes(), true),
        ];
        let path = folder("drawings").join("drawings.epub");
        std::fs::write(&path, crate::archive::tests::zip(&files)).expect("written");
        let read = blocks(&path).expect("reads");
        assert!(read.iter().any(|b| matches!(b, Block::Cover(_))));
        let Some(Block::Picture(Some(picture), _)) = read.iter().find(|b| matches!(b, Block::Picture(..))) else {
            panic!("no picture");
        };
        assert_eq!(picture.dimensions(), (300, 200));
        let pixels = picture.pixels().expect("drawn");
        assert_eq!(pixels.get_pixel(150, 100).0, [200, 0, 0, 255]);
        let library = cover(&path).expect("the cover");
        assert_eq!(library.dimensions(), (300, 200));
        assert_eq!(library.get_pixel(150, 100).0, [0, 0, 200, 255]);
    }

    /// EPUB 3's spine may hold an SVG content document (a page that is the drawing) and a foreign resource that names a fallback, which
    /// is read in its place (the W3C's `cnt-svg-support`, `pub-foreign_xml-spine`); a foreign resource with no fallback that leads
    /// anywhere, or one that loops, is no content (`pub-foreign_bad-fallback`), and a book of nothing else is an error, not a crash.
    #[test]
    fn the_spine_may_hold_svg_pages_and_foreign_resources_with_fallbacks() {
        let opf = |manifest: &str, spine: &str| {
            format!(
                r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Spine</dc:title><dc:identifier id="uid">s</dc:identifier></metadata>
<manifest>{manifest}</manifest><spine>{spine}</spine></package>"#
            )
        };
        let page = r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>x</title></head><body><p>The fallback's words.</p></body></html>"#;
        let drawing = r##"<?xml version="1.0" encoding="utf-8"?>
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 200"><style>.band { fill: #00c800 }</style><rect class="band" width="300" height="200"/></svg>"##;
        let make = |name: &str, opf: String| {
            let files: Vec<(&str, &[u8], bool)> = vec![
                ("mimetype", b"application/epub+zip", false),
                ("META-INF/container.xml", CONTAINER.as_bytes(), true),
                ("OEBPS/content.opf", opf.as_bytes(), true),
                ("OEBPS/page.xhtml", page.as_bytes(), true),
                ("OEBPS/draw.svg", drawing.as_bytes(), true),
                ("OEBPS/moby.xml", b"<moby/>", true),
            ];
            let path = folder("spine-svg").join(name);
            std::fs::write(&path, crate::archive::tests::zip(&files)).expect("written");
            path
        };
        let text_of = |blocks: &[Block]| {
            blocks
                .iter()
                .filter_map(|b| match b {
                    Block::Paragraph { spans, .. } => Some(spans.iter().map(|s| s.text.as_str()).collect::<String>()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("|")
        };

        // an SVG page, then a foreign resource whose fallback is a page: a picture, then the fallback's words
        let both = make(
            "both.epub",
            opf(
                r#"<item id="d" href="draw.svg" media-type="image/svg+xml"/><item id="x" href="moby.xml" media-type="application/xml" fallback="p"/>
<item id="p" href="page.xhtml" media-type="application/xhtml+xml"/>"#,
                r#"<itemref idref="d"/><itemref idref="x"/>"#,
            ),
        );
        let read = blocks(&both).expect("reads");
        let Some(Block::Picture(Some(picture), _)) = read.iter().find(|b| matches!(b, Block::Picture(..))) else {
            panic!("no picture: {read:?}");
        };
        assert_eq!(picture.dimensions(), (300, 200));
        // the drawing's own style applies to it
        assert_eq!(picture.pixels().expect("drawn").get_pixel(150, 100).0, [0, 200, 0, 255]);
        assert_eq!(text_of(&read), "The fallback's words.");
        assert!(read.iter().any(|b| matches!(b, Block::NewPage)));

        // a chain of two fallbacks is followed
        let chain = make(
            "chain.epub",
            opf(
                r#"<item id="x" href="moby.xml" media-type="application/xml" fallback="y"/>
<item id="y" href="moby.xml" media-type="application/json" fallback="p"/><item id="p" href="page.xhtml" media-type="application/xhtml+xml"/>"#,
                r#"<itemref idref="x"/>"#,
            ),
        );
        assert_eq!(text_of(&blocks(&chain).expect("reads")), "The fallback's words.");

        // a fallback that names nothing, one that loops and one with no fallback are no content: no text, said so
        for (name, manifest) in [
            (
                "missing.epub",
                r#"<item id="x" href="moby.xml" media-type="application/xml" fallback="nothing"/>"#,
            ),
            (
                "loop.epub",
                r#"<item id="x" href="moby.xml" media-type="application/xml" fallback="y"/><item id="y" href="moby.xml" media-type="application/json" fallback="x"/>"#,
            ),
            (
                "none.epub",
                r#"<item id="x" href="moby.xml" media-type="application/xml"/>"#,
            ),
        ] {
            let path = make(name, opf(manifest, r#"<itemref idref="x"/>"#));
            assert!(blocks(&path).is_err(), "{name}");
        }
    }

    /// An inline drawing is drawn whole as a picture, with the page's style sheet and the book's picture it names stored in it; an
    /// inline `svg` that only frames a picture (a cover's page) is that picture.
    #[test]
    fn an_inline_drawing_is_drawn_with_the_pages_style_and_its_picture() {
        let opf = r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Inline</dc:title><dc:identifier id="uid">i</dc:identifier></metadata>
<manifest><item id="a" href="text/one.xhtml" media-type="application/xhtml+xml"/>
<item id="p" href="images/red.png" media-type="image/png"/></manifest>
<spine><itemref idref="a"/></spine></package>"#;
        let one = r##"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:xlink="http://www.w3.org/1999/xlink"><head><title>x</title>
<style>.band { fill: #00c800 }</style></head><body><p>A drawing:</p>
<svg viewBox="0 0 200 100"><rect class="band" width="200" height="100"/>
<image xlink:href="../images/red.png" x="0" y="0" width="40" height="40"/></svg>
<p>A frame:</p><svg viewBox="0 0 60 90"><image xlink:href="../images/red.png" width="60" height="90"/></svg></body></html>"##;
        let red = png(60, 90);
        let files: Vec<(&str, &[u8], bool)> = vec![
            ("mimetype", b"application/epub+zip", false),
            ("META-INF/container.xml", CONTAINER.as_bytes(), true),
            ("OEBPS/content.opf", opf.as_bytes(), true),
            ("OEBPS/text/one.xhtml", one.as_bytes(), true),
            ("OEBPS/images/red.png", &red, false),
        ];
        let path = folder("inline-svg").join("inline.epub");
        std::fs::write(&path, crate::archive::tests::zip(&files)).expect("written");
        let read = blocks(&path).expect("reads");
        let pictures: Vec<&crate::page::Picture> = read
            .iter()
            .filter_map(|b| match b {
                Block::Picture(Some(p), _) => Some(p),
                _ => None,
            })
            .collect();
        assert_eq!(pictures.len(), 2);
        assert_eq!(pictures[0].dimensions(), (200, 100));
        let drawn = pictures[0].pixels().expect("drawn");
        // the page's style fills the band; the book's picture is drawn in its corner
        assert_eq!(drawn.get_pixel(150, 70).0, [0, 200, 0, 255]);
        assert_eq!(drawn.get_pixel(10, 10).0, [200, 40, 30, 255]);
        // the frame is the picture itself
        assert_eq!(pictures[1].dimensions(), (60, 90));
    }

    /// What the book's `::before` and `::after` give is read with the text: a stage direction's brackets (Standard Ebooks), and a
    /// list's mark at the start of an item that begins with a block (Pro Git), not on a line of its own.
    #[test]
    fn the_text_of_before_and_after_is_read_with_the_element() {
        let opf = r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Generated</dc:title><dc:identifier id="uid">g</dc:identifier></metadata>
<manifest><item id="a" href="one.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/></spine></package>"#;
        let one = r##"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>x</title><style>
i.stage::before { content: "(" } i.stage::after { content: ")" }
.problem::before { content: "Problem: "; font-weight: bold }
ul { list-style: none } ul > li::before { content: "\25AA"; float: left } span.item { display: block }
</style></head><body><p>He goes. <i class="stage">Exit.</i></p>
<ul><li><span class="item">Speed</span></li></ul><div class="problem">Find x.</div><div class="problem"><p>Find y.</p></div></body></html>"##;
        let files: Vec<(&str, &[u8], bool)> = vec![
            ("mimetype", b"application/epub+zip", false),
            ("META-INF/container.xml", CONTAINER.as_bytes(), true),
            ("OEBPS/content.opf", opf.as_bytes(), true),
            ("OEBPS/one.xhtml", one.as_bytes(), true),
        ];
        let path = folder("generated").join("generated.epub");
        std::fs::write(&path, crate::archive::tests::zip(&files)).expect("written");
        let read = blocks(&path).expect("reads");
        let spans: Vec<&Vec<Span>> = read
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph { spans, .. } => Some(spans),
                _ => None,
            })
            .collect();
        let paragraphs: Vec<String> = spans
            .iter()
            .map(|s| s.iter().map(|s| s.text.as_str()).collect())
            .collect();
        assert_eq!(
            paragraphs,
            [
                "He goes. (Exit.)",
                "\u{25AA} Speed",
                "Problem: Find x.",
                "Problem: ",
                "Find y."
            ]
        );
        // the label in the bold its rule gives, the text after it not; before a block it does not float beside, a line of its own,
        // as a browser shows it (a mark it floats, as the list's above, at the start of the block's first paragraph)
        let looks: Vec<bool> = spans[2].iter().map(|s| s.bold).collect();
        assert_eq!(looks, [true, false]);
        assert!(spans[3].iter().all(|s| s.bold) && spans[4].iter().all(|s| !s.bold));
    }

    /// A book whose one part is a table: its text is the table's (LitRes' test books `empty_td_th`, `crazy_table_space`); a table of
    /// white space only is no text (`td_br`).
    #[test]
    fn a_book_that_is_one_table_is_read_and_one_of_blank_cells_is_not() {
        let opf = r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Table</dc:title><dc:identifier id="uid">t</dc:identifier></metadata>
<manifest><item id="p" href="part.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="p"/></spine></package>"#;
        let open = |name: &str, body: &str| {
            let part = format!(
                r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>x</title></head><body>{body}</body></html>"#
            );
            let files: Vec<(&str, &[u8], bool)> = vec![
                ("mimetype", b"application/epub+zip", false),
                ("META-INF/container.xml", CONTAINER.as_bytes(), true),
                ("OEBPS/content.opf", opf.as_bytes(), true),
                ("OEBPS/part.xhtml", part.as_bytes(), true),
            ];
            let path = folder("one-table").join(format!("{name}.epub"));
            std::fs::write(&path, crate::archive::tests::zip(&files)).expect("written");
            blocks(&path)
        };
        let read = open(
            "cells",
            "<table><tr><th>123</th><th> <span></span> </th></tr><tr><td> </td><td>456</td></tr></table>",
        )
        .expect("reads");
        let Some(Block::Table(table)) = read.iter().find(|b| matches!(b, Block::Table(_))) else {
            panic!("no table");
        };
        let text: Vec<String> = table.rows.iter().flat_map(|r| &r.cells).map(|c| c.text()).collect();
        assert!(
            text.contains(&"123".to_string()) && text.contains(&"456".to_string()),
            "{text:?}"
        );
        assert!(
            open(
                "blank",
                "<table><tr><td><p>&#160;</p></td><td><p>&#160;</p></td></tr></table>"
            )
            .is_err()
        );
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("peekel-epub-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a temp folder");
        dir
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let image = RgbaImage::from_pixel(width, height, image::Rgba([200, 40, 30, 255]));
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
            .expect("a PNG");
        bytes
    }

    const CONTAINER: &str = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
<rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;

    const CSS: &str = r#"@font-face { font-family: "PT Mono"; src: url(../fonts/mono.ttf) }
/* p.commented { font-family: monospace } */
p { text-indent: 1em } p.listing { font-family: "PT Mono", monospace; margin-left: 2em }
@media screen { .code-line { font: 10pt Courier New } }
span.cmd, h2.title { font-family: Consolas } pre .inner { font-family: monospace } p.a.b { font-family: monospace }
p.serif { font-family: Georgia, serif }"#;

    fn chapter(title: &str, body: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd">
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>x</title><link rel="stylesheet" type="text/css" href="../styles/book.css"/>
<style>p {{ color: red }}</style></head>
<body><h2 id="top">{title}</h2>{body}</body></html>"#
        )
    }

    /// An EPUB 3 book: a cover, two chapters (the second with a place the contents lead to), its contents in `nav.xhtml`; `extra` more
    /// entries (an `encryption.xml`).
    fn book(extra: &[(&str, &[u8])], nav: bool) -> Vec<u8> {
        let text = "It was a quiet morning and the words went on. ".repeat(80);
        let one = chapter(
            "Chapter&nbsp;One",
            &format!(
                "<p>{text}</p><p>A <em>word</em>, a <b>strong</b> one &mdash; and &laquo;quotes&raquo;.</p>\
                 <ul><li>first</li><li>second</li></ul><blockquote><p>Quoted.</p></blockquote>\
                 <p><img src=\"../images/pic%201.png\" alt=\"\"/></p><pre>code  line</pre>\
                 <p class=\"listing\">def f(x):</p><p class=\"listing\">&#160;&#160;&#160;&#160;return   x * 2</p>\
                 <p class=\"listing\">&#160;</p><p class=\"listing\">print(f(2))</p><p>Run <span class=\"cmd\">ls</span> now.</p>"
            ),
        );
        let two = chapter(
            "Chapter Two",
            &format!("<p>{text}</p><p id=\"deep\">The needle is here.</p>"),
        );
        let cover_page = r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><body>
<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"><image xlink:href="../images/cover.png"/></svg></body></html>"#;
        let nav_xhtml = r##"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body>
<nav epub:type="toc"><ol><li><a href="text/one.xhtml">Chapter One</a></li>
<li><a href="text/two.xhtml">Chapter Two</a><ol><li><a href="text/two.xhtml#deep">The needle</a></li></ol></li></ol></nav></body></html>"##;
        let ncx = r#"<?xml version="1.0"?><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/"><navMap>
<navPoint id="a"><navLabel><text>First (NCX)</text></navLabel><content src="text/one.xhtml"/></navPoint>
<navPoint id="b"><navLabel><text>Second (NCX)</text></navLabel><content src="text/two.xhtml"/>
<navPoint id="c"><navLabel><text>Deep (NCX)</text></navLabel><content src="text/two.xhtml#deep"/></navPoint></navPoint></navMap></ncx>"#;
        let opf = format!(
            r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>A Test Book</dc:title><dc:creator>Anna Writer</dc:creator>
<dc:language>en</dc:language><dc:publisher>Nobody</dc:publisher><dc:identifier>urn:isbn:9780000000002</dc:identifier>
<meta name="cover" content="cover"/></metadata>
<manifest><item id="cover" href="images/cover.png" media-type="image/png"/>
<item id="pic" href="images/pic%201.png" media-type="image/png"/>
<item id="cp" href="text/cover.xhtml" media-type="application/xhtml+xml"/>
<item id="one" href="text/one.xhtml" media-type="application/xhtml+xml"/>
<item id="two" href="text/two.xhtml" media-type="application/xhtml+xml"/>
<item id="css" href="styles/book.css" media-type="text/css"/>
{}<item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/></manifest>
<spine toc="ncx"><itemref idref="cp"/><itemref idref="one"/><itemref idref="two"/></spine></package>"#,
            if nav {
                r#"<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>"#
            } else {
                ""
            }
        );
        let (cover, picture) = (png(60, 90), png(40, 20));
        let mut files: Vec<(&str, &[u8], bool)> = vec![
            ("mimetype", b"application/epub+zip", false),
            ("META-INF/container.xml", CONTAINER.as_bytes(), true),
            ("OEBPS/content.opf", opf.as_bytes(), true),
            ("OEBPS/nav.xhtml", nav_xhtml.as_bytes(), true),
            ("OEBPS/toc.ncx", ncx.as_bytes(), true),
            ("OEBPS/text/cover.xhtml", cover_page.as_bytes(), true),
            ("OEBPS/text/one.xhtml", one.as_bytes(), true),
            ("OEBPS/text/two.xhtml", two.as_bytes(), true),
            ("OEBPS/images/cover.png", &cover, false),
            ("OEBPS/images/pic 1.png", &picture, false),
            ("OEBPS/styles/book.css", CSS.as_bytes(), true),
        ];
        files.extend(extra.iter().map(|(n, b)| (*n, *b, true)));
        crate::archive::tests::zip(&files)
    }

    /// A block written right to left: its direction kept for the layout, its start (no alignment, `start`) the right, its end the left;
    /// one left to right as before.
    #[test]
    fn a_block_written_right_to_left_has_its_start_on_the_right() {
        let blocks = styled(
            Some(".e { text-align: end } .l { text-align: left }"),
            r#"<p>One</p><div dir="rtl"><p>שתיים</p><p class="e">שלוש</p><p class="l">ארבע</p></div><p class="e">Five</p>"#,
        );
        let styles: Vec<(bool, Align, bool)> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph { style, .. } => Some((style.rtl, style.align, style.loose)),
                _ => None,
            })
            .collect();
        assert_eq!(
            styles,
            [
                (false, Align::Left, true),
                (true, Align::Right, true),
                (true, Align::Left, false),
                (true, Align::Left, false),
                (false, Align::Right, false)
            ]
        );
    }

    /// `text-align-last` and `-epub-text-align-last`: the last line's alignment, `start` and `end` by the block's direction, `auto`
    /// none (the block's own).
    #[test]
    fn the_last_lines_alignment_is_read_by_the_blocks_direction() {
        let blocks = styled(
            Some(".e { -epub-text-align-last: end } .c { text-align-last: center } .a { text-align-last: auto }"),
            r#"<p class="e">One</p><p class="e" dir="rtl">שתיים</p><p class="c">Three</p><p class="a">Four</p>"#,
        );
        let last: Vec<Option<Align>> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph { style, .. } => Some(style.align_last),
                _ => None,
            })
            .collect();
        assert_eq!(last, [Some(Align::Right), Some(Align::Left), Some(Align::Center), None]);
    }

    /// A book's pages turn from right to left when its spine says so, any case; not when it says `ltr`, or nothing.
    #[test]
    fn a_books_pages_turn_right_to_left_when_its_spine_says_so() {
        let dir = folder("progression");
        for (n, (spine, rtl)) in [
            (r#" page-progression-direction="rtl""#, true),
            (r#" page-progression-direction="RTL""#, true),
            (r#" page-progression-direction="ltr""#, false),
            ("", false),
        ]
        .into_iter()
        .enumerate()
        {
            let opf = format!(
                r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>T</dc:title></metadata>
<manifest><item id="p" href="part.xhtml" media-type="application/xhtml+xml"/></manifest><spine{spine}><itemref idref="p"/></spine></package>"#
            );
            let part =
                r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><body><p>א</p></body></html>"#;
            let files: Vec<(&str, &[u8], bool)> = vec![
                ("mimetype", b"application/epub+zip", false),
                ("META-INF/container.xml", CONTAINER.as_bytes(), true),
                ("OEBPS/content.opf", opf.as_bytes(), true),
                ("OEBPS/part.xhtml", part.as_bytes(), true),
            ];
            let path = dir.join(format!("p{n}.epub"));
            std::fs::write(&path, crate::archive::tests::zip(&files)).expect("written");
            assert_eq!(crate::reading::pages_right_to_left(&path), rtl, "{spine}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A cell keeps the blocks its reader made of it (a paragraph with its own alignment, a table inside it), beside the paragraphs it
    /// is laid out from today (the inner table as its text, a row a line).
    #[test]
    fn a_cell_keeps_its_blocks_a_table_in_it_too() {
        let blocks = styled(
            Some(".c { text-align: center }"),
            r#"<table><tr><td><p class="c">Middle</p><table><tr><td>p</td><td>q</td></tr></table></td><td>Two</td></tr></table>"#,
        );
        let Some(Block::Table(table)) = blocks.iter().find(|b| matches!(b, Block::Table(_))) else {
            panic!("a table");
        };
        let cell = &table.rows[0].cells[0];
        assert!(
            cell.blocks
                .iter()
                .any(|b| matches!(b, Block::Paragraph { style, .. } if style.align == Align::Center))
        );
        assert!(
            cell.blocks
                .iter()
                .any(|b| matches!(b, Block::Table(inner) if inner.rows[0].cells.len() == 2))
        );
        // laid out today from its paragraphs: the inner table a line of its text
        assert!(
            cell.paragraphs
                .iter()
                .any(|p| p.iter().map(|s| s.text.as_str()).collect::<String>().contains("p q"))
        );
        assert!(matches!(
            table.rows[0].cells[1].blocks.as_slice(),
            [Block::Paragraph { .. }]
        ));
    }

    /// A paragraph's language is its element's or its nearest ancestor's (`xml:lang`, `lang`), else the book's (`dc:language`).
    #[test]
    fn a_paragraphs_language_is_its_elements_its_ancestors_or_the_books() {
        let langs = |blocks: &[Block]| -> Vec<(String, Option<String>)> {
            blocks
                .iter()
                .filter_map(|b| match b {
                    Block::Paragraph { spans, style } => Some((
                        spans
                            .iter()
                            .map(|s| s.text.as_str())
                            .collect::<String>()
                            .trim()
                            .to_string(),
                        style.lang.as_deref().map(str::to_string),
                    )),
                    _ => None,
                })
                .collect()
        };
        let parts = styled(
            None,
            r#"<p>One</p><div xml:lang="ru"><p>Два</p></div><p lang="de-CH">Drei</p>"#,
        );
        assert_eq!(
            langs(&parts),
            [
                ("One".to_string(), None),
                ("Два".to_string(), Some("ru".to_string())),
                ("Drei".to_string(), Some("de-CH".to_string()))
            ]
        );
        let dir = folder("lang");
        let path = dir.join("lang.epub");
        std::fs::write(&path, book(&[], true)).expect("written");
        let whole = blocks(&path).expect("reads");
        let all = langs(&whole);
        assert!(
            !all.is_empty() && all.iter().all(|(_, l)| l.as_deref() == Some("en")),
            "{all:?}"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_book_is_laid_out_with_its_cover_and_its_own_contents() {
        let dir = folder("book");
        let path = dir.join("test.epub");
        std::fs::write(&path, book(&[], true)).expect("written");
        let (cover, count) = render_page(&path, 0).expect("the cover");
        assert!(count >= 4, "{count} pages");
        let [r, g, b, _] = cover.get_pixel(cover.width() / 2, cover.height() / 2).0;
        assert!(r > 150 && g < 90 && b < 90, "{r} {g} {b}");
        let contents = contents(&path).expect("reads").expect("has contents");
        let lines: Vec<(&str, usize)> = contents.iter().map(|c| (c.title.as_str(), c.depth)).collect();
        assert_eq!(lines, [("Chapter One", 0), ("Chapter Two", 0), ("The needle", 1)]);
        let texts = page_texts(&path).expect("reads").expect("has text");
        // the cover's own page is not a page of its own again
        let one = contents[0].page.expect("a page");
        assert_eq!(one, 1);
        assert!(texts[one].starts_with("Chapter One"), "{:?}", texts[one]);
        assert!(texts.iter().any(|t| t.contains("A word, a strong one — and «quotes».")));
        assert!(texts.iter().any(|t| t.contains("\u{2022} first")));
        let needle = contents[2].page.expect("a page");
        assert!(texts[needle].contains("The needle is here."), "{:?}", texts[needle]);
        let (mut page, _) = render_page(&path, needle).expect("the page");
        assert_eq!(mark_words(&path, needle, "needle", &mut page).expect("marks"), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_listing_marked_only_by_its_class_is_set_as_code() {
        let dir = folder("listing");
        let path = dir.join("code.epub");
        std::fs::write(&path, book(&[], true)).expect("written");
        let blocks = blocks(&path).expect("reads");
        let at = insets_at(&blocks);
        let code: Vec<(&str, Placed)> = blocks
            .iter()
            .enumerate()
            .filter_map(|(i, b)| match b {
                Block::Paragraph { spans, style } if spans.len() == 1 && spans[0].mono => {
                    Some((spans[0].text.as_str(), Placed::new(style, at[i])))
                }
                _ => None,
            })
            .collect();
        let f = "\u{2007}";
        let texts: Vec<&str> = code.iter().map(|(t, _)| *t).collect();
        // `pre` as before; the listing a paragraph a line, its no-break indent kept, its other spaces run together
        assert_eq!(
            texts,
            [
                format!("code{f} line").as_str(),
                "def f(x):",
                format!("{f}{f}{f}{f}return x * 2").as_str(),
                "print(f(2))",
            ]
        );
        assert!(code.iter().all(|(_, s)| s.align == Align::Left && !s.indent && s.code));
        // the listing's class sets it in from the left by 2em (Peekel TV, #235, item 8); the `pre` has no margin of its own
        let lefts: Vec<f32> = code.iter().map(|(_, s)| s.left).collect();
        assert_eq!(lefts, [0.0, 2.0 * SIZE, 2.0 * SIZE, 2.0 * SIZE]);
        // the line of no-break spaces alone is an empty line of the listing
        // the starts and ends of boxes (`Block::Open`, `Block::Close`) left out: the blocks as the layout lays them out one by one
        let blocks = unboxed(&blocks);
        let at = blocks
            .iter()
            .position(|b| matches!(b, Block::Paragraph { spans, .. } if spans[0].text.ends_with('2') && spans[0].mono))
            .expect("the line");
        assert!(matches!(blocks[at + 1], Block::Space(_)), "{:?}", blocks[at + 1]);
        // a command in the text is monospace inside its paragraph
        assert!(blocks.iter().any(|b| matches!(b, Block::Paragraph { spans, .. }
            if spans.iter().any(|s| s.mono && s.text == "ls") && spans.iter().any(|s| !s.mono && s.text.contains("now")))));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A book of one part whose body is `body`, with `css` as a sheet it links (or none when `css` is `None`).
    #[test]
    fn each_block_element_is_a_box_with_its_own_style_and_the_boxes_nest() {
        let blocks = styled(
            Some(
                "div.note { margin: 1em 0 2em 3em; padding: 0.5em 5%; border-top: 2px solid red; background: #eee; width: 20em }",
            ),
            "<div class=\"note\"><p>One</p><p>Two</p></div><p>Three</p>",
        );
        // every box opened is closed, after what it holds
        let (mut depth, mut deepest) = (0i32, 0i32);
        for block in &blocks {
            match block {
                Block::Open(_) => depth += 1,
                Block::Close => depth -= 1,
                _ => {}
            }
            assert!(depth >= 0, "{blocks:?}");
            deepest = deepest.max(depth);
        }
        assert_eq!(depth, 0);
        assert!(deepest >= 2, "the paragraphs' boxes inside the note's");
        let note = blocks
            .iter()
            .find_map(|b| match b {
                Block::Open(style) if style.background.is_some() => Some(style),
                _ => None,
            })
            .expect("the note's box");
        assert_eq!(note.margin, [SIZE, 0.0, 2.0 * SIZE, 3.0 * SIZE]);
        assert_eq!(note.padding[0], 0.5 * SIZE);
        assert!((note.padding_share[1] - 0.05).abs() < 1e-6 && (note.padding_share[3] - 0.05).abs() < 1e-6);
        assert_eq!(note.edges[0].map(|e| e.colour), Some([255, 0, 0]));
        assert_eq!(note.background, Some([238, 238, 238]));
        assert_eq!(note.width, Some((20.0 * SIZE, 0.0)));
        // the note's paragraphs are inside its box, "Three" after it is closed
        let at = |text: &str| {
            blocks
                .iter()
                .position(|b| matches!(b, Block::Paragraph { spans, .. } if spans[0].text == text))
                .expect("a paragraph")
        };
        let open = blocks
            .iter()
            .position(|b| matches!(b, Block::Open(style) if style.background.is_some()))
            .expect("the note's box");
        let mut depth = 0;
        let close = open
            + blocks[open..]
                .iter()
                .position(|b| {
                    match b {
                        Block::Open(_) => depth += 1,
                        Block::Close => depth -= 1,
                        _ => {}
                    }
                    depth == 0
                })
                .expect("its end");
        assert!(open < at("One") && at("Two") < close && close < at("Three"));
    }

    /// The insets each block is set in by, by its place in `blocks`: those of the boxes it is in, summed as the layout sums them
    /// (`book::nested`).
    fn insets_at(blocks: &[Block]) -> Vec<book::Insets> {
        let mut boxes: Vec<book::Insets> = Vec::new();
        blocks
            .iter()
            .map(|block| {
                let here = boxes.last().copied().unwrap_or_default();
                match block {
                    Block::Open(b) => boxes.push(book::nested(&here, b)),
                    Block::Close => {
                        boxes.pop();
                    }
                    _ => {}
                }
                here
            })
            .collect()
    }

    /// A paragraph's style with the insets the layout sets it in by (`insets_at`), for tests that read both.
    #[derive(Debug, Clone)]
    struct Placed {
        style: Style,
        left: f32,
        right: f32,
        left_share: f32,
        right_share: f32,
        least: [f32; 4],
    }

    impl Placed {
        fn new(style: &Style, insets: book::Insets) -> Self {
            Self {
                style: style.clone(),
                left: insets.left,
                right: insets.right,
                left_share: insets.left_share,
                right_share: insets.right_share,
                least: insets.least,
            }
        }

        fn insets(&self) -> book::Insets {
            book::Insets {
                left: self.left,
                right: self.right,
                left_share: self.left_share,
                right_share: self.right_share,
                least: self.least,
                fitted: false,
            }
        }
    }

    impl std::ops::Deref for Placed {
        type Target = Style;
        fn deref(&self) -> &Style {
            &self.style
        }
    }

    /// `blocks` without the starts and ends of boxes.
    fn unboxed(blocks: &[Block]) -> Vec<Block> {
        blocks
            .iter()
            .filter(|b| !matches!(b, Block::Open(_) | Block::Close))
            .cloned()
            .collect()
    }

    fn styled(css: Option<&str>, body: &str) -> Vec<Block> {
        let link = if css.is_some() {
            r#"<link rel="stylesheet" type="text/css" href="style.css"/>"#
        } else {
            ""
        };
        let part = format!(
            r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>x</title>{link}</head>
<body>{body}</body></html>"#
        );
        let opf = r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Styled</dc:title></metadata>
<manifest><item id="p" href="part.xhtml" media-type="application/xhtml+xml"/><item id="s" href="style.css" media-type="text/css"/>
<item id="o" href="other.css" media-type="text/css"/></manifest><spine><itemref idref="p"/></spine></package>"#;
        let mut files: Vec<(&str, &[u8], bool)> = vec![
            ("mimetype", b"application/epub+zip", false),
            ("META-INF/container.xml", CONTAINER.as_bytes(), true),
            ("OEBPS/content.opf", opf.as_bytes(), true),
            ("OEBPS/part.xhtml", part.as_bytes(), true),
            // a sheet of the manifest that the part does not link applies to nothing
            ("OEBPS/other.css", b"p { margin-left: 9em }", true),
        ];
        if let Some(css) = css {
            files.push(("OEBPS/style.css", css.as_bytes(), true));
        }
        let dir = folder(&format!("styled-{}-{}", body.len(), css.map_or(0, str::len)));
        let path = dir.join("styled.epub");
        std::fs::write(&path, crate::archive::tests::zip(&files)).expect("written");
        let blocks = blocks(&path).expect("reads");
        let _ = std::fs::remove_dir_all(dir);
        blocks
    }

    /// The paragraphs of `blocks` by their first word, with their style, and the spaces between them.
    fn laid(blocks: &[Block]) -> Vec<(String, Option<Placed>, f32)> {
        let at = insets_at(blocks);
        blocks
            .iter()
            .enumerate()
            .filter_map(|(i, b)| match b {
                Block::Paragraph { spans, style } => Some((
                    spans[0].text.split_whitespace().next().unwrap_or("").to_string(),
                    Some(Placed::new(style, at[i])),
                    0.0,
                )),
                Block::Space(points) => Some((String::new(), None, *points)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_style_sheets_of_a_part_give_its_margins_indents_alignment_and_what_is_hidden() {
        let blocks = styled(
            Some(
                "p { margin: 0; text-indent: 1.2em } h2 { margin: 2em 0 1em 3em; text-align: left }
                 .gap { margin-top: 2em } .after { margin-bottom: 3em } .hidden { display: none } .flush { text-indent: 0 }
                 div.box { margin-left: 2em } .right { text-align: right } span.block { display: block }",
            ),
            "<h2>Heading</h2><p class=\"after\">One</p><p class=\"gap\">Two</p><p class=\"hidden\">Hidden</p>\
             <p hidden=\"hidden\">Hidden too</p><div class=\"box\"><p class=\"flush\">Three</p></div><p class=\"right\">Four</p>\
             <p>Five <span class=\"hidden\">hidden</span><span class=\"block\">Six</span></p>",
        );
        let laid = laid(&blocks);
        let words: Vec<&str> = laid
            .iter()
            .filter(|(w, ..)| !w.is_empty())
            .map(|(w, ..)| w.as_str())
            .collect();
        // what is hidden is not read; a span made a block is a paragraph of its own
        assert_eq!(words, ["Heading", "One", "Two", "Three", "Four", "Five", "Six"]);
        let style = |word: &str| -> Placed {
            laid.iter()
                .find(|(w, ..)| w == word)
                .and_then(|(_, s, _)| s.clone())
                .expect("a paragraph")
        };
        // the heading keeps its margin at the left (it lost it before), and is set left as the book says
        let heading = style("Heading");
        assert_eq!((heading.left, heading.align), (3.0 * SIZE * 1.5, Align::Left));
        // the book's indent; none where it says 0; the margin of the block it is in; the book's alignment, left loose for the setting
        let one = style("One");
        assert_eq!((one.indent, one.indent_by), (true, Some(1.2 * SIZE)));
        assert!(one.loose && one.align == Align::Left);
        let three = style("Three");
        assert_eq!((three.indent, three.left), (false, 2.0 * SIZE));
        assert!(style("Four").align == Align::Right && !style("Four").loose);
        // the margins between blocks collapse to the larger: 3em after One, not 3em and 2em (the heading's margin above it, at the
        // top of the page, is left out by the layout)
        // (the layout gives them, from the boxes: the space between two lines of text less that between two with no margins, "Five"
        // and "Six")
        let page = &book::lay_out(&blocks, usize::MAX).pages[0];
        let top = |word: &str| {
            page.words
                .iter()
                .find(|w| w.text == word)
                .map_or(f32::NAN, |w| w.rect.top as f32 / book::UNITS)
        };
        let line = top("Six") - top("Five");
        assert!((top("Two") - top("One") - line - 3.0 * SIZE).abs() < 0.01);
        assert!((top("Four") - top("Three") - line).abs() < 0.01);
    }

    #[test]
    fn shares_of_the_width_nest_and_rules_of_epub_type_set_verse() {
        let blocks = styled(
            Some(
                r#"@namespace epub "http://www.idpf.org/2007/ops";
                   body { margin: 0 10% } p { margin: 0; text-indent: 0 }
                   blockquote { margin: 0 10% }
                   blockquote p { margin-left: 10%; text-indent: 5% }
                   [epub|type~="z3998:poem"] p > span { display: block; padding-left: 1em; text-indent: -1em }
                   [epub|type~="z3998:poem"] p > span.i1 { padding-left: 2em }
                   [type~="z3998:poem"] p > span { margin-left: 9em }"#,
            ),
            r#"<blockquote><p>Quoted</p></blockquote>
<section xmlns:epub="http://www.idpf.org/2007/ops" epub:type="z3998:poem"><p><span>Line</span><br/><span class="i1">Indented</span></p></section>"#,
        );
        let laid = laid(&blocks);
        let style = |word: &str| -> Placed {
            laid.iter()
                .find(|(w, ..)| w == word)
                .and_then(|(_, s, _)| s.clone())
                .expect("a paragraph")
        };
        // the body's margins are the page's, in shares too; 10 % of the blockquote's content, which is 80 % of the text's: 18 % of
        // the text's width in all; the indent a share of the paragraph's own lines
        let quoted = style("Quoted");
        assert!(
            (quoted.left_share - 0.18).abs() < 1e-6 && (quoted.right_share - 0.1).abs() < 1e-6,
            "{quoted:?}"
        );
        assert_eq!(
            (quoted.left, quoted.indent, quoted.indent_by, quoted.indent_share),
            (0.0, true, Some(0.0), 0.05)
        );
        // Standard Ebooks' verse: each line a block with a hanging indent, by `epub:type` (not by an attribute `type`)
        let line = style("Line");
        assert_eq!((line.left, line.indent_by), (SIZE, Some(-SIZE)));
        assert_eq!(style("Indented").left, 2.0 * SIZE);
    }

    #[test]
    fn a_block_with_a_border_or_a_background_is_framed_and_its_margins_kept_apart_where_a_line_is() {
        let blocks = styled(
            Some(
                "p { margin: 1em 0 } .note { border: 0.2rem solid gainsboro; padding: 0 1em }
                 .rule { border-top: 1px solid #bbb } hr { border-top: 1px solid } .shaded { background: #eeeeee }
                 pre { background: #dddddd }",
            ),
            r#"<p>Before.</p><div class="note"><p>Inside.</p></div><div class="rule"><p>Ruled.</p></div><hr/>
<table><tr><td><div class="note">In a cell.</div></td></tr></table><div class="shaded"><p>Shaded.</p></div><pre>code</pre>"#,
        );
        // the boxes with a frame drawn round them (`book::Builder::open_frame`): the note's (all sides, CSS's `gainsboro`, its
        // padding at the sides), the one with a line above, the one on a background with no line; not the rule's (a line of its
        // own), a block in a table's cell, nor a block of code (its backdrop the reader's setting)
        let framed: Vec<(usize, &book::BoxStyle)> = blocks
            .iter()
            .enumerate()
            .filter_map(|(i, b)| match b {
                Block::Open(style) if style.edges.iter().any(Option::is_some) || style.background.is_some() => {
                    Some((i, &**style))
                }
                _ => None,
            })
            .collect();
        assert_eq!(framed.len(), 3, "{framed:?}");
        let grey = Some(book::Edge {
            colour: [220, 220, 220],
            width: 0.2 * SIZE,
        });
        assert_eq!(framed[0].1.edges, [grey; 4]);
        assert_eq!((framed[0].1.padding[3], framed[0].1.padding[1]), (SIZE, SIZE));
        assert_eq!(framed[1].1.edges[1..], [None; 3]);
        assert_eq!(
            (framed[2].1.edges, framed[2].1.background),
            ([None; 4], Some([238, 238, 238]))
        );
        // a line above keeps the margins apart (the layout gives what waits before a frame with a line above, `book::Builder`):
        // the paragraph's box, with its margin, is inside the frame's
        let at = framed[0].0;
        assert!(
            matches!(&blocks[at + 1], Block::Open(style) if style.margin[0] > 0.0),
            "{:?}",
            &blocks[at..at + 3]
        );
        // no space for the margins: they are the boxes'
        assert!(!blocks.iter().any(|b| matches!(b, Block::Space(_))));
    }

    #[test]
    fn white_space_nowrap_makes_the_spaces_inside_no_break_spaces() {
        let blocks = styled(
            Some("abbr { white-space: nowrap }"),
            "<p>Ask <abbr>Mr. \n Smith</abbr> now.</p>",
        );
        let text: String = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph { spans, .. } => Some(spans.iter().map(|s| s.text.as_str()).collect::<String>()),
                _ => None,
            })
            .collect();
        assert_eq!(text, "Ask Mr.\u{a0}Smith now.");
        assert_eq!(no_break("  a b\t c  "), "  a\u{a0}b\u{a0}c  ");
        assert_eq!(no_break("   "), "   ");
    }

    #[test]
    fn a_table_is_drawn_with_the_lines_its_book_gives() {
        let table_of = |css: &str, body: &str| -> crate::book::Table {
            let blocks = styled(Some(css), body);
            match blocks.into_iter().find(|b| matches!(b, Block::Table(_))) {
                Some(Block::Table(table)) => table,
                _ => panic!("a table"),
            }
        };
        let line = |width: f32| {
            Some(book::Edge {
                colour: [0, 0, 0],
                width,
            })
        };
        // none given: none drawn, but the table is the book's to draw
        let bare = table_of("p { margin: 0 }", "<table><tr><td>a</td><td>b</td></tr></table>");
        assert!(bare.own_lines);
        assert!(
            bare.rows[0]
                .cells
                .iter()
                .all(|c| c.edges == [None; 4] && c.shade.is_none())
        );
        // a cell's own; a row's top and bottom for all its cells, its sides for the first and last; the table's frame; a background
        let ruled = table_of(
            "table { border: 2px solid } tr.head { border-bottom: 1px solid } td.x { border-left: 1px solid; background: #eeeeee }",
            r#"<table><tr class="head"><td>a</td><td class="x">b</td></tr><tr><td>c</td><td>d</td></tr></table>"#,
        );
        assert_eq!(ruled.frame, [line(1.5); 4]);
        let head = &ruled.rows[0].cells;
        assert_eq!(head[0].edges, [None, None, line(0.75), None]);
        assert_eq!(head[1].edges, [None, None, line(0.75), line(0.75)]);
        assert_eq!(head[1].shade, Some([238, 238, 238]));
        assert_eq!(ruled.rows[1].cells[0].edges, [None; 4]);
        // HTML's `border="1"`: a line round the table and each cell
        let old = table_of("p { margin: 0 }", r#"<table border="1"><tr><td>a</td></tr></table>"#);
        assert!(old.frame.iter().all(Option::is_some));
        assert!(old.rows[0].cells[0].edges.iter().all(Option::is_some));
    }

    #[test]
    fn a_width_with_margins_auto_centres_a_block_and_a_rule() {
        let blocks = styled(
            Some(
                "p { margin: 0; text-indent: 0 } hr { width: 25%; margin: 1em auto }
                 .imprint { width: 75%; margin: 0 auto } .narrow { width: 50% } .end { width: 50%; margin-left: auto }
                 blockquote { margin: 0 10% } .float { float: right; width: 30% }
                 .column { max-width: 40em; margin: 0 auto } .column p { margin-left: 2em }",
            ),
            r#"<p class="imprint">Imprint</p><hr/><p class="narrow">Narrow</p><p class="end">End</p>
<blockquote><p class="imprint">Quoted</p></blockquote><p class="float">Floating</p>
<div class="column"><p>Column</p></div>"#,
        );
        let laid = laid(&blocks);
        let style = |word: &str| -> Placed {
            laid.iter()
                .find(|(w, ..)| w == word)
                .and_then(|(_, s, _)| s.clone())
                .expect("a paragraph")
        };
        let near = |a: f32, b: f32| (a - b).abs() < 1e-6;
        let sides = |s: &Placed| (s.left, s.right, s.left_share, s.right_share);
        // the room a width leaves goes to the margins `auto`, alike: centred
        let imprint = style("Imprint");
        assert!(
            near(imprint.left_share, 0.125) && near(imprint.right_share, 0.125),
            "{:?}",
            sides(&imprint)
        );
        assert_eq!((imprint.left, imprint.right), (0.0, 0.0));
        // a centred line a quarter of the text's width
        let at = insets_at(&blocks);
        let rule = blocks.iter().enumerate().find_map(|(i, b)| match b {
            Block::Rule(_) => Some((at[i].left_share, at[i].right_share)),
            _ => None,
        });
        assert!(rule.is_some_and(|(l, r)| near(l, 0.375) && near(r, 0.375)), "{rule:?}");
        // no margin `auto`: the room to the right (left to right text); only the left `auto`: to the left
        let narrow = style("Narrow");
        assert!(
            near(narrow.left_share, 0.0) && near(narrow.right_share, 0.5),
            "{:?}",
            sides(&narrow)
        );
        let end = style("End");
        assert!(
            near(end.left_share, 0.5) && near(end.right_share, 0.0),
            "{:?}",
            sides(&end)
        );
        // in a blockquote (80 % of the text): 75 % of that is 60 % of the text, centred in it, 20 % in from each side
        let quoted = style("Quoted");
        assert!(
            near(quoted.left_share, 0.2) && near(quoted.right_share, 0.2),
            "{:?}",
            sides(&quoted)
        );
        // in a column of a width in points: centred where the text is wider, its own margin kept where it is narrower
        let column = style("Column");
        let full = 40.0 * SIZE;
        let (wide, narrow) = (full * 2.0, full / 2.0);
        let left = |s: &Placed, full: f32| crate::book::inset_points(&s.insets(), full, 0.0).0;
        assert!(
            near(left(&column, wide), full / 2.0 + 2.0 * SIZE),
            "{:?}",
            (sides(&column), column.least)
        );
        assert!(
            near(left(&column, narrow), 2.0 * SIZE),
            "{:?}",
            (sides(&column), column.least)
        );
        // what floats keeps the width it had
        let floating = style("Floating");
        assert!(
            near(floating.left_share, 0.0) && near(floating.right_share, 0.0),
            "{:?}",
            sides(&floating)
        );
    }

    #[test]
    fn a_paragraph_with_nothing_to_show_where_it_begins_is_marked_for_the_layout() {
        // a book made by Calibre: no indent, no space between its paragraphs
        let blocks = styled(
            Some(
                "p { margin: 0; text-indent: 0 } .spaced { margin-top: 1em } .indented { text-indent: 2em } .c { text-align: center }",
            ),
            "<h2>Heading</h2><p>First</p><p>Second</p><p>Third<br/>line</p><p class=\"spaced\">Spaced</p>\
             <p class=\"indented\">Indented</p><p class=\"c\">Centred</p><p>After</p>",
        );
        let unmarked: Vec<(String, bool)> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph { spans, style } => Some((spans[0].text.trim().to_string(), style.unmarked)),
                _ => None,
            })
            .collect();
        let want = [
            ("Heading", false),
            // the first after a heading, one with space above, one with its own indent, a centred one, the line after `br`: shown
            ("First", false),
            ("Second", true),
            ("Third", true),
            ("line", false),
            ("Spaced", false),
            ("Indented", false),
            ("Centred", false),
            // after a centred one there is nothing to tell it from either, but a centred line is not a paragraph of the text
            ("After", false),
        ];
        let want: Vec<(String, bool)> = want.iter().map(|(t, u)| (t.to_string(), *u)).collect();
        assert_eq!(unmarked, want);
    }

    #[test]
    fn the_fonts_of_a_part_come_from_its_style_sheets() {
        let blocks = styled(
            Some(
                "body { font-size: 1em } h1 { font-size: 1.5em } .caption { font-family: 'PT Sans', sans-serif; font-weight: bold }
                 .small { font-size: 0.8em } .sc { font-variant: small-caps } .norm { font-weight: normal }",
            ),
            "<h1>Title</h1><p class=\"caption\">Caption <span class=\"norm\">light</span></p>\
             <p>Text <span class=\"small\">small</span> <span class=\"sc\">Caps</span> <em>it</em></p>",
        );
        let paragraphs: Vec<(&Vec<Span>, &Style)> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph { spans, style } => Some((spans, style)),
                _ => None,
            })
            .collect();
        // the heading at the size the book gives it, bold by our sheet
        let (title, heading) = paragraphs[0];
        assert!(
            (heading.scale - 1.5).abs() < 0.01 && title[0].bold,
            "{heading:?} {title:?}"
        );
        // a sans caption, bold, a word of it made normal
        let (caption, _) = paragraphs[1];
        assert!(caption[0].sans && caption[0].bold);
        assert!(caption.iter().any(|s| s.text.contains("light") && s.sans && !s.bold));
        // in the text: a smaller word, small capitals, emphasis
        let (text, style) = paragraphs[2];
        assert!((style.scale - 1.0).abs() < 0.01);
        let span = |word: &str| text.iter().find(|s| s.text.contains(word)).expect("a span");
        assert_eq!(span("small").scale, Some(0.8));
        assert!(span("Caps").small_caps && span("it").italic && !span("Text").italic);
    }

    /// The text of each paragraph, raised pieces as `^x`, lowered as `_x`, italic as `*x*`.
    fn marked(blocks: &[Block]) -> Vec<String> {
        blocks
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph { spans, style } => Some(
                    spans
                        .iter()
                        .map(|s| match (s.raised, s.lowered, s.italic) {
                            (true, _, _) => format!("^{}", s.text),
                            (_, true, _) => format!("_{}", s.text),
                            (_, _, true) => format!("*{}*", s.text),
                            _ => s.text.clone(),
                        })
                        .collect::<String>()
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        + if style.align == Align::Center { " [centred]" } else { "" },
                ),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn formulas_are_read_as_text() {
        // with no math font: every formula its linear text
        crate::math_font::choose_for_thread(None);
        const M: &str = r#"xmlns="http://www.w3.org/1998/Math/MathML""#;
        let blocks = styled(
            None,
            &format!(
                r#"<p>Let <math {M} alttext="Alternative text not available"><msub><mi>a</mi><mi>ij</mi></msub><mo>=</mo><mfrac><mn>1</mn><mn>2</mn></mfrac></math> hold.</p>
<p>So <math {M} display="block"><msqrt><msup><mi>x</mi><mn>2</mn></msup><mo>+</mo><mn>1</mn></msqrt></math> after.</p>
<p><math {M}><mtable><mtr><mtd><mi>x</mi></mtd><mtd><mo>=</mo><mn>1</mn></mtd></mtr><mtr><mtd><mi>y</mi></mtd><mtd><mo>=</mo><mn>2</mn></mtd></mtr></mtable></math></p>
<pre>f(<math {M}><msup><mi>x</mi><mn>2</mn></msup></math>)</pre>"#
            ),
        );
        let texts = marked(&blocks);
        assert_eq!(
            texts,
            [
                "Let *a*_ij = 1/2 hold.",
                "So",
                "√(*x*^2 + 1) [centred]",
                "after.",
                "*x* = 1",
                "*y* = 2",
                "f(x^2)",
            ]
        );
    }

    #[test]
    fn formulas_are_laid_out_in_the_math_font() {
        let Some(font) = crate::math_font::tests::font_of("STIXTwoMath-Regular.otf") else {
            return;
        };
        crate::math_font::choose_for_thread(Some(std::sync::Arc::new(font)));
        const M: &str = r#"xmlns="http://www.w3.org/1998/Math/MathML""#;
        let blocks = styled(
            None,
            &format!(
                r#"<p>Let <math {M}><msub><mi>a</mi><mi>ij</mi></msub><mo>=</mo><mfrac><mn>1</mn><mn>2</mn></mfrac></math>, so.</p>
<p>So <math {M} display="block"><msqrt><msup><mi>x</mi><mn>2</mn></msup><mo>+</mo><mn>1</mn></msqrt></math> after.</p>
<p><math {M}><mi>x</mi><mtext>&#x378;</mtext></math></p>
<p><math {M}><menclose notation="box"><mi>z</mi></menclose></math></p>"#
            ),
        );
        let spans: Vec<(&str, bool, Align)> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph { spans, style } => Some(
                    spans
                        .iter()
                        .map(move |s| (s.text.as_str(), s.formula.is_some(), style.align)),
                ),
                _ => None,
            })
            .flatten()
            .collect();
        // a formula is one span drawing it, its text the plain text without spaces (one word with the comma after it); a block
        // formula a centred paragraph; one with a character no font has (U+0378, not assigned) its linear text; menclose laid
        // out
        assert!(spans.iter().any(|s| s.0 == "a_(ij)=1/2" && s.1));
        assert!(spans.iter().any(|s| s.0 == "√(x^2+1)" && s.1 && s.2 == Align::Center));
        assert!(spans.iter().any(|s| !s.1 && s.0.contains('x')));
        assert!(spans.iter().any(|s| s.0 == "z" && s.1));
        assert_eq!(spans.iter().filter(|s| s.1).count(), 3);
    }

    #[test]
    fn a_formula_written_again_is_made_once_and_drawn_the_same() {
        let Some(font) = crate::math_font::tests::font_of("STIXTwoMath-Regular.otf") else {
            return;
        };
        crate::math_font::choose_for_thread(Some(std::sync::Arc::new(font)));
        const M: &str = r#"xmlns="http://www.w3.org/1998/Math/MathML""#;
        let formula = format!(r#"<math {M}><msub><mi>a</mi><mi>ij</mi></msub></math>"#);
        let body = format!("<p>{formula} and {formula}, <math {M}><mi>b</mi></math>.</p>");
        let document = roxmltree::Document::parse(&body).expect("XML");
        let mut reader = Reader::new(Source::Folder(std::path::Path::new(".")), false);
        let made: Vec<crate::math::Formula> = document
            .descendants()
            .filter(|n| n.tag_name().name() == "math")
            .map(|n| reader.formula_of(n))
            .collect();
        // the same markup made once and kept; the formula made again from it is the one made at first
        assert_eq!(reader.formulas.len(), 2);
        assert_eq!(made[0], made[1]);
        assert!(made[0].laid.is_some());
        assert_ne!(made[0], made[2]);
    }

    /// A span as a test sees it: its text, bold, italic, raised, a formula.
    type Seen = (String, bool, bool, bool, bool);
    /// A cell as a test sees it: its paragraphs of spans.
    type SeenCell = Vec<Vec<Seen>>;

    /// The cells of the first table of `blocks`, each as its spans (`Seen`), a paragraph a list.
    fn cells_of(blocks: &[Block]) -> Vec<SeenCell> {
        let Some(Block::Table(table)) = blocks.iter().find(|b| matches!(b, Block::Table(_))) else {
            panic!("no table: {blocks:?}");
        };
        table
            .rows
            .iter()
            .flat_map(|r| &r.cells)
            .map(|c| {
                c.paragraphs
                    .iter()
                    .map(|p| {
                        p.iter()
                            .map(|s| (s.text.clone(), s.bold, s.italic, s.raised, s.formula.is_some()))
                            .collect()
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn a_tables_cells_keep_the_look_of_their_words_and_what_the_book_hides_is_not_read() {
        crate::math_font::choose_for_thread(None);
        let blocks = styled(
            Some(".gone { display: none } .em { font-style: italic }"),
            r#"<p>Before.</p><table><tr><td><b>Bold</b> and <i>italic</i> x<sup>2</sup></td><td>plain <span class="gone">hidden</span>
<span class="em">styled</span></td></tr>
<tr><td><p>One</p><p>Two <img src="missing.png" alt="pic"/></p></td><td>a<br/>b<table><tr><td>in</td><td>ner</td></tr></table></td></tr></table>"#,
        );
        let cells = cells_of(&blocks);
        // the words and looks: bold, italic, raised kept; the hidden span not read; a paragraph, a `br`, a row of a table inside
        // the cell each a paragraph of it; a picture not read
        let text = |cell: &SeenCell| -> Vec<String> {
            cell.iter().map(|p| p.iter().map(|s| s.0.as_str()).collect()).collect()
        };
        assert_eq!(text(&cells[0]), ["Bold and italic x2"]);
        assert!(cells[0][0].iter().any(|s| s.0 == "Bold" && s.1));
        assert!(cells[0][0].iter().any(|s| s.0 == "italic" && s.2));
        assert!(cells[0][0].iter().any(|s| s.0 == "2" && s.3));
        assert_eq!(text(&cells[1]), ["plain styled"]);
        assert!(cells[1][0].iter().any(|s| s.0 == "styled" && s.2));
        assert_eq!(text(&cells[2]), ["One", "Two"]);
        assert_eq!(text(&cells[3]), ["a", "b", "in ner"]);
    }

    #[test]
    fn a_cells_text_on_many_lines_of_the_file_is_not_a_word_a_line() {
        // linear-algebra's answers: a matrix in a cell of a table, every token of its MathML on a line of the file; the core took the
        // file's line breaks for the cell's, and set the matrix a number a line over pages
        crate::math_font::choose_for_thread(None);
        let rows = [["1", "0", "2"], ["0", "1", "−3"]]
            .iter()
            .map(|row| {
                let cells: String = row
                    .iter()
                    .map(|n| format!("\n              <mtd>\n                <mn>{n}</mn>\n              </mtd>"))
                    .collect();
                format!("\n            <mtr>{cells}\n            </mtr>")
            })
            .collect::<String>();
        let body = format!(
            r#"<p>The matrix row-reduces to</p>
<table class="table" border="1">
  <tbody>
    <tr>
      <td class="entry">
        <p class="p d4p_eqn_block">
          <math xmlns="http://www.w3.org/1998/Math/MathML">
            <mfenced separators="" open="[" close="]">
              <mrow>
                <mtable>{rows}
                </mtable>
              </mrow>
            </mfenced>
          </math>
        </p>
      </td>
      <td>
        a second
        cell
      </td>
    </tr>
  </tbody>
</table>"#
        );
        let blocks = styled(None, &body);
        let cells = cells_of(&blocks);
        let lines = |cell: &SeenCell| -> Vec<String> {
            cell.iter().map(|p| p.iter().map(|s| s.0.as_str()).collect()).collect()
        };
        // with no math font the matrix is its linear text, one line; the words of the second cell one line
        assert_eq!(lines(&cells[0]), ["[1 0 2; 0 1 −3]"]);
        assert_eq!(lines(&cells[1]), ["a second cell"]);
        // laid out: the cells side by side, each one line
        let laid = crate::book::lay_out(&blocks, usize::MAX);
        let tops: std::collections::BTreeSet<i32> = laid.pages[0].words.iter().skip(4).map(|w| w.rect.top).collect();
        assert_eq!(tops.len(), 1, "{:?}", laid.pages[0].words);
    }

    #[test]
    fn tables_nested_deep_in_cells_are_read_as_their_text() {
        let depth = 40;
        let body = format!(
            "<p>Before.</p>{}<b>deep</b> words{}",
            "<table><tr><td>cell</td><td>".repeat(depth),
            "</td></tr></table>".repeat(depth)
        );
        let start = std::time::Instant::now();
        let blocks = styled(None, &body);
        let cells = cells_of(&blocks);
        // every word kept, once; a table nested deeper than `MAX_TABLE_NESTING` plain text
        let text: String = cells
            .iter()
            .flatten()
            .map(|p| p.iter().map(|s| s.0.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(text.matches("cell").count(), depth);
        assert!(text.ends_with("deep words"), "{text}");
        assert!(start.elapsed() < std::time::Duration::from_secs(5 * u64::from(crate::slack())));
        crate::book::lay_out(&blocks, usize::MAX);
    }

    #[test]
    fn a_formula_in_a_tables_cell_is_laid_out() {
        let Some(font) = crate::math_font::tests::font_of("STIXTwoMath-Regular.otf") else {
            return;
        };
        crate::math_font::choose_for_thread(Some(std::sync::Arc::new(font)));
        const M: &str = r#"xmlns="http://www.w3.org/1998/Math/MathML""#;
        let blocks = styled(
            None,
            &format!(
                r#"<p>Before.</p><table><tr><td>2.01</td><td>So <math {M}><msup><mi>x</mi><mn>2</mn></msup></math>, then.</td></tr>
<tr><td>2.02</td><td><p><math {M} display="block"><mi>S</mi><mo>=</mo><mfenced open="[" close="]"><mtable><mtr><mtd><mn>1</mn></mtd></mtr><mtr><mtd><mn>3</mn></mtd></mtr></mtable></mfenced></math></p></td></tr></table>"#
            ),
        );
        let cells = cells_of(&blocks);
        assert!(cells[1][0].iter().any(|s| s.0 == "x^2" && s.4), "{:?}", cells[1]);
        assert!(cells[3][0].iter().any(|s| s.4), "{:?}", cells[3]);
        // laid out, the formulas are drawn and reported for the app's tap
        let laid = crate::book::lay_out(&blocks, usize::MAX);
        let formulas: usize = laid.pages.iter().map(|p| p.formulas.len()).sum();
        assert_eq!(formulas, 2);
    }

    #[test]
    fn epub_switch_shows_one_case() {
        let blocks = styled(
            None,
            r#"<p xmlns:epub="http://www.idpf.org/2007/ops">A <epub:switch><epub:case required-namespace="http://www.w3.org/1998/Math/MathML"><math xmlns="http://www.w3.org/1998/Math/MathML"><mn>2</mn></math></epub:case><epub:default>two</epub:default></epub:switch> B
<epub:switch><epub:case required-namespace="http://example.com/chem">C2</epub:case><epub:default>carbon</epub:default></epub:switch></p>"#,
        );
        assert_eq!(marked(&blocks), ["A 2 B carbon"]);
    }

    #[test]
    fn lists_breaks_rules_padding_and_the_look_of_words_come_from_the_sheets() {
        let blocks = styled(
            Some(
                "p { margin: 0 } h2 { text-transform: uppercase } .box { background: #eeeeee; padding: 1em 0 }
                 .new { page-break-before: always } .note { color: navy } ol.none { list-style: none }",
            ),
            "<h2>Heading</h2><p>H<sub>2</sub>O and x<sup>2</sup>, <u>under</u>, <s>struck</s>, <span class=\"note\">blue</span>.</p>\
             <ol type=\"a\" start=\"26\"><li>A</li><li>B</li></ol><ol reversed=\"reversed\"><li>C</li><li value=\"9\">D</li></ol>\
             <ul><li>E<ul><li>F</li></ul></li></ul><ol class=\"none\"><li>G</li></ol><hr/>\
             <div class=\"box\"><p>Boxed</p></div><p class=\"new\">New page</p>",
        );
        let texts: Vec<String> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph { spans, .. } => Some(spans.iter().map(|s| s.text.as_str()).collect::<String>()),
                _ => None,
            })
            .collect();
        // the heading in capitals; the marks: letters from 26, numbers down, a value, a disc and a circle, none
        assert_eq!(texts[0], "HEADING");
        for want in ["z. A", "aa. B", "2. C", "9. D", "\u{2022} E", "\u{25E6} F", "G"] {
            assert!(texts.iter().any(|t| t == want), "{want} in {texts:?}");
        }
        let spans = match &blocks
            .iter()
            .find(|b| matches!(b, Block::Paragraph { spans, .. } if spans[0].text == "H"))
        {
            Some(Block::Paragraph { spans, .. }) => spans.clone(),
            _ => Vec::new(),
        };
        let span = |text: &str| spans.iter().find(|s| s.text == text).expect("a span");
        assert!(span("2").lowered && !span("2").raised);
        assert!(spans.iter().any(|s| s.text == "2" && s.raised));
        assert!(span("under").underline && span("struck").strike);
        assert_eq!(span("blue").colour, Some([0, 0, 128]));
        // a line for `hr`; the box on its background with its padding above; a new page before the paragraph that asks for one
        assert!(blocks.iter().any(|b| matches!(b, Block::Rule(_))));
        // the starts and ends of boxes (`Block::Open`, `Block::Close`) left out: the blocks as the layout lays them out one by one
        let blocks = unboxed(&blocks);
        let boxed = blocks
            .iter()
            .position(|b| matches!(b, Block::Paragraph { spans, .. } if spans[0].text == "Boxed"))
            .expect("the box");
        assert!(matches!(&blocks[boxed], Block::Paragraph { style, .. } if style.shade == Some([238, 238, 238])));
        assert!(
            matches!(blocks[boxed - 1], Block::Space(points) if points >= SIZE),
            "{:?}",
            blocks[boxed - 1]
        );
        assert!(matches!(blocks[boxed + 2], Block::Break), "{:?}", &blocks[boxed..]);
    }

    #[test]
    fn a_part_with_no_style_sheet_keeps_the_look_of_the_books_before() {
        let blocks = styled(
            None,
            "<h2>Heading</h2><p>One</p><p>Two</p><ul><li>Item</li></ul><blockquote><p>Quote</p></blockquote>",
        );
        let laid = laid(&blocks);
        let style = |word: &str| -> Placed {
            laid.iter()
                .find(|(w, ..)| w == word)
                .and_then(|(_, s, _)| s.clone())
                .expect("a paragraph")
        };
        let heading = style("Heading");
        assert_eq!((heading.align, heading.indent), (Align::Center, false));
        // the size of an `h2` as before (`Style::heading`)
        assert!((heading.scale - 1.18).abs() < 0.01, "{heading:?}");
        let one = style("One");
        assert_eq!((one.align, one.indent, one.left), (Align::Justify, true, 0.0));
        assert!((one.indent_by.unwrap_or(0.0) - 1.6 * SIZE).abs() < 0.01);
        let item = style("•");
        assert_eq!((item.align, item.indent, item.left), (Align::Left, false, 1.5 * SIZE));
        let quote = style("Quote");
        assert_eq!((quote.left, quote.right), (2.0 * SIZE, 2.0 * SIZE));
        // no space between paragraphs; the heading's 0.6 of the size after it
        // the starts and ends of boxes (`Block::Open`, `Block::Close`) left out: the blocks as the layout lays them out one by one
        let blocks = unboxed(&blocks);
        let between = blocks
            .iter()
            .skip_while(|b| !matches!(b, Block::Paragraph { spans, .. } if spans[0].text == "One"))
            .nth(1);
        assert!(matches!(between, Some(Block::Paragraph { .. })), "{between:?}");
    }

    #[test]
    fn an_epub_2_book_has_the_contents_of_its_ncx() {
        let dir = folder("ncx");
        let path = dir.join("old.epub");
        std::fs::write(&path, book(&[], false)).expect("written");
        let contents = contents(&path).expect("reads").expect("has contents");
        let titles: Vec<&str> = contents.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(titles, ["First (NCX)", "Second (NCX)", "Deep (NCX)"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The blocks of a book as a test compares them: each picture's number (made anew each time it is read) left out.
    fn compared(blocks: &[Block]) -> Vec<String> {
        blocks
            .iter()
            .map(|b| {
                let text = format!("{b:?}");
                let mut out = String::new();
                let mut rest = text.as_str();
                while let Some(at) = rest.find(" id: ") {
                    out.push_str(&rest[..at + 5]);
                    rest = rest[at + 5..].trim_start_matches(|c: char| c.is_ascii_digit());
                }
                out.push_str(rest);
                out
            })
            .collect()
    }

    #[test]
    fn negative_margins_draw_blocks_closer_and_set_them_out_no_further_than_the_page() {
        // the top of the words of the paragraphs, and their left
        let laid = |css: &str| {
            let blocks = styled(
                Some(css),
                r#"<p class="a">First.</p><p class="b">Second.</p><div class="out"><p>Set out.</p></div><div class="far"><p>Far.</p></div>"#,
            );
            let laid = crate::book::lay_out(&blocks, usize::MAX);
            let at = |text: &str| {
                laid.pages[0]
                    .words
                    .iter()
                    .find(|w| w.text.starts_with(text))
                    .map(|w| (w.rect.left, w.rect.top))
                    .unwrap_or_else(|| panic!("{text}"))
            };
            (at("First"), at("Second"), at("Set"), at("Far"))
        };
        let (a, b, out, far) = laid("p { margin: 0 } .b { margin-top: 1em }");
        let (a2, b2, out2, far2) = laid(
            "p { margin: 0 } .a { margin-bottom: -0.5em } .b { margin-top: 1em } .out { margin-left: -2em } .far { margin-left: -100em }",
        );
        // CSS 2.1 §8.3.1: the largest positive and the most negative, summed: 1 em less a half
        assert_eq!(a.1, a2.1);
        let em = |units: i32| units as f32 / crate::book::UNITS;
        assert!((em(b.1 - b2.1) - 0.5 * 11.5).abs() < 2.0, "{}", em(b.1 - b2.1));
        // set out to the left by its margin, past the text's edge
        assert!(em(out.0 - out2.0) > 15.0, "{}", em(out.0 - out2.0));
        // and a margin past the page only to the page's edge (and a negative margin beyond ten ems not taken)
        assert!(far2.0 >= 0, "{}", far2.0);
        assert!(far2.0 <= far.0);
    }

    #[test]
    fn an_epigraph_in_a_flex_column_stands_in_the_middle_of_its_page() {
        // Standard Ebooks' epigraph: a flex column as high as the page, its item as wide as its words, centred both ways
        let page = |css: &str| {
            let blocks = styled(
                Some(css),
                r#"<section class="e"><blockquote><p>Short words.</p></blockquote></section><p>After.</p>"#,
            );
            let laid = crate::book::lay_out(&blocks, usize::MAX);
            let first = &laid.pages[0];
            let word = first
                .words
                .iter()
                .find(|w| w.text.starts_with("Short"))
                .expect("the epigraph");
            // where what follows it stands: its page, and its top on it
            let after = laid.pages.iter().enumerate().find_map(|(i, p)| {
                p.words
                    .iter()
                    .find(|w| w.text.starts_with("After"))
                    .map(|w| (i, w.rect.top))
            });
            (
                word.rect.left,
                word.rect.top,
                after,
                crate::book::PAGE.0,
                crate::book::PAGE.1,
            )
        };
        let units = |u: i32| u as f32 / crate::book::UNITS;
        let (left, top, after, _, _) = page("blockquote, p { margin: 0 }");
        let (left2, top2, after2, width, height) = page(
            "blockquote, p { margin: 0 } .e { display: flex; flex-direction: column; align-items: center; justify-content: center; \
             min-height: calc(98vh - 3em); box-sizing: border-box; padding-top: 3em } .e > * { display: inline-block; max-width: 80% }",
        );
        // as a block: at the top left of the page, the next paragraph just below it
        assert!(
            after.is_some_and(|(page, at)| page == 0 && units(at) < 100.0),
            "{after:?}"
        );
        // centred: well below the top, near the middle; well right of the start, its words about the middle across
        assert!(units(top2 - top) > height * 0.3, "{} of {height}", units(top2 - top));
        assert!(units(left2 - left) > width * 0.2, "{} of {width}", units(left2 - left));
        // the column nearly as high as the page: what follows it below its foot (CSS 2.1 §10.7), or on the next page
        assert!(
            after2.is_some_and(|(page, at)| page == 1 || units(at) > height * 0.8),
            "{after2:?}"
        );
    }

    #[test]
    fn a_flex_rows_items_stand_side_by_side_as_wide_as_their_basis() {
        // A Tangled Tale's appendix: a figure beside its text, the row from its end (`row-reverse`)
        let laid = |css: &str| {
            let blocks = styled(
                Some(css),
                r#"<div class="row"><div class="a"><p>Alpha words.</p></div><div class="b"><p>Beta words.</p></div></div>"#,
            );
            crate::book::lay_out(&blocks, usize::MAX)
        };
        let at = |laid: &crate::book::Laid, text: &str| {
            let page = &laid.pages[0];
            let i = page
                .words
                .iter()
                .position(|w| w.text.starts_with(text))
                .expect("the word");
            (page.words[i].rect.left, page.words[i].rect.top, page.numbers[i])
        };
        let plain = laid("p { margin: 0 }");
        let row = laid(
            "p { margin: 0 } .row { display: flex; flex-direction: row-reverse; align-items: flex-start } .a { flex-basis: 30% } \
             .b { flex-basis: 70% }",
        );
        let (a, b) = (at(&row, "Alpha"), at(&row, "Beta"));
        // as blocks: one under the other
        assert!(at(&plain, "Beta").1 > at(&plain, "Alpha").1);
        // side by side on one line: the first of the text at the right, past seven tenths of the width
        assert_eq!(a.1, b.1);
        assert!(a.0 > b.0);
        let units = |u: i32| u as f32 / crate::book::UNITS;
        assert!(
            units(a.0 - b.0) > 0.6 * (crate::book::PAGE.0 - 100.0),
            "{}",
            units(a.0 - b.0)
        );
        // and counted in the order of the text
        assert!(a.2 < b.2, "{:?} {:?}", a.2, b.2);
    }

    #[test]
    fn an_inline_elements_margin_border_and_padding_leave_room_beside_its_text() {
        // the same line with and without the room (CSS 2.1 §10.3.1): a label's margin, a word's padding inside another word
        let line = |css: &str| {
            let blocks = styled(
                Some(css),
                r#"<p>Theorem <span class="label">1.2</span> holds; un<span class="mid">broken</span> word.</p>"#,
            );
            let laid = crate::book::lay_out(&blocks, usize::MAX);
            let words: Vec<(String, i32, i32)> = laid.pages[0]
                .words
                .iter()
                .map(|w| (w.text.clone(), w.rect.left, w.rect.right))
                .collect();
            (words, laid.pages[0].text.clone(), crate::book::words_in(&blocks))
        };
        let (plain, plain_text, plain_count) = line(".label { } .mid { }");
        let (roomy, roomy_text, roomy_count) = line(
            ".label { margin-left: 2em; padding-right: 1em; border-right: 0.5em solid black } .mid { padding-left: 1em }",
        );
        // the words and their text are the same: the room is no letter, and "unbroken" is still one word
        assert_eq!(plain_text, roomy_text);
        assert_eq!(plain_count, roomy_count);
        assert_eq!(
            plain.iter().map(|w| &w.0).collect::<Vec<_>>(),
            roomy.iter().map(|w| &w.0).collect::<Vec<_>>()
        );
        let at = |words: &[(String, i32, i32)], text: &str| {
            words
                .iter()
                .find(|w| w.0.starts_with(text))
                .map(|w| (w.1, w.2))
                .unwrap_or_else(|| panic!("{text}"))
        };
        let em = |units: i32| units as f32 / crate::book::UNITS;
        // "1.2" moved on by its margin (2 em), "holds;" by that and its padding and border after it (1.5 em more)
        let (label, label_roomy) = (at(&plain, "1.2").0, at(&roomy, "1.2").0);
        let (holds, holds_roomy) = (at(&plain, "holds").0, at(&roomy, "holds").0);
        assert!(em(label_roomy - label) > 10.0, "{}", em(label_roomy - label));
        assert!(
            em(holds_roomy - holds) > em(label_roomy - label) + 5.0,
            "{} {}",
            em(holds_roomy - holds),
            em(label_roomy - label)
        );
        // "unbroken" one word, wider by the room inside it
        let (word, word_roomy) = (at(&plain, "unbroken"), at(&roomy, "unbroken"));
        assert!(em(word_roomy.1 - word_roomy.0) > em(word.1 - word.0) + 5.0);
    }

    #[test]
    fn a_books_parts_read_on_threads_are_read_as_in_turn() {
        // parts that leave something to the next (a margin, a list, a frame), and a picture written in the link in two of them
        let dir = folder("threads");
        let path = dir.join("parts.epub");
        let pic = format!(
            "<img src=\"data:image/png;base64,{}\"/>",
            base64::Engine::encode(&base64::engine::general_purpose::STANDARD, png(4, 4))
        );
        let part = |n: usize| {
            format!(
                r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><style>p {{ margin: 0; text-indent: 0 }}
div {{ border: 1px solid; margin-bottom: 3em }}</style></head><body><p>Part {n} begins.</p><p>Next {n}.</p>{pic}
<div><p>Framed {n}.</p></div><ul><li>Item {n}</li></ul></body></html>"#
            )
        };
        let parts: Vec<String> = (0..6).map(part).collect();
        let items: String = (0..6)
            .map(|n| format!(r#"<item id="p{n}" href="p{n}.xhtml" media-type="application/xhtml+xml"/>"#))
            .collect();
        let refs: String = (0..6).map(|n| format!(r#"<itemref idref="p{n}"/>"#)).collect();
        let opf = format!(
            r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Parts</dc:title></metadata>
<manifest>{items}</manifest><spine>{refs}</spine></package>"#
        );
        let names: Vec<String> = (0..6).map(|n| format!("OEBPS/p{n}.xhtml")).collect();
        let mut files: Vec<(&str, &[u8], bool)> = vec![
            ("mimetype", b"application/epub+zip", false),
            ("META-INF/container.xml", CONTAINER.as_bytes(), true),
            ("OEBPS/content.opf", opf.as_bytes(), true),
        ];
        files.extend(
            names
                .iter()
                .zip(&parts)
                .map(|(name, part)| (name.as_str(), part.as_bytes(), true)),
        );
        std::fs::write(&path, crate::archive::tests::zip(&files)).expect("written");
        let in_turn = read_spine(&path, Which::Whole, 1).expect("reads").0;
        let on_threads = read_spine(&path, Which::Whole, 4).expect("reads").0;
        assert_eq!(compared(&in_turn), compared(&on_threads));
        // the start, read in turn, is the whole book's beginning
        let start = start_blocks(&path).expect("reads").0;
        assert_eq!(compared(&start), compared(&in_turn[..start.len()]));
        // each picture written in a link is its own, though two are at the same place of their parts
        let pictures = in_turn.iter().filter(|b| matches!(b, Block::Picture(..))).count();
        assert_eq!(pictures, 6);
        // read whole, its index is kept: an item each, the parts of all of them those of the book
        let indexes = dir.join("indexes");
        crate::book::index::set_dir_for_thread(Some(indexes.clone()));
        let whole = blocks(&path).expect("reads");
        let index = crate::book::index::load(&path).expect("an index kept");
        assert_eq!(index.items.len(), 6);
        assert_eq!(
            index.items.iter().map(|i| i.parts).sum::<usize>(),
            crate::book::parts(&whole).len()
        );
        assert_eq!(
            index.items.iter().map(|i| i.words).sum::<usize>(),
            crate::book::words_in(&whole)
        );
        // items read alone are those of the whole book, as it has them
        let whole = compared(&whole);
        for first in 1..6 {
            let window = compared(&window_blocks(&path, first..first + 2).expect("reads"));
            assert!(whole.windows(window.len()).any(|w| w == window), "{first}");
        }
        // a book changed since: its index left aside
        std::fs::write(&path, crate::archive::tests::zip(&files[..files.len() - 1])).expect("written");
        assert!(crate::book::index::load(&path).is_none_or(|i| i.items.len() != 6));
        crate::book::index::set_dir_for_thread(None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_books_face_is_for_the_parts_whose_sheets_declare_it() {
        let Some(font) = crate::book_fonts::tests::a_font() else {
            return;
        };
        if font.starts_with(b"ttcf") {
            return;
        }
        // the face declared by the sheet of parts one and three; part two names it but links no sheet that declares it
        let css = r#"@font-face { font-family: "Plain"; src: url(plain.ttf) } p { font-family: Plain, serif }"#;
        let linked = |n: usize| {
            format!(
                r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><link rel="stylesheet" href="s.css"/></head>
<body><p>part {n}</p></body></html>"#
            )
        };
        let alone = r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><style>p { font-family: Plain, serif }</style>
</head><body><p>part 2</p></body></html>"#;
        let opf = r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Faces</dc:title></metadata>
<manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/><item id="b" href="b.xhtml" media-type="application/xhtml+xml"/>
<item id="c" href="c.xhtml" media-type="application/xhtml+xml"/></manifest>
<spine><itemref idref="a"/><itemref idref="b"/><itemref idref="c"/></spine></package>"#;
        let (one, three) = (linked(1), linked(3));
        let files: Vec<(&str, &[u8], bool)> = vec![
            ("mimetype", b"application/epub+zip", false),
            ("META-INF/container.xml", CONTAINER.as_bytes(), true),
            ("OEBPS/content.opf", opf.as_bytes(), true),
            ("OEBPS/a.xhtml", one.as_bytes(), true),
            ("OEBPS/b.xhtml", alone.as_bytes(), true),
            ("OEBPS/c.xhtml", three.as_bytes(), true),
            ("OEBPS/s.css", css.as_bytes(), true),
            ("OEBPS/plain.ttf", &font, false),
        ];
        let dir = folder("face-scope");
        let path = dir.join("faces.epub");
        std::fs::write(&path, crate::archive::tests::zip(&files)).expect("written");
        for threads in [1, 3] {
            let read = read_spine(&path, Which::Whole, threads).expect("reads").0;
            let face = |text: &str| {
                read.iter()
                    .find_map(|b| match b {
                        Block::Paragraph { spans, .. } => spans.iter().find(|s| s.text.trim() == text),
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("{text}"))
                    .face
                    .clone()
            };
            // a document takes the faces its own sheets declare (CSS Fonts 4, 4.1), whatever part was read before it
            let plain = face("part 1").expect("the book's face");
            assert_eq!(face("part 3").as_ref(), Some(&plain));
            assert!(face("part 2").is_none_or(|f| !f.contains(&*plain)), "{threads}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_books_own_fonts_are_used_where_its_sheets_name_them_and_a_broken_one_is_not() {
        // a font of this machine stands for a book's (none is in the repository); a machine with none has nothing to test
        let Some(font) = crate::book_fonts::tests::a_font() else {
            return;
        };
        if font.starts_with(b"ttcf") {
            return;
        }
        let id = "urn:uuid:6ba7b810-9dad-11d1-80b4-00c04fd430c8";
        let keys = book_fonts::Keys::new(Some(id), &[]);
        let hidden = keys.undo(font.clone(), book_fonts::Obfuscation::Idpf).expect("a key");
        let woff = crate::book_fonts::tests::woff(&font);
        let css = r#"@font-face { font-family: "Plain"; src: url(fonts/plain.ttf) format("truetype") }
@font-face { font-family: "Hidden"; font-style: italic; src: local(Hidden), url(fonts/hidden%20one.otf) }
@font-face { font-family: Packed; src: url(fonts/missing.woff2) format("woff2"), url('fonts/packed.woff') format("woff") }
@font-face { font-family: Broken; src: url(fonts/broken.ttf) }
@font-face { font-family: Web; src: url(https://example.com/web.ttf) }
@font-face { font-family: Old; src: url(fonts/plain.eot) format("embedded-opentype") }
.plain { font-family: Plain, serif } .hidden { font-family: 'hidden' } .packed { font-family: "Packed", Georgia, serif }
.broken { font-family: Broken, serif } .web { font-family: Web } .old { font-family: Old } .after { font-family: serif, Plain }
.named { font-family: "No Such Face", 'Times New Roman', CALIBRI, serif, Arial }"#;
        let part = r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>x</title>
<link rel="stylesheet" type="text/css" href="style.css"/></head><body><p class="plain">plain <i>and italic</i></p>
<p class="hidden">hidden</p><p class="packed">packed</p><p class="broken">broken</p><p class="web">web</p><p class="old">old</p>
<p class="after">after</p><p>none</p><p class="named">named</p></body></html>"#;
        let opf = format!(
            r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Fonts</dc:title><dc:identifier>urn:isbn:9780000000002</dc:identifier>
<dc:identifier id="uid">
  {id} </dc:identifier></metadata>
<manifest><item id="p" href="part.xhtml" media-type="application/xhtml+xml"/><item id="s" href="style.css" media-type="text/css"/>
</manifest><spine><itemref idref="p"/></spine></package>"#
        );
        let encryption = br#"<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:enc="http://www.w3.org/2001/04/xmlenc#">
<enc:EncryptedData><enc:EncryptionMethod Algorithm="http://www.idpf.org/2008/embedding"/>
<enc:CipherData><enc:CipherReference URI="OEBPS/fonts/hidden%20one.otf"/></enc:CipherData></enc:EncryptedData></encryption>"#;
        // a file that begins as a font and is spoilt past its header
        let mut broken = font[..font.len().min(2048)].to_vec();
        broken[12..].fill(0xA5);
        let files: Vec<(&str, &[u8], bool)> = vec![
            ("mimetype", b"application/epub+zip", false),
            ("META-INF/container.xml", CONTAINER.as_bytes(), true),
            ("META-INF/encryption.xml", encryption, true),
            ("OEBPS/content.opf", opf.as_bytes(), true),
            ("OEBPS/part.xhtml", part.as_bytes(), true),
            ("OEBPS/style.css", css.as_bytes(), true),
            ("OEBPS/fonts/plain.ttf", &font, false),
            ("OEBPS/fonts/plain.eot", &font, false),
            ("OEBPS/fonts/hidden one.otf", &hidden, false),
            ("OEBPS/fonts/packed.woff", &woff, false),
            ("OEBPS/fonts/broken.ttf", &broken, false),
        ];
        let dir = folder("own-fonts");
        let path = dir.join("fonts.epub");
        std::fs::write(&path, crate::archive::tests::zip(&files)).expect("written");
        let read = blocks(&path).expect("reads");
        let face = |text: &str| {
            read.iter()
                .find_map(|b| match b {
                    Block::Paragraph { spans, .. } => spans.iter().find(|s| s.text.trim() == text),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{text}"))
                .face
                .clone()
        };
        // the same file, plain and obfuscated, is one face known by one name; italic text takes it too (no italic face); the WOFF,
        // unpacked, is another file (its tables laid out anew)
        let plain = face("plain").expect("the book's face");
        for text in ["and italic", "hidden"] {
            assert_eq!(face(text).as_ref(), Some(&plain), "{text}");
        }
        assert!(face("packed").is_some_and(|packed| packed != plain && packed.ends_with(&*plain)));
        // the names of a list as a browser takes them, whatever their capitals: the installed family, else those of its free
        // stand-ins that are installed (and have the letters of the text, as these Latin faces do); one unknown passed over, nothing
        // after the generic family; then the book's face of the kind (serif: Times New Roman is the first name whose kind is told)
        let mut named: Vec<String> = Vec::new();
        for (name, free) in [
            ("times new roman", &["Liberation Serif", "Tinos"][..]),
            ("calibri", &["Carlito"][..]),
        ] {
            match crate::svg::installed_family(name) {
                Some(family) => named.push(family),
                None => named.extend(
                    free.iter()
                        .filter_map(|f| crate::svg::installed_family(f).map(|_| f.to_string())),
                ),
            }
        }
        named.push(plain.to_string());
        assert_eq!(face("named").as_deref(), Some(named.join(", ").as_str()));
        // a spoilt font, a font on the network, a format not read, a name after a generic family, no name: the book's own face of the
        // text's kind (the machine's serif face read as the book's is a serif one)
        for text in ["broken", "web", "old", "after", "none"] {
            assert_eq!(face(text).as_ref(), Some(&plain), "{text}");
        }
        // drawn, and measured in the face it is drawn in
        assert!(render_page(&path, 0).is_ok());
        let in_face = crate::page::Font {
            family: Some(format!("{plain}, Georgia, serif")),
            ..crate::page::Font::default()
        };
        assert!((crate::measure::width("plain", &in_face) - crate::page::text_width("plain", &in_face)).abs() > 0.001);
        // without the key the obfuscated font is not read (another identifier), and the book still opens
        let other = opf.replace(id, "urn:uuid:00000000-0000-0000-0000-000000000000");
        let mut files = files;
        files[3] = ("OEBPS/content.opf", other.as_bytes(), true);
        std::fs::write(&path, crate::archive::tests::zip(&files)).expect("written");
        let read = blocks(&path).expect("reads");
        let hidden_face = read.iter().find_map(|b| match b {
            Block::Paragraph { spans, .. } => spans.iter().find(|s| s.text.trim() == "hidden").map(|s| s.face.clone()),
            _ => None,
        });
        // without the key the hidden face is not read: the text takes the book's face of its kind, the plain one
        assert_eq!(hidden_face, Some(Some(Arc::clone(&plain))));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_book_with_drm_is_not_opened_and_its_card_says_why() {
        let dir = folder("drm");
        let locked = br#"<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:enc="http://www.w3.org/2001/04/xmlenc#">
<enc:EncryptedData><enc:EncryptionMethod Algorithm="http://www.w3.org/2001/04/xmlenc#aes128-cbc"/>
<enc:CipherData><enc:CipherReference URI="OEBPS/text/one.xhtml"/></enc:CipherData></enc:EncryptedData></encryption>"#;
        let path = dir.join("locked.epub");
        std::fs::write(&path, book(&[("META-INF/encryption.xml", locked)], true)).expect("written");
        let err = render_page(&path, 0).expect_err("refused");
        assert!(err.to_string().contains("DRM"), "{err}");
        let data = std::fs::read(&path).expect("read");
        let rows = properties(&Archive::new(&data).expect("a zip"));
        assert!(rows.iter().any(|(l, _)| l == "Protected"), "{rows:?}");
        assert!(rows.iter().any(|(l, v)| l == "Title" && v == "A Test Book"));
        // fonts obfuscated by the IDPF's way are no DRM
        let fonts = br#"<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:enc="http://www.w3.org/2001/04/xmlenc#">
<enc:EncryptedData><enc:EncryptionMethod Algorithm="http://www.idpf.org/2008/embedding"/></enc:EncryptedData></encryption>"#;
        let path = dir.join("fonts.epub");
        std::fs::write(&path, book(&[("META-INF/encryption.xml", fonts)], true)).expect("written");
        assert!(render_page(&path, 0).is_ok());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_card_says_what_the_package_does() {
        let data = book(&[], true);
        let archive = Archive::new(&data).expect("a zip");
        assert!(is_epub_archive(&archive));
        let rows = properties(&archive);
        let get = |label: &str| rows.iter().find(|(l, _)| l == label).map(|(_, v)| v.as_str());
        assert_eq!(get("Author"), Some("Anna Writer"));
        assert_eq!(get("Language"), Some("en"));
        assert_eq!(get("ISBN"), Some("9780000000002"));
        assert_eq!(get("Parts"), Some("3"));
        assert_eq!(get("Pictures"), Some("2"));
    }

    #[test]
    fn a_damaged_or_hostile_book_is_an_error_or_a_note_and_not_a_crash() {
        let dir = folder("hostile");
        let mut whole = book(&[], true);
        whole.truncate(whole.len() / 2);
        let no_package = crate::archive::tests::zip(&[("mimetype", b"application/epub+zip", false)]);
        for (name, data) in [
            ("cut.epub", whole),
            ("nothing.epub", Vec::new()),
            ("text.epub", b"not a zip at all".to_vec()),
            ("bare.epub", no_package),
        ] {
            let path = dir.join(name);
            std::fs::write(&path, data).expect("written");
            assert!(render_page(&path, 0).is_err(), "{name}");
            assert!(render_first_page(&path).is_err(), "{name}");
        }
        // a chapter whose XML is broken (read mended, `xml::mend`), and one nested far deeper than anyone writes: the book is still read
        let deep = format!("{}<p>Deep.</p>{}", "<div>".repeat(3000), "</div>".repeat(3000));
        let data = book(&[], true);
        let archive = Archive::new(&data).expect("a zip");
        let mut files: Vec<(String, Vec<u8>)> = archive
            .names()
            .map(|n| (n.to_string(), archive.read(n, MAX_PART).expect("an entry")))
            .collect();
        for (name, bytes) in &mut files {
            if name.ends_with("one.xhtml") {
                *bytes = b"<html><body><p>broken".to_vec();
            }
            if name.ends_with("two.xhtml") {
                *bytes = chapter("Deep", &deep).into_bytes();
            }
        }
        let entries: Vec<(&str, &[u8], bool)> = files.iter().map(|(n, b)| (n.as_str(), b.as_slice(), true)).collect();
        let path = dir.join("broken.epub");
        std::fs::write(&path, crate::archive::tests::zip(&entries)).expect("written");
        let texts = page_texts(&path).expect("reads").expect("has text");
        // the chapter is cut short (its `p`, `body` and `html` never closed): its text shown, and said so after it
        assert!(
            texts
                .iter()
                .any(|t| t.starts_with("broken\n") && t.contains("not to have been downloaded whole")),
            "{texts:?}"
        );
        assert!(!texts.iter().any(|t| t.contains("could not be read")), "{texts:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn xhtml_is_made_ready_for_the_xml_parser() {
        let ready =
            prepare("<!DOCTYPE html [ <!ENTITY x \"y\"> ]><p>a&nbsp;b &amp; c &#169; &unknownname; R&D &hellip;</p>");
        assert_eq!(
            ready,
            "<p>a\u{A0}b &amp; c &#169; &amp;unknownname; R&amp;D \u{2026}</p>"
        );
        assert_eq!(unescape("pic%201.png"), "pic 1.png");
        assert_eq!(
            target("OEBPS/text/one.xhtml", "../images/a.png#x"),
            ("OEBPS/images/a.png".to_string(), Some("x".to_string()))
        );
        assert_eq!(target("OEBPS/text/one.xhtml", "#here").0, "OEBPS/text/one.xhtml");
    }
}
