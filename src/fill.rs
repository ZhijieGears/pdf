//! Fills in the fields of a form, or makes them part of the page.

use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::build::Builder;
use crate::error::{Error, FieldFault, Why};
use crate::file::File;
use crate::font::Font;
use crate::form::{FieldKind, Form, Found, Value, Widget};
use crate::look::{Bad, Look, Painter, Seen};
use crate::object::{Dict, Object};
use crate::page::{numbers, rect};
use crate::pdf::{Pdf, dict_of, said};
use crate::pen::{Case, LOST, With, composed};
#[cfg(feature = "typefaces")]
use crate::typeface::Embedded;

/// Which fields become part of the page: what is in them is still seen, and nobody changes it in a field any more.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Flatten {
    /// None: the form can be filled in further.
    #[default]
    No,
    /// All, but for signatures that are still to be given.
    All,
    /// These, by their full names.
    These(Vec<String>),
}

/// How to fill in a form.
#[derive(Clone, Debug)]
pub struct FillOptions {
    /// Which fields become part of the page.
    pub flatten: Flatten,
    /// Text that does not fit into its field is made smaller, but not smaller than this, in points.
    pub smallest: f64,
    /// Letters at most, of all fields together.
    pub letters: usize,
}

impl Default for FillOptions {
    fn default() -> Self {
        Self {
            flatten: Flatten::No,
            smallest: 4.0,
            letters: 1_000_000,
        }
    }
}

/// What came of filling in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filled {
    /// The fields whose text does not fit, however small: not all of it is seen.
    pub cut: Vec<String>,
    /// The fields that were given a value, now or before, that is seen on no page: they are hidden, of no size, beside the page or nowhere at all, or their page was taken out.
    /// Where such a field becomes part of the page, or its page is out, the value is in the new file nowhere.
    pub unseen: Vec<String>,
}

