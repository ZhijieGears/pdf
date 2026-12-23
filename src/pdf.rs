//! A file that is there: its pages and what it says of itself.

use std::collections::HashSet;

use crate::error::Error;
use crate::file::{File, OpenOptions};
use crate::filter::{Budget, unpack};
use crate::form::Form;
use crate::object::{Dict, Object};
use crate::page::{MM, Shape};

/// A page as people see it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Page {
    /// How wide it is, in millimetres.
    pub width: f64,
    /// How high it is, in millimetres.
    pub height: f64,
}

/// What the author of a locked file allows those who open it with the password of a reader. Programs keep to it of their own accord.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rights {
    /// To print it.
    pub print: bool,
    /// To change it.
    pub change: bool,
    /// To copy text and pictures out of it.
    pub copy: bool,
    /// To add notes.
    pub annotate: bool,
    /// To fill in its fields.
    pub fill: bool,
    /// To add, remove and turn pages.
    pub assemble: bool,
}

impl Rights {
    /// Everything.
    pub const ALL: Self = Self {
        print: true,
        change: true,
        copy: true,
        annotate: true,
        fill: true,
        assemble: true,
    };

    fn of(bits: i32) -> Self {
        let bit = |n: u32| bits >> (n - 1) & 1 == 1;
        Self {
            print: bit(3),
            change: bit(4),
            copy: bit(5),
            annotate: bit(6),
            fill: bit(6) || bit(9),
            assemble: bit(4) || bit(11),
        }
    }

    pub(crate) fn bits(self) -> i32 {
        // Reading aloud is always allowed: PDF 2.0 has it so.
        let mut bits = !0b1111_0011_1111 | 1 << 9;
        for (yes, all) in [
            (self.print, 1 << 2 | 1 << 11),
            (self.change, 1 << 3),
            (self.copy, 1 << 4),
            (self.annotate, 1 << 5),
            (self.fill, 1 << 8),
            (self.assemble, 1 << 10),
        ] {
            if yes {
                bits |= all;
            }
        }
        bits & !0b11
    }
}

/// A file inside a PDF: the XML of an electronic invoice, say.
#[derive(Clone, PartialEq, Eq)]
pub struct Attachment {
    /// Its name.
    pub name: String,
    /// What the file says it is, `text/xml`; empty if it does not.
    pub media_type: String,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

impl std::fmt::Debug for Attachment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Attachment")
            .field("name", &self.name)
            .field("media_type", &self.media_type)
            .field("bytes", &Size(self.bytes.len()))
            .finish()
    }
}

/// Bytes, as they are told to programmers: how many, not which. A file in a log helps nobody, and may be secret.
pub(crate) struct Size(pub usize);

impl std::fmt::Debug for Size {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} bytes", self.0)
    }
}

/// An opened PDF. Its pages are found; nothing on them is unpacked.
pub struct Pdf {
    pub(crate) file: File,
    pub(crate) shapes: Vec<Shape>,
    pages: Vec<Page>,
}

impl std::fmt::Debug for Pdf {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pdf")
            .field("bytes", &Size(self.file.len()))
            .field("pages", &self.pages.len())
            .finish_non_exhaustive()
    }
}

impl Pdf {
    /// Opens a file. One whose table is broken is searched for its objects.
    pub fn open(bytes: impl Into<Vec<u8>>, options: &OpenOptions) -> Result<Self, Error> {
        let bytes = bytes.into();
        let head = bytes.get(..1024.min(bytes.len())).unwrap_or_default();
        if memchr::memmem::find(head, b"%PDF-").is_none() {
            return Err(Error::Damaged);
        }
        let file = File::open(bytes, options)?;
        let shapes: Vec<Shape> = file
            .leaves
            .iter()
            .map(|leaf| Shape::of(&file, leaf))
            .collect();
        file.budget.check()?;
        let pages = shapes.iter().map(|shape| {
            let (width, height) = shape.size();
            Page {
                width: width / MM,
                height: height / MM,
            }
        });
        Ok(Self {
            pages: pages.collect(),
            shapes,
            file,
        })
    }

    /// Its pages in order.
    pub fn pages(&self) -> &[Page] {
        &self.pages
    }

    /// What its author allows; none if it is not locked.
    pub fn rights(&self) -> Option<Rights> {
        self.file.lock().map(|lock| Rights::of(lock.allows))
    }

    /// Whether everything may be done with it: it is not locked, or was opened with the password of its owner.
    pub fn is_owner(&self) -> bool {
        self.file.lock().is_none_or(|lock| lock.owner)
    }

