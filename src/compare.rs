//! Tells which words of two files differ.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use unicode_normalization::UnicodeNormalization;

use crate::error::Error;
use crate::page::Area;
use crate::pdf::Pdf;
use crate::reader::{ReadOptions, With};
use crate::text::Word;

/// Words that are others in the newer of two files. Those that were added have nothing old, those that were taken out nothing new.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Change {
    /// What the older file has there.
    pub old: String,
    /// What the newer file has there.
    pub new: String,
    /// Where it is in the older file, once for each line. Of what was added: the narrow gap behind the word it was put in after.
    pub old_places: Vec<Area>,
    /// Where it is in the newer file, once for each line. Of what was taken out: the narrow gap behind the word it came after.
    pub new_places: Vec<Area>,
}

/// In what two files differ, and where nobody can say.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Comparison {
    /// The words that are others, in the order of the newer file.
    pub changes: Vec<Change>,
    /// Pages of the older file, from 0, with something on them that may be letters and was not compared, as it cannot be read: a scan, a large picture. [`Pdf::unread`] tells the same.
    pub old_unread: Vec<usize>,
    /// The same of the newer file.
    pub new_unread: Vec<usize>,
}

impl Pdf {
    /// What is written differently in a newer file: word by word through all pages, in the order the newer one has them. Text that only moved to another line or page is no change. Lines that stand at the same place of many pages, headers and page numbers, are compared by themselves.
    pub fn compare(&self, newer: &Self, options: &ReadOptions) -> Result<Comparison, Error> {
        let mut known = HashMap::new();
        let old = Text::read(self, options, &mut known)?;
        let new = Text::read(newer, options, &mut known)?;
        // What stands on many pages of one may stand on few of the other.
        let often: HashSet<Sign> = old.often().chain(new.often()).collect();
        let (was, is) = (old.parted(&often), new.parted(&often));
        let mut all: Vec<(usize, Change)> = Vec::new();
        for (a, b) in was.iter().zip(&is) {
            let of = |text: &Text, all: &[usize]| {
                let own = all.iter().filter_map(|n| text.words.get(*n));
                own.map(|w| w.key).collect::<Vec<u32>>()
            };
            let mut parts = diff(&of(&old, a), &of(&new, b));
            tidy(
                &mut parts,
                &Row { text: &old, all: a },
                &Row { text: &new, all: b },
            );
            for (x, y) in parts {
                let from = a.get(x.clone()).unwrap_or_default();
                let to = b.get(y.clone()).unwrap_or_default();
                let (was, is) = (old.written(from), new.written(to));
                if !is_same(&was, &is) {
                    // Of what was taken out, where the next word is.
                    let at = b.get(y.start).copied().unwrap_or(usize::MAX);
                    all.push((
                        at,
                        Change {
                            old: old.said(from),
                            new: new.said(to),
                            old_places: old.places(a, x),
                            new_places: new.places(b, y),
                        },
                    ));
                }
            }
        }
        all.sort_by_key(|(at, _)| *at);
        Ok(Comparison {
            changes: all.into_iter().map(|(_, change)| change).collect(),
            old_unread: old.unread,
            new_unread: new.unread,
        })
    }
}

/// A word, with a number for all that are written like it.
struct Own {
    word: Word,
    page: usize,
    key: u32,
    /// It is the last of its line.
    ends: bool,
}

/// What a line says but for its numbers, and how far below the upper edge it stands.
type Sign = (String, i64);

/// The words of a file.
struct Text {
    words: Vec<Own>,
    lines: Vec<(Range<usize>, Sign)>,
    /// How many pages it has.
    pages: usize,
    unread: Vec<usize>,
}

/// Stands for a hyphen at the end of a line, which may belong to the word or not.
const BREAK: char = '\u{1}';