/// What is shown in a place of a field.
#[derive(Clone, Debug)]
pub(crate) enum Shown<'a> {
    /// This; nothing where there is no room.
    Look(Option<Look<'a>>),
    /// Whether it is ticked, what that is called, and what both look like where the file has no look for it.
    Tick(bool, Vec<u8>, Option<Box<[Look<'a>; 2]>>),
}

/// What is to be changed in a form, ready to be written.
#[derive(Clone, Debug, Default)]
pub(crate) struct Fill<'a> {
    /// What each field was given, by its place in the form.
    pub asked: HashMap<usize, Value>,
    /// The pages on which all fields have a look now.
    pub pages: HashSet<usize>,
    /// The value of each field, by the objects it is written in, and which of a list are chosen.
    pub values: BTreeMap<u32, (Object<'a>, Option<Vec<usize>>)>,
    /// What each place of a field looks like.
    pub shown: BTreeMap<u32, Shown<'a>>,
    /// The places that become part of the page.
    pub flat: HashSet<u32>,
    /// Nothing is left of the form but what is still to be signed.
    pub all: bool,
    /// Somebody signed the file.
    pub signed: bool,
    /// Letters no typeface has, by the codes they are written with.
    pub lost: Vec<char>,
    /// The typefaces the looks use, by their numbers there.
    #[cfg(feature = "typefaces")]
    pub given: Vec<Option<Embedded>>,
}

impl Fill<'_> {
    /// Takes over what its looks were written with.
    pub fn finish(&mut self, case: &Case<'_>) -> Result<(), Error> {
        self.lost.clone_from(&case.lost);
        #[cfg(feature = "typefaces")]
        for sort in &case.given {
            self.given.push(sort.embed()?);
        }
        Ok(())
    }
}

/// Checks a value against its field, and brings it into the form it is written in.
pub(crate) fn fits(found: &Found<'_>, value: &Value) -> Result<Value, Why> {
    let field = &found.field;
    // The value as the list has it, also where that is written in letters of two parts, or this one is.
    let (places, alike) = (OnceCell::new(), OnceCell::new());
    let known = |one: &String| {
        let places = places.get_or_init(|| field.choice_places());
        if places.contains_key(one.as_str()) {
            return Some(one.clone());
        }
        let alike = alike.get_or_init(|| {
            let all = field.choices.iter().rev();
            all.map(|c| (composed(&c.value), &c.value))
                .collect::<HashMap<_, _>>()
        });
        alike.get(&composed(one)).map(|c| (*c).clone())
    };
    match (field.kind, value) {
        (FieldKind::Text, Value::Text(text)) => {
            if field.password {
                return Err(Why::Password);
            }
            let text = composed(text).replace("\r\n", "\n").replace('\r', "\n");
            if !field.lines && text.contains('\n') {
                return Err(Why::OneLine);
            }
            if let Some(most) = field.longest.filter(|n| text.chars().count() > *n) {
                return Err(Why::TooLong(most));
            }
            Ok(Value::Text(text))
        }
        (FieldKind::TickBox, Value::Tick(_)) => Ok(value.clone()),
        (FieldKind::RoundButtons | FieldKind::DropDown, Value::Text(one)) => match known(one) {
            Some(one) => Ok(Value::Text(one)),
            None if one.is_empty() || field.open => Ok(Value::Text(composed(one).into_owned())),
            None => Err(Why::NoChoice),
        },
        (FieldKind::List, Value::Text(_) | Value::Several(_)) => {
            let all = match value {
                Value::Several(all) => &all[..],
                Value::Text(one) if !one.is_empty() => std::slice::from_ref(one),
                _ => &[],
            };
            let all: Option<Vec<String>> = all.iter().map(known).collect();
            let all = all.ok_or(Why::NoChoice)?;
            match (field.several, &all[..]) {
                (true, _) => Ok(Value::Several(all)),
                (false, []) => Ok(Value::Text(String::new())),
                (false, [one]) => Ok(Value::Text(one.clone())),
                (false, _) => Err(Why::WrongKind),
            }
        }
        _ => Err(Why::WrongKind),
    }
}

/// Whether there is nothing in a field, or no tick.
fn is_empty(value: &Value) -> bool {
    match value {
        Value::Text(text) => text.is_empty(),
        Value::Tick(on) => !on,
        Value::Several(all) => all.is_empty(),
    }
}

/// Whether people see something of the value of a field on one of these pages.
fn is_seen(form: &Form<'_>, found: &Found<'_>, value: &Value, pages: &HashSet<usize>) -> bool {
    let shows = |w: &Widget<'_>| match value {
        // Of round buttons the one that is chosen.
        Value::Text(one) if found.field.kind == FieldKind::RoundButtons => w.choice == *one,
        _ => true,
    };
    let is_here = |w: &Widget<'_>| form.pages.get(&w.number).is_some_and(|p| pages.contains(p));
    let mut all = found.widgets.iter();
    all.any(|w| w.part.is_some() && is_here(w) && shows(w))
}

