//! Notes, highlights and links on pages.

use std::collections::HashMap;

use crate::about::{date, time};
use crate::build::Builder;
use crate::error::Error;
use crate::form::HIDDEN;
use crate::leads::{Leads, leads_to};
use crate::object::{Dict, Object};
use crate::page::{Area, MM, Shape, around, number, numbers, ordered, rect};
use crate::pdf::{Pdf, dict_of, said, words};

/// Something somebody put on a page: a note, a highlight, a link.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Note {
    /// What it is.
    pub kind: NoteKind,
    /// Where it is: a highlight once for each line it goes over, all others once. Of a comment only the upper left corner counts.
    pub places: Vec<Area>,
    /// What it says.
    pub text: String,
    /// Who wrote it, as the program of that person says.
    pub author: String,
    /// When it was last changed, as `2026-12-23T09:30:00+01:00`, or as much of that as the file says.
    pub time: String,
    /// Red, green and blue of it; none for the usual one of its kind.
    pub color: Option<[u8; 3]>,
    /// The number of the note it is an answer to, in the list of [`Pdf::notes`]. Only told, not written.
    pub answers: Option<usize>,
    /// It is there and not seen. Only told, not written.
    pub hidden: bool,
}

/// What sort of note it is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum NoteKind {
    /// A small sign on the page: its text is seen when one points at it.
    #[default]
    Comment,
    /// Words marked as with a pen one can see through.
    Highlight,
    /// Words with a line under them.
    Underline,
    /// Words with a line through them.
    StrikeOut,
    /// A frame around something.
    Frame,
    /// A place that leads somewhere when one clicks on it.
    Link(Target),
    /// Another one, by the name PDF has for it: `FreeText`, `Stamp`, `Ink`. Only told, not written.
    Other(String),
}

/// Where a link leads.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// To an address: `https://example.com/`, `mailto:info@example.com`.
    Web(String),
    /// To a page of the file, from 0.
    Page(usize),
    /// To another file, or a program, by its name. Only told, not written.
    File(String),
    /// Nowhere, or it does something, by the name PDF has for that: `JavaScript`, `SubmitForm`. Only told, not written.
    Other(String),
}

impl NoteKind {
    /// The names PDF has for those that are written.
    fn name(&self) -> Option<&'static str> {
        Some(match self {
            Self::Comment => "Text",
            Self::Highlight => "Highlight",
            Self::Underline => "Underline",
            Self::StrikeOut => "StrikeOut",
            Self::Frame => "Square",
            Self::Link(Target::Web(_) | Target::Page(_)) => "Link",
            Self::Link(Target::File(_) | Target::Other(_)) | Self::Other(_) => return None,
        })
    }

    fn color(&self) -> [u8; 3] {
        match self {
            Self::Comment | Self::Highlight => [255, 213, 0],
            _ => [220, 30, 30],
        }
    }
}

