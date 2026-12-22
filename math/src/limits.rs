//! The limits on what is read: a book may be made to hurt, and a formula is laid out by recursion over its tree, so every size
//! that the markup controls is bounded here before anything is built on it. A limit that trips makes the whole formula an error
//! ([`crate::read::ReadError`]); the caller shows a fallback text for it, never a crash.
//!
//! The numbers come from the count of the test books (math/ARCHITECTURE.md, "Limits"): each is well above the largest real use
//! found and far below what would cost time or memory.

/// Elements in one `<math>`, counting those skipped (annotations) and those the legacy rewriting adds. The largest formula of
/// the test books has 1 712; 10 000 keeps a formula's tree under a megabyte.
pub const MAX_NODES: usize = 10_000;

/// How deep elements nest in one `<math>`, both in the markup and in the tree after the legacy rewriting (which may add a level,
/// as `mfenced` does). Layout recurses over the tree; 64 frames are safe on any thread's stack. The deepest formula of the test
/// books nests 19 levels.
pub const MAX_DEPTH: usize = 64;

/// Characters in one token (`mi`, `mn`, `mo`, `mtext`, `ms`): a token is shaped as one run of text. Real tokens are a few
/// characters; a sentence in `mtext` is a few hundred.
pub const MAX_TOKEN_CHARS: usize = 1_024;

/// Characters in all the tokens of one `<math>` together (with the text of a limit per token alone, 10 000 tokens could hold
/// ten million).
pub const MAX_TEXT_CHARS: usize = 65_536;

/// Characters kept of an attribute's value; a longer one is cut there (an `alttext`) or, for a value that is a list, refused as
/// if absent. Real values are short; `alttext` with the TeX source of a long formula is the longest seen kind.
pub const MAX_ATTRIBUTE_CHARS: usize = 4_096;

/// Cells of one `mtable` as a grid: rows times columns after `rowspan` and `columnspan`, checked by the reader
/// (rows by the widest row, and the area of the cells' spans) and again by the layout on the grid its cells are placed in.
/// The test books' tables have at most 33 rows and 23 cells in a row (math/docs/tables.md); a grid is laid out cell by cell.
pub const MAX_CELLS: u64 = 10_000;

/// Rows of one `mtable` laid out; a table of more is shown as the formula's linear text. The test books' tallest table has
/// 33 rows (math/docs/tables.md); 1 000 rows are some forty pages of a book.
pub const MAX_TABLE_ROWS: usize = 1_000;

/// Columns of one `mtable` laid out, once its cells are placed in the grid (a cell spanning rows pushes the cells of the rows
/// below it to the right, so the grid can be wider than any row). The test books' widest row has 23 cells; more than 1 000 columns
/// would be thousands of em wide, past [`MAX_EXTENT_EM`].
pub const MAX_TABLE_COLUMNS: usize = 1_000;

/// The largest `columnspan` and `rowspan` taken (a larger one is cut to it). HTML clamps `colspan` to 1 000 the same way; a span
/// of four billion would otherwise make a grid of four billion cells (formel 0.4.1 had no such clamp: math/ARCHITECTURE.md).
pub const MAX_SPAN: u32 = 1_000;

/// The largest length, in em, either way: a finite length beyond it is cut to it, one that is not finite (`inf`, `NaN`, `1e40`
/// in `f32`) is refused as if absent. The test books' largest is 2 em; 1 000 em is far off any page yet keeps sums of thousands
/// of them finite in `f32`. Lengths in other units are judged by their size in em at a 16-pixel em (CSS's initial size).
pub const MAX_LENGTH_EM: f32 = 1_000.0;

/// The range of `math-depth` (`scriptlevel`): MathML Core scales a script's font by 0.71 per level, so level 16 is 0.4 % of
/// the size (nothing to see) and level -8 is 15 times it. Real formulas stay within 0..3.
pub const MIN_MATH_DEPTH: i32 = -8;
/// See [`MIN_MATH_DEPTH`].
pub const MAX_MATH_DEPTH: i32 = 16;

/// The most glyphs in the assembly of one stretched glyph (a tall bracket of extenders): the layout repeats the extenders no more
/// than this allows, and the glyph is drawn shorter than asked (`minsize="1000em"` would otherwise draw thousands). Chromium
/// caps the glyphs of a run the same way; formel's cap of 2 000 parts per operator is far above any real one; the test books'
/// largest assembly has 14 (math/docs/stretchy.md).
pub const MAX_ASSEMBLY_GLYPHS: usize = 256;

/// The smallest and largest font size of an element, as a multiple of the formula's: `mathsize` and `scriptlevel` within their
/// own limits could still multiply sizes level by level. Level 16 of [`MAX_MATH_DEPTH`] is about 0.004 of the size; 100 times
/// the text's size is larger than any page.
pub const MIN_FONT_SCALE: f32 = 0.001;
/// See [`MIN_FONT_SCALE`].
pub const MAX_FONT_SCALE: f32 = 100.0;

/// The most glyphs one formula is drawn with (its tokens' characters, radical signs, ...): more and the layout refuses it and the
/// caller shows its linear text. A formula holds at most [`MAX_TEXT_CHARS`] characters; the formula of the most glyphs in
/// the test books has 83 (math/docs/layout.md).
pub const MAX_GLYPHS: usize = 20_000;

/// The largest width, height or depth of a formula laid out, in em of its size: one larger is refused as [`MAX_GLYPHS`] is
/// (lengths of 1 000 em each, summed over thousands of nodes, stay finite but would draw nothing anyone can read). The widest
/// formula of the test books is 41.1 em wide (math/docs/layout.md).
pub const MAX_EXTENT_EM: f32 = 2_000.0;

// How the limits hold together, checked when the crate is built: the sum of the largest length on every node is still finite;
// a token fits in the text of a formula; the range of math-depth has both signs; a grid's count cannot overflow u64; a
// formula's glyphs are at most its characters and a few per node.
const _: () = {
    assert!(MAX_LENGTH_EM * 100.0 * (MAX_NODES as f32) < f32::MAX);
    assert!(MAX_TOKEN_CHARS <= MAX_TEXT_CHARS);
    assert!(MIN_MATH_DEPTH < 0 && MAX_MATH_DEPTH > 0);
    assert!(MIN_FONT_SCALE > 0.0 && MAX_FONT_SCALE > 1.0);
    assert!(MAX_EXTENT_EM * MAX_FONT_SCALE < f32::MAX);
    assert!((MAX_NODES as u64 + MAX_SPAN as u64) * (MAX_NODES as u64 * MAX_SPAN as u64) < u64::MAX / 2);
};