impl<'a> Builder<'a> {
    /// Fills in fields of the file that [`Builder::edit`] began with, by their full names. If anything is wrong, all that is wrong is told, and nothing is filled in.
    pub fn fill(
        &mut self,
        values: &[(&str, Value)],
        options: &FillOptions,
    ) -> Result<Filled, Error> {
        if !options.smallest.is_finite() || options.smallest <= 0.0 {
            return Err(Error::BadSize);
        }
        let Some(pdf) = self.files.first().copied().filter(|_| self.goes_on) else {
            let all = values.iter().map(|(name, _)| FieldFault {
                field: (*name).to_owned(),
                why: Why::Unknown,
                file: 0,
            });
            let all: Vec<FieldFault> = all.collect();
            return if all.is_empty() {
                Ok(Filled::default())
            } else {
                Err(Error::BadFields(all))
            };
        };
        let form = Form::read(pdf)?;
        if form.is_foreign(pdf) {
            return Err(Error::Xfa);
        }
        if !pdf.is_owner() && !pdf.rights().is_none_or(|r| r.fill) {
            return Err(Error::NotAllowed);
        }
        let mut names: HashMap<&str, Vec<usize>> = HashMap::new();
        for (n, found) in form.fields.iter().enumerate() {
            names.entry(&found.field.name).or_default().push(n);
        }
        let mut told = Told::default();
        let mut fill = Fill {
            signed: form.is_signed(),
            ..Fill::default()
        };
        for (name, value) in values {
            // Fields of different kinds may have one name: each takes what is for its kind.
            let mut fault = Some(Why::Unknown);
            for n in names.get(name).into_iter().flatten() {
                let Some(found) = form.fields.get(*n) else {
                    continue;
                };
                match (fits(found, value), &fault) {
                    (Ok(value), _) => {
                        fill.asked.insert(*n, value);
                        fault = None;
                    }
                    (Err(why), Some(Why::Unknown | Why::WrongKind)) => fault = Some(why),
                    (Err(_), _) => {}
                }
            }
            if let Some(why) = fault {
                told.fault(name, why);
            }
        }
        match &options.flatten {
            Flatten::No => {}
            Flatten::All => {
                let all = form.fields.iter().filter(|f| {
                    f.field.kind != FieldKind::Signature || f.field.value == Value::Tick(true)
                });
                fill.flat
                    .extend(all.flat_map(|f| f.widgets.iter().map(|w| w.number)));
                fill.flat.extend(&form.odd);
                fill.all = true;
            }
            Flatten::These(all) => {
                for name in all {
                    let Some(which) = names.get(name.as_str()) else {
                        told.fault(name, Why::Unknown);
                        continue;
                    };
                    let which = which.iter().filter_map(|n| form.fields.get(*n));
                    fill.flat
                        .extend(which.flat_map(|f| f.widgets.iter().map(|w| w.number)));
                }
            }
        }
        let pages: HashSet<usize> = self.pages_of(0).collect();
        #[cfg(feature = "typefaces")]
        let typefaces = self.typefaces.clone();
        #[allow(unused_mut, reason = "without typefaces nothing is put into it")]
        let mut case = Case::new(options.letters);
        #[cfg(feature = "typefaces")]
        if let Some(typefaces) = &typefaces {
            case.given = typefaces.sorts();
        }
        let mut painter = Painter::new(&pdf.file, &form.dict, case, options.smallest);
        // Nobody draws the fields later on: those that have no look yet get theirs now.
        let before: HashSet<usize> = self.fills.iter().flat_map(|f| &f.pages).copied().collect();
        fill.pages = pages.difference(&before).copied().collect();
        let known = |n: usize| self.fills.iter().any(|f| f.asked.contains_key(&n));
        draw(&mut painter, &form, known, &mut fill, &mut told)?;
        if !told.faults.is_empty() {
            return Err(Error::BadFields(told.faults));
        }
        fill.finish(&painter.case)?;
        for (n, value) in &fill.asked {
            let Some(found) = form.fields.get(*n) else {
                continue;
            };
            let written = written(found, value);
            fill.values
                .extend(found.nodes.iter().map(|n| (*n, written.clone())));
        }
        self.fills.push(fill);
        let mut unseen = Vec::new();
        for (n, found) in form.fields.iter().enumerate() {
            let value = self.fills.iter().rev().find_map(|f| f.asked.get(&n));
            if value.is_some_and(|v| !is_empty(v) && !is_seen(&form, found, v, &pages)) {
                unseen.push(found.field.name.clone());
            }
        }
        Ok(Filled {
            cut: told.cut,
            unseen,
        })
    }
}

/// What the caller is told when all is drawn.
#[derive(Debug, Default)]
pub(crate) struct Told {
    pub faults: Vec<FieldFault>,
    cut: Vec<String>,
}

impl Told {
    fn fault(&mut self, field: &str, why: Why) {
        self.faults.push(FieldFault {
            field: field.to_owned(),
            why,
            file: 0,
        });
    }
}

