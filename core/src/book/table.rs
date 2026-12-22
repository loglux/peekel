//! The table formatting context (`docs/internal/layout.md`, step 5): a table's grid, its columns measured and their widths shared,
//! its rows' heights, its cells' lines and backgrounds drawn and their words counted, a table too wide set a row a line. Moved out of
//! `book.rs` as it was (step 5, part 1); a child of `book`, whose layout (`Builder`) it lays tables out for.

use super::*;

/// The room inside a table's cell at its sides and above and below its text, in points, the same at any size the table is made to
/// (Peekel TV, #235: at 0.3 em made smaller with the table, the text all but touched the lines); the lines between the cells; the bar
/// between the cells of a row set as a line; the smallest a table is made to fit the width (of its size); the most columns read.
pub(super) const TABLE_PAD: f32 = SIZE * 0.4;
pub(super) const TABLE_VPAD: f32 = SIZE * 0.2;
pub(super) const TABLE_LINE: [u8; 3] = [150, 150, 150];
pub(crate) const TABLE_BAR: &str = "\u{2502}";
pub(super) const TABLE_SMALLEST: f32 = 0.7;
/// The size of a table's text (of the body's), as books set their tables: fewer lines wrapped (Peekel TV, #235).
pub(super) const TABLE_TEXT: f32 = 0.9;
/// The most width a column takes for its longest word, in points at the table's size (8 em of its text): a longer word is broken in
/// its cell.
pub(super) const TABLE_WORD: f32 = SIZE * TABLE_TEXT * 8.0;
/// The shade behind a header cell and the line under a table's header rows, which set the header apart more than bold (Peekel TV,
/// #235; a reader's night look darkens the page, the shade with it).
pub(super) const TABLE_HEAD_SHADE: [u8; 3] = [240, 240, 240];
pub(super) const TABLE_HEAD_LINE: f32 = 1.2;
pub(super) const MAX_COLUMNS: usize = 64;
/// The room a word of a cell is let pass the cell's by, in points: a column as wide as its longest word, worked out in parts, may
/// come out a hair narrower than it. Not a formula's, which is fitted to the cell's own room (and would be taken as cut).
pub(super) const CELL_SLACK: f32 = 0.5;

/// A table laid out: the height of each row, the left edge of each column from the table's (and the right edge of the last), its
/// cells with their lines, how many rows at its top are its header, and the size it is set at (of the text's).
pub(super) struct Grid {
    pub(super) rows: Vec<f32>,
    pub(super) lefts: Vec<f32>,
    pub(super) cells: Vec<GridCell>,
    pub(super) head: usize,
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) scale: f32,
    /// Drawn with its book's lines and backgrounds only (`Table::own_lines`), and the lines round it (`Table::frame`).
    pub(super) own_lines: bool,
    pub(super) frame: [Option<Edge>; 4],
    /// Its columns right to left (`Table::rtl`).
    pub(super) rtl: bool,
    /// The spacing between its cells and round them, across and down, in points (`Table::spacing`): 0 when its lines collapse.
    pub(super) gap: (f32, f32),
}

/// The lines of cells that meet, collapsed into one (CSS 2.1 §17.6.2.1): of a cell's side and its neighbour's, the wider wins, and of
/// two as wide the one of the cell further left or further up; a side with no line loses to one with a line. The loser is not drawn.
/// Cells that meet along the whole of their sides (the same rows, or the same columns) are resolved; a side that meets several
/// cells (a cell spanning more than its neighbour) is left as it is.
pub(super) fn collapse_edges(cells: &mut [GridCell]) {
    let at: std::collections::HashMap<(usize, usize), usize> =
        cells.iter().enumerate().map(|(i, c)| ((c.row, c.column), i)).collect();
    let weight = |edge: Option<Edge>| edge.map_or(-1.0, |e| e.width);
    for i in 0..cells.len() {
        let (row, column, rows, columns) = (cells[i].row, cells[i].column, cells[i].rows, cells[i].columns);
        // its right side and the left side of the cell after it; its bottom and the top of the cell under it
        for (next, mine, theirs) in [((row, column + columns), 1, 3), ((row + rows, column), 2, 0)] {
            let Some(&j) = at.get(&next) else { continue };
            let same = if mine == 1 {
                cells[j].rows == rows
            } else {
                cells[j].columns == columns
            };
            if !same {
                continue;
            }
            if weight(cells[j].edges[theirs]) > weight(cells[i].edges[mine]) {
                cells[i].edges[mine] = None;
            } else {
                cells[j].edges[theirs] = None;
            }
        }
    }
}

