//! A book laid out and kept: its parts laid out one by one as it is read, the layouts kept in memory, the pages shown, a place
//! found again.

#[allow(unused_imports)]
use super::*;

/// Lays `blocks` out into pages at the book's own size of text; stops after `limit` pages (the first page alone for a quick view).
pub fn lay_out(blocks: &[Block], limit: usize) -> Laid {
    lay_out_at(blocks, limit, 100)
}

/// The same with the text at `percent` of its size (`set_text_size`).
pub fn lay_out_at(blocks: &[Block], limit: usize, percent: u32) -> Laid {
    lay_out_on(blocks, limit, percent, PAGE)
}

/// The same on a page of `page` points at the book's own size of text (`page_for`), made smaller for a larger text as `PAGE` is.
///
/// The book is laid out part by part (`parts`: each starts a page, so its pages do not depend on those before it), and the parts are
/// put together (`joined`): the same pages as one pass over the whole book, and what lets a part be laid out alone first (`Growing`).
pub fn lay_out_on(blocks: &[Block], limit: usize, percent: u32, page: (f32, f32)) -> Laid {
    lay_out_with(blocks, limit, (percent, page, look()))
}

/// The same with whether blocks of code are drawn on a backdrop given (that of the key a book is kept by).
pub(super) fn lay_out_with(blocks: &[Block], limit: usize, (percent, page, look): (u32, (f32, f32), Look)) -> Laid {
    let limit = limit.min(MAX_PAGES);
    let factor = size_factor(blocks, look);
    let mut laid = Vec::new();
    let mut pages = 0;
    for part in parts(blocks) {
        if pages >= limit {
            break;
        }
        let one = lay_out_part(blocks, &part, limit - pages, (percent, page, look), factor);
        pages += one.pages.len();
        laid.push(one);
    }
    joined(laid, words_in(blocks), percent, page)
}

/// A part of a book: its blocks (those after a `Block::NewPage`, up to the next), the marks of the contents that wait for its first
/// page (those at the end of the part before, which lead to what is laid out next), and the place it starts at.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Part {
    pub(super) blocks: std::ops::Range<usize>,
    pub(super) carried: Vec<(usize, String)>,
    pub(super) first_word: usize,
}

/// The parts of a book, in order; a stretch with nothing but marks gives none (its marks wait for the next part).
pub(crate) fn parts(blocks: &[Block]) -> Vec<Part> {
    let mut parts = Vec::new();
    let (mut carried, mut words) = (Vec::new(), 0usize);
    let mut close = |range: std::ops::Range<usize>, carried: &mut Vec<(usize, String)>, words: &mut usize| {
        let mut end = range.end;
        while end > range.start && matches!(blocks[end - 1], Block::Mark { .. } | Block::Anchor { .. }) {
            end -= 1;
        }
        let trailing: Vec<(usize, String)> = blocks[end..range.end]
            .iter()
            .filter_map(|b| match b {
                Block::Mark { depth, title } => Some((*depth, title.clone())),
                _ => None,
            })
            .collect();
        if end > range.start {
            parts.push(Part {
                blocks: range.start..end,
                carried: std::mem::take(carried),
                first_word: *words,
            });
            *words += words_in(&blocks[range.start..end]);
        }
        carried.extend(trailing);
    };
    let mut start = 0;
    for (i, block) in blocks.iter().enumerate() {
        if matches!(block, Block::NewPage) {
            close(start..i, &mut carried, &mut words);
            start = i + 1;
        }
    }
    close(start..blocks.len(), &mut carried, &mut words);
    parts
}

/// One part laid out alone, on pages of its own counted from 0, its words counted from the place it starts at; at most `limit` pages.
pub(super) fn lay_out_part(
    blocks: &[Block],
    part: &Part,
    limit: usize,
    (percent, page, look): (u32, (f32, f32), Look),
    factor: f32,
) -> Laid {
    let k = percent.clamp(TEXT_SIZES.0, TEXT_SIZES.1) as f32 / 100.0;
    let mut builder = Builder {
        pages: Vec::new(),
        page: LaidPage {
            page: Page::new(page.0 / k, page.1 / k),
            words: Vec::new(),
            numbers: Vec::new(),
            starts: Vec::new(),
            text: String::new(),
            place: part.first_word,
            numbered: true,
            formulas: Vec::new(),
            links: Vec::new(),
        },
        y: MARGIN_TOP / k,
        contents: Vec::new(),
        pending: part.carried.clone(),
        cover: false,
        limit: limit.min(MAX_PAGES),
        width: page.0 / k,
        height: page.1 / k,
        side: MARGIN_SIDE / k,
        top: MARGIN_TOP / k,
        foot: MARGIN_BOTTOM / k,
        words: part.first_word,
        backdrop: look.backdrop,
        justify: look.justify,
        pictures: look.pictures,
        floats: Vec::new(),
        excluded: Vec::new(),
        mark: look.mark,
        factor,
        after_table: None,
        broke_at: (0, MARGIN_TOP / k),
        starting: false,
        page_pixels: 0,
        code: None,
        backdrop_box: None,
        follow: SIZE * LEADING * 2.0,
        margin: 0.0,
        negative: 0.0,
        boxes: Vec::new(),
        framed: Vec::new(),
        after_keep: false,
        in_cell: false,
        tallest: f32::MAX,
        frames: Vec::new(),
    };
    let part_blocks = blocks.get(part.blocks.clone()).unwrap_or_default();
    // the part as a box tree (`boxes`), walked box by box
    builder.lay_out_nodes(&crate::boxes::tree_of(part_blocks), part_blocks);
    if !builder.full() {
        builder.new_page();
    }
    Laid {
        pages: builder.pages,
        contents: builder.contents,
        size: (builder.width, builder.height),
        foot: builder.foot,
        parts: vec![0],
        links: Links::default(),
    }
}

