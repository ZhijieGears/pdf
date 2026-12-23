//! What there is to draw on a page, checked before: what draws it knows no limits.
//!
//! Whatever is used many times counts each time: a few bytes can use something ten times that uses something else ten times.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use crate::content::{Part, parts};
use crate::error::{Error, Limit};
use crate::file::{File, OpenOptions};
use crate::filter::{Budget, peel, unpack};
use crate::object::{Dict, Object, from_hex};
use crate::picture::Picture;

/// How deep what draws a page goes from one content into the next, and one more.
const DEEPEST: usize = 52;

/// Bytes that a state of drawing takes for as long as it is open.
const STATE: u64 = 700;

/// States that are open within one another in anything anybody made to be looked at.
const USUAL: u64 = 100;

/// How much there may be on the pages of a file.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Most {
    /// Dots of a picture. Without it pictures are not looked at.
    pub dots: Option<u64>,
    /// Bytes to go through, and dots.
    pub unpacked: u64,
    /// Letters.
    pub letters: usize,
}

/// What a name leads to.
#[derive(Clone, Debug)]
struct Target {
    /// One of these streams; which, is not known.
    streams: Vec<u32>,
    /// A typeface whose letters are drawn like pages: used for each letter.
    letters: bool,
}

/// A content, and what it uses.
#[derive(Debug, Default)]
struct Node {
    /// Bytes to go through, or dots to draw, and bytes of texts, each time.
    own: [u64; 2],
    /// How often one of these is used.
    uses: Vec<(u64, Vec<u32>)>,
}

struct Check<'a> {
    file: &'a File,
    budget: Budget,
    most: Most,
    /// Where a name leads in any list of names: for contents that go by the names of whoever uses them.
    names: Names,
    /// Where it leads on a page, by the contents of that page.
    pages: HashMap<u32, Names>,
}

type Names = HashMap<Vec<u8>, Vec<Target>>;

/// Whether what is on the pages of a file stays within limits.
pub(crate) fn check(bytes: &[u8], most: Most) -> Result<(), Error> {
    let file = File::open(bytes.to_vec(), &OpenOptions::default())?;
    let mut check = Check {
        file: &file,
        budget: Budget::new(most.unpacked),
        most,
        names: Names::new(),
        pages: HashMap::new(),
    };
    for number in file.numbers() {
        if let Some(dict) = file.get(number).dict() {
            for (name, targets) in check.names(dict) {
                check.names.entry(name).or_default().extend(targets);
            }
        }
    }
    let roots = check.roots();
    let mut nodes: HashMap<u32, Node> = HashMap::new();
    let mut waiting = roots.clone();
    while let Some(number) = waiting.pop() {
        if let Entry::Vacant(place) = nodes.entry(number) {
            let node = place.insert(check.node(number)?);
            waiting.extend(node.uses.iter().flat_map(|(_, streams)| streams));
        }
    }
    // Deeper with each round, as far as anything is followed.
    let mut whole: HashMap<u32, [u64; 2]> = HashMap::new();
    let add = |[a, b]: [u64; 2], [c, d]: [u64; 2]| [a.saturating_add(c), b.saturating_add(d)];
    for _ in 0..DEEPEST {
        let sum = |node: &Node| {
            node.uses.iter().fold(node.own, |sum, (times, streams)| {
                let these = streams.iter().filter_map(|n| whole.get(n));
                let largest = these.fold([0; 2], |[a, b], [c, d]| [a.max(*c), b.max(*d)]);
                add(sum, largest.map(|n| n.saturating_mul(*times)))
            })
        };
        let next = nodes.iter().map(|(n, node)| (*n, sum(node))).collect();
        if next == whole {
            break;
        }
        whole = next;
    }
    let all = roots.iter().filter_map(|n| whole.get(n));
    let [bytes, texts] = all.fold([0; 2], |sum, n| add(sum, *n));
    if bytes > most.unpacked {
        return Err(Error::TooLarge(Limit::Unpacked));
    }
    // No letter takes more than four bytes; one that is written as `\101` has four for each.
    if texts / 8 > most.letters as u64 {
        return Err(Error::TooLarge(Limit::Letters));
    }
    Ok(())
}

impl<'a> Check<'a> {
    /// What is drawn without being used by another: the contents of the pages, and the looks of the notes on them.
    fn roots(&mut self) -> Vec<u32> {
        let mut roots = Vec::new();
        for leaf in &self.file.leaves {
            let page = self.file.get(leaf.number);
            let Some(dict) = page.dict() else { continue };
            if let Some(content) = dict.get("Contents") {
                let parts = match self.file.follow(content) {
                    Object::List(list) => list.iter().filter_map(Object::reference).collect(),
                    _ => Vec::from_iter(content.reference()),
                };
                let names = self.names(dict);
                for part in parts {
                    roots.push(part);
                    self.pages.insert(part, names.clone());
                }
            }
            for note in self.file.find(dict, "Annots").list().unwrap_or_default() {
                let note = self.file.follow(note);
                let looks = note.dict().map(|note| self.file.find(note, "AP"));
                let look = looks.as_ref().and_then(Object::dict);
                roots.extend(look.and_then(|l| l.get("N")).and_then(Object::reference));
            }
        }
        roots
    }