pub(super) struct GridCell {
    pub(super) row: usize,
    pub(super) column: usize,
    pub(super) rows: usize,
    pub(super) columns: usize,
    /// Its blocks laid out by the block layout, the column's width wide (`Builder::lay_out_region`).
    pub(super) region: Region,
    /// A header cell, or a cell of the header rows: shaded.
    pub(super) head: bool,
    pub(super) place: Place,
    pub(super) valign: VAlign,
    pub(super) edges: [Option<Edge>; 4],
    pub(super) shade: Option<[u8; 3]>,
}

/// Where a cell's content stands across it: as its blocks place their lines (`Left`: at the cell's left, its paragraphs aligned as
/// they are, a header cell's centred); or a number right-aligned in a block as wide as the widest number of its column, the block
/// centred in the cell (a column of one-digit numbers comes out centred, numbers of several lengths aligned on their last digits:
/// the core's own, not CSS's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Place {
    Left,
    Number(f32),
}

/// Whether a cell's text is a number (`Some(true)`: digits with a sign, a decimal point or comma, spaces between groups, a per cent),
/// a dash that stands for none (`Some(false)`), or neither. An address (two points and more) or a date is no number.
pub(super) fn number_like(text: &str) -> Option<bool> {
    let t = text.trim();
    if t.is_empty() || t.chars().count() > 16 {
        return None;
    }
    if t.chars().all(|c| matches!(c, '-' | '\u{2013}' | '\u{2014}')) {
        return Some(false);
    }
    let body = t
        .strip_prefix(|c: char| matches!(c, '-' | '+' | '\u{2212}' | '\u{b1}'))
        .unwrap_or(t);
    let body = body.strip_suffix('%').unwrap_or(body).trim_end();
    let number = body.starts_with(|c: char| c.is_ascii_digit())
        && body.ends_with(|c: char| c.is_ascii_digit())
        && body
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | ' ' | '\u{a0}' | '\u{202f}'))
        && body.matches('.').count() <= 1;
    number.then_some(true)
}

impl GridCell {
    /// The height of its content.
    pub(super) fn height(&self) -> f32 {
        self.region.height
    }
}

/// Whether a cell's text is a number, a dash for none, or neither (`number_like`).
pub(super) fn cell_number(cell: &Cell) -> Option<bool> {
    match cell.paragraphs.as_slice() {
        [one] => number_like(&one.iter().map(|s| s.text.as_str()).collect::<String>()),
        _ => None,
    }
}

impl Grid {
    /// The end of the group of rows that starts at `row`: the rows a cell that starts in it spans, so that the group is kept on one page.
    pub(super) fn group_end(&self, row: usize) -> usize {
        let mut end = row + 1;
        loop {
            let further = self
                .cells
                .iter()
                .filter(|c| c.row >= row && c.row < end)
                .map(|c| c.row + c.rows)
                .max()
                .unwrap_or(end);
            if further <= end {
                return end.min(self.rows.len());
            }
            end = further;
        }
    }
}

/// The blocks of a cell as its region lays them out: its paragraphs bold when the cell is, never indented or justified by the
/// reader's setting, placed as the cell says (`align`, FB2's and HTML's attribute), a header cell's centred, else as their book sets
/// them (a justified one at the left, as cells were set); their text at the table's size, a span's own size kept.
pub(super) fn cell_blocks(cell: &Cell) -> Vec<Block> {
    cell.blocks
        .iter()
        .cloned()
        .map(|block| match block {
            Block::Paragraph { spans, style } => {
                let align = match cell.align {
                    Some(align) => align,
                    None if cell.head => Align::Center,
                    None => style.align,
                };
                Block::Paragraph {
                    spans,
                    style: Style {
                        scale: 1.0,
                        bold: style.bold || cell.bold,
                        align: if align == Align::Justify { Align::Left } else { align },
                        loose: false,
                        indent: false,
                        indent_by: None,
                        indent_share: 0.0,
                        keep: false,
                        before: 0.0,
                        after: 0.0,
                        ..style
                    },
                }
            }
            other => other,
        })
        .collect()
}

/// The least width a unit of a cell may be given, in points: a word as it is up to `TABLE_WORD` (a longer one is broken in its
/// cell); a formula at `math::MIN_FIT_SCALE` of its size, the text that touches it whole, also up to `TABLE_WORD` (a wider one is
/// made as small as it may be and cut at the cell's edge, as one wider than the line is).
pub(super) fn least_width(unit: &Unit) -> f32 {
    if !unit.has_formula() {
        return unit.width.min(TABLE_WORD);
    }
    let least: f32 = unit
        .pieces
        .iter()
        .map(|(t, font, lift)| match &lift.formula {
            Some(laid) => laid.ink_right * lift.formula_size(font.size) * crate::math::MIN_FIT_SCALE,
            None => piece_width(t, font, lift),
        })
        .sum();
    least.min(TABLE_WORD)
}

