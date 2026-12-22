//! Tables: `mtable`, `mtr`, `mtd` (MathML Core 3.5) and MathML 3's `mlabeledtr`, with the attributes of MathML 3 (3.5.1.2,
//! 3.5.2.2, 3.5.3.2) that the books write.
//!
//! MathML Core lays a table out as CSS does (`mtable { display: inline-table; math-style: compact }`, `mtr { display:
//! table-row }`, `mtd { display: table-cell; text-align: center; padding: 0.5ex 0.4em }`), "the center of the table aligned with
//! the math axis", and each cell's content as an `mrow`. It leaves the table algorithm to CSS; what of CSS's applies to a
//! table of formulas is done here: cells placed in a grid by HTML's rules (`columnspan` read as `colspan`, a `rowspan` of 0 to
//! the last row, a span past the last row cut there), a column as wide as its widest cell, a row as tall as its cells aligned
//! on their baselines, a cell that spans more given the excess evenly (columns) or to its last row.
//!
//! MathML 3's attributes, which Core dropped and the books carry (math/docs/tables.md counts them): `columnalign` and
//! `rowalign` on the table (a list per column or row, the last repeated), on a row and on a cell; `columnspacing` and
//! `rowspacing` (a list per gap) as the space between the cells' contents, where Core's padding gives 0.8em and 1ex, the
//! same as MathML 3's defaults; `frame`, `framespacing`, `columnlines` and `rowlines` (`none`, `solid`, `dashed`); `align`
//! (`axis` by default, as in Core; `top`, `bottom`, `center`, `baseline`, and a row number); `equalrows` and `equalcolumns`;
//! `displaystyle` (Core's presentational hint); `mlabeledtr`'s label as a column of its own at the `side` the table gives,
//! `minlabelspacing` from the table; MathML 2's alignment groups as the books write them (`maligngroup` in a cell, `groupalign`
//! on the table or the cell: `align_groups`). Not read: `columnwidth` and `width` (no book of the test corpus gives them),
//! `malignmark`.

use super::{Laid, Layout, LayoutError};
use crate::limits::{MAX_CELLS, MAX_TABLE_COLUMNS, MAX_TABLE_ROWS};
use crate::output::drawing::{Item, Rule};
use crate::read::attr::parse_length;
use crate::read::{Attr, Element, Node, NodeId, Value};
use crate::style::Style;

/// How a cell stands in its column (`columnalign`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ColumnAlign {
    Left,
    Center,
    Right,
}

impl ColumnAlign {
    fn parse(word: &str) -> Option<Self> {
        Some(match word.to_ascii_lowercase().as_str() {
            "left" => Self::Left,
            "center" => Self::Center,
            "right" => Self::Right,
            _ => return None,
        })
    }
}

/// How a cell stands in its row (`rowalign`); `axis` aligns the cells' axes, which for cells of one font size is their
/// baselines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowAlign {
    Top,
    Bottom,
    Center,
    Baseline,
}

impl RowAlign {
    fn parse(word: &str) -> Option<Self> {
        Some(match word.to_ascii_lowercase().as_str() {
            "top" => Self::Top,
            "bottom" => Self::Bottom,
            "center" => Self::Center,
            "baseline" | "axis" => Self::Baseline,
            _ => return None,
        })
    }
}

/// A line between rows or columns, or round the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    None,
    Solid,
    Dashed,
}

impl Line {
    fn parse(word: &str) -> Option<Self> {
        Some(match word.to_ascii_lowercase().as_str() {
            "none" => Self::None,
            "solid" => Self::Solid,
            "dashed" => Self::Dashed,
            _ => return None,
        })
    }
}

/// A space-separated list of MathML 3 (2.1.5): the entry for row, column or gap `index`, the last repeated past the end.
#[derive(Debug, Default)]
struct List<'a>(Vec<&'a str>);

impl<'a> List<'a> {
    fn of(node: &'a Node, attr: Attr) -> Self {
        Self(
            node.attrs
                .text(attr)
                .map(|t| t.split_ascii_whitespace().collect())
                .unwrap_or_default(),
        )
    }

    fn at(&self, index: usize) -> Option<&'a str> {
        self.0.get(index).or(self.0.last()).copied()
    }
}

