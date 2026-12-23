//! Puts what is new behind a file, which stays as it is, byte for byte: so do its signatures.

use std::collections::HashSet;

use crate::build::{Builder, Put};
use crate::copy::Copier;
use crate::error::{Error, FieldFault, Why};
use crate::fill::{Changes, changes};
use crate::form::{FieldKind, Form};
use crate::notes::written;
use crate::object::{Dict, Object};
use crate::page::{Shape, rect};
use crate::pdf::{Pdf, dict_of, words};
use crate::write::Writer;

impl<'a> Builder<'a> {
    /// Writes the file of [`Builder::edit`] as it is, byte for byte, and behind it what is new: fields that were filled in, notes, and stamps, which lie over the page here and not in it. So its signatures still hold for what they were given for, as far as they allow it: what they forbid is an error. Anything else has to be written with [`Builder::save`].
    pub fn append(&self) -> Result<Vec<u8>, Error> {
        let pdf = self.only_adds()?;
        let form = Form::read(pdf)?;
        let seals = Seals::read(pdf, &form)?;
        let is_new = |put: &&Put<'_>| put.place.opacity > 0.0;
        let has_notes = |n: &usize| {
            let page = self.pages.get(*n);
            page.is_some_and(|p| !p.notes.is_empty() || p.puts.iter().any(|p| is_new(&p)))
        };
        let pages: Vec<usize> = (0..self.pages.len()).filter(has_notes).collect();
        if (!pages.is_empty() && !seals.notes) || (!self.fills.is_empty() && !seals.fields) {
            return Err(Error::Sealed);
        }
        if pages.is_empty() && self.fills.is_empty() {
            return Ok(pdf.file.bytes().to_vec());
        }
        let sealed = |n: &usize| {
            let found = form.fields.get(*n)?;
            seals.hold(&found.field.name).then_some(found)
        };
        let asked: HashSet<usize> = self
            .fills
            .iter()
            .flat_map(|f| f.asked.keys().copied())
            .collect();
        let fault = |n: &usize| {
            sealed(n).map(|found| FieldFault {
                field: found.field.name.clone(),
                why: Why::Sealed,
                file: 0,
            })
        };
        let mut faults: Vec<FieldFault> = asked.iter().filter_map(fault).collect();
        if !faults.is_empty() {
            faults.sort_by(|a, b| a.field.cmp(&b.field));
            return Err(Error::BadFields(faults));
        }
        let mut changed = Changes::default();
        // Fields nobody may change are not drawn either.
        let mut left_out = false;
        if !self.fills.is_empty() {
            if form.dict.get("XFA").is_some() {
                return Err(Error::NeedsSave("xfa"));
            }
            changed = changes(pdf, &self.fills, &(0..self.pages.len()).collect())?;
            for found in (0..form.fields.len()).filter_map(|n| sealed(&n)) {
                let widgets = found.widgets.iter().map(|w| w.number);
                for number in widgets.chain(found.nodes.iter().copied()) {
                    left_out |= changed.objects.remove(&number).is_some();
                }
            }
        }
        // Numbers from far above are for what is new: see `Changes`.
        let end = pdf.file.end().filter(|end| end.next < 1 << 30);
        let end = end.ok_or(Error::NeedsSave("damaged"))?;
        let mut copy = Copier::new(self, Writer::behind(pdf.file.bytes(), end));
        copy.behind = true;
        copy.pages = pdf.file.leaves.iter().map(|l| l.number).collect();
        let mut again: Vec<u32> = changed.objects.keys().copied().collect();
        again.retain(|n| pdf.file.has(*n));
        again.sort_unstable();
        copy.changes.insert(0, changed);
        for number in again {
            let mut object = copy.object(0, number);
            if object != pdf.file.get(number) {
                copy.carry(0, &mut object);
                copy.write(number, object);
            }
        }
        copy.rest();
        if !self.fills.is_empty() && !left_out {
            all_drawn(pdf, &mut copy);
        }
        for n in pages {
            self.add_notes(pdf, n, &mut copy)?;
            copy.rest();
        }
        pdf.file.budget.check()?;
        if copy.writer.is_empty() {
            return Ok(pdf.file.bytes().to_vec());
        }
        let mut last = Dict::default().with("Root", Object::Ref(pdf.file.root));
        if let Some(info) = pdf.file.info {
            last.set("Info", Object::Ref(info));
        }
        Ok(copy.writer.finish_behind(last, &pdf.file.id))
    }

