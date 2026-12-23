//! The typefaces a form has itself: which letters they have, and how wide those are.

use std::collections::HashMap;

use crate::error::Error;
use crate::file::File;
use crate::filter::{Budget, unpack};
use crate::glyphs::{encoding, named, standard, width};
use crate::object::{Dict, Lexer, Object};
use crate::page::numbers;
use crate::pdf::dict_of;

/// How a letter is written in a typeface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Code {
    pub code: u16,
    /// Its width, in thousandths of the height of a letter.
    pub width: f64,
}

/// A typeface that is there already.
#[derive(Debug, Default)]
pub(crate) struct Font {
    codes: HashMap<char, Code>,
    /// The letters its codes stand for, as far as the file tells: to read what is there.
    reads: HashMap<u16, String>,
    /// Its codes are the letters themselves, in UTF-16.
    plain: bool,
    /// Whether a letter takes two bytes.
    pub wide: bool,
}

/// Letters that change with those beside them, or run from right to left: only one of the caller's typefaces, laid out by its own rules, draws them right.
pub(crate) fn is_joined(letter: char) -> bool {
    matches!(letter,
        '\u{0590}'..='\u{0DFF}' | '\u{0F00}'..='\u{109F}' | '\u{1700}'..='\u{18AF}' | '\u{1900}'..='\u{1CFF}'
        | '\u{A800}'..='\u{ABFF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFC}' | '\u{10800}'..='\u{11FFF}' | '\u{1E800}'..='\u{1EFFF}')
}

impl Font {
    /// The one every program has: it is only named.
    pub fn helvetica() -> Self {
        let mut font = Self::default();
        font.simple(&encoding(Some(b"WinAnsiEncoding")), |_, c| {
            width(Some(0), c)
        });
        font
    }

