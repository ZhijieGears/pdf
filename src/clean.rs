//! What a file holds that people do not see on its pages; and a file without it.

use std::collections::{BTreeSet, HashSet};

use kurbo::Rect;

use crate::build::{Builder, SaveOptions};
use crate::error::Error;
use crate::object::{Dict, Object};
use crate::ops::Ops;
use crate::pdf::{Pdf, dict_of, names, words};
use crate::reader::ReadOptions;
use crate::sheets::{Engine, Paper};
use crate::sweep::{Swept, sweep};

/// What to take out of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CleanOptions {
    /// What it says of itself: its title and author, when and with what it was made, small pictures of its pages, and what programs keep in it for themselves.
    pub about: bool,
    /// Files in it.
    pub attachments: bool,
    /// Whatever does something: scripts, those of its fields too, starting programs, opening other files, sending what was filled in, sound and film.
    pub actions: bool,
    /// Layers that are not shown, with all on them.
    pub layers: bool,
    /// Letters nobody sees: drawn as nothing, or beyond the edges of the page. Those over a scanned page are such: it can no longer be searched then.
    pub hidden: bool,
    /// Notes, highlights, drawings on it, stamps: all that somebody put on the pages, but for links and fields.
    pub notes: bool,
    /// Links to the web. Those within the file stay.
    pub links: bool,
    /// Changes a file that is signed, too: its signatures are no longer good then.
    pub signed: bool,
    /// How much of each page to read.
    pub read: ReadOptions,
}

impl Default for CleanOptions {
    /// Everything but what people see or may need: letters nobody sees, notes and links stay.
    fn default() -> Self {
        Self {
            about: true,
            attachments: true,
            actions: true,
            layers: true,
            hidden: false,
            notes: false,
            links: false,
            signed: false,
            read: ReadOptions::default(),
        }
    }
}

/// What people do not see of a file, or not at once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unseen {
    /// What it says of itself, by the names PDF has for it: `Title`, `Author`, `Producer`, `CreationDate`. `XMP` is the same once more, as XML. What programs wrote where PDF has no place for it is here too, by the names they gave it.
    pub about: Vec<(String, String)>,
    /// The names of the files in it.
    pub attachments: Vec<String>,
    /// What it does, by the names PDF has for it, each once: `JavaScript`, `Launch`, `SubmitForm`, `GoToR`. `XFA` is a form that is there once more, with scripts of its own.
    pub actions: Vec<String>,
    /// The names of the layers that are not shown.
    pub layers: Vec<String>,
    /// Pages, from 0, with letters nobody sees.
    pub hidden: Vec<usize>,
    /// How many notes are on its pages.
    pub notes: usize,
    /// Where its links to the web go, each once.
    pub links: Vec<String>,
}

/// What only leads somewhere, or shows something else on the screen.
const HARMLESS: [&str; 8] = [
    "GoTo",
    "URI",
    "Named",
    "Thread",
    "Hide",
    "SetOCGState",
    "ResetForm",
    "Trans",
];
/// Notes that play something.
const PLAYS: [&str; 5] = ["Movie", "Sound", "Screen", "RichMedia", "3D"];

impl Pdf {
    /// Tells what the file holds that people do not see on its pages.
    pub fn unseen(&self, options: &ReadOptions) -> Result<Unseen, Error> {
        let pdf = self.plain()?;
        let all = CleanOptions {
            hidden: true,
            notes: true,
            links: true,
            read: *options,
            ..CleanOptions::default()
        };
        Ok(Cleaner::new(&pdf, &all).look()?.unseen)
    }

    /// Takes out what people do not see, as a new file without a password; with it goes what nothing leads to, and earlier versions of the file. Tells what went.
    ///
    /// One that is signed is an error unless that is allowed.
    pub fn clean(&self, options: &CleanOptions) -> Result<(Vec<u8>, Unseen), Error> {
        if self.is_signed() && !options.signed {
            return Err(Error::Signed);
        }
        let pdf = self.plain()?;
        let mut cleaner = Cleaner::new(&pdf, options).look()?;
        cleaner.sweep()?;
        let mut new = Builder::edit(&pdf);
        new.changed = std::mem::take(&mut cleaner.own.changed);
        Ok((
            new.save(&SaveOptions {
                signed: true,
                ..SaveOptions::default()
            })?,
            cleaner.unseen,
        ))
    }
}

struct Cleaner<'p, 'o> {
    own: Engine<'p>,
    options: &'o CleanOptions,
    unseen: Unseen,
    removed: HashSet<u32>,
    /// Layers that are not shown.
    off: HashSet<u32>,
}

