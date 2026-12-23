//! What a page is drawn by, read step by step: its own content, and with it each that stands by itself (a letterhead, say) once for each time it is used. Where the letters stand is found out by drawing a copy of the page in which all of them can be seen.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use hayro_interpret::hayro_cmap::{CMap, CMapName};
use kurbo::{Affine, Rect};

use crate::build::Builder;
use crate::check::check;
use crate::copy::{contents, joined};
use crate::error::{Error, Limit};
use crate::filter::{Budget, unpack};
use crate::letters::encoding;
use crate::object::{Dict, Object};
use crate::ops::{Op, Ops};
use crate::page::Shape;
use crate::pdf::{Pdf, dict_of};
use crate::reader::{ReadOptions, Reader, Run, Spot, With, interpret};

/// What names on a page lead to, by their sort.
pub(crate) type Names<'p> = HashMap<Vec<u8>, HashMap<Vec<u8>, Object<'p>>>;

pub(crate) struct Uses<'p> {
    pub own: Rc<Names<'p>>,
    pub above: Option<Rc<Uses<'p>>>,
}

impl<'p> Uses<'p> {
    pub fn find(&self, sort: &str, name: &str) -> Option<&Object<'p>> {
        let own = self
            .own
            .get(sort.as_bytes())
            .and_then(|n| n.get(name.as_bytes()));
        own.or_else(|| self.above.as_ref().and_then(|a| a.find(sort, name)))
    }
}

/// How the letters of a typeface are told apart in a text.
#[derive(Debug)]
pub(crate) enum Codes {
    /// One byte each.
    One,
    /// By a table.
    Table(Box<CMap>),
}

#[derive(Debug)]
pub(crate) struct Font<'p> {
    /// Its number here.
    pub key: usize,
    pub object: Object<'p>,
    pub codes: Codes,
}

impl Font<'_> {
    /// The bytes of each letter of a text.
    pub fn split<'t>(&self, text: &'t [u8]) -> Vec<&'t [u8]> {
        let Codes::Table(table) = &self.codes else {
            return text.chunks(1).collect();
        };
        let mut all = Vec::new();
        let mut rest = text;
        while !rest.is_empty() {
            let mut code = 0;
            let mut long = 1;
            for (n, b) in rest.iter().take(4).enumerate() {
                code = code << 8 | u32::from(*b);
                if table.lookup_cid_code(code, n as u8 + 1).is_some() {
                    long = n + 1;
                    break;
                }
            }
            let (own, more) = rest.split_at_checked(long).unwrap_or((rest, b""));
            all.push(own);
            rest = more;
        }
        all
    }
}

/// How things are drawn at some step.
#[derive(Clone)]
pub(crate) struct State<'p> {
    /// From its numbers to points from the upper left of the page.
    pub to: Affine,
    /// Around what can be seen.
    pub clip: Rect,
    pub font: Option<Rc<Font<'p>>>,
    pub size: f64,
    pub letter: f64,
    pub word: f64,
    pub wide: f64,
    pub lead: f64,
    /// How letters are drawn: 3 not at all, 7 only as the bounds of what comes after.
    pub mode: i64,
    /// Whether what shapes, and what lines are painted with is more than a color.
    pub tells: [bool; 2],
}

/// One content, each time it is used.
pub(crate) struct Sheet<'p> {
    pub content: Vec<u8>,
    pub uses: Rc<Uses<'p>>,
    /// The dictionary it has, if it stands by itself.
    pub dict: Option<Dict<'p>>,
    /// The object it comes from, and which step uses it.
    pub from: Option<(u32, usize, usize)>,
    pub start: State<'p>,
    /// By the step that uses them: other contents.
    pub kids: HashMap<usize, usize>,
    /// The first letters shown by a step, by that step.
    pub shown: HashMap<usize, usize>,
    /// What a step is now, if it is no longer what it was.
    pub edits: HashMap<usize, Vec<u8>>,
    /// Things it uses now that it did not.
    pub added: Vec<(&'static str, String, Object<'p>)>,
    /// It goes by names of whoever uses it.
    pub leans: bool,
    pub touched: bool,
}

