//! Takes what must not be seen out of a file for good: letters, pictures, lines, notes, fields, and what is said of them elsewhere.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use kurbo::{Affine, Rect};

use crate::build::{Builder, SaveOptions};
use crate::cut::meets;
use crate::error::Error;
use crate::file::OpenOptions;
use crate::filter::{Budget, unpack};
use crate::form::Form;
use crate::object::{Dict, Object};
use crate::ops::Ops;
use crate::page::{Area, MM};
use crate::pdf::{Pdf, dict_of, said, words};
use crate::reader::{ReadOptions, Spot, seen};
use crate::rewrite::{SAID, Zone, boxed};
use crate::seek::{Seek, area, lines};
use crate::sheets::{Engine, Paper, named};

/// What to take out of a file.
#[derive(Clone, Debug)]
pub struct BlackOut<'a> {
    /// Parts of pages. Whatever is even partly in one goes: letters whole, pictures and lines as far as they are in it, notes and fields whole.
    pub areas: Vec<Area>,
    /// Words, wherever they are in the file.
    pub words: Vec<Seek<'a>>,
    /// The color of the boxes in their place: red, green and blue. None: the place is left empty.
    pub color: Option<[u8; 3]>,
    /// Changes a file that is signed, too: its signatures are taken out, as they are no longer good.
    pub signed: bool,
    /// Dots at most of each picture that is partly blacked out.
    pub dots: u64,
    /// How much of each page to read.
    pub read: ReadOptions,
}

impl Default for BlackOut<'_> {
    fn default() -> Self {
        Self {
            areas: Vec::new(),
            words: Vec::new(),
            color: Some([0, 0, 0]),
            signed: false,
            dots: 100_000_000,
            read: ReadOptions::default(),
        }
    }
}

/// What was taken out, without telling it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlackedOut {
    /// The places on the pages: the areas that were asked for, and around each word that was found, page by page.
    pub places: Vec<Area>,
    /// How many notes, highlights, links and the like went.
    pub notes: usize,
    /// The full names of the fields that went, with all their places.
    pub fields: Vec<String>,
    /// How many texts beside the pages had something in them: the title, lines of the table of contents, descriptions of pictures, scripts.
    pub texts: usize,
    /// How many attached files went, as their names or what is in them had something.
    pub attachments: usize,
    /// Pages, from 0, with letters the file does not say the meaning of: words cannot be found among them.
    pub unread: Vec<usize>,
}

/// How much of a line a note may reach over without being of it.
const EDGE: f64 = 0.15;

/// How often a file is gone through at most.
const MOST_ROUNDS: usize = 6;

/// Takes things out of a file.
struct Taker<'p, 'o> {
    own: Engine<'p>,
    options: &'o BlackOut<'o>,
    /// Forms that some page draws.
    drawn: HashSet<u32>,
    /// Whether what is drawn by an object tells one of the words.
    telling: HashMap<u32, bool>,
    /// Objects that are to be found no more.
    removed: HashSet<u32>,
    /// Numbers of marked parts of which something went, by their page.
    marks: HashSet<(u32, i64)>,
    report: BlackedOut,
}