    /// The names an object has for what it uses, as far as they lead to streams.
    fn names(&self, dict: &Dict<'a>) -> Names {
        let own = self.file.find(dict, "Resources");
        let mut all = Names::new();
        for kind in ["XObject", "Pattern", "ExtGState", "Font"] {
            let Some(list) = own.dict().map(|own| self.file.find(own, kind)) else {
                continue;
            };
            for (name, object) in list.dict().into_iter().flat_map(|list| &list.0) {
                let streams: Vec<u32> = if matches!(kind, "XObject" | "Pattern") {
                    object.reference().into_iter().collect()
                } else {
                    let object = self.file.follow(object);
                    let Some(dict) = object.dict() else { continue };
                    if kind == "Font" {
                        let letters = self.file.find(dict, "CharProcs");
                        let letters = letters.dict().into_iter().flat_map(|l| &l.0);
                        letters.filter_map(|(_, o)| o.reference()).collect()
                    } else {
                        let mask = self.file.find(dict, "SMask");
                        let group = mask.dict().and_then(|m| m.get("G"));
                        group.and_then(Object::reference).into_iter().collect()
                    }
                };
                if !streams.is_empty() {
                    let letters = kind == "Font";
                    let target = Target { streams, letters };
                    all.entry(name.to_vec()).or_default().push(target);
                }
            }
        }
        all
    }

    fn node(&self, number: u32) -> Result<Node, Error> {
        let Object::Stream(dict, data) = self.file.get(number) else {
            return Ok(Node::default());
        };
        let mut plain = dict.clone();
        for name in ["Filter", "DecodeParms"] {
            plain.set(name, self.file.find(&dict, name));
        }
        if dict.is("Subtype", "Image") {
            let own = self.picture(&plain, &data)?;
            let mask = dict.get("SMask").or_else(|| dict.get("Mask"));
            let mask = mask
                .and_then(Object::reference)
                .filter(|_| self.most.dots.is_some());
            let uses = mask.map(|n| (1, vec![n])).into_iter().collect();
            return Ok(Node {
                own: [own, 0],
                uses,
            });
        }
        let Some(content) = unpack(&plain, &data, &self.budget)? else {
            return Ok(Node::default());
        };
        let mut often: HashMap<Vec<u8>, u64> = HashMap::new();
        let (mut letters, mut open, mut deepest) = (0, 0_u64, 0);
        parts(&content, |part| match part {
            Part::Name(name) => *often.entry(unescape(name)).or_default() += 1,
            Part::Text(length) => letters += length as u64,
            Part::Word(b"q") => {
                open += 1;
                deepest = open.max(deepest);
            }
            Part::Word(b"Q") => open = open.saturating_sub(1),
            Part::Word(_) => {}
        });
        let own = match self.pages.get(&number) {
            Some(page) => page,
            None => &self.names(&dict),
        };
        let mut uses = Vec::new();
        for (name, times) in &often {
            let targets = own.get(name).or_else(|| self.names.get(name));
            for as_letters in [false, true] {
                let targets = targets.into_iter().flatten();
                let these = targets.filter(|t| t.letters == as_letters);
                let streams: Vec<u32> = these.flat_map(|t| &t.streams).copied().collect();
                if !streams.is_empty() {
                    uses.push((if as_letters { letters } else { *times }, streams));
                }
            }
        }
        // The contents of a page go on in one another: what one leaves open is open in the next.
        let states = open + deepest.saturating_sub(USUAL);
        let own = [content.len() as u64 + states * STATE, letters];
        Ok(Node { own, uses })
    }

    /// The dots of a picture, as it says itself and as what is packed in it says.
    fn picture(&self, dict: &Dict<'_>, data: &[u8]) -> Result<u64, Error> {
        let Some(most) = self.most.dots else {
            return Ok(0);
        };
        let side = |name: &str| {
            let side = match dict.get(name) {
                Some(Object::Ref(n)) => self.file.get(*n).int(),
                other => other.and_then(Object::int),
            };
            side.unwrap_or(0).max(0) as u64
        };
        let mut dots = side("Width").saturating_mul(side("Height"));
        let (data, still) = peel(dict, data, &self.budget)?;
        let own = match still {
            Some(b"DCTDecode" | b"DCT") => Picture::open(&data).ok().map(|p| p.dots()),
            Some(b"JPXDecode") => jpeg2000(&data),
            _ => None,
        };
        if let Some((width, height)) = own {
            dots = dots.max(u64::from(width) * u64::from(height));
        }
        if dots > most {
            return Err(Error::TooLarge(Limit::Dots));
        }
        Ok(dots)
    }
}

/// A name with its `#20` undone.
fn unescape(name: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(name.len());
    let mut rest = name;
    while let Some((first, more)) = rest.split_first() {
        let digits = more
            .get(..2)
            .filter(|d| d.iter().all(u8::is_ascii_hexdigit));
        if let (b'#', Some(digits)) = (first, digits) {
            out.extend(from_hex(digits));
            rest = more.get(2..).unwrap_or_default();
        } else {
            out.push(*first);
            rest = more;
        }
    }
    out
}

fn jpeg2000(data: &[u8]) -> Option<(u32, u32)> {
    let at = memchr::memmem::find(data, &[0xFF, 0x4F, 0xFF, 0x51])?;
    let four = |n: usize| Some(u32::from_be_bytes(*data.get(at + n..)?.first_chunk::<4>()?));
    Some((four(8)?, four(12)?))
}