/// The parts laid out put together into the book: their pages in order, the pages of the contents counted in the book; a book with no
/// page has one blank page, at the place of its end (`words`).
pub(super) fn joined(parts: Vec<Laid>, words: usize, percent: u32, page: (f32, f32)) -> Laid {
    let k = percent.clamp(TEXT_SIZES.0, TEXT_SIZES.1) as f32 / 100.0;
    let mut book = Laid {
        pages: Vec::new(),
        contents: Vec::new(),
        size: (page.0 / k, page.1 / k),
        foot: MARGIN_BOTTOM / k,
        parts: Vec::new(),
        links: Links::default(),
    };
    for part in parts {
        let base = book.pages.len();
        book.parts.push(base);
        book.contents.extend(part.contents.into_iter().map(|item| ContentsItem {
            page: item.page.map(|p| p + base),
            ..item
        }));
        book.pages.extend(part.pages);
    }
    book.pages.truncate(MAX_PAGES);
    if book.pages.is_empty() {
        book.pages.push(LaidPage {
            page: Page::new(book.size.0, book.size.1),
            words: Vec::new(),
            numbers: Vec::new(),
            starts: Vec::new(),
            text: String::new(),
            place: words,
            numbered: false,
            formulas: Vec::new(),
            links: Vec::new(),
        });
    }
    book
}

/// Page `index` of `laid` as it is drawn: with its number (`number`, from 0) at its foot when it has one, small and grey.
pub(super) fn drawn(laid: &Laid, index: usize, number: Option<usize>) -> Result<Page, DecodeError> {
    let page = laid
        .pages
        .get(index)
        .ok_or_else(|| unreadable("the book has no pages"))?;
    let mut drawn = page.page.clone();
    if let Some(number) = number.filter(|_| page.numbered) {
        let number = (number + 1).to_string();
        let font = Font {
            size: SIZE * 0.8,
            colour: GREY,
            family: Some(SERIF.to_string()),
            ..Font::default()
        };
        let w = width(&number, &font);
        drawn.text((laid.size.0 - w) / 2.0, laid.size.1 - laid.foot / 2.0, &number, &font);
    }
    Ok(drawn)
}

/// The books laid out last, by their file (its path, size and time of change), the size of the text and the shape of the page: the
/// viewer asks for the pages one by one, the text and the contents, and the laying out of a long book takes a while (25 s for a book
/// of 1562 pages on a tablet, Peekel TV, #235). More than one is kept, so that a cover drawn at another shape, or a step of the text
/// size and back, does not throw away the book being read: the last `KEEP_LAID`, the newest first, as long as they weigh no more
/// than `KEEP_LAID_BYTES` together (`Laid::weight`); the newest is kept whatever it weighs.
pub(super) type Key = (PathBuf, u64, Option<SystemTime>, u32, Option<(u32, u32)>, Look);
pub(super) static LAID: Mutex<Vec<(Key, Arc<Laid>, usize)>> = Mutex::new(Vec::new());
pub(super) const KEEP_LAID: usize = 3;
pub(super) const KEEP_LAID_BYTES: usize = 256 * 1024 * 1024;

/// Keeps `laid` as the newest layout, dropping the oldest ones past the limits.
pub(super) fn keep(key: Key, laid: &Arc<Laid>) {
    let weight = laid.weight();
    let Ok(mut kept) = LAID.lock() else {
        return;
    };
    kept.retain(|(k, _, _)| *k != key);
    kept.insert(0, (key, Arc::clone(laid), weight));
    let mut total = 0;
    let mut count = 0;
    kept.retain(|(_, _, w)| {
        total += w;
        count += 1;
        count == 1 || (count <= KEEP_LAID && total <= KEEP_LAID_BYTES)
    });
}

