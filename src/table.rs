//! Finds tables on pages that have text: by their lines where they have any, by how their words stand below one another where not.

use std::collections::HashMap;
use std::ops::Range;

use kurbo::Rect;

use crate::error::Error;
use crate::grid::{Grid, MOST_CELLS, NEAR, merged, overlap, top};
use crate::lines::{
    Bit, Line, Span, beside, cut, free, is_list, is_prose, lines, rivers, rows_of, rows_within,
    settle, stands_on_both, text,
};
use crate::page::{Area, MM};
use crate::pdf::Pdf;
use crate::reader::{Found, ReadOptions, Rule, Run, With};

/// How to look for tables.
#[derive(Clone, Debug, PartialEq)]
pub struct TableOptions {
    /// Looks only at this part of each page: its number does not count. None: all of the page.
    pub within: Option<Area>,
    /// Where columns part, in millimetres from the left edge of the page, for tables whose columns are not found by themselves. Empty: they are looked for.
    pub columns: Vec<f64>,
    /// Finds only tables whose cells have lines around them.
    pub only_lined: bool,
    /// A table that goes on at the top of the next page is one table, with its head once.
    pub over_pages: bool,
    /// How much of each page to read.
    pub read: ReadOptions,
}

impl Default for TableOptions {
    fn default() -> Self {
        Self {
            within: None,
            columns: Vec::new(),
            only_lined: false,
            over_pages: true,
            read: ReadOptions::default(),
        }
    }
}

/// A table on one page, or on several.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    /// Where it stands: once for each page it is on.
    pub places: Vec<Area>,
    /// How many rows it has.
    pub rows: usize,
    /// How many columns it has.
    pub columns: usize,
    /// Rows at its beginning that stand again at the top of its next pages, and are in here once. 0 if it is on one page only: nothing tells there what its head is.
    pub head: usize,
    /// All its cells, those with nothing in them too, by rows and then by columns. One that spans several rows or columns is here once.
    pub cells: Vec<Cell>,
}

/// A cell of a table.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    /// Its first row, from 0.
    pub row: usize,
    /// Its first column, from 0.
    pub column: usize,
    /// How many rows it spans: 1 mostly.
    pub rows: usize,
    /// How many columns it spans: 1 mostly.
    pub columns: usize,
    /// What is in it, with a new line where it has several.
    pub text: String,
    /// Where it stands.
    pub place: Area,
}

impl Table {
    /// The texts of the cells, row by row, as many in each row as the table has columns. That of a cell that spans several stands in its first row and column; the others are empty.
    pub fn texts(&self) -> Vec<Vec<String>> {
        let mut all = vec![vec![String::new(); self.columns]; self.rows];
        for cell in &self.cells {
            if let Some(to) = all.get_mut(cell.row).and_then(|r| r.get_mut(cell.column)) {
                to.clone_from(&cell.text);
            }
        }
        all
    }
}

impl Pdf {
    /// The tables on these pages, counted from 0, in the order people read them.
    pub fn tables(&self, pages: Range<usize>, options: &TableOptions) -> Result<Vec<Table>, Error> {
        let mut all: Vec<Table> = Vec::new();
        // The last table, if nothing but the foot of its page comes after it.
        let mut goes_on = false;
        for page in pages {
            let size = self.pages().get(page).ok_or(Error::NoPage(page))?;
            let found = self.read(page, &options.read, With::Rules)?;
            let sheet = Sheet::new(found, (size.width * MM, size.height * MM), options);
            let (tables, first, last) = sheet.tables(page, options);
            for (n, table) in tables.into_iter().enumerate() {
                let before = all.last_mut().filter(|_| n == 0 && first && goes_on);
                if let Some(before) = before.filter(|b| options.over_pages && b.fits(&table)) {
                    before.join(table);
                } else {
                    all.push(table);
                }
            }
            goes_on = last;
        }
        Ok(all)
    }
}

impl Table {
    /// Where its columns part, from its left edge, as far as cells tell.
    fn sides(&self, page: usize) -> Vec<f64> {
        let mut all: Vec<Option<f64>> = vec![None; self.columns + 1];
        for cell in self.cells.iter().filter(|c| c.place.page == page) {
            let (left, right) = (cell.place.left, cell.place.left + cell.place.width);
            for (n, at) in [(cell.column, left), (cell.column + cell.columns, right)] {
                if let Some(to) = all.get_mut(n) {
                    *to = Some(at);
                }
            }
        }
        all.into_iter().flatten().collect()
    }