impl Builder {
    /// The widths a cell's `blocks` want at `scale` of the text's size, in points: their longest word, the least width they may be
    /// given (`least_width`: a word up to `TABLE_WORD`, a formula at its smallest), and their longest line; a paragraph's as parley
    /// measures its words in the faces they are drawn in, a picture's its own width (within the page), a table's its columns' and
    /// their room. As CSS's least and widest widths of a cell's content (CSS 2.1 §17.5.2.2), the longest word kept apart.
    pub(super) fn widths_of(&self, blocks: &[Block], scale: f32) -> (f32, f32, f32) {
        let (mut word, mut least, mut line) = (0.0f32, 0.0f32, 0.0f32);
        for block in blocks {
            match block {
                Block::Paragraph { spans, style } => {
                    let style = Style {
                        scale: style.scale * scale,
                        ..style.clone()
                    };
                    let mut units = crate::inline::units_unmeasured(spans, &style);
                    let text = Span {
                        mono: spans.iter().all(|s| s.mono),
                        ..Span::default()
                    };
                    let base = font_of(&text, &style);
                    let space = width(" ", &base);
                    let lines = crate::inline::lines::lines(
                        &units,
                        (f32::MAX, f32::MAX),
                        &crate::inline::lines::How {
                            lang: style.lang.as_deref(),
                            rtl: style.rtl,
                            ..Default::default()
                        },
                        space,
                        &base,
                    );
                    match lines {
                        Some(lines) => units = lines.into_iter().flatten().collect(),
                        None => {
                            for unit in &mut units {
                                unit.width = crate::inline::drawn_width(&unit.pieces);
                            }
                        }
                    }
                    word = units.iter().map(|u| u.width).fold(word, f32::max);
                    least = units.iter().map(least_width).fold(least, f32::max);
                    let gaps = units[..units.len().saturating_sub(1)]
                        .iter()
                        .filter(|u| u.space)
                        .count();
                    line = line.max(units.iter().map(|u| u.width).sum::<f32>() + gaps as f32 * space);
                }
                Block::Picture(image, fit) => {
                    // a share of the cell's width is `auto` to its width's measure (CSS 2.1 §10.2: a share of a width that
                    // depends on it); a picture sized by a share (`max-width: 100%`) may be made as narrow as the cell: none of
                    // its width is the least the column needs (CSS Sizing 3, §5.2.2, compressible replaced elements; the
                    // Tractatus's figures in the cells of a table set as a page, which would have taken its whole width)
                    if let Some((w, _)) = self.picture_size(image.as_ref(), &fit.without_shares()) {
                        let w = w * scale;
                        let compressible = [fit.width, fit.max_width]
                            .iter()
                            .flatten()
                            .any(|(_, share)| *share > 0.0);
                        let least_w = if compressible { 0.0 } else { w };
                        (word, least, line) = (word.max(least_w), least.max(least_w), line.max(w));
                    }
                }
                Block::Table(table) => {
                    let (whole, short, most) = self.table_widths(table, scale);
                    (word, least, line) = (word.max(whole), least.max(short), line.max(most));
                }
                _ => {}
            }
        }
        (word, least, line)
    }