/// Lets go of the layouts kept (`laid`): for a reader told that memory is low, or before it tries a page again after "out of memory"
/// (Peekel TV, #235). A layout still in use by a caller lives until it is dropped there; the next page asked for lays its book out anew.
pub fn forget_laid() {
    if let Ok(mut kept) = LAID.lock() {
        kept.clear();
    }
    if let Ok(mut growing) = GROWING.lock() {
        *growing = None;
    }
    crate::page::forget_decoded();
}

/// A book being laid out part by part (`open_at`): its blocks, its parts, and those laid out so far. One book at a time, the one
/// opened last; `laid` lays out the rest of it and keeps it whole as any other.
pub(super) struct Growing {
    pub(super) key: Key,
    pub(super) blocks: Arc<Vec<Block>>,
    pub(super) parts: Vec<Part>,
    pub(super) laid: Vec<Option<Arc<Laid>>>,
    pub(super) words: usize,
    /// What the sizes of its paragraphs are multiplied by (`size_factor`).
    pub(super) factor: f32,
    /// Its blocks are all of it; `false` while only its start, or the items around a place (`index::Window`), are read and the rest
    /// is being read on a thread (`book_of`): a part asked outside `known` then waits for the rest (`wait_complete`).
    pub(super) complete: bool,
    /// The parts that can be laid out before the rest is read: those of its start, or of the window, all others standing in for
    /// parts not yet read (`Part::blocks` empty).
    pub(super) known: std::ops::Range<usize>,
    /// The number of its parts when the index tells them before the rest is read (a window); `None` for a start, which counts one
    /// more while its rest is read.
    pub(super) total: Option<usize>,
}
pub(super) static GROWING: Mutex<Option<Growing>> = Mutex::new(None);
/// Told when the growing book's rest is read (`complete_growing`).
pub(super) static GROWN: std::sync::Condvar = std::sync::Condvar::new();

/// The longest the layout waits for the rest of a book being read before it reads it itself.
const WAIT_FOR_REST: std::time::Duration = std::time::Duration::from_secs(120);

/// Waits until the growing book of `key` is all read (or is no longer the one growing); `false` when it was not in `WAIT_FOR_REST`.
pub(super) fn wait_complete(key: &Key) -> bool {
    let Ok(mut growing) = GROWING.lock() else {
        return false;
    };
    let started = std::time::Instant::now();
    while growing.as_ref().is_some_and(|g| g.key == *key && !g.complete) {
        let left = WAIT_FOR_REST.saturating_sub(started.elapsed());
        if left.is_zero() {
            return false;
        }
        match GROWN.wait_timeout(growing, left) {
            Ok((next, _)) => growing = next,
            Err(_) => return false,
        }
    }
    true
}

/// The rest of the growing book of `key` read: all its blocks (`whole`), its parts made of them, those laid out from its start laid
/// out again when asked (a link into a part not read then may be a note now: `settle_links`). A book whose rest could not be read
/// keeps its start, so that what was shown stays.
pub(super) fn complete_growing(key: &Key, whole: Result<Vec<Block>, DecodeError>) {
    if let Ok(mut growing) = GROWING.lock()
        && let Some(g) = growing.as_mut().filter(|g| g.key == *key && !g.complete)
    {
        if let Ok(blocks) = whole {
            let parts = parts(&blocks);
            g.words = words_in(&blocks);
            g.laid = vec![None; parts.len()];
            g.known = 0..parts.len();
            g.parts = parts;
            g.blocks = Arc::new(blocks);
        }
        g.complete = true;
    }
    GROWN.notify_all();
}

/// A page of a book whose text flows, named by its part and its page in the part: what `open_at` and `turn_to` give, valid while the
/// size of the text and the shape of the page stay (else the reader opens the book again at the place it keeps).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spot {
    pub(super) part: usize,
    /// The page in the part; `usize::MAX`, its last.
    pub(super) page: usize,
}

/// A page drawn for a reader that opens a book at its place before the whole of it is laid out (Peekel TV, #235, item 5.1).
#[derive(Debug)]
pub struct Shown {
    pub image: RgbaImage,
    /// Where the page starts in the text (`place_of`): what the reader keeps to open the book there again.
    pub place: usize,
    pub spot: Spot,
    /// The pages before and after it; `None` at the start and the end of the book.
    pub previous: Option<Spot>,
    pub next: Option<Spot>,
    /// Its number in the book from 0, and the number of pages, once the parts they need are laid out.
    pub number: Option<usize>,
    pub count: Option<usize>,
}

/// A book as far as it is laid out: whole (kept), or growing.
pub(super) enum Book {
    Whole(Arc<Laid>),
    Growing,
}