/// Draws the fields that get a value, and on the pages asked for those that have one, or a frame, and no look. Not those whose value is known by now.
pub(crate) fn draw<'a>(
    painter: &mut Painter<'a, '_>,
    form: &Form<'a>,
    known: impl Fn(usize) -> bool,
    fill: &mut Fill<'a>,
    told: &mut Told,
) -> Result<(), Error> {
    let file = painter.file;
    let stale = is_stale(file, &form.dict);
    for (n, found) in form.fields.iter().enumerate() {
        let field = &found.field;
        let own = fill.asked.get(&n);
        if own.is_none() && known(n) {
            continue;
        }
        let empty = field.value == Value::Text(String::new()) && field.kind != FieldKind::List;
        let mut whole = true;
        let value = own.unwrap_or(&field.value);
        let seen = Seen::new(field, value);
        for widget in &found.widgets {
            painter.patience.check()?;
            // What does not come onto the page need not be drawn.
            let is_left_out = widget.is_for_screen(field.kind) && !painter.case.boxes;
            if fill.flat.contains(&widget.number) && (is_left_out || widget.part.is_none()) {
                continue;
            }
            let has_look = !lacks_look(file, &widget.dict, &widget.state);
            if own.is_none() {
                let page = form.pages.get(&widget.number);
                let is_here = page.is_some_and(|p| fill.pages.contains(p));
                if !is_here || (has_look && !stale) {
                    continue;
                }
            }
            let shown = match field.kind {
                // Nothing changes what is on a button.
                FieldKind::PushButton if has_look => continue,
                FieldKind::Signature => continue,
                FieldKind::Text | FieldKind::DropDown | FieldKind::List | FieldKind::PushButton => {
                    // Nothing in it, and nothing to be seen of it.
                    if own.is_none() && empty && !stale && !painter.is_framed(widget) {
                        continue;
                    }
                    match painter.text(found, widget, &seen) {
                        Ok(made) => {
                            // Of one that is not seen at all this is not said.
                            whole &= widget.part.is_none() || made.as_ref().is_none_or(|(_, w)| *w);
                            Shown::Look(made.map(|(look, _)| look))
                        }
                        Err(Bad::Letters(letters)) => {
                            told.fault(&field.name, Why::NoLetters(letters));
                            break;
                        }
                        Err(Bad::Error(error)) => return Err(error),
                    }
                }
                FieldKind::TickBox | FieldKind::RoundButtons => {
                    let on = match value {
                        Value::Tick(on) => *on,
                        Value::Text(one) => !one.is_empty() && *one == widget.choice,
                        Value::Several(_) => false,
                    };
                    let own = match [true, false].map(|on| painter.tick(found, widget, on)) {
                        [Some(a), Some(b)] if !has_look => Some(Box::new([a, b])),
                        _ => None,
                    };
                    Shown::Tick(on, widget.state.clone(), own)
                }
            };
            fill.shown.insert(widget.number, shown);
        }
        if !whole {
            told.cut.push(field.name.clone());
        }
    }
    Ok(())
}

/// Whether a file asks programs to draw its fields anew: what is there may be out of date.
pub(crate) fn is_stale(file: &File, form: &Dict<'_>) -> bool {
    file.find(form, "NeedAppearances") == Object::Bool(true)
}

/// Whether a file has no look for a place of a field, or none for this state of it.
pub(crate) fn lacks_look(file: &File, dict: &Dict<'_>, state: &[u8]) -> bool {
    let looks = dict_of(file.find(dict, "AP"));
    let is_look = |o: &Object<'_>| {
        let Object::Stream(dict, _) = file.follow(o) else {
            return false;
        };
        // One that does not say how large it is, is drawn by some programs and not by others.
        numbers(file, &dict, "BBox").is_some_and(|b| b.len() == 4)
    };
    match file.find(&looks, "N") {
        Object::Dict(states) => !states.0.iter().any(|(n, o)| **n == *state && is_look(o)),
        one => !state.is_empty() || !is_look(&one),
    }
}