    /// Whether another one, on the next page, is the same table: its columns are as many, and as wide.
    fn fits(&self, next: &Self) -> bool {
        let (Some(own), Some(to)) = (self.places.last(), next.places.first()) else {
            return false;
        };
        if self.columns != next.columns || own.page + 1 != to.page {
            return false;
        }
        let same = |a: f64, b: f64| (a - b).abs() < 2.0 + own.width * 0.01;
        let (a, b) = (self.sides(own.page), next.sides(to.page));
        // Pages for books have their text moved aside, one this way, the next that way.
        let all = a.iter().zip(&b);
        let moved = to.left - own.left;
        if a.len() == b.len() && all.clone().all(|(a, b)| same(a + moved, *b)) {
            return true;
        }
        // Without lines a column is as wide as what is in it: the same head says that it is one table.
        self.repeated(next) > 0
    }

    fn row(&self, row: usize) -> impl Iterator<Item = (usize, usize, &str)> {
        let own = self.cells.iter().filter(move |c| c.row == row);
        own.map(|c| (c.column, c.columns, c.text.as_str()))
    }

    /// How many rows another one begins with as this one does.
    fn repeated(&self, next: &Self) -> usize {
        let most = self.rows.min(next.rows).min(10);
        let same = |n: &usize| self.row(*n).eq(next.row(*n));
        let count = (0..most).take_while(same).count();
        // Not in the middle of a cell, and not only empty ones.
        let is_cut = |of: &Self| {
            let mut all = of.cells.iter();
            all.any(|c| c.row < count && c.row + c.rows > count)
        };
        let says = self
            .cells
            .iter()
            .any(|c| c.row < count && !c.text.is_empty());
        if is_cut(self) || is_cut(next) || !says {
            0
        } else {
            count
        }
    }

    fn join(&mut self, next: Self) {
        let again = self.repeated(&next);
        self.head = if self.places.len() == 1 {
            again
        } else {
            self.head.min(again)
        };
        let rows = self.rows;
        self.cells.extend(
            next.cells
                .into_iter()
                .filter(|c| c.row >= again)
                .map(|mut c| {
                    c.row = c.row - again + rows;
                    c
                }),
        );
        self.rows += next.rows - again;
        self.places.extend(next.places);
    }
}

/// Which way most of the text of a page runs, in quarters to the left.
#[derive(Clone, Copy)]
struct Way(u8, f64, f64);

impl Way {
    /// From the page to one on which the text stands upright.
    fn there(self, x: f64, y: f64) -> Span {
        let Self(turn, wide, high) = self;
        match turn {
            0 => (x, y),
            1 => (high - y, x),
            2 => (wide - x, high - y),
            _ => (y, wide - x),
        }
    }

    fn back(self, x: f64, y: f64) -> Span {
        let Self(turn, wide, high) = self;
        match turn {
            0 => (x, y),
            1 => (y, high - x),
            2 => (wide - x, high - y),
            _ => (wide - y, x),
        }
    }

    /// A box from corner to corner, on the page itself.
    fn area(self, page: usize, a: Span, b: Span) -> Area {
        let (a, b) = (self.back(a.0, a.1), self.back(b.0, b.1));
        Area {
            page,
            left: a.0.min(b.0) / MM,
            top: a.1.min(b.1) / MM,
            width: (a.0 - b.0).abs() / MM,
            height: (a.1 - b.1).abs() / MM,
        }
    }
}

/// A box that is this far from a line, in points, does not touch it.
const APART: f64 = 1.0;
/// So much is looked at for the boxes of a page: a drawing of very many is no table.
const MOST_STEPS: usize = 50_000_000;

/// A page to look for tables on.
struct Sheet {
    way: Way,
    bits: Vec<Bit>,
    /// Lines across and down, put together where they touch.
    across: Vec<Rule>,
    down: Vec<Rule>,
    columns: Vec<f64>,
}

