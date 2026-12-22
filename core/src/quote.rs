//! A stretch of text found again by its quote (`reading::find_quote`, `docs/internal/selection.md`, "A quote found again"): the
//! matching itself, over the words of a book in its order, without the files.
//!
//! The text is compared by its letters and digits only, in lower case: spaces, punctuation, hyphens (a word broken at a line's end),
//! soft hyphens and the marks a formula is set with are left out, so a change of the way words are counted (a formula one word where it
//! was a word a token; a word broken or joined) does not stop a match. The quote's words round it break ties between several places
//! with the same text, then the place nearest to the old one.

/// The most letters of a quote compared ([`fold`]): a longer one is matched by its first and its last letters ([`PIECE`]).
pub(crate) const MAX_QUOTE: usize = 4096;

/// The most letters of the words before and after a quote compared, each side.
pub(crate) const MAX_AROUND: usize = 512;

/// The most places looked at where a quote's text (or a piece of it) stands: a short quote of a common word has many, the words round
/// it and the distance choose among these.
pub(crate) const MAX_HITS: usize = 10_000;

/// The letters of a quote's first and last piece, when its whole text is not found (a word inside it read another way now): its
/// ends found apart, the end after the start, the span between them not much shorter or longer than the quote.
const PIECE: usize = 48;

/// A piece of fewer letters than this is too common to place a quote by.
const MIN_PIECE: usize = 8;

/// `text` as it is compared: its letters and digits in lower case (a ligature as its letters), nothing else.
pub(crate) fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    push_folded(text, &mut out);
    out
}

fn push_folded(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            'ﬀ' => out.push_str("ff"),
            'ﬁ' => out.push_str("fi"),
            'ﬂ' => out.push_str("fl"),
            'ﬃ' => out.push_str("ffi"),
            'ﬄ' => out.push_str("ffl"),
            'ﬅ' | 'ﬆ' => out.push_str("st"),
            c if c.is_alphanumeric() => out.extend(c.to_lowercase()),
            _ => {}
        }
    }
}

/// The words of a book (or of some of its pages) as one text of folded letters, and where each word's letters begin in it.
pub(crate) struct Haystack<K> {
    text: String,
    /// The byte where each word's letters begin in `text` (a word with none begins where the next one does).
    starts: Vec<usize>,
    keys: Vec<K>,
}

impl<K: Copy> Haystack<K> {
    /// The text of `words` (each with its key: its number in the book's count, or its page and number there), in the book's order.
    pub(crate) fn new<'a>(words: impl IntoIterator<Item = (K, &'a str)>) -> Self {
        let mut hay = Haystack {
            text: String::new(),
            starts: Vec::new(),
            keys: Vec::new(),
        };
        for (key, word) in words {
            hay.starts.push(hay.text.len());
            hay.keys.push(key);
            push_folded(word, &mut hay.text);
        }
        hay
    }

    /// The key of the word the letter at byte `at` of the text belongs to.
    fn key_at(&self, at: usize) -> Option<K> {
        let i = self.starts.partition_point(|&s| s <= at).checked_sub(1)?;
        self.keys.get(i).copied()
    }

    /// How many words it has.
    pub(crate) fn len(&self) -> usize {
        self.keys.len()
    }

    /// The bytes of the text of its words from `first` to `last` (indices of the words given to [`Haystack::new`], both in).
    pub(crate) fn window(&self, first: usize, last: usize) -> std::ops::Range<usize> {
        let start = self.starts.get(first).copied().unwrap_or(self.text.len());
        let end = self
            .starts
            .get(last.saturating_add(1))
            .copied()
            .unwrap_or(self.text.len());
        start..end.max(start)
    }

    /// The whole text.
    pub(crate) fn all(&self) -> std::ops::Range<usize> {
        0..self.text.len()
    }

    /// Where `needle` stands within `range` of the text (the byte of its start), at most [`MAX_HITS`] places, in order; overlapping
    /// ones too.
    fn hits(&self, needle: &str, range: &std::ops::Range<usize>) -> Vec<usize> {
        let mut out = Vec::new();
        if needle.is_empty() {
            return out;
        }
        let mut from = range.start;
        while out.len() < MAX_HITS
            && let Some(found) = self.text.get(from..range.end).and_then(|rest| rest.find(needle))
        {
            let at = from + found;
            out.push(at);
            // the next place may overlap this one: from its second letter
            from = at + self.text[at..].chars().next().map_or(1, char::len_utf8);
        }
        out
    }

    /// How many letters before byte `at` are the last letters of `before`, and after byte `end` the first of `after`.
    fn context(&self, at: usize, end: usize, before: &str, after: &str) -> usize {
        let behind = self.text.get(..at).unwrap_or_default().chars().rev();
        let ahead = self.text.get(end..).unwrap_or_default().chars();
        let same_back = before.chars().rev().zip(behind).take_while(|(a, b)| a == b).count();
        let same_on = after.chars().zip(ahead).take_while(|(a, b)| a == b).count();
        same_back + same_on
    }
}

