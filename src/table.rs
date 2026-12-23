//! Finds tables on pages that have text: by their lines where they have any, by how their words stand below one another where not.

use std::collections::HashMap;
use std::ops::Range;

use crate::error::Error;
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

/// Lines nearer to each other than this, in points, are one, and gaps in a line are none.
const NEAR: f64 = 3.0;
/// More cells than this are none.
const MOST_CELLS: usize = 1_000_000;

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
            self.head.min(again).max(again.min(self.head))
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

/// Letters that stand together, for a table: lengths are points, down from above.
#[derive(Clone, Debug)]
struct Bit {
    text: String,
    left: f64,
    right: f64,
    /// The line they stand on.
    line: f64,
    size: f64,
    /// They run another way than most.
    aside: bool,
    /// Where they stand, up and down.
    top: f64,
    low: f64,
}

impl Bit {
    fn center(&self) -> (f64, f64) {
        (self.left.midpoint(self.right), self.top.midpoint(self.low))
    }
}

/// Words that stand on one line.
#[derive(Clone, Debug)]
struct Line {
    at: f64,
    size: f64,
    /// From left to right.
    bits: Vec<Bit>,
}

/// From where to where something goes.
type Span = (f64, f64);

impl Line {
    fn top(&self) -> f64 {
        self.at - 0.8 * self.size
    }

    fn low(&self) -> f64 {
        self.at + 0.2 * self.size
    }

