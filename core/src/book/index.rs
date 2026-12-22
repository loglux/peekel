//! The index of a book read by parts (docs/internal/layout.md, "Reading by parts", step 3, B): of each item of its spine, the words
//! it gives, the parts it makes and the marks of the contents its first part carries; and the size its text is evened by. Made when
//! the whole book is read, kept on the device in a folder the app names (`set_index_dir`), and used to open the book again at a
//! place by reading the items around it first (`window_of`).
//!
//! A file a book, named by a hash of its path, plain text: what it holds is read back only when the book's file has the same length
//! and time of change, and the core counts words and reads books as it did (`COUNT_VERSION`, `show_mended`, `show_cut`); else the
//! book is read whole and the index made anew. A file that cannot be read, or holds more than `MAX_ITEMS` items, is passed over.

use super::*;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

/// The folder the indexes are kept in; `None` (the default): none is made or read.
static DIR: RwLock<Option<PathBuf>> = RwLock::new(None);

/// What the first line of an index says, with the version of its form.
const HEAD: &str = "peekel-index 1";

/// The most items of a spine an index holds (an EPUB's limits are larger; a book of more is read whole).
const MAX_ITEMS: usize = 100_000;

/// The largest index file read.
const MAX_BYTES: u64 = 8 * 1024 * 1024;

/// The most index files kept: past it, the oldest are let go when one is made.
const KEEP_FILES: usize = 1000;

#[cfg(test)]
thread_local! {
    /// A test's own folder, for its thread only: the folder set for all would be met by every test that opens a book.
    static TEST_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Makes `dir` the folder of indexes for this thread's own reading: for tests.
#[cfg(test)]
pub(crate) fn set_dir_for_thread(dir: Option<PathBuf>) {
    TEST_DIR.with(|d| *d.borrow_mut() = dir);
}

/// The folder of the indexes, if one is set.
fn dir() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(dir) = TEST_DIR.with(|d| d.borrow().clone()) {
        return Some(dir);
    }
    DIR.read().ok().and_then(|d| d.clone())
}

/// Sets the folder the indexes of books are kept in (the app's cache folder); `None` keeps none.
pub fn set_index_dir(dir: Option<PathBuf>) {
    if let Ok(mut slot) = DIR.write() {
        *slot = dir;
    }
}

/// One item of a spine as the index has it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Item {
    /// The words it gives (`words_in`).
    pub(crate) words: usize,
    /// The parts it makes (`parts`): one for each new page it begins with text after it.
    pub(crate) parts: usize,
    /// The marks of the contents its first part carries from the items before it (`Part::carried`).
    pub(crate) carried: Vec<(usize, String)>,
}

/// The index of a book (see the module).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Index {
    pub(crate) items: Vec<Item>,
    /// The size its text is evened by (`body_scale`).
    pub(crate) scale: f32,
}

/// The index of a book read whole: `blocks` its blocks (before `settle_links`), `starts` the block each item of its spine begins at.
pub(crate) fn index_of(blocks: &[Block], starts: &[usize]) -> Index {
    let all = parts(blocks);
    let mut items: Vec<Item> = Vec::with_capacity(starts.len());
    for (k, &start) in starts.iter().enumerate() {
        let end = starts.get(k + 1).copied().unwrap_or(blocks.len()).max(start);
        let mine: Vec<&Part> = all
            .iter()
            .filter(|p| p.blocks.start >= start && p.blocks.start < end)
            .collect();
        items.push(Item {
            words: words_in(blocks.get(start..end).unwrap_or_default()),
            parts: mine.len(),
            carried: mine.first().map(|p| p.carried.clone()).unwrap_or_default(),
        });
    }
    Index {
        items,
        scale: body_scale(blocks),
    }
}

/// What an index is kept against: the book's file (its length and time of change), and how the core reads it.
fn stamp(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    let changed = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some(format!(
        "{} {} {} {} {}",
        meta.len(),
        changed,
        crate::reading::COUNT_VERSION,
        u8::from(show_mended()),
        u8::from(show_cut())
    ))
}

/// The file of the index of `path` in `dir`: a hash of the path (FNV-1a, the same on every run).
fn file_of(dir: &Path, path: &Path) -> PathBuf {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in path.to_string_lossy().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    dir.join(format!("{hash:016x}.index"))
}