impl Text {
    fn read(
        pdf: &Pdf,
        options: &ReadOptions,
        known: &mut HashMap<String, u32>,
    ) -> Result<Self, Error> {
        let mut words: Vec<Own> = Vec::new();
        let mut unread = Vec::new();
        for page in 0..pdf.pages().len() {
            let found = pdf.read(page, options, With::Pictures)?;
            if found.unread(&[]) {
                unread.push(page);
            }
            for run in found.runs {
                let word = run.word();
                let count = known.len() as u32;
                let key = *known.entry(word.text.nfkc().collect()).or_insert(count);
                if let Some(last) = words.last_mut() {
                    last.ends = last.page != page || !is_beside(&last.word, &word);
                }
                words.push(Own {
                    word,
                    page,
                    key,
                    ends: true,
                });
            }
        }
        let mut lines = Vec::new();
        for line in words.chunk_by(|a, _| !a.ends) {
            let from = lines
                .last()
                .map_or(0, |(l, _): &(Range<usize>, Sign)| l.end);
            lines.push((from..from + line.len(), sign(line)));
        }
        Ok(Self {
            words,
            lines,
            pages: pdf.pages().len(),
            unread,
        })
    }

    /// Lines that stand at the same place of many pages.
    fn often(&self) -> impl Iterator<Item = Sign> {
        let mut many: HashMap<&Sign, usize> = HashMap::new();
        for (_, sign) in &self.lines {
            *many.entry(sign).or_default() += 1;
        }
        // Left and right pages may have others.
        let least = (self.pages * 2 / 5).max(3);
        many.into_iter()
            .filter(move |(_, count)| *count >= least)
            .map(|(sign, _)| sign.clone())
    }

    /// The numbers of the words that go on from page to page, and of those in lines that stand on many.
    fn parted(&self, often: &HashSet<Sign>) -> [Vec<usize>; 2] {
        let (mut flow, mut edges) = (Vec::new(), Vec::new());
        for (line, (says, top)) in &self.lines {
            let is_edge = (top - 1..=top + 1).any(|top| often.contains(&(says.clone(), top)));
            if is_edge { &mut edges } else { &mut flow }.extend(line.clone());
        }
        [flow, edges]
    }

    fn own<'t>(&'t self, all: &'t [usize]) -> impl Iterator<Item = &'t Own> {
        all.iter().filter_map(|n| self.words.get(*n))
    }

    fn said(&self, all: &[usize]) -> String {
        let all: Vec<&str> = self.own(all).map(|w| w.word.text.as_str()).collect();
        all.join(" ")
    }

    /// Words as they are compared: with hyphens at the ends of lines marked.
    fn written(&self, all: &[usize]) -> String {
        let mut out = String::new();
        for own in self.own(all) {
            if !out.is_empty() && !out.ends_with(BREAK) {
                out.push(' ');
            }
            let text: String = own.word.text.nfkc().collect();
            match text.strip_suffix(['-', '\u{2010}', '\u{AD}']) {
                Some(part) if own.ends && !part.is_empty() => {
                    out.push_str(part);
                    out.push(BREAK);
                }
                _ => out.push_str(&text),
            }
        }
        out
    }

    /// Where these of the words are; if there are none, where they would be.
    fn places(&self, all: &[usize], which: Range<usize>) -> Vec<Area> {
        let word = |n: usize| self.words.get(*all.get(n)?);
        if which.is_empty() {
            let before = which.start.checked_sub(1).and_then(word);
            let gap = before.or_else(|| word(0)).map(|own| {
                let w = &own.word;
                let width = w.height / 4.0;
                let left = if before.is_some() {
                    w.left + w.width
                } else {
                    (w.left - width).max(0.0)
                };
                Area {
                    page: own.page,
                    left,
                    top: w.top,
                    width,
                    height: w.height,
                }
            });
            return gap.into_iter().collect();
        }
        let all = all.get(which).unwrap_or_default();
        let mut out: Vec<Area> = Vec::new();
        let mut last: Option<&Own> = None;
        for own in self.own(all) {
            let word = &own.word;
            let goes_on = last.is_some_and(|l| l.page == own.page && is_beside(&l.word, word));
            last = Some(own);
            match out.last_mut() {
                Some(area) if goes_on => {
                    let right = (area.left + area.width).max(word.left + word.width);
                    let low = (area.top + area.height).max(word.top + word.height);
                    (area.left, area.top) = (area.left.min(word.left), area.top.min(word.top));
                    (area.width, area.height) = (right - area.left, low - area.top);
                }
                _ => out.push(Area {
                    page: own.page,
                    left: word.left,
                    top: word.top,
                    width: word.width,
                    height: word.height,
                }),
            }
        }
        out
    }
}