impl Sheet {
    fn new(found: Found, (wide, high): Span, options: &TableOptions) -> Self {
        let quarter = |run: &Run| {
            let turn = (-run.along.y).atan2(run.along.x).to_degrees() / 90.0;
            let whole = turn.round();
            ((turn - whole).abs() < 0.05).then(|| whole.rem_euclid(4.0) as u8)
        };
        let mut counts = [0_usize; 4];
        for run in &found.runs {
            if let Some(to) = quarter(run).and_then(|q| counts.get_mut(usize::from(q))) {
                *to += run.text.len();
            }
        }
        let most = (0..4_u8).zip(counts).rev().max_by_key(|(_, n)| *n);
        let way = Way(most.map_or(0, |(q, _)| q), wide, high);
        let within = options.within.map(|a| {
            let (left, top) = (a.left * MM, a.top * MM);
            [left, top, left + a.width * MM, top + a.height * MM]
        });
        let is_in =
            |x: f64, y: f64| within.is_none_or(|[a, b, c, d]| x >= a && x <= c && y >= b && y <= d);
        let mut bits = Vec::with_capacity(found.runs.len());
        for run in found.runs {
            let is_own = quarter(&run) == Some(way.0);
            let (up, below) = (run.up * run.size * 0.8, run.up * run.size * -0.2);
            let middle = run.from.midpoint(run.to) + run.up * run.size * 0.3;
            if !is_in(middle.x, middle.y) {
                continue;
            }
            let corners = [run.from + up, run.from + below, run.to + up, run.to + below];
            let corners = corners.map(|p| way.there(p.x, p.y));
            let most = |of: fn(&Span) -> f64| corners.iter().map(of).fold(f64::MIN, f64::max);
            let least = |of: fn(&Span) -> f64| corners.iter().map(of).fold(f64::MAX, f64::min);
            bits.push(Bit {
                line: way.there(run.from.x, run.from.y).1,
                left: least(|p| p.0),
                right: most(|p| p.0),
                top: least(|p| p.1),
                low: most(|p| p.1),
                size: run.size,
                aside: !is_own,
                spaced: run.spaced,
                text: run.text,
            });
        }
        let (mut across, mut down) = (Vec::new(), Vec::new());
        let edges = edges(&found.rules, &found.boxes);
        for rule in found.rules.into_iter().chain(edges) {
            let (mut a, mut b) = if rule.across {
                ((rule.from, rule.at), (rule.to, rule.at))
            } else {
                ((rule.at, rule.from), (rule.at, rule.to))
            };
            if let Some([left, top, right, low]) = within {
                a = (a.0.clamp(left, right), a.1.clamp(top, low));
                b = (b.0.clamp(left, right), b.1.clamp(top, low));
            }
            let (a, b) = (way.there(a.0, a.1), way.there(b.0, b.1));
            let to_right = (a.1 - b.1).abs() < (a.0 - b.0).abs();
            let (at, from, to) = if to_right {
                (a.1, a.0.min(b.0), a.0.max(b.0))
            } else {
                (a.0, a.1.min(b.1), a.1.max(b.1))
            };
            if to > from {
                let own = Rule {
                    across: to_right,
                    at,
                    from,
                    to,
                };
                if to_right { &mut across } else { &mut down }.push(own);
            }
        }
        let columns = options.columns.iter().map(|x| x * MM).collect();
        Self {
            way,
            bits,
            across: merged(across),
            down: merged(down),
            columns,
        }
    }