/// Where a quote was found ([`locate`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Found<K> {
    /// The keys of its first and its last word.
    pub first: K,
    pub last: K,
    /// Whether the words round it are those of the quote in full (as many letters as are compared): no other place can do better.
    pub whole: bool,
}

/// The first and the last word of the place `text` stands in `hay`, with `before` and `after` the words round it when it was quoted:
/// the place whose surroundings match the most letters of them, then the one `distance` (from where it was) gives least. Its whole
/// text first; when it is nowhere, its first and last pieces ([`PIECE`]) found apart, the last after the first within about the
/// quote's length. `None` when it is not found, or `text` has no letters.
#[cfg(test)]
pub(crate) fn locate<K: Copy>(
    hay: &Haystack<K>,
    before: &str,
    text: &str,
    after: &str,
    distance: impl Fn(K) -> u64,
) -> Option<(K, K)> {
    locate_in(hay, &hay.all(), before, text, after, distance).map(|f| (f.first, f.last))
}

/// [`locate`] with the quote's start within `range` of the text (the words round it looked at beyond it), and whether it was found
/// with its words round it in full.
pub(crate) fn locate_in<K: Copy>(
    hay: &Haystack<K>,
    range: &std::ops::Range<usize>,
    before: &str,
    text: &str,
    after: &str,
    distance: impl Fn(K) -> u64,
) -> Option<Found<K>> {
    let needle: String = fold(text).chars().take(MAX_QUOTE).collect();
    if needle.is_empty() {
        return None;
    }
    let before = last_chars(&fold(before), MAX_AROUND);
    let after: String = fold(after).chars().take(MAX_AROUND).collect();
    let full = before.chars().count() + after.chars().count();
    let whole: Vec<(usize, usize)> = hay
        .hits(&needle, range)
        .into_iter()
        .map(|at| (at, at + needle.len()))
        .collect();
    let places = if whole.is_empty() {
        pieces(hay, range, &needle)
    } else {
        whole
    };
    let best = places
        .into_iter()
        .filter_map(|(at, end)| {
            let first = hay.key_at(at)?;
            let last = hay.key_at(end.checked_sub(1)?)?;
            let score = hay.context(at, end, &before, &after);
            Some((score, distance(first), first, last))
        })
        // the most letters round it the same, then the nearest; the first of equals
        .reduce(|best, next| {
            if next.0 > best.0 || (next.0 == best.0 && next.1 < best.1) {
                next
            } else {
                best
            }
        })?;
    Some(Found {
        first: best.2,
        last: best.3,
        whole: best.0 >= full,
    })
}

/// The places (start, end) where the first and the last [`PIECE`] letters of `needle` stand apart, the last after the first, the span
/// between half and twice the quote's length (and a piece more).
fn pieces<K: Copy>(hay: &Haystack<K>, range: &std::ops::Range<usize>, needle: &str) -> Vec<(usize, usize)> {
    let count = needle.chars().count();
    let piece = (count / 3).min(PIECE);
    if piece < MIN_PIECE {
        return Vec::new();
    }
    let head: String = needle.chars().take(piece).collect();
    let tail = last_chars(needle, piece);
    let (shortest, longest) = (needle.len() / 2, needle.len().saturating_mul(2) + head.len());
    let heads = hay.hits(&head, range);
    // the end may stand beyond the range the start is looked for in
    let tails = hay.hits(
        &tail,
        &(range.start..range.end.saturating_add(longest).min(hay.text.len())),
    );
    heads
        .into_iter()
        .filter_map(|at| {
            let after = at + head.len();
            let first_tail = tails.get(tails.partition_point(|&t| t < after))?;
            let end = first_tail + tail.len();
            (shortest..=longest).contains(&(end - at)).then_some((at, end))
        })
        .collect()
}

