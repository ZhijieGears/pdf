//! Makes a file of the pages of others.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::about::About;
use crate::attached::Attached;
use crate::copy::Copier;
use crate::crypt::Locker;
use crate::error::{Error, FieldFault, Limit};
use crate::fill::{Changes, Fill, changes, redraw};
use crate::forms::{Made, MadePlace, joined as joined_form, known, made, none};
use crate::notes::{Note, NoteKind, Target};
#[cfg(feature = "read")]
use crate::object::Dict;
use crate::object::Object;
use crate::outline::{DEEPEST, Mark, under, without};
use crate::page::{Area, MM, Place, Shape};
use crate::pdf::{Page, Pdf, Rights};
use crate::picture::Picture;
use crate::scanned::ScannedWord;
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

impl Stamp<'_> {
    /// How wide and high it is by itself, in points; none if there is no such page.
    pub(crate) fn size(&self) -> Option<(f64, f64)> {
        match self {
            Self::Picture(picture) => Some(picture.size),
            Self::Page(pdf, n) => pdf.shapes.get(*n).map(Shape::size),
        }
    }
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
    /// Writes a file that somebody signed anew, too. Its signatures would no longer be good, so they are not in the new one: their fields can be signed again, and what is seen of them on the page stays. [`Builder::append`] leaves them as they are.
    pub signed: bool,
    /// Leaves the lines of the files out of the table of contents: only those of [`Builder::bookmark`] are in it.
    pub only_bookmarks: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Put<'a> {
    pub stamp: Stamp<'a>,
    pub place: Place,
}

/// A page of the new file.
#[derive(Clone, Debug)]
pub(crate) struct New<'a> {
    /// Which file, and which page of it; none for an empty one.
    pub from: Option<(usize, usize)>,
    pub shape: Shape,
    pub puts: Vec<Put<'a>>,
    pub notes: Vec<Note>,
    /// What it is called where people see it.
    pub label: Option<String>,
    /// The places of new fields on it.
    pub made: Vec<MadePlace>,
    /// Words nobody sees.
    pub words: Vec<ScannedWord>,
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
    pub(crate) pages: Vec<New<'a>>,
    pub(crate) marks: Vec<Mark>,
    pub(crate) attached: Vec<Attached>,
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

/// No program shows more than 200 inches, in millimetres.
const LARGEST: f64 = 5080.0;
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
    pub(crate) fn seen_of(&self, file: usize) -> HashSet<usize> {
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
        let fine = |n: f64| n.is_finite() && n > 0.0 && n <= LARGEST;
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

    /// Shows only a part of a page, or more than there was: an area that goes beyond an edge gives it an empty margin there. What is put on the page is placed by what is shown in the end, so do this first. What is no longer shown is still in the file: [`Pdf::black_out`] takes it out.
    pub fn crop(&mut self, area: &Area) -> Result<&mut Self, Error> {
        let shape = &mut self.page(area.page)?.shape;
        let (width, height) = shape.size();
        let all = [area.left, area.top, area.width, area.height];
        let [left, top, wide, high] = all.map(|n| n * MM);
        let fine = |n: f64| n.is_finite() && n > 0.0 && n <= LARGEST * MM;
        // What shows nothing of the page is a mistake.
        let is_on = left < width && top < height && left + wide > 0.0 && top + high > 0.0;
        if !fine(wide) || !fine(high) || !is_on {
            return Err(Error::BadSize);
        }
        let inwards = shape.inwards();
        let (a, b) = inwards.point(left, height - top - high);
        let (c, d) = inwards.point(left + wide, height - top);
        shape.seen = [a.min(c), b.min(d), a.max(c), b.max(d)];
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
        under(&mut self.marks, level.min(DEEPEST - 1), mark);
        Ok(self)
    }

    /// What a page is called where people see it, `iv` or `A-3`. Those of the file of [`Builder::edit`] keep what they are called; without any all are called by their numbers from 1.
    pub fn label(&mut self, page: usize, label: impl Into<String>) -> Result<&mut Self, Error> {
        self.page(page)?.label = Some(label.into());
        Ok(self)
    }

    /// Writes the file.
    pub fn save(&self, options: &SaveOptions) -> Result<Vec<u8>, Error> {
        let base = self.files.first().filter(|_| self.goes_on);
        // Whoever filled something in has looked already.
        let known = self.fills.first().map(|f| f.signed);
        if !options.signed && base.is_some_and(|pdf| known.unwrap_or_else(|| pdf.is_signed())) {
            return Err(Error::Signed);
        }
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
        let mut copy = Copier::new(self, Writer::new(version, locker));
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
            if options.signed {
                changed.unsign(pdf)?;
            }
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