impl Pdf {
    /// The notes, highlights and links on all pages; fields are not among them. In the order the file has them, page by page.
    pub fn notes(&self) -> Result<Vec<Note>, Error> {
        let file = &self.file;
        let mut leads = Leads::new(self);
        let mut out: Vec<Note> = Vec::new();
        let mut known: HashMap<u32, usize> = HashMap::new();
        let mut answers: Vec<(usize, u32)> = Vec::new();
        for (page, (leaf, shape)) in file.leaves.iter().zip(&self.shapes).enumerate() {
            let dict = dict_of(file.get(leaf.number));
            let all = file.find(&dict, "Annots");
            for object in all.list().unwrap_or_default() {
                let own = dict_of(file.follow(object));
                let Object::Name(sort) = file.find(&own, "Subtype") else {
                    continue;
                };
                if matches!(&*sort, b"Widget" | b"Popup") {
                    continue;
                }
                if let Some(number) = object.reference() {
                    known.insert(number, out.len());
                }
                let to = own.get("IRT").and_then(Object::reference);
                answers.extend(to.map(|to| (out.len(), to)));
                let text = |name: &str| file.find(&own, name).text().map(words).unwrap_or_default();
                let changed = text("M");
                let changed = if changed.is_empty() {
                    text("CreationDate")
                } else {
                    changed
                };
                let kind = match &*sort {
                    b"Text" => NoteKind::Comment,
                    b"Highlight" => NoteKind::Highlight,
                    b"Underline" => NoteKind::Underline,
                    b"StrikeOut" => NoteKind::StrikeOut,
                    b"Square" => NoteKind::Frame,
                    b"Link" => NoteKind::Link(target(self, &own, &mut leads)),
                    _ => NoteKind::Other(String::from_utf8_lossy(&sort).into_owned()),
                };
                out.push(Note {
                    kind,
                    places: places(self, &own, page, shape),
                    text: text("Contents"),
                    author: text("T"),
                    time: time(&changed),
                    color: numbers(file, &own, "C").and_then(|c| color(&c)),
                    answers: None,
                    hidden: file.find(&own, "F").int().unwrap_or(0) & HIDDEN != 0,
                });
            }
        }
        for (note, to) in answers {
            if let Some(note) = out.get_mut(note) {
                note.answers = known.get(&to).copied();
            }
        }
        file.budget.check()?;
        Ok(out)
    }
}

/// Where a link leads.
fn target<'a>(pdf: &'a Pdf, own: &Dict<'a>, leads: &mut Leads<'a>) -> Target {
    let file = &pdf.file;
    let action = dict_of(file.find(own, "A"));
    let Object::Name(sort) = file.find(&action, "S") else {
        let page = leads.page(leads_to(file, own));
        return page.map_or(Target::Other(String::new()), Target::Page);
    };
    let text = |object: Object<'_>| object.text().map(words);
    match &*sort {
        b"URI" => Target::Web(text(file.find(&action, "URI")).unwrap_or_default()),
        b"GoToR" | b"GoToE" | b"Launch" => {
            let named = file.find(&action, "F");
            let said = dict_of(named.clone());
            let own = ["UF", "F"].iter().find_map(|n| text(file.find(&said, n)));
            Target::File(own.or_else(|| text(named)).unwrap_or_default())
        }
        _ => match leads.page(leads_to(file, own)) {
            Some(page) => Target::Page(page),
            None => Target::Other(String::from_utf8_lossy(&sort).into_owned()),
        },
    }
}

/// Where a note is, as people see the page.
fn places(pdf: &Pdf, own: &Dict<'_>, page: usize, shape: &Shape) -> Vec<Area> {
    let file = &pdf.file;
    let quads = numbers(file, own, "QuadPoints").unwrap_or_default();
    let mut all: Vec<[f64; 4]> = Vec::new();
    for [a, b, c, d, e, f, g, h] in quads.as_chunks::<8>().0 {
        let (x, y) = ([a, c, e, g], [b, d, f, h]);
        let least = |all: [&f64; 4]| all.into_iter().fold(f64::MAX, |a, b| a.min(*b));
        let most = |all: [&f64; 4]| all.into_iter().fold(f64::MIN, |a, b| a.max(*b));
        all.push([least(x), least(y), most(x), most(y)]);
    }
    if all.is_empty() {
        let own = numbers(file, own, "Rect").and_then(|r| <[f64; 4]>::try_from(r).ok());
        all.extend(own.map(ordered));
    }
    let (_, high) = shape.size();
    let area = |own: [f64; 4]| {
        let [a, b, c, d] = around(shape.outwards(), own);
        Area {
            page,
            left: a / MM,
            top: (high - d) / MM,
            width: (c - a) / MM,
            height: (d - b) / MM,
        }
    };
    all.into_iter().map(area).collect()
}

