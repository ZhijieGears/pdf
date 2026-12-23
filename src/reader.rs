//! Goes through what is drawn on a page: letters, lines and pictures, with where they stand.

use std::sync::Arc;

use hayro_interpret::font::Glyph;
use hayro_interpret::hayro_cmap::BfString;
use hayro_interpret::{
    BlendMode, ClipPath, Context, Device, GlyphDrawMode, Image, InterpreterCache,
    InterpreterSettings, Paint, PathDrawMode, SoftMask, TransformExt, interpret_page,
};
use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape, Vec2};

use crate::build::{Builder, SaveOptions};
use crate::check::{Most, check};
use crate::error::{Error, Limit};
use crate::letters::encoding;
use crate::page::MM;
use crate::pdf::Pdf;
use crate::text::Word;
use crate::unread::Others;

/// How much of a page to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadOptions {
    /// Letters at most on a page.
    pub letters: usize,
    /// Bytes at most of what is unpacked for a page. What is used many times counts each time.
    pub unpacked: u64,
}

impl Default for ReadOptions {
    fn default() -> Self {
        Self {
            letters: 1_000_000,
            unpacked: 256 << 20,
        }
    }
}

impl ReadOptions {
    /// The same for what looks at a page before.
    pub(crate) fn most(&self) -> Most {
        Most {
            dots: None,
            unpacked: self.unpacked,
            letters: self.letters,
        }
    }
}

/// What was found on a page. Lengths are points, from the upper left of the page as it is shown.
#[derive(Debug, Default)]
pub(crate) struct Found {
    pub runs: Vec<Run>,
    /// Every letter that was drawn, if asked for.
    pub spots: Vec<Spot>,
    /// Lines that go straight across or down.
    pub rules: Vec<Rule>,
    /// Boxes that are filled.
    pub boxes: Vec<Rect>,
    /// Something is there that may be letters and cannot be read, if asked for.
    pub unread: bool,
}

/// What to look for besides letters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum With {
    #[default]
    Nothing,
    /// The place of each letter.
    Spots,
    /// The same, with what of it is drawn.
    Ink,
    /// Straight lines.
    Rules,
    /// Whether all of the page can be read.
    Pictures,
}

/// Where one letter stands: from where to where on its line, and which way up, as long as it is large.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Spot {
    pub from: Point,
    pub to: Point,
    pub up: Vec2,
    /// The box around what of it is drawn.
    pub ink: Option<Rect>,
    /// The number of the marked part of the page it is in, and which of all letters of that part it is.
    pub by: (i32, usize),
}

/// A straight line on a page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rule {
    /// Whether it goes across, or else down.
    pub across: bool,
    /// How far from the upper edge, or from the left one.
    pub at: f64,
    pub from: f64,
    pub to: f64,
}

impl Pdf {
    /// Reads what is drawn on a page.
    pub(crate) fn read(
        &self,
        page: usize,
        options: &ReadOptions,
        with: With,
    ) -> Result<Found, Error> {
        let mut one = Builder::new();
        one.for_screen = true;
        one.add_page(self, page)?;
        // A file with this page alone, no longer locked: what reads it finds nothing else.
        let bytes = one.save(&SaveOptions::default())?;
        check(&bytes, options.most())?;
        let size = self.pages().get(page).ok_or(Error::NoPage(page))?;
        let mut reader = Reader::new(options.letters, with);
        let around = Rect::new(0.0, 0.0, size.width * MM, size.height * MM);
        if with == With::Pictures {
            reader.clips.push(around);
        }
        interpret(bytes, around, &mut reader)?;
        if reader.letters > reader.most {
            return Err(Error::TooLarge(Limit::Letters));
        }
        let runs = seen(reader.runs, around);
        Ok(Found {
            unread: with == With::Pictures && reader.others.unread(&runs),
            runs,
            spots: reader.spots,
            rules: reader.rules,
            boxes: reader.boxes,
        })
    }
}

/// Of what is written that which stands on the page, each word once.
pub(crate) fn seen(all: Vec<Run>, around: Rect) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::with_capacity(all.len());
    for run in all {
        // What lies outside the page nobody sees.
        if !around.contains(run.from.midpoint(run.to) + run.up * run.size * 0.3) {
            continue;
        }
        // Words too are drawn once more to look bolder, or to throw a shadow.
        let mut before = runs.iter().rev().take(8);
        let near = |other: &Run| (other.from - run.from).hypot() < 0.15 * run.size;
        if !before.any(|other| other.text == run.text && near(other)) {
            runs.push(run);
        }
    }
    runs
}