    /// The tables of the page, and whether the first begins at its top and the last ends at its bottom.
    fn tables(mut self, page: usize, options: &TableOptions) -> (Vec<Table>, bool, bool) {
        let mut grids: Vec<Grid> = Vec::new();
        for (across, down) in self.groups() {
            if let Some(grid) = self.lined(&across, &down, options.only_lined) {
                grids.push(grid);
            }
        }
        // One within another is not told twice: the outer one is a frame, mostly.
        grids.sort_by(|a, b| a.cells.len().cmp(&b.cells.len()).reverse());
        let mut made: Vec<(Table, [f64; 4])> = Vec::new();
        let mut all: Vec<Grid> = Vec::new();
        for grid in grids {
            let own = grid.around();
            let is_new = made.iter().all(|(_, other)| !overlap(own, *other));
            if !is_new {
                continue;
            }
            if let Some(table) = self.table(&grid, page) {
                made.push((table, own));
                all.push(grid);
            }
        }
        // What is in them is not looked at again.
        self.bits.retain(|b| {
            let (x, y) = b.center();
            made.iter()
                .all(|(_, [l, t, r, d])| x < *l || x > *r || y < *t || y > *d)
        });
        if !options.only_lined {
            for grid in self.unlined(&made.iter().map(|m| m.1).collect::<Vec<_>>()) {
                // Without lines a table is told by its words: most of it has some.
                let is_full = |t: &Table| {
                    t.cells.iter().filter(|c| !c.text.is_empty()).count() * 3 > t.cells.len()
                };
                if let Some(table) = self.table(&grid, page).filter(is_full) {
                    let own = grid.around();
                    // What it holds is told by it, and not by one that is partly in it.
                    made.push((table, own));
                }
            }
        }
        made.sort_by(|(_, a), (_, b)| a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0])));
        let outside = |above: bool| {
            let edge = if above { made.first() } else { made.last() };
            let Some((_, [_, top, _, low])) = edge else {
                return usize::MAX;
            };
            let there = self.bits.iter().filter(|b| {
                let (_, y) = b.center();
                if above { y < *top } else { y > *low }
            });
            lines(there).len()
        };
        // A head and a foot of the page may stand between.
        let (first, last) = (outside(true) <= 5, outside(false) <= 5);
        (made.into_iter().map(|m| m.0).collect(), first, last)
    }

    /// Lines that touch each other.
    fn groups(&self) -> Vec<(Vec<Rule>, Vec<Rule>)> {
        let count = self.across.len();
        let mut above: Vec<usize> = (0..count + self.down.len()).collect();
        let mut steps = 0_usize;
        for (d, down) in self.down.iter().enumerate() {
            let from = self.across.partition_point(|r| r.at < down.from - NEAR);
            for (a, across) in self.across.iter().enumerate().skip(from) {
                steps += 1;
                if across.at > down.to + NEAR {
                    break;
                }
                if steps > 20 * MOST_CELLS {
                    // A drawing of so many lines is no table.
                    return Vec::new();
                }
                if across.from - NEAR <= down.at && down.at <= across.to + NEAR {
                    let (a, b) = (top(&mut above, a), top(&mut above, count + d));
                    if let Some(to) = above.get_mut(a) {
                        *to = b;
                    }
                }
            }
        }
        let mut all: HashMap<usize, (Vec<Rule>, Vec<Rule>)> = HashMap::new();
        let rules = self.across.iter().chain(&self.down).enumerate();
        for (n, rule) in rules {
            let own = all.entry(top(&mut above, n)).or_default();
            if n < count { &mut own.0 } else { &mut own.1 }.push(*rule);
        }
        let mut all: Vec<_> = all
            .into_values()
            .filter(|(a, d)| !a.is_empty() && !d.is_empty())
            .collect();
        let place = |g: &(Vec<Rule>, Vec<Rule>)| g.0.first().map_or((0.0, 0.0), |r| (r.at, r.from));
        all.sort_by(|a, b| {
            place(a)
                .partial_cmp(&place(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        all
    }

    fn within(&self, [left, top, right, low]: [f64; 4]) -> impl Iterator<Item = &Bit> {
        self.bits.iter().filter(move |b| {
            let (x, y) = b.center();
            x >= left && x <= right && y >= top && y <= low
        })
    }

    /// A table drawn with lines, or a frame around one.
    fn lined(&self, across: &[Rule], down: &[Rule], only_lines: bool) -> Option<Grid> {
        let mut grid = Grid::new(across, down)?;
        let around = grid.around();
        let [left, _, right, _] = around;
        let bits: Vec<Bit> = self.within(around).cloned().collect();
        if only_lines {
            grid.bits = bits;
            return Some(grid);
        }
        let own = lines(bits.iter().filter(|b| !b.aside));
        let (mut across, mut down) = (across.to_vec(), down.to_vec());
        // Lines that only go down, or only around: the rows are told by the words.
        for band in grid.ys.windows(2) {
            let [from, to] = band else { continue };
            let here: Vec<&Line> = own.iter().filter(|l| l.at > *from && l.at < *to).collect();
            for at in rows_within(&here, &grid.xs) {
                across.push(Rule {
                    across: true,
                    at,
                    from: left,
                    to: right,
                });
            }
        }
        // Lines that only go across, or only around several columns: the words tell the others.
        let grid = Grid::new(&merged(across.clone()), &down)?;
        for sides in grid.xs.windows(2) {
            let [a, b] = sides else { continue };
            let here: Vec<Line> = own.iter().filter_map(|l| cut(l, *a, *b)).collect();
            let here: Vec<&Line> = here.iter().collect();
            let all = if !self.columns.is_empty() {
                self.columns
                    .iter()
                    .copied()
                    .filter(|x| x > a && x < b)
                    .collect()
            } else if here.len() < 3 {
                Vec::new()
            } else {
                rivers(&here)
            };
            let is_alone = grid.xs.len() <= 3;
            for x in all {
                let both = here.iter().filter(|l| stands_on_both(l, x)).count();
                if is_alone || !self.columns.is_empty() || both * 10 >= here.len() * 6 {
                    down.extend(free(&grid.ys, x, &here));
                }
            }
        }
        let mut grid = Grid::new(&merged(across), &merged(down))?;
        grid.part(&own);
        grid.tidy();
        grid.bits = bits;
        Some(grid)
    }

    /// Tables without lines down: found by their words, and by lines across if there are any.
    fn unlined(&self, taken: &[[f64; 4]]) -> Vec<Grid> {
        let all = lines(self.bits.iter().filter(|b| !b.aside));
        let mut out = Vec::new();
        let count = |block: &Range<usize>| {
            let own: Vec<&Line> = all.get(block.clone()).unwrap_or_default().iter().collect();
            if is_list(&own) { 0 } else { rivers(&own).len() }
        };
        let mut own: Vec<Range<usize>> = Vec::new();
        for block in blocks(&all, taken) {
            // Titles between the parts of a table do not end it: with them it has as many columns still.
            if let Some(last) = own.last_mut() {
                let both = last.start..block.end;
                let between = all.get(last.end - 1..=block.start).unwrap_or_default();
                let far = between
                    .windows(2)
                    .any(|w| matches!(w, [a, b] if b.at - a.at > 3.5 * a.size.max(b.size)));
                let is_free = is_open(between, taken);
                let (a, b) = (count(last), count(&block));
                if between.len() <= 5
                    && !far
                    && is_free
                    && a > 1
                    && b > 1
                    && count(&both) >= a.max(b)
                {
                    *last = both;
                    continue;
                }
            }
            own.push(block);
        }
        for block in own {
            let Some(block) = all.get(block) else {
                continue;
            };
            out.extend(self.block(block));
        }
        out
    }

    fn block(&self, block: &[Line]) -> Option<Grid> {
        let mut block = block.to_vec();
        let mut xs = self.columns.clone();
        if xs.is_empty() {
            xs = rivers(&block.iter().collect::<Vec<_>>());
            // Text of the page may stand beside the table.
            while let Some((from, to)) = beside(&block, &xs) {
                block = block.iter().filter_map(|l| cut(l, from, to)).collect();
                xs = rivers(&block.iter().collect::<Vec<_>>());
            }
        }
        // Lines above and below that begin with the table and go over its columns are titles and notes.
        let over = |l: &Line| {
            let parts = l.parts(1.0);
            let crossed = |(a, b): &Span| xs.iter().filter(|x| *a < **x && **x < *b).count();
            let most = parts.iter().map(crossed).max().unwrap_or(0);
            let begins = parts
                .first()
                .is_some_and(|(a, _)| xs.first().is_some_and(|x| a < x));
            begins && parts.len() < 3 && most > 0 && (most > 1 || xs.len() == 1)
        };
        let from = block.iter().take_while(|l| over(l)).count();
        let to = block.len() - block.iter().rev().take_while(|l| over(l)).count();
        block = block.get(from..to).unwrap_or_default().to_vec();
        settle(&mut block, &xs);
        let own: Vec<&Line> = block.iter().collect();
        if xs.is_empty() || is_prose(&own, &xs) || is_list(&own) {
            return None;
        }
        let left = own
            .iter()
            .filter_map(|l| l.bits.first())
            .map(|b| b.left)
            .fold(f64::MAX, f64::min);
        let right = own
            .iter()
            .filter_map(|l| l.bits.last())
            .map(|b| b.right)
            .fold(f64::MIN, f64::max);
        let (first, last) = (own.first()?, own.last()?);
        let (top, low) = (first.top(), last.low());
        let mut ys = vec![top];
        ys.extend(self.rows(&own, &xs, (left, right)));
        ys.push(low);
        let across = |at: f64| Rule {
            across: true,
            at,
            from: left,
            to: right,
        };
        let across: Vec<Rule> = ys.iter().map(|y| across(*y)).collect();
        let mut down: Vec<Rule> = [left, right]
            .map(|at| Rule {
                across: false,
                at,
                from: top,
                to: low,
            })
            .to_vec();
        for x in xs {
            down.extend(free(&ys, x, &own));
        }
        let mut grid = Grid::new(&across, &down)?;
        grid.bits = own.iter().flat_map(|l| &l.bits).cloned().collect();
        let aside = self.within([left, top, right, low]).filter(|b| b.aside);
        grid.bits.extend(aside.cloned());
        Some(grid)
    }

    /// Where rows part among these lines of words, by the lines drawn between them and by what is in them.
    fn rows(&self, own: &[&Line], xs: &[f64], (left, right): Span) -> Vec<f64> {
        let is_between = |a: &Line, b: &Line| {
            let mut all = self.across.iter();
            all.any(|r| {
                let wide = r.to.min(right) - r.from.max(left);
                r.at > a.at - 0.3 * a.size
                    && r.at < b.at - 0.3 * b.size
                    && wide > 0.5 * (right - left)
            })
        };
        let parted: Vec<bool> = own
            .windows(2)
            .map(|w| matches!(w, [a, b] if is_between(a, b)))
            .collect();
        rows_of(own, xs, &parted)
    }

    /// Puts the words into the cells. None if it is no table: too little is in it.
    fn table(&self, grid: &Grid, page: usize) -> Option<Table> {
        let around = grid.around();
        let mut texts: HashMap<usize, Vec<&Bit>> = HashMap::new();
        // Which cell is at a row and a column.
        let wide = grid.xs.len() - 1;
        let mut at = vec![0_usize; wide * (grid.ys.len() - 1)];
        for (n, [row, column, rows, columns]) in grid.cells.iter().enumerate() {
            for r in *row..row + rows {
                if let Some(to) = at.get_mut(r * wide + column..r * wide + column + columns) {
                    to.fill(n);
                }
            }
        }
        for bit in &grid.bits {
            let (x, y) = bit.center();
            let row = grid
                .ys
                .partition_point(|n| *n <= y)
                .clamp(1, grid.ys.len() - 1)
                - 1;
            let column = grid.xs.partition_point(|n| *n <= x).clamp(1, wide) - 1;
            if let Some(cell) = at.get(row * wide + column) {
                texts.entry(*cell).or_default().push(bit);
            }
        }
        // Rows and columns with nothing in them come from lines that are double, or stick out.
        let is_said = |n: &usize| texts.contains_key(n);
        let rows: Vec<bool> = at.chunks(wide).map(|r| r.iter().any(is_said)).collect();
        let columns: Vec<bool> = (0..wide)
            .map(|c| at.iter().skip(c).step_by(wide).any(&is_said))
            .collect();
        let slim = |parts: &[f64], said: Vec<bool>| -> Vec<bool> {
            let both = parts.windows(2).zip(said);
            both.map(|(w, said)| said || matches!(w, [a, b] if b - a > 6.0))
                .collect()
        };
        let (rows, columns) = (slim(&grid.ys, rows), slim(&grid.xs, columns));
        let place = |kept: &[bool], n: usize| kept.iter().take(n).filter(|k| **k).count();
        let mut cells = Vec::with_capacity(grid.cells.len());
        let mut said = 0;
        for (n, [row, column, high, broad]) in grid.cells.iter().enumerate() {
            let (first, left) = (place(&rows, *row), place(&columns, *column));
            let down = place(&rows, row + high) - first;
            let right = place(&columns, column + broad) - left;
            if down == 0 || right == 0 {
                continue;
            }
            let text = texts.get(&n).map(|bits| text(bits)).unwrap_or_default();
            said += usize::from(!text.is_empty());
            let edge = |all: &[f64], n: usize| all.get(n).copied().unwrap_or(0.0);
            cells.push(Cell {
                row: first,
                column: left,
                rows: down,
                columns: right,
                text,
                place: self.way.area(
                    page,
                    (edge(&grid.xs, *column), edge(&grid.ys, *row)),
                    (edge(&grid.xs, column + broad), edge(&grid.ys, row + high)),
                ),
            });
        }
        let (rows, columns) = (place(&rows, rows.len()), place(&columns, wide));
        // What has words in only one row or column is a frame, and what has nearly none is a drawing.
        let filled = |of: fn(&Cell) -> usize| {
            let all = cells.iter().filter(|c| !c.text.is_empty()).map(of);
            let mut all: Vec<usize> = all.collect();
            all.sort_unstable();
            all.dedup();
            all.len()
        };
        if filled(|c| c.row) < 2 || filled(|c| c.column) < 2 || said * 10 < cells.len() {
            return None;
        }
        cells.sort_by_key(|c| (c.row, c.column));
        let [left, top, right, low] = around;
        Some(Table {
            places: vec![self.way.area(page, (left, top), (right, low))],
            rows,
            columns,
            head: 0,
            cells,
        })
    }
}

/// The edges of boxes, but for those that stand within a cell and touch none of its lines: in place of a word that was blacked out, or behind one that somebody marked.
fn edges(rules: &[Rule], boxes: &[Rect]) -> Vec<Rule> {
    let sides = |own: &Rect| {
        let across = |at| Rule {
            across: true,
            at,
            from: own.x0,
            to: own.x1,
        };
        let down = |at| Rule {
            across: false,
            at,
            from: own.y0,
            to: own.y1,
        };
        [across(own.y0), across(own.y1), down(own.x0), down(own.x1)]
    };
    // All there is, with the box it is an edge of.
    let mut all: Vec<(Rule, Option<usize>)> = rules.iter().map(|r| (*r, None)).collect();
    for (n, own) in boxes.iter().enumerate() {
        all.extend(sides(own).map(|r| (r, Some(n))));
    }
    all.sort_by(|a, b| a.0.at.total_cmp(&b.0.at));
    let (across, down): (Vec<_>, Vec<_>) = all.into_iter().partition(|(r, _)| r.across);
    let mut steps = 0;
    // Whether there are lines on both sides of it that are longer than it, and none that touches it.
    let mut is_between =
        |all: &[(Rule, Option<usize>)], n: usize, (first, last): Span, (from, to): Span| {
            if steps > MOST_STEPS {
                return None;
            }
            let start = all.partition_point(|(r, _)| r.at < first - APART);
            let end = all.partition_point(|(r, _)| r.at <= last + APART);
            let (before, rest) = all.split_at(start);
            let (here, after) = rest.split_at(end - start);
            let mut touches = here.iter().filter(|(_, own)| *own != Some(n));
            if touches.any(|(r, _)| r.from <= to + APART && r.to >= from - APART) {
                return None;
            }
            steps += here.len();
            let mut passes = |(r, _): &(Rule, Option<usize>)| {
                steps += 1;
                r.from <= from && r.to >= to
            };
            Some(before.iter().rev().any(&mut passes) && after.iter().any(&mut passes))
        };
    let mut out = Vec::new();
    for (n, own) in boxes.iter().enumerate() {
        let (wide, high) = ((own.x0, own.x1), (own.y0, own.y1));
        let up = is_between(&across, n, high, wide);
        let aside = is_between(&down, n, wide, high);
        let is_within = matches!((up, aside), (Some(a), Some(b)) if a || b);
        if !is_within {
            out.extend(sides(own));
        }
    }
    out
}

/// Whether no table that was found already stands between lines.
fn is_open(lines: &[Line], taken: &[[f64; 4]]) -> bool {
    let (Some(first), Some(last)) = (lines.first(), lines.last()) else {
        return true;
    };
    let mut all = taken.iter();
    !all.any(|[_, top, _, low]| *top > first.at - 1.0 && *low < last.at + 1.0)
}

/// Lines of words that may be tables: those that have several parts, and few others between them.
fn blocks(all: &[Line], taken: &[[f64; 4]]) -> Vec<Range<usize>> {
    let is_wide = |n: usize| all.get(n).is_some_and(|l| l.parts(1.0).len() > 1);
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut at = 0;
    while at < all.len() {
        if !is_wide(at) {
            at += 1;
            continue;
        }
        let from = at;
        let mut end = at + 1;
        let mut next = at + 1;
        while let (Some(before), Some(line)) = (all.get(next - 1), all.get(next)) {
            let far = line.at - before.at > 2.5 * line.size.max(before.size);
            let parted = !is_open(&[before.clone(), line.clone()], taken);
            if far || parted || next - end > 1 {
                break;
            }
            next += 1;
            if is_wide(next - 1) {
                end = next;
            }
        }
        if end - from >= 3 {
            out.push(from..end);
        }
        at = end;
    }
    out
}
