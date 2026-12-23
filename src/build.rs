//! Makes a file of the pages of others.

use std::borrow::Cow;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;

use sha2::{Digest, Sha256};

use crate::about::About;
use crate::content::balance;
use crate::crypt::Locker;
use crate::error::{Error, FieldFault, Limit};
use crate::file::HANDED_DOWN;
use crate::fill::{Changes, Fill, changes, has_stale_form, needs_look, redraw};
use crate::filter::{Budget, unpack};
use crate::form::{Form, HIDDEN};
use crate::forms::{Made, MadePlace, joined as joined_form, known, made, none};
use crate::leads::{Leads, leads_to};
use crate::notes::{Note, NoteKind, Target, written};
use crate::object::{Dict, Object};
use crate::outline::labels;
use crate::page::{MM, Matrix, Place, Shape, fitted, numbers, ordered, rect, upright};
use crate::pdf::{Page, Pdf, Rights, dict_of, said, words};
use crate::picture::Picture;
use crate::scanned::{ScannedWord, Unseen};
#[cfg(feature = "typefaces")]
use crate::typeface::Typefaces;
use crate::write::Writer;

/// What is put on a page.
#[derive(Clone, Copy, Debug)]
pub enum Stamp<'a> {
    /// A picture.
    Picture(&'a Picture),
    /// A page of a PDF, by its number from 0: what is not painted on it stays open.
    Page(&'a Pdf, usize),
}

/// Under which passwords a file is put. It is locked with AES and 256 bits, as PDF 2.0 has it.
#[derive(Clone, PartialEq, Eq)]
pub struct Password {
    /// Opens it to read. Empty: everybody can.
    pub reader: String,
    /// Opens it to do anything. Empty: the same as the other.
    pub owner: String,
    /// What readers may do.
    pub rights: Rights,
    /// 32 bytes nobody can guess, new for every file: from the random source of the system.
    pub seed: [u8; 32],
}

impl std::fmt::Debug for Password {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Password")
            .field("rights", &self.rights)
            .finish_non_exhaustive()
    }
}

/// How to write a file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SaveOptions {
    /// What it says of itself. What is empty here stays as it is.
    pub about: About,
    /// Puts it under a password.
    pub password: Option<Password>,
    /// Leaves the lines of the files out of the table of contents: only those of [`Builder::bookmark`] are in it.
    pub only_bookmarks: bool,
}

#[derive(Clone, Debug)]
struct Put<'a> {
    stamp: Stamp<'a>,
    place: Place,
}

/// A page of the new file.
#[derive(Clone, Debug)]
pub(crate) struct New<'a> {
    /// Which file, and which page of it; none for an empty one.
    from: Option<(usize, usize)>,
    shape: Shape,
    puts: Vec<Put<'a>>,
    pub notes: Vec<Note>,
    /// What it is called where people see it.
    label: Option<String>,
    /// The places of new fields on it.
    pub made: Vec<MadePlace>,
    /// Words nobody sees.
    pub words: Vec<ScannedWord>,
}

/// A line of the table of contents people see beside the pages.
#[derive(Clone, Debug)]
struct Mark {
    title: String,
    page: usize,
    kids: Vec<Mark>,
}

/// Makes a new file: from pages of others, from empty ones, with things put on them.
#[derive(Clone, Default)]
pub struct Builder<'a> {
    pub(crate) files: Vec<&'a Pdf>,
    /// The first file goes on in this one.
    pub(crate) goes_on: bool,
    /// What was filled in, in the first file.
    pub(crate) fills: Vec<Fill<'a>>,
    /// What letters are written with that a form has no typeface for.
    #[cfg(feature = "typefaces")]
    pub(crate) typefaces: Option<Typefaces>,
    /// It is made to be looked at here, not to be kept: buttons for the screen are there, and letters no typeface has are boxes.
    pub(crate) for_screen: bool,
    /// Objects of the first file that are others now.
    pub(crate) changed: HashMap<u32, Object<'a>>,
    pages: Vec<New<'a>>,
    marks: Vec<Mark>,
    /// Which of the files stay forms, and what goes before the names of their fields.
    pub(crate) forms: Vec<(usize, String)>,
    /// New fields.
    pub(crate) made: Vec<Made>,
    /// What the names of fields begin with that are there already, once somebody asked for it.
    pub(crate) named: Option<HashSet<String>>,
}

impl std::fmt::Debug for Builder<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Builder")
            .field("files", &self.files.len())
            .field("pages", &self.pages.len())
            .finish_non_exhaustive()
    }
}

/// How deep lines of a table of contents may be under others.
const DEEPEST: usize = 31;
/// Pages at most in a new file.
const MOST_PAGES: usize = 1_000_000;

impl<'a> Builder<'a> {
    /// A file without pages yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Goes on with a file: all its pages, its fields, its table of contents, its attachments and all else it has.
    pub fn edit(pdf: &'a Pdf) -> Self {
        let mut new = Self {
            goes_on: true,
            ..Self::default()
        };
        new.put_pages(pdf, 0..pdf.shapes.len());
        new
    }

    /// A file with one page only: this one, in place of the first of a file, with objects that are others now or that the file does not have.
    #[cfg(feature = "read")]
    pub(crate) fn alone(
        pdf: &'a Pdf,
        page: Dict<'a>,
        shape: Shape,
        mut changed: HashMap<u32, Object<'a>>,
    ) -> Result<Vec<u8>, Error> {
        let mut new = Self::default();
        let first = pdf.file.leaves.first().ok_or(Error::NoPage(0))?;
        changed.insert(first.number, Object::Dict(page));
        new.changed = changed;
        new.files.push(pdf);
        new.pages.push(New {
            from: Some((0, 0)),
            shape,
            puts: Vec::new(),
            notes: Vec::new(),
            label: None,
            made: Vec::new(),
            words: Vec::new(),
        });
        new.save(&SaveOptions::default())
    }

    /// Gives it typefaces for letters that a form has none for: for the values of [`Builder::fill`], and for those that are in a form already and that nobody has drawn yet.
    #[cfg(feature = "typefaces")]
    pub fn typefaces(&mut self, typefaces: &Typefaces) -> &mut Self {
        self.typefaces = Some(typefaces.clone());
        self
    }

    /// Which of its files this one is.
    fn file(&mut self, pdf: &'a Pdf) -> usize {
        let file = self.files.iter().position(|f| std::ptr::eq(*f, pdf));
        file.unwrap_or_else(|| {
            self.files.push(pdf);
            self.files.len() - 1
        })
    }

    /// The pages it has of a file.
    pub(crate) fn pages_of(&self, file: usize) -> impl Iterator<Item = usize> {
        let all = self.pages.iter().filter_map(|p| p.from);
        all.filter(move |(f, _)| *f == file).map(|(_, page)| page)
    }

    /// Each page, with the places of new fields on it.
    pub(crate) fn made_places(&self) -> impl Iterator<Item = (&Shape, &[MadePlace])> {
        self.pages.iter().map(|p| (&p.shape, &p.made[..]))
    }

    /// Those, and the pages of it that are put on others.
    fn seen_of(&self, file: usize) -> HashSet<usize> {
        let puts = self.pages.iter().flat_map(|p| &p.puts);
        let puts = puts.filter_map(|p| match p.stamp {
            Stamp::Page(pdf, n) if std::ptr::eq(pdf, *self.files.get(file)?) => Some(n),
            _ => None,
        });
        self.pages_of(file).chain(puts).collect()
    }

