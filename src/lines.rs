//! Words on lines, and the columns and rows they stand in where nothing is drawn between them.

use crate::reader::Rule;

/// Letters that stand together, for a table: lengths are points, down from above.
#[derive(Clone, Debug)]
pub(crate) struct Bit {
    pub text: String,
    pub left: f64,
    pub right: f64,
    /// The line they stand on.
    pub line: f64,
    pub size: f64,
    /// They run another way than most.
    pub aside: bool,
    /// A space came after them.
    pub spaced: bool,
    /// Where they stand, up and down.
    pub top: f64,
    pub low: f64,
}

impl Bit {
    pub fn center(&self) -> (f64, f64) {
        (self.left.midpoint(self.right), self.top.midpoint(self.low))
    }
}

/// Words that stand on one line.
#[derive(Clone, Debug)]
pub(crate) struct Line {
    pub at: f64,
    pub size: f64,
    /// From left to right.
    pub bits: Vec<Bit>,
}

/// From where to where something goes.
pub(crate) type Span = (f64, f64);

impl Line {
    pub fn top(&self) -> f64 {
        self.at - 0.8 * self.size
    }

    pub fn low(&self) -> f64 {
        self.at + 0.2 * self.size
    }

    /// What stands on it, with words together that are nearer than so many heights of a letter.
    pub fn parts(&self, gap: f64) -> Vec<Span> {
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

/// Puts words on lines.
pub(crate) fn lines<'b>(bits: impl IntoIterator<Item = &'b Bit>) -> Vec<Line> {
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
pub(crate) fn text(bits: &[&Bit]) -> String {
    let mut out = String::new();
    let (upright, aside): (Vec<&Bit>, Vec<&Bit>) = bits.iter().partition(|b| !b.aside);
    for line in lines(upright) {
        if !out.is_empty() {
            out.push('\n');
        }
        let mut last: Option<&Bit> = None;
        for bit in &line.bits {
            // Words of Chinese stand side by side with nothing between them, and so do parts of one word in two typefaces.
            if last.is_some_and(|l| l.spaced || bit.left - l.right > 0.1 * line.size) {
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

/// Whether something stands on a line both left and right of this place.
pub(crate) fn stands_on_both(line: &Line, x: f64) -> bool {
    line.bits.iter().any(|b| b.center().0 < x) && line.bits.iter().any(|b| b.center().0 > x)
}

/// Lines down at this place, wherever no word is in the way.
pub(crate) fn free(ys: &[f64], x: f64, lines: &[&Line]) -> Vec<Rule> {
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
pub(crate) fn cut(line: &Line, left: f64, right: f64) -> Option<Line> {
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
pub(crate) fn rivers(lines: &[&Line]) -> Vec<f64> {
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
    // Each with all the room it has.
    let mut out: Vec<Span> = Vec::new();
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
                out.push((at, a));
                at = b;
            }
        }
        if to - at > 0.5 * size {
            out.push((at, to));
        }
    }
    beside_heads(&parts, &mut out);
    without_signs(lines, out.iter().map(|(a, b)| a.midpoint(*b)).collect())
}

/// A head may stand beside what it is the head of. If it has as many parts as there are columns, those are parted between its parts, too.
fn beside_heads(parts: &[Vec<Span>], gaps: &mut Vec<Span>) {
    let count = gaps.len() + 1;
    for line in parts.iter().filter(|l| l.len() == count) {
        let is_crossed = |((from, to), (a, b)): (&Span, &Span)| {
            let x = from.midpoint(*to);
            *a < x && x < *b
        };
        let mut pairs = gaps
            .iter()
            .zip(line)
            .chain(gaps.iter().zip(line.iter().skip(1)));
        if !pairs.any(is_crossed) {
            continue;
        }
        let between = gaps
            .iter()
            .zip(line.windows(2))
            .map(|((from, to), w)| match w {
                [a, b] => (from.max(a.1), to.min(b.0)),
                _ => (*from, *to),
            });
        let between: Vec<Span> = between.collect();
        if between.iter().all(|(from, to)| to - from > 1.0) {
            *gaps = between;
        }
    }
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
pub(crate) fn settle(lines: &mut [Line], xs: &[f64]) {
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
            // The words that reach over it, from the first on: only if that stands before.
            let near = 0.6 * line.size;
            let from = before
                .windows(2)
                .rposition(|w| matches!(w, [a, b] if b.left - a.right > near));
            let own = before
                .get_mut(from.map_or(0, |n| n + 1)..)
                .unwrap_or_default();
            let (left, right) = own.iter().fold((f64::MAX, f64::MIN), |(l, r), b| {
                (l.min(b.left), r.max(b.right))
            });
            if right < *x || left > *x - 2.0 {
                continue;
            }
            let less = (x - 1.0 - left) / (right - left);
            for bit in own {
                bit.left = left + (bit.left - left) * less;
                bit.right = left + (bit.right - left) * less;
            }
        }
    }
}

/// If the first or the last column is text that goes on evenly, line by line, from its top to its bottom: from where to where the rest stands.
pub(crate) fn beside(block: &[Line], xs: &[f64]) -> Option<Span> {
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
pub(crate) fn is_prose(lines: &[&Line], xs: &[f64]) -> bool {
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

/// Whether each line, or each few, begins with a dot or a number of its own: a list, not a table.
pub(crate) fn is_list(lines: &[&Line]) -> bool {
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
pub(crate) fn rows_of(own: &[&Line], xs: &[f64], parted: &[bool]) -> Vec<f64> {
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
pub(crate) fn rows_within(here: &[&Line], sides: &[f64]) -> Vec<f64> {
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
