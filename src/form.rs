//! The fields of a form: what they are called, what is in them, where they stand.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::error::{Error, Limit};
use crate::file::{File, Patience};
use crate::filter::{Budget, unpack};
use crate::object::{Dict, Object};
use crate::page::{MM, around, numbers, ordered, shared, upright};
use crate::pdf::{Pdf, dict_of, words};

/// How deep fields may be in others.
const DEEPEST: usize = 64;

/// What a field is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FieldKind {
    /// Text is written into it.
    Text,
    /// It is ticked or not.
    TickBox,
    /// Several buttons or boxes of which one is chosen.
    RoundButtons,
    /// One of a list that opens.
    DropDown,
    /// One or several of a list that is always seen.
    List,
    /// It does something, sends the form say. Nothing is filled in.
    PushButton,
    /// Somebody signs there.
    Signature,
}

/// What is in a field, or is to be.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Value {
    /// Text; of buttons, drop-downs and lists the value of the one that is chosen, empty for none.
    Text(String),
    /// Whether a box is ticked.
    Tick(bool),
    /// The values chosen of a list that lets one choose several.
    Several(Vec<String>),
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<String> for Value {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<bool> for Value {
    fn from(tick: bool) -> Self {
        Self::Tick(tick)
    }
}

impl From<Vec<String>> for Value {
    fn from(all: Vec<String>) -> Self {
        Self::Several(all)
    }
}

/// One of those a field lets one choose from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Choice {
    /// What is filled in, and read back.
    pub value: String,
    /// What people see in the list. Of buttons the same as the value.
    pub label: String,
}

/// Where a field stands. Lengths are millimetres, from the upper left of the page as it is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldPlace {
    /// The page, from 0.
    pub page: usize,
    /// From the left edge of the page.
    pub left: f64,
    /// From the upper edge of the page.
    pub top: f64,
    /// How wide it is.
    pub width: f64,
    /// How high it is.
    pub height: f64,
    /// Of round buttons: the value this one stands for.
    pub choice: String,
    /// It is there and not seen.
    pub hidden: bool,
}

/// A field of a form.
#[derive(Clone, PartialEq)]
pub struct Field {
    /// Its full name: those of the fields it is in, and its own, with points between.
    pub name: String,
    /// What it is.
    pub kind: FieldKind,
    /// What is in it, in the way it is filled in. Of a signature whether somebody signed; of a push button an empty text; of a password the password, if the file holds it.
    pub value: Value,
    /// What the form begins with.
    pub default: Value,
    /// What there is to choose from. Of a tick box the one it stands for.
    pub choices: Vec<Choice>,
    /// Of a list: several may be chosen.
    pub several: bool,
    /// Of a drop-down: other texts may be written into it.
    pub open: bool,
    /// Letters at most; none if the form does not say.
    pub longest: Option<usize>,
    /// It has a box for each letter, as many as [`Field::longest`] says.
    pub comb: bool,
    /// It takes several lines.
    pub lines: bool,
    /// The form asks for it.
    pub required: bool,
    /// People cannot change it. It can be filled in here.
    pub read_only: bool,
    /// What people write is not shown.
    pub password: bool,
    /// What people see when they point at it; often what it is for.
    pub tooltip: String,
    /// A script reckons its value from others. It is not run here.
    pub calculated: bool,
    /// A script checks what is written, or changes how it looks. It is not run here.
    pub scripted: bool,
    /// Where it stands: at several places if the same is asked for more than once, at none if it is on no page.
    pub places: Vec<FieldPlace>,
}

impl Field {
    /// Where each value stands in the list; of several that are equal the first.
    pub(crate) fn choice_places(&self) -> HashMap<&str, usize> {
        let all = self.choices.iter().enumerate().rev();
        all.map(|(n, c)| (c.value.as_str(), n)).collect()
    }
}