    /// The widths a table inside a cell wants at `scale`: its columns' longest words, least widths and longest lines, each summed with
    /// the room inside its cells (`widths_of` of its cells, shared out as `grid` shares them).
    pub(super) fn table_widths(&self, table: &Table, scale: f32) -> (f32, f32, f32) {
        let pad = 2.0 * TABLE_PAD;
        let mut whole: Vec<f32> = Vec::new();
        let mut least: Vec<f32> = Vec::new();
        let mut most: Vec<f32> = Vec::new();
        for row in &table.rows {
            let mut c = 0;
            for cell in &row.cells {
                let (w, l, m) = self.widths_of(&cell_blocks(cell), scale);
                let cols = cell.columns.max(1);
                for list in [&mut whole, &mut least, &mut most] {
                    if list.len() < c + cols {
                        list.resize(c + cols, 0.0);
                    }
                }
                let share = |list: &mut Vec<f32>, want: f32| {
                    let have: f32 = list[c..c + cols].iter().sum::<f32>() + (cols - 1) as f32 * pad;
                    if want > have {
                        for x in &mut list[c..c + cols] {
                            *x += (want - have) / cols as f32;
                        }
                    }
                };
                share(&mut whole, w);
                share(&mut least, l);
                share(&mut most, m.max(w));
                c += cols;
                if c >= MAX_COLUMNS {
                    break;
                }
            }
        }
        // and the spacing between its cells and round them, when they stand apart (`Table::spacing`)
        let across = table.spacing.map_or(0.0, |(across, _)| across);
        let sum = |list: &[f32]| list.iter().sum::<f32>() + list.len() as f32 * pad + (list.len() + 1) as f32 * across;
        (sum(&whole), sum(&least), sum(&most))
    }
    /// A table laid out as a grid within `room` points of width: each column as wide as its longest word at least, and as its longest
    /// line at most, the room between shared out as the columns want it; a table whose longest words do not fit is made smaller, down to
    /// `TABLE_SMALLEST` of its size. `None` when it still does not fit, or a group of rows a cell spans is taller than `page`.
    pub(super) fn grid(&self, table: &Table, room: f32, page: f32) -> Option<Grid> {
        let count = table.rows.len();
        // where each cell stands: a cell takes the first column of its row a cell above does not span into
        let mut taken: Vec<Vec<bool>> = vec![Vec::new(); count];
        let mut placed: Vec<(usize, usize, usize, usize, &Cell)> = Vec::new();
        let mut columns = 0;
        for (r, row) in table.rows.iter().enumerate() {
            let mut c = 0;
            for cell in &row.cells {
                while taken[r].get(c) == Some(&true) {
                    c += 1;
                }
                if c >= MAX_COLUMNS {
                    break;
                }
                let spans = (cell.rows.clamp(1, count - r), cell.columns.clamp(1, MAX_COLUMNS - c));
                for line in &mut taken[r..r + spans.0] {
                    if line.len() < c + spans.1 {
                        line.resize(c + spans.1, false);
                    }
                    line[c..c + spans.1].fill(true);
                }
                placed.push((r, c, spans.0, spans.1, cell));
                c += spans.1;
                columns = columns.max(c);
            }
        }
        if columns == 0 {
            return None;
        }
        // the widths at the table's own size: the longest word of a column (as it is, and no longer than `TABLE_WORD`), and its longest
        // line, of its cells' blocks as parley measures them; the room inside a cell does not change with the table's size
        let pad = 2.0 * TABLE_PAD;
        let (mut whole, mut least, mut most) = (vec![0.0f32; columns], vec![0.0f32; columns], vec![0.0f32; columns]);
        let mut wants: Vec<(usize, usize, f32, f32, f32)> = placed
            .iter()
            .map(|&(_, c, _, cols, cell)| {
                let (word, short, line) = self.widths_of(&cell_blocks(cell), TABLE_TEXT);
                (c, cols, word, short, line)
            })
            .collect();
        // the cells of one column first, then those that span more, which widen their columns as much as each
        wants.sort_by_key(|&(_, cols, _, _, _)| cols);
        for (c, cols, word, short, line) in wants {
            let share = |widths: &mut [f32], want: f32| {
                let have: f32 = widths[c..c + cols].iter().sum::<f32>() + (cols - 1) as f32 * pad;
                if want > have {
                    for w in &mut widths[c..c + cols] {
                        *w += (want - have) / cols as f32;
                    }
                }
            };
            share(&mut whole, word);
            share(&mut least, short);
            share(&mut most, line.max(word));
        }
        for ((most, whole), least) in most.iter_mut().zip(&mut whole).zip(&least) {
            *whole = whole.max(*least);
            *most = most.max(*whole);
        }
        let sum = |widths: &[f32]| widths.iter().sum::<f32>();
        // cells apart (`Table::spacing`): so much between them and round them, across and down
        let (across, down) = table.spacing.unwrap_or((0.0, 0.0));
        let free = room - columns as f32 * pad - (columns + 1) as f32 * across;
        // the room past the least shared out as the columns want it, to the most: a column whose text wraps gets it, one that is already
        // as wide as its longest line gets none
        let between = |least: &[f32]| -> Vec<f32> {
            let k = (free - sum(least)) / (sum(&most) - sum(least)).max(f32::EPSILON);
            least.iter().zip(&most).map(|(l, m)| l + (m - l) * k.min(1.0)).collect()
        };
        let (scale, widths): (f32, Vec<f32>) = if sum(&most) <= free {
            (TABLE_TEXT, most.clone())
        } else if sum(&whole) <= free {
            // every word whole
            (TABLE_TEXT, between(&whole))
        } else if sum(&least) <= free {
            // a word longer than `TABLE_WORD` broken in its cell (with a hyphen where its language allows)
            (TABLE_TEXT, between(&least))
        } else {
            let k = free / sum(&least);
            if TABLE_TEXT * k < TABLE_SMALLEST {
                return None;
            }
            (TABLE_TEXT * k, least.iter().map(|l| l * k).collect())
        };
        // the header: its rows marked (`<thead>`, or header cells only), else a first row whose every cell is set bold (a book that sets
        // its header in `<td><b>`), when rows follow it
        let marked = table.rows.iter().take_while(|r| r.head).count();
        let head = if marked > 0 {
            marked
        } else {
            usize::from(table.rows.first().is_some_and(|r| {
                r.cells.iter().any(|c| !c.is_blank()) && r.cells.iter().all(|c| c.bold || c.is_blank())
            }))
        };
        let head = if head == count { 0 } else { head };
        // a column whose cells (of one column, not header cells) are numbers, or dashes for none with a number among them
        let numbers: Vec<Option<bool>> = placed.iter().map(|&(_, _, _, _, cell)| cell_number(cell)).collect();
        let numeric: Vec<bool> = (0..columns)
            .map(|c| {
                let kinds: Vec<Option<bool>> = placed
                    .iter()
                    .zip(&numbers)
                    .filter(|&(&(r, at, _, cols, cell), _)| {
                        r >= head && at == c && cols == 1 && !cell.head && !cell.is_blank()
                    })
                    .map(|(_, &kind)| kind)
                    .collect();
                kinds.iter().all(Option::is_some) && kinds.contains(&Some(true))
            })
            .collect();
        // each column's left edge, the spacing before it; the last, the table's right edge, past the spacing after the last column
        let mut lefts = vec![across];
        for w in &widths {
            let last = lefts.last().copied().unwrap_or(0.0);
            lefts.push(last + w + pad + across);
        }
        // the cells' lines, and the rows as high as their highest cells
        let line_height = SIZE * scale * LEADING;
        let least_row = line_height + 2.0 * TABLE_VPAD;
        let mut rows = vec![least_row; count];
        let mut cells: Vec<GridCell> = placed
            .into_iter()
            .zip(numbers)
            .map(|((row, column, rows, columns, cell), number)| {
                // half a point more: a column as wide as its longest word, worked out in parts, may come out a hair narrower than it
                let inner = (lefts[column + columns] - lefts[column] - pad - across).max(1.0) + CELL_SLACK;
                let region = self.lay_out_region(&cell_blocks(cell), inner, scale);
                let one_line = region.height <= line_height * 1.5;
                // a column of numbers aligned on their last digits: the core's own look, for a table whose book gives none (an FB2, a
                // Word document, a book with no style sheets); a table with its book's style sheets is set as they say
                let place = if !table.own_lines
                    && cell.align.is_none()
                    && !cell.head
                    && columns == 1
                    && numeric[column]
                    && one_line
                    && number.is_some()
                {
                    // the block's width is known when the column's numbers are all laid out (below)
                    Place::Number(0.0)
                } else {
                    Place::Left
                };
                GridCell {
                    row,
                    column,
                    rows,
                    columns,
                    region,
                    head: cell.head || row < head,
                    place,
                    valign: cell.valign,
                    edges: cell.edges,
                    shade: cell.shade,
                }
            })
            .collect();
        let mut blocks = vec![0.0f32; columns];
        for cell in cells.iter().filter(|c| matches!(c.place, Place::Number(_))) {
            blocks[cell.column] = blocks[cell.column].max(cell.region.extent - cell.region.start);
        }
        for cell in &mut cells {
            if let Place::Number(block) = &mut cell.place {
                *block = blocks[cell.column];
            }
        }
        cells.sort_by_key(|c| c.rows);
        for cell in &cells {
            let height = cell.height().max(line_height) + 2.0 * TABLE_VPAD;
            let have: f32 = rows[cell.row..cell.row + cell.rows].iter().sum();
            if height > have {
                rows[cell.row + cell.rows - 1] += height - have;
            }
        }
        cells.sort_by_key(|c| (c.row, c.column));
        // cells apart: each row the spacing below the one above it (the spacing below the last is put after the table)
        for row in &mut rows {
            *row += down;
        }
        // lines collapsed where the cells meet (§17.6.2): one line, the cells' own resolved as §17.6.2.1 says
        if table.own_lines && table.spacing.is_none() {
            collapse_edges(&mut cells);
        }
        let grid = Grid {
            rows,
            lefts,
            cells,
            head,
            scale,
            own_lines: table.own_lines,
            frame: table.frame,
            rtl: table.rtl,
            gap: (across, down),
        };
        // a group of rows a cell spans, taller than a page, cannot be kept on one; a single row taller than a page is broken across
        // pages (`put_broken_row`)
        let mut row = 0;
        while row < count {
            let end = grid.group_end(row);
            if end > row + 1 && grid.rows[row..end].iter().sum::<f32>() > page {
                return None;
            }
            row = end;
        }
        Some(grid)
    }