    pub fn helvetica_dict() -> Dict<'static> {
        Dict::default()
            .with("Type", Object::name("Font"))
            .with("Subtype", Object::name("Type1"))
            .with("BaseFont", Object::name("Helvetica"))
            .with("Encoding", Object::name("WinAnsiEncoding"))
    }

    pub fn get(&self, letter: char) -> Option<Code> {
        let found = self.codes.get(&letter).copied();
        // Any space is a space.
        found.or_else(|| {
            self.codes
                .get(&' ')
                .copied()
                .filter(|_| letter.is_whitespace())
        })
    }

    /// What a text that is drawn with it says; none if the file does not tell.
    pub fn read_text(&self, text: &[u8]) -> Option<String> {
        if self.plain {
            let units = text.as_chunks::<2>().0.iter();
            return String::from_utf16(&units.map(|c| u16::from_be_bytes(*c)).collect::<Vec<_>>())
                .ok();
        }
        let read = |code: u16| self.reads.get(&code).map(String::as_str);
        if self.wide {
            let codes = text.as_chunks::<2>().0.iter();
            return codes.map(|c| read(u16::from_be_bytes(*c))).collect();
        }
        // A space is a space, whatever else is not known.
        let one = |b: &u8| read(u16::from(*b)).or((*b == b' ').then_some(" "));
        text.iter().map(one).collect()
    }

    fn simple(&mut self, letters: &[Option<char>; 256], wide: impl Fn(u16, char) -> Option<f64>) {
        for (code, letter) in (0_u16..).zip(letters) {
            if let Some(letter) = letter {
                self.reads.insert(code, letter.to_string());
            }
            if let Some(letter) = letter.filter(|c| !is_joined(*c))
                && let Some(width) = wide(code, letter)
            {
                self.codes.entry(letter).or_insert(Code { code, width });
            }
        }
    }

    /// Reads one. A letter is in it only if every program will draw it: not if a part of the typeface is held that may lack it,
    /// nor if it is one of Chinese, Japanese or Korean that is only named.
    pub fn read(file: &File, font: &Dict<'_>, budget: &Budget) -> Result<Self, Error> {
        let mut own = Self::default();
        let name = |dict: &Dict<'_>, name: &str| match file.find(dict, name) {
            Object::Name(n) => String::from_utf8_lossy(&n).into_owned(),
            _ => String::new(),
        };
        let base = name(font, "BaseFont");
        let part = base.as_bytes().get(6) == Some(&b'+');
        let base = base.get(7..).filter(|_| part).unwrap_or(&base);
        let sort = name(font, "Subtype");
        let below = file.find(font, "DescendantFonts");
        let below = below.list().and_then(<[_]>::first);
        let below = below.map(|o| dict_of(file.follow(o))).unwrap_or_default();
        let holder = if sort == "Type0" { &below } else { font };
        let described = dict_of(file.find(holder, "FontDescriptor"));
        let held = ["FontFile", "FontFile2", "FontFile3"]
            .iter()
            .any(|n| described.get(n).is_some());
        let tells = match file.find(font, "ToUnicode") {
            Object::Stream(dict, data) if held => unpack(&dict, &data, budget)?.map(|t| told(&t)),
            _ => None,
        };
        if sort == "Type0" {
            own.wide = true;
            let encoding = name(font, "Encoding");
            own.plain = encoding.contains("-UCS2-") || encoding.contains("-UTF16-");
            if let Some(tells) = tells.filter(|_| file.find(font, "Encoding").is_name("Identity-H"))
            {
                let widths = widths(file, &below);
                let usual = file.find(&below, "DW").number().unwrap_or(1000.0);
                for (code, letter) in tells {
                    let width = widths.get(&code).copied().unwrap_or(usual);
                    if let Some(letter) = only(&letter).filter(|c| !is_joined(*c)) {
                        own.codes.entry(letter).or_insert(Code { code, width });
                    }
                    own.reads.insert(code, letter);
                }
            }
            return Ok(own);
        }
        if matches!(base, "ZapfDingbats" | "Symbol") || sort == "Type3" {
            return Ok(own);
        }
        let said = file.find(font, "Encoding");
        let mut letters = match &said {
            Object::Name(name) => encoding(Some(name)),
            Object::Dict(dict) => {
                let base = file.find(dict, "BaseEncoding");
                let base = if let Object::Name(n) = &base {
                    Some(&**n)
                } else {
                    None
                };
                let mut letters = encoding(base);
                let mut code = 0;
                for item in file.find(dict, "Differences").list().unwrap_or_default() {
                    match item {
                        Object::Int(n) => code = usize::try_from(*n).unwrap_or(256),
                        Object::Name(name) => {
                            let Some(to) = letters.get_mut(code) else {
                                continue;
                            };
                            *to = named(name);
                            code += 1;
                        }
                        _ => {}
                    }
                }
                letters
            }
            _ if tells.is_some() => [None; 256],
            _ => encoding(None),
        };
        let shapes = file.find(&described, "CharSet");
        if let Some(tells) = tells {
            if part {
                letters = [None; 256];
            }
            for (code, letter) in tells {
                if let Some(to) = letters.get_mut(usize::from(code)) {
                    *to = only(&letter);
                }
                own.reads.insert(code, letter);
            }
        } else if held && part {
            // Without a list of what is held nobody knows.
            let Some(list) = shapes.text() else {
                return Ok(own);
            };
            let there: Vec<char> = list.split(|b| *b == b'/').filter_map(named).collect();
            letters
                .iter_mut()
                .for_each(|to| *to = to.filter(|c| there.contains(c)));
        }
        let list = numbers(file, font, "Widths");
        let first = file.find(font, "FirstChar").number().unwrap_or(0.0) as usize;
        let (face, _) = standard(base);
        own.simple(&letters, |code, letter| match &list {
            Some(list) => {
                let at = usize::from(code).checked_sub(first);
                let width = at.and_then(|n| list.get(n)).copied();
                width.filter(|w| *w > 0.0 && *w < 1e4)
            }
            None => width(face, letter),
        });
        Ok(own)
    }
}