    fn put_pages(&mut self, pdf: &'a Pdf, which: Range<usize>) {
        let file = self.file(pdf);
        self.put_some(file, pdf, which);
    }

    /// Adds all pages of one of its files.
    pub(crate) fn put_all(&mut self, file: usize, pdf: &'a Pdf) {
        self.put_some(file, pdf, 0..pdf.shapes.len());
    }

    fn put_some(&mut self, file: usize, pdf: &'a Pdf, which: Range<usize>) {
        let shapes = pdf
            .shapes
            .iter()
            .enumerate()
            .take(which.end)
            .skip(which.start);
        self.pages.extend(shapes.map(|(n, shape)| New {
            from: Some((file, n)),
            shape: *shape,
            puts: Vec::new(),
            notes: Vec::new(),
            label: None,
            made: Vec::new(),
            words: Vec::new(),
        }));
    }

    /// Adds all pages of a file.
    pub fn add(&mut self, pdf: &'a Pdf) -> &mut Self {
        self.put_pages(pdf, 0..pdf.shapes.len());
        self
    }

    /// Adds one page of a file, by its number from 0.
    pub fn add_page(&mut self, pdf: &'a Pdf, page: usize) -> Result<&mut Self, Error> {
        if page >= pdf.shapes.len() {
            return Err(Error::NoPage(page));
        }
        self.put_pages(pdf, page..page + 1);
        Ok(self)
    }

    /// Adds an empty page, by its millimetres.
    pub fn add_blank(&mut self, width: f64, height: f64) -> Result<&mut Self, Error> {
        // No program shows more than 200 inches.
        let fine = |n: f64| n.is_finite() && n > 0.0 && n <= 5080.0;
        if !fine(width) || !fine(height) {
            return Err(Error::BadSize);
        }
        self.pages.push(New {
            from: None,
            shape: Shape::blank(width * MM, height * MM),
            puts: Vec::new(),
            notes: Vec::new(),
            label: None,
            made: Vec::new(),
            words: Vec::new(),
        });
        Ok(self)
    }

    /// The pages there are now.
    pub fn pages(&self) -> Vec<Page> {
        let size = |p: &New<'_>| {
            let (width, height) = p.shape.size();
            Page {
                width: width / MM,
                height: height / MM,
            }
        };
        self.pages.iter().map(size).collect()
    }

    pub(crate) fn page(&mut self, page: usize) -> Result<&mut New<'a>, Error> {
        self.pages.get_mut(page).ok_or(Error::NoPage(page))
    }

    /// Takes a page out again, with the links and bookmarks that led to it.
    pub fn remove(&mut self, page: usize) -> Result<&mut Self, Error> {
        self.page(page)?;
        self.pages.remove(page);
        self.marks = without(std::mem::take(&mut self.marks), page);
        for own in &mut self.pages {
            own.notes.retain_mut(|note| match &mut note.kind {
                NoteKind::Link(Target::Page(to)) if *to == page => false,
                NoteKind::Link(Target::Page(to)) => {
                    *to -= usize::from(*to > page);
                    true
                }
                _ => true,
            });
        }
        Ok(self)
    }

    /// Shows a page turned to the right by quarters: 1 is 90 degrees, -1 to the left. What is put on it afterwards stands upright.
    pub fn turn(&mut self, page: usize, quarters: i32) -> Result<&mut Self, Error> {
        let shape = &mut self.page(page)?.shape;
        shape.turn = (i32::from(shape.turn) + quarters.rem_euclid(4)).rem_euclid(4) as u8;
        Ok(self)
    }

    /// Puts something on a page. What was put first lies lowest.
    pub fn stamp(
        &mut self,
        page: usize,
        stamp: Stamp<'a>,
        place: &Place,
    ) -> Result<&mut Self, Error> {
        if let Stamp::Page(pdf, n) = stamp
            && n >= pdf.shapes.len()
        {
            return Err(Error::NoPage(n));
        }
        place.matrix((1.0, 1.0), self.page(page)?.shape.size())?;
        if let Stamp::Page(pdf, _) = stamp {
            self.file(pdf);
        }
        self.page(page)?.puts.push(Put {
            stamp,
            place: *place,
        });
        Ok(self)
    }

    /// Adds a line to the table of contents, for a page: `level` 0 stands by itself, 1 under the last one of 0 that was added, and so on. The lines go by their pages, those under a line with it; before those of the files if they are for the same page.
    pub fn bookmark(
        &mut self,
        title: impl Into<String>,
        page: usize,
        level: usize,
    ) -> Result<&mut Self, Error> {
        self.page(page)?;
        let mark = Mark {
            title: title.into(),
            page,
            kids: Vec::new(),
        };
        under(&mut self.marks, level.min(DEEPEST), mark);
        Ok(self)
    }

    /// What a page is called where people see it, `iv` or `A-3`. Those of the file of [`Builder::edit`] keep what they are called; without any all are called by their numbers from 1.
    pub fn label(&mut self, page: usize, label: impl Into<String>) -> Result<&mut Self, Error> {
        self.page(page)?.label = Some(label.into());
        Ok(self)
    }

    /// Writes the file.
    pub fn save(&self, options: &SaveOptions) -> Result<Vec<u8>, Error> {
        if self.made.is_empty() {
            return self.write(options, None);
        }
        // New fields are written as if they were the form of one more file.
        let none = none()?;
        let mut new = self.clone();
        new.forms.push((new.files.len(), String::new()));
        new.files.push(&none);
        new.write(options, Some(&none))
    }

    fn write(&self, options: &SaveOptions, last: Option<&'a Pdf>) -> Result<Vec<u8>, Error> {
        if self.pages.is_empty() {
            return Err(Error::NoPage(0));
        }
        if self.pages.len() > MOST_PAGES {
            return Err(Error::TooLarge(Limit::Pages));
        }
        let about = options.about.written()?;
        let (locker, lock) = match &options.password {
            Some(p) => {
                let owner = if p.owner.is_empty() {
                    &p.reader
                } else {
                    &p.owner
                };
                let (locker, dict) = Locker::new(&p.reader, owner, p.rights.bits(), p.seed);
                (Some(locker), Some(dict))
            }
            None => (None, None),
        };
        let version: &[u8] = if lock.is_some() { b"2.0" } else { b"1.7" };
        let mut copy = Copier {
            new: self,
            writer: Writer::new(version, locker),
            known: HashMap::new(),
            alike: HashMap::new(),
            waiting: VecDeque::new(),
            pages: Vec::new(),
            first: HashMap::new(),
            tree: 0,
            pictures: HashMap::new(),
            forms: HashMap::new(),
            seen: HashMap::new(),
            dests: HashMap::new(),
            changes: HashMap::new(),
            stale: HashMap::new(),
            screens: HashMap::new(),
            faults: Vec::new(),
            made: HashMap::new(),
            unseen: None,
        };
        if self.goes_on
            && let Some(pdf) = self.files.first()
        {
            let pages: HashSet<usize> = self.pages_of(0).collect();
            let mut changed = changes(pdf, &self.fills, &pages)?;
            // Pages that came back after the form was filled in.
            if !self.fills.is_empty() && !pages.is_subset(&changed.pages) {
                copy.faults = redraw(self, pdf, pages, true, &mut changed)?;
            }
            changed.objects.extend(self.changed.clone());
            copy.changes.insert(0, changed);
        } else if !self.changed.is_empty() {
            let mut changed = Changes::default();
            changed.objects.clone_from(&self.changed);
            copy.changes.insert(0, changed);
        }
        let base = self.files.first().filter(|_| self.goes_on);
        let mut fonts = base.map(|pdf| known(pdf)).unwrap_or_default();
        for (file, prefix) in &self.forms {
            let Some(pdf) = self.files.get(*file) else {
                continue;
            };
            let own = match last.filter(|none| std::ptr::eq(*none, *pdf)) {
                Some(none) => made(self, none, &mut fonts)?,
                None => joined_form(self, (*file, pdf, prefix), &mut fonts)?,
            };
            let faults = own.faults.into_iter();
            copy.faults
                .extend(faults.map(|f| FieldFault { file: *file, ..f }));
            copy.made.extend(own.places);
            copy.changes.insert(*file, own.changes);
        }
        copy.all()?;
        if !copy.faults.is_empty() {
            return Err(Error::BadFields(copy.faults));
        }
        let (root, info) = copy.root(options, about)?;
        copy.rest();
        for pdf in &self.files {
            pdf.file.budget.check()?;
        }
        Ok(copy.writer.finish(root, info, lock))
    }
}