    /// Whether its table of objects was broken, so that they had to be looked for: something may be lost, its title or the newest changes.
    pub fn is_repaired(&self) -> bool {
        self.file.repaired
    }

    /// Whether somebody signed it: any change, even a stamp, makes the signature invalid.
    pub fn is_signed(&self) -> bool {
        // A form too large to look through may be signed.
        Form::read(self).map_or(true, |form| form.is_signed())
    }

    /// Its title; empty if it has none.
    pub fn title(&self) -> String {
        let info = self.file.info.map(|n| self.file.get(n)).unwrap_or_default();
        let title = info
            .dict()
            .map(|d| self.file.find(d, "Title"))
            .unwrap_or_default();
        title.text().map(words).unwrap_or_default()
    }

    /// The files in it.
    pub fn attachments(&self) -> Result<Vec<Attachment>, Error> {
        let mut all = Vec::new();
        let budget = Budget::new(self.file.unpacked);
        for (_, object) in names(&self.file, "EmbeddedFiles") {
            let said = self.file.follow(&object);
            let Some(said) = said.dict() else { continue };
            let inside = self.file.find(said, "EF");
            let Some(inside) = inside.dict() else {
                continue;
            };
            let file = ["UF", "F"].iter().map(|n| self.file.find(inside, n));
            let Some(Object::Stream(dict, data)) = file.into_iter().find(|o| *o != Object::Null)
            else {
                continue;
            };
            let name = ["UF", "F"].iter().map(|n| self.file.find(said, n));
            let name = name.into_iter().find_map(|o| o.text().map(words));
            let sort = self.file.find(&dict, "Subtype");
            let Some(bytes) = unpack(&dict, &data, &budget)? else {
                return Err(Error::Damaged);
            };
            all.push(Attachment {
                name: name.unwrap_or_default(),
                media_type: match sort {
                    Object::Name(n) => String::from_utf8_lossy(&n).into_owned(),
                    _ => String::new(),
                },
                bytes,
            });
        }
        self.file.budget.check()?;
        Ok(all)
    }
}

/// A text of a PDF: UTF-16 or UTF-8 where it says so, else a letter a byte.
pub(crate) fn words(text: &[u8]) -> String {
    if let Some(rest) = text.strip_prefix(&[0xFE, 0xFF]) {
        let units = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes(*c));
        return char::decode_utf16(units)
            .map(|c| c.unwrap_or('\u{FFFD}'))
            .collect();
    }
    if let Some(rest) = text.strip_prefix(b"\xEF\xBB\xBF") {
        return String::from_utf8_lossy(rest).into_owned();
    }
    const HIGH: &str = "•†‡…—–ƒ⁄‹›−‰„“”‘’‚™ﬁﬂŁŒŠŸŽıłœšž\u{FFFD}€";
    let letter = |b: &u8| match b {
        0x80..=0xA0 => HIGH
            .chars()
            .nth(usize::from(*b - 0x80))
            .unwrap_or('\u{FFFD}'),
        _ => char::from(*b),
    };
    text.iter().map(letter).collect()
}

/// A text as a PDF has it.
pub(crate) fn said(text: &str) -> Object<'static> {
    if text.bytes().all(|b| (b' '..=b'~').contains(&b)) {
        return Object::Text(text.as_bytes().to_vec().into());
    }
    let units = text.encode_utf16().flat_map(u16::to_be_bytes);
    Object::Text(
        [0xFE, 0xFF]
            .into_iter()
            .chain(units)
            .collect::<Vec<u8>>()
            .into(),
    )
}

/// Everything in a tree of names of the document.
pub(crate) fn names<'a>(file: &'a File, tree: &str) -> Vec<(Vec<u8>, Object<'a>)> {
    let root = file.get(file.root);
    let all = root
        .dict()
        .map(|d| file.find(d, "Names"))
        .unwrap_or_default();
    let first = all.dict().map(|d| file.find(d, tree)).unwrap_or_default();
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut waiting = vec![first];
    while let Some(node) = waiting.pop() {
        let Some(dict) = node.dict() else { continue };
        if let Object::List(list) = file.find(dict, "Names") {
            for pair in list.as_chunks::<2>().0 {
                let [name, object] = pair;
                let name = file.follow(name);
                if let Some(name) = name.text() {
                    out.push((name.to_vec(), object.clone()));
                }
            }
        }
        if let Object::List(kids) = file.find(dict, "Kids") {
            for n in kids.iter().rev().filter_map(Object::reference) {
                if seen.insert(n) {
                    waiting.push(file.get(n));
                }
            }
        }
    }
    out
}

pub(crate) fn dict_of(object: Object<'_>) -> Dict<'_> {
    object.into_dict().unwrap_or_default()
}