    /// The file, if all that is new can stand behind it.
    fn only_adds(&self) -> Result<&'a Pdf, Error> {
        let needs = |what| Err(Error::NeedsSave(what));
        let Some(pdf) = self.files.first().copied().filter(|_| self.goes_on) else {
            return needs("pages");
        };
        let is_as_it_was = |(n, page): (usize, &crate::build::New<'_>)| {
            page.from == Some((0, n)) && pdf.shapes.get(n) == Some(&page.shape)
        };
        let mut pages = self.pages.iter();
        if self.pages.len() != pdf.shapes.len() || !pages.clone().enumerate().all(is_as_it_was) {
            return needs("pages");
        }
        if !self.attached.is_empty() {
            return needs("attachments");
        }
        if !self.marks.is_empty() {
            return needs("bookmarks");
        }
        if !self.made.is_empty() || !self.forms.is_empty() {
            return needs("fields");
        }
        if self.fills.iter().any(|f| !f.flat.is_empty() || f.all) {
            return needs("flatten");
        }
        if pages.clone().any(|p| p.label.is_some()) {
            return needs("labels");
        }
        if pages.clone().any(|p| !p.words.is_empty()) {
            return needs("words");
        }
        if pages.any(|p| p.puts.iter().any(|p| p.place.behind)) {
            return needs("behind");
        }
        if pdf.file.lock().is_some() {
            return needs("locked");
        }
        if pdf.file.repaired {
            return needs("damaged");
        }
        Ok(pdf)
    }

    /// Writes a page anew, with what is put on it.
    fn add_notes(&self, pdf: &'a Pdf, n: usize, copy: &mut Copier<'_, 'a>) -> Result<(), Error> {
        let page = self.pages.get(n).ok_or(Error::NoPage(n))?;
        let number = pdf.file.leaves.get(n).ok_or(Error::NoPage(n))?.number;
        let mut dict = dict_of(pdf.file.get(number));
        let mut all = match pdf.file.find(&dict, "Annots") {
            Object::List(all) => all,
            _ => Vec::new(),
        };
        let mut add = |copy: &mut Copier<'_, 'a>, mut own: Dict<'a>, look: Option<Object<'a>>| {
            if let Some(look) = look {
                let number = copy.writer.number();
                copy.write(number, look);
                own.set(
                    "AP",
                    Object::Dict(Dict::default().with("N", Object::New(number))),
                );
            }
            own.set("P", Object::New(number));
            all.push(Object::New(copy.writer.add(&Object::Dict(own))));
        };
        for put in page.puts.iter().filter(|p| p.place.opacity > 0.0) {
            let place = around(put, &page.shape)?;
            let mut look = Dict::default()
                .with("Type", Object::name("XObject"))
                .with("Subtype", Object::name("Form"))
                .with("BBox", rect(place));
            let (_, content) = copy.draw(&mut look, &page.shape, &[put], Vec::new())?;
            let own = Dict::default()
                .with("Type", Object::name("Annot"))
                .with("Subtype", Object::name("Stamp"))
                .with("Rect", rect(place))
                // It is printed, and stays where it is.
                .with("F", Object::Int(4 | 64 | 128));
            add(copy, own, Some(Object::Stream(look, content.into())));
        }
        for note in &page.notes {
            let (own, look) = written(note, &page.shape, &copy.pages)?;
            add(copy, own, look);
        }
        dict.set("Annots", Object::List(all));
        copy.writer.object(number, &Object::Dict(dict));
        Ok(())
    }
}

/// The rectangle around a stamp, as the file has the page.
fn around(put: &Put<'_>, shape: &Shape) -> Result<[f64; 4], Error> {
    let size = put.stamp.size().ok_or(Error::NoPage(0))?;
    let to = put.place.matrix(size, shape.size())?.then(shape.inwards());
    let corners = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)];
    let start = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    Ok(corners.iter().fold(start, |[a, b, c, d], (x, y)| {
        let (x, y) = to.point(*x, *y);
        [a.min(x), b.min(y), c.max(x), d.max(y)]
    }))
}