/// The book at `path` for `open_at` and `turn_to`: the whole layout when it is kept, else the growing one (read now when it is not
/// the one growing).
pub(super) fn book_of<F>(
    path: &Path,
    read: F,
    (start, window): (
        Option<crate::decode::ReadStart>,
        Option<(crate::decode::ReadWindow, usize)>,
    ),
) -> Result<(Key, Book), DecodeError>
where
    F: FnOnce(&Path) -> Result<Vec<Block>, DecodeError> + Send + Clone + 'static,
{
    let key = key(path)?;
    if let Some(laid) = cached(&key) {
        return Ok((key, Book::Whole(laid)));
    }
    if GROWING
        .lock()
        .ok()
        .is_some_and(|g| g.as_ref().is_some_and(|g| g.key == key))
    {
        return Ok((key, Book::Growing));
    }
    // a book opened again at a place inside it, its index kept: the items around the place read and shown first
    if let Some((read_window, place)) = window
        && let Some(index) = super::index::load(path)
        && let Some(at) = super::index::window_of(&index, place)
        && let Ok(blocks) = crate::guard::draw_on_thread("book", "the book could not be read", || {
            read_window(path, at.items.clone())
        })
    {
        let growing = window_growing(&key, blocks, &index, &at);
        if let Ok(mut slot) = GROWING.lock() {
            *slot = Some(growing);
        }
        read_rest(&key, path, read);
        return Ok((key, Book::Growing));
    }
    // a book opened at its start (`start`): its start read and shown, the rest read on a thread of its own after it
    let (blocks, read, complete) = match start {
        Some(start) => {
            let (blocks, complete) =
                crate::guard::draw_on_thread("book", "the book could not be read", || start(path))?;
            (blocks, (!complete).then_some(read), complete)
        }
        None => (
            crate::guard::draw_on_thread("book", "the book could not be read", || read(path))?,
            None,
            true,
        ),
    };
    let mut parts = parts(&blocks);
    if !complete {
        // its last part may go on in the items not read
        parts.pop();
    }
    let growing = Growing {
        key: key.clone(),
        words: words_in(&blocks),
        factor: size_factor(&blocks, key.5),
        blocks: Arc::new(blocks),
        laid: vec![None; parts.len()],
        known: 0..parts.len(),
        parts,
        complete,
        total: None,
    };
    if let Ok(mut slot) = GROWING.lock() {
        *slot = Some(growing);
    }
    if let Some(read) = read {
        read_rest(&key, path, read);
    }
    Ok((key, Book::Growing))
}

/// The whole book read on a thread of its own and put into the growing book (`complete_growing`); read now when no thread can be
/// had.
fn read_rest<F>(key: &Key, path: &Path, read: F)
where
    F: FnOnce(&Path) -> Result<Vec<Block>, DecodeError> + Send + Clone + 'static,
{
    let (rest_key, rest_path, rest_read) = (key.clone(), path.to_path_buf(), read.clone());
    let spawned = crate::guard::spawn_large("book rest", move || {
        complete_growing(&rest_key, crate::guard::in_background(|| rest_read(&rest_path)));
    });
    if spawned.is_err() {
        complete_growing(
            key,
            crate::guard::draw_on_thread("book", "the book could not be read", || read(path)),
        );
    }
}

/// The growing book of the items `at` names (`blocks`, read alone), numbered by `index` as the whole book is: the parts before and
/// after them stand in until the rest is read, with the words before each, so that a place and a `Spot` are those of the whole.
fn window_growing(key: &Key, blocks: Vec<Block>, index: &super::index::Index, at: &super::index::Window) -> Growing {
    let mut mine = parts(&blocks);
    if let (Some(first), Some(item)) = (mine.first_mut(), index.items.get(at.items.start)) {
        // the marks the parts before leave for it, which the window does not hold
        first.carried = item.carried.clone();
    }
    for part in &mut mine {
        part.first_word += at.words_before;
    }
    let after = at.words_before + words_in(&blocks);
    let standing = |first_word: usize| Part {
        blocks: 0..0,
        carried: Vec::new(),
        first_word,
    };
    let known = at.parts_before..at.parts_before + mine.len();
    // those before it start at the book's start, so that a place is found in the window's first part, not in one standing before it
    let mut all: Vec<Part> = (0..at.parts_before).map(|_| standing(0)).collect();
    all.extend(mine);
    while all.len() < at.parts.max(known.end) {
        all.push(standing(after));
    }
    let scale = if key.5.normalize {
        1.0 / index.scale.clamp(0.5, 2.0)
    } else {
        1.0
    };
    Growing {
        key: key.clone(),
        words: at.words,
        factor: scale,
        blocks: Arc::new(blocks),
        laid: vec![None; all.len()],
        parts: all,
        complete: false,
        known,
        total: Some(at.parts),
    }
}