/// The last `count` characters of `text`.
fn last_chars(text: &str, count: usize) -> String {
    let skip = text.chars().count().saturating_sub(count);
    text.chars().skip(skip).collect()
}

#[cfg(test)]
#[allow(clippy::expect_used)] // a test that finds nothing where it must should stop at once
mod tests {
    use super::*;

    fn hay(words: &[&str]) -> Haystack<usize> {
        Haystack::new(words.iter().enumerate().map(|(i, w)| (i, *w)))
    }

    fn near(to: usize) -> impl Fn(usize) -> u64 {
        move |k| k.abs_diff(to) as u64
    }

    #[test]
    fn letters_only_in_lower_case() {
        assert_eq!(
            fold("The time trav-eller, «said» he\u{ad}re: x + 2 ﬁne"),
            "thetimetravellersaidherex2fine"
        );
        assert_eq!(fold("— … !"), "");
    }

    #[test]
    fn a_quote_found_where_its_words_are_counted_another_way() {
        // the formula "x + y = z" was five words; now it is one, and the words after it moved back by four
        let book = hay(&["Let", "x+y=z", "hold,", "then", "the", "sum", "is", "even."]);
        assert_eq!(locate(&book, "", "x + y = z hold", "then", near(5)), Some((1, 2)));
        assert_eq!(
            locate(&book, "x + y = z hold,", "then the sum", "is", near(7)),
            Some((3, 5))
        );
        // a word broken at a line's end, or with a soft hyphen, is the same word
        let broken = hay(&["The", "time", "trav-", "eller", "said"]);
        assert_eq!(locate(&broken, "The time", "traveller", "said", near(9)), Some((2, 3)));
        assert_eq!(locate(&broken, "", "tra\u{ad}veller said", "", near(0)), Some((2, 4)));
        // no letters, or nowhere
        assert_eq!(locate(&book, "", "—", "", near(0)), None);
        assert_eq!(locate(&book, "", "nowhere in it", "", near(0)), None);
    }

    #[test]
    fn the_words_round_it_choose_then_the_nearest() {
        let book = hay(&[
            "a", "rose", "is", "red", "and", "a", "rose", "is", "white", "a", "rose", "is", "red",
        ]);
        // "a rose is" three times: the words after it choose the second, wherever it was
        assert_eq!(locate(&book, "red and", "a rose is", "white", near(0)), Some((5, 7)));
        // the first and the third have the same words round them: the one nearest to where it was
        assert_eq!(locate(&book, "", "a rose is", "red", near(12)), Some((9, 11)));
        assert_eq!(locate(&book, "", "a rose is", "red", near(1)), Some((0, 2)));
    }

    #[test]
    fn a_quote_whose_middle_changed_found_by_its_ends() {
        let mut words: Vec<String> = "Linear maps between vector spaces preserve addition and scalar multiplication"
            .split(' ')
            .map(str::to_string)
            .collect();
        words.insert(5, "∑ᵢ aᵢ vᵢ".to_string());
        let book = Haystack::new(words.iter().enumerate().map(|(i, w)| (i, w.as_str())));
        let quote = "Linear maps between vector spaces sum a_i v_i preserve addition and scalar multiplication";
        let found = locate(&book, "", quote, "", |k: usize| k as u64);
        assert_eq!(found, Some((0, words.len() - 1)));
        // ends too far apart are no match
        let far: Vec<String> = std::iter::once("Linear maps between vector spaces".to_string())
            .chain((0..200).map(|i| format!("filler{i}")))
            .chain(std::iter::once(
                "preserve addition and scalar multiplication".to_string(),
            ))
            .collect();
        let book = Haystack::new(far.iter().enumerate().map(|(i, w)| (i, w.as_str())));
        assert_eq!(locate(&book, "", quote, "", |k: usize| k as u64), None);
    }

    #[test]
    fn a_huge_or_repetitive_book_and_quote_stay_within_the_limits() {
        // a book of one word over and over: the hits stop at the limit and the nearest of those is taken
        let words: Vec<&str> = vec!["la"; 50_000];
        let book = hay(&words);
        let started = std::time::Instant::now();
        let found = locate(
            &book,
            &"la ".repeat(5_000),
            &"la ".repeat(3_000),
            &"la ".repeat(5_000),
            near(0),
        );
        assert!(found.is_some());
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5 * u64::from(crate::slack())),
            "{:?}",
            started.elapsed()
        );
    }
}
