//! Files inside a file.

use std::borrow::Cow;

use crate::build::Builder;
use crate::copy::Copier;
use crate::error::Error;
use crate::file::File;
use crate::filter::{Budget, unpack};
use crate::object::{Dict, Object};
use crate::pdf::{Pdf, Size, dict_of, names, said, words};

/// A file inside a PDF: the XML of an electronic invoice, say.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Attachment {
    /// Its name.
    pub name: String,
    /// What the file says it is, `text/xml`; empty if it does not.
    pub media_type: String,
    /// What it is, for people; may be empty.
    pub description: String,
    /// What it is to the pages. Electronic invoices have to say it.
    pub relation: Relation,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

/// What a file inside a PDF is to its pages.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Relation {
    /// Nothing is said.
    #[default]
    Unsaid,
    /// The pages were made from it.
    Source,
    /// What the pages show, as data: of a table or a chart, say.
    Data,
    /// The same as the pages, in another form: the XML of an electronic invoice, mostly.
    Alternative,
    /// More than the pages say.
    Supplement,
    /// Something else, by the name PDF has for it: `Schema`, `FormData`.
    Other(String),
}

impl Relation {
    fn name(&self) -> &str {
        match self {
            Self::Unsaid => "Unspecified",
            Self::Source => "Source",
            Self::Data => "Data",
            Self::Alternative => "Alternative",
            Self::Supplement => "Supplement",
            Self::Other(name) => name,
        }
    }

    fn of(said: &Object<'_>) -> Self {
        let Object::Name(name) = said else {
            return Self::Unsaid;
        };
        let known = [
            Self::Unsaid,
            Self::Source,
            Self::Data,
            Self::Alternative,
            Self::Supplement,
        ];
        let own = known.into_iter().find(|r| r.name().as_bytes() == &**name);
        own.unwrap_or_else(|| Self::Other(String::from_utf8_lossy(name).into_owned()))
    }
}

impl std::fmt::Debug for Attachment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Attachment")
            .field("name", &self.name)
            .field("media_type", &self.media_type)
            .field("description", &self.description)
            .field("relation", &self.relation)
            .field("bytes", &Size(self.bytes.len()))
            .finish()
    }
}

/// What a file says of one that is in it: its name, and the file; none if it is not in there.
fn entry<'a>(file: &'a File, object: &Object<'a>) -> Option<(String, Dict<'a>, Cow<'a, [u8]>)> {
    let said = file.follow(object).into_dict()?;
    let inside = file.find(&said, "EF").into_dict()?;
    let of = |dict: &Dict<'a>| ["UF", "F"].map(|n| file.find(dict, n));
    let there = of(&inside).into_iter().find(|o| *o != Object::Null);
    let Some(Object::Stream(dict, data)) = there else {
        return None;
    };
    let name = of(&said).iter().find_map(|o| o.text().map(words));
    Some((name.unwrap_or_default(), dict, data))
}

impl Pdf {
    /// The files in it.
    pub fn attachments(&self) -> Result<Vec<Attachment>, Error> {
        let mut all = Vec::new();
        let budget = Budget::new(self.file.unpacked);
        for (_, object) in names(&self.file, "EmbeddedFiles") {
            let Some((name, dict, data)) = entry(&self.file, &object) else {
                continue;
            };
            let said = dict_of(self.file.follow(&object));
            let sort = self.file.find(&dict, "Subtype");
            let description = self.file.find(&said, "Desc");
            let Some(bytes) = unpack(&dict, &data, &budget)? else {
                return Err(Error::Damaged);
            };
            all.push(Attachment {
                name,
                media_type: match sort {
                    Object::Name(n) => String::from_utf8_lossy(&n).into_owned(),
                    _ => String::new(),
                },
                description: description.text().map(words).unwrap_or_default(),
                relation: Relation::of(&self.file.find(&said, "AFRelationship")),
                bytes,
            });
        }
        self.file.budget.check()?;
        Ok(all)
    }
}

/// A file that is put in, or taken out by its name.
#[derive(Clone, Debug)]
pub(crate) enum Attached {
    In(Attachment),
    Out(String),
}