/// Puts a line under the last ones, as deep as asked for or as there are any.
fn under(all: &mut Vec<Mark>, level: usize, mark: Mark) {
    match all.last_mut() {
        Some(last) if level > 0 => under(&mut last.kids, level - 1, mark),
        _ => all.push(mark),
    }
}

/// Lines without those for a page that is no more; those under such a one go up.
fn without(marks: Vec<Mark>, page: usize) -> Vec<Mark> {
    let mut out = Vec::with_capacity(marks.len());
    for mut mark in marks {
        mark.kids = without(mark.kids, page);
        if mark.page == page {
            out.append(&mut mark.kids);
        } else {
            mark.page -= usize::from(mark.page > page);
            out.push(mark);
        }
    }
    out
}

/// Carries objects over from one file to the other, each once.
struct Copier<'b, 'a> {
    new: &'b Builder<'a>,
    writer: Writer,
    /// By file and number there: the number here.
    known: HashMap<(usize, u32), u32>,
    /// Streams that were written, by what is in them.
    alike: HashMap<[u8; 32], u32>,
    waiting: VecDeque<(usize, u32, u32)>,
    /// The numbers of the new pages.
    pages: Vec<u32>,
    /// By page of a file: which new page it is first.
    first: HashMap<(usize, u32), usize>,
    tree: u32,
    pictures: HashMap<usize, u32>,
    /// Pages of files that are put on others.
    forms: HashMap<(usize, usize), u32>,
    /// How little is seen of something, by its thousandths.
    seen: HashMap<u32, u32>,
    /// Where the names in a file lead.
    dests: HashMap<usize, Leads<'a>>,
    /// What is no longer as it was in a file.
    changes: HashMap<usize, Changes<'a>>,
    /// Which files have a form, and whether it asks for its fields to be drawn anew.
    stale: HashMap<usize, Option<bool>>,
    /// The buttons of each file that are only for the screen.
    screens: HashMap<usize, HashSet<u32>>,
    /// Values that are to be seen, and cannot be drawn.
    faults: Vec<FieldFault>,
    /// The places of new fields, by the page each is on.
    made: HashMap<usize, Vec<u32>>,
    /// The typeface of words nobody sees, and its number.
    unseen: Option<(Unseen, Object<'a>)>,
}

impl<'a> Copier<'_, 'a> {
    fn file(&self, file: usize) -> Option<&'a Pdf> {
        self.new.files.get(file).copied()
    }

    /// An object of a file as it is now.
    fn object(&self, file: usize, number: u32) -> Object<'a> {
        let changed = self.changes.get(&file).and_then(|c| c.objects.get(&number));
        match (changed, self.file(file)) {
            (Some(object), _) => object.clone(),
            (None, Some(pdf)) => pdf.file.get(number),
            (None, None) => Object::Null,
        }
    }

    /// Whether something of a file does not come along any more.
    fn is_gone(&self, file: usize, object: &Object<'_>) -> bool {
        let gone = self
            .changes
            .get(&file)
            .map(|c| &c.gone)
            .filter(|g| !g.is_empty());
        gone.is_some_and(|g| object.reference().is_some_and(|n| g.contains(&n)))
    }

    /// Whether it leads those who have a page read aloud to a field that is gone.
    fn is_astray(&self, file: usize, object: &Object<'_>) -> bool {
        object.dict().is_some_and(|d| {
            d.is("Type", "OBJR") && d.get("Obj").is_some_and(|o| self.is_gone(file, o))
        })
    }

    /// Whether a file goes on in the new one.
    fn goes_on(&self, file: usize) -> bool {
        file == 0 && self.new.goes_on
    }

    fn all(&mut self) -> Result<(), Error> {
        let new = self.new;
        self.tree = self.writer.number();
        for (n, page) in new.pages.iter().enumerate() {
            let number = self.writer.number();
            self.pages.push(number);
            if let Some((file, leaf)) = page.from
                && let Some(leaf) = self.file(file).and_then(|f| f.file.leaves.get(leaf))
            {
                self.first.entry((file, leaf.number)).or_insert(n);
            }
        }
        for (n, page) in new.pages.iter().enumerate() {
            let object = self.page(n, page)?;
            let number = self.pages.get(n).copied().unwrap_or(0);
            self.writer.object(number, &Object::Dict(object));
            // What a page needs stands near it.
            self.rest();
        }
        Ok(())
    }

    fn rest(&mut self) {
        while let Some((file, number, new)) = self.waiting.pop_front() {
            let mut object = self.object(file, number);
            if object.dict().is_some_and(|d| d.is("Type", "Catalog"))
                || self.is_astray(file, &object)
            {
                object = Object::Null;
            }
            self.carry(file, &mut object);
            self.write(new, object);
        }
    }

    fn write(&mut self, number: u32, object: Object<'_>) {
        match object {
            Object::Stream(mut dict, data) => {
                dict.remove("Length");
                let plain = dict.get("Filter").is_none() && !dict.is("Type", "Metadata");
                if plain {
                    dict.remove("DecodeParms");
                    self.writer.stream(number, dict, &data);
                } else {
                    self.writer.raw(number, dict, &data);
                }
            }
            other => self.writer.object(number, &other),
        }
    }

    /// Gives every reference in an object its new number.
    fn carry(&mut self, file: usize, object: &mut Object<'a>) {
        match object {
            Object::Ref(n) => *object = self.refer(file, *n).map_or(Object::Null, Object::New),
            Object::List(list) => {
                list.retain(|o| !self.is_astray(file, o));
                list.iter_mut().for_each(|o| self.carry(file, o));
            }
            Object::Dict(dict) | Object::Stream(dict, _) => self.carry_dict(file, dict),
            Object::Null
            | Object::Bool(_)
            | Object::Int(_)
            | Object::Real(_)
            | Object::Num(_)
            | Object::Text(_)
            | Object::Name(_)
            | Object::New(_) => {}
        }
    }

    fn carry_dict(&mut self, file: usize, dict: &mut Dict<'a>) {
        for (name, object) in &mut dict.0 {
            // Its length is counted again.
            if **name != *b"Length" || object.reference().is_none() {
                self.carry(file, object);
            }
        }
    }

    /// The number something has in the new file; none if it does not come along.
    fn refer(&mut self, file: usize, number: u32) -> Option<u32> {
        if let Some(page) = self.first.get(&(file, number)) {
            return self.pages.get(*page).copied();
        }
        if let Some(new) = self.known.get(&(file, number)) {
            return Some(*new);
        }
        let pdf = self.file(file)?;
        // A page that is not in the new file, or the tree they hang in; a field that is gone.
        if pdf.file.tree.contains(&number) || self.is_gone(file, &Object::Ref(number)) {
            return None;
        }
        let new = match self.object(file, number) {
            Object::Null => return None,
            Object::Stream(mut dict, data) => {
                dict.remove("Length");
                if dict.0.iter().any(|(_, o)| o.refers()) {
                    None
                } else {
                    Some(self.once(dict, data))
                }
            }
            _ => None,
        };
        let new = new.unwrap_or_else(|| {
            let new = self.writer.number();
            self.waiting.push_back((file, number, new));
            new
        });
        self.known.insert((file, number), new);
        Some(new)
    }

    /// Writes a stream that names nothing else, unless there is one just like it: the same typeface or picture in several files.
    fn once(&mut self, dict: Dict<'a>, data: Cow<'a, [u8]>) -> u32 {
        let mut head = Vec::new();
        Object::Dict(dict.clone()).write(&mut head);
        let mut hash = Sha256::new();
        hash.update((head.len() as u64).to_le_bytes());
        hash.update(&head);
        hash.update(&data);
        let hash = hash.finalize().into();
        if let Some(new) = self.alike.get(&hash) {
            return *new;
        }
        let new = self.writer.number();
        self.alike.insert(hash, new);
        self.write(new, Object::Stream(dict, data));
        new
    }

    fn page(&mut self, n: usize, page: &New<'a>) -> Result<Dict<'a>, Error> {
        let new = self.new;
        let mut dict = Dict::default();
        let mut content: Vec<Object<'a>> = Vec::new();
        let mut fields = Vec::new();
        let mut state = (0, 0);
        if !page.words.is_empty() {
            let number = self.unseen(page)?;
            fields.push((Matrix::moved(0.0, 0.0), number));
        }
        let puts: Vec<&Put<'a>> = page.puts.iter().filter(|p| p.place.opacity > 0.0).collect();
        if let Some((file, at)) = page.from {
            let pdf = self.file(file).ok_or(Error::NoPage(n))?;
            let leaf = *pdf.file.leaves.get(at).ok_or(Error::NoPage(n))?;
            dict = dict_of(self.object(file, leaf.number));
            for (which, name) in HANDED_DOWN.iter().enumerate() {
                if dict.get(name).is_none_or(|o| *o == Object::Null) {
                    let object = pdf.file.handed(&leaf, which);
                    if object != Object::Null {
                        dict.set(name, object);
                    }
                }
            }
            // The threads of articles go through pages that are not here.
            for name in ["Parent", "B"] {
                dict.remove(name);
            }
            let itself = self.goes_on(file) && self.first.get(&(file, leaf.number)) == Some(&n);
            if !itself {
                for name in ["StructParents", "AA", "PieceInfo", "Metadata"] {
                    dict.remove(name);
                }
                let notes = pdf.file.find(&dict, "Annots");
                dict.remove("Annots");
                let is_first = self.first.get(&(file, leaf.number)) == Some(&n);
                let mut kept = Vec::new();
                let notes = if is_first && new.forms.iter().any(|(f, _)| *f == file) {
                    // Its fields stay fields.
                    let mut all = notes.list().unwrap_or_default().to_vec();
                    let is_place = |o: &mut Object<'a>| {
                        let own = o.reference().map(|n| dict_of(self.object(file, n)));
                        own.is_some_and(|d| d.is("Subtype", "Widget"))
                    };
                    let places: Vec<Object<'a>> = all.extract_if(.., is_place).collect();
                    let places = places.iter().filter_map(Object::reference);
                    kept.extend(places.filter_map(|n| self.refer(file, n)).map(Object::New));
                    Object::List(all)
                } else {
                    notes
                };
                let others = self.notes((file, at), page.shape.turn, &notes, true, &mut fields)?;
                kept.extend(others);
                if !kept.is_empty() {
                    dict.set("Annots", Object::List(kept));
                }
            } else if (!page.notes.is_empty()
                || !page.made.is_empty()
                || self.changes.get(&file).is_some_and(|c| !c.gone.is_empty()))
                && let Object::List(mut notes) = pdf.file.find(&dict, "Annots")
            {
                let flat: Vec<Object<'a>> =
                    notes.extract_if(.., |o| self.is_gone(file, o)).collect();
                for number in flat.iter().filter_map(Object::reference) {
                    let note = dict_of(self.object(file, number));
                    if self.is_seen(file, pdf, Some(number), &note)? {
                        fields.extend(self.look(file, pdf, &note, page.shape.turn));
                    }
                }
                dict.set("Annots", Object::List(notes));
            }
            if let Some(object) = dict.remove("Contents") {
                let is_new = |n| {
                    let changed = self.changes.get(&file);
                    changed.is_some_and(|c| c.objects.contains_key(&n))
                };
                content = if object.reference().is_some_and(is_new) {
                    vec![object]
                } else {
                    contents(pdf, object)
                };
            }
            if !puts.is_empty() || !fields.is_empty() {
                state = joined(pdf, &content).map_or((0, 0), |c| balance(&c));
                let uses = self.open_uses(pdf, &dict);
                dict.set("Resources", uses);
            }
            self.carry_dict(file, &mut dict);
            content.iter_mut().for_each(|o| self.carry(file, o));
        } else {
            dict.set("MediaBox", rect(page.shape.seen));
        }
        let places = self.made.remove(&n).unwrap_or_default();
        if !page.notes.is_empty() || !places.is_empty() {
            let mut all = match dict.remove("Annots") {
                Some(Object::List(all)) => all,
                _ => Vec::new(),
            };
            let last = new.files.len().saturating_sub(1);
            let places = places.into_iter().filter_map(|n| self.refer(last, n));
            all.extend(places.map(Object::New));
            for note in &page.notes {
                let (mut own, look) = written(note, &page.shape, &self.pages)?;
                if let Some(look) = look {
                    let number = self.writer.number();
                    self.write(number, look);
                    let look = Dict::default().with("N", Object::New(number));
                    own.set("AP", Object::Dict(look));
                }
                all.push(Object::New(self.writer.add(&Object::Dict(own))));
            }
            dict.set("Annots", Object::List(all));
        }
        dict.set("Type", Object::name("Page"));
        dict.set("Parent", Object::New(self.tree));
        dict.remove("Rotate");
        if page.shape.turn > 0 {
            dict.set("Rotate", Object::Int(i64::from(page.shape.turn) * 90));
        }
        let (mut before, after) = self.draw(&mut dict, &page.shape, &puts, fields)?;
        if !before.is_empty() || !after.is_empty() {
            let mut end = Vec::new();
            if !content.is_empty() {
                let (open, close) = around_content(state);
                before.extend_from_slice(open.as_bytes());
                end.extend_from_slice(close.as_bytes());
            }
            end.extend_from_slice(&after);
            for (at, bytes) in [(0, before), (content.len() + 1, end)] {
                let number = self.writer.number();
                self.writer.stream(number, Dict::default(), &bytes);
                content.insert(at.min(content.len()), Object::New(number));
            }
        }
        match content.len() {
            0 => {}
            1 => dict.set("Contents", content.pop().unwrap_or_default()),
            _ => dict.set("Contents", Object::List(content)),
        }
        Ok(dict)
    }

    /// Writes the words of a page that nobody sees.
    fn unseen(&mut self, page: &New<'a>) -> Result<u32, Error> {
        let (unseen, font) = match self.unseen.take() {
            Some(known) => known,
            None => {
                let new = self.new;
                let unseen = Unseen::new(new.pages.iter().flat_map(|p| &p.words))?;
                let font = unseen.write(|object| {
                    let number = self.writer.number();
                    self.write(number, object);
                    Object::New(number)
                });
                (unseen, font)
            }
        };
        let fonts = Dict::default().with("Unseen", font.clone());
        let uses = Dict::default().with("Font", Object::Dict(fonts));
        let dict = Dict::default()
            .with("Type", Object::name("XObject"))
            .with("Subtype", Object::name("Form"))
            .with("BBox", rect(page.shape.seen))
            .with("Resources", Object::Dict(uses));
        let number = self.writer.number();
        let content = unseen.draw(&page.words, &page.shape);
        self.writer.stream(number, dict, &content);
        self.unseen = Some((unseen, font));
        Ok(number)
    }

    /// What a page uses, with the lists in it to which something is added.
    fn open_uses(&self, pdf: &'a Pdf, page: &Dict<'a>) -> Object<'a> {
        let mut own = dict_of(pdf.file.find(page, "Resources"));
        for name in ["XObject", "ExtGState"] {
            let there = dict_of(pdf.file.find(&own, name));
            own.set(name, Object::Dict(there));
        }
        Object::Dict(own)
    }

    /// What of the notes on a page comes along: links within the new file and to the web. Fields become what they look like.
    fn notes(
        &mut self,
        (file, page): (usize, usize),
        turn: u8,
        notes: &Object<'a>,
        links: bool,
        fields: &mut Vec<(Matrix, u32)>,
    ) -> Result<Vec<Object<'a>>, Error> {
        let pdf = self.file(file).ok_or(Error::NoPage(page))?;
        let mut kept = Vec::new();
        for object in notes.list().unwrap_or_default() {
            let now = |copy: &Self| match object.reference() {
                Some(number) => dict_of(copy.object(file, number)),
                None => dict_of(object.clone()),
            };
            let mut note = now(self);
            if note.is("Subtype", "Link") {
                if links && self.link(file, pdf, &mut note) {
                    for name in ["P", "StructParent", "AA", "PA"] {
                        note.remove(name);
                    }
                    self.carry_dict(file, &mut note);
                    kept.push(Object::New(self.writer.add(&Object::Dict(note))));
                }
                continue;
            }
            if !self.is_seen(file, pdf, object.reference(), &note)? {
                continue;
            }
            // Of a file that leaves drawing its fields to others there would be nothing to see.
            let drawn = self.changes.get(&file);
            let drawn = drawn.is_some_and(|c| c.pages.contains(&page));
            let form = self.stale.entry(file);
            let form = *form.or_insert_with(|| has_stale_form(&pdf.file));
            if !drawn && form.is_some_and(|stale| needs_look(&pdf.file, stale, &note)) {
                let pages = self.new.seen_of(file);
                let changes = self.changes.entry(file).or_default();
                let faults = redraw(self.new, pdf, pages, false, changes)?;
                let faults = faults.into_iter().map(|f| FieldFault { file, ..f });
                self.faults.extend(faults);
                note = now(self);
            }
            if let Some(field) = self.look(file, pdf, &note, turn) {
                fields.push(field);
            }
        }
        Ok(kept)
    }

    /// Whether a note or a field is to be seen in the new file: not one that is hidden or on no screen, nor a window that pops up, nor a button that is only for the screen.
    fn is_seen(
        &mut self,
        file: usize,
        pdf: &'a Pdf,
        number: Option<u32>,
        note: &Dict<'a>,
    ) -> Result<bool, Error> {
        let flags = pdf.file.find(note, "F").int().unwrap_or(0);
        if flags & HIDDEN != 0 || note.is("Subtype", "Popup") {
            return Ok(false);
        }
        let Some(number) = number.filter(|_| flags & 0b100 == 0 && !self.new.for_screen) else {
            return Ok(true);
        };
        if !note.is("Subtype", "Widget") {
            return Ok(true);
        }
        let screens = match self.screens.entry(file) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(new) => {
                let form = Form::read(pdf)?;
                let all = form.fields.iter().flat_map(|f| {
                    let all = f.widgets.iter();
                    all.filter(|w| w.is_for_screen(f.field.kind))
                        .map(|w| w.number)
                });
                new.insert(all.collect())
            }
        };
        Ok(!screens.contains(&number))
    }

    /// Whether a link still leads somewhere; where it leads is then said without names.
    fn link(&mut self, file: usize, pdf: &'a Pdf, note: &mut Dict<'a>) -> bool {
        let action = dict_of(pdf.file.find(note, "A"));
        if action.is("S", "URI") {
            let mut plain = action;
            plain.remove("Next");
            note.set("A", Object::Dict(plain));
            return true;
        }
        let Some((_, dest)) = self.dest(file, pdf, leads_to(&pdf.file, note)) else {
            return false;
        };
        note.remove("Dest");
        let action = Dict::default()
            .with("S", Object::name("GoTo"))
            .with("D", Object::List(dest));
        note.set("A", Object::Dict(action));
        true
    }

    /// The new page something in a file leads to, and that said for the new file.
    fn dest(
        &mut self,
        file: usize,
        pdf: &'a Pdf,
        dest: Object<'a>,
    ) -> Option<(usize, Vec<Object<'a>>)> {
        let leads = self.dests.entry(file).or_insert_with(|| Leads::new(pdf));
        let mut list = leads.place(dest)?;
        let to = list.first_mut()?;
        let page = *self.first.get(&(file, to.reference()?))?;
        *to = Object::New(self.pages.get(page).copied()?);
        list.truncate(8);
        list.iter_mut()
            .skip(1)
            .for_each(|o| *o = pdf.file.follow(o));
        Some((page, list))
    }

    /// What a note or a field looks like, ready to be drawn on a page that is turned so.
    fn look(
        &mut self,
        file: usize,
        pdf: &'a Pdf,
        note: &Dict<'a>,
        turn: u8,
    ) -> Option<(Matrix, u32)> {
        let looks = dict_of(pdf.file.find(note, "AP"));
        let normal = looks.get("N")?.clone();
        let mut object = normal;
        let first = match object.reference() {
            Some(number) => self.object(file, number),
            None => object.clone(),
        };
        if let Object::Dict(states) = first {
            let Object::Name(state) = pdf.file.find(note, "AS") else {
                return None;
            };
            object = states.0.iter().find(|(n, _)| *n == state)?.1.clone();
        }
        let number = object.reference()?;
        let Object::Stream(form, _) = self.object(file, number) else {
            return None;
        };
        let own = <[f64; 4]>::try_from(numbers(&pdf.file, &form, "BBox")?).ok()?;
        let turned = numbers(&pdf.file, &form, "Matrix").and_then(|m| <[f64; 6]>::try_from(m).ok());
        let to = <[f64; 4]>::try_from(numbers(&pdf.file, note, "Rect")?).ok()?;
        let to = ordered(to);
        let flags = pdf.file.find(note, "F").int().unwrap_or(0);
        let matrix = fitted(turned.map(Matrix), own, to)?.then(upright(flags, turn, to));
        let new = self.refer(file, number)?;
        Some((matrix, new))
    }

    /// Draws what is put on a page: what comes before its own content, and what comes after.
    fn draw(
        &mut self,
        dict: &mut Dict<'a>,
        shape: &Shape,
        puts: &[&Put<'a>],
        fields: Vec<(Matrix, u32)>,
    ) -> Result<(Vec<u8>, Vec<u8>), Error> {
        let (mut behind, mut before) = (String::new(), String::new());
        let mut things = Vec::new();
        let mut states = Vec::new();
        for (matrix, number) in fields {
            before.push_str("q ");
            matrix.write(&mut before);
            before.push_str(&format!("/Put{} Do Q\n", things.len()));
            things.push(number);
        }
        for put in puts {
            let (size, number, own) = match put.stamp {
                Stamp::Picture(picture) => (picture.size, self.picture(picture), picture.upright()),
                Stamp::Page(pdf, n) => {
                    let own = *pdf.shapes.get(n).ok_or(Error::NoPage(n))?;
                    let size = own.size();
                    let unit = Matrix::stretched(1.0 / size.0, 1.0 / size.1);
                    (size, self.form(pdf, n)?, own.outwards().then(unit))
                }
            };
            let to = put.place.matrix(size, shape.size())?;
            let matrix = own.then(to).then(shape.inwards());
            let out = if put.place.behind {
                &mut behind
            } else {
                &mut before
            };
            out.push_str("q ");
            if put.place.opacity < 1.0 {
                let state = self.state(put.place.opacity);
                out.push_str(&format!("/Seen{} gs ", states.len()));
                states.push(state);
            }
            matrix.write(out);
            out.push_str(&format!("/Put{} Do Q\n", things.len()));
            things.push(number);
        }
        if things.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }
        let mut own = match dict.remove("Resources") {
            Some(Object::Dict(own)) => own,
            _ => Dict::default(),
        };
        for (sort, prefix, all) in [("XObject", "Put", things), ("ExtGState", "Seen", states)] {
            if all.is_empty() {
                continue;
            }
            let mut there = dict_of(own.remove(sort).unwrap_or_default());
            // The page may have such names of its own already, from an earlier stamp of ours: ours are made longer.
            let mut longer = String::new();
            while there
                .0
                .iter()
                .any(|(n, _)| n.starts_with(format!("{prefix}{longer}").as_bytes()))
            {
                longer.push('_');
            }
            for out in [&mut behind, &mut before] {
                *out = out.replace(&format!("/{prefix}"), &format!("/{prefix}{longer}"));
            }
            for (n, number) in all.into_iter().enumerate() {
                let name = format!("{prefix}{longer}{n}").into_bytes();
                there.0.push((Cow::Owned(name), Object::New(number)));
            }
            own.set(sort, Object::Dict(there));
        }
        dict.set("Resources", Object::Dict(own));
        Ok((behind.into_bytes(), before.into_bytes()))
    }

    fn state(&mut self, opacity: f64) -> u32 {
        let thousandths = (opacity.clamp(0.0, 1.0) * 1000.0).round() as u32;
        if let Some(number) = self.seen.get(&thousandths) {
            return *number;
        }
        let much = || Object::Num(f64::from(thousandths) / 1000.0);
        let dict = Dict::default().with("ca", much()).with("CA", much());
        let number = self.writer.add(&Object::Dict(dict));
        self.seen.insert(thousandths, number);
        number
    }

    fn picture(&mut self, picture: &Picture) -> u32 {
        let key = std::ptr::from_ref(picture) as usize;
        if let Some(number) = self.pictures.get(&key) {
            return *number;
        }
        let image = |colors: u8, bits: u8| {
            let space = match colors {
                1 => "DeviceGray",
                3 => "DeviceRGB",
                _ => "DeviceCMYK",
            };
            Dict::default()
                .with("Type", Object::name("XObject"))
                .with("Subtype", Object::name("Image"))
                .with("Width", Object::Int(picture.width.into()))
                .with("Height", Object::Int(picture.height.into()))
                .with("ColorSpace", Object::name(space))
                .with("BitsPerComponent", Object::Int(bits.into()))
        };
        let mut dict = image(picture.colors, picture.bits);
        if let Some(mask) = &picture.mask {
            let number = self.writer.number();
            self.writer.stream(number, image(1, 8), mask);
            dict.set("SMask", Object::New(number));
        }
        let number = self.writer.number();
        if picture.jpeg {
            dict.set("Filter", Object::name("DCTDecode"));
            if picture.turned {
                let turned = [1, 0, 1, 0, 1, 0, 1, 0].map(Object::Int).to_vec();
                dict.set("Decode", Object::List(turned));
            }
            self.writer.raw(number, dict, &picture.data);
        } else {
            self.writer.stream(number, dict, &picture.data);
        }
        self.pictures.insert(key, number);
        number
    }

    /// A page as something that can be put on others.
    fn form(&mut self, pdf: &'a Pdf, n: usize) -> Result<u32, Error> {
        let files = &self.new.files;
        let file = files
            .iter()
            .position(|f| std::ptr::eq(*f, pdf))
            .ok_or(Error::NoPage(n))?;
        if let Some(number) = self.forms.get(&(file, n)) {
            return Ok(*number);
        }
        let leaf = *pdf.file.leaves.get(n).ok_or(Error::NoPage(n))?;
        let shape = pdf.shapes.get(n).ok_or(Error::NoPage(n))?;
        let page = dict_of(pdf.file.get(leaf.number));
        let content = page.get("Contents").cloned().unwrap_or_default();
        let mut content = contents(pdf, content);
        // What is written into its fields is seen on it, too.
        let mut fields = Vec::new();
        let notes = pdf.file.find(&page, "Annots");
        self.notes((file, n), shape.turn, &notes, false, &mut fields)?;
        let one = if content.len() == 1 && fields.is_empty() {
            content.pop()
        } else {
            None
        };
        let (mut dict, data) = match one.map(|o| pdf.file.follow(&o)) {
            Some(Object::Stream(own, data)) => {
                let mut dict = Dict::default();
                for name in ["Filter", "DecodeParms"] {
                    let object = pdf.file.find(&own, name);
                    dict.set(name, object);
                }
                (dict, data)
            }
            // Several are put together, for which they have to be unpacked.
            _ => (
                Dict::default(),
                Cow::Owned(joined(pdf, &content).ok_or(Error::Damaged)?),
            ),
        };
        dict.set("Type", Object::name("XObject"));
        dict.set("Subtype", Object::name("Form"));
        dict.set("BBox", rect(shape.seen));
        dict.set("Resources", pdf.file.handed(&leaf, 0));
        let group = Dict::default().with("S", Object::name("Transparency"));
        dict.set(
            "Group",
            page.get("Group").cloned().unwrap_or(Object::Dict(group)),
        );
        let mut data = data;
        if fields.is_empty() {
            self.carry_dict(file, &mut dict);
        } else {
            let uses = self.open_uses(pdf, &dict);
            dict.set("Resources", uses);
            self.carry_dict(file, &mut dict);
            let (_, after) = self.draw(&mut dict, shape, &[], fields)?;
            data = Cow::Owned(within(balance(&data), &data, &after));
        }
        let number = self.writer.number();
        self.write(number, Object::Stream(dict, data));
        self.forms.insert((file, n), number);
        Ok(number)
    }

    /// Writes the tree of pages and what the whole file is.
    fn root(
        &mut self,
        options: &SaveOptions,
        about: Vec<(&'static str, Object<'static>)>,
    ) -> Result<(u32, Option<u32>), Error> {
        let kids = self.pages.iter().map(|n| Object::New(*n)).collect();
        let tree = Dict::default()
            .with("Type", Object::name("Pages"))
            .with("Count", Object::Int(self.pages.len() as i64))
            .with("Kids", Object::List(kids));
        self.writer.object(self.tree, &Object::Dict(tree));
        let base = self.file(0).filter(|_| self.new.goes_on);
        let number = self.writer.number();
        let mut root = Dict::default();
        let mut info = Dict::default();
        if let Some(pdf) = base {
            self.known.insert((0, pdf.file.root), number);
            root = dict_of(self.object(0, pdf.file.root));
            info = pdf
                .file
                .info
                .map(|n| dict_of(self.object(0, n)))
                .unwrap_or_default();
        }
        root.remove("Pages");
        if !about.is_empty() {
            // It says the same once more, and would now say something else.
            root.remove("Metadata");
        }
        if let Some(called) = self.called(base)? {
            root.set("PageLabels", called);
        }
        // What Adobe signed so that its reader fills it in, or somebody so that nobody changes it: both are not so any more.
        root.remove("Perms");
        if let Some(form) = self.changes.get(&0).and_then(|c| c.form.clone()) {
            root.remove("AcroForm");
            if !form.0.is_empty() {
                root.set("AcroForm", Object::Dict(form));
            }
        }
        let marks = self.marks(base.is_some(), options.only_bookmarks);
        if let Some(pdf) = base.filter(|_| marks.is_empty() && !options.only_bookmarks) {
            self.prune(pdf, &mut root);
        }
        if !marks.is_empty() || options.only_bookmarks {
            root.remove("Outlines");
        }
        let form = self.whole_form(&mut root);
        self.carry_dict(0, &mut root);
        if let Some(form) = form {
            root.set("AcroForm", Object::Dict(form));
        }
        self.carry_dict(0, &mut info);
        if !marks.is_empty() {
            let outlines = self.outlines(&marks, None);
            root.set("Outlines", Object::New(outlines));
        }
        root.set("Type", Object::name("Catalog"));
        root.set("Pages", Object::New(self.tree));
        self.writer.object(number, &Object::Dict(root));
        for (name, own) in about {
            info.set(name, own);
        }
        let info = (!info.0.is_empty()).then(|| self.writer.add(&Object::Dict(info)));
        Ok((number, info))
    }

    /// The form of the new file, if it is put together of several.
    fn whole_form(&mut self, root: &mut Dict<'a>) -> Option<Dict<'a>> {
        let new = self.new;
        if new.forms.is_empty() {
            return None;
        }
        let base = match root.remove("AcroForm") {
            Some(Object::Ref(n)) => dict_of(self.object(0, n)),
            Some(form) => dict_of(form),
            None => Dict::default(),
        };
        let others = new.forms.iter().filter_map(|(file, _)| {
            let form = self.changes.get(file)?.form.clone()?;
            Some((*file, form))
        });
        let mut whole = Dict::default();
        let (mut fields, mut order) = (Vec::new(), Vec::new());
        let (mut uses, mut fonts) = (Dict::default(), Dict::default());
        for (file, form) in [(0, base)].into_iter().chain(others.collect::<Vec<_>>()) {
            let find = |dict: &Dict<'a>, name: &str| match dict.get(name) {
                Some(Object::Ref(n)) => self.object(file, *n),
                Some(own) => own.clone(),
                None => Object::Null,
            };
            let mut own_uses = dict_of(find(&form, "DR"));
            let mut own = [
                find(&form, "Fields"),
                find(&form, "CO"),
                find(&own_uses, "Font"),
            ];
            own.iter_mut().for_each(|o| self.carry(file, o));
            let [own_fields, own_order, own_fonts] = own;
            for (all, own) in [(&mut fields, own_fields), (&mut order, own_order)] {
                if let Object::List(own) = own {
                    all.extend(own.into_iter().filter(|o| *o != Object::Null));
                }
            }
            for (name, font) in dict_of(own_fonts).0 {
                if !fonts.0.iter().any(|(n, _)| *n == name) {
                    fonts.0.push((name, font));
                }
            }
            if file == 0 && new.goes_on {
                whole = form;
                own_uses.remove("Font");
                for name in ["Fields", "CO", "DR"] {
                    whole.remove(name);
                }
                self.carry_dict(file, &mut own_uses);
                self.carry_dict(file, &mut whole);
                uses = own_uses;
            }
        }
        if fields.is_empty() {
            return None;
        }
        whole.set("Fields", Object::List(fields));
        if !order.is_empty() {
            whole.set("CO", Object::List(order));
        }
        if !fonts.0.is_empty() {
            uses.set("Font", Object::Dict(fonts));
        }
        whole.set("DR", Object::Dict(uses));
        Some(whole)
    }

    /// What the pages are called, if that is no longer as the first file has it, or if somebody said so.
    fn called(&self, base: Option<&Pdf>) -> Result<Option<Object<'a>>, Error> {
        let all = &self.new.pages;
        let root = base.map(|pdf| dict_of(pdf.file.get(pdf.file.root)));
        let base = base.filter(|_| root.is_some_and(|r| r.get("PageLabels").is_some()));
        let is_new = all.iter().any(|p| p.label.is_some());
        let is_same = || {
            let is_there = |pdf: &Pdf| all.len() == pdf.shapes.len();
            base.is_some_and(is_there)
                && all.iter().enumerate().all(|(n, p)| p.from == Some((0, n)))
        };
        if !is_new && (base.is_none() || is_same()) {
            return Ok(None);
        }
        let own = base.map(Pdf::labels).transpose()?.unwrap_or_default();
        let label = |(n, page): (usize, &New<'_>)| {
            let from = page.from.filter(|(file, _)| *file == 0);
            let own = from.and_then(|(_, page)| own.get(page));
            let label = page.label.as_ref().or(own).cloned();
            label.unwrap_or_else(|| (n + 1).to_string())
        };
        let own: Vec<String> = all.iter().enumerate().map(label).collect();
        Ok(Some(labels(&own)))
    }

    /// The table of contents, put together of those of all files; nothing if that of the first file stays as it is.
    fn marks(&mut self, goes_on: bool, only: bool) -> Vec<Mark> {
        let mut all = self.new.marks.clone();
        if only {
            all.sort_by_key(|m| m.page);
            return all;
        }
        let mut own = 0;
        for file in 0..self.new.files.len() {
            let Some(pdf) = self.file(file) else { continue };
            let root = dict_of(pdf.file.get(pdf.file.root));
            let first = dict_of(pdf.file.find(&root, "Outlines"));
            let mut seen = HashSet::new();
            let marks = self.lines(file, pdf, &first, &mut seen, 0);
            if file == 0 {
                own = marks.len();
            }
            all.extend(marks);
        }
        if goes_on && all.len() == own {
            return Vec::new();
        }
        all.sort_by_key(|m| m.page);
        all
    }

    /// The lines under one; of one whose page is not here, those under it.
    fn lines(
        &mut self,
        file: usize,
        pdf: &'a Pdf,
        above: &Dict<'a>,
        seen: &mut HashSet<u32>,
        deep: usize,
    ) -> Vec<Mark> {
        let mut all = Vec::new();
        let mut next = above.get("First").and_then(Object::reference);
        while let Some(number) = next.filter(|n| deep < 32 && seen.insert(*n)) {
            let line = dict_of(pdf.file.get(number));
            next = line.get("Next").and_then(Object::reference);
            let kids = self.lines(file, pdf, &line, seen, deep + 1);
            match self.dest(file, pdf, leads_to(&pdf.file, &line)) {
                Some((page, _)) => {
                    let title = pdf.file.find(&line, "Title");
                    all.push(Mark {
                        title: title.text().map(words).unwrap_or_default(),
                        page,
                        kids,
                    });
                }
                None => all.extend(kids),
            }
        }
        all
    }

    /// Takes the lines out of the table of contents whose pages are not there any more. All others stay as they are.
    fn prune(&mut self, pdf: &'a Pdf, root: &mut Dict<'a>) {
        let pages: HashSet<usize> = self.new.pages_of(0).collect();
        let whole = pages.len() == pdf.shapes.len();
        let Some(top) = root.get("Outlines").and_then(Object::reference) else {
            return;
        };
        if whole {
            return;
        }
        let first = dict_of(pdf.file.get(top));
        let lines = self.living(pdf, &first, &mut HashSet::new(), 0);
        if lines.is_empty() {
            root.remove("Outlines");
        } else {
            self.bind(top, first, lines);
        }
    }

    /// The lines under one that still lead somewhere, or never did; of one whose page is gone, those under it.
    fn living(
        &mut self,
        pdf: &'a Pdf,
        above: &Dict<'a>,
        seen: &mut HashSet<u32>,
        deep: usize,
    ) -> Vec<Line<'a>> {
        let mut all = Vec::new();
        let mut next = above.get("First").and_then(Object::reference);
        while let Some(number) = next.filter(|n| deep < 32 && seen.insert(*n)) {
            let dict = dict_of(pdf.file.get(number));
            next = dict.get("Next").and_then(Object::reference);
            let under = self.living(pdf, &dict, seen, deep + 1);
            let dest = leads_to(&pdf.file, &dict);
            if dest == Object::Null || self.dest(0, pdf, dest).is_some() {
                all.push(Line {
                    number,
                    dict,
                    under,
                });
            } else {
                all.extend(under);
            }
        }
        all
    }

    /// Hangs lines under one: gives how many are seen when it is open.
    fn bind(&mut self, above: u32, dict: Dict<'a>, lines: Vec<Line<'a>>) -> i64 {
        let mut dict = dict;
        let numbers: Vec<u32> = lines.iter().map(|l| l.number).collect();
        let mut count = lines.len() as i64;
        for (n, line) in lines.into_iter().enumerate() {
            let mut own = line.dict;
            own.set("Parent", Object::Ref(above));
            let beside = |n: Option<usize>| n.and_then(|n| numbers.get(n)).copied();
            for (name, to) in [
                ("Prev", beside(n.checked_sub(1))),
                ("Next", beside(Some(n + 1))),
            ] {
                own.remove(name);
                if let Some(to) = to {
                    own.set(name, Object::Ref(to));
                }
            }
            let is_open = own.get("Count").and_then(Object::int).unwrap_or(0) > 0;
            let under = self.bind(line.number, own, line.under);
            count += if is_open { under } else { 0 };
        }
        for name in ["First", "Last"] {
            dict.remove(name);
        }
        let is_closed = dict.remove("Count").and_then(|o| o.int()).unwrap_or(0) < 0;
        if let (Some(first), Some(last)) = (numbers.first(), numbers.last()) {
            dict.set("First", Object::Ref(*first));
            dict.set("Last", Object::Ref(*last));
            dict.set("Count", Object::Int(if is_closed { -count } else { count }));
        }
        let changes = self.changes.entry(0).or_default();
        changes.objects.insert(above, Object::Dict(dict));
        count
    }

    /// Writes lines under one another: gives the number of what holds them.
    fn outlines(&mut self, marks: &[Mark], line: Option<(u32, Dict<'static>)>) -> u32 {
        let top = line.is_none();
        let (number, mut dict) = line.unwrap_or_else(|| (self.writer.number(), Dict::default()));
        let numbers: Vec<u32> = marks.iter().map(|_| self.writer.number()).collect();
        let count = marks.len() as i64;
        for (n, mark) in marks.iter().enumerate() {
            let page = self.pages.get(mark.page).copied().unwrap_or(0);
            let dest = vec![Object::New(page), Object::name("Fit")];
            let mut own = Dict::default()
                .with("Title", said(&mark.title))
                .with("Parent", Object::New(number))
                .with("Dest", Object::List(dest));
            if let Some(before) = n.checked_sub(1).and_then(|n| numbers.get(n)) {
                own.set("Prev", Object::New(*before));
            }
            if let Some(after) = numbers.get(n + 1) {
                own.set("Next", Object::New(*after));
            }
            let itself = numbers.get(n).copied().unwrap_or(0);
            self.outlines(&mark.kids, Some((itself, own)));
        }
        if let (Some(first), Some(last)) = (numbers.first(), numbers.last()) {
            dict.set("First", Object::New(*first));
            dict.set("Last", Object::New(*last));
            // Shown closed: people open what they look for.
            dict.set("Count", Object::Int(if top { count } else { -count }));
        }
        self.writer.object(number, &Object::Dict(dict));
        number
    }
}

