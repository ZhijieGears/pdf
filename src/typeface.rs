//! Typefaces the caller gives, for letters a form has none for. Only the letters used go into the file.

use std::sync::Arc;

use rustybuzz::ttf_parser::{GlyphId, Tag, name_id};
use rustybuzz::{Direction, Face, UnicodeBuffer, Variation};
use subsetter::{GlyphRemapper, subset_with_variations};
use unicode_bidi::BidiInfo;
use unicode_script::{Script, UnicodeScript};

use crate::error::Error;
use crate::pen::Glyph;

/// One face of a file: a file may hold many.
#[derive(Clone)]
struct Typeface {
    bytes: Arc<Vec<u8>>,
    nth: u32,
    family: String,
}

/// Typefaces for letters that a form has none for: Chinese in most. Keep it: it holds the files, and a clone of it holds the same.
#[derive(Clone)]
pub struct Typefaces(Arc<Vec<Typeface>>);

impl std::fmt::Debug for Typefaces {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.families()).finish()
    }
}

/// The weight of a face that can take any: that of plain text.
const PLAIN: (Tag, f32) = (Tag::from_bytes(b"wght"), 400.0);

fn open(bytes: &[u8], nth: u32) -> Option<Face<'_>> {
    let mut face = Face::from_slice(bytes, nth)?;
    let tables = face.tables();
    let drawn = tables.glyf.is_some() || tables.cff.is_some() || tables.cff2.is_some();
    if !drawn || face.units_per_em() <= 0 {
        return None;
    }
    if face.variation_axes().into_iter().any(|a| a.tag == PLAIN.0) {
        let (tag, value) = PLAIN;
        face.set_variations(&[Variation { tag, value }]);
    }
    Some(face)
}

impl Typefaces {
    /// Takes files of TTF, OTF, TTC or OTC.
    pub fn new(files: impl IntoIterator<Item = Vec<u8>>) -> Result<Self, Error> {
        let mut all = Vec::new();
        for (n, bytes) in files.into_iter().enumerate() {
            let bytes = Arc::new(bytes);
            let before = all.len();
            let count = rustybuzz::ttf_parser::fonts_in_collection(&bytes).unwrap_or(1);
            for nth in 0..count.min(1000) {
                let Some(face) = open(&bytes, nth) else {
                    continue;
                };
                let name = |id: u16| {
                    let mut names = face.names().into_iter().filter(|n| n.name_id == id);
                    names.find_map(|n| n.to_string())
                };
                let family = name(name_id::TYPOGRAPHIC_FAMILY).or_else(|| name(name_id::FAMILY));
                all.push(Typeface {
                    bytes: bytes.clone(),
                    nth,
                    family: family.unwrap_or_default(),
                });
            }
            if all.len() == before {
                return Err(Error::BadFont(n));
            }
        }
        Ok(Self(Arc::new(all)))
    }

    /// The families there are, in the order they are asked for a letter.
    pub fn families(&self) -> Vec<String> {
        let mut all: Vec<String> = Vec::new();
        for face in self.0.iter() {
            if !all.contains(&face.family) {
                all.push(face.family.clone());
            }
        }
        all
    }

    /// All of them ready to be written with, those of these families first.
    pub(crate) fn sorts(&self, families: &[String]) -> Result<Vec<Sort<'_>>, Error> {
        let mut order: Vec<&Typeface> = Vec::new();
        for (n, family) in families.iter().enumerate() {
            let before = order.len();
            order.extend(self.0.iter().filter(|f| f.family == *family));
            if order.len() == before {
                return Err(Error::BadFont(n));
            }
        }
        order.extend(self.0.iter().filter(|f| !families.contains(&f.family)));
        Ok(order.into_iter().map(Sort::new).collect())
    }
}

/// A typeface while it is written with: remembers which letters were used.
pub(crate) struct Sort<'t> {
    source: &'t Typeface,
    /// Read when the first letter is looked for: most files are written with the first.
    face: std::cell::OnceCell<Option<Face<'t>>>,
    used: GlyphRemapper,
    /// By their new numbers: how wide they are, and which letters they stand for.
    widths: Vec<f64>,
    texts: Vec<String>,
}

/// What of a typeface goes into a file.
#[derive(Clone, Debug)]
pub(crate) struct Embedded {
    pub name: String,
    /// The outlines are of the kind PostScript has.
    pub cff: bool,
    pub data: Vec<u8>,
    pub widths: Vec<f64>,
    pub texts: Vec<String>,
    /// Left, bottom, right, top of the largest letter; how far letters go up and down.
    pub shape: [f64; 4],
    pub rise: (f64, f64),
}

impl<'t> Sort<'t> {
    fn new(source: &'t Typeface) -> Self {
        Self {
            source,
            face: std::cell::OnceCell::new(),
            used: GlyphRemapper::new(),
            widths: vec![0.0],
            texts: vec![String::new()],
        }
    }

