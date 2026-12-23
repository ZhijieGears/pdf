//! Finds words on pages, with where they stand.

use std::collections::HashSet;
use std::fmt;
use std::ops::Range;

use kurbo::{Point, Rect};
use unicode_normalization::UnicodeNormalization;

use crate::error::Error;
use crate::page::{Area, MM};
use crate::pdf::Pdf;
use crate::reader::{Found, ReadOptions, Run, Spot, With};
use crate::text::joined;

/// What to look for in a text.
#[derive(Clone, Copy)]
pub enum Seek<'a> {
    /// These letters, wherever they stand. Large and small ones are the same, and so are letters that only look another way (`ﬁ` and `fi`, `１` and `1`); spaces and the ends of lines do not count, nor does a hyphen at the end of a line.
    Text(&'a str),
    /// The same, but only where no letter and no number stands right before or behind it.
    Word(&'a str),
    /// Whatever this finds, by where it begins and ends in the text: a pattern for the numbers of accounts, say. It is given the text of a page as [`Pdf::text`] tells it.
    Any(&'a dyn Fn(&str) -> Vec<Range<usize>>),
}

impl fmt::Debug for Seek<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // What is looked for may be what nobody is to see.
        f.write_str(match self {
            Self::Text(_) => "Text(***)",
            Self::Word(_) => "Word(***)",
            Self::Any(_) => "Any(..)",
        })
    }
}

/// What was found on a page.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    /// As it stands there.
    pub text: String,
    /// Where: once for each line it goes over.
    pub places: Vec<Area>,
}

impl Pdf {
    /// Finds words on these pages, counted from 0, in the order the file has them. Those that are there and not seen are found, too.
    pub fn find(
        &self,
        pages: Range<usize>,
        what: Seek<'_>,
        options: &ReadOptions,
    ) -> Result<Vec<Hit>, Error> {
        self.hits(pages, what, options, |_, text, letters| {
            Some((text, letters))
        })
    }

    /// What stands beside a label on these pages, counted from 0: the number of an invoice, the sum to be paid. It is what comes next to the right on the same line, however far, without a colon, up to a wide gap or to a word that ends in a colon, which is the next label. Labels with nothing beside them are left out.
    ///
    /// Give the label as a whole: beside `Total` of `Total a pagar 12,50` stands `a pagar`.
    pub fn beside(
        &self,
        pages: Range<usize>,
        label: Seek<'_>,
        options: &ReadOptions,
    ) -> Result<Vec<Hit>, Error> {
        self.hits(pages, label, options, |found, _, letters| {
            beside(found, &letters)
        })
    }

    fn hits(
        &self,
        pages: Range<usize>,
        what: Seek<'_>,
        options: &ReadOptions,
        told: impl Fn(&Found, String, Vec<usize>) -> Option<(String, Vec<usize>)>,
    ) -> Result<Vec<Hit>, Error> {
        let mut hits = Vec::new();
        for page in pages {
            let found = self.read(page, options, With::Spots)?;
            for (text, letters) in what.among(&found.runs) {
                let Some((text, letters)) = told(&found, text, letters) else {
                    continue;
                };
                let own = letters.iter().filter_map(|n| found.spots.get(*n));
                let places = lines(own, Spot::around);
                hits.push(Hit {
                    text,
                    places: places.into_iter().map(|r| area(page, r)).collect(),
                });
            }
        }
        Ok(hits)
    }
}

const COLONS: [char; 2] = [':', '：'];

/// What stands beside a label of these letters.
fn beside(found: &Found, label: &[usize]) -> Option<(String, Vec<usize>)> {
    let last = found.spots.get(*label.last()?)?;
    let (along, up) = (last.to - last.from, last.up);
    let long = along.hypot();
    if long <= 0.0 || up.hypot() <= 0.0 {
        return None;
    }
    let is_beside = |n: &usize| {
        found.spots.get(*n).is_some_and(|s| {
            let way = s.from.midpoint(s.to) - last.to;
            let across = (s.from - last.to).dot(up).abs();
            !label.contains(n) && way.dot(along) > 0.0 && across < 0.5 * up.hypot2()
        })
    };
    let own = found
        .runs
        .iter()
        .filter(|r| r.along.dot(along) > 0.99 * long);
    let mut parts: Vec<(f64, f64, Run)> = own
        .filter_map(|r| {
            let part = r.part(is_beside)?;
            let ends = part.letters.iter().filter_map(|(_, n)| {
                let s = found.spots.get(*n)?;
                let at = |p: Point| (p - last.to).dot(along) / long;
                Some((at(s.from), at(s.to)))
            });
            let (from, to) = ends.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?;
            Some((from, to, part))
        })
        .collect();
    parts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut all: Vec<(f64, Run)> = Vec::new();
    for (from, to, mut part) in parts {
        let Some((end, _)) = all.last() else {
            // A colon that belongs to the label, and dots that lead from it to what is beside.
            let is_dots = part.text.len() > 1 && part.text.chars().all(|c| ".·…_".contains(c));
            while part.text.starts_with(COLONS) {
                let first = part.letters.first()?.1;
                let Some(rest) = part.part(|n| *n != first) else {
                    part.text.clear();
                    break;
                };
                part = rest;
            }
            if part.text.ends_with(COLONS) {
                return None;
            }
            if !part.text.is_empty() && !is_dots {
                all.push((to, part));
            }
            continue;
        };
        if from - end > 1.5 * part.size || part.text.ends_with(COLONS) || part.text.contains('：')
        {
            break;
        }
        all.push((end.max(to), part));
    }
    let runs: Vec<Run> = all.into_iter().map(|(_, r)| r).collect();
    let letters = runs.iter().flat_map(|r| &r.letters).map(|(_, n)| *n);
    let letters: Vec<usize> = letters.collect();
    (!runs.is_empty()).then(|| (joined(&runs, ' ').0, letters))
}