/// A title written on one line: tabs, line ends and backslashes escaped.
fn escaped(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// The index written out: its head, the stamp, the path, the scale, then a line an item (words, parts, then each mark carried as
/// its depth and title).
fn written(index: &Index, stamp: &str, path: &Path) -> String {
    let mut out = format!(
        "{HEAD}\n{stamp}\n{}\n{:08x}\n",
        escaped(&path.to_string_lossy()),
        index.scale.to_bits()
    );
    for item in &index.items {
        out.push_str(&format!("{}\t{}", item.words, item.parts));
        for (depth, title) in &item.carried {
            out.push_str(&format!("\t{depth}\t{}", escaped(title)));
        }
        out.push('\n');
    }
    out
}

/// The index of `text`, if it is one for `path` with this `stamp`.
fn read_back(text: &str, stamp: &str, path: &Path) -> Option<Index> {
    let mut lines = text.split('\n');
    if lines.next()? != HEAD || lines.next()? != stamp || unescaped(lines.next()?) != path.to_string_lossy() {
        return None;
    }
    let scale = f32::from_bits(u32::from_str_radix(lines.next()?, 16).ok()?);
    if !scale.is_finite() {
        return None;
    }
    let mut items = Vec::new();
    for line in lines.filter(|l| !l.is_empty()) {
        if items.len() >= MAX_ITEMS {
            return None;
        }
        let mut fields = line.split('\t');
        let words = fields.next()?.parse().ok()?;
        let parts = fields.next()?.parse().ok()?;
        let mut carried = Vec::new();
        while let Some(depth) = fields.next() {
            carried.push((depth.parse().ok()?, unescaped(fields.next()?)));
        }
        items.push(Item { words, parts, carried });
    }
    Some(Index { items, scale })
}

/// Keeps the index of the book at `path` in the folder set (`set_index_dir`); nothing when none is, or it cannot be written.
pub(crate) fn save(path: &Path, index: &Index) {
    let Some(dir) = dir() else {
        return;
    };
    if index.items.len() > MAX_ITEMS {
        return;
    }
    let Some(stamp) = stamp(path) else {
        return;
    };
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let file = file_of(&dir, path);
    // written aside and moved in, so that a reader never meets half a file
    let aside = file.with_extension("new");
    if std::fs::write(&aside, written(index, &stamp, path)).is_ok() && std::fs::rename(&aside, &file).is_err() {
        let _ = std::fs::remove_file(&aside);
    }
    let_old_go(&dir);
}

/// The oldest index files let go, past `KEEP_FILES`.
fn let_old_go(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "index"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if files.len() <= KEEP_FILES {
        return;
    }
    files.sort();
    for (_, file) in &files[..files.len() - KEEP_FILES] {
        let _ = std::fs::remove_file(file);
    }
}

/// The index of the book at `path`, if one is kept and still holds for it.
pub(crate) fn load(path: &Path) -> Option<Index> {
    let dir = dir()?;
    let file = file_of(&dir, path);
    if std::fs::metadata(&file).ok()?.len() > MAX_BYTES {
        return None;
    }
    let text = std::fs::read_to_string(&file).ok()?;
    read_back(&text, &stamp(path)?, path)
}

/// Where a place is by an index: the items to read first (the one the place's word is in, and the next), the words and parts
/// before them, and the words and parts of the whole book.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Window {
    pub(crate) items: std::ops::Range<usize>,
    pub(crate) words_before: usize,
    pub(crate) parts_before: usize,
    pub(crate) words: usize,
    pub(crate) parts: usize,
}

/// The window of `index` for the word `place`; `None` when the place is in the first item (the start is read for it) or past the
/// book.
pub(crate) fn window_of(index: &Index, place: usize) -> Option<Window> {
    let (mut words, mut parts) = (0usize, 0usize);
    let mut found = None;
    for (k, item) in index.items.iter().enumerate() {
        if found.is_none() && item.parts > 0 && place >= words && place < words + item.words.max(1) {
            found = Some((k, words, parts));
        }
        words += item.words;
        parts += item.parts;
    }
    let (first, words_before, parts_before) = found?;
    if first == 0 || parts_before == 0 {
        return None;
    }
    Some(Window {
        items: first..(first + 2).min(index.items.len()),
        words_before,
        parts_before,
        words,
        parts,
    })
}

#[cfg(test)]
#[allow(clippy::expect_used)] // a test that cannot make its fixture should stop at once
mod tests {
    use super::*;

    fn item(words: usize, parts: usize, carried: &[(usize, &str)]) -> Item {
        Item {
            words,
            parts,
            carried: carried.iter().map(|(d, t)| (*d, (*t).to_string())).collect(),
        }
    }

    #[test]
    fn an_index_is_read_back_only_for_its_book_as_it_was() {
        let index = Index {
            items: vec![
                item(0, 1, &[]),
                item(120, 2, &[(0, "One\tand\ttabs\\"), (1, "Two\nlines")]),
                item(0, 0, &[]),
                item(40, 1, &[(2, "")]),
            ],
            scale: 1.25,
        };
        let path = Path::new("C:/books/a book.epub");
        let text = written(&index, "10 20 4 0 0", path);
        assert_eq!(read_back(&text, "10 20 4 0 0", path), Some(index.clone()));
        // another file, another count of words, another book: none
        assert_eq!(read_back(&text, "11 20 4 0 0", path), None);
        assert_eq!(read_back(&text, "10 20 5 0 0", path), None);
        assert_eq!(read_back(&text, "10 20 4 0 0", Path::new("C:/books/other.epub")), None);
        assert_eq!(read_back("rubbish", "10 20 4 0 0", path), None);
        assert_eq!(read_back(&text.replace("120\t2", "x\t2"), "10 20 4 0 0", path), None);
    }

    #[test]
    fn a_place_is_found_in_the_item_its_word_is_in_and_the_next_read_with_it() {
        let index = Index {
            items: vec![
                item(10, 1, &[]),
                item(100, 2, &[]),
                item(0, 0, &[]),
                item(50, 1, &[]),
                item(30, 1, &[]),
            ],
            scale: 1.0,
        };
        // in the first item: the start is read for it
        assert_eq!(window_of(&index, 5), None);
        let at = window_of(&index, 10).expect("a window");
        assert_eq!((at.items, at.words_before, at.parts_before), (1..3, 10, 1));
        assert_eq!((at.words, at.parts), (190, 5));
        // an item of no parts is passed over for the next
        let at = window_of(&index, 115).expect("a window");
        assert_eq!((at.items, at.words_before, at.parts_before), (3..5, 110, 3));
        // the last item: alone
        assert_eq!(window_of(&index, 170).map(|a| a.items), Some(4..5));
        assert_eq!(window_of(&index, 500), None);
    }
}