/// A color said by one, three or four numbers.
fn color(numbers: &[f64]) -> Option<[u8; 3]> {
    let own = match *numbers {
        [gray] => [gray; 3],
        [r, g, b] => [r, g, b],
        [c, m, y, k] => [c, m, y].map(|n| (1.0 - n) * (1.0 - k)),
        _ => return None,
    };
    Some(own.map(|n| (n.clamp(0.0, 1.0) * 255.0).round() as u8))
}

/// An address as a file may have it: only letters every program knows.
fn address(text: &str) -> Object<'static> {
    let mut out = Vec::with_capacity(text.len());
    for b in text.bytes() {
        if (b'!'..=b'~').contains(&b) {
            out.push(b);
        } else {
            out.extend(format!("%{b:02X}").bytes());
        }
    }
    Object::Text(out.into())
}

impl Builder<'_> {
    /// Puts a note, a highlight or a link on the page its place names. It lies over what is stamped on the page.
    pub fn note(&mut self, note: Note) -> Result<&mut Self, Error> {
        let page = note.places.first().ok_or(Error::BadNote)?.page;
        let is_many = matches!(
            note.kind,
            NoteKind::Highlight | NoteKind::Underline | NoteKind::StrikeOut
        );
        if note.kind.name().is_none()
            || (note.places.len() > 1 && !is_many)
            || note.places.iter().any(|p| p.page != page)
        {
            return Err(Error::BadNote);
        }
        for place in &note.places {
            let has_size = place.width > 0.0 && place.height > 0.0;
            let all = [place.left, place.top, place.width, place.height];
            let fine = all.iter().all(|n| n.is_finite() && n.abs() < 1e5);
            if !fine || !(has_size || note.kind == NoteKind::Comment) {
                return Err(Error::BadSize);
            }
        }
        if !note.time.is_empty() {
            date(&note.time)?;
        }
        if let NoteKind::Link(Target::Page(to)) = note.kind {
            self.page(to)?;
        }
        self.page(page)?.notes.push(note);
        Ok(self)
    }
}

/// How wide and high the sign of a comment is, in points.
const SIGN: f64 = 18.0;