impl Pdf {
    /// Takes areas and words out of the file, for good: the new one, without a password, has nothing of them left, neither on its pages nor behind them. Letters, pictures and drawings are taken out where they are drawn; with them go the notes, links and fields that stand there or tell the same words, and the words in the title, the table of contents, descriptions and all other texts of the file. Earlier versions of the file, small pictures of its pages, and what programs keep in it for themselves are not in the new one either.
    ///
    /// Words are found if the file says which letters it shows. Pictures are not read: words in a scanned page go if somebody laid them over it as text, and else by an area. Nothing looks into attached files but for plain text. How long a box is tells how long the word was.
    ///
    /// One that is signed is an error unless that is allowed.
    pub fn black_out(&self, options: &BlackOut<'_>) -> Result<(Vec<u8>, BlackedOut), Error> {
        if self.is_signed() && !options.signed {
            return Err(Error::Signed);
        }
        for own in &options.areas {
            if own.page >= self.shapes.len() {
                return Err(Error::NoPage(own.page));
            }
            let sides = [own.left, own.top, own.width, own.height];
            if !sides.iter().all(|n| n.is_finite() && n.abs() < 1e6)
                || own.width <= 0.0
                || own.height <= 0.0
            {
                return Err(Error::BadSize);
            }
        }
        let mut pdf = self.plain()?;
        let mut options = options.clone();
        let mut report = BlackedOut::default();
        // Letters on both sides of a word that went may make it once more.
        for _ in 0..MOST_ROUNDS {
            let mut taker = Taker::new(&pdf, &options);
            taker.report = report;
            for page in 0..pdf.shapes.len() {
                taker.page(page)?;
            }
            taker.beside()?;
            let mut new = Builder::edit(&pdf);
            new.changed = std::mem::take(&mut taker.own.changed);
            let out = new.save(&SaveOptions::default())?;
            report = taker.report;
            let whole = OpenOptions {
                objects: usize::MAX,
                pages: usize::MAX,
                unpacked: self.file.unpacked,
                fields: self.file.fields,
                ..OpenOptions::default()
            };
            let made = Self::open(out, &whole)?;
            let left = Taker::new(&made, &options).left()?;
            if left.is_none() {
                report.fields.sort();
                report.fields.dedup();
                report.unread.sort_unstable();
                report.unread.dedup();
                report.places.sort_by_key(|p| p.page);
                return Ok((made.file.into_bytes(), report));
            }
            if !options.areas.is_empty() && options.words.is_empty() {
                return Err(Error::StillThere(left.unwrap_or(0)));
            }
            options.areas.clear();
            pdf = made;
        }
        Err(Error::StillThere(0))
    }
}

impl<'p, 'o> Taker<'p, 'o> {
    fn new(pdf: &'p Pdf, options: &'o BlackOut<'o>) -> Self {
        Self {
            own: Engine::new(pdf, options.read),
            options,
            drawn: HashSet::new(),
            telling: HashMap::new(),
            removed: HashSet::new(),
            marks: HashSet::new(),
            report: BlackedOut::default(),
        }
    }

    /// The areas of a page that go.
    fn zones(&self, page: usize) -> Vec<Zone> {
        let own = self.options.areas.iter().filter(|a| a.page == page);
        let zone = |own: &Area| {
            let [x, y] = [own.left * MM, own.top * MM];
            let rect = Rect::new(x, y, x + own.width * MM, y + own.height * MM);
            Zone {
                rect,
                wide: rect,
                parts: true,
            }
        };
        own.map(zone).collect()
    }

    fn page(&mut self, page: usize) -> Result<(), Error> {
        let mut zones = self.zones(page);
        if zones.is_empty() && self.options.words.is_empty() {
            return Ok(());
        }
        let source = self.own.source(page)?;
        let mut paper = self.own.paper(&source)?;
        self.drawn
            .extend(paper.sheets.iter().filter_map(|s| s.from.map(|f| f.0)));
        let (spots, found) = self.search(&mut paper)?;
        zones.extend(found);
        let given = self.options.areas.iter().filter(|a| a.page == page);
        self.report.places.extend(given);
        let found = zones.iter().filter(|z| !z.parts);
        let found = found.map(|z| area(page, z.wide));
        self.report.places.extend(found);
        self.decide(&mut paper, &spots, &zones)?;
        if paper.unread && !self.options.words.is_empty() {
            self.report.unread.push(page);
        }
        let leaf = self
            .own
            .pdf
            .file
            .leaves
            .get(page)
            .ok_or(Error::NoPage(page))?;
        let mut dict = source.dict.clone();
        let mut touched = false;
        for (sheet, step) in paper.gone.clone() {
            self.mark(&paper, leaf.number, sheet, step);
        }
        if let Some(done) = self.own.rewrite(&mut paper)? {
            dict.set("Resources", Object::Dict(done.uses));
            dict.set("Contents", Object::Null);
            let mut content = done.content;
            if let Some(color) = self.options.color
                && !zones.is_empty()
            {
                content = boxed(&content, &zones, &source.shape, color);
            }
            let number = self.own.number();
            self.own
                .changed
                .insert(number, Object::Stream(Dict::default(), content.into()));
            dict.set("Contents", Object::Ref(number));
            touched = true;
        }
        let notes = self.own.pdf.file.find(&dict, "Annots");
        if let Object::List(notes) = notes {
            let kept = self.notes(notes, &zones, paper.base)?;
            if let Some(kept) = kept {
                dict.set("Annots", Object::List(kept));
                touched = true;
            }
        }
        if touched {
            self.own.changed.insert(leaf.number, Object::Dict(dict));
        }
        Ok(())
    }