/// A cell laid out and placed in the grid.
struct Cell {
    id: NodeId,
    laid: Laid,
    row: usize,
    column: usize,
    rows: usize,
    columns: usize,
    column_align: ColumnAlign,
    row_align: RowAlign,
}

impl Layout<'_> {
    /// A length of a table's attribute list, in em of the formula for a table of font size `scale`; `None` for one that does
    /// not parse or is relative to nothing here (a percentage), so that the default is taken.
    fn table_length(&self, word: Option<&str>, scale: f32) -> Option<f32> {
        let length = parse_length(word?)?;
        self.length(length, scale).filter(|v| v.is_finite()).map(|v| v.max(0.0))
    }

    /// Lays out `mtable` `id` (see the module).
    pub fn table(&mut self, id: NodeId, style: &Style) -> Result<Laid, LayoutError> {
        let math = self.math;
        let Some(table) = math.node(id) else {
            return Ok(Laid::default());
        };
        let scale = style.scale;
        let rows = self.in_flow(id);
        if rows.len() > MAX_TABLE_ROWS {
            return Err(LayoutError::TooLarge);
        }
        let column_aligns = List::of(table, Attr::ColumnAlign);
        let row_aligns = List::of(table, Attr::RowAlign);

        // the grid: each cell at the first column of its row no cell above it reaches into (HTML's algorithm for rows)
        let mut cells: Vec<Cell> = Vec::new();
        let mut labels: Vec<(usize, Laid)> = Vec::new();
        // how far down each column is taken by a cell of a row above, as the first row it is free again
        let mut busy: Vec<usize> = Vec::new();
        for (r, &row_id) in rows.iter().enumerate() {
            let Some(row) = math.node(row_id) else {
                continue;
            };
            let row_style = self.child_style(style, id, r, row_id);
            let row_columns = List::of(row, Attr::ColumnAlign);
            let row_align = row
                .attrs
                .text(Attr::RowAlign)
                .and_then(|t| t.split_ascii_whitespace().next());
            let mut column = 0usize;
            for (k, &cell_id) in row.children.iter().enumerate() {
                let Some(cell) = math.node(cell_id) else {
                    continue;
                };
                let cell_style = self.child_style(&row_style, row_id, k, cell_id);
                let laid = self.row(cell_id, &cell_style)?;
                let laid = self.background(cell_id, &cell_style, laid);
                if k == 0 && row.element == Element::Mlabeledtr {
                    labels.push((r, laid));
                    continue;
                }
                while busy.get(column).is_some_and(|&free| free > r) {
                    column += 1;
                }
                let span = |attr| match cell.attrs.get(attr) {
                    Some(Value::Span(n)) => *n as usize,
                    _ => 1,
                };
                let columns = span(Attr::ColumnSpan).max(1);
                let left = rows.len() - r;
                let down = match span(Attr::RowSpan) {
                    0 => left,
                    n => n.min(left),
                };
                if column + columns > MAX_TABLE_COLUMNS {
                    return Err(LayoutError::TooLarge);
                }
                if busy.len() < column + columns {
                    busy.resize(column + columns, 0);
                }
                for free in busy.iter_mut().skip(column).take(columns) {
                    *free = r + down;
                }
                let own = |attr| cell.attrs.text(attr).and_then(|t| t.split_ascii_whitespace().next());
                let column_align = own(Attr::ColumnAlign)
                    .or_else(|| row_columns.at(column))
                    .or_else(|| column_aligns.at(column))
                    .and_then(ColumnAlign::parse)
                    .unwrap_or(ColumnAlign::Center);
                let row_align = own(Attr::RowAlign)
                    .or(row_align)
                    .or_else(|| row_aligns.at(r))
                    .and_then(RowAlign::parse)
                    .unwrap_or(RowAlign::Baseline);
                cells.push(Cell {
                    id: cell_id,
                    laid,
                    row: r,
                    column,
                    rows: down,
                    columns,
                    column_align,
                    row_align,
                });
                column += columns;
            }
        }
        let (n_rows, n_columns) = (rows.len(), busy.len());
        if (n_rows as u64) * (n_columns as u64) > MAX_CELLS {
            return Err(LayoutError::TooLarge);
        }
        align_groups(math, table, &mut cells, n_columns);

        // spacing: between the columns and rows as `columnspacing` and `rowspacing` say (MathML 3's defaults, 0.8em and 1ex,
        // are Core's padding of two cells); round the table Core's padding (0.4em, 0.5ex), or `framespacing` with a frame
        let ex = self.constants.x_height * scale;
        let column_spacing = List::of(table, Attr::ColumnSpacing);
        let row_spacing = List::of(table, Attr::RowSpacing);
        let column_gaps: Vec<f32> = (0..n_columns.saturating_sub(1))
            .map(|j| self.table_length(column_spacing.at(j), scale).unwrap_or(0.8 * scale))
            .collect();
        let row_gaps: Vec<f32> = (0..n_rows.saturating_sub(1))
            .map(|i| self.table_length(row_spacing.at(i), scale).unwrap_or(ex))
            .collect();
        let frame = table
            .attrs
            .text(Attr::Frame)
            .and_then(Line::parse)
            .unwrap_or(Line::None);
        let frame_spacing = List::of(table, Attr::FrameSpacing);
        let (outer_x, outer_y) = if frame == Line::None {
            (0.4 * scale, 0.5 * ex)
        } else {
            (
                self.table_length(frame_spacing.0.first().copied(), scale)
                    .unwrap_or(0.4 * scale),
                self.table_length(frame_spacing.0.get(1).copied(), scale)
                    .unwrap_or(0.5 * ex),
            )
        };

        // the columns' widths: the widest cell of one column, then the excess of a wider spanning cell spread evenly
        let mut widths = vec![0.0f32; n_columns];
        for cell in cells.iter().filter(|c| c.columns == 1) {
            if let Some(w) = widths.get_mut(cell.column) {
                *w = w.max(cell.laid.width);
            }
        }
        for cell in cells.iter().filter(|c| c.columns > 1) {
            let have = span_size(&widths, &column_gaps, cell.column, cell.columns);
            let excess = cell.laid.width - have;
            if excess > 0.0 {
                let each = excess / cell.columns as f32;
                for w in widths.iter_mut().skip(cell.column).take(cell.columns) {
                    *w += each;
                }
            }
        }
        if table.attrs.bool(Attr::EqualColumns) == Some(true) {
            let widest = widths.iter().copied().fold(0.0f32, f32::max);
            widths.iter_mut().for_each(|w| *w = widest);
        }

        // the rows' heights: the cells aligned on their baselines give an ascent and a descent, the others a height, which
        // when larger deepens the row; a cell spanning rows deepens its last one
        let mut ascents = vec![0.0f32; n_rows];
        let mut descents = vec![0.0f32; n_rows];
        let mut others = vec![0.0f32; n_rows];
        for cell in cells.iter().filter(|c| c.rows == 1) {
            let (a, d) = (cell.laid.ascent, cell.laid.descent);
            if cell.row_align == RowAlign::Baseline {
                if let Some(x) = ascents.get_mut(cell.row) {
                    *x = x.max(a);
                }
                if let Some(x) = descents.get_mut(cell.row) {
                    *x = x.max(d);
                }
            } else if let Some(x) = others.get_mut(cell.row) {
                *x = x.max(a + d);
            }
        }
        for (r, label) in &labels {
            if let Some(x) = ascents.get_mut(*r) {
                *x = x.max(label.ascent);
            }
            if let Some(x) = descents.get_mut(*r) {
                *x = x.max(label.descent);
            }
        }
        for r in 0..n_rows {
            let (Some(a), Some(d), Some(o)) = (ascents.get(r), descents.get_mut(r), others.get(r)) else {
                continue;
            };
            if *o > a + *d {
                *d = o - a;
            }
        }
        let mut heights: Vec<f32> = ascents.iter().zip(&descents).map(|(a, d)| a + d).collect();
        for cell in cells.iter().filter(|c| c.rows > 1) {
            let have = span_size(&heights, &row_gaps, cell.row, cell.rows);
            let excess = cell.laid.ascent + cell.laid.descent - have;
            let last = cell.row + cell.rows - 1;
            if excess > 0.0
                && let (Some(h), Some(d)) = (heights.get_mut(last), descents.get_mut(last))
            {
                *h += excess;
                *d += excess;
            }
        }
        if table.attrs.bool(Attr::EqualRows) == Some(true) {
            let tallest = heights.iter().copied().fold(0.0f32, f32::max);
            for (h, d) in heights.iter_mut().zip(descents.iter_mut()) {
                *d += tallest - *h;
                *h = tallest;
            }
        }

        // where the columns and rows start: x from the table's left edge, y down from its top
        let lefts = starts(&widths, &column_gaps, outer_x);
        let tops = starts(&heights, &row_gaps, outer_y);
        let grid_width = lefts
            .last()
            .zip(widths.last())
            .map_or(2.0 * outer_x, |(x, w)| x + w + outer_x);
        let total = tops
            .last()
            .zip(heights.last())
            .map_or(2.0 * outer_y, |(y, h)| y + h + outer_y);

        // the labels (`mlabeledtr`): a column of their own beside the grid, `minlabelspacing` away
        let label_width = labels.iter().map(|(_, l)| l.width).fold(0.0f32, f32::max);
        let label_gap = if labels.is_empty() {
            0.0
        } else {
            table
                .attrs
                .length(Attr::MinLabelSpacing)
                .and_then(|l| self.length(l, scale))
                .unwrap_or(0.8 * scale)
                .max(0.0)
        };
        let labels_left = table
            .attrs
            .text(Attr::Side)
            .is_some_and(|s| s.trim().to_ascii_lowercase().starts_with("left"));
        let grid_x = if labels_left && !labels.is_empty() {
            label_width + label_gap
        } else {
            0.0
        };
        let width = grid_width
            + if labels.is_empty() {
                0.0
            } else {
                label_width + label_gap
            };

        // the table on the line: its centre on the axis unless `align` says otherwise (MathML 3, 3.5.1.2)
        let ascent = self.table_ascent(table, total, &tops, &heights, &ascents, scale);
        let mut laid = Laid::sized(width, ascent, total - ascent);
        let block = |start: usize, n: usize, starts: &[f32], sizes: &[f32], gaps: &[f32]| {
            (
                starts.get(start).copied().unwrap_or(0.0),
                span_size(sizes, gaps, start, n),
            )
        };
        // where a cell spans across a line between columns (row by row) or between rows (column by column): no line there
        let mut across_columns = vec![false; n_rows * n_columns];
        let mut across_rows = vec![false; n_rows * n_columns];
        for cell in &cells {
            for r in cell.row..cell.row + cell.rows {
                for c in cell.column..cell.column + cell.columns {
                    if c + 1 < cell.column + cell.columns
                        && let Some(x) = across_columns.get_mut(r * n_columns + c)
                    {
                        *x = true;
                    }
                    if r + 1 < cell.row + cell.rows
                        && let Some(x) = across_rows.get_mut(r * n_columns + c)
                    {
                        *x = true;
                    }
                }
            }
        }
        for cell in cells {
            let (x0, w) = block(cell.column, cell.columns, &lefts, &widths, &column_gaps);
            let (y0, h) = block(cell.row, cell.rows, &tops, &heights, &row_gaps);
            let content = &cell.laid;
            let x = grid_x
                + x0
                + match cell.column_align {
                    ColumnAlign::Left => 0.0,
                    ColumnAlign::Center => (w - content.width) / 2.0,
                    ColumnAlign::Right => w - content.width,
                };
            let baseline = match cell.row_align {
                RowAlign::Baseline => y0 + ascents.get(cell.row).copied().unwrap_or(0.0),
                RowAlign::Top => y0 + content.ascent,
                RowAlign::Bottom => y0 + h - content.descent,
                RowAlign::Center => y0 + (h - content.ascent - content.descent) / 2.0 + content.ascent,
            };
            laid.put(cell.laid, x, ascent - baseline);
        }
        // a label stands at the outer side of its column: the right edge of a left one, the left edge of a right one
        for (r, label) in labels {
            let baseline = tops.get(r).copied().unwrap_or(0.0) + ascents.get(r).copied().unwrap_or(0.0);
            let x = if labels_left {
                label_width - label.width
            } else {
                grid_width + label_gap
            };
            laid.put(label, x, ascent - baseline);
        }
        if style.hidden {
            return Ok(laid);
        }

        // the lines: MathML 3 leaves their thickness and dashes to the renderer; the font's fraction rule (a pixel at least),
        // dashes of four rules' thickness with gaps of three
        let thickness = (self.constants.fraction_rule_thickness * scale).max(self.pixel());
        let mut rules = Rules {
            items: Vec::new(),
            thickness,
            colour: style.colour,
            x: grid_x,
            y: -ascent,
        };
        let column_lines = List::of(table, Attr::ColumnLines);
        for j in 0..n_columns.saturating_sub(1) {
            let line = column_lines.at(j).and_then(Line::parse).unwrap_or(Line::None);
            if line == Line::None {
                continue;
            }
            let (Some(left), Some(w), Some(gap)) = (lefts.get(j), widths.get(j), column_gaps.get(j)) else {
                continue;
            };
            let x = left + w + gap / 2.0;
            // row by row, joined where no cell spans across it
            let mut run: Option<f32> = None;
            for r in 0..=n_rows {
                let open = r < n_rows && !across_columns.get(r * n_columns + j).copied().unwrap_or(false);
                let edge = |r: usize| match r {
                    0 => 0.0,
                    r if r >= n_rows => total,
                    r => tops.get(r).copied().unwrap_or(0.0) - row_gaps.get(r - 1).copied().unwrap_or(0.0) / 2.0,
                };
                match (open, run) {
                    (true, None) => run = Some(edge(r)),
                    (false, Some(from)) => {
                        rules.vertical(x, from, edge(r), line);
                        run = None;
                    }
                    _ => {}
                }
            }
        }
        let row_lines = List::of(table, Attr::RowLines);
        for i in 0..n_rows.saturating_sub(1) {
            let line = row_lines.at(i).and_then(Line::parse).unwrap_or(Line::None);
            if line == Line::None {
                continue;
            }
            let (Some(top), Some(h), Some(gap)) = (tops.get(i), heights.get(i), row_gaps.get(i)) else {
                continue;
            };
            let y = top + h + gap / 2.0;
            let mut run: Option<f32> = None;
            for c in 0..=n_columns {
                let open = c < n_columns && !across_rows.get(i * n_columns + c).copied().unwrap_or(false);
                let edge = |c: usize| match c {
                    0 => 0.0,
                    c if c >= n_columns => grid_width,
                    c => lefts.get(c).copied().unwrap_or(0.0) - column_gaps.get(c - 1).copied().unwrap_or(0.0) / 2.0,
                };
                match (open, run) {
                    (true, None) => run = Some(edge(c)),
                    (false, Some(from)) => {
                        rules.horizontal(y, from, edge(c), line);
                        run = None;
                    }
                    _ => {}
                }
            }
        }
        if frame != Line::None {
            let t = thickness;
            rules.horizontal(t / 2.0, 0.0, grid_width, frame);
            rules.horizontal(total - t / 2.0, 0.0, grid_width, frame);
            rules.vertical(t / 2.0, 0.0, total, frame);
            rules.vertical(grid_width - t / 2.0, 0.0, total, frame);
        }
        self.count_glyphs(rules.items.len())?;
        laid.items.extend(rules.items);
        Ok(laid)
    }

    /// The ascent of a table `total` high whose rows start at `tops` and are `heights` high with their baselines `ascents`
    /// below their tops, placed as its `align` says (MathML 3, 3.5.1.2): `axis` (the default, and MathML Core's only way) its
    /// centre on the axis; `center` and `baseline` its centre on the baseline; `top` and `bottom` that edge on the baseline;
    /// with a row number (from 1, or from the bottom when negative) that row instead, its baseline for `baseline` and `axis`.
    fn table_ascent(
        &self,
        table: &Node,
        total: f32,
        tops: &[f32],
        heights: &[f32],
        ascents: &[f32],
        scale: f32,
    ) -> f32 {
        let axis = self.constants.axis_height * scale;
        let mut words = table.attrs.text(Attr::Align).unwrap_or("").split_ascii_whitespace();
        let how = words.next().map(str::to_ascii_lowercase);
        let row = words.next().and_then(|n| n.parse::<i64>().ok()).and_then(|n| {
            let rows = tops.len() as i64;
            let index = if n < 0 { rows + n } else { n - 1 };
            (n != 0 && (0..rows).contains(&index)).then_some(index as usize)
        });
        match (how.as_deref(), row) {
            (Some(how), Some(r)) => {
                let top = tops.get(r).copied().unwrap_or(0.0);
                let height = heights.get(r).copied().unwrap_or(0.0);
                match how {
                    "top" => top,
                    "bottom" => top + height,
                    "center" => top + height / 2.0,
                    "baseline" | "axis" => top + ascents.get(r).copied().unwrap_or(0.0),
                    _ => total / 2.0 + axis,
                }
            }
            (Some("top"), None) => 0.0,
            (Some("bottom"), None) => total,
            (Some("center" | "baseline"), None) => total / 2.0,
            _ => total / 2.0 + axis,
        }
    }
}

