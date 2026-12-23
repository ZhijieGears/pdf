//! Writes text into a box: finds the typefaces for its letters, breaks its lines, makes it as large as fits.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use unicode_normalization::char::canonical_combining_class;
use unicode_normalization::{IsNormalized, UnicodeNormalization, is_nfc_quick};

use crate::error::{Error, Limit};
use crate::font::{Code, Font};
use crate::page::number;
#[cfg(feature = "typefaces")]
use crate::typeface::Sort;

/// One shape that is drawn. Lengths are thousandths of the height of a letter.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Glyph {
    pub code: u16,
    /// How wide the typeface says it is.
    pub width: f64,
    /// How far the next one stands from it.
    pub advance: f64,
    /// Where it is drawn, from where it stands.
    pub x: f64,
    pub y: f64,
}

/// What a letter is written with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum With {
    /// The typeface the field names.
    Own,
    /// One of those the caller gave.
    #[cfg(feature = "typefaces")]
    Given(usize),
    /// The one every program has.
    Helvetica,
    /// None has it: a box is drawn.
    Nothing,
}

/// Letters that are not parted.
#[derive(Clone, Debug)]
struct Piece {
    letter: char,
    with: With,
    way: u8,
    glyphs: std::ops::Range<usize>,
    width: f64,
}

/// One line of the text of a field, with nothing yet decided on its size.
#[derive(Clone, Debug, Default)]
pub(crate) struct Line {
    pieces: Vec<Piece>,
    glyphs: Vec<Glyph>,
}

/// All there is to write with.
pub(crate) struct Case<'t> {
    helvetica: Font,
    #[cfg(feature = "typefaces")]
    pub given: Vec<Sort<'t>>,
    /// Letters that may still be written.
    letters: usize,
    /// Letters none has are drawn as boxes, and written there for those who read the page. Without it they are an error.
    pub boxes: bool,
    /// Those that were drawn so, by their codes: the first is none.
    pub lost: Vec<char>,
    /// Without typefaces of the caller there is nothing it refers to.
    _lives: std::marker::PhantomData<&'t ()>,
}

/// Letters that are not seen, and need no typeface.
pub(crate) fn is_silent(letter: char) -> bool {
    matches!(letter, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}' | '\u{AD}')
}

impl<'t> Case<'t> {
    pub fn new(letters: usize) -> Self {
        Self {
            helvetica: Font::helvetica(),
            #[cfg(feature = "typefaces")]
            given: Vec::new(),
            letters,
            boxes: false,
            lost: vec!['\u{FFFD}'],
            _lives: std::marker::PhantomData,
        }
    }

    fn all(&self, own: Option<&Font>) -> Vec<With> {
        let mut all: Vec<With> = own.map(|_| With::Own).into_iter().collect();
        #[cfg(feature = "typefaces")]
        all.extend((0..self.given.len()).map(With::Given));
        all.push(With::Helvetica);
        all
    }

    fn has(&self, with: With, own: Option<&Font>, letter: char) -> bool {
        match with {
            With::Own => own.is_some_and(|f| f.get(letter).is_some()),
            #[cfg(feature = "typefaces")]
            With::Given(n) => self
                .given
                .get(n)
                .is_some_and(|f| f.has(letter) || (letter.is_whitespace() && f.has(' '))),
            With::Helvetica => self.helvetica.get(letter).is_some(),
            With::Nothing => true,
        }
    }

    /// Finds what to write a line with: one typeface for all of it if there is one that has all its letters, the field's own first; else one for each letter.
    fn choose(&self, own: Option<&Font>, letters: &[(usize, char)]) -> Result<Vec<With>, String> {
        let all = self.all(own);
        // Each once, in the order they are written.
        let mut met = HashSet::new();
        let needed: Vec<char> = letters
            .iter()
            .map(|(_, c)| *c)
            .filter(|c| !is_silent(*c) && met.insert(*c))
            .collect();
        if let Some(with) = all
            .iter()
            .find(|w| needed.iter().all(|c| self.has(**w, own, *c)))
        {
            return Ok(vec![*with; letters.len()]);
        }
        let mut found = HashMap::new();
        let mut lacking = String::new();
        for letter in needed {
            let with = all.iter().copied().find(|w| self.has(*w, own, letter));
            if with.is_none() {
                lacking.push(letter);
            }
            found.insert(letter, with.unwrap_or(With::Nothing));
        }
        if !lacking.is_empty() && !self.boxes {
            return Err(lacking);
        }
        let mut last = None;
        let mut out = Vec::with_capacity(letters.len());
        for (_, letter) in letters {
            // A space goes with the letter before it.
            let with = last
                .filter(|_| letter.is_whitespace() || is_silent(*letter))
                .or_else(|| found.get(letter).copied())
                .unwrap_or(With::Helvetica);
            last = Some(with).filter(|w| *w != With::Nothing);
            out.push(with);
        }
        Ok(out)
    }