/// Says no longer that whoever shows the file has to draw its fields.
fn all_drawn<'a>(pdf: &'a Pdf, copy: &mut Copier<'_, 'a>) {
    let mut root = dict_of(pdf.file.get(pdf.file.root));
    let at = root.get("AcroForm").and_then(Object::reference);
    let mut form = dict_of(pdf.file.find(&root, "AcroForm"));
    if pdf.file.find(&form, "NeedAppearances") != Object::Bool(true) {
        return;
    }
    form.remove("NeedAppearances");
    if let Some(number) = at {
        copy.writer.object(number, &Object::Dict(form));
    } else {
        root.set("AcroForm", Object::Dict(form));
        copy.writer.object(pdf.file.root, &Object::Dict(root));
    }
}

/// What the signatures of a file let others do from then on.
struct Seals {
    /// Fields may be filled in.
    fields: bool,
    /// Notes may be put on pages.
    notes: bool,
    /// Fields that stay as they are.
    held: Vec<Held>,
}

/// The names of fields and of groups of fields.
enum Held {
    All,
    Only(Vec<String>),
    AllBut(Vec<String>),
}

/// More names of fields are not read: then no field may change.
const MOST: usize = 10_000;

impl Seals {
    fn read(pdf: &Pdf, form: &Form<'_>) -> Result<Self, Error> {
        let file = &pdf.file;
        let mut seals = Self {
            fields: true,
            notes: true,
            held: Vec::new(),
        };
        let root = dict_of(file.get(file.root));
        let rights = dict_of(file.find(&root, "Perms"));
        if rights.0.iter().any(|(name, _)| name.starts_with(b"UR")) {
            return Err(Error::NeedsSave("rights"));
        }
        let mut all = vec![dict_of(file.find(&rights, "DocMDP"))];
        let to_sign = form
            .fields
            .iter()
            .filter(|f| f.field.kind == FieldKind::Signature);
        for number in to_sign.flat_map(|f| &f.nodes) {
            all.push(dict_of(file.find(&dict_of(file.get(*number)), "V")));
        }
        for signature in &all {
            let said = file.find(signature, "Reference");
            for one in said.list().unwrap_or_default() {
                let one = dict_of(file.follow(one));
                let with = dict_of(file.find(&one, "TransformParams"));
                let how = file.find(&one, "TransformMethod");
                if how.is_name("DocMDP") {
                    // Without a number it is the second.
                    let much = match file.find(&with, "P") {
                        Object::Null => 2,
                        number => number.int().unwrap_or(1),
                    };
                    seals.fields &= matches!(much, 2 | 3);
                    seals.notes &= much == 3;
                } else if how.is_name("FieldMDP") {
                    seals.held.push(Held::read(pdf, &with));
                }
            }
        }
        Ok(seals)
    }

    fn hold(&self, field: &str) -> bool {
        self.held.iter().any(|held| held.has(field))
    }
}

impl Held {
    fn read(pdf: &Pdf, with: &Dict<'_>) -> Self {
        let names = pdf.file.find(with, "Fields");
        let names = names.list().unwrap_or_default();
        let how = pdf.file.find(with, "Action");
        if names.len() > MOST {
            return Self::All;
        }
        let name = |o: &Object<'_>| pdf.file.follow(o).text().map(words);
        let names = names.iter().filter_map(name).collect();
        match how {
            how if how.is_name("Include") => Self::Only(names),
            how if how.is_name("Exclude") => Self::AllBut(names),
            _ => Self::All,
        }
    }

    fn has(&self, field: &str) -> bool {
        let is_in = |field: &str, group: &str| {
            let rest = field.strip_prefix(group);
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        };
        match self {
            Self::All => true,
            // The value of one may stand in the group above it.
            Self::Only(names) => names.iter().any(|n| is_in(field, n) || is_in(n, field)),
            Self::AllBut(names) => !names.iter().any(|n| is_in(field, n)),
        }
    }
}