impl std::fmt::Debug for Field {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut out = f.debug_struct("Field");
        out.field("name", &self.name).field("kind", &self.kind);
        // Secrets do not go into logs.
        if !self.password {
            out.field("value", &self.value)
                .field("default", &self.default);
        }
        out.field("choices", &self.choices)
            .field("several", &self.several)
            .field("open", &self.open)
            .field("longest", &self.longest)
            .field("comb", &self.comb)
            .field("lines", &self.lines)
            .field("required", &self.required)
            .field("read_only", &self.read_only)
            .field("password", &self.password)
            .field("tooltip", &self.tooltip)
            .field("calculated", &self.calculated)
            .field("scripted", &self.scripted)
            .field("places", &self.places)
            .finish()
    }
}

/// One place of a field, as the file has it.
#[derive(Clone, Debug)]
pub(crate) struct Widget<'a> {
    pub number: u32,
    pub dict: Dict<'a>,
    /// What it is called when it is ticked.
    pub state: Vec<u8>,
    /// The value it stands for.
    pub choice: String,
    /// Whether it is hidden, printed, turned: a bit for each.
    pub flags: i64,
    /// Its rectangle on the page, and what of that people see; none if nothing.
    pub rect: [f64; 4],
    pub part: Option<[f64; 4]>,
}

impl Widget<'_> {
    /// How wide and high it is, if anything can be drawn in it: not in a point, nor in what is larger than any paper.
    pub fn size(&self) -> Option<(f64, f64)> {
        let [left, low, right, top] = self.rect;
        let fine = |n: f64| n > 0.0 && n < 1e5;
        Some((right - left, top - low)).filter(|(w, h)| fine(*w) && fine(*h))
    }

    /// Whether it is no more than a button on the screen, to print or to leave the form: nothing for the paper.
    pub fn is_for_screen(&self, kind: FieldKind) -> bool {
        kind == FieldKind::PushButton && self.flags & 0b100 == 0
    }
}

/// The flags of a note that hide it: always, or on the screen.
pub(crate) const HIDDEN: i64 = 0b10_0010;

/// A field, and what of the file belongs to it.
#[derive(Clone, Debug)]
pub(crate) struct Found<'a> {
    pub field: Field,
    /// The objects its value is written in: more than one if several fields go by one name.
    pub nodes: Vec<u32>,
    pub widgets: Vec<Widget<'a>>,
    /// How its text looks: names a typeface, its size and color.
    pub style: Vec<u8>,
    /// 0 to the left, 1 in the middle, 2 to the right.
    pub side: i64,
    /// The line of a list that is seen first.
    pub top: usize,
}

/// A form as the file has it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Form<'a> {
    pub dict: Dict<'a>,
    pub fields: Vec<Found<'a>>,
    /// Fields that hang in no other: those the form names, and those only a page does.
    pub roots: Vec<u32>,
    /// What hangs in each.
    pub kids: HashMap<u32, Vec<u32>>,
    /// The page each place of a field is on.
    pub pages: HashMap<u32, usize>,
    /// Places of fields that do not say of which kind they are.
    pub odd: Vec<u32>,
}

/// What a field may have from those it is in.
const HANDED_DOWN: [&str; 10] = [
    "FT", "Ff", "V", "DV", "DA", "Q", "MaxLen", "Opt", "TI", "TU",
];

/// A field with those it is in: what it does not say itself it has from them.
struct Chain<'a> {
    dict: Dict<'a>,
    above: Option<Rc<Chain<'a>>>,
}

impl<'a> Chain<'a> {
    fn new(dict: &Dict<'a>, above: Option<Rc<Self>>) -> Rc<Self> {
        let own = HANDED_DOWN
            .iter()
            .filter_map(|n| Some((Cow::Borrowed(n.as_bytes()), dict.get(n)?.clone())));
        let dict = Dict(own.collect());
        Rc::new(Self { dict, above })
    }

    fn get(&self, name: &str) -> Option<&Object<'a>> {
        let own = self.dict.get(name);
        own.or_else(|| self.above.as_ref().and_then(|a| a.get(name)))
    }
}

/// What still has to be looked at.
struct Next<'a> {
    number: u32,
    dict: Dict<'a>,
    above: Option<Rc<Chain<'a>>>,
    name: String,
    deep: usize,
}

