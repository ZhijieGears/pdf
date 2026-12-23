//! The words of a page.

use kurbo::Rect;

use crate::error::Error;
use crate::page::{Area, MM};
use crate::pdf::Pdf;
use crate::reader::{Found, GAP, ReadOptions, Run, With};

/// Letters that stand together on a page, with no space in them. Lengths are millimetres, from the upper left of the page as it is shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Word {
    /// The letters. One the file does not tell is `\u{FFFD}`.
    pub text: String,
    /// From the left edge of the page to the word.
    pub left: f64,
    /// From the upper edge of the page to the word.
    pub top: f64,
    /// Its width: of the box around it if it is turned.
    pub width: f64,
    /// Its height, for any letters: of the box around it if it is turned.
    pub height: f64,
    /// The size of its letters, in points.
    pub size: f64,
    /// Degrees it is turned to the left: 0 for a word that stands upright, 90 for one that runs upwards.
    pub turn: f64,
    /// It is there and not seen: put behind the picture of a page by what read it, mostly; or the value of a field nobody has drawn yet, in letters the form has no typeface for.
    pub hidden: bool,
}

impl Pdf {
    /// The words of a page, by its number from 0, in the order the file has them.
    pub fn words(&self, page: usize, options: &ReadOptions) -> Result<Vec<Word>, Error> {
        let runs = self.read(page, options, With::Nothing)?.runs;
        Ok(runs.into_iter().map(Run::word).collect())
    }

    /// The text of a page, by its number from 0: its words in the order the file has them, with a new line wherever the next word is on another.
    pub fn text(&self, page: usize, options: &ReadOptions) -> Result<String, Error> {
        Ok(joined(&self.read(page, options, With::Nothing)?.runs, ' ').0)
    }

    /// The text that stands within these parts of pages: of a field of a printed form, or what a highlight marks. A letter belongs to it if its middle is within. A new line for each part.
    pub fn text_in(&self, areas: &[Area], options: &ReadOptions) -> Result<String, Error> {
        let mut out: Vec<String> = Vec::new();
        let mut last: Option<(usize, Found)> = None;
        for area in areas {
            let found = match last.take() {
                Some((page, found)) if page == area.page => found,
                _ => self.read(area.page, options, With::Spots)?,
            };
            let (left, top) = (area.left * MM, area.top * MM);
            let own = Rect::new(left, top, left + area.width * MM, top + area.height * MM);
            let is_in = |n: &usize| {
                let spot = found.spots.get(*n);
                spot.is_some_and(|s| own.contains(s.from.midpoint(s.to) + s.up * 0.3))
            };
            let runs: Vec<Run> = found.runs.iter().filter_map(|r| r.part(is_in)).collect();
            out.push(joined(&runs, ' ').0);
            last = Some((area.page, found));
        }
        Ok(out.join("\n"))
    }
}

/// The text of words in a row, with this between those of one line that are far from each other, and where each letter that is known ends in it.
pub(crate) fn joined(runs: &[Run], far: char) -> (String, Vec<(usize, usize)>) {
    let mut out = String::new();
    let mut letters = Vec::new();
    let mut last: Option<&Run> = None;
    for run in runs {
        if let Some(last) = last {
            let (along, across) = last.to(run.from);
            let same = across.abs() < last.size.max(run.size) * 0.5 && last.turned(run) < 1.0;
            let size = last.size.min(run.size);
            if !same {
                out.push('\n');
            } else if along.abs() > 1.5 * size {
                out.push(far);
            } else if along.abs() > size * GAP || last.spaced {
                out.push(' ');
            }
        }
        letters.extend(run.letters.iter().map(|(end, n)| (out.len() + end, *n)));
        out.push_str(&run.text);
        last = Some(run);
    }
    (out, letters)
}