    /// A table laid out as a grid (`grid`); one that does not fit the width of the text even at `TABLE_SMALLEST` of its size, or has a
    /// row taller than a page, is set a row a line, its cells parted by a bar, as before.
    /// The grid of `table` (`grid`), or, when a row of it with pictures in its cells is taller than a page, the grid of it with no
    /// pictures in its cells, as it was laid out before they were kept there: for now, until a row is broken across pages (as
    /// WeasyPrint breaks one inside its cells: `layout/table.py`, `resume_at`). The Tractatus, a table set as its page: seven
    /// figures and their text in one cell made a row of 765 points on a page of 548, and the whole table was set a row a line.
    pub(super) fn grid_or_without_pictures(&self, table: &Table, room: f32, page: f32) -> Option<Grid> {
        self.grid(table, room, page).or_else(|| {
            let mut plain = table.clone();
            let mut removed = false;
            for cell in plain.rows.iter_mut().flat_map(|r| &mut r.cells) {
                let before = cell.blocks.len();
                cell.blocks.retain(|b| !matches!(b, Block::Picture(..)));
                removed |= cell.blocks.len() != before;
            }
            removed.then(|| self.grid(&plain, room, page)).flatten()
        })
    }

    /// The height of the start of a table as it will be laid out: its header and its first group of rows (no more than half a page);
    /// two lines for one set as text or a row a line.
    pub(super) fn table_start(&self, table: &Table) -> f32 {
        let lines = SIZE * LEADING * 2.0;
        let (_, room) = self.span_of(&self.table_insets(table));
        let page = self.bottom() - self.top;
        let Some(grid) = self.grid_or_without_pictures(table, room, page) else {
            return lines;
        };
        let mut end = grid.group_end(0);
        while end < grid.head {
            end = grid.group_end(end);
        }
        if end < grid.rows.len() && end == grid.head {
            end = grid.group_end(end);
        }
        grid.rows[..end].iter().sum::<f32>().clamp(lines, page / 2.0)
    }