/// A field before those of one name are put together.
struct Raw<'a> {
    number: u32,
    chain: Rc<Chain<'a>>,
    name: String,
    widgets: Vec<Widget<'a>>,
    /// The values its buttons stand for are said in a list.
    listed: bool,
}

/// Those of its places that are on a page, or say that they are to be.
fn places_of(raw: &Raw<'_>) -> Vec<u32> {
    let all = raw.widgets.iter();
    all.filter(|w| w.dict.is("Subtype", "Widget"))
        .map(|w| w.number)
        .collect()
}

fn int(file: &File, object: Option<&Object<'_>>) -> i64 {
    let n = object.and_then(|o| file.follow(o).number());
    n.unwrap_or(0.0) as i64
}

/// A name that people gave: in UTF-8 if it is any.
fn called(name: &[u8]) -> String {
    std::str::from_utf8(name).map_or_else(|_| words(name), str::to_owned)
}

/// Texts of a file, counted.
struct Texts<'a> {
    file: &'a File,
    budget: Budget,
    patience: Patience,
}

impl Texts<'_> {
    fn one(&self, object: &Object<'_>) -> Result<String, Error> {
        let text = match self.file.follow(object) {
            Object::Text(text) => {
                self.budget.take(text.len())?;
                words(&text)
            }
            Object::Stream(dict, data) => {
                let data = unpack(&dict, &data, &self.budget)?;
                words(&data.unwrap_or_default())
            }
            Object::Name(name) => {
                self.budget.take(name.len())?;
                called(&name)
            }
            _ => return Ok(String::new()),
        };
        if text.contains('\r') {
            return Ok(text.replace("\r\n", "\n").replace('\r', "\n"));
        }
        Ok(text)
    }

    fn all(&self, object: Option<&Object<'_>>) -> Result<Vec<String>, Error> {
        let object = object.map(|o| self.file.follow(o)).unwrap_or_default();
        match object {
            Object::Null => Ok(Vec::new()),
            Object::List(list) => {
                self.budget.take(list.len())?;
                let all = list.iter().map(|o| {
                    self.patience.check()?;
                    self.one(o)
                });
                all.collect()
            }
            other => Ok(vec![self.one(&other)?]),
        }
    }

    fn choices(&self, object: Option<&Object<'_>>) -> Result<Vec<Choice>, Error> {
        let list = object.map(|o| self.file.follow(o)).unwrap_or_default();
        let mut all = Vec::new();
        for item in list.list().unwrap_or_default() {
            self.budget.take(size_of::<Choice>())?;
            self.patience.check()?;
            let mut two = self.all(Some(item))?.into_iter();
            let value = two.next().unwrap_or_default();
            let label = two.next().unwrap_or_else(|| value.clone());
            all.push(Choice { value, label });
        }
        Ok(all)
    }
}

/// Whether something a field does is a script.
fn is_script(file: &File, does: &Object<'_>) -> bool {
    let does = dict_of(file.follow(does));
    does.is("S", "JavaScript")
}

/// What a box is called when it is ticked.
fn state(texts: &Texts<'_>, dict: &Dict<'_>) -> Result<Option<Vec<u8>>, Error> {
    let file = texts.file;
    texts.patience.check()?;
    let looks = dict_of(file.find(dict, "AP"));
    let mut all = Vec::new();
    for name in ["N", "D"] {
        if let Object::Dict(states) = file.find(&looks, name) {
            texts.budget.take(states.0.len())?;
            all.extend(states.0.into_iter().map(|(n, _)| n.into_owned()));
        }
    }
    let now = match file.find(dict, "AS") {
        Object::Name(now) if *now != *b"Off" => Some(now.into_owned()),
        _ => None,
    };
    let known = now.clone().filter(|n| all.contains(n));
    let any = || all.into_iter().find(|n| n != b"Off");
    Ok(known.or_else(any).or(now))
}