/// Words that stand upright, line by line as they are read; all others are left out.
fn by_lines(runs: &[Run]) -> Vec<Run> {
    let mut all: Vec<Run> = runs.iter().filter(|r| r.along.x > 0.999).cloned().collect();
    all.sort_by(|a, b| a.from.y.total_cmp(&b.from.y));
    let mut line = 0;
    let mut starts = vec![0];
    for (n, run) in all.iter().enumerate() {
        let first = all.get(line).map_or(0.0, |r| r.from.y);
        if run.from.y - first > 0.4 * run.size {
            line = n;
            starts.push(n);
        }
    }
    starts.push(all.len());
    for pair in starts.windows(2) {
        if let [from, to] = pair
            && let Some(line) = all.get_mut(*from..*to)
        {
            line.sort_by(|a, b| a.from.x.total_cmp(&b.from.x));
        }
    }
    all
}

impl Spot {
    /// The box around it, for any letter.
    pub fn around(&self) -> Rect {
        let (below, above) = (self.up * -0.2, self.up * 0.8);
        let own = Rect::from_points(self.from + below, self.to + above);
        own.union_pt(self.from + above).union_pt(self.to + below)
    }
}

/// The boxes around letters, one for each line.
pub(crate) fn lines<'s>(
    spots: impl Iterator<Item = &'s Spot>,
    around: impl Fn(&Spot) -> Rect,
) -> Vec<Rect> {
    let mut all: Vec<Rect> = Vec::new();
    let mut before: Option<&Spot> = None;
    for spot in spots {
        let goes_on = before.is_some_and(|b| {
            let (way, size) = (spot.from - b.from, b.up.hypot());
            // One box for letters that go to all sides would be too large.
            let along = b.to - b.from;
            let straight = along.x.abs().min(along.y.abs()) < 0.02 * size;
            straight && way.dot(b.up).abs() < 0.5 * size * size && way.hypot() < 20.0 * size
        });
        match all.last_mut() {
            Some(last) if goes_on => *last = last.union(around(spot)),
            _ => all.push(around(spot)),
        }
        before = Some(spot);
    }
    all
}

pub(crate) fn area(page: usize, own: Rect) -> Area {
    Area {
        page,
        left: own.x0 / MM,
        top: own.y0 / MM,
        width: own.width() / MM,
        height: own.height() / MM,
    }
}

/// A part of a page, in points.
pub(crate) fn rect(own: &Area) -> Rect {
    let (left, top) = (own.left * MM, own.top * MM);
    Rect::new(left, top, left + own.width * MM, top + own.height * MM)
}

/// A text without what does not count in it, and for each of its bytes the place it came from.
struct Plain {
    text: String,
    from: Vec<Range<usize>>,
}

impl Plain {
    /// Without hyphens at the ends of lines, if asked for.
    fn new(text: &str, without_hyphens: bool) -> Self {
        let mut out = Self {
            text: String::new(),
            from: Vec::new(),
        };
        let mut all = text.char_indices().peekable();
        while let Some((at, c)) = all.next() {
            let ends_line = || {
                let after = text.get(at + c.len_utf8()..).unwrap_or_default();
                after.trim_start_matches(' ').starts_with('\n')
            };
            let is_hyphen = matches!(c, '-' | '\u{2010}');
            if (c.is_whitespace() && c != FAR)
                || c == '\u{AD}'
                || c == '\u{200B}'
                || (without_hyphens && is_hyphen && ends_line())
            {
                continue;
            }
            // Marks go with the letter before them.
            let mut end = at + c.len_utf8();
            let mut own = String::from(c);
            while let Some((_, mark)) =
                all.next_if(|(_, c)| unicode_normalization::char::is_combining_mark(*c))
            {
                own.push(mark);
                end += mark.len_utf8();
            }
            let plain: String = own
                .nfkc()
                .flat_map(char::to_lowercase)
                .filter(|c| !c.is_whitespace() || *c == FAR)
                .collect();
            // Some of them come apart only when they are small.
            let plain: String = plain.nfkc().collect();
            out.from.extend(std::iter::repeat_n(at..end, plain.len()));
            out.text.push_str(&plain);
        }
        out
    }
}

/// Stands between words of one line that are far from each other: they are not read as one.
const FAR: char = '\t';