    pub(super) fn table(&mut self, table: &Table) {
        self.after_table = None;
        let style = Style::verse();
        let (left, room) = self.span_of(&self.table_insets(table));
        // a table of one column is a book's way to set a block apart (an epigraph and its author), not a grid: its lines as text
        if table
            .rows
            .iter()
            .all(|r| r.cells.iter().map(|c| c.columns.max(1)).sum::<usize>() <= 1)
        {
            for cell in table.rows.iter().flat_map(|r| &r.cells) {
                for spans in &cell.paragraphs {
                    let spans: Vec<Span> = spans
                        .iter()
                        .map(|s| Span {
                            bold: s.bold || cell.bold,
                            ..s.clone()
                        })
                        .collect();
                    self.paragraph(&spans, &style);
                }
            }
            return;
        }
        match self.grid_or_without_pictures(table, room, self.bottom() - self.top) {
            Some(grid) => self.put_grid(&grid, left),
            None => {
                for row in &table.rows {
                    let font = font_of(&Span::default(), &style);
                    let mut units: Vec<Unit> = Vec::new();
                    for (i, cell) in row.cells.iter().enumerate() {
                        if i > 0 {
                            if let Some(last) = units.last_mut() {
                                last.space = true;
                            }
                            // the bar is no word of the text
                            units.push(Unit {
                                width: width(TABLE_BAR, &font),
                                pieces: vec![(TABLE_BAR.to_string(), font.clone(), Lift::default())],
                                space: true,
                                more: true,
                                ..Unit::default()
                            });
                        }
                        // its paragraphs one after another, a space between them
                        for spans in &cell.paragraphs {
                            if let Some(last) = units.last_mut()
                                && !last.is_bar()
                            {
                                last.space = true;
                            }
                            let mut more = units_of(spans, &style, room);
                            for unit in &mut more {
                                fit_formulas(unit, room);
                            }
                            units.extend(more);
                        }
                    }
                    let insets = self.table_insets(table);
                    self.paragraph_of(units, false, &style, &insets, false);
                }
            }
        }
    }

    /// The rows of a grid on the pages: a group of rows a cell spans is kept on one page; a page the table goes on to starts with its
    /// header rows again (drawn, not counted again among the words).
    pub(super) fn put_grid(&mut self, grid: &Grid, left: f32) {
        let mut row = 0;
        let mut first = true;
        while row < grid.rows.len() {
            let end = grid.group_end(row);
            let height: f32 = grid.rows[row..end].iter().sum();
            if self.full() {
                return;
            }
            // a row taller than a page: broken across pages, from where this one has room (CSS Fragmentation 3: a row may break)
            if end == row + 1 && height > self.bottom() - self.top {
                if first {
                    self.place_marks();
                    first = false;
                }
                self.put_broken_row(grid, left, row);
                row = end;
                continue;
            }
            if self.y + height > self.bottom() && !self.page.page.is_empty() {
                self.new_page();
                if self.full() {
                    return;
                }
                // the header again, when it is not the rows that come next
                if row >= grid.head
                    && grid.head > 0
                    && self.y + grid.rows[..grid.head].iter().sum::<f32>() + height <= self.bottom()
                {
                    self.put_rows(grid, left, 0..grid.head, false);
                }
            }
            if first {
                self.place_marks();
                first = false;
            }
            self.put_rows(grid, left, row..end, true);
            row = end;
        }
        // the spacing below its last row, when its cells stand apart
        self.y += grid.gap.1;
        self.after_table = Some(self.y);
        self.y += SIZE * 0.4;
    }