/// The rules of a table's lines, made in the table's own place (x from the grid's left edge, y down from the table's top) and
/// kept in the formula's.
struct Rules {
    items: Vec<Item>,
    thickness: f32,
    colour: Option<crate::style::Rgb>,
    /// Where the grid's left edge and the table's top are in the box laid out.
    x: f32,
    y: f32,
}

impl Rules {
    /// A line down at `x`, from `from` to `to`.
    fn vertical(&mut self, x: f32, from: f32, to: f32, line: Line) {
        let t = self.thickness;
        for (a, b) in dashes(from, to, line, t) {
            self.push(x - t / 2.0, a, t, b - a);
        }
    }

    /// A line across at `y`, from `from` to `to`.
    fn horizontal(&mut self, y: f32, from: f32, to: f32, line: Line) {
        let t = self.thickness;
        for (a, b) in dashes(from, to, line, t) {
            self.push(a, y - t / 2.0, b - a, t);
        }
    }

    fn push(&mut self, x: f32, y: f32, width: f32, height: f32) {
        self.items.push(Item::Rule(Rule {
            x: self.x + x,
            y: self.y + y,
            width: width.max(0.0),
            height: height.max(0.0),
            colour: self.colour,
        }));
    }
}

/// The pieces of a line from `from` to `to`: the whole for a solid one; for a dashed one dashes four thicknesses long with
/// gaps of three, at most [`MAX_DASHES`] (longer dashes on a longer line).
fn dashes(from: f32, to: f32, line: Line, thickness: f32) -> Vec<(f32, f32)> {
    let length = to - from;
    if line != Line::Dashed || length <= 0.0 {
        return vec![(from, to)];
    }
    let period = (7.0 * thickness).max(length / MAX_DASHES as f32);
    let dash = period * 4.0 / 7.0;
    let count = ((length + period - dash) / period)
        .floor()
        .clamp(1.0, MAX_DASHES as f32) as usize;
    (0..count)
        .map(|k| {
            let a = from + k as f32 * period;
            (a, (a + dash).min(to))
        })
        .collect()
}