    /// Lays out the lines of a text, however long; with its letters apart, none is drawn together with another. Which letters are lacking is the error within.
    pub fn lines(
        &mut self,
        own: Option<&Font>,
        text: &str,
        apart: bool,
    ) -> Result<Result<Vec<Line>, String>, Error> {
        let letters: Vec<(usize, char)> = text.char_indices().filter(|(_, c)| *c != '\n').collect();
        self.letters = self
            .letters
            .checked_sub(letters.len())
            .ok_or(Error::TooLarge(Limit::Letters))?;
        let withs = match self.choose(own, &letters) {
            Ok(withs) => withs,
            Err(lacking) => return Ok(Err(lacking)),
        };
        let mut withs = withs.into_iter();
        let lines = text.split('\n').map(|line| {
            let count = line.chars().count();
            let own_withs: Vec<With> = withs.by_ref().take(count).collect();
            self.line(own, line, &own_withs, apart)
        });
        Ok(Ok(lines.collect()))
    }

    fn line(&mut self, own: Option<&Font>, text: &str, withs: &[With], apart: bool) -> Line {
        let letters: Vec<(usize, char)> = text.char_indices().collect();
        #[cfg(feature = "typefaces")]
        let ways = crate::typeface::ways(text);
        // Without typefaces of the caller every letter stands by itself, and goes to the right.
        #[cfg(not(feature = "typefaces"))]
        let ways: Vec<u8> = Vec::new();
        #[cfg(not(feature = "typefaces"))]
        let _ = apart;
        let way = |at: usize| ways.get(at).copied().unwrap_or(0);
        let mut line = Line::default();
        let mut at = 0;
        while let (Some((from, first)), Some(with)) = (letters.get(at), withs.get(at)) {
            let simple = match with {
                With::Own => own,
                With::Helvetica => Some(&self.helvetica),
                #[cfg(feature = "typefaces")]
                With::Given(n) => {
                    // As many letters as can be laid out together.
                    let mut end = at + 1;
                    let mut script = None;
                    crate::typeface::goes_on(&mut script, *first);
                    while let (Some((n, c)), Some(w)) = (letters.get(end), withs.get(end)) {
                        if apart
                            || w != with
                            || way(*n) != way(*from)
                            || !crate::typeface::goes_on(&mut script, *c)
                        {
                            break;
                        }
                        end += 1;
                    }
                    let to = letters.get(end).map_or(text.len(), |(n, _)| *n);
                    let part = text.get(*from..to).unwrap_or_default();
                    let sort = self.given.get_mut(*n);
                    let laid = sort
                        .map(|s| s.lay(part, way(*from) % 2 == 1))
                        .unwrap_or_default();
                    line.put(&laid, part, *with, way(*from));
                    at = end;
                    continue;
                }
                With::Nothing => None,
            };
            let mut code = simple.and_then(|f| f.get(*first));
            if *with == With::Nothing {
                let known = self.lost.iter().position(|c| c == first);
                let at = known.unwrap_or_else(|| {
                    self.lost.push(*first);
                    self.lost.len() - 1
                });
                code = u16::try_from(at)
                    .ok()
                    .map(|code| Code { code, width: LOST });
            }
            let (code, width) = code.map_or((0, LOST), |c| (c.code, c.width));
            if !is_silent(*first) {
                let glyph = Glyph {
                    code,
                    width,
                    advance: width,
                    x: 0.0,
                    y: 0.0,
                };
                line.glyphs.push(glyph);
                line.pieces.push(Piece {
                    letter: *first,
                    with: *with,
                    way: way(*from),
                    glyphs: line.glyphs.len() - 1..line.glyphs.len(),
                    width,
                });
            }
            at += 1;
        }
        line
    }
}