impl<'a> Form<'a> {
    /// The form of a file; an empty one if it has none.
    pub fn read(pdf: &'a Pdf) -> Result<Self, Error> {
        let file = &pdf.file;
        let root = dict_of(file.get(file.root));
        let mut form = Self {
            dict: dict_of(file.find(&root, "AcroForm")),
            ..Self::default()
        };
        if form.dict.0.is_empty() {
            return Ok(form);
        }
        let texts = Texts {
            file,
            budget: Budget::new(file.unpacked),
            patience: Patience::new(file),
        };
        let mut seen = HashSet::new();
        let mut raws = Vec::new();
        let named = file.find(&form.dict, "Fields");
        let named = named
            .list()
            .unwrap_or_default()
            .iter()
            .filter_map(Object::reference);
        for number in named {
            form.walk(&texts, number, &mut seen, &mut raws)?;
        }
        // Fields that only a page names: programs show them, too.
        for (n, leaf) in file.leaves.iter().enumerate() {
            let page = dict_of(file.get(leaf.number));
            let notes = file.find(&page, "Annots");
            let notes = notes.list().unwrap_or_default();
            texts.budget.take(notes.len())?;
            for number in notes.iter().filter_map(Object::reference) {
                texts.patience.check()?;
                if form.pages.contains_key(&number) {
                    continue;
                }
                let mut dict = dict_of(file.get(number));
                if !dict.is("Subtype", "Widget") {
                    continue;
                }
                form.pages.insert(number, n);
                if seen.contains(&number) {
                    continue;
                }
                let mut top = number;
                for _ in 0..DEEPEST {
                    let Some(above) = dict.get("Parent").and_then(Object::reference) else {
                        break;
                    };
                    texts.patience.check()?;
                    dict = dict_of(file.get(above));
                    if dict.0.is_empty() {
                        break;
                    }
                    top = above;
                }
                form.walk(&texts, top, &mut seen, &mut raws)?;
            }
        }
        form.together(pdf, &texts, raws)?;
        Ok(form)
    }

    /// Finds the fields under one.
    fn walk(
        &mut self,
        texts: &Texts<'a>,
        number: u32,
        seen: &mut HashSet<u32>,
        raws: &mut Vec<Raw<'a>>,
    ) -> Result<(), Error> {
        if !seen.insert(number) {
            return Ok(());
        }
        let file = texts.file;
        self.roots.push(number);
        let mut waiting = vec![Next {
            number,
            dict: dict_of(file.get(number)),
            above: None,
            name: String::new(),
            deep: 0,
        }];
        while let Some(Next {
            number,
            dict,
            above,
            mut name,
            deep,
        }) = waiting.pop()
        {
            if let Some(own) = dict.get("T") {
                let own = texts.one(own)?;
                if above.is_some() && !name.is_empty() {
                    name.push('.');
                }
                name.push_str(&own);
            }
            texts.budget.take(name.len())?;
            texts.patience.check()?;
            let mut widgets = Vec::new();
            let mut below = Vec::new();
            let kids = file.find(&dict, "Kids");
            let mut numbers = Vec::new();
            for kid in kids
                .list()
                .unwrap_or_default()
                .iter()
                .filter_map(Object::reference)
            {
                if !seen.insert(kid) {
                    continue;
                }
                if seen.len() > file.most {
                    return Err(Error::TooLarge(Limit::Objects));
                }
                let dict = dict_of(file.get(kid));
                if dict.is("Type", "Pages") || dict.is("Type", "Page") {
                    // A broken file has all kinds of things here.
                    continue;
                }
                numbers.push(kid);
                if dict.get("T").is_some() || dict.get("Kids").is_some() {
                    below.push((kid, dict));
                } else if dict.is("Subtype", "Widget") || dict.get("Rect").is_some() {
                    widgets.push((kid, dict));
                } else {
                    // Nothing is there.
                    numbers.pop();
                }
            }
            if !numbers.is_empty() {
                self.kids.insert(number, numbers);
            }
            let chain = Chain::new(&dict, above);
            let lowest = below.is_empty();
            if deep >= DEEPEST && !below.is_empty() {
                return Err(Error::TooLarge(Limit::Fields));
            }
            waiting.extend(below.into_iter().rev().map(|(number, dict)| Next {
                number,
                dict,
                above: Some(chain.clone()),
                name: name.clone(),
                deep: deep + 1,
            }));
            if widgets.is_empty() {
                if !lowest {
                    continue;
                }
                // It is a field and its only place in one.
                widgets.push((number, dict));
            }
            raws.push(Raw {
                number,
                chain,
                name,
                widgets: widgets
                    .into_iter()
                    .map(|(number, dict)| Widget {
                        number,
                        dict,
                        state: Vec::new(),
                        choice: String::new(),
                        flags: 0,
                        rect: [0.0; 4],
                        part: None,
                    })
                    .collect(),
                listed: false,
            });
            if raws.len() > file.fields {
                return Err(Error::TooLarge(Limit::Fields));
            }
        }
        Ok(())
    }