/// A note as a file has it, and what it looks like; the numbers of the pages are needed for links.
pub(crate) fn written(
    note: &Note,
    shape: &Shape,
    pages: &[u32],
) -> Result<(Dict<'static>, Option<Object<'static>>), Error> {
    let (_, high) = shape.size();
    let inwards = shape.inwards();
    // As people see the page, in points from its lower left corner.
    let shown = |p: &Area| {
        let top = high - p.top * MM;
        [
            p.left * MM,
            top - p.height * MM,
            (p.left + p.width) * MM,
            top,
        ]
    };
    let boxes: Vec<[f64; 4]> = note.places.iter().map(shown).collect();
    let mut own = Dict::default().with("Type", Object::name("Annot")).with(
        "Subtype",
        Object::name(note.kind.name().ok_or(Error::BadNote)?),
    );
    if !note.text.is_empty() {
        own.set("Contents", said(&note.text));
    }
    if !note.author.is_empty() {
        own.set("T", said(&note.author));
    }
    if !note.time.is_empty() {
        own.set("M", date(&note.time)?);
    }
    let all = boxes
        .iter()
        .copied()
        .reduce(|[a, b, c, d], [e, f, g, h]| [a.min(e), b.min(f), c.max(g), d.max(h)]);
    let all = all.ok_or(Error::BadNote)?;
    if let NoteKind::Link(target) = &note.kind {
        own.set("Rect", rect(around(inwards, all)));
        own.set("Border", Object::List(vec![Object::Int(0); 3]));
        // It is printed, says PDF/A, though there is nothing to print.
        own.set("F", Object::Int(4));
        match target {
            Target::Web(to) => {
                let action = Dict::default()
                    .with("S", Object::name("URI"))
                    .with("URI", address(to));
                own.set("A", Object::Dict(action));
            }
            Target::Page(to) => {
                let page = Object::New(pages.get(*to).copied().ok_or(Error::NoPage(*to))?);
                own.set("Dest", Object::List(vec![page, Object::name("Fit")]));
            }
            Target::File(_) | Target::Other(_) => return Err(Error::BadNote),
        }
        return Ok((own, None));
    }
    let color = note.color.unwrap_or(note.kind.color());
    let color = color.map(|c| f64::from(c) / 255.0);
    own.set("C", Object::List(color.map(Object::Num).to_vec()));
    let mut ink = String::new();
    for c in color {
        ink.push_str(&number(c));
        ink.push(' ');
    }
    let mut look = Dict::default()
        .with("Type", Object::name("XObject"))
        .with("Subtype", Object::name("Form"));
    if note.kind == NoteKind::Comment {
        // It neither grows nor turns with the page: held at its upper left corner.
        let [a, _, _, d] = all;
        let (x, y) = inwards.point(a, d);
        own.set("Rect", rect([x, y - SIGN, x + SIGN, y]));
        own.set("F", Object::Int(4 | 8 | 16));
        own.set("Name", Object::name("Comment"));
        look.set("BBox", rect([0.0, 0.0, SIGN, SIGN]));
        let sign = format!(
            "{ink}rg 0.3 G 0.75 w 1 j 1.5 5 m 1.5 16.5 l 16.5 16.5 l 16.5 5 l 9 5 l 5 1.5 l 5 5 l h B 4.5 13 m 13.5 13 l 4.5 10.5 m 13.5 10.5 l 4.5 8 m 10.5 8 l S"
        );
        return Ok((own, Some(Object::Stream(look, sign.into_bytes().into()))));
    }
    own.set("F", Object::Int(4));
    let mut out = String::new();
    // Drawn as people see the page, whichever way the file has it turned.
    inwards.write(&mut out);
    let mut quads = Vec::new();
    for [a, b, c, d] in &boxes {
        for (x, y) in [(a, d), (c, d), (a, b), (c, b)] {
            let (x, y) = inwards.point(*x, *y);
            quads.extend([Object::Num(x), Object::Num(y)]);
        }
        let (wide, high) = (c - a, d - b);
        let thick = (high * 0.06).clamp(0.5, 3.0);
        let mut bar = |low: f64, high: f64| {
            let [x, y, w, h] = [*a, b + low, wide, high].map(number);
            out.push_str(&format!("{ink}rg {x} {y} {w} {h} re f\n"));
        };
        match note.kind {
            NoteKind::Highlight => bar(0.0, high),
            // A line of letters stands on a fifth of its height.
            NoteKind::Underline => bar((high * 0.1 - thick / 2.0).max(0.0), thick),
            NoteKind::StrikeOut => bar(high * 0.42, thick),
            _ => {
                let thick = 1.5_f64.min(wide / 2.0).min(high / 2.0);
                let half = thick / 2.0;
                let [x, y, w, h] = [a + half, b + half, wide - thick, high - thick].map(number);
                out.push_str(&format!(
                    "{ink}RG {} w {x} {y} {w} {h} re S\n",
                    number(thick)
                ));
            }
        }
    }
    let place = around(inwards, all);
    own.set("Rect", rect(place));
    if note.kind == NoteKind::Frame {
        let width = Dict::default().with("W", Object::Num(1.5));
        own.set("BS", Object::Dict(width));
    } else {
        own.set("QuadPoints", Object::List(quads));
    }
    if note.kind == NoteKind::Highlight {
        // The letters are seen through it.
        out.insert_str(0, "/Pen gs ");
        let pen = Dict::default().with("BM", Object::name("Multiply"));
        let pens = Dict::default().with("Pen", Object::Dict(pen));
        let uses = Dict::default().with("ExtGState", Object::Dict(pens));
        look.set("Resources", Object::Dict(uses));
        let group = Dict::default().with("S", Object::name("Transparency"));
        look.set("Group", Object::Dict(group));
    }
    look.set("BBox", rect(place));
    Ok((own, Some(Object::Stream(look, out.into_bytes().into()))))
}