/// How wide a letter is that none has.
pub(crate) const LOST: f64 = 600.0;

/// Puts letters together that are written as two, a `u` and the dots over it: most typefaces have only the whole. Letters that are one stay what they are, those of Japanese names above all, that normal forms take others for.
pub(crate) fn composed(text: &str) -> Cow<'_, str> {
    let joins = |c: char| {
        canonical_combining_class(c) != 0 || is_nfc_quick(std::iter::once(c)) == IsNormalized::Maybe
    };
    if text.is_ascii() || !text.contains(joins) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let after = rest.get(first.len_utf8()..).unwrap_or_default();
        let end = after.find(|c| !joins(c)).unwrap_or(after.len());
        let (own, next) = rest.split_at(first.len_utf8() + end);
        if end == 0 {
            out.push(first);
        } else {
            out.extend(own.nfc());
        }
        rest = next;
    }
    Cow::Owned(out)
}

/// Whether a line may end between two letters.
fn may_break(before: char, after: char) -> bool {
    let wide = |c: char| matches!(c, '\u{2E80}'..='\u{A4CF}' | '\u{F900}'..='\u{FAFF}' | '\u{FE30}'..='\u{FE4F}' | '\u{FF00}'..='\u{FFEF}' | '\u{20000}'..='\u{3FFFF}');
    if after.is_whitespace() {
        return false;
    }
    if before.is_whitespace() {
        return before != '\u{A0}' && before != '\u{202F}';
    }
    if "([{«‹“‘（［｛〈《「『【〔〖".contains(before) || ")]}»›”’!%,.:;?、。，．：；？！）］｝〉》」』】〕〗…‥ー々ぁぃぅぇぉっゃゅょァィゥェォッャュョ・％".contains(after) {
        return false;
    }
    matches!(before, '-' | '\u{2010}' | '\u{2013}' | '\u{2014}' | '/') && !after.is_ascii_digit()
        || wide(before)
        || wide(after)
}

impl Line {
    #[cfg(feature = "typefaces")]
    fn put(&mut self, laid: &[(usize, Glyph)], text: &str, with: With, way: u8) {
        let mut pieces: Vec<Piece> = Vec::new();
        for part in laid.chunk_by(|a, b| a.0 == b.0) {
            let from = self.glyphs.len();
            self.glyphs.extend(part.iter().map(|(_, g)| *g));
            let at = part.first().map_or(0, |(at, _)| *at);
            let letter = text.get(at..).and_then(|t| t.chars().next()).unwrap_or(' ');
            pieces.push(Piece {
                letter,
                with,
                way,
                glyphs: from..self.glyphs.len(),
                width: part.iter().map(|(_, g)| g.advance).sum(),
            });
        }
        if way % 2 == 1 {
            // They are kept as they are read, and turned round when a line is drawn.
            pieces.reverse();
        }
        self.pieces.extend(pieces);
    }

    fn wide(&self, range: std::ops::Range<usize>) -> f64 {
        self.pieces
            .get(range)
            .unwrap_or_default()
            .iter()
            .map(|p| p.width)
            .sum()
    }

    /// How far its letters go above the line they stand on and below it, for letters a point high.
    fn reach(&self, range: std::ops::Range<usize>) -> (f64, f64) {
        let pieces = self.pieces.get(range).unwrap_or_default().iter();
        let mut reach = (CAPITAL, 0.0);
        for letter in pieces.map(|p| p.letter) {
            if !letter.is_ascii() {
                reach.0 = MARKED;
            }
            if !letter.is_ascii() || "gjpqyQ,;()[]{}|/\\@$_".contains(letter) {
                reach.1 = BELOW;
            }
        }
        reach
    }

    /// How wide it is in one, for letters a point high.
    pub fn width(&self) -> f64 {
        self.wide(0..self.pieces.len()) / 1000.0
    }