/// A part of a content that is marked, with what is said of it.
pub(crate) struct Mark<'p> {
    pub sheet: usize,
    pub from: usize,
    pub to: usize,
    pub said: Dict<'p>,
    /// The layer it is in, if it is there for that.
    pub layer: Option<Object<'p>>,
    /// The letters within it.
    pub shown: (usize, usize),
}

/// A step that shows letters.
pub(crate) struct Shown {
    pub sheet: usize,
    pub step: usize,
    /// Letters it shows.
    pub count: usize,
    /// How they are drawn.
    pub mode: i64,
    /// Which of them go.
    pub gone: Vec<bool>,
}

/// Contents within contents at most.
const DEEPEST: usize = 24;
/// Contents at most on a page, each time they are used.
const MOST_SHEETS: usize = 100_000;

/// One page, or something that is drawn like one.
pub(crate) struct Paper<'p> {
    pub shape: Shape,
    pub base: Affine,
    pub around: Rect,
    pub sheets: Vec<Sheet<'p>>,
    pub marks: Vec<Mark<'p>>,
    pub shown: Vec<Shown>,
    pub fonts: Vec<Rc<Font<'p>>>,
    /// Steps that went, or changed.
    pub gone: Vec<(usize, usize)>,
    /// It has letters nobody can tell the meaning of.
    pub unread: bool,
}

/// Where a paper comes from.
pub(crate) struct Source<'p> {
    pub dict: Dict<'p>,
    pub content: Vec<u8>,
    pub shape: Shape,
}

/// Goes through the contents of a file, and keeps what they become.
pub(crate) struct Engine<'p> {
    pub pdf: &'p Pdf,
    /// How much of each page to read.
    pub read: ReadOptions,
    /// The next number that is free.
    next: u32,
    /// Objects that are others now, or new.
    pub changed: HashMap<u32, Object<'p>>,
    names: RefCell<HashMap<u32, Rc<Names<'p>>>>,
    /// Objects of which something went on some page.
    pub old: HashSet<u32>,
}

impl<'p> State<'p> {
    pub fn new(to: Affine, clip: Rect) -> Self {
        Self {
            to,
            clip,
            font: None,
            size: 0.0,
            letter: 0.0,
            word: 0.0,
            wide: 1.0,
            lead: 0.0,
            mode: 0,
            tells: [false; 2],
        }
    }
}

/// Goes through the steps of a content, and knows how things are drawn at each.
pub(crate) struct Walk<'p> {
    pub now: State<'p>,
    pub kept: Vec<State<'p>>,
}

impl<'p> Walk<'p> {
    pub fn new(start: State<'p>) -> Self {
        Self {
            now: start,
            kept: Vec::new(),
        }
    }

    pub fn step(
        &mut self,
        op: &Op<'_>,
        uses: &Uses<'p>,
        engine: &Engine<'p>,
        fonts: &mut Vec<Rc<Font<'p>>>,
    ) -> Result<(), Error> {
        let one = op.numbers::<1>().map(|[n]| n);
        let now = &mut self.now;
        match op.verb {
            b"q" => {
                if self.kept.len() > 100_000 {
                    return Err(Error::TooLarge(Limit::Unpacked));
                }
                self.kept.push(now.clone());
            }
            b"Q" => {
                if let Some(before) = self.kept.pop() {
                    *now = before;
                }
            }
            b"cm" => {
                if let Some(all) = op.numbers::<6>() {
                    now.to *= Affine::new(all);
                }
            }
            b"Tf" => {
                if let [.., Object::Name(name), size] = &op.told[..] {
                    now.size = size.number().unwrap_or(0.0);
                    let name = std::str::from_utf8(name).unwrap_or_default();
                    now.font = uses.find("Font", name).map(|o| engine.font(o, fonts));
                }
            }
            b"gs" => {
                let state = op.name().and_then(|n| uses.find("ExtGState", n));
                let state = dict_of(state.map(|o| engine.pdf.file.follow(o)).unwrap_or_default());
                if let Object::List(all) = engine.pdf.file.find(&state, "Font")
                    && let [font, size] = &all[..]
                {
                    now.size = size.number().unwrap_or(0.0);
                    now.font = Some(engine.font(font, fonts));
                }
            }
            b"Tc" => now.letter = one.unwrap_or(now.letter),
            b"Tw" => now.word = one.unwrap_or(now.word),
            b"Tz" => now.wide = one.map_or(now.wide, |n| n / 100.0),
            b"Tr" => now.mode = one.map_or(now.mode, |n| n as i64),
            b"TL" => now.lead = one.unwrap_or(now.lead),
            b"TD" => now.lead = one.map_or(now.lead, |n| -n),
            b"\"" => {
                if let [word, letter, _] = &op.told[..] {
                    now.word = word.number().unwrap_or(now.word);
                    now.letter = letter.number().unwrap_or(now.letter);
                }
            }
            b"g" | b"rg" | b"k" | b"cs" => now.tells[0] = false,
            b"G" | b"RG" | b"K" | b"CS" => now.tells[1] = false,
            b"sc" | b"scn" => now.tells[0] = engine.tells(op, uses),
            b"SC" | b"SCN" => now.tells[1] = engine.tells(op, uses),
            _ => {}
        }
        Ok(())
    }
}