/// Goes through the first page of a file, which is shown so large.
pub(crate) fn interpret(
    bytes: Vec<u8>,
    around: Rect,
    device: &mut impl for<'a> Device<'a>,
) -> Result<(), Error> {
    let pdf = hayro_interpret::hayro_syntax::Pdf::new(bytes).map_err(|_| Error::Damaged)?;
    let page = pdf.pages().first().ok_or(Error::Damaged)?;
    // What a page is measured in may be another than a point.
    let (width, _) = page.render_dimensions();
    let scale = if width > 0.0 {
        around.width() / f64::from(width)
    } else {
        1.0
    };
    let start = Affine::scale(scale) * page.initial_transform(true).to_kurbo();
    let cache = InterpreterCache::new();
    let settings = InterpreterSettings {
        cmap_resolver: Arc::new(encoding),
        ..InterpreterSettings::default()
    };
    let mut context = Context::new(start, around, &cache, page.xref(), settings);
    interpret_page(page, &mut context, device);
    Ok(())
}

/// How far apart letters of one word stand at most, in heights of a letter.
pub(crate) const GAP: f64 = 0.2;
/// How far a letter goes below its line, and how far above.
const BELOW: f64 = 0.2;
const ABOVE: f64 = 0.8;

/// Letters along one line. Lengths are points.
#[derive(Clone, Debug)]
pub(crate) struct Run {
    pub text: String,
    /// Where it begins and ends on its line.
    pub from: Point,
    pub to: Point,
    /// The way it goes, and the way its letters stand: one long, both.
    pub along: Vec2,
    pub up: Vec2,
    pub size: f64,
    pub hidden: bool,
    /// A space came after it.
    pub spaced: bool,
    /// Where its last letter begins, and how long its text was before.
    pub last: (Point, usize),
    /// Its end is not known, only guessed.
    pub guessed: bool,
    /// Where each of its letters ends in its text, and which of all that were drawn it is.
    pub letters: Vec<(usize, usize)>,
}

/// One letter as it is drawn.
struct Letter<'a> {
    text: &'a str,
    from: Point,
    to: Point,
    along: Vec2,
    up: Vec2,
    hidden: bool,
    guessed: bool,
}

impl Run {
    /// What of it such letters are, as if there were no others; none if there are none. Its place is still that of all of it.
    pub fn part(&self, is_in: impl Fn(&usize) -> bool) -> Option<Self> {
        let mut own = self.clone();
        own.text.clear();
        own.letters.clear();
        let mut from = 0;
        for (end, n) in &self.letters {
            if is_in(n) {
                own.text
                    .push_str(self.text.get(from..*end).unwrap_or_default());
                own.letters.push((own.text.len(), *n));
            }
            from = *end;
        }
        (!own.text.is_empty()).then_some(own)
    }

    /// How far from its end a point is, along its line and across.
    pub fn to(&self, point: Point) -> (f64, f64) {
        let way = point - self.to;
        (way.dot(self.along), way.cross(self.along))
    }

    /// Degrees between the ways two of them go.
    pub fn turned(&self, other: &Self) -> f64 {
        let angle = self
            .along
            .cross(other.along)
            .atan2(self.along.dot(other.along));
        angle.to_degrees().abs()
    }

    pub fn word(self) -> Word {
        let (below, above) = (self.up * -BELOW * self.size, self.up * ABOVE * self.size);
        let corners = [
            self.from + below,
            self.from + above,
            self.to + below,
            self.to + above,
        ];
        let least = |of: fn(&Point) -> f64| corners.iter().map(of).fold(f64::INFINITY, f64::min);
        let most = |of: fn(&Point) -> f64| corners.iter().map(of).fold(f64::NEG_INFINITY, f64::max);
        let (left, top) = (least(|p| p.x), least(|p| p.y));
        let turn = (-self.along.y).atan2(self.along.x).to_degrees();
        Word {
            text: self.text,
            left: left / MM,
            top: top / MM,
            width: (most(|p| p.x) - left) / MM,
            height: (most(|p| p.y) - top) / MM,
            size: self.size,
            // No -0, and nothing that is only rounding.
            turn: if turn.abs() < 0.01 { 0.0 } else { turn },
            hidden: self.hidden,
        }
    }
}

#[derive(Default)]
pub(crate) struct Reader {
    pub runs: Vec<Run>,
    /// Whether the last one may go on.
    open: bool,
    pub letters: usize,
    pub most: usize,
    pub with: With,
    pub spots: Vec<Spot>,
    by: (i32, usize),
    ink: Option<Rect>,
    rules: Vec<Rule>,
    boxes: Vec<Rect>,
    others: Others,
    /// What of the page is drawn on now, and before that was made smaller.
    clips: Vec<Rect>,
}

/// More lines than this are a drawing, not a table.
const MOST_RULES: usize = 200_000;
/// A box thinner than this, in points, is a line.
const THIN: f64 = 3.0;

impl Reader {
    pub fn new(most: usize, with: With) -> Self {
        Self {
            most,
            with,
            ..Self::default()
        }
    }