    /// Breaks it into lines that are no wider than this, for letters a point high.
    fn broken(&self, most: f64) -> Vec<std::ops::Range<usize>> {
        let most = most * 1000.0 + 0.01;
        let mut out = Vec::new();
        let (mut from, mut fits, mut wide) = (0, 0, 0.0);
        let mut at = 0;
        while let Some(piece) = self.pieces.get(at) {
            let before = at
                .checked_sub(1)
                .and_then(|n| self.pieces.get(n))
                .map(|p| p.letter);
            if at > from && before.is_some_and(|b| may_break(b, piece.letter)) {
                fits = at;
            }
            if !piece.letter.is_whitespace() && wide + piece.width > most && at > from {
                let end = if fits > from { fits } else { at };
                out.push(from..end);
                (from, fits, wide, at) = (end, end, 0.0, end);
                continue;
            }
            wide += piece.width;
            at += 1;
        }
        out.push(from..self.pieces.len());
        // Spaces at the end of a line take no room.
        for range in &mut out {
            while range.end > range.start
                && self
                    .pieces
                    .get(range.end - 1)
                    .is_some_and(|p| p.letter.is_whitespace())
            {
                range.end -= 1;
            }
        }
        out
    }
}

/// How the letters of a field look.
#[derive(Clone, Debug)]
pub(crate) struct Ink<'n> {
    /// The word that sets the color.
    pub color: &'n str,
    /// What the field's own typeface is called.
    pub own: &'n str,
}

impl Ink<'_> {
    /// What a typeface is called in what is drawn.
    pub fn name(&self, with: With) -> String {
        match with {
            With::Own => self.own.to_owned(),
            #[cfg(feature = "typefaces")]
            With::Given(n) => format!("Given{n}"),
            With::Helvetica => "Every".to_owned(),
            With::Nothing => "Lost".to_owned(),
        }
    }
}

fn hex(code: u16, wide: bool, out: &mut String) {
    let text = if wide {
        format!("{code:04X}")
    } else {
        format!("{code:02X}")
    };
    out.push_str(&text);
}

/// Where a line begins, and how large its letters are.
#[derive(Clone, Copy, Debug)]
pub(crate) struct At {
    pub x: f64,
    pub y: f64,
    pub size: f64,
}

/// The outcome: what draws the text, and what it is written with.
#[derive(Clone, Debug, Default)]
pub(crate) struct Written {
    pub out: String,
    pub with: Vec<With>,
}

impl Written {
    /// Draws part of a line.
    fn draw(
        &mut self,
        line: &Line,
        range: std::ops::Range<usize>,
        at: At,
        ink: &Ink<'_>,
        wide_own: bool,
    ) {
        let pieces = line.pieces.get(range).unwrap_or_default();
        let order = order(pieces);
        let order: Vec<&Piece> = order.iter().filter_map(|n| pieces.get(*n)).collect();
        let mut x = at.x;
        for run in order.chunk_by(|a, b| a.with == b.with) {
            let Some(with) = run.first().map(|p| p.with) else {
                continue;
            };
            if with == With::Nothing {
                let size = at.size / 1000.0;
                for n in 0..run.len() {
                    let left = x + LOST * size * n as f64;
                    let own = [left + 60.0 * size, at.y, 480.0 * size, 700.0 * size];
                    self.out.push_str(&format!(
                        "{} w {} re S\n",
                        number(40.0 * size),
                        own.map(number).join(" ")
                    ));
                }
            }
            if !self.with.contains(&with) {
                self.with.push(with);
            }
            let two = match with {
                With::Own => wide_own,
                With::Helvetica => false,
                With::Nothing => true,
                #[cfg(feature = "typefaces")]
                With::Given(_) => true,
            };
            self.out.push_str(&format!(
                "BT {}{} /{} {} Tf {} {} Td [<",
                // What stands for a box is there to be read, not to be seen.
                if with == With::Nothing { "3 Tr " } else { "" },
                ink.color,
                ink.name(with),
                number(at.size),
                number(x),
                number(at.y)
            ));
            // How far what is drawn next would stand from where it should, in thousandths.
            let mut off = 0.0;
            let mut up = 0.0;
            for glyph in run
                .iter()
                .flat_map(|p| line.glyphs.get(p.glyphs.clone()).unwrap_or_default())
            {
                if (glyph.y - up).abs() > 0.5 {
                    self.out.push_str(&format!(
                        ">] TJ {} Ts [<",
                        number(glyph.y * at.size / 1000.0)
                    ));
                    up = glyph.y;
                }
                let move_by = off + glyph.x;
                if move_by.abs() > 0.5 {
                    self.out.push_str(&format!(">{}<", number(-move_by)));
                    off -= move_by;
                }
                hex(glyph.code, two, &mut self.out);
                // The program goes on by the width the typeface says.
                off += glyph.advance - glyph.width;
                x += glyph.advance * at.size / 1000.0;
            }
            self.out.push_str(">] TJ ");
            if up != 0.0 {
                self.out.push_str("0 Ts ");
            }
            self.out.push_str("ET\n");
        }
    }
}