/// Part `part` of the growing book of `key`, laid out now when it is not yet; `None` when that book is no longer the one growing
/// (laid out whole meanwhile, or another opened) or has no such part.
pub(super) fn growing_part(key: &Key, part: usize) -> Result<Option<Arc<Laid>>, DecodeError> {
    // a part past its start, while its rest is read: that read first
    let past_start = GROWING.lock().ok().is_some_and(|g| {
        g.as_ref()
            .is_some_and(|g| g.key == *key && !g.complete && !g.known.contains(&part))
    });
    if past_start {
        wait_complete(key);
    }
    let (blocks, which, factor) = {
        let Ok(growing) = GROWING.lock() else {
            return Ok(None);
        };
        let Some(g) = growing.as_ref().filter(|g| g.key == *key) else {
            return Ok(None);
        };
        let Some(which) = g.parts.get(part) else {
            return Ok(None);
        };
        if let Some(Some(laid)) = g.laid.get(part) {
            return Ok(Some(Arc::clone(laid)));
        }
        (Arc::clone(&g.blocks), which.clone(), g.factor)
    };
    let (percent, page) = (key.3, page_for(key.4));
    let laid = crate::guard::draw_on_thread("book", "the book could not be laid out", || {
        Ok(Arc::new(lay_out_part(
            &blocks,
            &which,
            MAX_PAGES,
            (percent, page, key.5),
            factor,
        )))
    })?;
    if let Ok(mut growing) = GROWING.lock()
        && let Some(g) = growing.as_mut().filter(|g| g.key == *key)
        && let Some(slot) = g.laid.get_mut(part)
    {
        slot.get_or_insert_with(|| Arc::clone(&laid));
    }
    Ok(Some(laid))
}

/// The layout the pages of a part are in, and their range there.
pub(super) type PartPages = (Arc<Laid>, std::ops::Range<usize>);

/// The pages of part `part` of `book`: the layout they are in and their range there; `None` past the parts.
pub(super) fn part_pages(key: &Key, book: &Book, part: usize) -> Result<Option<PartPages>, DecodeError> {
    match book {
        Book::Whole(laid) => Ok(laid.parts.get(part).map(|&start| {
            let end = laid.parts.get(part + 1).copied().unwrap_or(laid.pages.len());
            (Arc::clone(laid), start..end)
        })),
        Book::Growing => Ok(growing_part(key, part)?.map(|laid| {
            let pages = laid.pages.len();
            (laid, 0..pages)
        })),
    }
}

/// How many parts `book` has.
pub(super) fn part_count(key: &Key, book: &Book) -> usize {
    match book {
        Book::Whole(laid) => laid.parts.len(),
        // one more while its rest is being read: a part asked past its start waits for it (`growing_part`)
        Book::Growing => GROWING
            .lock()
            .ok()
            .and_then(|g| {
                g.as_ref()
                    .filter(|g| g.key == *key)
                    .map(|g| match (g.complete, g.total) {
                        (false, Some(total)) => total,
                        (complete, _) => g.parts.len() + usize::from(!complete),
                    })
            })
            .unwrap_or(0),
    }
}

/// The number of the first page of part `part` in the book and the number of pages, as far as they are known: the pages of the parts
/// before it, of all of them.
pub(super) fn numbers(key: &Key, book: &Book, part: usize) -> (Option<usize>, Option<usize>) {
    match book {
        Book::Whole(laid) => (laid.parts.get(part).copied(), Some(laid.pages.len())),
        Book::Growing => {
            let Ok(growing) = GROWING.lock() else {
                return (None, None);
            };
            let Some(g) = growing.as_ref().filter(|g| g.key == *key) else {
                return (None, None);
            };
            let count = |laid: &[Option<Arc<Laid>>]| {
                laid.iter()
                    .map(|l| l.as_ref().map(|l| l.pages.len()))
                    .sum::<Option<usize>>()
            };
            (
                count(&g.laid[..part.min(g.laid.len())]),
                count(&g.laid).map(|c| c.max(1)),
            )
        }
    }
}