    fn face(&self) -> Option<&Face<'t>> {
        let source = self.source;
        self.face
            .get_or_init(|| open(&source.bytes, source.nth))
            .as_ref()
    }

    pub fn has(&self, letter: char) -> bool {
        self.face().is_some_and(|f| f.glyph_index(letter).is_some())
    }

    /// Lays out letters of one script that go one way. Each is told with where in the text it begins, in the order they are drawn.
    pub fn lay(&mut self, text: &str, leftwards: bool) -> Vec<(usize, Glyph)> {
        let Some(face) = self.face() else {
            return Vec::new();
        };
        let mut buffer = UnicodeBuffer::new();
        buffer.push_str(text);
        buffer.guess_segment_properties();
        buffer.set_direction(if leftwards {
            Direction::RightToLeft
        } else {
            Direction::LeftToRight
        });
        let unit = 1000.0 / f64::from(face.units_per_em());
        let laid = rustybuzz::shape(face, &[], buffer);
        let own = |id: u32| {
            let id = GlyphId(id as u16);
            f64::from(face.glyph_hor_advance(id).unwrap_or(0)) * unit
        };
        let all: Vec<(usize, u16, f64, [f64; 3])> = laid
            .glyph_infos()
            .iter()
            .zip(laid.glyph_positions())
            .map(|(info, at)| {
                let moved = [at.x_advance, at.x_offset, at.y_offset].map(|n| f64::from(n) * unit);
                (
                    info.cluster as usize,
                    info.glyph_id as u16,
                    own(info.glyph_id),
                    moved,
                )
            })
            .collect();
        let mut begins: Vec<usize> = all.iter().map(|(at, ..)| *at).collect();
        begins.sort_unstable();
        begins.dedup();
        let mut out = Vec::with_capacity(all.len());
        for part in all.chunk_by(|a, b| a.0 == b.0) {
            let Some((from, ..)) = part.first() else {
                continue;
            };
            let next = begins.partition_point(|n| n <= from);
            let to = begins.get(next).copied().unwrap_or(text.len());
            let letters = text.get(*from..to).unwrap_or_default();
            let each = letters.chars().count() == part.len();
            for (n, (at, id, width, [advance, x, y])) in part.iter().enumerate() {
                let code = self.used.remap(*id);
                if usize::from(code) >= self.widths.len() {
                    self.widths.push(*width);
                    let nth = if leftwards { part.len() - 1 - n } else { n };
                    self.texts.push(match (each, n) {
                        (true, _) => letters
                            .chars()
                            .nth(nth)
                            .map(String::from)
                            .unwrap_or_default(),
                        (false, 0) => letters.to_owned(),
                        (false, _) => String::new(),
                    });
                }
                let glyph = Glyph {
                    code,
                    width: *width,
                    advance: *advance,
                    x: *x,
                    y: *y,
                };
                out.push((*at, glyph));
            }
        }
        out
    }

    /// What of it was used; none if nothing was.
    pub fn embed(&self) -> Result<Option<Embedded>, Error> {
        if self.widths.len() < 2 {
            return Ok(None);
        }
        let Some(face) = self.face() else {
            return Ok(None);
        };
        let place = [(subsetter::Tag::new(b"wght"), PLAIN.1)];
        let place = if face.is_variable() { &place[..] } else { &[] };
        let source = self.source;
        let made = subset_with_variations(&source.bytes, source.nth, place, &self.used);
        // Nothing the caller can mend but by another typeface.
        let made = made.map_err(|_| Error::BadFont(0))?;
        let own = rustybuzz::ttf_parser::RawFace::parse(&made, 0).ok();
        let cff = own.and_then(|f| f.table(Tag::from_bytes(b"CFF ")));
        let unit = 1000.0 / f64::from(face.units_per_em());
        let around = face.global_bounding_box();
        let name = face
            .names()
            .into_iter()
            .filter(|n| n.name_id == name_id::POST_SCRIPT_NAME);
        let name = name
            .into_iter()
            .find_map(|n| n.to_string())
            .unwrap_or_default();
        Ok(Some(Embedded {
            name,
            cff: cff.is_some(),
            data: cff.map(<[u8]>::to_vec).unwrap_or(made),
            widths: self.widths.clone(),
            texts: self.texts.clone(),
            shape: [around.x_min, around.y_min, around.x_max, around.y_max]
                .map(|n| f64::from(n) * unit),
            rise: (
                f64::from(face.ascender()) * unit,
                f64::from(face.descender()) * unit,
            ),
        }))
    }
}

/// Which way each byte of a text goes: even numbers to the right, odd ones to the left.
pub(crate) fn ways(text: &str) -> Vec<u8> {
    if text.is_ascii() {
        return vec![0; text.len()];
    }
    BidiInfo::new(text, None)
        .levels
        .iter()
        .map(|l| l.number())
        .collect()
}

/// Whether a letter can be laid out with those before it: they are of one script, or it goes with any.
pub(crate) fn goes_on(before: &mut Option<Script>, letter: char) -> bool {
    let own = letter.script();
    if matches!(own, Script::Common | Script::Inherited) {
        return true;
    }
    *before.get_or_insert(own) == own
}