/// What has to stand before and after a content so that nothing it leaves open or closes changes what is drawn next.
pub(crate) fn around_content((open, lacking): (usize, usize)) -> (String, String) {
    (
        "q ".repeat(lacking + 1),
        format!("\n{}", "Q ".repeat(open + 1)),
    )
}

/// A content with more after it.
fn within(state: (usize, usize), content: &[u8], after: &[u8]) -> Vec<u8> {
    let (open, close) = around_content(state);
    [open.as_bytes(), content, close.as_bytes(), after].concat()
}

/// A line of a table of contents as its file has it.
struct Line<'a> {
    number: u32,
    dict: Dict<'a>,
    under: Vec<Line<'a>>,
}

/// The streams of what is on a page.
pub(crate) fn contents<'a>(pdf: &'a Pdf, object: Object<'a>) -> Vec<Object<'a>> {
    let mut all = match pdf.file.follow(&object) {
        Object::List(all) => all,
        Object::Stream(..) => vec![object],
        _ => Vec::new(),
    };
    all.retain(|o| matches!(pdf.file.follow(o), Object::Stream(..)));
    all
}

/// What is on a page, unpacked and in one; none if there is too much of it, or it is packed in some old way.
pub(crate) fn joined(pdf: &Pdf, content: &[Object<'_>]) -> Option<Vec<u8>> {
    let budget = Budget::new(256 << 20);
    let mut all = Vec::new();
    for object in content {
        if let Object::Stream(dict, data) = pdf.file.follow(object) {
            all.extend_from_slice(&unpack(&dict, &data, &budget).ok()??);
            all.push(b'\n');
        }
    }
    Some(all)
}