impl<'p, 'o> Cleaner<'p, 'o> {
    fn new(pdf: &'p Pdf, options: &'o CleanOptions) -> Self {
        Self {
            own: Engine::new(pdf, options.read),
            options,
            unseen: Unseen::default(),
            removed: HashSet::new(),
            off: HashSet::new(),
        }
    }

    /// Finds what is to go, and takes it off the pages.
    fn look(mut self) -> Result<Self, Error> {
        let pdf = self.own.pdf;
        let root = dict_of(pdf.file.get(pdf.file.root));
        if self.options.about {
            let info = pdf
                .file
                .info
                .map(|n| dict_of(pdf.file.get(n)))
                .unwrap_or_default();
            for (name, value) in &info.0 {
                let Some(value) = plain(&pdf.file.follow(value)) else {
                    continue;
                };
                let name = String::from_utf8_lossy(name).into_owned();
                self.unseen.about.push((name, value));
            }
            // What programs wrote where it does not belong, and nobody looks.
            for (name, value) in root.0.iter().filter(|(name, _)| !is_known(name)) {
                let name = String::from_utf8_lossy(name).into_owned();
                let value = pdf.file.follow(value);
                let mut all = Vec::new();
                if let Object::Dict(dict) = &value {
                    for (own, value) in &dict.0 {
                        let own = String::from_utf8_lossy(own).into_owned();
                        all.extend(plain(&pdf.file.follow(value)).map(|v| (own, v)));
                    }
                }
                if all.is_empty() {
                    all.push((name, plain(&value).unwrap_or_default()));
                }
                self.unseen.about.extend(all);
            }
            if let Object::Stream(dict, data) = pdf.file.find(&root, "Metadata") {
                let budget = crate::filter::Budget::new(self.own.read.unpacked);
                let text = crate::filter::unpack(&dict, &data, &budget)?.unwrap_or_default();
                let text = String::from_utf8_lossy(&text).trim().to_owned();
                self.unseen.about.push(("XMP".to_owned(), text));
            }
        }
        if self.options.attachments {
            for (name, file) in names(&pdf.file, "EmbeddedFiles") {
                let said = dict_of(pdf.file.follow(&file));
                let own = ["UF", "F"]
                    .iter()
                    .find_map(|n| pdf.file.find(&said, n).text().map(words));
                self.unseen
                    .attachments
                    .push(own.unwrap_or_else(|| words(&name)));
            }
        }
        if self.options.layers {
            self.layers(&root);
        }
        for page in 0..pdf.shapes.len() {
            self.notes(page);
            if self.options.hidden || !self.off.is_empty() {
                self.page(page)?;
            }
        }
        self.actions(&root);
        Ok(self)
    }