    /// The lines a book gives the sides (top, right, bottom, left) of the box `x`, `y`, `w`, `h` (a cell, a table).
    pub(super) fn edges(&mut self, edges: [Option<Edge>; 4], (x, y, w, h): (f32, f32, f32, f32)) {
        let ends = [
            ((x, y), (x + w, y)),
            ((x + w, y), (x + w, y + h)),
            ((x, y + h), (x + w, y + h)),
            ((x, y), (x, y + h)),
        ];
        for (edge, (from, to)) in edges.into_iter().zip(ends) {
            if let Some(edge) = edge {
                self.page.page.line(from, to, edge.colour, edge.width);
            }
        }
    }

    /// One cell of a grid put at height `y`, `h` high, left of the table at `left`: its box, its lines, and `region` (its content, or a
    /// piece of it when its row is broken across pages: then put at the cell's top, its words numbered from `base`). Gives the words
    /// it put in the page's text.
    pub(super) fn put_cell(
        &mut self,
        grid: &Grid,
        cell: &GridCell,
        (left, y, h): (f32, f32, f32),
        (region, base): (&Region, Option<usize>),
        count: bool,
    ) -> String {
        // the spacing between cells apart (`Grid::gap`): after each column, and above each row
        let (across, down) = grid.gap;
        let w = grid.lefts[cell.column + cell.columns] - grid.lefts[cell.column] - across;
        // right to left: the first column at the right, each cell where its mirror is
        let x = if grid.rtl {
            left + grid.lefts.last().copied().unwrap_or(0.0) - grid.lefts[cell.column + cell.columns] + across
        } else {
            left + grid.lefts[cell.column]
        };
        let (y, h) = (y + down, h - down);
        if grid.own_lines {
            // the book's background and the lines of the sides it gives, no others
            if let Some(shade) = cell.shade {
                self.page.page.rect(x, y, w, h, Some(shade), None);
            }
            self.edges(cell.edges, (x, y, w, h));
        } else {
            let shade = cell.head.then_some(TABLE_HEAD_SHADE);
            self.page.page.rect(x, y, w, h, shade, Some((TABLE_LINE, 0.5)));
        }
        // the room left under its content in a row higher than it is, and how much of it goes above it; a piece of a broken row
        // at the top
        let spare = (h - 2.0 * TABLE_VPAD - region.height).max(0.0);
        let drop = match (base, cell.valign) {
            (Some(_), _) | (None, VAlign::Top) => 0.0,
            (None, VAlign::Middle) => spare / 2.0,
            (None, VAlign::Bottom) => spare,
        };
        let inner = w - 2.0 * TABLE_PAD;
        // a column of numbers: their block in the middle of the cell, each at its right (aligned on its last digit)
        let shift = match cell.place {
            // the number's own width, wherever its book placed it in the cell (Springer centres its numbers)
            Place::Number(block) => {
                let own = cell.region.extent - cell.region.start;
                ((inner - block) / 2.0).max(0.0) + (block - own).max(0.0) - cell.region.start
            }
            _ => 0.0,
        };
        // its words in the page's text a row a line: its text kept apart from the page's while it is put
        let text = std::mem::take(&mut self.page.text);
        let (cx, cy) = (x + TABLE_PAD + shift, y + drop + TABLE_VPAD);
        match base {
            Some(base) => self.put_region_from(region, cx, cy, count, base),
            None => self.put_region(region, cx, cy, count),
        }
        std::mem::replace(&mut self.page.text, text)
    }

    /// A row taller than a page (`put_grid`), broken across pages: each of its cells cut between its lines, at its own last cut the
    /// room left holds (as WeasyPrint breaks each cell of a row, `layout/table.py`), the top put here as a row reaching the page's
    /// foot, the rest on the next page under the header drawn again; the words numbered as in the whole row, the count moved on once
    /// all of it is put. A cell with no line that fits an empty page (a picture taller than it) is cut at the foot.
    pub(super) fn put_broken_row(&mut self, grid: &Grid, left: f32, row: usize) {
        let cells: Vec<&GridCell> = grid.cells.iter().filter(|c| c.row == row).collect();
        let start = self.words;
        let mut bases = Vec::with_capacity(cells.len());
        let mut total = 0;
        for cell in &cells {
            bases.push(start + total);
            total += cell.region.words;
        }
        let mut pieces: Vec<Region> = cells.iter().map(|c| c.region.clone()).collect();
        while !self.full() {
            let room = self.bottom() - self.y;
            let need = pieces.iter().map(|p| p.height).fold(0.0, f32::max) + 2.0 * TABLE_VPAD + grid.gap.1;
            if need <= room {
                self.put_pieces(grid, (left, need), &cells, &pieces, &bases);
                break;
            }
            let inner = room - 2.0 * TABLE_VPAD - grid.gap.1;
            let empty_page = self.page.page.is_empty();
            let mut tops = Vec::with_capacity(pieces.len());
            let mut rests = Vec::with_capacity(pieces.len());
            for piece in &pieces {
                let at = if piece.height <= inner {
                    piece.height
                } else {
                    piece
                        .cut_within(inner)
                        .unwrap_or(if empty_page { inner.max(0.0) } else { 0.0 })
                };
                let (top, rest) = piece.split(at);
                tops.push(top);
                rests.push(rest);
            }
            if tops.iter().all(|t| t.height <= 0.0) {
                // nothing of it fits what is left of this page: on the next (an empty page always takes some)
                if empty_page {
                    break;
                }
                self.next_page_of(grid, left, row);
                continue;
            }
            self.put_pieces(grid, (left, room), &cells, &tops, &bases);
            // the next page's place: the first word of the row not yet put
            self.words = rests
                .iter()
                .zip(&bases)
                .filter_map(|(rest, base)| rest.page.numbers.iter().flatten().min().map(|n| base + n))
                .min()
                .unwrap_or(start + total);
            pieces = rests;
            self.next_page_of(grid, left, row);
        }
        self.words = start + total;
    }