/// The page that `spot` names, found in the parts next to it when its own has no page (a part of marks and space), drawn for the box.
pub(super) fn show(
    key: &Key,
    book: &Book,
    spot: Spot,
    max_width: usize,
    max_height: usize,
) -> Result<Shown, DecodeError> {
    let key = key.clone();
    let parts = part_count(&key, book);
    if parts == 0 {
        // a book with no part: its one blank page, as `laid` gives it
        let laid = Arc::new(joined(Vec::new(), 0, key.3, page_for(key.4)));
        return shown_page(
            &laid,
            0,
            Spot { part: 0, page: 0 },
            None,
            None,
            (None, Some(1)),
            (max_width, max_height),
        );
    }
    // a spot past the end is the last page; a part with no page passes on to the next (or, for its last page, the one before)
    let mut part = spot.part.min(parts - 1);
    let mut last = spot.page == usize::MAX || spot.part >= parts;
    let mut index = spot.page;
    loop {
        let (laid, range) =
            part_pages(&key, book, part)?.ok_or_else(|| unreadable("the book could not be laid out"))?;
        if !range.is_empty() {
            let local = if last {
                range.len() - 1
            } else {
                index.min(range.len() - 1)
            };
            let previous = if local > 0 {
                Some(Spot { part, page: local - 1 })
            } else {
                (part > 0).then(|| Spot {
                    part: part - 1,
                    page: usize::MAX,
                })
            };
            let next = if local + 1 < range.len() {
                Some(Spot { part, page: local + 1 })
            } else {
                (part + 1 < parts).then_some(Spot {
                    part: part + 1,
                    page: 0,
                })
            };
            let (first, count) = numbers(&key, book, part);
            return shown_page(
                &laid,
                range.start + local,
                Spot { part, page: local },
                previous,
                next,
                (first.map(|f| f + local), count),
                (max_width, max_height),
            );
        }
        match (last, part) {
            (true, 0) => {
                last = false;
                index = 0;
            }
            (true, _) => part -= 1,
            (false, p) if p + 1 < parts => {
                part += 1;
                index = 0;
            }
            (false, _) => {
                last = true;
                if part == 0 {
                    let laid = Arc::new(joined(Vec::new(), 0, key.3, page_for(key.4)));
                    return shown_page(
                        &laid,
                        0,
                        Spot { part: 0, page: 0 },
                        None,
                        None,
                        (None, Some(1)),
                        (max_width, max_height),
                    );
                }
                part -= 1;
            }
        }
    }
}

pub(super) fn shown_page(
    laid: &Laid,
    index: usize,
    spot: Spot,
    previous: Option<Spot>,
    next: Option<Spot>,
    (number, count): (Option<usize>, Option<usize>),
    (max_width, max_height): (usize, usize),
) -> Result<Shown, DecodeError> {
    let page = laid
        .pages
        .get(index)
        .ok_or_else(|| unreadable("the book has no pages"))?;
    Ok(Shown {
        image: drawn(laid, index, number)?.render_within(max_width, max_height)?,
        place: page.place,
        spot,
        previous,
        next,
        number,
        count,
    })
}

/// The page of the book at `path` that place `place` (`place_of`, kept by the reader) is on, drawn for the box `max_width` x
/// `max_height`, laying out only the part of the book it is in when the book is not laid out yet (a chapter: what follows a
/// `Block::NewPage`); the other parts are laid out when they are turned to, or all of them by anything that needs the whole book
/// (`laid`: the number of pages, the contents, a search), which a reader may call on a thread of its own meanwhile. A place past the
/// end is the last page.
pub fn open_at<F>(
    path: &Path,
    (read, start, window): (F, Option<crate::decode::ReadStart>, Option<crate::decode::ReadWindow>),
    place: usize,
    max_width: usize,
    max_height: usize,
) -> Result<Shown, DecodeError>
where
    F: FnOnce(&Path) -> Result<Vec<Block>, DecodeError> + Send + Clone + 'static,
{
    let window = window.map(|w| (w, place)).filter(|_| place > 0);
    let (key, book) = book_of(path, read, (start, window))?;
    let spot = match &book {
        Book::Whole(laid) => {
            let index = page_at(laid, place);
            let part = laid.parts.partition_point(|&start| start <= index).saturating_sub(1);
            Spot {
                part,
                page: index - laid.parts.get(part).copied().unwrap_or(0),
            }
        }
        Book::Growing => {
            let firsts: Vec<usize> = GROWING
                .lock()
                .ok()
                .and_then(|g| {
                    g.as_ref()
                        .filter(|g| g.key == key)
                        .map(|g| g.parts.iter().map(|p| p.first_word).collect())
                })
                .unwrap_or_default();
            // the first part that starts there (a part of a picture comes before the text that follows it), else the last before
            let first = firsts.partition_point(|&w| w < place);
            let part = match firsts.get(first) {
                Some(&w) if w == place => first,
                _ => first.saturating_sub(1),
            };
            match part_pages(&key, &book, part)? {
                Some((laid, range)) => {
                    let pages = &laid.pages[range];
                    let first = pages.partition_point(|p| p.place < place);
                    let page = match pages.get(first) {
                        Some(p) if p.place == place => first,
                        _ => first.saturating_sub(1),
                    };
                    Spot { part, page }
                }
                None => Spot { part, page: 0 },
            }
        }
    };
    show(&key, &book, spot, max_width, max_height)
}