impl Builder<'_> {
    /// Puts a file in, in place of one of the same name. Only those of the file of [`Builder::edit`] are there by themselves: of a file that is joined to it, [`Pdf::attachments`] gives them.
    pub fn attach(&mut self, attachment: Attachment) -> &mut Self {
        self.attached.push(Attached::In(attachment));
        self
    }

    /// Takes a file out, by its name.
    pub fn detach(&mut self, name: &str) -> Result<&mut Self, Error> {
        let last = self.attached.iter().rev().find_map(|a| match a {
            Attached::In(own) if own.name == name => Some(true),
            Attached::Out(own) if own == name => Some(false),
            _ => None,
        });
        let base = self.files.first().filter(|_| self.goes_on);
        let is_there = last.unwrap_or_else(|| {
            base.is_some_and(|pdf| {
                let all = names(&pdf.file, "EmbeddedFiles");
                all.iter()
                    .any(|(_, o)| entry(&pdf.file, o).is_some_and(|(own, ..)| own == name))
            })
        });
        if !is_there {
            return Err(Error::NoAttachment(name.to_owned()));
        }
        self.attached.push(Attached::Out(name.to_owned()));
        Ok(self)
    }
}

impl<'a> Copier<'_, 'a> {
    /// Writes the files that are put in, and leaves those out that are taken out.
    pub fn attached(&mut self, base: Option<&'a Pdf>, root: &mut Dict<'a>) {
        let new = self.new;
        if new.attached.is_empty() {
            return;
        }
        let mut all: Vec<(Vec<u8>, Object<'a>)> = Vec::new();
        let mut gone = Vec::new();
        let mut lists = Dict::default();
        // Those that belong to the whole, once more.
        let mut whole = Vec::new();
        if let Some(pdf) = base {
            lists = dict_of(pdf.file.find(root, "Names"));
            let is_touched = |object: &Object<'a>| {
                entry(&pdf.file, object).is_some_and(|(name, ..)| {
                    new.attached.iter().any(|a| match a {
                        Attached::In(own) => own.name == name,
                        Attached::Out(own) => *own == name,
                    })
                })
            };
            for (key, object) in names(&pdf.file, "EmbeddedFiles") {
                if is_touched(&object) {
                    gone.extend(object.reference());
                } else {
                    all.push((key, object));
                }
            }
            if let Object::List(mut own) = pdf.file.find(root, "AF") {
                own.retain(|o| o.reference().is_none_or(|n| !gone.contains(&n)));
                whole = own;
            }
        }
        for (n, one) in new.attached.iter().enumerate() {
            let Attached::In(own) = one else { continue };
            let later = new.attached.iter().skip(n + 1);
            let is_last = later.into_iter().all(|a| match a {
                Attached::In(a) => a.name != own.name,
                Attached::Out(name) => *name != own.name,
            });
            if is_last {
                let object = self.attachment(own);
                if own.relation != Relation::Unsaid {
                    whole.push(object.clone());
                }
                all.push((key(&all, &own.name), object));
            }
        }
        all.sort_by(|a, b| a.0.cmp(&b.0));
        root.remove("AF");
        if !whole.is_empty() {
            root.set("AF", Object::List(whole));
        }
        lists.remove("EmbeddedFiles");
        if !all.is_empty() {
            let pairs = all
                .into_iter()
                .flat_map(|(key, object)| [Object::Text(key.into()), object]);
            let tree = Dict::default().with("Names", Object::List(pairs.collect()));
            lists.set("EmbeddedFiles", Object::Dict(tree));
        }
        root.remove("Names");
        if !lists.0.is_empty() {
            root.set("Names", Object::Dict(lists));
        }
    }

    fn attachment(&mut self, own: &Attachment) -> Object<'a> {
        let size = Dict::default().with("Size", Object::Int(own.bytes.len() as i64));
        let mut dict = Dict::default()
            .with("Type", Object::name("EmbeddedFile"))
            .with("Params", Object::Dict(size));
        if !own.media_type.is_empty() {
            let sort = own.media_type.clone().into_bytes();
            dict.set("Subtype", Object::Name(sort.into()));
        }
        let file = self.writer.number();
        self.writer.stream(file, dict, &own.bytes);
        let both =
            |object: Object<'a>| Dict::default().with("F", object.clone()).with("UF", object);
        let mut entry = both(said(&own.name)).with("Type", Object::name("Filespec"));
        entry.set("EF", Object::Dict(both(Object::New(file))));
        if !own.description.is_empty() {
            entry.set("Desc", said(&own.description));
        }
        if own.relation != Relation::Unsaid {
            let name = own.relation.name().as_bytes().to_vec();
            entry.set("AFRelationship", Object::Name(name.into()));
        }
        Object::New(self.writer.add(&Object::Dict(entry)))
    }
}

/// What a file is found by: its name, or a longer one if another file has that.
fn key(all: &[(Vec<u8>, Object<'_>)], name: &str) -> Vec<u8> {
    let own = said(name).text().unwrap_or_default().to_vec();
    let mut key = own.clone();
    let mut count = 1;
    while all.iter().any(|(k, _)| *k == key) {
        count += 1;
        key = [&own[..], format!("_{count}").as_bytes()].concat();
    }
    key
}