fn sign(line: &[Own]) -> Sign {
    let mut says = String::new();
    for own in line {
        for c in own.word.text.chars() {
            // Numbers of two letters are as good as those of one.
            match c.is_numeric() {
                true if says.ends_with('0') => {}
                true => says.push('0'),
                false => says.push(c),
            }
        }
        says.push(' ');
    }
    let top = line.first().map_or(0.0, |own| own.word.top);
    (says, top.round() as i64)
}

/// Whether a word goes on where another ends, on the same line.
fn is_beside(a: &Word, b: &Word) -> bool {
    let high = a.height.min(b.height);
    let middle = |w: &Word| w.top + w.height / 2.0;
    let gap = (b.left - a.left - a.width).max(a.left - b.left - b.width);
    (middle(a) - middle(b)).abs() < 0.5 * high && gap < 3.0 * high
}

/// Whether two texts are the same but for words that are parted at the end of a line in one of them.
fn is_same(a: &str, b: &str) -> bool {
    if !a.contains(BREAK) && !b.contains(BREAK) {
        return a == b;
    }
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return true,
            (x, y) if x == y => {
                a.next();
                b.next();
            }
            (Some(BREAK), y) => {
                a.next();
                if y == Some('-') {
                    b.next();
                }
            }
            (x, Some(BREAK)) => {
                b.next();
                if x == Some('-') {
                    a.next();
                }
            }
            _ => return false,
        }
    }
}

type Part = (Range<usize>, Range<usize>);

/// The parts in which two rows differ, in order.
fn diff(a: &[u32], b: &[u32]) -> Vec<Part> {
    let mut out = Vec::new();
    let mut waiting = vec![(0..a.len(), 0..b.len())];
    let mut left = 1_000_000_000_usize;
    while let Some((mut x, mut y)) = waiting.pop() {
        while !x.is_empty() && !y.is_empty() && a.get(x.start) == b.get(y.start) {
            (x.start, y.start) = (x.start + 1, y.start + 1);
        }
        while !x.is_empty() && !y.is_empty() && a.get(x.end - 1) == b.get(y.end - 1) {
            (x.end, y.end) = (x.end - 1, y.end - 1);
        }
        if x.is_empty() || y.is_empty() {
            if !x.is_empty() || !y.is_empty() {
                out.push((x, y));
            }
            continue;
        }
        let (own, other) = (
            a.get(x.clone()).unwrap_or_default(),
            b.get(y.clone()).unwrap_or_default(),
        );
        // So much is looked at in all: rows made to be hard do not take for ever.
        let cost = 5 * (own.len() + other.len());
        if cost > left {
            out.push((x, y));
            continue;
        }
        left -= cost;
        // In a long text words come again: then two or more of them, one after the other.
        let mut all = [1, 2, 4, 8].into_iter().map(|many| held(own, other, many));
        let held = all.find(|held| !held.is_empty()).unwrap_or_default();
        if held.is_empty() {
            for (p, q) in shortest(own, other) {
                out.push((
                    x.start + p.start..x.start + p.end,
                    y.start + q.start..y.start + q.end,
                ));
            }
            continue;
        }
        let (mut p, mut q) = (x.start, y.start);
        for (n, m) in held {
            waiting.push((p..x.start + n, q..y.start + m));
            (p, q) = (x.start + n + 1, y.start + m + 1);
        }
        waiting.push((p..x.end, q..y.end));
    }
    out.sort_by_key(|(x, y)| (x.start, y.start));
    out
}