/// Widths of letters by their codes, as a typeface of many letters lists them: `1 [500 600] 7 9 1000`.
fn widths(file: &File, font: &Dict<'_>) -> HashMap<u16, f64> {
    let mut all = HashMap::new();
    let list = file.find(font, "W");
    let mut rest = list.list().unwrap_or_default();
    let mut left = 1_000_000_usize;
    while let [first, second, more @ ..] = rest {
        let Some(first) = file.follow(first).int().and_then(|n| u16::try_from(n).ok()) else {
            break;
        };
        rest = more;
        match (file.follow(second), more) {
            (Object::List(each), _) => {
                left = left.saturating_sub(each.len());
                let each = each.iter().map(|o| file.follow(o).number().unwrap_or(0.0));
                all.extend((first..=u16::MAX).zip(each));
            }
            (last, [width, more @ ..]) => {
                rest = more;
                let last = last.int().unwrap_or(0).clamp(0, 0xFFFF) as u16;
                left = left.saturating_sub(usize::from(last.saturating_sub(first)));
                let width = file.follow(width).number().unwrap_or(0.0);
                all.extend((first..=last).map(|n| (n, width)));
            }
            _ => break,
        }
        if left == 0 {
            break;
        }
    }
    all
}

/// The letter of a text of one.
fn only(text: &str) -> Option<char> {
    let mut letters = text.chars();
    letters.next().filter(|_| letters.next().is_none())
}

/// The letters codes stand for, as a file tells them for those who copy text out of it.
fn told(map: &[u8]) -> Vec<(u16, String)> {
    let mut all = Vec::new();
    let mut lexer = Lexer::new(map, 0);
    let mut waiting: Vec<Object<'_>> = Vec::new();
    let code = |o: &Object<'_>| match o.text() {
        Some([a]) => Some(u16::from(*a)),
        Some([a, b]) => Some(u16::from_be_bytes([*a, *b])),
        _ => None,
    };
    let letter = |o: &Object<'_>| {
        let units = o
            .text()?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes(*c));
        let letters: Result<String, _> = char::decode_utf16(units.take(64)).collect();
        letters
            .ok()
            .filter(|t| !t.is_empty() && !t.contains(char::is_control))
    };
    while all.len() < 0x2_0000 {
        if let Some(word) = lexer.verb() {
            match word {
                b"endbfchar" => {
                    let pairs = waiting.as_chunks::<2>().0.iter();
                    all.extend(pairs.filter_map(|[a, b]| Some((code(a)?, letter(b)?))));
                }
                b"endbfrange" => {
                    for [from, to, first] in waiting.as_chunks::<3>().0 {
                        let (Some(from), Some(to)) = (code(from), code(to)) else {
                            continue;
                        };
                        if let Object::List(each) = first {
                            all.extend(
                                (from..=to)
                                    .zip(each)
                                    .filter_map(|(n, o)| Some((n, letter(o)?))),
                            );
                        } else if let Some(first) = letter(first).as_deref().and_then(only) {
                            let letters = (0..).map_while(|n| {
                                char::from_u32(u32::from(first) + n).map(String::from)
                            });
                            all.extend((from..=to).zip(letters));
                        }
                    }
                }
                _ => {}
            }
            waiting.clear();
        } else if let Some(object) = lexer.object() {
            // How many there are stands before the word that begins a list.
            waiting.push(object);
        } else {
            break;
        }
    }
    all
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;

    #[test]
    fn what_a_file_tells_of_its_letters_is_read() {
        let map = b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /X def\n\
            1 begincodespacerange <0000> <FFFF> endcodespacerange\n\
            2 beginbfchar <0003> <0020> <0004> <00660066> endbfchar\n\
            2 beginbfrange <0010> <0012> <4E00> <0020> <0021> [<0041> <D83DDE00>] endbfrange endcmap";
        let is = [
            (3, " "),
            (4, "ff"),
            (0x10, "一"),
            (0x11, "丁"),
            (0x12, "丂"),
            (0x20, "A"),
            (0x21, "😀"),
        ];
        assert_eq!(told(map), is.map(|(n, t)| (n, t.to_owned())));
    }
}