/// The most dashes of one dashed line: a dashed line of a long table has longer dashes, so that its rules stay few. Every rule
/// of a table counts against [`crate::limits::MAX_GLYPHS`] as a glyph does.
const MAX_DASHES: usize = 64;

/// MathML 3's alignment groups (3.5.5), as far as the books use them: a `maligngroup` among a cell's own children starts a
/// group, the content before the first being a group too; the groups of a column's cells are aligned across its rows, the
/// k-th group of each in a part as wide as the widest k-th group, each placed in its part as `groupalign` says (`left` by
/// default, `right`, `center`; `decimalpoint` as `right`: no mark is looked for): the cell's own list, else the table's list
/// for the column (`{right left} {left}`, a braced list per column, the last repeated). Such a cell fills its column. Not
/// done: `malignmark`, groups inside a cell's inner rows, `groupalign` of `mtr` and of `maligngroup` itself.
fn align_groups(math: &crate::read::Math, table: &Node, cells: &mut [Cell], n_columns: usize) {
    if cells.iter().all(|c| c.laid.marks.is_empty()) {
        return;
    }
    let table_lists: Vec<Vec<GroupAlign>> = table
        .attrs
        .text(Attr::GroupAlign)
        .map(|t| {
            t.split('}')
                .map(|part| {
                    part.split(|c: char| c == '{' || c.is_ascii_whitespace())
                        .filter(|w| !w.is_empty())
                        .map(GroupAlign::parse)
                        .collect::<Vec<_>>()
                })
                .filter(|l| !l.is_empty())
                .collect()
        })
        .unwrap_or_default();
    for column in 0..n_columns {
        let members: Vec<usize> = (0..cells.len())
            .filter(|&i| {
                cells
                    .get(i)
                    .is_some_and(|c| c.column == column && c.columns == 1 && !c.laid.marks.is_empty())
            })
            .collect();
        if members.is_empty() {
            continue;
        }
        // each member's groups: where they start and end in its row
        let bounds: Vec<Vec<f32>> = members
            .iter()
            .filter_map(|&i| cells.get(i))
            .map(|c| {
                let width = c.laid.width.max(0.0);
                let mut b = Vec::with_capacity(c.laid.marks.len() + 2);
                b.push(0.0f32);
                b.extend(c.laid.marks.iter().map(|m| m.clamp(0.0, width)));
                b.push(width);
                b
            })
            .collect();
        let groups = bounds.iter().map(|b| b.len() - 1).max().unwrap_or(0);
        let mut widths = vec![0.0f32; groups];
        for b in &bounds {
            for (k, w) in widths.iter_mut().enumerate() {
                if let (Some(a), Some(z)) = (b.get(k), b.get(k + 1)) {
                    *w = w.max(z - a);
                }
            }
        }
        let total: f32 = widths.iter().sum();
        let column_list = table_lists.get(column).or(table_lists.last());
        for (&i, b) in members.iter().zip(&bounds) {
            let Some(cell) = cells.get_mut(i) else {
                continue;
            };
            let own: Option<Vec<GroupAlign>> = math
                .node(cell.id)
                .and_then(|n| n.attrs.text(Attr::GroupAlign))
                .map(|t| t.split_ascii_whitespace().map(GroupAlign::parse).collect());
            let list = own.as_ref().or(column_list);
            let align = |k: usize| {
                list.and_then(|l| l.get(k).or(l.last()))
                    .copied()
                    .unwrap_or(GroupAlign::Left)
            };
            // where each group moves to
            let mut shifts = Vec::with_capacity(groups);
            let mut start = 0.0f32;
            for (k, w) in widths.iter().enumerate() {
                let a = b.get(k).copied().unwrap_or(0.0);
                let z = b.get(k + 1).copied().unwrap_or(a);
                let free = w - (z - a);
                let into = match align(k) {
                    GroupAlign::Left => 0.0,
                    GroupAlign::Center => free / 2.0,
                    GroupAlign::Right => free,
                };
                shifts.push(start + into - a);
                start += w;
            }
            let starts: Vec<f32> = b.iter().take(groups).copied().collect();
            let items = std::mem::take(&mut cell.laid.items);
            cell.laid.items = items
                .into_iter()
                .map(|item| {
                    let x = item.x();
                    // in the last group that starts at or before it
                    let k = starts.iter().rposition(|s| *s <= x + 1e-6).unwrap_or(0);
                    item.moved(shifts.get(k).copied().unwrap_or(0.0), 0.0)
                })
                .collect();
            cell.laid.width = total;
            cell.laid.marks.clear();
            cell.column_align = ColumnAlign::Left;
        }
    }
}

/// How a group stands in its part of the column (`groupalign`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GroupAlign {
    Left,
    Center,
    Right,
}

impl GroupAlign {
    fn parse(word: &str) -> Self {
        match word.to_ascii_lowercase().as_str() {
            "right" | "decimalpoint" => Self::Right,
            "center" => Self::Center,
            _ => Self::Left,
        }
    }
}

/// The size of `n` sizes from `start` and the gaps between them.
fn span_size(sizes: &[f32], gaps: &[f32], start: usize, n: usize) -> f32 {
    let inner: f32 = sizes.iter().skip(start).take(n).sum();
    let between: f32 = gaps.iter().skip(start).take(n.saturating_sub(1)).sum();
    inner + between
}

/// Where each of `sizes` starts, the first at `outer`, each after the one before and its gap.
fn starts(sizes: &[f32], gaps: &[f32], outer: f32) -> Vec<f32> {
    let mut at = outer;
    let mut out = Vec::with_capacity(sizes.len());
    for (i, size) in sizes.iter().enumerate() {
        out.push(at);
        at += size + gaps.get(i).copied().unwrap_or(0.0);
    }
    out
}