/// Where so many words stand that both have once in this order, as far as they come in one order in both: what is around them belongs together.
fn held(a: &[u32], b: &[u32], many: usize) -> Vec<(usize, usize)> {
    // How often each has it, and where.
    let mut seen: HashMap<&[u32], [(u32, usize); 2]> = HashMap::new();
    for (n, own) in [a, b].into_iter().enumerate() {
        for (at, key) in own.windows(many).enumerate() {
            let both = seen.entry(key).or_default();
            if let Some((count, place)) = both.get_mut(n) {
                (*count, *place) = (*count + 1, at);
            }
        }
    }
    let pairs = a.windows(many).filter_map(|key| match seen.get(key) {
        Some([(1, x), (1, y)]) => Some((*x, *y)),
        _ => None,
    });
    let pairs: Vec<(usize, usize)> = pairs.collect();
    // The longest row of them that goes up in both: for each length the pair with the lowest end, and what came before each.
    let mut ends: Vec<usize> = Vec::new();
    let mut before: Vec<Option<usize>> = Vec::with_capacity(pairs.len());
    let second = |n: &usize| pairs.get(*n).map_or(0, |p| p.1);
    for (n, (_, y)) in pairs.iter().enumerate() {
        let long = ends.partition_point(|e| second(e) < *y);
        before.push(long.checked_sub(1).and_then(|l| ends.get(l)).copied());
        match ends.get_mut(long) {
            Some(end) => *end = n,
            None => ends.push(n),
        }
    }
    let mut out = Vec::with_capacity(ends.len());
    let mut next = ends.last().copied();
    while let Some(n) = next {
        out.extend(pairs.get(n));
        next = before.get(n).copied().flatten();
    }
    out.reverse();
    out
}

/// The fewest changes that make one row of another, by Myers. Of rows that have hardly anything in common all is one change.
fn shortest(a: &[u32], b: &[u32]) -> Vec<Part> {
    let whole = || vec![(0..a.len(), 0..b.len())];
    // So that two long files that are quite different do not take for ever.
    let most = (100_000_000 / (a.len() + b.len()).max(1))
        .min(1000)
        .min(a.len() + b.len());
    let mut steps: Vec<Vec<usize>> = Vec::new();
    // How far one comes in `a` on each diagonal, shifted by `most + 1` to begin at 0.
    let mut far = vec![0_usize; 2 * most + 3];
    let middle = most as isize + 1;
    let get = |far: &[usize], k: isize| far.get((middle + k) as usize).copied().unwrap_or(0);
    let mut found = None;
    'all: for d in 0..=most as isize {
        steps.push(
            far.get((middle - d) as usize..=(middle + d) as usize)
                .unwrap_or_default()
                .to_vec(),
        );
        for k in (-d..=d).step_by(2) {
            let down = k == -d || (k != d && get(&far, k - 1) < get(&far, k + 1));
            let mut x = if down {
                get(&far, k + 1)
            } else {
                get(&far, k - 1) + 1
            };
            let mut y = x as isize - k;
            while x < a.len() && y >= 0 && (y as usize) < b.len() && a.get(x) == b.get(y as usize) {
                (x, y) = (x + 1, y + 1);
            }
            if let Some(place) = far.get_mut((middle + k) as usize) {
                *place = x;
            }
            if x >= a.len() && y >= b.len() as isize {
                found = Some(d);
                break 'all;
            }
        }
    }
    let Some(found) = found else {
        return whole();
    };
    // Back again: each step takes one out or puts one in.
    let mut out: Vec<Part> = Vec::new();
    let (mut x, mut y) = (a.len(), b.len());
    for d in (1..=found).rev() {
        let own = steps.get(d as usize).map(Vec::as_slice).unwrap_or_default();
        // As it was before this step: only the diagonals from -d to d.
        let get = |k: isize| own.get((d + k) as usize).copied().unwrap_or(0);
        let k = x as isize - y as isize;
        let down = k == -d || (k != d && get(k - 1) < get(k + 1));
        let from = if down { get(k + 1) } else { get(k - 1) };
        let to = if down { from } else { from + 1 };
        let q = (to as isize - k) as usize;
        let part = if down {
            (from..from, q - 1..q)
        } else {
            (from..to, q..q)
        };
        match out.last_mut() {
            Some((p, r)) if p.start == part.0.end && r.start == part.1.end => {
                (p.start, r.start) = (part.0.start, part.1.start);
            }
            _ => out.push(part.clone()),
        }
        (x, y) = (part.0.start, part.1.start);
    }
    out.reverse();
    out
}