    fn letter(&mut self, letter: &Letter<'_>) {
        let Letter { text, from, to, .. } = *letter;
        let size = letter.up.hypot();
        let (up, along) = (letter.up.normalize(), letter.along.normalize());
        if !(size > 0.0 && size.is_finite() && along.is_finite() && (from - to).is_finite()) {
            return;
        }
        let number = self.spots.len();
        let with_spots = matches!(self.with, With::Spots | With::Ink);
        if with_spots {
            self.spots.push(Spot {
                from,
                to,
                up: letter.up,
                ink: self.ink,
                by: self.by,
            });
        }
        let own = |text: &String, letters: &mut Vec<(usize, usize)>| {
            if with_spots {
                letters.push((text.len(), number));
            }
        };
        let blank = text.chars().all(|c| c.is_whitespace() || c.is_control());
        if let Some(last) = self.runs.last_mut() {
            let (gap, across) = last.to(from);
            let same = last.along.dot(along) > 0.999
                && (last.size - size).abs() < 0.3 * size
                && last.hidden == letter.hidden;
            // Drawn once more at nearly the same place, to look bolder.
            let again = (from - last.last.0).hypot() < 0.1 * size
                && last.text.get(last.last.1..) == Some(text);
            if again && same {
                return;
            }
            if blank {
                last.spaced = true;
                self.open = false;
                return;
            }
            let near = if last.guessed { 0.6 } else { GAP };
            if self.open && same && across.abs() < 0.3 * size && gap.abs() < near * size {
                last.last = (from, last.text.len());
                last.text.push_str(text);
                own(&last.text, &mut last.letters);
                last.to = to;
                return;
            }
        }
        if blank {
            return;
        }
        self.open = true;
        let text = text.to_owned();
        let mut letters = Vec::new();
        own(&text, &mut letters);
        self.runs.push(Run {
            text,
            letters,
            from,
            to,
            along,
            up,
            size,
            hidden: letter.hidden,
            spaced: false,
            last: (from, 0),
            guessed: letter.guessed,
        });
    }
}

impl Reader {
    /// Keeps the lines of a path that go straight across or down.
    fn lines(&mut self, path: &BezPath, is_drawn: bool) {
        if is_drawn {
            let (mut first, mut last) = (Point::ZERO, Point::ZERO);
            for part in path.elements() {
                let next = match *part {
                    PathEl::MoveTo(p) => {
                        (first, last) = (p, p);
                        continue;
                    }
                    PathEl::LineTo(p) => p,
                    PathEl::ClosePath => first,
                    PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => {
                        last = p;
                        continue;
                    }
                };
                self.line(last, next);
                last = next;
            }
            return;
        }
        // Of what is filled the edges, one box after the other.
        let mut points: Vec<Point> = Vec::new();
        for part in path.elements().iter().chain([&PathEl::MoveTo(Point::ZERO)]) {
            match *part {
                PathEl::MoveTo(p) => {
                    self.filled(&points);
                    points.clear();
                    points.push(p);
                }
                PathEl::LineTo(p) if points.len() < 6 => points.push(p),
                PathEl::ClosePath => {}
                // No box.
                _ => points.extend([Point::ZERO; 6]),
            }
            points.truncate(7);
        }
    }

    /// A box between these corners, if they are those of one: a thin one is a line.
    fn filled(&mut self, points: &[Point]) {
        let (4..=5, [a, _, c, ..]) = (points.len(), points) else {
            return;
        };
        let mut own = Rect::from_points(*a, *c);
        let near = |a: f64, b: f64| (a - b).abs() < 0.5;
        let is_corner = |p: &Point| {
            (near(p.x, own.x0) || near(p.x, own.x1)) && (near(p.y, own.y0) || near(p.y, own.y1))
        };
        let goes_straight = |p: &[Point]| matches!(p, [a, b] if near(a.x, b.x) || near(a.y, b.y));
        if !points.iter().all(is_corner) || !points.windows(2).all(goes_straight) {
            return;
        }
        if let Some(clip) = self.clips.last() {
            own = own.intersect(*clip);
        }
        let Rect { x0, y0, x1, y1 } = own;
        let (middle, center) = (own.center().x, own.center().y);
        if y1 - y0 < THIN && x1 - x0 >= y1 - y0 {
            self.line(Point::new(x0, center), Point::new(x1, center));
        } else if x1 - x0 < THIN {
            self.line(Point::new(middle, y0), Point::new(middle, y1));
        } else if own.is_finite() {
            self.boxes.push(own);
        }
    }

    /// What of the page is drawn on now.
    fn clip(&self) -> Rect {
        let clip = self.clips.last().copied();
        clip.unwrap_or(Rect::new(0.0, 0.0, f64::MAX, f64::MAX))
    }