    /// Finds out where each letter stands, and which are part of the words that go: those are marked, with the places they stand in.
    fn search(&mut self, paper: &mut Paper<'p>) -> Result<(Vec<Spot>, Vec<Zone>), Error> {
        let (runs, spots) = self.own.letters(paper)?;
        paper.unread = runs.iter().any(|r| r.text.contains('\u{FFFD}'));
        let mut zones = Vec::new();
        let tidy = seen(runs.clone(), paper.around);
        for what in &self.options.words {
            for runs in [&tidy, &runs] {
                for (_, letters) in what.among(runs) {
                    let own = || letters.iter().filter_map(|n| spots.get(*n));
                    let rects = lines(own(), |s| s.ink.unwrap_or_else(|| s.around()));
                    let wides = lines(own(), Spot::around);
                    for (rect, wide) in rects.into_iter().zip(wides) {
                        if zones.iter().any(|z: &Zone| z.wide.union(wide) == z.wide) {
                            continue;
                        }
                        zones.push(Zone {
                            rect,
                            wide,
                            parts: false,
                        });
                    }
                    for spot in own() {
                        paper.letter(spot);
                    }
                }
            }
        }
        // What is said in place of letters may tell more than those do.
        for mark in &paper.marks {
            if SAID
                .iter()
                .any(|n| self.tells_word(&self.own.pdf.file.find(&mark.said, n)))
            {
                let from = mark.shown.0;
                for shown in paper
                    .shown
                    .iter_mut()
                    .skip(from)
                    .take(mark.shown.1.saturating_sub(from))
                {
                    shown.gone.fill(true);
                }
                paper.gone.push((mark.sheet, mark.from));
            }
        }
        Ok((spots, zones))
    }

    /// Whether a text has one of the words.
    fn tells_word(&self, object: &Object<'_>) -> bool {
        let text = object.text().map(words).unwrap_or_default();
        !text.is_empty() && self.options.words.iter().any(|w| !w.find(&text).is_empty())
    }

    /// Finds out what of a paper goes.
    fn decide(
        &mut self,
        paper: &mut Paper<'p>,
        spots: &[Spot],
        zones: &[Zone],
    ) -> Result<(), Error> {
        let mut placed: Vec<usize> = vec![0; paper.shown.len()];
        for spot in spots {
            if let Some(n) = usize::try_from(spot.by.0)
                .ok()
                .and_then(|n| placed.get_mut(n))
            {
                *n = (*n).max(spot.by.1);
            }
            if zones.iter().any(|z| z.takes(spot)) {
                paper.letter(spot);
            }
        }
        let nowhere = placed.iter().zip(&paper.shown);
        if zones.is_empty() && nowhere.into_iter().any(|(p, s)| *p == 0 && s.count > 0) {
            paper.unread = true;
        }
        for (shown, placed) in paper.shown.iter_mut().zip(&placed) {
            // Letters that are drawn nowhere, for want of a typeface or a size: nobody misses them, and somebody may find them.
            let lost = *placed == 0 && !zones.is_empty();
            if lost || (*placed != shown.count && shown.gone.contains(&true)) {
                shown.gone.fill(true);
            }
        }
        for shown in &paper.shown {
            if shown.gone.contains(&true) {
                paper.gone.push((shown.sheet, shown.step));
            }
        }
        self.own.cut(paper, zones, self.options.dots)
    }

    /// Notes for all that is around a step that went that something of it did.
    fn mark(&mut self, paper: &Paper<'p>, page: u32, sheet: usize, step: usize) {
        let (mut sheet, mut step) = (sheet, step);
        loop {
            for mark in paper
                .marks
                .iter()
                .filter(|m| m.sheet == sheet && (m.from..=m.to).contains(&step))
            {
                if let Some(n) = self.own.pdf.file.find(&mark.said, "MCID").int() {
                    self.marks.insert((page, n));
                }
            }
            let Some((number, above, by)) = paper.sheets.get(sheet).and_then(|s| s.from) else {
                return;
            };
            self.own.old.insert(number);
            (sheet, step) = (above, by);
        }
    }