    /// What stands on it, with words together that are nearer than so many heights of a letter.
    fn parts(&self, gap: f64) -> Vec<Span> {
        let mut all: Vec<Span> = Vec::new();
        for bit in &self.bits {
            match all.last_mut() {
                Some((_, right)) if bit.left - *right < gap * self.size => {
                    *right = right.max(bit.right);
                }
                _ => all.push((bit.left, bit.right)),
            }
        }
        all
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

/// A page to look for tables on.
struct Sheet {
    way: Way,
    bits: Vec<Bit>,
    /// Lines across and down, put together where they touch.
    across: Vec<Rule>,
    down: Vec<Rule>,
    columns: Vec<f64>,
}

/// The cells of one table on one page.
struct Grid {
    /// Where columns and rows part, the edges too.
    xs: Vec<f64>,
    ys: Vec<f64>,
    /// First row and column, and how many of both.
    cells: Vec<[usize; 4]>,
    /// The words in it.
    bits: Vec<Bit>,
}

/// Puts lines together that are one: those that lie on each other, and those that go on where another ends.
fn merged(mut all: Vec<Rule>) -> Vec<Rule> {
    all.sort_by(|a, b| a.at.total_cmp(&b.at));
    let mut out: Vec<Rule> = Vec::new();
    let mut rest = &all[..];
    while let Some(first) = rest.first() {
        let count = rest.partition_point(|r| r.at - first.at < NEAR);
        let (own, more) = rest.split_at(count);
        rest = more;
        let long: f64 = own.iter().map(|r| r.to - r.from).sum();
        let at = own.iter().map(|r| r.at * (r.to - r.from)).sum::<f64>() / long;
        let mut own = own.to_vec();
        own.sort_by(|a, b| a.from.total_cmp(&b.from));
        let begin = out.len();
        for rule in own {
            match out.get_mut(begin..).and_then(<[Rule]>::last_mut) {
                Some(last) if rule.from - last.to < NEAR => last.to = last.to.max(rule.to),
                _ => out.push(Rule { at, ..rule }),
            }
        }
    }
    // What is shorter than a letter is a tick or a dot.
    out.retain(|r| r.to - r.from > 2.0 * NEAR);
    out
}

/// Puts words on lines.
fn lines<'b>(bits: impl IntoIterator<Item = &'b Bit>) -> Vec<Line> {
    let mut bits: Vec<&Bit> = bits.into_iter().collect();
    let mut sizes: Vec<f64> = bits.iter().map(|b| b.size).collect();
    sizes.sort_by(f64::total_cmp);
    let usual = sizes.get(sizes.len() / 2).copied().unwrap_or(0.0);
    // Small ones may stand raised beside a word: "3rd", or a number that leads to a note.
    let is_small = |b: &&Bit| b.size < 0.8 * usual;
    let (small, mut large): (Vec<&Bit>, Vec<&Bit>) = bits.drain(..).partition(is_small);
    large.sort_by(|a, b| a.line.total_cmp(&b.line));
    let mut all: Vec<Line> = Vec::new();
    let put = |all: &mut Vec<Line>, bit: &Bit| match all.last_mut() {
        Some(line) if (bit.line - line.at).abs() < 0.35 * line.size.max(bit.size) => {
            line.size = line.size.max(bit.size);
            line.bits.push(bit.clone());
        }
        _ => all.push(Line {
            at: bit.line,
            size: bit.size,
            bits: vec![bit.clone()],
        }),
    };
    for bit in large {
        put(&mut all, bit);
    }
    let count = all.len();
    let mut rest: Vec<&Bit> = Vec::new();
    for bit in small {
        let from = all.partition_point(|l| l.at < bit.line - 0.2 * usual);
        let line = all.get_mut(from).filter(|l| l.at - bit.line < 0.6 * l.size);
        let beside = |l: &Line| {
            let mut all = l.bits.iter();
            all.any(|b| {
                b.size > bit.size
                    && (bit.left - b.right).abs().min((b.left - bit.right).abs()) < 0.3 * b.size
            })
        };
        match line {
            Some(line) if beside(line) || (line.at - bit.line).abs() < 0.2 * usual => {
                line.bits.push(bit.clone());
            }
            _ => rest.push(bit),
        }
    }
    rest.sort_by(|a, b| a.line.total_cmp(&b.line));
    let mut own: Vec<Line> = Vec::new();
    for bit in rest {
        put(&mut own, bit);
    }
    all.append(&mut own);
    if all.len() > count {
        all.sort_by(|a, b| a.at.total_cmp(&b.at));
    }
    for line in &mut all {
        line.bits.sort_by(|a, b| a.left.total_cmp(&b.left));
    }
    all
}

/// The text of words that stand in one cell.
fn text(bits: &[&Bit]) -> String {
    let mut out = String::new();
    let (upright, aside): (Vec<&Bit>, Vec<&Bit>) = bits.iter().partition(|b| !b.aside);
    for line in lines(upright) {
        if !out.is_empty() {
            out.push('\n');
        }
        let mut last: Option<&Bit> = None;
        for bit in &line.bits {
            // Words of Chinese stand side by side with nothing between them, and so do parts of one word in two typefaces.
            if last.is_some_and(|l| bit.left - l.right > 0.1 * line.size) {
                out.push(' ');
            }
            out.push_str(&bit.text);
            last = Some(bit);
        }
    }
    for bit in aside {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&bit.text);
    }
    out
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
                text: run.text,
            });
        }
        let (mut across, mut down) = (Vec::new(), Vec::new());
        for rule in found.rules {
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
            let (high, broad) = (
                place(&rows, row + high) - first,
                place(&columns, column + broad) - left,
            );
            if high == 0 || broad == 0 {
                continue;
            }
            let text = texts.get(&n).map(|bits| text(bits)).unwrap_or_default();
            said += usize::from(!text.is_empty());
            let edge = |all: &[f64], n: usize| all.get(n).copied().unwrap_or(0.0);
            let [row, column, down, right] = grid.cells.get(n).copied().unwrap_or_default();
            cells.push(Cell {
                row: first,
                column: left,
                rows: high,
                columns: broad,
                text,
                place: self.way.area(
                    page,
                    (edge(&grid.xs, column), edge(&grid.ys, row)),
                    (edge(&grid.xs, column + right), edge(&grid.ys, row + down)),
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

/// The first of those that belong together.
fn top(above: &mut [usize], n: usize) -> usize {
    let mut at = n;
    while let Some(next) = above.get(at).copied().filter(|next| *next != at) {
        // Half of the way is saved for the next time.
        let further = above.get(next).copied().unwrap_or(next);
        if let Some(to) = above.get_mut(at) {
            *to = further;
        }
        at = next;
    }
    at
}

fn overlap([a, b, c, d]: [f64; 4], [e, f, g, h]: [f64; 4]) -> bool {
    a.max(e) + NEAR < c.min(g) && b.max(f) + NEAR < d.min(h)
}

impl Grid {
    fn around(&self) -> [f64; 4] {
        let end = |all: &[f64]| {
            (
                all.first().copied().unwrap_or(0.0),
                all.last().copied().unwrap_or(0.0),
            )
        };
        let ((left, right), (top, low)) = (end(&self.xs), end(&self.ys));
        [left, top, right, low]
    }

    /// The cells between lines that touch each other.
    fn new(across: &[Rule], down: &[Rule]) -> Option<Self> {
        // Lines that end free stick out of the table, or have no edge drawn at their end.
        let sides = |own: &[Rule], others: &[Rule]| {
            let mut all: Vec<f64> = own.iter().map(|r| r.at).collect();
            let least = others.iter().map(|r| r.from).fold(f64::MAX, f64::min);
            let most = others.iter().map(|r| r.to).fold(f64::MIN, f64::max);
            all.sort_by(f64::total_cmp);
            let far = 2.0 * NEAR;
            if all.first().is_none_or(|x| least < x - far) {
                all.insert(0, least);
            }
            if all.last().is_none_or(|x| most > x + far) {
                all.push(most);
            }
            let mut out: Vec<f64> = Vec::new();
            for x in all {
                if out.last().is_none_or(|last| x - last >= NEAR) {
                    out.push(x);
                }
            }
            out
        };
        let (xs, ys) = (sides(down, across), sides(across, down));
        let (wide, high) = (xs.len().checked_sub(1)?, ys.len().checked_sub(1)?);
        if wide == 0 || high == 0 || wide.saturating_mul(high) > MOST_CELLS {
            return None;
        }
        // Between which of two neighbours there is a line: for each row, on the right of each column; for each column, below each row.
        let parts = |rules: &[Rule], own: &[f64], along: &[f64]| {
            let count = along.len() - 1;
            let mut is_drawn = vec![false; own.len() * count];
            for rule in rules {
                let near = |x: &f64| (x - rule.at).abs() < NEAR;
                let Some(line) = own.iter().position(near) else {
                    continue;
                };
                for (n, part) in along.windows(2).enumerate() {
                    let [a, b] = part else { continue };
                    let some = NEAR.min(0.3 * (b - a));
                    if rule.from <= a + some
                        && rule.to >= b - some
                        && let Some(to) = is_drawn.get_mut(line * count + n)
                    {
                        *to = true;
                    }
                }
            }
            is_drawn
        };
        let (beside, below) = (parts(down, &xs, &ys), parts(across, &ys, &xs));
        let mut above: Vec<usize> = (0..wide * high).collect();
        let mut one = |a: usize, b: usize| {
            let (a, b) = (top(&mut above, a), top(&mut above, b));
            if let Some(to) = above.get_mut(a.max(b)) {
                *to = a.min(b);
            }
        };
        for row in 0..high {
            for column in 0..wide {
                let n = row * wide + column;
                if column + 1 < wide && beside.get((column + 1) * high + row) == Some(&false) {
                    one(n, n + 1);
                }
                if row + 1 < high && below.get((row + 1) * wide + column) == Some(&false) {
                    one(n, n + wide);
                }
            }
        }
        let mut boxes: HashMap<usize, [usize; 5]> = HashMap::new();
        for row in 0..high {
            for column in 0..wide {
                let own = boxes
                    .entry(top(&mut above, row * wide + column))
                    .or_insert([row, column, row, column, 0]);
                *own = [
                    own[0].min(row),
                    own[1].min(column),
                    own[2].max(row),
                    own[3].max(column),
                    own[4] + 1,
                ];
            }
        }
        let mut cells = Vec::with_capacity(boxes.len());
        for (first, [row, column, last, right, count]) in boxes {
            if (last + 1 - row) * (right + 1 - column) == count {
                cells.push([row, column, last + 1 - row, right + 1 - column]);
                continue;
            }
            // No box: its lines end somewhere. Each row of it is taken by itself.
            for r in row..=last {
                let mut from = None;
                for c in column..=right + 1 {
                    let is_own = c <= right && top(&mut above, r * wide + c) == first;
                    match (from, is_own) {
                        (None, true) => from = Some(c),
                        (Some(a), false) => {
                            cells.push([r, a, 1, c - a]);
                            from = None;
                        }
                        _ => {}
                    }
                }
            }
        }
        cells.sort_unstable();
        Some(Self {
            xs,
            ys,
            cells,
            bits: Vec::new(),
        })
    }
}

impl Grid {
    /// Parts cells that span columns for no reason but that no line is drawn in them: words stand far apart there, as they do in the rows around.
    fn part(&mut self, lines: &[Line]) {
        let cells = std::mem::take(&mut self.cells);
        for [row, column, high, wide] in cells {
            let edge = |all: &[f64], n: usize| all.get(n).copied().unwrap_or(0.0);
            let (left, right) = (edge(&self.xs, column), edge(&self.xs, column + wide));
            let (top, low) = (edge(&self.ys, row), edge(&self.ys, row + high));
            let from = lines.partition_point(|l| l.at - 0.3 * l.size < top);
            let here = lines
                .iter()
                .skip(from)
                .take_while(|l| l.at - 0.3 * l.size < low);
            let here: Vec<Line> = here.filter_map(|l| cut(l, left, right)).collect();
            let inner = column + 1..column + wide;
            let is_free = |x: f64| {
                let mut all = here.iter().flat_map(|l| l.parts(0.6));
                all.all(|(a, b)| x < a + 1.0 || x > b - 1.0)
            };
            let at: Vec<usize> = inner.filter(|n| is_free(edge(&self.xs, *n))).collect();
            let parts = |n: &usize| here.iter().any(|l| stands_on_both(l, edge(&self.xs, *n)));
            if !at.iter().any(parts) {
                self.cells.push([row, column, high, wide]);
                continue;
            }
            let mut from = column;
            for n in at.into_iter().chain([column + wide]) {
                self.cells.push([row, from, high, n - from]);
                from = n;
            }
        }
    }
}

impl Grid {
    /// Takes out places where nothing parts.
    fn tidy(&mut self) {
        let place = |all: &mut Vec<f64>, own: Vec<bool>| -> Vec<usize> {
            let mut count = 0;
            let to: Vec<usize> = own
                .iter()
                .map(|k| {
                    count += usize::from(*k);
                    count.saturating_sub(1)
                })
                .collect();
            let mut kept = own.into_iter();
            all.retain(|_| kept.next().unwrap_or(true));
            to
        };
        let (mut xs, mut ys) = (vec![false; self.xs.len()], vec![false; self.ys.len()]);
        for [row, column, high, wide] in &self.cells {
            for (own, ends) in [
                (&mut ys, [*row, row + high]),
                (&mut xs, [*column, column + wide]),
            ] {
                for n in ends {
                    if let Some(to) = own.get_mut(n) {
                        *to = true;
                    }
                }
            }
        }
        let (xs, ys) = (place(&mut self.xs, xs), place(&mut self.ys, ys));
        let at = |all: &[usize], n: usize| all.get(n).copied().unwrap_or_default();
        for [row, column, high, wide] in &mut self.cells {
            let (top, left) = (at(&ys, *row), at(&xs, *column));
            *high = at(&ys, *row + *high) - top;
            *wide = at(&xs, *column + *wide) - left;
            (*row, *column) = (top, left);
        }
    }
}

/// Whether something stands on a line both left and right of this place.
fn stands_on_both(line: &Line, x: f64) -> bool {
    line.bits.iter().any(|b| b.center().0 < x) && line.bits.iter().any(|b| b.center().0 > x)
}

/// Lines down at this place, wherever no word is in the way.
fn free(ys: &[f64], x: f64, lines: &[&Line]) -> Vec<Rule> {
    let mut all: Vec<Rule> = Vec::new();
    for part in ys.windows(2) {
        let [from, to] = part else { continue };
        let here = lines.iter().filter(|l| {
            let middle = l.at - 0.3 * l.size;
            middle > *from && middle < *to
        });
        let is_free = here.clone().all(|l| {
            let mut parts = l.parts(0.6).into_iter();
            parts.all(|(a, b)| x <= a || x >= b)
        });
        if !is_free {
            continue;
        }
        match all.last_mut() {
            Some(last) if last.to == *from => last.to = *to,
            _ => all.push(Rule {
                across: false,
                at: x,
                from: *from,
                to: *to,
            }),
        }
    }
    all
}

/// What of a line stands between two sides.
fn cut(line: &Line, left: f64, right: f64) -> Option<Line> {
    let is_in = |b: &&Bit| {
        let x = b.center().0;
        x >= left && x <= right
    };
    let bits: Vec<Bit> = line.bits.iter().filter(is_in).cloned().collect();
    (!bits.is_empty()).then(|| Line {
        bits,
        ..line.clone()
    })
}

/// Where nothing stands from the first to the last of some lines, but for few of them: columns part there.
fn rivers(lines: &[&Line]) -> Vec<f64> {
    let count = lines.len();
    let few = match count {
        0..4 => 0,
        4..10 => 1,
        _ => count * 15 / 100,
    };
    let mut sizes: Vec<f64> = lines.iter().map(|l| l.size).collect();
    sizes.sort_by(f64::total_cmp);
    let Some(size) = sizes.get(count / 2).copied() else {
        return Vec::new();
    };
    let parts: Vec<Vec<Span>> = lines.iter().map(|l| l.parts(0.6)).collect();
    // How many lines have something there, from place to place.
    let mut ends: Vec<(f64, i32)> = parts
        .iter()
        .flatten()
        .flat_map(|(a, b)| [(*a, 1), (*b, -1)])
        .collect();
    ends.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
    let mut now = 0;
    let mut open: Option<f64> = None;
    let mut gaps: Vec<Span> = Vec::new();
    for (x, step) in ends {
        let before = now;
        now += step;
        if before > few as i32 && now <= few as i32 {
            open = Some(x);
        } else if before <= few as i32
            && now > few as i32
            && let Some(from) = open.take()
        {
            gaps.push((from, x));
        }
    }
    let mut out = Vec::new();
    let wide = gaps.len() + 1;
    for (from, to) in gaps {
        // Few words, and all of them in the gap: a column that is empty mostly.
        // A line that says little is a title over several columns.
        let own = parts.iter().filter(|l| l.len() * 2 > wide);
        let mut inside: Vec<Span> = own
            .flatten()
            .copied()
            .filter(|(a, b)| *a >= from - 0.5 && *b <= to + 0.5)
            .collect();
        inside.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut at = from;
        for (a, b) in inside {
            // Near to one side it belongs there: the head of a column that is as wide as its numbers.
            if a - at > 1.2 * size && to - b > 1.2 * size {
                out.push(at.midpoint(a));
                at = b;
            }
        }
        if to - at > 0.5 * size {
            out.push(at.midpoint(to));
        }
    }
    without_signs(lines, out)
}

/// Columns are none that hold only signs: the dots of lists, and those of money beside their amounts.
fn without_signs(lines: &[&Line], xs: Vec<f64>) -> Vec<f64> {
    let is_sign = |from: f64, to: f64| {
        let mut any = false;
        let mut all = lines.iter().flat_map(|l| &l.bits).filter(|b| {
            let x = b.center().0;
            x > from && x < to
        });
        let only = all.all(|b| {
            any = true;
            b.text.chars().count() == 1
                && b.text
                    .chars()
                    .all(|c| "•·●○■□▪▫◦\u{2023}\u{2043}\u{f0b7}\u{fffd}*$€£¥₹₩₽฿%(".contains(c))
        });
        any && only
    };
    let mut out: Vec<f64> = Vec::new();
    for (n, x) in xs.iter().enumerate() {
        let before = out.last().copied().unwrap_or(f64::MIN);
        let after = xs.get(n + 1).copied().unwrap_or(f64::MAX);
        let percents = |from: f64, to: f64| {
            let mut all = lines
                .iter()
                .flat_map(|l| &l.bits)
                .filter(|b| b.center().0 > from && b.center().0 < to);
            all.all(|b| b.text == "%")
        };
        let to_left = is_sign(*x, after) && percents(*x, after);
        let to_right = is_sign(before, *x) && !percents(before, *x);
        if !to_left && !to_right {
            out.push(*x);
        }
    }
    out
}

/// Long words may reach up to what stands in the next column, right below its other numbers. They are moved back into their own.
fn settle(lines: &mut [Line], xs: &[f64]) {
    for (n, x) in xs.iter().enumerate() {
        let to = xs.get(n + 1).copied().unwrap_or(f64::MAX);
        let mut ends: Vec<f64> = Vec::new();
        for line in lines.iter() {
            let own = line
                .bits
                .iter()
                .filter(|b| b.left > *x && b.center().0 < to);
            ends.extend(own.map(|b| b.right).reduce(f64::max));
        }
        ends.sort_by(f64::total_cmp);
        let Some(end) = ends.get(ends.len() / 2).copied() else {
            continue;
        };
        let is_end = |x: f64| (x - end).abs() < 1.0;
        if ends.iter().filter(|x| is_end(**x)).count() * 3 < ends.len() * 2 {
            continue;
        }
        for line in lines.iter_mut() {
            let Some(last) = line
                .bits
                .iter()
                .position(|b| is_end(b.right) && is_number(&b.text))
            else {
                continue;
            };
            let Some((before, _)) = line.bits.split_at_mut_checked(last) else {
                continue;
            };
            let reach = before.last().map_or(f64::MIN, |b| b.right);
            if reach < *x {
                continue;
            }
            for bit in before.iter_mut().filter(|b| b.right > *x - 1.0) {
                bit.right = x - 1.0;
                bit.left = bit.left.min(x - 2.0);
            }
        }
    }
}

/// If the first or the last column is text that goes on evenly, line by line, from its top to its bottom: from where to where the rest stands.
fn beside(block: &[Line], xs: &[f64]) -> Option<Span> {
    let (first, last) = (*xs.first()?, *xs.last()?);
    [
        (f64::MIN, first, (first, f64::MAX)),
        (last, f64::MAX, (f64::MIN, last)),
    ]
    .into_iter()
    .find_map(|(from, to, rest)| {
        let own: Vec<Line> = block.iter().filter_map(|l| cut(l, from, to)).collect();
        let steps = || {
            own.windows(2)
                .filter_map(|w| Some(w.get(1)?.at - w.first()?.at))
        };
        let (least, most) = (
            steps().fold(f64::MAX, f64::min),
            steps().fold(0.0, f64::max),
        );
        let is_even = own.len() >= 8 && most < 1.2 * least;
        (is_even && is_long(&own)).then_some(rest)
    })
}

/// Whether these lines are full of words from side to side.
fn is_long(own: &[Line]) -> bool {
    let letters: usize = own
        .iter()
        .flat_map(|l| &l.bits)
        .map(|b| b.text.chars().count())
        .sum();
    let from = own
        .iter()
        .filter_map(|l| l.bits.first())
        .map(|b| b.left)
        .fold(f64::MAX, f64::min);
    let to = own
        .iter()
        .filter_map(|l| l.bits.last())
        .map(|b| b.right)
        .fold(f64::MIN, f64::max);
    let is_full = |l: &&Line| {
        l.bits
            .last()
            .is_some_and(|b| b.right > from + 0.85 * (to - from))
    };
    own.len() >= 4
        && letters > 20 * own.len()
        && own.iter().filter(is_full).count() * 10 > own.len() * 6
}

/// Whether what stands in columns is text to be read, one column after the other, and no table.
fn is_prose(lines: &[&Line], xs: &[f64]) -> bool {
    let mut long = 0;
    for n in 0..=xs.len() {
        let left = n
            .checked_sub(1)
            .and_then(|n| xs.get(n))
            .copied()
            .unwrap_or(f64::MIN);
        let right = xs.get(n).copied().unwrap_or(f64::MAX);
        let own: Vec<Line> = lines.iter().filter_map(|l| cut(l, left, right)).collect();
        if is_long(&own) {
            long += 1;
        }
    }
    long >= 2
}

/// Whether no table that was found already stands between lines.
fn is_open(lines: &[Line], taken: &[[f64; 4]]) -> bool {
    let (Some(first), Some(last)) = (lines.first(), lines.last()) else {
        return true;
    };
    let mut all = taken.iter();
    !all.any(|[_, top, _, low]| *top > first.at - 1.0 && *low < last.at + 1.0)
}

/// Whether each line, or each few, begins with a dot or a number of its own: a list, not a table.
fn is_list(lines: &[&Line]) -> bool {
    let mut marks = 0;
    let mut others = 0;
    for line in lines {
        let parts = line.parts(0.6);
        let first = line
            .bits
            .first()
            .map(|b| b.text.as_str())
            .unwrap_or_default();
        let short = first.chars().count() <= 5;
        let is_mark = !first.contains(char::is_alphanumeric)
            && first.chars().count() == 1
            && !"$€£¥-–—".contains(first)
            || short && first.ends_with(['.', ')', ':']) && first.contains(char::is_alphanumeric);
        if is_mark && parts.len() == 2 {
            marks += 1;
        } else if parts.len() > 1 {
            others += 1;
        }
    }
    marks > 0 && others <= marks / 4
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

/// Whether a text is a number, an amount or a date: nothing that goes on from the line above.
fn is_number(text: &str) -> bool {
    text.contains(|c: char| c.is_numeric()) && !text.contains(|c: char| c.is_alphabetic())
}

/// Which columns have something on a line.
fn filled(line: &Line, xs: &[f64]) -> Vec<usize> {
    let mut all: Vec<usize> = line
        .bits
        .iter()
        .map(|b| xs.partition_point(|x| *x <= b.center().0))
        .collect();
    all.dedup();
    all
}

/// Where rows part among lines of words. `parted` tells between which a line is drawn.
fn rows_of(own: &[&Line], xs: &[f64], parted: &[bool]) -> Vec<f64> {
    let fills: Vec<Vec<usize>> = own.iter().map(|l| filled(l, xs)).collect();
    let mut steps: Vec<f64> = own
        .windows(2)
        .filter_map(|w| Some(w.get(1)?.at - w.first()?.at))
        .collect();
    steps.sort_by(f64::total_cmp);
    let usual = steps.get(steps.len() / 2).copied().unwrap_or(0.0);
    // Between any two rows a line: then all that is between two is one row.
    let bands = parted.iter().filter(|p| **p).count() + 1;
    let is_ruled = bands >= 3 && {
        let mut crowded = 0;
        let mut now = 0;
        for (n, fill) in fills.iter().enumerate() {
            if n > 0 && parted.get(n - 1) == Some(&true) {
                now = 0;
            }
            now += usize::from(fill.len() * 2 > xs.len() + 1);
            crowded += usize::from(now >= 2);
        }
        crowded * 3 <= bands
    };
    // The head ends where numbers begin beside the first column.
    let tells = |line: &&&Line| {
        let beside = || {
            line.bits
                .iter()
                .filter(|b| xs.first().is_some_and(|x| b.center().0 > *x))
        };
        beside().filter(|b| is_number(&b.text)).count() * 2 > beside().count()
    };
    let head = own
        .iter()
        .position(|l| tells(&l))
        .unwrap_or(if own.len() > 3 { 4 } else { 0 });
    let mut out = Vec::new();
    let mut row: Vec<usize> = fills.first().cloned().unwrap_or_default();
    for n in 1..own.len() {
        let (Some(before), Some(line), Some(fill)) = (own.get(n - 1), own.get(n), fills.get(n))
        else {
            continue;
        };
        let is_parted = parted.get(n - 1) == Some(&true);
        let step = line.at - before.at;
        let near = step < 1.35 * line.size.max(before.size) && step < 1.05 * usual.max(line.size);
        let says = |line: &Line| line.bits.iter().all(|b| is_number(&b.text));
        let goes_on = if step < 0.9 * line.size.min(before.size) && !is_parted {
            // Hardly lower: beside it in the same row.
            true
        } else if is_ruled {
            !is_parted
        } else if is_parted {
            false
        } else if near
            && fill.iter().all(|c| row.contains(c))
            && fill.len() < row.len()
            && !fill.contains(&0)
            && !says(line)
        {
            // The rest of a text that is longer than its column is wide.
            true
        } else {
            // A head of several lines, the lowest of which is the fullest.
            near && n < head
                && row.iter().all(|c| fill.contains(c))
                && row.len() < fill.len()
                && !says(before)
        };
        if goes_on {
            row.extend(fill);
            row.sort_unstable();
            row.dedup();
        } else {
            out.push(before.low().midpoint(line.top()));
            row.clone_from(fill);
        }
    }
    out
}

/// Rows of words within one row of lines: only if there are clearly several, in several columns.
fn rows_within(here: &[&Line], sides: &[f64]) -> Vec<f64> {
    if here.len() < 2 {
        return Vec::new();
    }
    let inner = sides
        .get(1..sides.len().saturating_sub(1))
        .unwrap_or_default();
    let told = rivers(here);
    let xs = if told.len() > inner.len() {
        &told[..]
    } else {
        inner
    };
    let fills: Vec<usize> = here.iter().map(|l| filled(l, xs).len()).collect();
    let mut used: Vec<usize> = here.iter().flat_map(|l| filled(l, xs)).collect();
    used.sort_unstable();
    used.dedup();
    let full = fills
        .iter()
        .filter(|n| **n > 1 && **n * 2 > used.len())
        .count();
    let clear = match here.len() {
        // Two lines are two rows only if both say much.
        2 | 3 => full == here.len() && used.len() > 2,
        _ => full >= 3 && full * 3 >= here.len(),
    };
    if xs.is_empty() || !clear || is_prose(here, xs) {
        return Vec::new();
    }
    rows_of(here, xs, &vec![false; here.len()])
}