/// The order letters are drawn in from left to right, by the ways they go.
fn order(pieces: &[Piece]) -> Vec<usize> {
    let mut all: Vec<usize> = (0..pieces.len()).collect();
    let most = pieces.iter().map(|p| p.way).max().unwrap_or(0);
    let way = |n: usize| pieces.get(n).map_or(0, |p| p.way);
    for level in (1..=most).rev() {
        let mut from = 0;
        while from < pieces.len() {
            if way(from) < level {
                from += 1;
                continue;
            }
            let len = (from..pieces.len())
                .take_while(|n| way(*n) >= level)
                .count();
            if let Some(part) = all.get_mut(from..from + len) {
                part.reverse();
            }
            from += len;
        }
    }
    all
}

/// A box text is written into, in points.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Room {
    pub left: f64,
    pub low: f64,
    pub width: f64,
    pub height: f64,
    /// 0 to the left, 1 in the middle, 2 to the right.
    pub side: i64,
    /// How large the letters are to be; nought: as large as fits.
    pub size: f64,
    /// How small they may become so that all of them fit.
    pub smallest: f64,
    /// Left, bottom, right, top of what may be drawn on, a little more than the box.
    pub clip: [f64; 4],
    /// And of what is seen of it: a page may end in the middle of a field.
    pub view: [f64; 4],
}

/// How far lines are from each other, how far letters go below the line, and how high capitals are: for letters a point high.
pub(crate) const LEADING: f64 = 1.156;
const BELOW: f64 = 0.212;
const CAPITAL: f64 = 0.718;
/// How high letters are that have something above them, and those of Chinese.
const MARKED: f64 = 0.9;
/// How much of the height of a field letters take that are to be as large as fits: they do not touch its frame.
const FILLS: f64 = 0.92;
/// How large letters are at most where it is left to us and there may be several lines.
const USUAL: f64 = 12.0;

impl Room {
    fn from(&self, wide: f64) -> f64 {
        let free = self.width - wide;
        let from = self.left
            + match self.side {
                1 => free / 2.0,
                2 => free,
                _ => 0.0,
            };
        let [left, _, right, _] = self.clip;
        if free >= 0.0 {
            from
        } else if wide <= right - left {
            // It takes some of the space beside it, so that all of it is seen.
            from.min(right - wide).max(left)
        } else {
            // A text that is too long is seen from its beginning.
            self.left
        }
    }

    /// The line letters stand on for them to be in the middle, if they go so far above it.
    fn middle(&self, size: f64, above: f64) -> f64 {
        let y = (self.height - CAPITAL * size) / 2.0;
        // Nothing is cut off below as long as there is room above.
        self.low + y.max(BELOW * size).min(self.height - above * size)
    }

    /// The size of letters that stand in one line, so wide for letters a point high.
    fn size(&self, wide: f64, above: f64) -> f64 {
        let asked = if self.size > 0.0 {
            self.size
        } else {
            self.height * FILLS / LEADING
        };
        let fits = if wide > 0.0 {
            self.width / wide
        } else {
            f64::MAX
        };
        asked
            .min(fits)
            .min(self.height / (above + BELOW))
            .max(self.smallest.min(asked))
            .min(1000.0)
    }

    /// Whether letters are seen whole that take so much of a line.
    fn shows(&self, at: At, wide: f64, (above, below): (f64, f64)) -> bool {
        let [left, low, right, top] = self.view;
        let near = 0.01;
        wide <= 0.0
            || at.x >= left - near
                && at.x + wide <= right + near
                && at.y - below * at.size >= low - near
                && at.y + above * at.size <= top + near
    }