/// The page `spot` names (the `previous` or `next` of a page shown), drawn for the box; see [`open_at`].
pub fn turn_to<F>(path: &Path, read: F, spot: Spot, max_width: usize, max_height: usize) -> Result<Shown, DecodeError>
where
    F: FnOnce(&Path) -> Result<Vec<Block>, DecodeError> + Send + Clone + 'static,
{
    let (key, book) = book_of(path, read, (None, None))?;
    show(&key, &book, spot, max_width, max_height)
}

/// The rest of the growing book of `key` laid out and put together with what is laid out of it; `None` when it is not the one growing.
pub(super) fn finish_growing(key: &Key) -> Result<Option<Laid>, DecodeError> {
    // all of it read first
    if !wait_complete(key) {
        return Ok(None);
    }
    let parts = {
        let Ok(growing) = GROWING.lock() else {
            return Ok(None);
        };
        match growing.as_ref().filter(|g| g.key == *key) {
            Some(g) => g.parts.len(),
            None => return Ok(None),
        }
    };
    let mut pages = 0usize;
    for part in 0..parts {
        if pages >= MAX_PAGES {
            break;
        }
        match growing_part(key, part)? {
            Some(one) => pages += one.pages.len(),
            None => return Ok(None),
        }
    }
    // taken out, so that each part is moved into the whole and not copied (unless a page of it is being drawn just now)
    let growing = GROWING.lock().ok().and_then(|mut g| {
        if g.as_ref().is_some_and(|g| g.key == *key) {
            g.take()
        } else {
            None
        }
    });
    let Some(growing) = growing else {
        return Ok(None);
    };
    let laid: Vec<Laid> = growing.laid.into_iter().flatten().map(Arc::unwrap_or_clone).collect();
    let mut book = joined(laid, growing.words, key.3, page_for(key.4));
    book.links = Links::of(&growing.blocks);
    Ok(Some(book))
}

pub(super) fn key(path: &Path) -> Result<Key, DecodeError> {
    let meta = std::fs::metadata(path).map_err(unreadable)?;
    Ok((
        path.to_path_buf(),
        meta.len(),
        meta.modified().ok(),
        text_size(),
        page_shape(),
        look(),
    ))
}

/// The layout kept for this key, made the newest.
pub(super) fn cached(key: &Key) -> Option<Arc<Laid>> {
    let mut kept = LAID.lock().ok()?;
    let index = kept.iter().position(|(k, _, _)| k == key)?;
    let entry = kept.remove(index);
    let laid = Arc::clone(&entry.1);
    kept.insert(0, entry);
    Some(laid)
}

/// The book at `path` laid out whole, read by `read` (the reader of its format) when it is not the one laid out last. On a thread with
/// a large stack, so that a file made to hurt is an error and not the end of the caller.
pub fn laid<F>(path: &Path, read: F) -> Result<Arc<Laid>, DecodeError>
where
    F: FnOnce(&Path) -> Result<Vec<Block>, DecodeError> + Send,
{
    let key = key(path)?;
    if let Some(laid) = cached(&key) {
        return Ok(laid);
    }
    // the book opened at its place (`open_at`): what is laid out of it is used, the rest laid out now
    if let Some(laid) = finish_growing(&key)? {
        let laid = Arc::new(laid);
        keep(key, &laid);
        return Ok(laid);
    }
    let (percent, page) = (key.3, page_for(key.4));
    let laid = crate::guard::draw_on_thread("book", "the book could not be laid out", || {
        let blocks = read(path)?;
        let mut laid = lay_out_with(&blocks, usize::MAX, (percent, page, key.5));
        laid.links = Links::of(&blocks);
        Ok(Arc::new(laid))
    })?;
    keep(key, &laid);
    Ok(laid)
}

/// The first page alone (a quick view): only as much of the book is laid out as that page needs.
pub fn first_page<F>(path: &Path, read: F) -> Result<RgbaImage, DecodeError>
where
    F: FnOnce(&Path) -> Result<Vec<Block>, DecodeError> + Send,
{
    let key = key(path)?;
    if let Some(laid) = cached(&key) {
        return drawn(&laid, 0, Some(0)).map_err(|_| DecodeError::NotAPicture)?.render();
    }
    let (percent, page) = (key.3, page_for(key.4));
    crate::guard::draw_on_thread("book", "the book could not be laid out", || {
        let laid = lay_out_with(&read(path)?, 1, (percent, page, key.5));
        drawn(&laid, 0, Some(0)).map_err(|_| DecodeError::NotAPicture)?.render()
    })
}

/// Page `page` (from 0; past the end, the last) and the number of pages.
pub fn page(laid: &Laid, page: usize) -> Result<(RgbaImage, usize), DecodeError> {
    let count = laid.pages.len();
    Ok((laid_page(laid, page)?.render()?, count))
}

