//! Puts words over the picture of a scanned page that nobody sees, and that are found and copied.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::build::Builder;
use crate::error::Error;
use crate::fill::{composite, told};
use crate::glyphs::width;
use crate::object::{Dict, Object};
use crate::page::{Area, MM, Matrix, Shape, number, rect};

/// A word somebody recognised on the picture of a page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScannedWord {
    /// Its letters, in the order they are read in, whichever way they go.
    pub text: String,
    /// The box around it on the page.
    pub area: Area,
    /// Degrees it is turned to the left: 0 for a word that stands upright, 90 for one that runs upwards.
    pub turn: f64,
}

impl Builder<'_> {
    /// Puts words on pages that nobody sees: what was recognised on a scan, so that programs find it, copy it and read it aloud. They are in the file in the order they are given in; one after the other they should be as people read them.
    pub fn scanned(&mut self, words: Vec<ScannedWord>) -> Result<&mut Self, Error> {
        for word in &words {
            let area = &word.area;
            self.page(area.page)?;
            let all = [area.left, area.top, area.width, area.height, word.turn];
            if !all.iter().all(|n| n.is_finite() && n.abs() < 1e5) || own_size(word).is_none() {
                return Err(Error::BadSize);
            }
        }
        for word in words {
            self.page(word.area.page)?.words.push(word);
        }
        Ok(self)
    }
}

/// How long and high a word is, in millimetres, by the box around it as it is turned. None if it has no size, or if the box does not tell: that around something turned by 45 degrees may be around many.
fn own_size(word: &ScannedWord) -> Option<(f64, f64)> {
    let (sin, cos) = word.turn.to_radians().sin_cos();
    let (sin, cos) = (sin.abs(), cos.abs());
    let (width, height) = (word.area.width, word.area.height);
    let by = cos * cos - sin * sin;
    let long = (width * cos - height * sin) / by;
    let high = (height * cos - width * sin) / by;
    (by.abs() > 0.1 && long > 0.0 && high > 0.0).then_some((long, high))
}

/// Whether a letter belongs to a writing that goes to the left.
fn goes_left(c: char) -> bool {
    matches!(c, '\u{590}'..='\u{8FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFC}' | '\u{10800}'..='\u{10FFF}' | '\u{1E800}'..='\u{1EFFF}')
}

/// The letters of a word from left to right, as files have them and programs expect them.
fn from_left(word: &str) -> String {
    let word: String = word
        .nfc()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if !word.contains(goes_left) {
        return word;
    }
    // Marks stay with their letters, and numbers and foreign words as they are.
    let mut parts: Vec<(bool, String)> = Vec::new();
    for c in word.chars() {
        let left = goes_left(c);
        match parts.last_mut() {
            Some((_, part)) if is_combining_mark(c) => part.push(c),
            Some((false, part)) if !left && c.is_alphanumeric() => part.push(c),
            // A point or a comma within a number; if none comes after it, it stands alone below.
            Some((false, part)) if matches!(c, '.' | ',' | ':' | '/' | '-') => part.push(c),
            _ => parts.push((left || !c.is_alphanumeric(), String::from(c))),
        }
    }
    let mut out = String::new();
    for (_, part) in parts.into_iter().rev() {
        let within = part.trim_end_matches(['.', ',', ':', '/', '-']);
        let (within, after) = if within.is_empty() {
            (&*part, "")
        } else {
            part.split_at(within.len())
        };
        out.extend(after.chars().rev());
        out.push_str(within);
    }
    out
}

/// How wide a letter is likely to be, in thousandths of its height: so that a part of a word that is found is marked about where it is.
fn wide(c: char) -> f64 {
    if is_combining_mark(c) {
        return 0.0;
    }
    let is_square = matches!(c, '\u{1100}'..='\u{115F}' | '\u{2E80}'..='\u{D7FF}' | '\u{F900}'..='\u{FAFF}' | '\u{FE30}'..='\u{FE6F}' | '\u{FF00}'..='\u{FF60}' | '\u{20000}'..='\u{3FFFF}');
    if is_square {
        1000.0
    } else {
        width(Some(0), c).unwrap_or(500.0)
    }
}