/// The texts a step shows, with the numbers that move what follows between them.
pub(crate) fn told<'a, 'c>(op: &'a Op<'c>) -> &'a [Object<'c>] {
    match op.verb {
        b"Tj" | b"'" | b"\"" => op.told.last().map(std::slice::from_ref).unwrap_or_default(),
        b"TJ" => op.told.last().and_then(Object::list).unwrap_or_default(),
        _ => &[],
    }
}

impl<'p> Engine<'p> {
    pub fn new(pdf: &'p Pdf, read: ReadOptions) -> Self {
        Self {
            pdf,
            read,
            next: pdf.file.numbers().max().unwrap_or(0) + 1,
            changed: HashMap::new(),
            names: RefCell::default(),
            old: HashSet::new(),
        }
    }

    /// A number that is free, and will not be given again.
    pub fn number(&mut self) -> u32 {
        self.next += 1;
        self.next - 1
    }

    /// So many of them in a row, by the first.
    pub fn numbers(&mut self, count: usize) -> Result<u32, Error> {
        let first = self.next;
        let count = u32::try_from(count).ok();
        let next = count.and_then(|n| first.checked_add(n));
        self.next = next.ok_or(Error::TooLarge(Limit::Objects))?;
        Ok(first)
    }

    /// The numbers of all objects there are now: those of the file, and those that were made since.
    pub fn there(&self) -> Vec<u32> {
        let old = self.pdf.file.numbers();
        let mut all: Vec<u32> = old.chain(self.changed.keys().copied()).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// One that is free now, and may be given to something else later.
    pub fn free(&self) -> u32 {
        self.next
    }

    pub fn names(&self, uses: &Object<'p>) -> Rc<Names<'p>> {
        let make = || {
            let all = dict_of(self.pdf.file.follow(uses));
            let each = all.0.iter().map(|(sort, names)| {
                let names = dict_of(self.pdf.file.follow(names)).0;
                (
                    sort.to_vec(),
                    names
                        .into_iter()
                        .map(|(n, o)| (n.into_owned(), o))
                        .collect(),
                )
            });
            Rc::new(each.collect())
        };
        match uses.reference() {
            Some(n) => self
                .names
                .borrow_mut()
                .entry(n)
                .or_insert_with(make)
                .clone(),
            None => make(),
        }
    }

    pub fn source(&self, page: usize) -> Result<Source<'p>, Error> {
        let leaf = self.pdf.file.leaves.get(page).ok_or(Error::NoPage(page))?;
        let shape = *self.pdf.shapes.get(page).ok_or(Error::NoPage(page))?;
        let dict = dict_of(self.pdf.file.get(leaf.number));
        let all = dict.get("Contents").map(|o| contents(self.pdf, o.clone()));
        let content = joined(self.pdf, &all.unwrap_or_default()).ok_or(Error::Damaged)?;
        Ok(Source {
            dict,
            content,
            shape,
        })
    }

    /// Something that is drawn like a page: the way a field looks, or what a surface is filled with.
    pub fn tile(&self, object: &Object<'p>) -> Result<Option<Source<'p>>, Error> {
        let Object::Stream(dict, data) = self.pdf.file.follow(object) else {
            return Ok(None);
        };
        let budget = Budget::new(self.read.unpacked);
        let Some(content) = unpack(&dict, &data, &budget)? else {
            return Ok(None);
        };
        let Some([a, b, c, d]) = self.rect(&dict, "BBox") else {
            return Ok(None);
        };
        let mut shape = Shape::blank(c - a, d - b);
        shape.seen = [a, b, c, d];
        let fine = shape.size().0 > 0.0 && shape.size().1 > 0.0;
        Ok(fine.then_some(Source {
            dict,
            content,
            shape,
        }))
    }

    pub fn rect(&self, dict: &Dict<'p>, name: &str) -> Option<[f64; 4]> {
        let all = self.pdf.file.find(dict, name);
        let all: Vec<f64> = all
            .list()?
            .iter()
            .filter_map(|o| self.pdf.file.follow(o).number())
            .filter(|n| n.is_finite())
            .collect();
        let [a, b, c, d] = <[f64; 4]>::try_from(all).ok()?;
        Some([a.min(c), b.min(d), a.max(c), b.max(d)])
    }

    pub fn font(&self, object: &Object<'p>, fonts: &mut Vec<Rc<Font<'p>>>) -> Rc<Font<'p>> {
        if let Some(known) = fonts.iter().find(|f| f.object == *object) {
            return known.clone();
        }
        let dict = dict_of(self.pdf.file.follow(object));
        let table = |data: &[u8]| {
            CMap::parse(data, |name: CMapName<'_>| encoding(name))
                .map(|t| Codes::Table(Box::new(t)))
        };
        let codes = if dict.is("Subtype", "Type0") {
            match self.pdf.file.find(&dict, "Encoding") {
                Object::Name(name) => match &*name {
                    b"Identity-H" | b"Identity-V" => {
                        Some(Codes::Table(Box::new(CMap::identity_h())))
                    }
                    name => encoding(CMapName::from_bytes(name)).and_then(table),
                },
                Object::Stream(dict, data) => {
                    let budget = Budget::new(self.read.unpacked);
                    unpack(&dict, &data, &budget)
                        .ok()
                        .flatten()
                        .and_then(|d| table(&d))
                }
                _ => None,
            }
        } else {
            None
        };
        let font = Rc::new(Font {
            key: fonts.len(),
            object: object.clone(),
            codes: codes.unwrap_or(Codes::One),
        });
        fonts.push(font.clone());
        font
    }

    /// Whether what is painted with is a drawing of its own.
    pub fn tells(&self, op: &Op<'_>, uses: &Uses<'p>) -> bool {
        let pattern = op.name().and_then(|n| uses.find("Pattern", n));
        let pattern = dict_of(pattern.map(|o| self.pdf.file.follow(o)).unwrap_or_default());
        pattern.get("PatternType").and_then(Object::int) == Some(1)
            || self.is_mesh(&self.pdf.file.find(&pattern, "Shading"))
    }

    /// Whether colors go from point to point: a picture can be told that way.
    pub fn is_mesh(&self, shading: &Object<'p>) -> bool {
        let sort = shading
            .dict()
            .and_then(|d| self.pdf.file.find(d, "ShadingType").int());
        matches!(sort, Some(1 | 4..=7))
    }

    /// Reads all contents of a page.
    pub fn paper(&self, source: &Source<'p>) -> Result<Paper<'p>, Error> {
        let (width, height) = source.shape.size();
        let base = Affine::new([1.0, 0.0, 0.0, -1.0, 0.0, height])
            * Affine::new(source.shape.outwards().0);
        let around = Rect::new(0.0, 0.0, width, height);
        let own = self.names(source.dict.get("Resources").unwrap_or(&Object::Null));
        let mut paper = Paper {
            shape: source.shape,
            base,
            around,
            sheets: vec![Sheet {
                content: source.content.clone(),
                uses: Rc::new(Uses { own, above: None }),
                dict: None,
                from: None,
                start: State::new(base, around),
                kids: HashMap::new(),
                shown: HashMap::new(),
                edits: HashMap::new(),
                added: Vec::new(),
                leans: false,
                touched: false,
            }],
            marks: Vec::new(),
            shown: Vec::new(),
            fonts: Vec::new(),
            gone: Vec::new(),
            unread: false,
        };
        let budget = Budget::new(self.read.unpacked);
        self.expand(&mut paper, 0, &budget, 0)?;
        Ok(paper)
    }

    pub fn expand(
        &self,
        paper: &mut Paper<'p>,
        at: usize,
        budget: &Budget,
        deep: usize,
    ) -> Result<(), Error> {
        let Some(sheet) = paper.sheets.get_mut(at) else {
            return Ok(());
        };
        let content = std::mem::take(&mut sheet.content);
        let uses = sheet.uses.clone();
        let mut walk = Walk::new(sheet.start.clone());
        let mut open: Vec<Option<usize>> = Vec::new();
        for op in Ops::new(&content) {
            let mut fonts = std::mem::take(&mut paper.fonts);
            walk.step(&op, &uses, self, &mut fonts)?;
            paper.fonts = fonts;
            let mut leans = false;
            for (sort, name) in named(&op) {
                leans |= !uses
                    .own
                    .get(sort.as_bytes())
                    .is_some_and(|n| n.contains_key(name))
                    && uses.above.is_some();
            }
            if leans && let Some(sheet) = paper.sheets.get_mut(at) {
                sheet.leans = true;
            }
            match op.verb {
                b"BMC" | b"BDC" => {
                    let said = match op.told.last() {
                        Some(Object::Dict(own)) => Object::Dict(own.clone()).owned(),
                        Some(Object::Name(_)) if op.verb == b"BDC" => {
                            let found = op.name().and_then(|n| uses.find("Properties", n));
                            found.map(|o| self.pdf.file.follow(o)).unwrap_or_default()
                        }
                        _ => Object::Null,
                    };
                    let layer = match (&op.told[..], op.name()) {
                        ([Object::Name(tag), _], Some(name)) if **tag == *b"OC" => {
                            uses.find("Properties", name).cloned()
                        }
                        _ => None,
                    };
                    open.push(Some(paper.marks.len()));
                    paper.marks.push(Mark {
                        sheet: at,
                        from: op.number,
                        to: usize::MAX,
                        said: dict_of(said),
                        layer,
                        shown: (paper.shown.len(), usize::MAX),
                    });
                }
                b"EMC" => {
                    if let Some(mark) = open.pop().flatten().and_then(|n| paper.marks.get_mut(n)) {
                        mark.to = op.number;
                        mark.shown.1 = paper.shown.len();
                    }
                }
                b"Tj" | b"TJ" | b"'" | b"\"" => {
                    let split = |o: &Object<'_>| match (&walk.now.font, o.text()) {
                        (_, None) => 0,
                        (Some(font), Some(text)) => font.split(text).len(),
                        (None, Some(text)) => text.len(),
                    };
                    let count = told(&op).iter().map(split).sum();
                    let number = paper.shown.len();
                    paper.shown.push(Shown {
                        sheet: at,
                        step: op.number,
                        count,
                        mode: walk.now.mode,
                        gone: vec![false; count],
                    });
                    if let Some(sheet) = paper.sheets.get_mut(at) {
                        sheet.shown.insert(op.number, number);
                    }
                }
                b"Do" | b"gs" => {
                    let kid = if op.verb == b"Do" {
                        op.name().and_then(|n| uses.find("XObject", n)).cloned()
                    } else {
                        let state = op.name().and_then(|n| uses.find("ExtGState", n));
                        let state =
                            dict_of(state.map(|o| self.pdf.file.follow(o)).unwrap_or_default());
                        self.pdf
                            .file
                            .find(&state, "SMask")
                            .dict()
                            .and_then(|m| m.get("G"))
                            .cloned()
                    };
                    let number = kid.as_ref().and_then(Object::reference);
                    let Object::Stream(dict, data) =
                        kid.map(|o| self.pdf.file.follow(&o)).unwrap_or_default()
                    else {
                        continue;
                    };
                    if !dict.is("Subtype", "Form") {
                        continue;
                    }
                    // One that uses itself.
                    let mut above = Some(at);
                    let mut turns = false;
                    while let Some(sheet) = above.and_then(|n| paper.sheets.get(n)) {
                        turns |= number.is_some() && sheet.from.map(|f| f.0) == number;
                        above = sheet.from.map(|f| f.1);
                    }
                    if turns {
                        continue;
                    }
                    if deep > DEEPEST || paper.sheets.len() > MOST_SHEETS {
                        return Err(Error::TooLarge(Limit::Unpacked));
                    }
                    let content = unpack(&dict, &data, budget)?.ok_or(Error::Damaged)?;
                    let mut start = walk.now.clone();
                    let turn: Vec<f64> = self
                        .pdf
                        .file
                        .find(&dict, "Matrix")
                        .list()
                        .unwrap_or_default()
                        .iter()
                        .filter_map(|o| self.pdf.file.follow(o).number())
                        .collect();
                    if let Ok(turn) = <[f64; 6]>::try_from(turn) {
                        start.to *= Affine::new(turn);
                    }
                    if let Some([a, b, c, d]) = self.rect(&dict, "BBox") {
                        let own = start.to.transform_rect_bbox(Rect::new(a, b, c, d));
                        start.clip = start.clip.intersect(own);
                    }
                    let own = self.names(dict.get("Resources").unwrap_or(&Object::Null));
                    let kid = paper.sheets.len();
                    paper.sheets.push(Sheet {
                        content,
                        uses: Rc::new(Uses {
                            own,
                            above: Some(uses.clone()),
                        }),
                        dict: Some(dict),
                        from: Some((number.unwrap_or(0), at, op.number)),
                        start,
                        kids: HashMap::new(),
                        shown: HashMap::new(),
                        edits: HashMap::new(),
                        added: Vec::new(),
                        leans: false,
                        touched: false,
                    });
                    if let Some(sheet) = paper.sheets.get_mut(at) {
                        sheet.kids.insert(op.number, kid);
                    }
                    self.expand(paper, kid, budget, deep + 1)?;
                }
                _ => {}
            }
        }
        let shown = paper.shown.len();
        for mark in open.into_iter().flatten() {
            if let Some(mark) = paper.marks.get_mut(mark) {
                mark.shown.1 = shown;
            }
        }
        if let Some(sheet) = paper.sheets.get_mut(at) {
            sheet.content = content;
        }
        Ok(())
    }

    /// A copy of a paper with nothing but its letters, all of them to be seen, each step marked with its number.
    pub fn copy(&self, paper: &Paper<'p>) -> Result<Vec<u8>, Error> {
        let mut changed = HashMap::new();
        let mut page = Dict::default();
        for (at, sheet) in paper.sheets.iter().enumerate() {
            let mut out = Vec::new();
            let mut fonts = Dict::default();
            let mut states = Dict::default();
            let mut kids = Dict::default();
            for op in Ops::new(&sheet.content) {
                match op.verb {
                    b"q" | b"Q" | b"cm" | b"BT" | b"ET" | b"Td" | b"TD" | b"Tm" | b"T*" | b"Tc"
                    | b"Tw" | b"Tz" | b"TL" | b"Ts" => op.write(&mut out),
                    b"Tf" => {
                        op.write(&mut out);
                        if let Some(Object::Name(name)) = op.told.first() {
                            let known = fonts.0.iter().any(|(n, _): &(Cow<'_, [u8]>, _)| n == name);
                            let font = sheet
                                .uses
                                .find("Font", std::str::from_utf8(name).unwrap_or_default());
                            if let (false, Some(font)) = (known, font) {
                                fonts
                                    .0
                                    .push((name.clone().into_owned().into(), font.clone()));
                            }
                        }
                    }
                    b"gs" => {
                        let state = op.name().and_then(|n| sheet.uses.find("ExtGState", n));
                        let state =
                            dict_of(state.map(|o| self.pdf.file.follow(o)).unwrap_or_default());
                        if let (Some(font), Some(Object::Name(name))) =
                            (state.get("Font"), op.told.last())
                        {
                            let own = Dict::default().with("Font", font.clone());
                            states
                                .0
                                .push((name.clone().into_owned().into(), Object::Dict(own)));
                            op.write(&mut out);
                        }
                    }
                    b"Tj" | b"TJ" | b"'" | b"\"" => {
                        let number = sheet.shown.get(&op.number).copied().unwrap_or(0);
                        out.extend_from_slice(format!("/X <</MCID {number}>> BDC\n").as_bytes());
                        op.write(&mut out);
                        out.extend_from_slice(b"EMC\n");
                    }
                    _ => {}
                }
                if let Some(kid) = sheet.kids.get(&op.number) {
                    let name = fresh('F', *kid);
                    out.extend_from_slice(format!("q /{name} Do Q\n").as_bytes());
                    let number = u32::try_from(*kid)
                        .ok()
                        .and_then(|k| self.next.checked_add(k));
                    let number = number.ok_or(Error::TooLarge(Limit::Objects))?;
                    kids.0.push((name.into_bytes().into(), Object::Ref(number)));
                }
            }
            let uses = Dict::default()
                .with("Font", Object::Dict(fonts))
                .with("ExtGState", Object::Dict(states))
                .with("XObject", Object::Dict(kids));
            let number =
                self.next + u32::try_from(at).map_err(|_| Error::TooLarge(Limit::Objects))?;
            let mut dict = Dict::default();
            if let Some(own) = &sheet.dict {
                dict = Dict::default()
                    .with("Type", Object::name("XObject"))
                    .with("Subtype", Object::name("Form"));
                for name in ["BBox", "Matrix"] {
                    dict.set(name, self.pdf.file.find(own, name));
                }
                dict.set("Resources", Object::Dict(uses));
            } else {
                page = page
                    .with("Resources", Object::Dict(uses))
                    .with("Contents", Object::Ref(number));
            }
            changed.insert(number, Object::Stream(dict, out.into()));
        }
        self.alone(page, paper.shape, changed)
    }

    pub fn alone(
        &self,
        page: Dict<'p>,
        shape: Shape,
        changed: HashMap<u32, Object<'p>>,
    ) -> Result<Vec<u8>, Error> {
        let seen = Object::List(shape.seen.iter().map(|n| Object::Num(*n)).collect());
        let mut page = page
            .with("Type", Object::name("Page"))
            .with("MediaBox", seen.clone())
            .with("CropBox", seen);
        if shape.unit != 1.0 {
            page.set("UserUnit", Object::Num(shape.unit));
        }
        Builder::alone(self.pdf, page, shape, changed)
    }

    /// The words of a paper, and where each of its letters stands: also of those nobody sees.
    pub fn letters(&self, paper: &Paper<'p>) -> Result<(Vec<Run>, Vec<Spot>), Error> {
        if paper.shown.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }
        let bytes = self.copy(paper)?;
        check(&bytes, self.read.most())?;
        let mut reader = Reader::new(self.read.letters, With::Ink);
        interpret(bytes, paper.around, &mut reader)?;
        if reader.letters > reader.most {
            return Err(Error::TooLarge(Limit::Letters));
        }
        Ok((reader.runs, reader.spots))
    }
}

/// The names a step goes by, with their sorts.
pub(crate) fn named<'a>(op: &'a Op<'_>) -> Vec<(&'static str, &'a [u8])> {
    let sort = match op.verb {
        b"Do" => "XObject",
        b"gs" => "ExtGState",
        b"cs" | b"CS" => "ColorSpace",
        b"scn" | b"SCN" => "Pattern",
        b"sh" => "Shading",
        b"BDC" | b"DP" => "Properties",
        b"Tf" => "Font",
        b"BI" => {
            let dict = op.told.first().and_then(Object::dict);
            let space = dict.and_then(|d| d.get("ColorSpace"));
            return match space {
                Some(Object::Name(name)) => vec![("ColorSpace", &**name)],
                Some(Object::List(all)) => {
                    let names = all.iter().filter_map(|o| match o {
                        Object::Name(name) => Some(("ColorSpace", &**name)),
                        _ => None,
                    });
                    names.collect()
                }
                _ => Vec::new(),
            };
        }
        _ => return Vec::new(),
    };
    let which = if sort == "Font" {
        op.told.first()
    } else {
        op.told.last()
    };
    match which {
        Some(Object::Name(name)) => vec![(sort, &**name)],
        _ => Vec::new(),
    }
}

/// A name that nothing in a file has.
pub(crate) fn fresh(sort: char, n: usize) -> String {
    format!("Bk{sort}{n}")
}

impl Paper<'_> {
    /// Has a letter go.
    pub fn letter(&mut self, spot: &Spot) {
        let shown = usize::try_from(spot.by.0)
            .ok()
            .and_then(|n| self.shown.get_mut(n));
        if let Some(gone) = shown.and_then(|s| s.gone.get_mut(spot.by.1.wrapping_sub(1))) {
            *gone = true;
        }
    }
}
