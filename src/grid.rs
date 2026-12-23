//! The cells between lines that are drawn, or might be.

use std::collections::HashMap;

use crate::lines::{Bit, Line, cut, stands_on_both};
use crate::reader::Rule;

/// Lines nearer to each other than this, in points, are one, and gaps in a line are none.
pub(crate) const NEAR: f64 = 3.0;
/// More cells than this are none.
pub(crate) const MOST_CELLS: usize = 1_000_000;

/// The cells of one table on one page.
pub(crate) struct Grid {
    /// Where columns and rows part, the edges too.
    pub xs: Vec<f64>,
    pub ys: Vec<f64>,
    /// First row and column, and how many of both.
    pub cells: Vec<[usize; 4]>,
    /// The words in it.
    pub bits: Vec<Bit>,
}

/// Puts lines together that are one: those that lie on each other, and those that go on where another ends.
pub(crate) fn merged(mut all: Vec<Rule>) -> Vec<Rule> {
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

/// The first of those that belong together.
pub(crate) fn top(above: &mut [usize], n: usize) -> usize {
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

pub(crate) fn overlap([a, b, c, d]: [f64; 4], [e, f, g, h]: [f64; 4]) -> bool {
    a.max(e) + NEAR < c.min(g) && b.max(f) + NEAR < d.min(h)
}

impl Grid {
    pub fn around(&self) -> [f64; 4] {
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
    pub fn new(across: &[Rule], down: &[Rule]) -> Option<Self> {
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

    /// Parts cells that span columns for no reason but that no line is drawn in them: words stand far apart there, as they do in the rows around.
    pub fn part(&mut self, lines: &[Line]) {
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

    /// Takes out places where nothing parts.
    pub fn tidy(&mut self) {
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