    fn line(&mut self, a: Point, b: Point) {
        let (wide, high) = ((a.x - b.x).abs(), (a.y - b.y).abs());
        // A hundredth of its length aside is still straight.
        let across = high <= 0.01 * wide;
        if (!across && wide > 0.01 * high) || !(wide + high).is_finite() {
            return;
        }
        let clip = self.clip();
        let (at, from, to, side, ends) = if across {
            let ends = (clip.x0, clip.x1);
            (
                a.y.midpoint(b.y),
                a.x.min(b.x),
                a.x.max(b.x),
                (clip.y0, clip.y1),
                ends,
            )
        } else {
            let ends = (clip.y0, clip.y1);
            (
                a.x.midpoint(b.x),
                a.y.min(b.y),
                a.y.max(b.y),
                (clip.x0, clip.x1),
                ends,
            )
        };
        let (from, to) = (from.max(ends.0), to.min(ends.1));
        if to > from && at >= side.0 - 1.0 && at <= side.1 + 1.0 {
            self.rules.push(Rule {
                across,
                at,
                from,
                to,
            });
        }
    }
}

impl<'a> Device<'a> for Reader {
    fn draw_glyph(
        &mut self,
        glyph: &Glyph<'a>,
        transform: Affine,
        glyph_transform: Affine,
        _: &Paint<'a>,
        mode: &GlyphDrawMode,
    ) {
        self.letters += 1;
        self.by.1 += 1;
        if self.letters > self.most {
            return;
        }
        let whole = transform * glyph_transform;
        // A thousand to the height of a letter.
        let place = |x: f64, y: f64| whole * Point::new(x, y);
        let origin = place(0.0, 0.0);
        let text = match glyph.as_unicode() {
            Some(BfString::Char(c)) => c.to_string(),
            Some(BfString::String(s)) => s,
            None => '\u{FFFD}'.to_string(),
        };
        let width = match glyph {
            Glyph::Outline(glyph) => glyph.advance_width().map(f64::from),
            Glyph::Type3(_) => None,
        };
        let (right, up) = (place(1000.0, 0.0) - origin, place(0.0, 1000.0) - origin);
        // Written downwards, letters have no width: they begin at their upper edge, and stand as if turned to the right.
        let down = width == Some(0.0) && text.chars().any(|c| c > '\u{2E7F}');
        let from = if down {
            origin + up * ABOVE + right * BELOW
        } else {
            origin
        };
        self.ink = match glyph {
            Glyph::Outline(glyph) if self.with == With::Ink => {
                let ink = (whole * glyph.outline()).bounding_box();
                (ink.is_finite() && !ink.is_zero_area()).then_some(ink)
            }
            _ => None,
        };
        self.letter(&Letter {
            text: &text,
            from,
            to: if down {
                from - up
            } else {
                place(width.unwrap_or(500.0), 0.0)
            },
            along: if down { -up } else { right },
            up: if down { right } else { up },
            hidden: matches!(mode, GlyphDrawMode::Invisible),
            guessed: width.is_none(),
        });
    }

    fn begin_marked_content(&mut self, _: &[u8], number: Option<i32>) {
        self.by = (number.unwrap_or(-1), 0);
    }
    fn set_soft_mask(&mut self, _: Option<SoftMask<'a>>) {}
    fn set_blend_mode(&mut self, _: BlendMode) {}
    fn draw_path(&mut self, path: &BezPath, to: Affine, paint: &Paint<'a>, mode: &PathDrawMode) {
        if self.with == With::Pictures {
            if matches!(mode, PathDrawMode::Fill(_)) {
                self.others.path(&(to * path), self.clip());
            }
            return;
        }
        if self.with != With::Rules || self.rules.len() + 4 * self.boxes.len() > MOST_RULES {
            return;
        }
        if matches!(paint, Paint::Color(color) if color.to_rgba().components()[3] < 0.01) {
            return;
        }
        self.lines(&(to * path), matches!(mode, PathDrawMode::Stroke(_)));
    }
    fn push_clip_path(&mut self, clip: &ClipPath) {
        if matches!(self.with, With::Rules | With::Pictures) {
            let own = clip.path.bounding_box();
            let all = self
                .clips
                .last()
                .map_or(own, |before| before.intersect(own));
            self.clips.push(all);
        }
    }
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}
    fn draw_image(&mut self, image: Image<'a, '_>, to: Affine) {
        if self.with == With::Pictures {
            let (width, height) = (f64::from(image.width()), f64::from(image.height()));
            let place = to.transform_rect_bbox(Rect::new(0.0, 0.0, width, height));
            self.others.picture(place, self.clip(), width * height);
        }
    }
    fn pop_clip_path(&mut self) {
        self.clips.pop();
    }
    fn pop_transparency_group(&mut self) {}
}
