//! Takes the words out of pages, with where they stand.

use std::sync::Arc;

use hayro_interpret::font::Glyph;
use hayro_interpret::hayro_cmap::BfString;
use hayro_interpret::{
    BlendMode, ClipPath, Context, Device, GlyphDrawMode, Image, InterpreterCache,
    InterpreterSettings, Paint, PathDrawMode, SoftMask, TransformExt, interpret_page,
};
use kurbo::{Affine, BezPath, Point, Rect, Vec2};

use crate::build::{Builder, SaveOptions};
use crate::check::check;
use crate::error::{Error, Limit};
use crate::letters::encoding;
use crate::page::MM;
use crate::pdf::Pdf;

/// How much of a page to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextOptions {
    /// Letters at most.
    pub letters: usize,
    /// Bytes at most of what is unpacked for the page. What is used many times counts each time.
    pub unpacked: u64,
}

impl Default for TextOptions {
    fn default() -> Self {
        Self {
            letters: 1_000_000,
            unpacked: 256 << 20,
        }
    }
}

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
    pub fn words(&self, page: usize, options: &TextOptions) -> Result<Vec<Word>, Error> {
        let runs = self.runs(page, options)?;
        Ok(runs.into_iter().map(Run::word).collect())
    }

    /// The text of a page, by its number from 0: its words in the order the file has them, with a new line wherever the next word is on another.
    pub fn text(&self, page: usize, options: &TextOptions) -> Result<String, Error> {
        let mut out = String::new();
        let mut last: Option<Run> = None;
        for run in self.runs(page, options)? {
            if let Some(last) = &last {
                let (along, across) = last.to(run.from);
                let same = across.abs() < last.size.max(run.size) * 0.5 && last.turned(&run) < 1.0;
                if !same {
                    out.push('\n');
                } else if along.abs() > last.size.min(run.size) * GAP || last.spaced {
                    out.push(' ');
                }
            }
            out.push_str(&run.text);
            last = Some(run);
        }
        Ok(out)
    }

    fn runs(&self, page: usize, options: &TextOptions) -> Result<Vec<Run>, Error> {
        let mut one = Builder::new();
        one.for_screen = true;
        one.add_page(self, page)?;
        // A file with this page alone, no longer locked: what reads it finds nothing else.
        let bytes = one.save(&SaveOptions::default())?;
        check(&bytes, None, options.unpacked)?;
        let size = self.pages().get(page).ok_or(Error::NoPage(page))?;
        let pdf = hayro_interpret::hayro_syntax::Pdf::new(bytes).map_err(|_| Error::Damaged)?;
        let page = pdf.pages().first().ok_or(Error::Damaged)?;
        // What a page is measured in may be another than a point.
        let (width, _) = page.render_dimensions();
        let scale = if width > 0.0 {
            size.width * MM / f64::from(width)
        } else {
            1.0
        };
        let start = Affine::scale(scale) * page.initial_transform(true).to_kurbo();
        let cache = InterpreterCache::new();
        let settings = InterpreterSettings {
            cmap_resolver: Arc::new(encoding),
            ..InterpreterSettings::default()
        };
        let around = Rect::new(0.0, 0.0, size.width * MM, size.height * MM);
        let mut context = Context::new(start, around, &cache, page.xref(), settings);
        let mut reader = Reader {
            runs: Vec::new(),
            open: false,
            letters: 0,
            most: options.letters,
        };
        interpret_page(page, &mut context, &mut reader);
        if reader.letters > reader.most {
            return Err(Error::TooLarge(Limit::Letters));
        }
        let mut runs: Vec<Run> = Vec::with_capacity(reader.runs.len());
        for run in reader.runs {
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
        Ok(runs)
    }
}

/// How far apart letters of one word stand at most, in heights of a letter.
const GAP: f64 = 0.2;
/// How far a letter goes below its line, and how far above.
const BELOW: f64 = 0.2;
const ABOVE: f64 = 0.8;

/// Letters along one line. Lengths are points.
#[derive(Clone, Debug)]
struct Run {
    text: String,
    /// Where it begins and ends on its line.
    from: Point,
    to: Point,
    /// The way it goes, and the way its letters stand: one long, both.
    along: Vec2,
    up: Vec2,
    size: f64,
    hidden: bool,
    /// A space came after it.
    spaced: bool,
    /// Where its last letter begins, and how long its text was before.
    last: (Point, usize),
    /// Its end is not known, only guessed.
    guessed: bool,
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
    /// How far from its end a point is, along its line and across.
    fn to(&self, point: Point) -> (f64, f64) {
        let way = point - self.to;
        (way.dot(self.along), way.cross(self.along))
    }

    /// Degrees between the ways two of them go.
    fn turned(&self, other: &Self) -> f64 {
        let angle = self
            .along
            .cross(other.along)
            .atan2(self.along.dot(other.along));
        angle.to_degrees().abs()
    }

    fn word(self) -> Word {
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

struct Reader {
    runs: Vec<Run>,
    /// Whether the last one may go on.
    open: bool,
    letters: usize,
    most: usize,
}

impl Reader {
    fn letter(&mut self, letter: &Letter<'_>) {
        let Letter { text, from, to, .. } = *letter;
        let size = letter.up.hypot();
        let (up, along) = (letter.up.normalize(), letter.along.normalize());
        if !(size > 0.0 && size.is_finite() && along.is_finite() && (from - to).is_finite()) {
            return;
        }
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
                last.to = to;
                return;
            }
        }
        if blank {
            return;
        }
        self.open = true;
        self.runs.push(Run {
            text: text.to_owned(),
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

    fn set_soft_mask(&mut self, _: Option<SoftMask<'a>>) {}
    fn set_blend_mode(&mut self, _: BlendMode) {}
    fn draw_path(&mut self, _: &BezPath, _: Affine, _: &Paint<'a>, _: &PathDrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}
    fn draw_image(&mut self, _: Image<'a, '_>, _: Affine) {}
    fn pop_clip_path(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}