/// A value as the file has it, with the places in the list of those chosen.
pub(crate) fn written(found: &Found<'_>, value: &Value) -> (Object<'static>, Option<Vec<usize>>) {
    let field = &found.field;
    let state = |on: Option<&Vec<u8>>| {
        let state = on.map_or(&b"Off"[..], |s| s);
        Object::Name(state.to_vec().into())
    };
    match (field.kind, value) {
        (FieldKind::TickBox, Value::Tick(on)) => (
            state(found.widgets.first().filter(|_| *on).map(|w| &w.state)),
            None,
        ),
        (FieldKind::RoundButtons, Value::Text(one)) => {
            let on = found
                .widgets
                .iter()
                .find(|w| !one.is_empty() && w.choice == *one);
            (state(on.map(|w| &w.state)), None)
        }
        (FieldKind::List, _) => {
            let all = match value {
                Value::Several(all) => &all[..],
                Value::Text(one) => std::slice::from_ref(one),
                Value::Tick(_) => &[],
            };
            let known = field.choice_places();
            // In the order the list has them, and each once.
            let places = all.iter().filter_map(|v| known.get(v.as_str()).copied());
            let places: BTreeSet<usize> = places.collect();
            let places: Vec<usize> = places.into_iter().collect();
            let all = places.iter().filter_map(|n| field.choices.get(*n));
            let all: Vec<&String> = all.map(|c| &c.value).collect();
            let object = match &all[..] {
                [] => Object::Null,
                [one] => said(one),
                _ => Object::List(all.iter().map(|v| said(v)).collect()),
            };
            (object, Some(places))
        }
        (_, Value::Text(text)) => (said(text), None),
        _ => (Object::Null, None),
    }
}

/// New objects for a file, by the numbers that file has: some have a new number, from the highest downwards.
#[derive(Debug, Default)]
pub(crate) struct Changes<'a> {
    pub objects: HashMap<u32, Object<'a>>,
    /// What does not come along.
    pub gone: HashSet<u32>,
    /// The form as it is now; nothing in it if no field is left. None if it stays as it was.
    pub form: Option<Dict<'a>>,
    /// The pages on which every field that has a value has a look.
    pub pages: HashSet<usize>,
    /// The fields that were given a value, by their places in the form.
    asked: HashSet<usize>,
    count: u32,
}

