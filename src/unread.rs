//! Tells pages with something on them that may be letters and cannot be read: pictures, letters drawn as lines, letters without a meaning.

use std::collections::HashSet;

use kurbo::{BezPath, PathEl, Point, Rect};

use crate::error::Error;
use crate::page::{Area, MM};
use crate::pdf::Pdf;
use crate::reader::{Found, ReadOptions, Run, With};
use crate::seek::rect;

/// Square millimetres from which on a picture may be a scan: a logo or a seal is smaller.
const LARGE: f64 = 1500.0;
/// Millimetres from which on letters have room in it.
const HIGH: f64 = 8.0;
/// Dots a square millimetre letters need at least: 35 an inch.
const FINE: f64 = 2.0;
/// So many letters over a picture say what is on it.
const TOLD: usize = 10;
/// So many shapes as large as letters are a text, if so many sizes are among them: the dots of a chart are all of one.
const SHAPES: usize = 40;
const SIZES: usize = 12;
/// More pictures than this are not put together one by one.
const MOST: usize = 2000;

impl Pdf {
    /// The pages, by their numbers from 0, on which something may say more than [`Pdf::text`] does: pictures larger than about 4 by 4 centimetres, but for those with the words of [`Builder::scanned`](crate::Builder::scanned) or of another program over them, for nobody can say what is on them without looking; texts whose letters are drawn as shapes; and letters the file does not say the meaning of, but for single signs.
    pub fn unread(&self, options: &ReadOptions) -> Result<Vec<usize>, Error> {
        self.unread_but(&[], options)
    }

    /// The same, but for pictures that lie within these areas.
    pub(crate) fn unread_but(
        &self,
        but: &[Area],
        options: &ReadOptions,
    ) -> Result<Vec<usize>, Error> {
        let mut out = Vec::new();
        for page in 0..self.pages().len() {
            let but = but.iter().filter(|a| a.page == page);
            let but: Vec<Rect> = but.map(rect).collect();
            if self.read(page, options, With::Pictures)?.unread(&but) {
                out.push(page);
            }
        }
        Ok(out)
    }
}

impl Found {
    /// Whether something on the page may say more than its words do, if it was read [`With::Pictures`]. Not the pictures within these boxes.
    pub fn unread(&self, but: &[Rect]) -> bool {
        self.others.unread(&self.runs, but)
    }
}

/// Whether there are letters without a meaning. One that stands alone is a sign, before each line of a list say, and no part of a word.
pub(crate) fn lost(runs: &[Run]) -> bool {
    let has = |r: &Run| r.text.contains('\u{FFFD}');
    let is_alone = |r: &Run| r.text == "\u{FFFD}";
    runs.iter().any(|r| has(r) && !is_alone(r))
        || runs
            .windows(2)
            .any(|w| matches!(w, [a, b] if is_alone(a) && is_alone(b)))
}

/// What is on a page besides letters.
#[derive(Debug, Default)]
pub(crate) struct Others {
    /// The pictures: where they stand, in points, and how many dots they have. Those that touch are one.
    pictures: Vec<(Rect, f64)>,
    many: bool,
    shapes: usize,
    sizes: HashSet<(i32, i32)>,
}

impl Others {
    pub fn picture(&mut self, place: Rect, seen: Rect, dots: f64) {
        let own = place.intersect(seen);
        if own.is_zero_area() || !own.is_finite() || !dots.is_finite() {
            return;
        }
        let mut all = (own, dots * own.area() / place.area());
        // Scans come in strips and tiles, too.
        let near = |a: &Rect, b: &Rect| {
            let wide = a.x0.max(b.x0) - a.x1.min(b.x1);
            let high = a.y0.max(b.y0) - a.y1.min(b.y1);
            wide < 1.0 && high < 1.0
        };
        while let Some(n) = self.pictures.iter().position(|(p, _)| near(p, &all.0)) {
            let (place, dots) = self.pictures.swap_remove(n);
            all = (place.union(all.0), dots + all.1);
        }
        self.pictures.push(all);
        self.many |= self.pictures.len() > MOST;
        self.pictures.truncate(MOST);
    }

    /// A path that is filled.
    pub fn path(&mut self, path: &BezPath, seen: Rect) {
        if self.shapes >= SHAPES && self.sizes.len() >= SIZES {
            return;
        }
        let mut own: Option<Rect> = None;
        let mut bends = false;
        for part in path.elements().iter().chain([&PathEl::MoveTo(Point::ZERO)]) {
            let to: &[Point] = match part {
                PathEl::MoveTo(p) => {
                    if let Some(own) = own.take().filter(|_| bends) {
                        self.shape(own, seen);
                    }
                    bends = false;
                    own = Some(Rect::from_points(*p, *p));
                    continue;
                }
                PathEl::LineTo(p) => &[*p],
                PathEl::QuadTo(a, p) => &[*a, *p],
                PathEl::CurveTo(a, b, p) => &[*a, *b, *p],
                PathEl::ClosePath => continue,
            };
            bends |= to.len() > 1;
            own = own.map(|r| to.iter().fold(r, |r, p| r.union_pt(*p)));
        }
    }

    fn shape(&mut self, own: Rect, seen: Rect) {
        let size = 2.0..60.0;
        if size.contains(&own.width())
            && size.contains(&own.height())
            && seen.contains(own.center())
        {
            self.shapes += 1;
            let whole = |n: f64| (n * 4.0).round() as i32;
            self.sizes.insert((whole(own.width()), whole(own.height())));
        }
    }

    /// Whether something of it, or of these words, may say more than they do.
    fn unread(&self, runs: &[Run], but: &[Rect]) -> bool {
        let is_scan = |(place, dots): &(Rect, f64)| {
            let (wide, high) = (place.width() / MM, place.height() / MM);
            let is_told = || {
                let own = runs
                    .iter()
                    .filter(|r| r.hidden && place.contains(r.from.midpoint(r.to)));
                own.map(|r| r.text.chars().count()).sum::<usize>() >= TOLD
            };
            wide.min(high) >= HIGH
                && wide * high >= LARGE
                && dots / (wide * high) >= FINE
                && !is_told()
                && !but
                    .iter()
                    .any(|b| b.inflate(1.0, 1.0).union(*place) == b.inflate(1.0, 1.0))
        };
        self.many
            || (self.shapes >= SHAPES && self.sizes.len() >= SIZES)
            || self.pictures.iter().any(is_scan)
            || lost(runs)
    }
}