    /// Finds the layers that are not shown when the file is opened.
    fn layers(&mut self, root: &Dict<'p>) {
        let file = &self.own.pdf.file;
        let all = dict_of(file.find(root, "OCProperties"));
        let first = dict_of(file.find(&all, "D"));
        let list = |dict: &Dict<'p>, name: &str| -> Vec<u32> {
            let all = file.find(dict, name);
            let all = all.list().unwrap_or_default();
            all.iter().filter_map(Object::reference).collect()
        };
        if first.is("BaseState", "OFF") {
            self.off.extend(list(&all, "OCGs"));
            for on in list(&first, "ON") {
                self.off.remove(&on);
            }
        }
        self.off.extend(list(&first, "OFF"));
        for layer in list(&all, "OCGs") {
            if self.off.contains(&layer) {
                let name = file.find(&dict_of(file.get(layer)), "Name");
                self.unseen
                    .layers
                    .push(name.text().map(words).unwrap_or_default());
            }
        }
        self.removed.extend(&self.off);
    }

    /// Whether something that says so is not shown: it is on a layer, or on several by some rule.
    fn is_off(&self, layer: &Object<'p>, deep: usize) -> bool {
        let file = &self.own.pdf.file;
        if let Some(n) = layer.reference()
            && self.off.contains(&n)
        {
            return true;
        }
        let dict = match file.follow(layer) {
            Object::Dict(dict) => dict,
            // A rule: And, Or or Not, and what for.
            Object::List(all) if deep < 20 => {
                let Some((how, of)) = all.split_first() else {
                    return false;
                };
                let mut each = of.iter().map(|o| !self.is_off(o, deep + 1));
                let shown = match file.follow(how) {
                    how if how.is_name("And") => each.all(|on| on),
                    how if how.is_name("Or") => each.any(|on| on),
                    how if how.is_name("Not") => !each.next().unwrap_or(false),
                    _ => true,
                };
                return !shown;
            }
            _ => return false,
        };
        if !dict.is("Type", "OCMD") {
            return false;
        }
        let rule = file.find(&dict, "VE");
        if rule != Object::Null {
            return self.is_off(&rule, deep + 1);
        }
        let of = match dict.get("OCGs") {
            Some(Object::Ref(n)) => match file.get(*n) {
                Object::List(all) => all,
                _ => vec![Object::Ref(*n)],
            },
            Some(Object::List(all)) => all.clone(),
            _ => return false,
        };
        let on = |o: &Object<'p>| o.reference().is_none_or(|n| !self.off.contains(&n));
        let how = file.find(&dict, "P");
        if of.is_empty() {
            false
        } else if how.is_name("AllOn") {
            !of.iter().all(on)
        } else if how.is_name("AnyOff") {
            of.iter().all(on)
        } else if how.is_name("AllOff") {
            of.iter().any(on)
        } else {
            !of.iter().any(on)
        }
    }

    /// Finds what of the notes on a page goes.
    fn notes(&mut self, page: usize) {
        let file = &self.own.pdf.file;
        let Some(leaf) = file.leaves.get(page) else {
            return;
        };
        let mut dict = dict_of(match self.own.changed.get(&leaf.number) {
            Some(object) => object.clone(),
            None => file.get(leaf.number),
        });
        let Object::List(notes) = file.find(&dict, "Annots") else {
            return;
        };
        let before = notes.len();
        let mut links = BTreeSet::new();
        let mut kept = Vec::new();
        for note in notes {
            let own = dict_of(file.follow(&note));
            let action = dict_of(file.find(&own, "A"));
            let sort = file.find(&own, "Subtype");
            let is = |name: &str| sort.is_name(name);
            let plays = PLAYS.iter().find(|n| is(n));
            let on_web = is("Link") && action.is("S", "URI");
            let goes = if own.get("OC").is_some_and(|o| self.is_off(o, 0)) {
                true
            } else if on_web {
                if self.options.links {
                    links.insert(
                        file.find(&action, "URI")
                            .text()
                            .map(words)
                            .unwrap_or_default(),
                    );
                }
                self.options.links
            } else if let Some(sort) = plays.filter(|_| self.options.actions) {
                self.unseen.actions.push((*sort).to_owned());
                true
            } else if is("FileAttachment") && self.options.attachments {
                let said = dict_of(file.find(&own, "FS"));
                let name = ["UF", "F"]
                    .iter()
                    .find_map(|n| file.find(&said, n).text().map(words));
                self.unseen.attachments.push(name.unwrap_or_default());
                true
            } else if self.options.notes && !is("Link") && !is("Widget") {
                self.unseen.notes += usize::from(!is("Popup"));
                true
            } else {
                false
            };
            if goes {
                self.removed.extend(note.reference());
            } else {
                kept.push(note);
            }
        }
        for link in links {
            if !self.unseen.links.contains(&link) {
                self.unseen.links.push(link);
            }
        }
        if kept.len() < before {
            dict.set("Annots", Object::List(kept));
            self.own.changed.insert(leaf.number, Object::Dict(dict));
        }
    }

    /// Finds what of the steps that draw a page goes.
    fn page(&mut self, page: usize) -> Result<(), Error> {
        let source = self.own.source(page)?;
        let mut paper = self.own.paper(&source)?;
        let mut parts: Vec<(usize, usize, usize)> = Vec::new();
        for mark in &paper.marks {
            if mark.layer.as_ref().is_some_and(|l| self.is_off(l, 0)) {
                parts.push((mark.sheet, mark.from, mark.to));
            }
        }
        parts.sort_unstable();
        if !self.off.is_empty() {
            for at in 0..paper.sheets.len() {
                self.hide(&mut paper, at, &parts);
            }
        }
        if self.options.hidden && !paper.shown.is_empty() {
            let (_, spots) = self.own.letters(&paper)?;
            let mut found = false;
            for shown in paper
                .shown
                .iter_mut()
                .filter(|s| matches!(s.mode, 3 | 7) && s.count > 0)
            {
                shown.gone.fill(true);
                found = true;
            }
            for spot in &spots {
                let own = spot.ink.unwrap_or_else(|| spot.around());
                let seen: Rect = own.intersect(paper.around);
                if spot.ink.is_some() && (seen.width() <= 0.0 || seen.height() <= 0.0) {
                    paper.letter(spot);
                    found = true;
                }
            }
            if found {
                self.unseen.hidden.push(page);
            }
        }
        for shown in &paper.shown {
            if shown.gone.contains(&true) {
                paper.gone.push((shown.sheet, shown.step));
            }
        }
        // What went by itself stays in no list of what some page uses.
        for (sheet, step) in &paper.gone {
            let kid = paper.sheets.get(*sheet).and_then(|s| s.kids.get(step));
            let kid = kid.and_then(|k| paper.sheets.get(*k)).and_then(|s| s.from);
            self.own.old.extend(kid.map(|k| k.0));
        }
        if let Some(done) = self.own.rewrite(&mut paper)? {
            let Some(leaf) = self.own.pdf.file.leaves.get(page) else {
                return Ok(());
            };
            let mut dict = dict_of(match self.own.changed.remove(&leaf.number) {
                Some(object) => object,
                None => Object::Dict(source.dict),
            });
            let number = self.own.number();
            dict.set("Resources", Object::Dict(done.uses));
            dict.set("Contents", Object::Ref(number));
            let content = Object::Stream(Dict::default(), done.content.into());
            self.own.changed.insert(number, content);
            self.own.changed.insert(leaf.number, Object::Dict(dict));
        }
        Ok(())
    }

    /// Has the steps of a sheet go that draw something in one of these parts, or that is on such a layer by itself.
    fn hide(&mut self, paper: &mut Paper<'p>, at: usize, parts: &[(usize, usize, usize)]) {
        let Some(sheet) = paper.sheets.get_mut(at) else {
            return;
        };
        let content = std::mem::take(&mut sheet.content);
        let mut own = parts.iter().filter(|p| p.0 == at).peekable();
        // Up to which step what is there goes; and where the path begins that is being made, and whether it bounds something.
        let mut until = None;
        let mut path = None;
        let mut bounds = false;
        for op in Ops::new(&content) {
            while let Some((_, _, to)) = own.next_if(|p| p.1 <= op.number) {
                until = until.max(Some(*to));
            }
            let is_in = until.is_some_and(|n| op.number <= n);
            match op.verb {
                b"m" | b"re" | b"l" | b"c" | b"v" | b"y" | b"h" => {
                    path = path.or(Some(op.number));
                }
                b"W" | b"W*" => bounds = true,
                b"n" => (path, bounds) = (None, false),
                b"S" | b"s" | b"f" | b"F" | b"f*" | b"B" | b"B*" | b"b" | b"b*" => {
                    let from = path.take().unwrap_or(op.number);
                    if std::mem::take(&mut bounds) && is_in {
                        sheet.edits.insert(op.number, b"n\n".to_vec());
                        paper.gone.push((at, op.number));
                    } else if is_in {
                        let steps = from..=op.number;
                        sheet.edits.extend(steps.map(|n| (n, Vec::new())));
                        paper.gone.push((at, op.number));
                    }
                }
                b"BI" | b"sh" if is_in => {
                    sheet.edits.insert(op.number, Vec::new());
                    paper.gone.push((at, op.number));
                }
                b"Do" => {
                    let object = op.name().and_then(|n| sheet.uses.find("XObject", n));
                    let dict = object.map(|o| dict_of(self.own.pdf.file.follow(o)));
                    let layer = dict.as_ref().and_then(|d| d.get("OC"));
                    if is_in || layer.is_some_and(|l| self.is_off(l, 0)) {
                        self.own.old.extend(object.and_then(Object::reference));
                        sheet.edits.insert(op.number, Vec::new());
                        paper.gone.push((at, op.number));
                    }
                }
                _ if is_in => {
                    let shown = sheet.shown.get(&op.number);
                    if let Some(shown) = shown.and_then(|n| paper.shown.get_mut(*n)) {
                        shown.gone.fill(true);
                    }
                }
                _ => {}
            }
        }
        sheet.content = content;
    }

    /// Finds what the file does.
    fn actions(&mut self, root: &Dict<'p>) {
        if !self.options.actions {
            return;
        }
        let file = &self.own.pdf.file;
        let mut found = BTreeSet::new();
        for number in file.numbers() {
            for dict in file.get(number).dicts() {
                let sort = file.find(dict, "S");
                let is_action = ["JS", "F", "Win", "URL", "R", "AN", "D", "T"]
                    .iter()
                    .any(|n| dict.get(n).is_some());
                if let Object::Name(sort) = &sort
                    && ACTIONS.iter().any(|n| n.as_bytes() == &**sort)
                    && (is_action || dict.is("Type", "Action"))
                {
                    found.insert(String::from_utf8_lossy(sort).into_owned());
                }
            }
        }
        let form = dict_of(file.find(root, "AcroForm"));
        if form.get("XFA").is_some() && self.has_fields(&form) {
            found.insert("XFA".to_owned());
        }
        found.extend(self.unseen.actions.drain(..));
        self.unseen.actions = found.into_iter().collect();
    }

    /// Whether an action, or one of several, does more than to lead somewhere.
    fn acts(&self, action: &Object<'p>) -> bool {
        match self.own.pdf.file.follow(action) {
            Object::Dict(dict) => match self.own.pdf.file.find(&dict, "S") {
                Object::Name(sort) => !HARMLESS.iter().any(|n| n.as_bytes() == &*sort),
                _ => false,
            },
            Object::List(all) => all.iter().any(|o| {
                // Not a place in the file: a list of numbers, and a page first.
                !matches!(o, Object::Ref(n) if self.own.pdf.file.leaves.iter().any(|l| l.number == *n))
                    && dict_of(self.own.pdf.file.follow(o)).get("S").is_some()
                    && self.acts(o)
            }),
            _ => false,
        }
    }

    /// Whether a form has fields of its own beside XFA: if not, nothing would be left of it without that.
    fn has_fields(&self, form: &Dict<'p>) -> bool {
        let fields = self.own.pdf.file.find(form, "Fields");
        fields.list().is_some_and(|l| !l.is_empty())
    }

    /// Goes through all objects, and takes out what goes.
    fn sweep(&mut self) -> Result<(), Error> {
        let pdf = self.own.pdf;
        for number in self.own.there() {
            let mut object = match self.own.changed.remove(&number) {
                Some(object) => object,
                None => pdf.file.get(number),
            };
            if self.removed.contains(&number) {
                self.own.changed.insert(number, Object::Null);
                continue;
            }
            if self.options.about && pdf.file.info == Some(number) {
                object = Object::Dict(Dict::default());
            }
            self.own.prune(number, &mut object)?;
            let this = &*self;
            sweep(&mut object, &self.removed, &mut |swept| {
                if let Swept::Dict(dict) = swept {
                    this.strip(dict);
                }
            });
            self.own.changed.insert(number, object);
        }
        Ok(())
    }

    fn strip(&self, dict: &mut Dict<'p>) {
        let options = self.options;
        if options.about {
            for name in [
                "Metadata",
                "PieceInfo",
                "Thumb",
                "LastModified",
                "SpiderInfo",
            ] {
                dict.remove(name);
            }
            // TeX writes down where on somebody's computer a drawing was, and who made it when.
            dict.0.retain(|(name, _)| !name.starts_with(b"PTEX."));
            if dict.is("Type", "Catalog") {
                dict.0.retain(|(name, _)| is_known(name));
            }
        }
        if options.attachments {
            for name in ["EmbeddedFiles", "AF", "Collection"] {
                dict.remove(name);
            }
        }
        if options.actions {
            for name in ["AA", "JavaScript", "Renditions"] {
                dict.remove(name);
            }
            for name in ["OpenAction", "A", "PA", "Next"] {
                if dict.get(name).is_some_and(|o| self.acts(o)) {
                    dict.remove(name);
                }
            }
            // The same form once more, with scripts of its own.
            if self.has_fields(dict) {
                dict.remove("XFA");
            }
        }
    }
}

