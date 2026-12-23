//! Tells pages with something on them that may be letters and cannot be read: pictures, letters drawn as lines, letters without a meaning.

use std::collections::HashSet;

use kurbo::{BezPath, PathEl, Point, Rect};

use crate::error::Error;
use crate::page::MM;
use crate::pdf::Pdf;
use crate::reader::{ReadOptions, Run, With};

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
    /// The pages, by their numbers from 0, on which something may say more than [`Pdf::text`] does: pictures larger than about 4 by 4 centimetres, but for those with the words of [`Builder::scanned`](crate::Builder::scanned) or of another program over them, for nobody can say what is on them without looking; texts whose letters are drawn as shapes; and letters the file does not say the meaning of.
    pub fn unread(&self, options: &ReadOptions) -> Result<Vec<usize>, Error> {
        let mut out = Vec::new();
        for page in 0..self.pages().len() {
            if self.read(page, options, With::Pictures)?.unread {
                out.push(page);
            }
        }
        Ok(out)
    }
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
            let to = match *part {
                PathEl::MoveTo(p) => {
                    if let Some(own) = own.take().filter(|_| bends) {
                        self.shape(own, seen);
                    }
                    bends = false;
                    own = Some(Rect::from_points(p, p));
                    continue;
                }
                PathEl::LineTo(p) => p,
                PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => {
                    bends = true;
                    p
                }
                PathEl::ClosePath => continue,
            };
            own = own.map(|r| r.union_pt(to));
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
    pub fn unread(&self, runs: &[Run]) -> bool {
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
        };
        self.many
            || (self.shapes >= SHAPES && self.sizes.len() >= SIZES)
            || self.pictures.iter().any(is_scan)
            || runs.iter().any(|r| r.text.contains('\u{FFFD}'))
    }
}