/// Some words of a text, in the order they are compared in.
struct Row<'t> {
    text: &'t Text,
    all: &'t [usize],
}

impl Row<'_> {
    fn own(&self, n: usize) -> Option<&Own> {
        self.text.words.get(*self.all.get(n)?)
    }

    /// How well a text begins with a word: 1 for the first of a line, 2 for the first of a sentence, 3 for both.
    fn begins(&self, n: usize) -> u8 {
        let Some(before) = n.checked_sub(1).and_then(|n| self.own(n)) else {
            return 3;
        };
        let word = before
            .word
            .text
            .trim_end_matches([')', ']', '"', '\'', '”', '’', '»', '」']);
        let is_end = word.ends_with(['.', '!', '?', ':', ';', '。', '！', '？', '：', '；']);
        u8::from(before.ends) + 2 * u8::from(is_end && number(word).is_none())
    }

    /// Whether two of its words are the same.
    fn is_same(&self, a: usize, b: usize) -> bool {
        self.own(a)
            .is_some_and(|a| self.own(b).is_some_and(|b| a.key == b.key))
    }
}

/// What a number before a clause looks like, `4.` or `(4)`, with a 0 for each; none if it is no such.
fn number(word: &str) -> Option<String> {
    let is_short = word.chars().count() <= 8 && word.contains(|c: char| c.is_ascii_digit());
    let is_number = is_short && !word.contains(char::is_alphabetic);
    is_number.then(|| {
        let digits = word
            .chars()
            .map(|c| if c.is_ascii_digit() { '0' } else { c });
        let mut out: Vec<char> = digits.collect();
        out.dedup();
        out.into_iter().collect()
    })
}

/// So far a change is moved at most, in words.
const FAR: usize = 200;

/// Has changes begin and end where people would say they do.
fn tidy(parts: &mut Vec<Part>, old: &Row<'_>, new: &Row<'_>) {
    let mut out: Vec<Part> = Vec::with_capacity(parts.len());
    let ends = (old.all.len(), new.all.len());
    for (n, part) in parts.iter().enumerate() {
        let before = out.last().map_or((0, 0), |(x, y)| (x.end, y.end));
        let after = parts.get(n + 1).map_or(ends, |(x, y)| (x.start, y.start));
        let (x, y) = moved(part, before, after, old, new);
        // A clause was put in, or taken out, and the number of the next is another now: these are two changes.
        let (row, of) = if x.is_empty() { (new, &y) } else { (old, &x) };
        let is_one = x.is_empty() != y.is_empty() && x.start > before.0 && y.start > before.1;
        let says = |n: usize| {
            let is_first = n
                .checked_sub(1)
                .is_none_or(|n| row.own(n).is_none_or(|o| o.ends));
            row.own(n)
                .filter(|_| is_first)
                .and_then(|o| number(&o.word.text))
        };
        let is_renumbered = is_one && of.len() > 1 && {
            let (first, last) = (says(of.start - 1), says(of.end - 1));
            first.is_some() && first == last
        };
        if is_renumbered {
            let (a, b) = (x.start - 1, y.start - 1);
            out.push((a..a + x.len(), b..b + y.len()));
            out.push((x.end - 1..x.end, y.end - 1..y.end));
        } else {
            out.push((x, y));
        }
    }
    close(&mut out, |(x, y)| {
        old.begins(x.start) == 3 && new.begins(y.start) == 3
    });
    *parts = out;
}

/// The same words may be taken out here or a little further on: "the red the" of "the red the blue". So that whole sentences and lines go where that is as good.
fn moved(
    part: &Part,
    before: (usize, usize),
    after: (usize, usize),
    old: &Row<'_>,
    new: &Row<'_>,
) -> Part {
    let (x, y) = part;
    let (row, own) = match (x.is_empty(), y.is_empty()) {
        (false, true) => (old, x),
        (true, false) => (new, y),
        _ => return part.clone(),
    };
    let good = |from: usize, to: usize| row.begins(from) + row.begins(to);
    let mut best = (good(own.start, own.end), 0_isize);
    let room = (x.start - before.0).min(y.start - before.1).min(FAR);
    for n in 1..=room {
        let (from, to) = (own.start - n, own.end - n);
        if !row.is_same(from, to) {
            break;
        }
        if good(from, to) > best.0 {
            best = (good(from, to), -(n as isize));
        }
    }
    let room = (after.0 - x.end).min(after.1 - y.end).min(FAR);
    for n in 1..=room {
        let (from, to) = (own.start + n, own.end + n);
        if !row.is_same(from - 1, to - 1) {
            break;
        }
        if good(from, to) > best.0 {
            best = (good(from, to), n as isize);
        }
    }
    let by = |r: &Range<usize>| {
        r.start.saturating_add_signed(best.1)..r.end.saturating_add_signed(best.1)
    };
    (by(x), by(y))
}