/// Whether a letter belongs to a writing that goes to the left: its words may stand in a file last letter first.
fn goes_left(c: char) -> bool {
    matches!(c, '\u{590}'..='\u{8FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFC}')
}

impl Seek<'_> {
    /// Where it is in what a page has, as it stands there and by the letters it is made of: in the order the file has the words, and in that they are read in.
    pub(crate) fn among(&self, runs: &[Run]) -> Vec<(String, Vec<usize>)> {
        let mut out = Vec::new();
        let mut known = HashSet::new();
        for own in [None, Some(by_lines(runs))] {
            let (text, letters) = joined(own.as_deref().unwrap_or(runs), FAR);
            let text = match self {
                Self::Any(_) => text.replace(FAR, " "),
                Self::Text(_) | Self::Word(_) => text,
            };
            for range in self.find(&text) {
                let from = letters.partition_point(|(end, _)| *end <= range.start);
                let to = letters.partition_point(|(end, _)| *end < range.end) + 1;
                let own = letters.get(from..to.min(letters.len())).unwrap_or_default();
                let own: Vec<usize> = own.iter().map(|(_, n)| *n).collect();
                let before = known.len();
                known.extend(own.iter().copied());
                if known.len() > before {
                    out.push((text.get(range).unwrap_or_default().to_owned(), own));
                }
            }
        }
        out
    }

    /// Where it is in a text, from the first to the last; those that overlap are one.
    pub(crate) fn find(&self, text: &str) -> Vec<Range<usize>> {
        let mut all: Vec<Range<usize>> = Vec::new();
        match self {
            Self::Any(find) => {
                let fine = |r: &Range<usize>| r.start < r.end && text.get(r.clone()).is_some();
                all.extend(find(text).into_iter().filter(fine));
            }
            Self::Text(words) | Self::Word(words) => {
                let own = Plain::new(words, false).text;
                if own.is_empty() {
                    return Vec::new();
                }
                let mut asked = vec![own.clone()];
                if own.contains(goes_left) {
                    asked.push(own.chars().rev().collect());
                }
                let is_end = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
                for without in [false, true] {
                    let plain = Plain::new(text, without);
                    for asked in &asked {
                        for at in memchr::memmem::find_iter(plain.text.as_bytes(), asked.as_bytes())
                        {
                            let first = plain.from.get(at);
                            let last = plain.from.get(at + asked.len() - 1);
                            let (Some(first), Some(last)) = (first, last) else {
                                continue;
                            };
                            let own = first.start..last.end;
                            let before = text.get(..own.start).and_then(|t| t.chars().next_back());
                            let after = text.get(own.end..).and_then(|t| t.chars().next());
                            if matches!(self, Self::Text(_)) || (is_end(before) && is_end(after)) {
                                all.push(own);
                            }
                        }
                    }
                }
            }
        }
        all.sort_by_key(|r| (r.start, r.end));
        let mut out: Vec<Range<usize>> = Vec::new();
        for range in all {
            match out.last_mut() {
                Some(last) if range.start < last.end => last.end = last.end.max(range.end),
                _ => out.push(range),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;

    fn found<'t>(what: Seek<'_>, text: &'t str) -> Vec<&'t str> {
        what.find(text)
            .into_iter()
            .map(|r| text.get(r).unwrap())
            .collect()
    }

    #[test]
    fn words_are_found_however_they_are_written() {
        for (words, text, is) in [
            (
                "john doe",
                "Mr JOHN\nDoe and J ohn doe",
                vec!["JOHN\nDoe", "J ohn doe"],
            ),
            ("office", "the oﬃce", vec!["oﬃce"]),
            (
                "contract",
                "a con-\ntract, a con-tract",
                vec!["con-\ntract"],
            ),
            (
                "con-tract",
                "a con-\ntract, a con-tract",
                vec!["con-\ntract", "con-tract"],
            ),
            ("１２3", "0123", vec!["123"]),
            ("é", "cafe\u{301}", vec!["e\u{301}"]),
            ("张三", "委托人：张 三", vec!["张 三"]),
            ("STRASSE", "Straße", vec![]),
            ("שלום", "םולש שלום", vec!["םולש", "שלום"]),
            ("aa", "aaaa", vec!["aa", "aa"]),
            ("  ", "a  b", vec![]),
            ("ab", "a\tb", vec![]),
        ] {
            assert_eq!(found(Seek::Text(words), text), is, "{words}");
        }
        assert_eq!(
            found(Seek::Text("ann"), "Anna, Ann, Joann"),
            ["Ann", "Ann", "ann"]
        );
        assert_eq!(found(Seek::Word("ann"), "Anna, Ann, Joann"), ["Ann"]);
        let digits = |t: &str| {
            t.match_indices("12")
                .map(|(n, _)| n..n + 2)
                .chain([3..3, 0..999])
                .collect()
        };
        assert_eq!(found(Seek::Any(&digits), "a 12 b 12"), ["12", "12"]);
        assert_eq!(format!("{:?}", Seek::Text("secret")), "Text(***)");
    }
}