impl<'a> Changes<'a> {
    pub fn add(&mut self, object: Object<'a>) -> Object<'a> {
        self.count += 1;
        let number = u32::MAX - self.count;
        self.objects.insert(number, object);
        Object::Ref(number)
    }

    /// Takes the signatures out: their fields stay.
    pub fn unsign(&mut self, pdf: &'a Pdf) -> Result<(), Error> {
        let form = Form::read(pdf)?;
        if !form.is_signed() {
            return Ok(());
        }
        let own = form.fields.iter();
        let own = own.filter(|f| f.field.kind == FieldKind::Signature);
        let mut seen = HashSet::new();
        for node in own.flat_map(|f| &f.nodes) {
            // It may be written in a field above.
            let mut at = Some(*node);
            while let Some(number) = at.filter(|n| seen.insert(*n)) {
                let mut dict = self.dict(&pdf.file, number);
                at = dict.get("Parent").and_then(Object::reference);
                if dict.get("V").is_some() {
                    dict.remove("V");
                    at = None;
                }
                self.objects.insert(number, Object::Dict(dict));
            }
        }
        // It says that there are signatures, and that nobody is to write the file anew.
        let mut dict = self.form.take().unwrap_or(form.dict);
        dict.remove("SigFlags");
        self.form = Some(dict);
        Ok(())
    }

    /// An object as it is now, to be changed.
    pub fn dict(&mut self, file: &'a File, number: u32) -> Dict<'a> {
        dict_of(
            self.objects
                .remove(&number)
                .unwrap_or_else(|| file.get(number)),
        )
    }

    /// Writes a typeface whose letters have codes of two bytes, and which they stand for.
    fn composite(&mut self, name: Object<'a>, letters: Dict<'a>, texts: &[String]) -> Object<'a> {
        let map = Object::Stream(Dict::default(), Cow::Owned(told(texts)));
        composite(name, letters, map, |object| self.add(object))
    }

    /// Writes down a fill: values, looks and typefaces.
    pub fn put(&mut self, file: &'a File, fill: &Fill<'a>, every: &Object<'a>) {
        self.pages.extend(&fill.pages);
        self.asked.extend(fill.asked.keys());
        #[cfg(feature = "typefaces")]
        let given: Vec<Object<'a>> = fill
            .given
            .iter()
            .map(|e| e.as_ref().map_or(Object::Null, |e| self.typeface(e)))
            .collect();
        // Named only: nothing is drawn with it, and those who read the page find the letters.
        let lost = if fill.lost.len() > 1 {
            let texts: Vec<String> = fill.lost.iter().map(|c| c.to_string()).collect();
            let letters = Dict::default()
                .with("Subtype", Object::name("CIDFontType2"))
                .with("DW", Object::Num(LOST));
            self.composite(Object::name("Lost"), letters, &texts)
        } else {
            Object::Null
        };
        let font = |with: With, own: &Object<'a>| match with {
            With::Own => own.clone(),
            #[cfg(feature = "typefaces")]
            With::Given(n) => given.get(n).cloned().unwrap_or_default(),
            With::Helvetica => every.clone(),
            With::Nothing => lost.clone(),
        };
        for (number, shown) in &fill.shown {
            let mut dict = self.dict(file, *number);
            let mut write = |look: &Look<'a>| {
                let mut uses = look.uses.clone();
                let mut fonts = dict_of(file.find(&uses, "Font"));
                for (name, with) in &look.with {
                    fonts.0.retain(|(n, _)| **n != *name.as_bytes());
                    fonts.0.push((
                        Cow::Owned(name.clone().into_bytes()),
                        font(*with, &look.own),
                    ));
                }
                if !fonts.0.is_empty() {
                    uses.set("Font", Object::Dict(fonts));
                }
                let mut dict = Dict::default()
                    .with("Type", Object::name("XObject"))
                    .with("Subtype", Object::name("Form"))
                    .with("BBox", rect(look.around))
                    .with("Resources", Object::Dict(uses));
                if let Some(matrix) = look.matrix {
                    dict.set("Matrix", Object::List(matrix.0.map(Object::Num).to_vec()));
                }
                self.add(Object::Stream(dict, Cow::Owned(look.content.clone())))
            };
            match shown {
                Shown::Look(None) => {
                    dict.remove("AP");
                }
                Shown::Look(Some(look)) => {
                    let look = write(look);
                    dict.set("AP", Object::Dict(Dict::default().with("N", look)));
                }
                Shown::Tick(on, state, own) => {
                    if let Some(own) = own {
                        let [yes, no] = &**own;
                        let states = vec![
                            (Cow::Owned(state.clone()), write(yes)),
                            (Cow::Borrowed(&b"Off"[..]), write(no)),
                        ];
                        dict.set(
                            "AP",
                            Object::Dict(Dict::default().with("N", Object::Dict(Dict(states)))),
                        );
                    }
                    let now = if *on { state.clone() } else { b"Off".to_vec() };
                    dict.set("AS", Object::Name(Cow::Owned(now)));
                }
            }
            let above = dict.get("Parent").and_then(Object::reference);
            if dict.get("T").is_none() && above.is_some_and(|n| fill.values.contains_key(&n)) {
                // The value is in the field above.
                dict.remove("V");
            }
            self.objects.insert(*number, Object::Dict(dict));
        }
        for (number, (value, places)) in &fill.values {
            let mut dict = self.dict(file, *number);
            // The same with its fonts and colors, and the places of what was chosen: both of the old value.
            for name in ["V", "RV", "I"] {
                dict.remove(name);
            }
            if *value != Object::Null {
                dict.set("V", value.clone());
            }
            if let Some(places) = places.as_ref().filter(|p| !p.is_empty()) {
                let places = places.iter().map(|n| Object::Int(*n as i64));
                dict.set("I", Object::List(places.collect()));
            }
            self.objects.insert(*number, Object::Dict(dict));
        }
    }
}