    /// Whether somebody can read one of the words in what an object draws.
    fn draws_word(&mut self, object: &Object<'p>) -> Result<bool, Error> {
        if self.options.words.is_empty() {
            return Ok(false);
        }
        let number = object.reference();
        if let Some(known) = number.and_then(|n| self.telling.get(&n)) {
            return Ok(*known);
        }
        let mut tells = false;
        if let Some(source) = self.own.tile(object)? {
            let mut paper = self.own.paper(&source)?;
            let (_, zones) = self.search(&mut paper)?;
            tells = !zones.is_empty() || !paper.gone.is_empty();
        }
        if let Some(n) = number {
            self.telling.insert(n, tells);
        }
        Ok(tells)
    }

    /// Whether anything in it tells one of the words, without what it only leads to.
    fn tells_within(&self, object: &Object<'p>, deep: usize) -> bool {
        match object {
            Object::Text(_) => self.tells_word(object),
            Object::List(all) => all.iter().any(|o| self.tells_within(o, deep)),
            Object::Dict(dict) => dict.0.iter().any(|(name, o)| {
                let name = &**name;
                let stays = [
                    &b"P"[..],
                    b"Parent",
                    b"Popup",
                    b"IRT",
                    b"Dest",
                    b"AP",
                    b"Kids",
                    b"StructParent",
                ];
                if stays.contains(&name) || DUMB.iter().any(|n| n.as_bytes() == name) {
                    return false;
                }
                let is_text = [&b"RC"[..], b"RV", b"JS", b"Contents", b"V"].contains(&name);
                match (o, deep) {
                    (Object::Ref(_), 0) => false,
                    (Object::Ref(_), _) => match self.own.pdf.file.follow(o) {
                        Object::Stream(own, data) if is_text => {
                            self.stream_tells(&own, &data, false)
                        }
                        Object::Stream(own, _) => self.tells_within(&Object::Dict(own), deep - 1),
                        other => self.tells_within(&other, deep - 1),
                    },
                    _ => self.tells_within(o, deep),
                }
            }),
            _ => false,
        }
    }