/// The typeface of what is not seen: a code for each letter there is in the file.
#[derive(Debug, Default)]
pub(crate) struct Unseen {
    codes: HashMap<char, u16>,
}

impl Unseen {
    /// For all words of a file.
    pub fn new<'w>(words: impl Iterator<Item = &'w ScannedWord>) -> Result<Self, Error> {
        let mut all: BTreeSet<char> = words
            .flat_map(|w| from_left(&w.text).chars().collect::<Vec<_>>())
            .collect();
        all.insert(' ');
        let codes = all.into_iter().enumerate().map(|(n, c)| {
            let code = u16::try_from(n + 1);
            code.map(|code| (c, code))
                .map_err(|_| Error::TooLarge(crate::error::Limit::Letters))
        });
        Ok(Self {
            codes: codes.collect::<Result<_, _>>()?,
        })
    }

    /// Writes it with what adds an object to the file.
    pub fn write<'a>(&self, mut add: impl FnMut(Object<'a>) -> Object<'a>) -> Object<'a> {
        let mut all: Vec<(u16, char)> = self.codes.iter().map(|(c, n)| (*n, *c)).collect();
        all.sort_unstable();
        let texts: Vec<String> = [String::new()]
            .into_iter()
            .chain(all.iter().map(|(_, c)| c.to_string()))
            .collect();
        let widths = all.iter().map(|(_, c)| Object::Num(wide(*c))).collect();
        let nothing = nothing();
        let long = Object::Int(nothing.len() as i64);
        let file = add(Object::Stream(
            Dict::default().with("Length1", long),
            Cow::Owned(nothing),
        ));
        let zero = Object::Int(0);
        let described = Dict::default()
            .with("Type", Object::name("FontDescriptor"))
            .with("FontName", Object::name("Unseen"))
            .with("Flags", Object::Int(4))
            .with("FontBBox", rect([0.0, -200.0, 1000.0, 800.0]))
            .with("ItalicAngle", zero)
            .with("Ascent", Object::Int(800))
            .with("Descent", Object::Int(-200))
            .with("CapHeight", Object::Int(800))
            .with("StemV", Object::Int(80))
            .with("FontFile2", file);
        let described = add(Object::Dict(described));
        // Each letter is drawn as the only thing there is: nothing.
        let same = add(Object::Stream(
            Dict::default(),
            Cow::Owned(vec![0; 2 * texts.len()]),
        ));
        let letters = Dict::default()
            .with("Subtype", Object::name("CIDFontType2"))
            .with("FontDescriptor", described)
            .with("CIDToGIDMap", same)
            .with(
                "W",
                Object::List(vec![Object::Int(1), Object::List(widths)]),
            );
        let map = Object::Stream(Dict::default(), Cow::Owned(told(&texts)));
        composite(Object::name("Unseen"), letters, map, add)
    }

    /// Words of a page as a drawing, for people who see nothing.
    pub fn draw(&self, words: &[ScannedWord], shape: &Shape) -> Vec<u8> {
        let (_, high) = shape.size();
        let mut out = String::from("BT 3 Tr /Unseen 1 Tf\n");
        for word in words {
            let text = from_left(&word.text);
            let wide: f64 = text.chars().map(wide).sum::<f64>() / 1000.0;
            let Some((long, tall)) = own_size(word).filter(|_| wide > 0.0) else {
                continue;
            };
            let (long, tall) = (long * MM, tall * MM);
            let (x, y) = (
                (word.area.left + word.area.width / 2.0) * MM,
                high - (word.area.top + word.area.height / 2.0) * MM,
            );
            let (sin, cos) = word.turn.to_radians().sin_cos();
            // A fifth of a letter is below its line.
            let place = Matrix::stretched(long / wide, tall)
                .then(Matrix::moved(-long / 2.0, -0.3 * tall))
                .then(Matrix([cos, sin, -sin, cos, x, y]))
                .then(shape.inwards());
            for n in place.0 {
                out.push_str(&number(n));
                out.push(' ');
            }
            out.push_str("Tm <");
            for c in text.chars().chain([' ']) {
                let code = self.codes.get(&c).copied().unwrap_or(0);
                out.push_str(&format!("{code:04X}"));
            }
            out.push_str("> Tj\n");
        }
        out.push_str("ET");
        out.into_bytes()
    }
}