#[cfg(feature = "typefaces")]
impl<'a> Changes<'a> {
    /// Puts the letters used of a typeface into the file.
    fn typeface(&mut self, own: &Embedded) -> Object<'a> {
        use sha2::{Digest, Sha256};
        // Parts of one typeface are told apart by six letters before its name.
        let hash = Sha256::digest(&own.data);
        let tag: String = hash
            .iter()
            .take(6)
            .map(|b| char::from(b'A' + b % 26))
            .collect();
        let plain: String = own
            .name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect();
        let name = || Object::Name(Cow::Owned(format!("{tag}+{plain}").into_bytes()));
        let mut file = Dict::default();
        if own.cff {
            file.set("Subtype", Object::name("CIDFontType0C"));
        }
        let file = self.add(Object::Stream(file, Cow::Owned(own.data.clone())));
        let whole = |n: f64| Object::Int(n.round() as i64);
        let described = Dict::default()
            .with("Type", Object::name("FontDescriptor"))
            .with("FontName", name())
            // Letters of its own order, and nothing said of how they look.
            .with("Flags", Object::Int(4))
            .with("FontBBox", Object::List(own.shape.map(whole).to_vec()))
            .with("ItalicAngle", Object::Int(0))
            .with("Ascent", whole(own.rise.0))
            .with("Descent", whole(own.rise.1))
            .with("CapHeight", whole(own.rise.0))
            .with("StemV", Object::Int(80))
            .with(if own.cff { "FontFile3" } else { "FontFile2" }, file);
        let described = self.add(Object::Dict(described));
        let widths = own.widths.iter().map(|w| Object::Num(*w)).collect();
        let mut letters = Dict::default()
            .with(
                "Subtype",
                Object::name(if own.cff {
                    "CIDFontType0"
                } else {
                    "CIDFontType2"
                }),
            )
            .with("FontDescriptor", described)
            .with("DW", Object::Int(1000))
            .with(
                "W",
                Object::List(vec![Object::Int(0), Object::List(widths)]),
            );
        if !own.cff {
            letters.set("CIDToGIDMap", Object::name("Identity"));
        }
        self.composite(name(), letters, &own.texts)
    }
}

/// Writes a typeface whose letters have codes of two bytes, with what tells which they stand for.
pub(crate) fn composite<'a>(
    name: Object<'a>,
    letters: Dict<'a>,
    map: Object<'a>,
    mut add: impl FnMut(Object<'a>) -> Object<'a>,
) -> Object<'a> {
    let text = |t: &'static str| Object::Text(Cow::Borrowed(t.as_bytes()));
    let order = Dict::default()
        .with("Registry", text("Adobe"))
        .with("Ordering", text("Identity"))
        .with("Supplement", Object::Int(0));
    let letters = letters
        .with("Type", Object::name("Font"))
        .with("BaseFont", name.clone())
        .with("CIDSystemInfo", Object::Dict(order));
    let letters = add(Object::Dict(letters));
    let map = add(map);
    add(Object::Dict(
        Dict::default()
            .with("Type", Object::name("Font"))
            .with("Subtype", Object::name("Type0"))
            .with("BaseFont", name)
            .with("Encoding", Object::name("Identity-H"))
            .with("DescendantFonts", Object::List(vec![letters]))
            .with("ToUnicode", map),
    ))
}

/// Which letters the codes of a typeface stand for, for those who copy or look for text.
pub(crate) fn told(texts: &[String]) -> Vec<u8> {
    let mut out = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
        /CIDSystemInfo <</Registry (Adobe) /Ordering (UCS) /Supplement 0>> def\n\
        /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
        1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let all: Vec<(usize, &String)> = texts
        .iter()
        .enumerate()
        .filter(|(_, t)| !t.is_empty())
        .collect();
    // No more than a hundred in one list: the format has it so.
    for part in all.chunks(100) {
        out.push_str(&format!("{} beginbfchar\n", part.len()));
        for (code, text) in part {
            let units: String = text.encode_utf16().map(|n| format!("{n:04X}")).collect();
            out.push_str(&format!("<{code:04X}> <{units}>\n"));
        }
        out.push_str("endbfchar\n");
    }
    out.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    out.into_bytes()
}