    fn stream_tells(&self, dict: &Dict<'p>, data: &[u8], is_xml: bool) -> bool {
        let budget = Budget::new(self.own.read.unpacked);
        let Ok(Some(plain)) = unpack(dict, data, &budget) else {
            return false;
        };
        let text = if plain.starts_with(&[0xFE, 0xFF]) {
            words(&plain)
        } else if plain.starts_with(&[0xFF, 0xFE]) {
            let units = plain
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c));
            char::decode_utf16(units)
                .map(|c| c.unwrap_or(' '))
                .collect()
        } else {
            String::from_utf8_lossy(&plain).into_owned()
        };
        let tells = |text: &str| self.options.words.iter().any(|w| !w.find(text).is_empty());
        tells(&text) || (is_xml && tells(&untagged(&text)))
    }

    /// The notes of a page that stay; none if all do.
    fn notes(
        &mut self,
        notes: Vec<Object<'p>>,
        zones: &[Zone],
        base: Affine,
    ) -> Result<Option<Vec<Object<'p>>>, Error> {
        let mut kept = Vec::new();
        let mut gone = 0;
        for object in notes {
            let dict = dict_of(self.own.pdf.file.follow(&object));
            let is_popup = dict.is("Subtype", "Popup");
            let place = self
                .own
                .rect(&dict, "Rect")
                .map(|[a, b, c, d]| base.transform_rect_bbox(Rect::new(a, b, c, d)));
            let covers = |zone: &Zone| {
                let edge = if zone.parts {
                    0.0
                } else {
                    zone.wide.width().min(zone.wide.height()) * EDGE
                };
                let own = zone.wide.inflate(-edge, -edge);
                place.is_some_and(|p| meets(p, own))
            };
            let mut goes = !is_popup && zones.iter().any(covers);
            if !goes && !self.options.words.is_empty() {
                let is_field = dict.is("Subtype", "Widget");
                goes = !is_field && self.tells_within(&Object::Dict(dict.clone()), 2);
                let looks = dict_of(self.own.pdf.file.find(&dict, "AP"));
                for (_, look) in &looks.0 {
                    let mut all = vec![look.clone()];
                    if let Object::Dict(states) = self.own.pdf.file.follow(look) {
                        all = states.0.into_iter().map(|(_, o)| o).collect();
                    }
                    for look in all {
                        goes = goes || self.draws_word(&look)?;
                    }
                }
            }
            if goes {
                gone += usize::from(!dict.is("Subtype", "Widget"));
                self.removed.extend(object.reference());
            } else {
                kept.push(object);
            }
        }
        // With a note go its window, and the answers to it.
        loop {
            let before = kept.len();
            kept.retain(|object| {
                let dict = dict_of(self.own.pdf.file.follow(object));
                let of = if dict.is("Subtype", "Popup") {
                    "Parent"
                } else {
                    "IRT"
                };
                let goes = dict
                    .get(of)
                    .and_then(Object::reference)
                    .is_some_and(|n| self.removed.contains(&n));
                if goes {
                    gone += usize::from(of == "IRT");
                    self.removed.extend(object.reference());
                }
                !goes
            });
            if kept.len() == before {
                break;
            }
        }
        self.report.notes += gone;
        Ok((gone > 0 || !self.removed.is_empty()).then_some(kept))
    }

    /// Takes the words out of all that is not on a page, and what went out of all that leads to it.
    fn beside(&mut self) -> Result<(), Error> {
        let pdf = self.own.pdf;
        let with_words = !self.options.words.is_empty();
        let mut numbers: Vec<u32> = pdf.file.numbers().collect();
        numbers.sort_unstable();
        let mut telling = HashSet::new();
        for &number in &numbers {
            let object = pdf.file.get(number);
            if with_words {
                self.look_beside(number, &object, &mut telling)?;
            }
        }
        self.fields()?;
        // Parts of the description of the pages, and those they are in.
        let mut parts = HashSet::new();
        if !self.marks.is_empty() {
            for &number in &numbers {
                let object = pdf.file.get(number);
                let Object::Dict(dict) = &object else {
                    continue;
                };
                if dict.get("S").is_none() || !self.is_part(dict, dict.get("Pg")) {
                    continue;
                }
                let mut above = Some(number);
                while let Some(number) = above.filter(|n| parts.insert(*n)) {
                    let dict = dict_of(pdf.file.get(number));
                    above = dict.get("P").and_then(Object::reference);
                }
            }
        }
        for number in numbers {
            let mut object = match self.own.changed.remove(&number) {
                Some(object) => object,
                None => pdf.file.get(number),
            };
            if self.removed.contains(&number) {
                self.own.changed.insert(number, Object::Null);
                continue;
            }
            self.prune(number, &mut object)?;
            if let Object::Dict(dict) = &mut object
                && parts.contains(&number)
            {
                for name in SAID {
                    dict.remove(name);
                }
            }
            if telling.contains(&number)
                && let Object::Stream(dict, data) = &mut object
            {
                dict.remove("Filter");
                dict.remove("DecodeParms");
                *data = Cow::Borrowed(b" ");
                self.report.texts += 1;
            }
            self.sweep(&mut object);
            self.own.changed.insert(number, object);
        }
        Ok(())
    }

    /// Looks for the words in something that is on no page.
    fn look_beside(
        &mut self,
        number: u32,
        object: &Object<'p>,
        telling: &mut HashSet<u32>,
    ) -> Result<(), Error> {
        let pdf = self.own.pdf;
        for dict in object.dicts() {
            for (name, own) in &dict.0 {
                let is_text = [&b"JS"[..], b"RC", b"RV", b"V", b"DV"].contains(&&**name);
                if let (true, Some(n)) = (is_text, own.reference())
                    && let Object::Stream(own, data) = pdf.file.get(n)
                    && self.stream_tells(&own, &data, false)
                {
                    telling.insert(n);
                }
            }
            let files = dict_of(pdf.file.find(dict, "EF"));
            let named = |n: &&str| self.tells_word(&pdf.file.find(dict, n));
            let has = |(_, o): &(_, Object<'p>)| match pdf.file.follow(o) {
                Object::Stream(own, data) => self.stream_tells(&own, &data, true),
                _ => false,
            };
            if !files.0.is_empty()
                && (["F", "UF", "Desc"].iter().any(named) || files.0.iter().any(has))
            {
                if object.dict() == Some(dict) {
                    self.removed.insert(number);
                }
                let inside = files.0.iter().filter_map(|(_, o)| o.reference());
                self.removed.extend(inside);
                self.report.attachments += 1;
            }
        }
        let Object::Stream(dict, data) = object else {
            return Ok(());
        };
        if dict.is("Type", "Metadata") {
            if self.stream_tells(dict, data, true) {
                self.removed.insert(number);
                self.report.texts += 1;
            }
        } else if dict.get("PatternType").is_some() {
            // Drawn again and again: the words go out of each.
            if let Some(source) = self.own.tile(&Object::Ref(number))? {
                let mut paper = self.own.paper(&source)?;
                let (spots, zones) = self.search(&mut paper)?;
                self.decide(&mut paper, &spots, &zones)?;
                if let Some(done) = self.own.rewrite(&mut paper)? {
                    let mut dict = dict.clone();
                    for name in ["Filter", "DecodeParms", "Length"] {
                        dict.remove(name);
                    }
                    dict.set("Resources", Object::Dict(done.uses));
                    self.own
                        .changed
                        .insert(number, Object::Stream(dict, done.content.into()));
                }
            }
        } else if dict.is("Subtype", "Form")
            && !self.drawn.contains(&number)
            && self.draws_word(&Object::Ref(number))?
        {
            // One that is there, and that no page shows.
            self.removed.insert(number);
        }
        Ok(())
    }

    /// Takes out the fields that have one of the words, or of which a place went.
    fn fields(&mut self) -> Result<(), Error> {
        let form = Form::read(self.own.pdf)?;
        let mut places = HashSet::new();
        for found in &form.fields {
            let nodes = found
                .nodes
                .iter()
                .chain(found.widgets.iter().map(|w| &w.number));
            let has = |name: &str, n: &u32| {
                let dict = dict_of(self.own.pdf.file.get(*n));
                self.tells_within(
                    &Object::Dict(Dict::default().with("V", self.own.pdf.file.find(&dict, name))),
                    2,
                )
            };
            let goes = found
                .widgets
                .iter()
                .any(|w| self.removed.contains(&w.number))
                || (!self.options.words.is_empty()
                    && nodes.clone().any(|n| ["V", "DV"].iter().any(|v| has(v, n))));
            if goes {
                self.report.fields.push(found.field.name.clone());
                places.extend(found.widgets.iter().map(|w| w.number));
                if found.widgets.is_empty() {
                    places.extend(&found.nodes);
                }
            }
        }
        if !places.is_empty() {
            self.removed.extend(form.gone(&places));
        }
        Ok(())
    }

    /// Whether a part of the description of the pages is about something that went.
    fn is_part(&self, dict: &Dict<'p>, page: Option<&Object<'p>>) -> bool {
        let page = page.and_then(Object::reference);
        let went = |page: Option<u32>, n: i64| match page {
            Some(page) => self.marks.contains(&(page, n)),
            None => self.marks.iter().any(|(_, own)| *own == n),
        };
        let one = |o: &Object<'p>| match o {
            Object::Int(n) => went(page, *n),
            other => {
                let own = dict_of(self.own.pdf.file.follow(other));
                let there = own.get("Pg").and_then(Object::reference).or(page);
                own.get("S").is_none()
                    && own
                        .get("MCID")
                        .and_then(Object::int)
                        .is_some_and(|n| went(there, n))
            }
        };
        match self.own.pdf.file.find(dict, "K") {
            Object::List(all) => all.iter().any(one),
            Object::Null => false,
            other => one(&other),
        }
    }

    /// Takes out of the lists of what something uses that of which a part went elsewhere, if it does not use it.
    fn prune(&mut self, number: u32, object: &mut Object<'p>) -> Result<(), Error> {
        let pdf = self.own.pdf;
        let Some(dict) = object.dict() else {
            return Ok(());
        };
        let mut uses = dict_of(pdf.file.find(dict, "Resources"));
        let mut own = dict_of(pdf.file.find(&uses, "XObject"));
        let is_old = |o: &Object<'p>| o.reference().is_some_and(|n| self.own.old.contains(&n));
        if !own.0.iter().any(|(_, o)| is_old(o)) {
            return Ok(());
        }
        let budget = Budget::new(self.own.read.unpacked);
        let mut used: HashSet<Vec<u8>> = HashSet::new();
        let mut see = |content: &[u8]| {
            for op in Ops::new(content).filter(|op| op.verb == b"Do") {
                used.extend(named(&op).into_iter().map(|(_, n)| n.to_vec()));
            }
        };
        match object {
            Object::Stream(dict, data) if dict.get("Type").is_none_or(|t| !t.is_name("Page")) => {
                see(&unpack(dict, data, &budget)?.unwrap_or_default());
            }
            _ => {
                let page = pdf.file.leaves.iter().position(|l| l.number == number);
                match page {
                    // What was written anew has only what it uses.
                    Some(page) if *object == pdf.file.get(number) => {
                        see(&self.own.source(page)?.content)
                    }
                    _ => return Ok(()),
                }
            }
        }
        for (_, o) in &own.0 {
            if let Object::Stream(dict, data) = pdf.file.follow(o)
                && dict.get("Resources").is_none()
                && dict.is("Subtype", "Form")
            {
                see(&unpack(&dict, &data, &budget)?.unwrap_or_default());
            }
        }
        own.0
            .retain(|(name, o)| !is_old(o) || used.contains(&**name));
        uses.set("XObject", Object::Dict(own));
        if let Object::Dict(dict) | Object::Stream(dict, _) = object {
            dict.set("Resources", Object::Dict(uses));
        }
        Ok(())
    }

    /// Goes through an object: words go out of its texts, and what went out of its lists. Whether anything of it stays.
    fn sweep(&mut self, object: &mut Object<'p>) -> bool {
        match object {
            Object::Ref(n) => !self.removed.contains(n),
            Object::Text(text) => {
                let mut own = words(text);
                let mut found = false;
                for word in &self.options.words {
                    for range in word.find(&own).into_iter().rev() {
                        own.replace_range(range, "");
                        found = true;
                    }
                }
                if found {
                    self.report.texts += 1;
                    *object = said(own.trim());
                }
                true
            }
            Object::List(all) => {
                all.retain_mut(|o| self.sweep(o));
                true
            }
            Object::Dict(dict) | Object::Stream(dict, _) => {
                if dict.is("Type", "OBJR")
                    && dict
                        .get("Obj")
                        .is_some_and(|o| o.reference().is_some_and(|n| self.removed.contains(&n)))
                {
                    return false;
                }
                let anything = !self.removed.is_empty() || !self.options.words.is_empty();
                for name in ["PieceInfo", "Thumb"] {
                    dict.remove(name);
                }
                if anything && dict.get("Fields").is_some() {
                    dict.remove("XFA");
                }
                if self.options.signed {
                    // No signature is good any more, and each tells who signed.
                    if dict.is("FT", "Sig") {
                        dict.remove("V");
                    }
                    if dict.is("Type", "Catalog") {
                        dict.remove("Perms");
                        dict.remove("DSS");
                    }
                }
                let is_signature = dict.get("ByteRange").is_some();
                dict.0.retain_mut(|(name, o)| {
                    if DUMB.iter().any(|n| n.as_bytes() == &**name)
                        && matches!(o, Object::Text(_) | Object::List(_))
                    {
                        return true;
                    }
                    if is_signature && **name == *b"Contents" {
                        return true;
                    }
                    // Pairs of a name and what it leads to.
                    if matches!(&**name, b"Names" | b"Nums")
                        && let Object::List(all) = o
                    {
                        let mut pairs = std::mem::take(all).into_iter();
                        while let (Some(mut key), Some(mut value)) = (pairs.next(), pairs.next()) {
                            if self.sweep(&mut value) {
                                self.sweep(&mut key);
                                all.extend([key, value]);
                            }
                        }
                        return true;
                    }
                    self.sweep(o)
                });
                true
            }
            _ => true,
        }
    }

    /// The first page that still has something of what was to go.
    fn left(mut self) -> Result<Option<usize>, Error> {
        for page in 0..self.own.pdf.shapes.len() {
            let zones: Vec<Zone> = self.zones(page);
            if zones.is_empty() && self.options.words.is_empty() {
                continue;
            }
            let source = self.own.source(page)?;
            let mut paper = self.own.paper(&source)?;
            let (spots, found) = self.search(&mut paper)?;
            if !found.is_empty() || spots.iter().any(|s| zones.iter().any(|z| z.takes(s))) {
                return Ok(Some(page));
            }
        }
        Ok(None)
    }
}

/// What an XML tells, without its tags.
fn untagged(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut inside = false;
    for c in xml.chars() {
        match c {
            '<' => inside = true,
            '>' if inside => {
                inside = false;
                out.push('\n');
            }
            _ if !inside => out.push(c),
            _ => {}
        }
    }
    for (short, long) in [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&apos;", "'"),
        ("&amp;", "&"),
    ] {
        out = out.replace(short, long);
    }
    out
}

/// Keys of what no word is to be looked for in: numbers for programs.
const DUMB: [&str; 8] = ["ID", "O", "U", "OE", "UE", "CheckSum", "DA", "ByteRange"];
