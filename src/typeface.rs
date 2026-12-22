//! Typefaces the caller gives, for letters a form has none for. Only the letters used go into the file.

use std::sync::{Arc, OnceLock};

use harfrust::{Direction, ShapeOptions, ShaperData, ShaperInstance, UnicodeBuffer};
use skrifa::instance::{Location, Size};
use skrifa::raw::{FileRef, TableProvider};
use skrifa::string::StringId;
use skrifa::{FontRef, GlyphId, MetadataProvider, Tag};
use subsetter::{GlyphRemapper, subset_with_variations};
use unicode_bidi::BidiInfo;
use unicode_script::{Script, UnicodeScript};

use crate::error::Error;
use crate::pen::Glyph;

/// One face of a file: a file may hold many.
struct Typeface {
    bytes: Arc<Vec<u8>>,
    nth: u32,
    family: String,
    /// Which of the files given it is from.
    file: usize,
    /// How its letters are put together, read when it is first written with.
    rules: OnceLock<ShaperData>,
}

/// Typefaces for letters that a form has none for: Chinese in most. Keep it: it holds the files, and a clone of it holds the same.
#[derive(Clone)]
pub struct Typefaces(Vec<Arc<Typeface>>);

impl std::fmt::Debug for Typefaces {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.families()).finish()
    }
}

/// The weight of a face that can take any: that of plain text.
const PLAIN: (&str, f32) = ("wght", 400.0);

/// A face that is read.
struct Face<'t> {
    font: FontRef<'t>,
    /// One of its own units, in thousandths of the height of a letter.
    unit: f64,
    /// The weight it is written with, for what lays letters out and for what measures them.
    instance: ShaperInstance,
    location: Location,
}

fn open(bytes: &[u8], nth: u32) -> Option<Face<'_>> {
    let font = FontRef::from_index(bytes, nth).ok()?;
    let has = |tag: &[u8; 4]| font.table_data(Tag::new(tag)).is_some();
    let units = font.head().ok()?.units_per_em();
    if !(has(b"glyf") || has(b"CFF ") || has(b"CFF2")) || units == 0 {
        return None;
    }
    Some(Face {
        unit: 1000.0 / f64::from(units),
        instance: ShaperInstance::from_variations(&font, [PLAIN]),
        location: font.axes().location([PLAIN]),
        font,
    })
}

impl Face<'_> {
    /// The first name of this kind that is not empty, in English if there is one.
    fn name(&self, id: StringId) -> Option<String> {
        let name = self.font.localized_strings(id).english_or_first()?;
        Some(name.chars().collect()).filter(|n: &String| !n.is_empty())
    }

    fn letter(&self, letter: char) -> Option<GlyphId> {
        let id = self.font.charmap().map(letter);
        id.filter(|id| *id != GlyphId::NOTDEF)
    }
}

impl Typefaces {
    /// Takes files of TTF, OTF, TTC or OTC. One without outlines, of pictures or colors only, is refused, and which one it was is told.
    pub fn new(files: impl IntoIterator<Item = Vec<u8>>) -> Result<Self, Error> {
        Self::shared(files.into_iter().map(Arc::new))
    }

    pub(crate) fn shared(files: impl IntoIterator<Item = Arc<Vec<u8>>>) -> Result<Self, Error> {
        let mut all = Vec::new();
        for (n, bytes) in files.into_iter().enumerate() {
            let before = all.len();
            let count = match FileRef::new(&bytes) {
                Ok(FileRef::Collection(all)) => all.len(),
                _ => 1,
            };
            for nth in 0..count.min(1000) {
                let Some(face) = open(&bytes, nth) else {
                    continue;
                };
                let family = face.name(StringId::TYPOGRAPHIC_FAMILY_NAME);
                let family = family.or_else(|| face.name(StringId::FAMILY_NAME));
                all.push(Arc::new(Typeface {
                    bytes: bytes.clone(),
                    nth,
                    family: family.unwrap_or_default(),
                    file: n,
                    rules: OnceLock::new(),
                }));
            }
            if all.len() == before {
                return Err(Error::BadFont(n));
            }
        }
        Ok(Self(all))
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

    /// The same files, asked in another order: first these families, by their exact names, then the others.
    pub fn starting_with(&self, families: &[&str]) -> Result<Self, Error> {
        let mut order: Vec<Arc<Typeface>> = Vec::new();
        for (n, family) in families.iter().enumerate() {
            let own = self.0.iter().filter(|f| f.family == *family);
            let before = order.len();
            order.extend(own.cloned());
            if order.len() == before {
                return Err(Error::BadFont(n));
            }
        }
        let others = self.0.iter();
        order.extend(others.filter(|f| !families.contains(&&*f.family)).cloned());
        Ok(Self(order))
    }

    /// All of them ready to be written with.
    pub(crate) fn sorts(&self) -> Vec<Sort<'_>> {
        self.0.iter().map(|f| Sort::new(f)).collect()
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
        self.face().is_some_and(|f| f.letter(letter).is_some())
    }

    /// Lays out letters of one script that go one way. Each is told with where in the text it begins, in the order they are drawn.
    pub fn lay(&mut self, text: &str, leftwards: bool) -> Vec<(usize, Glyph)> {
        let source = self.source;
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
        let rules = source.rules.get_or_init(|| ShaperData::new(&face.font));
        let shaper = rules.shaper(&face.font).instance(Some(&face.instance));
        let laid = shaper.build().shape(buffer, ShapeOptions::new());
        let unit = face.unit;
        let sizes = face.font.glyph_metrics(Size::unscaled(), &face.location);
        let own = |id: u32| {
            let wide = sizes.advance_width(GlyphId::new(id)).unwrap_or(0.0);
            f64::from(wide) * unit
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
        let place = if face.font.axes().is_empty() {
            &[]
        } else {
            &place[..]
        };
        let source = self.source;
        let made = subset_with_variations(&source.bytes, source.nth, place, &self.used);
        // It could be read, and is broken where nobody looked before.
        let made = made.map_err(|_| Error::BadFont(source.file))?;
        let own = FontRef::new(&made).ok();
        let cff = own.and_then(|f| f.table_data(Tag::new(b"CFF ")));
        let cff = cff.map(|data| data.as_bytes().to_vec());
        let sizes = face.font.metrics(Size::unscaled(), &face.location);
        let around = sizes.bounds.unwrap_or_default();
        let own = |n: f32| f64::from(n) * face.unit;
        Ok(Some(Embedded {
            name: face.name(StringId::POSTSCRIPT_NAME).unwrap_or_default(),
            cff: cff.is_some(),
            data: cff.unwrap_or(made),
            widths: self.widths.clone(),
            texts: self.texts.clone(),
            shape: [around.x_min, around.y_min, around.x_max, around.y_max].map(own),
            rise: (own(sizes.ascent), own(sizes.descent)),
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