/// A TrueType file with one letter: a line there and back again, of which nothing is seen. Without any, PDFium leaves words out that run upwards.
fn nothing() -> Vec<u8> {
    let words = |all: &[u16]| {
        all.iter()
            .flat_map(|n| n.to_be_bytes())
            .collect::<Vec<u8>>()
    };
    // Version 1.0, magic number, flags, a thousand units, no dates, a box, the rest; long places.
    let head = words(&[
        1, 0, 1, 0, 0, 0, 0x5F0F, 0x3CF5, 3, 1000, 0, 0, 0, 0, 0, 0, 0, 0, 0, 65336, 1000, 800, 0,
        8, 2, 1, 0,
    ]);
    let hhea = words(&[
        1, 0, 800, 65336, 0, 1000, 0, 0, 1000, 1, 0, 0, 0, 0, 0, 0, 0, 1,
    ]);
    let maxp = words(&[1, 0, 1, 3, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]);
    let hmtx = words(&[1000, 0]);
    // One line, its box; the last point, no program, points that are on the line, and how far each is from the one before.
    let mut letter = words(&[1, 0, 65336, 1000, 800, 2, 0]);
    letter.extend([1, 1, 1]);
    letter.extend(words(&[0, 1000, 64536, 65336, 1000, 64536]));
    letter.resize(32, 0);
    let tables: [(&[u8; 4], Vec<u8>); 6] = [
        (b"glyf", letter),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", hmtx),
        (b"loca", words(&[0, 0, 0, 32])),
        (b"maxp", maxp),
    ];
    let sum = |bytes: &[u8]| {
        let all = bytes.chunks(4).map(|c| {
            let byte = |n: usize| u32::from(c.get(n).copied().unwrap_or(0));
            byte(0) << 24 | byte(1) << 16 | byte(2) << 8 | byte(3)
        });
        all.fold(0_u32, u32::wrapping_add)
    };
    let mut out = [&[0, 1, 0, 0][..], &words(&[6, 64, 2, 32])].concat();
    let mut body: Vec<u8> = Vec::new();
    for (name, table) in &tables {
        out.extend_from_slice(*name);
        for n in [
            sum(table),
            (12 + 16 * tables.len() + body.len()) as u32,
            table.len() as u32,
        ] {
            out.extend(n.to_be_bytes());
        }
        body.extend_from_slice(table);
        body.resize(body.len().next_multiple_of(4), 0);
    }
    out.extend(body);
    // The sum of all is made to be this one.
    let rest = 0xB1B0_AFBA_u32.wrapping_sub(sum(&out)).to_be_bytes();
    let at = memchr::memmem::rfind(&out, &[0x5F, 0x0F, 0x3C, 0xF5]).unwrap_or(4) - 4;
    if let Some(place) = out.get_mut(at..at + 4) {
        place.copy_from_slice(&rest);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_stand_from_left_to_right() {
        for (word, own) in [
            ("abc", "abc"),
            ("e\u{301}", "é"),
            ("שלום", "םולש"),
            ("בְּא", "אבְּ"),
            ("ב12.5", "12.5ב"),
            ("(אב),", ",)בא("),
            ("א-abc.", ".abc-א"),
        ] {
            assert_eq!(from_left(word), own.nfc().collect::<String>(), "{word}");
        }
    }
}