/// What changes in a file that goes on: what was filled in, and the fields whose pages are not there any more.
pub(crate) fn changes<'a>(
    pdf: &'a Pdf,
    fills: &[Fill<'a>],
    pages: &HashSet<usize>,
) -> Result<Changes<'a>, Error> {
    let file = &pdf.file;
    let mut changes = Changes::default();
    let whole = (0..pdf.shapes.len()).all(|n| pages.contains(&n));
    if whole && fills.is_empty() {
        return Ok(changes);
    }
    let form = Form::read(pdf)?;
    if form.fields.is_empty() {
        return Ok(changes);
    }
    let every = changes.add(Object::Dict(Font::helvetica_dict()));
    for fill in fills {
        changes.put(file, fill, &every);
    }
    let lost = form
        .pages
        .iter()
        .filter(|(_, page)| !pages.contains(page))
        .map(|(n, _)| *n);
    let flat = fills.iter().flat_map(|f| &f.flat).copied();
    let gone = form.gone(&lost.chain(flat).collect());
    let stays = |o: &Object<'_>| o.reference().is_some_and(|n| !gone.contains(&n));
    for (above, kids) in &form.kids {
        if !gone.contains(above) && kids.iter().any(|k| gone.contains(k)) {
            let mut dict = changes.dict(file, *above);
            let kids = kids
                .iter()
                .filter(|k| !gone.contains(k))
                .map(|k| Object::Ref(*k));
            dict.set("Kids", Object::List(kids.collect()));
            changes.objects.insert(*above, Object::Dict(dict));
        }
    }
    let mut dict = form.dict.clone();
    let fields: Vec<Object<'a>> = form
        .roots
        .iter()
        .map(|n| Object::Ref(*n))
        .filter(&stays)
        .collect();
    let is_left = |f: &Found<'_>| {
        f.field.kind == FieldKind::Signature && f.nodes.iter().any(|n| !gone.contains(n))
    };
    let to_sign = form.fields.iter().any(is_left);
    if fields.is_empty() || (fills.iter().any(|f| f.all) && !to_sign) {
        dict = Dict::default();
    } else {
        dict.set("Fields", Object::List(fields));
        if let Object::List(mut order) = file.find(&dict, "CO") {
            order.retain(&stays);
            dict.set("CO", Object::List(order));
        }
        if !to_sign {
            dict.remove("SigFlags");
        }
        if !fills.is_empty() {
            // Every field has its look, and no other form says other values.
            dict.remove("NeedAppearances");
            dict.remove("XFA");
        }
    }
    changes.gone = gone;
    changes.form = Some(dict);
    Ok(changes)
}

/// Draws the fields of a file that are on these pages and have a value and no look, or one that may be out of date; they stay fields or become part of the page. What cannot be drawn is told.
pub(crate) fn redraw<'a>(
    new: &Builder<'a>,
    pdf: &'a Pdf,
    pages: HashSet<usize>,
    stay: bool,
    changes: &mut Changes<'a>,
) -> Result<Vec<FieldFault>, Error> {
    let form = Form::read(pdf)?;
    let usual = FillOptions::default();
    let mut case = Case::new(usual.letters);
    case.boxes = new.for_screen;
    #[cfg(feature = "typefaces")]
    if let Some(typefaces) = &new.typefaces {
        case.given = typefaces.sorts();
    }
    let mut painter = Painter::new(&pdf.file, &form.dict, case, usual.smallest);
    let mut told = Told::default();
    let mut fill = Fill {
        pages: pages.difference(&changes.pages).copied().collect(),
        flat: form.pages.keys().copied().filter(|_| !stay).collect(),
        ..Fill::default()
    };
    let known: HashSet<usize> = changes.asked.clone();
    draw(
        &mut painter,
        &form,
        |n| known.contains(&n),
        &mut fill,
        &mut told,
    )?;
    fill.finish(&painter.case)?;
    let every = changes.add(Object::Dict(Font::helvetica_dict()));
    changes.put(&pdf.file, &fill, &every);
    Ok(told.faults)
}

/// Whether a file has a form, and if so whether it asks for its fields to be drawn anew.
pub(crate) fn has_stale_form(file: &File) -> Option<bool> {
    let root = dict_of(file.get(file.root));
    let form = dict_of(file.find(&root, "AcroForm"));
    (!form.0.is_empty()).then(|| is_stale(file, &form))
}

/// Whether what the fields of a file look like has to be drawn first, because of this one.
pub(crate) fn needs_look(file: &File, stale: bool, note: &Dict<'_>) -> bool {
    if !note.is("Subtype", "Widget") {
        return false;
    }
    let state = file.find(note, "AS");
    let state = if let Object::Name(n) = &state {
        &**n
    } else {
        b""
    };
    stale || (state != b"Off" && lacks_look(file, note, state))
}