    /// Makes fields of what was found: those of one name are one field.
    fn together(
        &mut self,
        pdf: &'a Pdf,
        texts: &Texts<'a>,
        raws: Vec<Raw<'a>>,
    ) -> Result<(), Error> {
        let file = texts.file;
        let reckoned = file.find(&self.dict, "CO");
        let reckoned: HashSet<u32> = reckoned
            .list()
            .unwrap_or_default()
            .iter()
            .filter_map(Object::reference)
            .collect();
        let mut known: HashMap<(String, FieldKind), Vec<Raw<'a>>> = HashMap::new();
        let mut order = Vec::new();
        for mut raw in raws {
            let flags = int(file, raw.chain.get("Ff"));
            let sort = raw
                .chain
                .get("FT")
                .map(|o| file.follow(o))
                .unwrap_or_default();
            let kind = match &sort {
                Object::Name(n) => match &**n {
                    b"Tx" => FieldKind::Text,
                    b"Ch" if flags >> 17 & 1 == 1 => FieldKind::DropDown,
                    b"Ch" => FieldKind::List,
                    b"Btn" if flags >> 16 & 1 == 1 => FieldKind::PushButton,
                    b"Btn" if flags >> 15 & 1 == 1 => FieldKind::RoundButtons,
                    b"Btn" => FieldKind::TickBox,
                    b"Sig" => FieldKind::Signature,
                    _ => {
                        self.odd.extend(places_of(&raw));
                        continue;
                    }
                },
                _ => {
                    self.odd.extend(places_of(&raw));
                    continue;
                }
            };
            if matches!(kind, FieldKind::RoundButtons | FieldKind::TickBox) {
                let listed = texts.all(raw.chain.get("Opt"))?;
                raw.listed = listed.len() == raw.widgets.len();
                for (n, widget) in raw.widgets.iter_mut().enumerate() {
                    let own = state(texts, &widget.dict)?;
                    widget.state = own.unwrap_or_else(|| match kind {
                        // Nothing says it: what it is called is up to us.
                        FieldKind::TickBox => b"Yes".to_vec(),
                        _ => n.to_string().into_bytes(),
                    });
                    let said = listed.get(n).filter(|_| raw.listed);
                    widget.choice = said.cloned().unwrap_or_else(|| called(&widget.state));
                    if widget.choice.is_empty() {
                        // Empty is what stands for none.
                        widget.choice = n.to_string();
                    }
                }
            }
            let key = (raw.name.clone(), kind);
            let all = known.entry(key.clone()).or_default();
            if all.is_empty() {
                order.push(key);
            }
            all.push(raw);
        }
        for key in order {
            let Some(raws) = known.remove(&key) else {
                continue;
            };
            let (name, kind) = key;
            let found = self.field(pdf, texts, name, kind, raws, &reckoned)?;
            self.fields.push(found);
        }
        Ok(())
    }