    /// Writes one line. False if not all of it is seen.
    pub fn one(&self, line: &Line, ink: &Ink<'_>, wide_own: bool, out: &mut Written) -> bool {
        let all = 0..line.pieces.len();
        let reach = line.reach(all.clone());
        let size = self.size(line.width(), reach.0);
        let wide = line.width() * size;
        let at = At {
            x: self.from(wide),
            y: self.middle(size, reach.0),
            size,
        };
        out.draw(line, all, at, ink, wide_own);
        self.shows(at, wide, reach)
    }

    /// Writes several lines, broken where they have to be. False if not all of them are seen.
    pub fn many(&self, lines: &[Line], ink: &Ink<'_>, wide_own: bool, out: &mut Written) -> bool {
        let broken = |size: f64| -> Vec<Vec<std::ops::Range<usize>>> {
            lines.iter().map(|l| l.broken(self.width / size)).collect()
        };
        let fits = |size: f64| {
            let count: usize = broken(size).iter().map(Vec::len).sum();
            // The last line needs no room for what is between lines.
            (count as f64 - 1.0) * LEADING * size + (CAPITAL + 2.0 * BELOW) * size
                <= self.height + 0.01
        };
        let asked = if self.size > 0.0 { self.size } else { USUAL }.min(1000.0);
        let smallest = self.smallest.min(asked);
        let mut size = asked;
        if !fits(asked) {
            // The largest that fits, to an eighth of a point.
            let (mut low, mut high) = (0, ((asked - smallest) * 8.0).ceil() as u32);
            while low < high {
                let mid = (low + high).div_ceil(2);
                if fits(smallest + f64::from(mid) / 8.0) {
                    low = mid;
                } else {
                    high = mid - 1;
                }
            }
            size = (smallest + f64::from(low) / 8.0).min(asked);
        }
        let mut seen = true;
        let mut y = self.low + self.height - (CAPITAL + BELOW) * size;
        for (line, parts) in lines.iter().zip(broken(size)) {
            for part in parts {
                let wide = line.wide(part.clone()) * size / 1000.0;
                let at = At {
                    x: self.from(wide),
                    y,
                    size,
                };
                seen &= self.shows(at, wide, line.reach(part.clone()));
                if y + size < self.low {
                    if !seen {
                        return false;
                    }
                } else {
                    out.draw(line, part, at, ink, wide_own);
                }
                y -= LEADING * size;
            }
        }
        seen
    }

    /// Writes each letter into a box of its own, of so many. False if not all of them are seen.
    pub fn boxes(
        &self,
        line: &Line,
        count: usize,
        ink: &Ink<'_>,
        wide_own: bool,
        out: &mut Written,
    ) -> bool {
        let wide = self.width / count.max(1) as f64;
        let empty = count.saturating_sub(line.pieces.len());
        let first = match self.side {
            1 => empty / 2,
            2 => empty,
            _ => 0,
        };
        let widest = line.pieces.iter().map(|p| p.width).fold(0.0, f64::max) / 1000.0;
        let above = line.reach(0..line.pieces.len()).0;
        let one = Self {
            width: wide,
            ..*self
        };
        let size = one.size(widest, above);
        let mut seen = true;
        for (n, piece) in line.pieces.iter().enumerate() {
            let own = piece.width * size / 1000.0;
            let at = At {
                x: self.left + (first + n) as f64 * wide + (wide - own) / 2.0,
                y: self.middle(size, above),
                size,
            };
            seen &= self.shows(at, own, line.reach(n..n + 1));
            out.draw(line, n..n + 1, at, ink, wide_own);
        }
        seen
    }
}

#[cfg(test)]
mod tests {
    use super::composed;

    #[test]
    fn letters_written_as_two_become_one() {
        for (text, is) in [
            ("u\u{308}ber", "über"),
            // Marks in another order, and one that is there already.
            ("e\u{302}\u{323}", "ệ"),
            ("ê\u{323}x", "ệx"),
            ("\u{1112}\u{1161}\u{11AB}", "한"),
            ("か\u{3099}", "が"),
            // Nothing is made of these, and nothing is made of them.
            ("x\u{302}", "x\u{302}"),
            ("\u{FA10}\u{2126}", "\u{FA10}\u{2126}"),
            ("\u{FA10}u\u{308}", "\u{FA10}ü"),
            ("\u{308}", "\u{308}"),
        ] {
            assert_eq!(composed(text), is);
        }
    }
}