/// Makes one of changes with only a word or two between them that happen to be the same; not of one that begins as it should.
fn close(parts: &mut Vec<Part>, begins: impl Fn(&Part) -> bool) {
    let long = |(x, y): &Part| x.len().max(y.len());
    let mut out: Vec<Part> = Vec::with_capacity(parts.len());
    for part in parts.drain(..) {
        match out.last_mut() {
            Some(last)
                if part.0.start - last.0.end <= 2.min(long(last).min(long(&part)) - 1)
                    && !begins(&part) =>
            {
                (last.0.end, last.1.end) = (part.0.end, part.1.end);
            }
            _ => out.push(part),
        }
    }
    *parts = out;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(a: &str, b: &str) -> (Vec<u32>, Vec<u32>) {
        let row = |t: &str| t.bytes().map(u32::from).collect();
        (row(a), row(b))
    }

    #[test]
    fn rows_are_made_of_each_other() {
        // Whatever is told, with all else as it was it makes the other row.
        let mut seed = 7_u64;
        let mut next = |most: u64| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % most
        };
        for round in 0..2000 {
            let letters = 2 + round % 40;
            let a: Vec<u32> = (0..next(60)).map(|_| next(letters) as u32).collect();
            let mut b = a.clone();
            for _ in 0..next(12) {
                let at = next(b.len() as u64 + 1) as usize;
                if next(2) == 0 && at < b.len() {
                    b.remove(at);
                } else {
                    b.insert(at, next(letters) as u32);
                }
            }
            for parts in [diff(&a, &b), shortest(&a, &b)] {
                let mut made: Vec<u32> = Vec::new();
                let mut at = 0;
                for (x, y) in &parts {
                    assert!(x.start >= at, "{a:?} {b:?} {parts:?}");
                    made.extend(&a[at..x.start]);
                    made.extend(&b[y.clone()]);
                    at = x.end;
                }
                made.extend(&a[at..]);
                assert_eq!(made, b, "{a:?} {parts:?}");
            }
        }
    }

    #[test]
    fn as_little_as_can_be_is_told() {
        for (a, b, parts) in [
            ("", "", vec![]),
            ("abc", "abc", vec![]),
            (
                "abcabba",
                "cbabac",
                vec![(0..2, 0..0), (3..3, 1..2), (5..6, 4..4), (7..7, 5..6)],
            ),
            ("aaaa", "aa", vec![(2..4, 2..2)]),
        ] {
            let (a, b) = rows(a, b);
            let told = shortest(&a, &b);
            let count = |all: &[Part]| all.iter().map(|(x, y)| x.len() + y.len()).sum::<usize>();
            assert_eq!(count(&told), count(&parts), "{told:?}");
        }
        let (a, b) = rows("one two three", "one 2 three");
        assert_eq!(diff(&a, &b), [(4..7, 4..5)]);
    }

    #[test]
    fn rows_that_have_nothing_in_common_do_not_take_for_ever() {
        let a: Vec<u32> = (0..200_000).map(|n| n % 7).collect();
        let b: Vec<u32> = (0..200_000).map(|n| n % 31 % 7 + 3).collect();
        assert!(!diff(&a, &b).is_empty());
        // Half as long again each time, all of it twice.
        let c: Vec<u32> = (0..200_000_u32).map(|n| n.trailing_zeros()).collect();
        assert!(!diff(&a, &c).is_empty() && !diff(&c, &b).is_empty());
    }
}
