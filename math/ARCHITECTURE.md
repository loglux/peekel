# peekel-math: how it is built

MathML for Peekel: the formulas of EPUB books (and of HTML pages) read, laid out and handed over for drawing, by code of our own.
Decided by the author on 11 December 2026, after an evaluation of formel 0.4.1 (MIT, Rust) and Chromium's MathML Core (BSD-3,
C++) read from their code (kept with the test data, outside the repository): neither fits as a dependency (formel has no limits
for a hostile book and panics where we may not; Chromium's layout cannot be lifted out of Blink), so we write our own, to the
specifications, taking algorithms (never architecture) from both where their licences allow.

## The crate

`peekel-math` is a member of the workspace with **no dependency at all**: not on `peekel-core`, not on an XML library, not on a
font library. The caller sends the markup as events and answers the layout's questions about the math font through a trait
(`font::MathFont`: glyphs, advances, ink boxes, the MATH table), reading the font with what it has (the core: `skrifa`). So the
crate can move to a repository of its own in a day.

Three layers, each a module, each knowing nothing of the one after it:

| Module | In | Out | Knows nothing of |
|---|---|---|---|
| `read` (+ `read::legacy`, `read::attr`, `read::tree`) | events of one `<math>` element (start with name, namespace flag and attributes; text; end) | `Math`: a MathML Core tree in one vector, every value parsed and bounded | fonts, layout, EPUB |
| `layout` (PR 2; with `style`, `operator`, `variant`, `font`) | `Math`, a `font::MathFont`, a size | `output::drawing::Drawing`: width, height above the baseline, depth below, glyphs and rules | EPUB, pages, any renderer |
| `output` | the drawing, or `Math` for the linear text | `drawing`: glyph ids at places and rectangles, in em; `linear`: pieces of text raised, lowered or on the line | how they are drawn |

`limits` holds every bound, each with its reason (below). The layout's decisions and measurements: `math/docs/layout.md`.

### Why events, not roxmltree

The core reads XHTML with roxmltree and HTML with html5ever (turned into XML first). Taking roxmltree's `Node` would tie the crate
to one XML library and one version of it; events cost the caller ten lines (`core/src/math.rs`, a walk without recursion over
roxmltree's links) and let any tree, or a stream, feed the reader. The reader checks the limits as events come, so a caller that
stops at the first error does no more work than the limits allow.

## Authorities

| Question | Decided by |
|---|---|
| How presentation MathML is laid out, every default | **MathML Core** (W3C CR Snapshot 24 June 2025, cited; checked against the Editor's Draft of 30 November 2026) |
| The legacy markup EPUB books carry (`mfenced`, `columnalign`, `mlabeledtr`, `menclose`, `mathvariant` on any token, named lengths, `mathsize` names, `mstyle` inheritance) | **MathML 3.0 Second Edition** (REC 10 April 2014), the only Recommendation that defines it; MathML 4 (WD) as its current text |
| What a reading system must accept | **EPUB RS 3.3** 6.1.2.2: an input-compliant processor for presentation MathML as defined in MathML 3, rendered when there is a viewport; **EPUB 3.3** 6.1.4.1: `math` holds presentation MathML, Content MathML only inside `annotation-xml` |
| The font's data | **OpenType 1.9.1**, the MATH table |
| Conformance | **WPT** `mathml/` (MathML Core's own tests), at commit 7c0f718 of 10 December 2026 |

So: "Core layout, MathML 3 input". The versions differ in what is read, not in how it is laid out: `read::legacy` rewrites the
legacy markup into Core while the tree is built, and `layout` sees Core only.

## Reading (PR 1)

- **The tree**: the elements MathML Core lays out, plus the MathML 3 ones it does not that a later step lays out itself
  (`menclose`, `mlabeledtr`, `maligngroup`, `malignmark`). An unknown MathML element, a Content MathML element outside an
  annotation, and an element of another namespace outside a token are `Unknown`, laid out as `mrow` (Core's rule for unknown
  elements). An element inside a token (HTML in `mtext`, `mglyph`) is not a node: its text (or `mglyph`'s `alt`) is the token's.
- **Namespace**: an element is MathML when it is in MathML's namespace or in the namespace the `math` element itself is in (a
  book that forgot `xmlns` has its formulas in XHTML's); the first element must be `math`, whatever its namespace.
- **Annotations** (`annotation`, `annotation-xml`) are read past and not kept (their elements count against the limits);
  `semantics` keeps its first child.
- **Text**: a token's white space (space, tab, line feed, carriage return: not a no-break space) trimmed and collapsed (MathML 3, 2.1.7); white space between elements is nothing; other text
  outside a token becomes an anonymous `mtext` (our choice: MathML says nothing of it, and dropping it would hide what the book
  wrote).
- **Attributes**: only the names MathML gives meaning to, each parsed by its syntax (`read::attr`): booleans, lengths (CSS units,
  `%`, MathML 3's named spaces, unitless multiples and `mpadded` pseudo-units), spans, `scriptlevel`, `mathvariant`, `form`,
  `display`; a value that does not parse is dropped, as if absent (MathML Core's rule). Numbers are digits with one point: Rust's
  float parser would take `inf`, `NaN` and exponents.
- **Legacy rewritten** (`read::legacy`): `mfenced` as `mrow` + `mo` fences (prefix/postfix, `fence="true"`) and `mo
  separator="true"` (MathML 3, 3.3.8: `(` `)` `,` by default, an empty `open`/`close` is no fence, separators' white space ignored,
  the last repeated; an inner `mrow` for two children or more); `mathvariant` of `mstyle` passed to the tokens inside that give
  none (Core does not inherit it); `mathsize="small|normal|big"` as 80 % (MathML 4's own example style sheet), 100 %, 120 % (the
  step CSS 2.1, 15.7, suggests between sizes), `linethickness="thin|medium|thick"` as 50 %, 100 %, 200 % (MathML 3 leaves both
  open; our choice); a table's rows and cells that are left out inferred (MathML 3, 3.5.1.1, 3.5.2.1); `mode="display"` as
  `display="block"`. Not yet: the other attributes MathML 3's `mstyle` passes down (with the layout of what they change).

## Limits

Checked while the tree is built (`limits.rs`); one that trips makes the whole formula an error (`ReadError`), never a crash, and
the caller shows a fallback text. The books' maxima are from the count of the test books (below).

| Constant | Value | Why | Books' maximum |
|---|---|---|---|
| `MAX_NODES` | 10 000 per `math` (skipped annotations and the rewriting's nodes included) | a formula's tree under a megabyte | 1 842 (after the rewriting) |
| `MAX_DEPTH` | 64, in the markup and in the rewritten tree (`mfenced` counts two levels) | layout recurses; 64 frames are safe on any stack | 19 |
| `MAX_TOKEN_CHARS` | 1 024 | a token is shaped as one run | short |
| `MAX_TEXT_CHARS` | 65 536 per `math` | 10 000 tokens could otherwise hold ten million characters | small |
| `MAX_ATTRIBUTE_CHARS` | 4 096 (an `alttext` cut there, a list refused) | | short |
| `MAX_CELLS` | 10 000 per table: the larger of rows x widest row and the sum of each cell's span area (the reader), and the grid its cells are placed in (the layout) | a grid laid out cell by cell | 33 rows, 23 cells a row |
| `MAX_TABLE_ROWS`, `MAX_TABLE_COLUMNS` | 1 000 each, of the grid laid out (past it the linear text) | some forty pages; thousands of em | 33, 23 |
| `MAX_SPAN` | 1 000 (`columnspan`, `rowspan` cut to it, as HTML clamps `colspan`; a `rowspan` of 0 is to the last row) | formel inserts a grid entry per spanned cell: 4e9 hangs it | 16 |
| `MAX_LENGTH_EM` | +-1 000 em (other units judged at a 16-pixel em; `%` to 100 000; non-finite refused) | sums of thousands stay finite in `f32` | 2 em |
| `MIN_MATH_DEPTH`, `MAX_MATH_DEPTH` | -8 to 16 (`scriptlevel` set within it, changed by at most its width) | 0.71 per level: level 16 is invisible, -8 fifteen times larger | small |
| `MAX_ASSEMBLY_GLYPHS` | 256 per stretched glyph: more repetitions are cut (drawn shorter, counted) | Chromium caps a run's glyphs the same way; `minsize="1000em"` of STIX Two Math's extenders would be thousands | 14 (one assembly of linear-algebra; 1 300 in one formula, of many: math/docs/stretchy.md) |
| `font::MAX_PARTS` | 32 parts of an assembly read | a broken font may list 65 535 | 5 (STIX Two Math's braces) |
| `MIN_FONT_SCALE`, `MAX_FONT_SCALE` | 0.001 to 100 times the formula's size | `mathsize` and `scriptlevel` within their limits could still multiply sizes level by level | 1 |
| `MAX_GLYPHS` | 20 000 per formula | a formula's glyphs drawn | 83 |
| `MAX_EXTENT_EM` | 2 000 em wide, high or deep | sums of lengths stay finite, but nothing so large can be read | 41.1 em |
| `font::MAX_VARIANTS` | 64 size variants of a glyph looked at | a broken font may list 65 535 | 2 (STIX Two Math's sum) |

Time: the core's guard for a chapter covers formulas too; reading is linear in the events (measured below).

## The layout (PR 2, `layout`)

MathML Core's algorithms (section 3) with the style it computes (`style`: its user agent style sheet and the attributes'
presentational hints as code), the operator dictionary (`operator`: B.1's compact tables, taken from the specification's text by
`math/tools/operator-dictionary.py`) and `mathvariant` as Mathematical Alphanumeric Symbols (`variant`). Laid out: tokens,
`mspace`, `mrow` and the elements laid out as it, `merror`, `mpadded`, `mfrac`, `msqrt`, `mroot`, `msub`, `msup`, `msubsup`,
`mmultiscripts`; operators spaced by the dictionary, a large operator in display style at a size variant. Tables (step 5):
`mtable`, `mtr`, `mtd`, `mlabeledtr` with MathML 3's attributes and alignment groups, `math/docs/tables.md`. Stretchy operators
(step 3): fences, bars, vertical arrows and the radical sign made as tall as what is beside them, from the font's size variants
and glyph assemblies, within `minsize` and `maxsize`, `math/docs/stretchy.md`. Under and over (step 4): `munder`, `mover`,
`munderover` with limits, accents (MathML 3's defaults of `accent` taken from the operator, by `read::legacy`), the top accent
attachment, `movablelimits` and operators stretched along the inline axis, `math/docs/underover.md`. `menclose` (step 6a):
every notation of MathML 3 and MathML 4's arrow name, at the sizes of the MathML in HTML5 Implementation Note,
`math/docs/menclose.md`. Every decision, the places where the texts
disagree, WPT's numbers matched and the books measured: `math/docs/layout.md`.

## The linear text (PR 1, `output::linear`)

What is shown for a formula the layout does not lay out (a character no font has, a limit) and
when there is no math font. The tokens in order; scripts raised
and lowered (one level: a script inside a script is written with `^` and `_`); `mfrac` as `a/b` (no bar: side by side);
`msqrt` as `√(…)`, `mroot` as `∛x` or a raised index and `√`; an accent `mo` over or under a token as a combining mark (a line
under every letter, other marks on a single letter); `munder`/`mover` otherwise as lowered/raised; `mmultiscripts` with its
prescripts before the base; a table that is the whole formula row by row on lines of their own (linear-algebra's `align*`), a
table inside a formula (a matrix) in the line, rows separated by `;`, a label after its row; `mphantom` nothing; `maction` its
selected child. Parentheses only round a part of more than one item. Spaces round a few common relations (always) and binary
operators (between operands), after a comma, round an operator that is a word (`det`); not the operator dictionary (PR 3). A
single-letter `mi` is italic (Core's `math-auto`), `mathvariant` bold or italic as asked; its other styles (script, fraktur,
double-struck) come with the layout.

In the core (`core/src/math.rs`, `epub.rs`), when the formula is not laid out: the pieces become spans of the paragraph (raised and lowered as `sup`/`sub` are); a
formula with `display="block"`, or made a block by the book's style, is a centred paragraph of its own; a break between the
rows of a whole-formula table ends a paragraph as `br` does; in a listing (`pre`, or a paragraph only CSS makes monospace) the
plain form (`x_i^(2k)`). A formula the reader refuses is its `alttext` when that is a real description (not empty, not a
placeholder such as "Alternative text not available", which a converter wrote on all 10 281 formulas of linear-algebra), else
its text with white space collapsed, at most `MAX_TEXT_CHARS`. `epub:switch` (EPUB 3.0) shows its MathML case, not also its
default picture.

## Rules of the crate

Enforced by `lib.rs`: `#![forbid(unsafe_code)]`; clippy denies `unwrap_used`, `expect_used`, `panic`, `indexing_slicing` (slices
are read with `get`, nodes looked up by index return `Option`), `todo`, `unimplemented`, `unreachable`; `missing_docs` is
denied; tests are allowed `unwrap`, `expect`, `panic` and indexing. The workspace's lints apply too (warnings are errors in
`check`). Errors are values (`ReadError`). Every recursion is over the tree, whose depth is bounded; the walks that could meet
an unbounded input (the core's walk over the XML, `Math::depth`) have no recursion.

## Taken from where, and licences

| From | Licence | What | Where |
|---|---|---|---|
| MathML Core, MathML 3, MathML 4, EPUB 3.3, EPUB RS 3.3, OpenType | W3C Document License; Microsoft's terms | algorithms, defaults, legacy rules: implemented from the text, nothing copied | everywhere; each place cites its section |
| MathML in HTML5 Implementation Note (W3C Math Community Group, editor's draft of October 2017, F. Wang) | W3C Community Group's terms | the sizes of `menclose`'s notations (3.3.9), implemented from the text | `layout/enclose.rs` |
| MathML Core's operator dictionary (B.1, Figure 27) and italic mapping (C.1) | W3C Software and Document License (the notice in `operator.rs` and `THIRD-PARTY-LICENSES.txt`) | the tables as data | `operator.rs` (C.1 only in `variant.rs`'s test) |
| MathML 3's operator dictionary (Appendix C), its `accent` property | W3C Software and Document License (the notice in `read/legacy.rs` and `THIRD-PARTY-LICENSES.txt`) | the 195 characters that are accents, as ranges | `read/legacy.rs` |
| OpenType 1.9.1's MATH table and its tags for math processing (`ssty`, `dtls`, `flac`) | Microsoft's terms | step 6b's rules, implemented from the text | `layout/{token,scripts,underover}.rs` |
| formel 0.4.1 | MIT | nothing yet (`mfenced` is expanded at read time as formel's own parser does, but by MathML 3's text); later its table attributes, menclose, MathKern and accent attachment | - |
| Chromium (Blink) | BSD-3-Clause | nothing yet (step 3's assembly is MathML Core 5.3's text, with HarfBuzz's reading of the connectors that WPT's fonts ask for: math/docs/stretchy.md); later Core's fallback constants | - |
| Firefox (MPL-2.0), crengine (GPL) | copyleft | never ported | - |

**Notice.** PRs 1 and 2 hold no code copied or ported from another project (PR 2 read no implementation; the operator
dictionary is the specification's own table). When a later step ports code (Chromium's BSD-3, formel's
MIT), the ported file keeps the original copyright line and licence notice at its top beside ours, this table names the file,
and `tools/third-party.py` gets the licence text added to `THIRD-PARTY-LICENSES.txt` (it reads only crates from `cargo
metadata`, so ported code must be added by hand, as it adds the fonts hayro embeds). `cargo deny` (`deny.toml`) already allows
MIT and BSD-3-Clause; the crate itself is under the workspace's licence, MIT OR Apache-2.0.

## Tests and measurements

- Unit tests per module (`cargo test -p peekel-math`): attribute syntax and bounds, the tree's shape, every legacy rewriting,
  the linear text of each element family; hostile input: 10 000 levels and a million elements refused within a second (at the
  limit and one past it for nodes, depth, `mfenced`'s two levels, annotations), tokens and text past their limits, spans of four
  billion, grids past 10 000 cells, every attribute with rubbish, `inf`, `NaN`, `1e400em` and 30-digit numbers.
- In the core: formulas through the EPUB reader (inline, block, a whole-formula table, a listing), `epub:switch`, a formula
  refused with and without a real `alttext`, 100 000 elements.
- The layout (PR 2, `layout/tests.rs`, `style`, `variant`, `operator`): WPT's numbers with a font made in code, Core's formulas
  for scale factors, spacing, large operators, `mpadded`, fractions' bars; hostile formulas (63 nested fractions, 64 000
  glyphs, 5 000 spaces of 1 000 em, a row of 9 800 tokens) refused or laid out quickly. In the core, with the fonts named by
  `PEEKEL_MATH_FONTS` and `PEEKEL_WPT_MATH_FONTS` (skipped without them): STIX Two Math read, a formula in a book's line and
  drawn, and 477 of WPT's numbers with WPT's own fonts (20 on `menclose`: math/docs/menclose.md; 89 on tables: math/docs/tables.md; 56 on stretchy operators:
  math/docs/stretchy.md; 238 on under and over: math/docs/underover.md) (`core/tests/math_wpt.rs`). Measurements: `math/docs/layout.md`.
- The five test books (`cargo run --release -p peekel-core --example math_count -- *.epub`, 11 December 2026, this PC):

| Book | Formulas | Read | Refused | Largest tree | Deepest | Time (read twice: tree and text) |
|---|---|---|---|---|---|---|
| IDPF linear-algebra.epub | 10 281 | 10 281 | 0 | 1 842 nodes | 19 | 144 ms |
| Tractatus (Standard Ebooks, advanced) | 552 | 552 | 0 | 59 | 9 | 1.4 ms |
| A Tangled Tale (Standard Ebooks, advanced) | 125 | 125 | 0 | 28 | 4 | 0.3 ms |
| Round the Moon (Standard Ebooks, advanced) | 2 | 2 | 0 | 53 | 7 | 0.1 ms |
| W3C cnt-mathml-support | 1 | 1 | 0 | 13 | 6 | 0.0 ms |

- Seen on pages of linear-algebra (drawn before and after at 800 x 1100, looked at): before, every formula was gone ("The square
  matrix is Hermitian if ."); after, "The square matrix *A* is Hermitian (or self-adjoint) if *A* = *A*\* .", sums with their
  limits raised and lowered, `align*` derivations line by line with their reasons ("= ⟨x, Ay⟩ Definition HM"), matrices as `[1 0 6;
  3 π 5]`. A space before a full stop after a formula is the book's (white space inside its `span`).

## Plan (six PRs, each with its tests, in this order)

1. **This crate's skeleton and rules; `read` with all limits and the legacy rewriting; the linear text; the core shows every
   formula as text** (no more silent gaps). Done in the PR of 11 December 2026.
2. **Style and the first layout**: Core's UA style as code (math-depth with its clamp, math-style, math-shift, `font-size: math`
   from the MATH table's script scales, `mathvariant` to the Mathematical Alphanumeric Symbols with dotless i/j), the font passed
   in (STIX Two Math bundled by the app later; tests with STIX Two Math, Noto Sans Math, Latin Modern Math, Libertinus Math),
   tokens, `mrow`, `mspace`, `mfrac`, `msqrt`/`mroot`, `msub`/`msup`/`msubsup`; `output` gets positioned glyphs and rules; the core
   draws formulas inline and as blocks. WPT's numeric tests for these (with the `fonts/math` fonts converted to OpenType once).
   Done in the PR of 11 December 2026, with `mmultiscripts`, `mpadded`, `mphantom`, `merror` and the dictionary's spacing taken
   from later steps (`math/docs/layout.md`).
3. **Operators**: Core's operator dictionary (one- and two-character keys, U+0338/U+20D2), spacing, vertical stretching and
   assembly (within `MAX_ASSEMBLY_GLYPHS`); `mfenced`'s fences stretch round matrices and vectors. Done in the PR of 11
   December 2026 (the dictionary and the spacing came with step 2; `math/docs/stretchy.md`).
4. **Under and over**: `munder`/`mover`/`munderover`, accents and their attachment, `movablelimits`, horizontal stretching.
   Done in the PR of 11 December 2026 (`math/docs/underover.md`).
5. **Tables**: `mtable` with `columnalign`/`rowalign`, spans (within the limits), lines and frame, `mlabeledtr`,
   `rowspacing`/`columnspacing` as legacy overrides of the cell padding. Taken before 3 and 4 (the author, 11 December 2026) and
   done in the PR of 11 December 2026, with MathML 2's alignment groups and the white space of tokens as MathML 2.1.7 defines it
   (`math/docs/tables.md`).
6. **The rest**: done in three PRs of 11 December 2026: `menclose` (6a, `math/docs/menclose.md`); typography from the font
   (6b: `ssty`, `dtls`, `flac`, the math kern of scripts, runs shaped by the font, `math/docs/typography.md`); a character
   the math font lacks set in a font of text (6c, `math/docs/fallback.md`). Left for later, not planned yet: Core's fallbacks
   for a font with no MATH table (the app brings STIX Two Math), right-to-left layout, the bidirectional order of a token of
   mixed directions.

**A formula wider than the column** (the author, 11 December 2026, from the counts of step 4): made smaller to fit its line down to
two thirds of its size, past that drawn at two thirds and cut at the column's edge, its place reported to the app, which can draw
it alone at any zoom (`math/docs/wide.md`; the core's code, not this crate's).