/// A text, or a name.
fn plain(value: &Object<'_>) -> Option<String> {
    match value {
        Object::Text(text) => Some(words(text)),
        Object::Name(name) => Some(String::from_utf8_lossy(name).into_owned()),
        _ => None,
    }
}

/// Whether the first object of a file may say this, as PDF has it.
fn is_known(name: &[u8]) -> bool {
    KNOWN.iter().any(|n| n.as_bytes() == name)
}

const KNOWN: [&str; 32] = [
    "Type",
    "Version",
    "Extensions",
    "Pages",
    "PageLabels",
    "Names",
    "Dests",
    "ViewerPreferences",
    "PageLayout",
    "PageMode",
    "Outlines",
    "Threads",
    "OpenAction",
    "AA",
    "URI",
    "AcroForm",
    "Metadata",
    "StructTreeRoot",
    "MarkInfo",
    "Lang",
    "SpiderInfo",
    "OutputIntents",
    "PieceInfo",
    "OCProperties",
    "Perms",
    "Legal",
    "Requirements",
    "Collection",
    "NeedsRendering",
    "DSS",
    "AF",
    "DPartRoot",
];

/// What does more than to lead somewhere.
const ACTIONS: [&str; 11] = [
    "JavaScript",
    "Launch",
    "SubmitForm",
    "ImportData",
    "GoToR",
    "GoToE",
    "Rendition",
    "Movie",
    "Sound",
    "RichMediaExecute",
    "GoTo3DView",
];