    fn field(
        &self,
        pdf: &'a Pdf,
        texts: &Texts<'a>,
        name: String,
        kind: FieldKind,
        raws: Vec<Raw<'a>>,
        reckoned: &HashSet<u32>,
    ) -> Result<Found<'a>, Error> {
        let file = texts.file;
        let nodes: Vec<u32> = raws.iter().map(|r| r.number).collect();
        let chains: Vec<Rc<Chain<'a>>> = raws.iter().map(|r| r.chain.clone()).collect();
        let get = |name: &str| chains.iter().find_map(|c| c.get(name));
        let mut widgets: Vec<Widget<'a>> = raws.into_iter().flat_map(|r| r.widgets).collect();
        let flags = int(file, get("Ff"));
        let flag = |n: u32| flags >> (n - 1) & 1 == 1;
        // Boxes of one name that stand for different things exclude each other, as round buttons do.
        let mut kind = kind;
        if kind == FieldKind::TickBox
            && widgets
                .iter()
                .any(|w| Some(&w.state) != widgets.first().map(|w| &w.state))
        {
            kind = FieldKind::RoundButtons;
        }
        let several = kind == FieldKind::List && flag(22);
        let value = |name: &str| -> Result<Value, Error> {
            let object = get(name);
            Ok(match kind {
                FieldKind::PushButton => Value::Text(String::new()),
                FieldKind::Signature => {
                    Value::Tick(object.is_some_and(|o| file.follow(o).dict().is_some()))
                }
                FieldKind::TickBox | FieldKind::RoundButtons => {
                    let object = object.map(|o| file.follow(o)).unwrap_or_default();
                    let mut on: Option<&Widget<'a>> = None;
                    let mut off = false;
                    if let Object::Name(state) | Object::Text(state) = &object {
                        on = widgets.iter().find(|w| w.state == **state);
                        off = **state == *b"Off";
                    }
                    if on.is_none() && !off && name == "V" {
                        // Nothing says it but what is shown.
                        on = widgets.iter().find(|w| {
                            matches!(file.find(&w.dict, "AS"), Object::Name(n) if w.state == *n)
                        });
                    }
                    match kind {
                        FieldKind::TickBox => Value::Tick(on.is_some()),
                        _ => Value::Text(on.map(|w| w.choice.clone()).unwrap_or_default()),
                    }
                }
                FieldKind::Text => Value::Text(object.map_or(Ok(String::new()), |o| texts.one(o))?),
                FieldKind::DropDown | FieldKind::List => {
                    let mut all = texts.all(object)?;
                    if several {
                        all.retain(|v| !v.is_empty());
                        Value::Several(all)
                    } else {
                        Value::Text(if all.is_empty() {
                            String::new()
                        } else {
                            all.swap_remove(0)
                        })
                    }
                }
            })
        };
        let (now, default) = (value("V")?, value("DV")?);
        let choices = match kind {
            FieldKind::DropDown | FieldKind::List => texts.choices(get("Opt"))?,
            FieldKind::TickBox | FieldKind::RoundButtons => {
                let mut seen = HashSet::new();
                let all = widgets
                    .iter()
                    .map(|w| &w.choice)
                    .filter(|c| seen.insert(*c));
                all.map(|c| Choice {
                    value: c.clone(),
                    label: c.clone(),
                })
                .collect()
            }
            _ => Vec::new(),
        };
        // What it does: when others change, and when somebody writes into it or presses it.
        let mut calculated = nodes.iter().any(|n| reckoned.contains(n));
        let mut scripted = false;
        let mut look = |dict: &Dict<'a>| -> Result<(), Error> {
            texts.patience.check()?;
            let all = dict_of(file.find(dict, "AA"));
            let is = |name: &str| all.get(name).is_some_and(|o| is_script(file, o));
            calculated |= is("C");
            scripted |= ["K", "F", "V"].into_iter().any(is);
            scripted |=
                kind != FieldKind::PushButton && dict.get("A").is_some_and(|o| is_script(file, o));
            Ok(())
        };
        for number in &nodes {
            look(&dict_of(file.get(*number)))?;
        }
        for widget in &widgets {
            look(&widget.dict)?;
        }
        let longest = usize::try_from(int(file, get("MaxLen")))
            .ok()
            .filter(|n| *n > 0 && kind == FieldKind::Text);
        let lines = kind == FieldKind::Text && flag(13);
        let place = |w: &mut Widget<'a>| {
            w.flags = file.find(&w.dict, "F").int().unwrap_or(0);
            let rect = <[f64; 4]>::try_from(numbers(file, &w.dict, "Rect")?).ok()?;
            w.rect = ordered(rect);
            let page = *self.pages.get(&w.number)?;
            let shape = pdf.shapes.get(page)?;
            let stands = upright(w.flags, shape.turn, w.rect);
            if w.size().is_some() && w.flags & HIDDEN == 0 {
                let seen = shared(around(stands, w.rect), shape.seen);
                let own = |part| stands.back().map(|back| around(back, part));
                w.part = seen.and_then(own);
            }
            let [a, b, c, d] = around(stands.then(shape.outwards()), w.rect);
            Some(FieldPlace {
                page,
                left: a / MM,
                top: (shape.size().1 - d) / MM,
                width: (c - a) / MM,
                height: (d - b) / MM,
                choice: if kind == FieldKind::RoundButtons {
                    w.choice.clone()
                } else {
                    String::new()
                },
                hidden: w.flags & HIDDEN != 0,
            })
        };
        let mut places = Vec::new();
        for widget in &mut widgets {
            texts.patience.check()?;
            places.extend(place(widget));
        }
        let field = Field {
            kind,
            value: now,
            default,
            choices,
            several,
            open: kind == FieldKind::DropDown && flag(19),
            longest,
            comb: longest.is_some() && flag(25) && !lines && !flag(14) && !flag(21),
            lines,
            required: flag(2),
            read_only: flag(1),
            password: kind == FieldKind::Text && flag(14),
            tooltip: get("TU").map_or(Ok(String::new()), |o| texts.one(o))?,
            calculated,
            scripted,
            places,
            name,
        };
        let style = get("DA")
            .or_else(|| self.dict.get("DA"))
            .map(|o| file.follow(o));
        let style = style.as_ref().and_then(Object::text).unwrap_or_default();
        texts.budget.take(style.len())?;
        let side = get("Q").or_else(|| self.dict.get("Q"));
        Ok(Found {
            field,
            style: style.to_vec(),
            side: int(file, side),
            top: usize::try_from(int(file, get("TI"))).unwrap_or(0),
            nodes,
            widgets,
        })
    }

    /// Whether the file is only the cover of a form of another kind, that Adobe's programs alone know.
    pub fn is_foreign(&self, pdf: &Pdf) -> bool {
        let root = dict_of(pdf.file.get(pdf.file.root));
        let draws = pdf.file.find(&root, "NeedsRendering") == Object::Bool(true);
        self.dict.get("XFA").is_some() && (draws || self.fields.is_empty())
    }

    /// Whether somebody signed it.
    pub fn is_signed(&self) -> bool {
        self.fields
            .iter()
            .any(|f| f.field.kind == FieldKind::Signature && f.field.value == Value::Tick(true))
    }

    /// Those that go when some places of fields go: a field without a place left, and what holds only such.
    pub fn gone(&self, places: &HashSet<u32>) -> HashSet<u32> {
        let mut gone = places.clone();
        // From what hangs lowest upwards: nothing is deeper than the limit.
        loop {
            let before = gone.len();
            let empty = self
                .kids
                .iter()
                .filter(|(_, kids)| kids.iter().all(|k| gone.contains(k)));
            let empty: Vec<u32> = empty.map(|(n, _)| *n).collect();
            gone.extend(empty);
            if gone.len() == before {
                return gone;
            }
        }
    }
}

impl Pdf {
    /// The fields of its form, in the order the file has them; none if it has no form. If the drawing of a field shows another value, this is the one the field says: see [`Pdf::differing`].
    pub fn fields(&self) -> Result<Vec<Field>, Error> {
        let form = Form::read(self)?;
        if form.is_foreign(self) {
            return Err(Error::Xfa);
        }
        Ok(form.fields.into_iter().map(|f| f.field).collect())
    }
}