/// As [`page`], but drawn at the size at which it fits the box `max_width` x `max_height` pixels (`Page::render_within`): for a
/// program that shows the page on a screen of its own (Peekel TV), smaller for a column of a TV, larger for an upright phone.
pub fn page_within(
    laid: &Laid,
    page: usize,
    max_width: usize,
    max_height: usize,
) -> Result<(RgbaImage, usize), DecodeError> {
    let count = laid.pages.len();
    Ok((laid_page(laid, page)?.render_within(max_width, max_height)?, count))
}

/// The part `part` of page `page` (x, y, width, height in fractions of the page, 0 to 1; past the end, the last page) drawn alone,
/// exactly `width` x `height` pixels, with the number of pages ([`Page::render_part`]): a reader's loupe, sharp at any size and
/// without the whole page drawn at it.
pub fn page_part(
    laid: &Laid,
    page: usize,
    part: [f64; 4],
    width: u32,
    height: u32,
) -> Result<(RgbaImage, usize), DecodeError> {
    let count = laid.pages.len();
    Ok((laid_page(laid, page)?.render_part(part, width, height)?, count))
}

/// Page `page` of the whole book (past the end, the last) as it is drawn, with its number.
pub(super) fn laid_page(laid: &Laid, page: usize) -> Result<Page, DecodeError> {
    let index = page.min(laid.pages.len().saturating_sub(1));
    drawn(laid, index, Some(index))
}

/// The text of every page, for a search; `None` when the book has no text at all.
pub fn texts(laid: &Laid) -> Option<Vec<String>> {
    let texts: Vec<String> = laid.pages.iter().map(|p| p.text.clone()).collect();
    texts.iter().any(|t| !t.trim().is_empty()).then_some(texts)
}

/// The contents, `None` when the book has none.
pub fn contents(laid: &Laid) -> Option<Vec<ContentsItem>> {
    (!laid.contents.is_empty()).then(|| laid.contents.clone())
}

/// Marks on `image` (page `page` as [`page`] drew it) the words that `needle` is in; how many.
pub fn mark_words(laid: &Laid, page: usize, needle: &str, image: &mut RgbaImage) -> usize {
    laid.pages.get(page).map_or(0, |p| {
        crate::djvu::paint_found(&(locate(&p.words, needle), laid.units()), image)
    })
}

/// The place of page `page` in the book (`LaidPage::place`; past the end, that of the last).
pub fn place_of(laid: &Laid, page: usize) -> usize {
    laid.pages
        .get(page.min(laid.pages.len().saturating_sub(1)))
        .map_or(0, |p| p.place)
}

/// The words of `pages` by their numbers in the book's count, in order, each once and whole: the tail of a word broken at a line's end
/// (the same text as its head) is passed over, the cut pieces of a word wider than a line are joined; the words with no number (a
/// header drawn again, the bar of a row set as a line) are left out. `docs/internal/selection.md`.
pub fn numbered_words(pages: &[LaidPage]) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    let mut last_piece = String::new();
    for page in pages {
        for (word, number) in page.words.iter().zip(&page.numbers) {
            let Some(number) = *number else { continue };
            match out.last_mut() {
                Some((n, text)) if *n == number => {
                    if word.text != last_piece {
                        text.push_str(&word.text);
                    }
                }
                _ => out.push((number, word.text.clone())),
            }
            last_piece.clone_from(&word.text);
        }
    }
    out
}

/// The page that place `place` is on: the first that starts there (a cover, a page of a picture, come before the text that follows
/// them), else the last that starts before it.
pub fn page_at(laid: &Laid, place: usize) -> usize {
    let first = laid.pages.partition_point(|p| p.place < place);
    match laid.pages.get(first) {
        Some(p) if p.place == place => first,
        _ => first.saturating_sub(1),
    }
}

/// The paragraph that word `word` of the book's count is in, as the numbers of its first word and its last (`LaidPage::starts`): it
/// may run over pages. `None` for a number past the book's last word.
pub fn paragraph_at(laid: &Laid, word: usize) -> Option<(usize, usize)> {
    let last = laid
        .pages
        .iter()
        .rev()
        .find_map(|p| p.numbers.iter().rev().find_map(|n| *n))?;
    if word > last {
        return None;
    }
    // the pages that start at or before the word, the last of them the one it is on
    let upto = laid.pages.partition_point(|p| p.place <= word).max(1);
    let first = laid.pages[..upto]
        .iter()
        .rev()
        .find_map(|p| p.starts.iter().rev().find(|&&s| s <= word).copied())
        .unwrap_or(0);
    let end = laid.pages[upto - 1..]
        .iter()
        .find_map(|p| p.starts.iter().find(|&&s| s > word).copied())
        .map_or(last, |next| next - 1);
    Some((first, end))
}