    /// A new page for the rest of a row (`put_broken_row`), the table's header drawn on it again.
    fn next_page_of(&mut self, grid: &Grid, left: f32, row: usize) {
        self.new_page();
        if !self.full() && row >= grid.head && grid.head > 0 {
            self.put_rows(grid, left, 0..grid.head, false);
        }
    }

    /// Pieces of a row's cells (`put_broken_row`) put as a row `height` high at the current height, a row a line in the page's text.
    fn put_pieces(
        &mut self,
        grid: &Grid,
        (left, height): (f32, f32),
        cells: &[&GridCell],
        pieces: &[Region],
        bases: &[usize],
    ) {
        let y = self.y;
        let mut words: Vec<String> = Vec::new();
        for ((cell, piece), base) in cells.iter().zip(pieces).zip(bases) {
            let own = self.put_cell(grid, cell, (left, y, height), (piece, Some(*base)), true);
            words.extend(own.split_whitespace().map(str::to_string));
        }
        self.starting = false;
        if !words.is_empty() {
            if !self.page.text.is_empty() && !self.page.text.ends_with('\n') {
                self.page.text.push('\n');
            }
            self.page.text.push_str(&words.join(" "));
            self.page.text.push('\n');
        }
        self.y = y + height;
    }

    /// Rows `rows` of a grid at the current height: each cell's box and its lines; the words counted when `count` (not for a header
    /// drawn again).
    pub(super) fn put_rows(&mut self, grid: &Grid, left: f32, rows: std::ops::Range<usize>, count: bool) {
        let top = self.y;
        let tops: Vec<f32> = grid
            .rows
            .iter()
            .scan(0.0, |y, h| {
                let at = *y;
                *y += h;
                Some(at)
            })
            .collect();
        let origin = tops.get(rows.start).copied().unwrap_or(0.0);
        let mut text_of_rows: Vec<Vec<String>> = vec![Vec::new(); rows.len()];
        for cell in grid.cells.iter().filter(|c| rows.contains(&c.row)) {
            let y = top + tops[cell.row] - origin;
            let h: f32 = grid.rows[cell.row..cell.row + cell.rows].iter().sum();
            let own = self.put_cell(grid, cell, (left, y, h), (&cell.region, None), count);
            text_of_rows[cell.row - rows.start].extend(own.split_whitespace().map(str::to_string));
        }
        self.starting = false;
        // the lines round the table its book gives: its sides along the rows on this page, its top above its first row (and above
        // its header drawn again), its bottom below its last
        if grid.own_lines {
            let right = left + grid.lefts.last().copied().unwrap_or(0.0);
            let bottom = top + grid.rows[rows.clone()].iter().sum::<f32>();
            let [above, after, below, before] = grid.frame;
            self.edges(
                [
                    above.filter(|_| rows.start == 0),
                    after,
                    below.filter(|_| rows.end == grid.rows.len()),
                    before,
                ],
                (left, top, right - left, bottom - top),
            );
        }
        // a heavier line under the header rows (here, or drawn again at the top of a page)
        if !grid.own_lines && grid.head > 0 && rows.contains(&(grid.head - 1)) {
            let y = top + tops[grid.head - 1] + grid.rows[grid.head - 1] - origin;
            let right = left + grid.lefts.last().copied().unwrap_or(0.0);
            self.page.page.line((left, y), (right, y), TABLE_LINE, TABLE_HEAD_LINE);
        }
        // the page's text: a row a line
        for words in text_of_rows.into_iter().filter(|w| !w.is_empty()) {
            if !self.page.text.is_empty() && !self.page.text.ends_with('\n') {
                self.page.text.push('\n');
            }
            self.page.text.push_str(&words.join(" "));
        }
        self.page.text.push('\n');
        self.y = top + grid.rows[rows].iter().sum::<f32>();
    }
}
