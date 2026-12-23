//! Makes the fields of a form, and puts the forms of several files into one.

use std::collections::{HashMap, HashSet};

use crate::build::Builder;
use crate::error::{Error, FieldFault, Why};
use crate::fill::{Changes, Fill, Told, changes, draw, fits, redraw, written};
use crate::font::Font;
use crate::form::{Field, FieldKind, Form, Found, Value, Widget};
use crate::look::Painter;
use crate::object::{Dict, Object};
use crate::page::{Area, MM, Shape, around, number, rect};
use crate::pdf::{Pdf, dict_of, said};
use crate::pen::Case;

/// To which side the text of a field stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[allow(missing_docs, reason = "each says what it is")]
pub enum Side {
    #[default]
    Left,
    Middle,
    Right,
}

/// What a new field looks like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldStyle {
    /// The size of its letters, in points; 0 for as large as fits.
    pub size: f64,
    /// Red, green and blue of its letters and ticks.
    pub color: [u8; 3],
    /// To which side its text stands.
    pub side: Side,
    /// The line around it; none for none.
    pub line: Option<[u8; 3]>,
    /// What it is filled with; none for what is under it.
    pub ground: Option<[u8; 3]>,
}

impl Default for FieldStyle {
    fn default() -> Self {
        Self {
            size: 0.0,
            color: [0; 3],
            side: Side::Left,
            line: Some([128; 3]),
            ground: None,
        }
    }
}

/// A field that is to be made; its places are kept with their pages.
#[derive(Clone, Debug)]
pub(crate) struct Made {
    field: Field,
    style: FieldStyle,
}

/// One of its places: which field, where, and what it stands for.
#[derive(Clone, Debug)]
pub(crate) struct MadePlace {
    field: usize,
    area: Area,
    choice: String,
}

/// The first of the names between points.
fn first(name: &str) -> &str {
    name.split('.').next().unwrap_or(name)
}

/// What the buttons of a field are called when they are on, in the order of these choices.
fn states(field: &Field) -> Vec<Vec<u8>> {
    let plain = |c: &str| {
        let is_plain = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
        !c.is_empty() && c != "Off" && c.bytes().all(is_plain)
    };
    if field.kind == FieldKind::TickBox {
        let own = field.choices.first().map(|c| c.value.as_str());
        let own = own.filter(|c| plain(c)).unwrap_or("Yes");
        return vec![own.as_bytes().to_vec()];
    }
    let all = &field.choices;
    let is_plain = all.iter().all(|c| plain(&c.value));
    let name = |(n, c): (usize, &crate::form::Choice)| match is_plain {
        true => c.value.as_bytes().to_vec(),
        false => n.to_string().into_bytes(),
    };
    all.iter().enumerate().map(name).collect()
}

fn paint(color: [u8; 3]) -> Object<'static> {
    let all = color.map(|c| Object::Num(f64::from(c) / 255.0));
    Object::List(all.to_vec())
}

impl<'a> Builder<'a> {
    /// The names, up to the first point, that fields have already.
    fn names(&mut self) -> Result<&mut HashSet<String>, Error> {
        if self.named.is_none() {
            let mut all = HashSet::new();
            if let Some(pdf) = self.files.first().filter(|_| self.goes_on) {
                let form = Form::read(pdf)?;
                let names = form.fields.iter().map(|f| first(&f.field.name).to_owned());
                all.extend(names);
            }
            self.named = Some(all);
        }
        Ok(self.named.get_or_insert_default())
    }

    /// Adds all pages of a file with its form: its fields stay fields. `prefix` goes before their names, with a point: `buyer` makes `buyer.name` of `name`; empty, they keep their names. No two forms may have fields whose names begin alike up to the first point. Scripts of fields come along, and may look for others by their old names; those of the file do not.
    ///
    /// Nobody may have signed it: [`Builder::add`] puts what is seen of it on the pages.
    pub fn add_form(&mut self, pdf: &'a Pdf, prefix: &str) -> Result<&mut Self, Error> {
        let form = Form::read(pdf)?;
        if form.is_foreign(pdf) {
            return Err(Error::Xfa);
        }
        if form.is_signed() {
            return Err(Error::Signed);
        }
        let file = self.files.len();
        let mut names: HashSet<String> = HashSet::new();
        if prefix.is_empty() {
            let all = form.fields.iter().map(|f| first(&f.field.name).to_owned());
            names.extend(all);
        } else if !form.fields.is_empty() {
            names.insert(first(prefix).to_owned());
        }
        let known = self.names()?;
        let mut taken: Vec<&String> = names.intersection(known).collect();
        if !taken.is_empty() {
            taken.sort();
            let fault = |name: &String| FieldFault {
                field: name.clone(),
                why: Why::Taken,
                file,
            };
            return Err(Error::BadFields(taken.into_iter().map(fault).collect()));
        }
        known.extend(names);
        // The same file may come several times, each time with fields of its own.
        self.files.push(pdf);
        self.forms.push((file, prefix.to_owned()));
        self.put_all(file, pdf);
        Ok(self)
    }

    /// Makes a field on the pages its places name: all of [`Field`] counts but `calculated`, `scripted` and `hidden`, which are only told. What is in it is what the form begins with. Points in its name part it into groups; the first part may be that of no field there was before.
    ///
    /// Round buttons have a place for each choice. A signature is a place for somebody to sign. There are no push buttons: they only do something.
    pub fn field(&mut self, field: Field, style: &FieldStyle) -> Result<&mut Self, Error> {
        let name = field.name.clone();
        let fault = |why: Why| {
            Err(Error::BadFields(vec![FieldFault {
                field: name.clone(),
                why,
                file: 0,
            }]))
        };
        for place in &field.places {
            let area = &place.area;
            self.page(area.page)?;
            let all = [area.left, area.top, area.width, area.height, style.size];
            let fine = all.iter().all(|n| n.is_finite() && n.abs() < 1e5);
            if !fine || area.width <= 0.0 || area.height <= 0.0 || style.size < 0.0 {
                return Err(Error::BadSize);
            }
        }
        if field.name.is_empty()
            || field.name.split('.').any(str::is_empty)
            || field.places.is_empty()
        {
            return fault(Why::Unknown);
        }
        let has = |choice: &str| field.choices.iter().any(|c| c.value == choice);
        let mut seen = HashSet::new();
        let is_double = field.choices.iter().any(|c| !seen.insert(&c.value));
        let wrong = match field.kind {
            FieldKind::PushButton => return fault(Why::WrongKind),
            FieldKind::RoundButtons => {
                is_double
                    || field.choices.is_empty()
                    || !field.places.iter().all(|p| has(&p.choice))
            }
            FieldKind::DropDown | FieldKind::List => is_double,
            FieldKind::Text | FieldKind::TickBox | FieldKind::Signature => false,
        };
        if wrong {
            return fault(Why::NoChoice);
        }
        if field.comb && (field.longest.is_none() || field.lines || field.password) {
            return fault(Why::WrongKind);
        }
        // What is there begins a group of its own, or is in one that was made here.
        let own = &name;
        let is_near = |other: &str| {
            let (long, short) = if own.len() > other.len() {
                (own.as_str(), other)
            } else {
                (other, own.as_str())
            };
            long.strip_prefix(short)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        };
        if self.made.iter().any(|m| is_near(&m.field.name)) {
            return fault(Why::Taken);
        }
        let mut field = field;
        if field.kind != FieldKind::Signature {
            let found = found(&field, style, Vec::new(), Vec::new());
            for value in [&field.value, &field.default] {
                if *value != Value::default()
                    && let Err(why) = fits(&found, &usual(&field, value))
                {
                    return fault(why);
                }
            }
        }
        let group = first(&name).to_owned();
        let is_ours = self.made.iter().any(|m| first(&m.field.name) == group);
        if !self.names()?.insert(group) && !is_ours {
            return fault(Why::Taken);
        }
        let places = std::mem::take(&mut field.places);
        let number = self.made.len();
        for place in places {
            self.page(place.area.page)?.made.push(MadePlace {
                field: number,
                area: place.area,
                choice: place.choice,
            });
        }
        self.made.push(Made {
            field,
            style: *style,
        });
        Ok(self)
    }
}

/// A value nobody gave, for this kind of field.
fn usual(field: &Field, value: &Value) -> Value {
    let is_none = *value == Value::Text(String::new());
    match field.kind {
        FieldKind::TickBox if is_none => Value::Tick(false),
        FieldKind::List if is_none && field.several => Value::Several(Vec::new()),
        _ => value.clone(),
    }
}

/// A new field as if it had been read from a file.
fn found<'a>(
    field: &Field,
    style: &FieldStyle,
    nodes: Vec<u32>,
    widgets: Vec<Widget<'a>>,
) -> Found<'a> {
    let mut field = field.clone();
    if field.kind == FieldKind::TickBox {
        field.choices.truncate(1);
    }
    Found {
        field,
        nodes,
        widgets,
        style: letters(style, 1.0),
        side: match style.side {
            Side::Left => 0,
            Side::Middle => 1,
            Side::Right => 2,
        },
        top: 0,
    }
}

/// How letters look, as a field says it, on a page of this unit.
fn letters(style: &FieldStyle, unit: f64) -> Vec<u8> {
    let [r, g, b] = style.color.map(|c| number(f64::from(c) / 255.0));
    format!("/Helv {} Tf {r} {g} {b} rg", number(style.size / unit)).into_bytes()
}

/// The form of a file, ready to be one of several in the new one.
pub(crate) struct NewForm<'a> {
    pub changes: Changes<'a>,
    /// The number of each new place, by its page.
    pub places: HashMap<usize, Vec<u32>>,
    pub faults: Vec<FieldFault>,
}

/// Makes the fields a builder was asked for, as if they were the form of one more file.
pub(crate) fn made<'a>(
    new: &Builder<'a>,
    none: &'a Pdf,
    known: &mut HashMap<Vec<u8>, Object<'a>>,
) -> Result<NewForm<'a>, Error> {
    let mut changes = Changes::default();
    let fonts = Dict::default().with("Helv", Object::Dict(Font::helvetica_dict()));
    let uses = Dict::default().with("Font", Object::Dict(fonts));
    let mut form = Form {
        dict: Dict::default().with("DR", Object::Dict(uses)),
        ..Form::default()
    };
    let mut fill = Fill::default();
    let mut all = HashMap::new();
    // Names of groups, with what hangs in each.
    let mut groups: Vec<(String, Vec<Object<'a>>)> = vec![(String::new(), Vec::new())];
    for (n, own) in new.made.iter().enumerate() {
        let mut places: Vec<(usize, &MadePlace, Shape)> = Vec::new();
        for (page, (shape, made)) in new.made_places().enumerate() {
            let here = made.iter().filter(|p| p.field == n);
            places.extend(here.map(|p| (page, p, *shape)));
        }
        if places.is_empty() {
            continue;
        }
        let states = states(&own.field);
        let is_one = places.len() == 1 && own.field.kind != FieldKind::RoundButtons;
        let mut widgets = Vec::new();
        for (page, place, shape) in places {
            let nth = own
                .field
                .choices
                .iter()
                .position(|c| c.value == place.choice);
            let state = match own.field.kind {
                FieldKind::TickBox => states.first(),
                FieldKind::RoundButtons => nth.and_then(|n| states.get(n)),
                _ => None,
            };
            let mut widget = widget(&own.style, own.field.kind, &place.area, &shape);
            widget.state = state.cloned().unwrap_or_default();
            widget.choice.clone_from(&place.choice);
            if let Object::Ref(number) = changes.add(Object::Dict(widget.dict.clone())) {
                widget.number = number;
            }
            form.pages.insert(widget.number, page);
            all.entry(page).or_insert_with(Vec::new).push(widget.number);
            widgets.push(widget);
        }
        let mut dict = described(&own.field, &states, &widgets);
        let number = match widgets.first_mut() {
            Some(only) if is_one => {
                dict.0.extend(std::mem::take(&mut only.dict).0);
                only.dict = dict.clone();
                only.number
            }
            _ => {
                dict.set("DA", Object::Text(letters(&own.style, 1.0).into()));
                match changes.add(Object::Null) {
                    Object::Ref(number) => number,
                    _ => 0,
                }
            }
        };
        // Hung into its groups, which are made as they come.
        let mut above = String::new();
        let mut at = 0;
        let (group, _) = own.field.name.rsplit_once('.').unwrap_or_default();
        for part in group.split('.').filter(|p| !p.is_empty()) {
            if !above.is_empty() {
                above.push('.');
            }
            above.push_str(part);
            at = groups
                .iter()
                .position(|(g, _)| *g == above)
                .unwrap_or_else(|| {
                    groups.push((above.clone(), Vec::new()));
                    groups.len() - 1
                });
        }
        if let Some((_, kids)) = groups.get_mut(at) {
            kids.push(Object::Ref(number));
        }
        if !is_one {
            let kids = widgets.iter().map(|w| Object::Ref(w.number)).collect();
            dict.set("Kids", Object::List(kids));
            for widget in &mut widgets {
                widget.dict.set("Parent", Object::Ref(number));
                changes
                    .objects
                    .insert(widget.number, Object::Dict(widget.dict.clone()));
            }
        }
        let found = found(&own.field, &own.style, vec![number], widgets);
        if own.field.kind != FieldKind::Signature {
            let default = usual(&own.field, &own.field.default);
            if let (default @ (Object::Text(_) | Object::Name(_) | Object::List(_)), _) =
                written(&found, &default)
            {
                dict.set("DV", default);
            }
            let value = usual(&own.field, &own.field.value);
            // What is written with letters of two parts is brought into one form.
            let value = fits(&found, &value).unwrap_or(value);
            fill.values.insert(number, written(&found, &value));
            fill.asked.insert(form.fields.len(), value);
        }
        changes.objects.insert(number, Object::Dict(dict));
        form.fields.push(found);
    }
    // From the lowest groups up: those they are in were made before them.
    while let Some((name, kids)) = groups.pop() {
        let parent = if name.is_empty() {
            form.dict.set("Fields", Object::List(kids));
            break;
        } else {
            let (_, own) = name.rsplit_once('.').unwrap_or(("", &name));
            let dict = Dict::default().with("T", said(own));
            changes.add(Object::Dict(dict.with("Kids", Object::List(kids.clone()))))
        };
        for kid in kids.iter().filter_map(Object::reference) {
            if let Some(Object::Dict(dict)) = changes.objects.get_mut(&kid) {
                dict.set("Parent", parent.clone());
            }
        }
        let above = name.rsplit_once('.').map_or("", |(above, _)| above);
        if let Some((_, all)) = groups.iter_mut().find(|(g, _)| g == above) {
            all.push(parent);
        }
    }
    #[allow(unused_mut, reason = "without typefaces nothing is put into it")]
    let mut case = Case::new(1_000_000);
    #[cfg(feature = "typefaces")]
    if let Some(typefaces) = &new.typefaces {
        case.given = typefaces.sorts();
    }
    let mut told = Told::default();
    let mut painter = Painter::new(&none.file, &form.dict, case, 4.0);
    draw(&mut painter, &form, |_| false, &mut fill, &mut told)?;
    fill.finish(&painter.case)?;
    let every = Object::Dict(Font::helvetica_dict());
    changes.put(&none.file, &fill, &every);
    let nodes: Vec<u32> = changes.objects.keys().copied().collect();
    let uses = named(none, &form.dict, &mut changes, nodes, known);
    form.dict.set("DR", uses);
    changes.form = Some(form.dict);
    Ok(NewForm {
        changes,
        places: all,
        faults: told.faults,
    })
}

/// What a field is, as a file has it: all but its places and its value.
fn described(field: &Field, states: &[Vec<u8>], widgets: &[Widget<'_>]) -> Dict<'static> {
    let (_, name) = field.name.rsplit_once('.').unwrap_or(("", &field.name));
    let mut dict = Dict::default().with("T", said(name));
    let mut flags = i64::from(field.read_only) | i64::from(field.required) << 1;
    let mut flag = |n: u32, on: bool| flags |= i64::from(on) << (n - 1);
    let choices = || {
        let one = |c: &crate::form::Choice| match c.label == c.value || c.label.is_empty() {
            true => said(&c.value),
            false => Object::List(vec![said(&c.value), said(&c.label)]),
        };
        Object::List(field.choices.iter().map(one).collect())
    };
    let sort = match field.kind {
        FieldKind::Text => {
            flag(13, field.lines);
            flag(14, field.password);
            flag(25, field.comb);
            if let Some(most) = field.longest {
                dict.set("MaxLen", Object::Int(most as i64));
            }
            "Tx"
        }
        FieldKind::TickBox | FieldKind::PushButton => "Btn",
        FieldKind::RoundButtons => {
            flag(16, true);
            // Once one is chosen one stays chosen.
            flag(15, true);
            let known =
                |w: &Widget<'_>| field.choices.iter().any(|c| c.value.as_bytes() == w.state);
            if !states.is_empty() && !widgets.iter().all(known) {
                let all = widgets.iter().map(|w| said(&w.choice));
                dict.set("Opt", Object::List(all.collect()));
            }
            "Btn"
        }
        FieldKind::DropDown => {
            flag(18, true);
            flag(19, field.open);
            dict.set("Opt", choices());
            "Ch"
        }
        FieldKind::List => {
            flag(22, field.several);
            dict.set("Opt", choices());
            "Ch"
        }
        FieldKind::Signature => "Sig",
    };
    dict.set("FT", Object::name(sort));
    dict.set("Ff", Object::Int(flags));
    if !field.tooltip.is_empty() {
        dict.set("TU", said(&field.tooltip));
    }
    dict
}

/// A place of a new field.
fn widget(style: &FieldStyle, kind: FieldKind, area: &Area, shape: &Shape) -> Widget<'static> {
    let (_, high) = shape.size();
    let top = high - area.top * MM;
    let shown = [
        area.left * MM,
        top - area.height * MM,
        (area.left + area.width) * MM,
        top,
    ];
    let own = around(shape.inwards(), shown);
    let mut says = Dict::default();
    if let Some(line) = style.line {
        says.set("BC", paint(line));
    }
    if let Some(ground) = style.ground {
        says.set("BG", paint(ground));
    }
    match kind {
        FieldKind::TickBox => says.set("CA", said("4")),
        FieldKind::RoundButtons => says.set("CA", said("l")),
        _ => {}
    }
    // It stands upright for those who see the page.
    if shape.turn > 0 {
        says.set("R", Object::Int(i64::from(shape.turn) * 90));
    }
    let width = Dict::default().with("W", Object::Num(1.0 / shape.unit));
    let side = match style.side {
        Side::Left => 0,
        Side::Middle => 1,
        Side::Right => 2,
    };
    let dict = Dict::default()
        .with("Type", Object::name("Annot"))
        .with("Subtype", Object::name("Widget"))
        .with("Rect", rect(own))
        .with("F", Object::Int(4))
        .with("BS", Object::Dict(width))
        .with("MK", Object::Dict(says))
        .with("DA", Object::Text(letters(style, shape.unit).into()))
        .with("Q", Object::Int(side));
    Widget {
        number: 0,
        dict,
        state: Vec::new(),
        choice: String::new(),
        flags: 4,
        rect: own,
        part: Some(own),
    }
}

/// The typefaces a form names.
fn fonts<'a>(pdf: &'a Pdf, form: &Dict<'a>) -> Dict<'a> {
    let uses = dict_of(pdf.file.find(form, "DR"));
    dict_of(pdf.file.find(&uses, "Font"))
}

/// Makes the form of a file ready to be one of several in the new file: its fields under a name of their own, its typefaces with names nobody else has.
pub(crate) fn joined<'a>(
    new: &Builder<'a>,
    (file, pdf, prefix): (usize, &'a Pdf, &str),
    known: &mut HashMap<Vec<u8>, Object<'a>>,
) -> Result<NewForm<'a>, Error> {
    let pages: HashSet<usize> = new.pages_of(file).collect();
    let mut all = changes(pdf, &[], &pages)?;
    let faults = redraw(new, pdf, pages, true, &mut all)?;
    let form = Form::read(pdf)?;
    let old = all.form.take().unwrap_or_else(|| form.dict.clone());
    let stays = |n: &u32| !all.gone.contains(n);
    let roots: Vec<u32> = form.roots.iter().copied().filter(stays).collect();
    if roots.is_empty() || old.0.is_empty() {
        all.form = Some(Dict::default());
        return Ok(NewForm {
            changes: all,
            places: HashMap::new(),
            faults,
        });
    }
    let mut above = Object::Null;
    let mut fields: Vec<Object<'a>> = roots.iter().map(|n| Object::Ref(*n)).collect();
    if !prefix.is_empty() {
        for (n, part) in prefix.split('.').rev().enumerate() {
            let dict = Dict::default()
                .with("T", said(part))
                .with("Kids", Object::List(std::mem::take(&mut fields)));
            let own = all.add(Object::Dict(dict));
            if n == 0 {
                above = own.clone();
            } else if let Some(Object::Dict(dict)) =
                fields_parent(&own, &all).and_then(|k| all.objects.get_mut(&k))
            {
                dict.set("Parent", own.clone());
            }
            fields = vec![own];
        }
    }
    let kids = form.kids.iter().flat_map(|(n, all)| all.iter().chain([n]));
    let nodes: HashSet<u32> = kids
        .chain(&form.roots)
        .copied()
        .filter(|n| !all.gone.contains(n))
        .collect();
    let is_root: HashSet<u32> = roots.into_iter().collect();
    for number in nodes.iter().copied() {
        let mut dict = all.dict(&pdf.file, number);
        dict.remove("StructParent");
        if is_root.contains(&number) {
            // What the form says for all its fields.
            for name in ["DA", "Q"] {
                if let (None, Some(own)) = (dict.get(name), old.get(name)) {
                    dict.set(name, pdf.file.follow(own));
                }
            }
            if above != Object::Null {
                dict.set("Parent", above.clone());
            }
        }
        all.objects.insert(number, Object::Dict(dict));
    }
    let uses = named(pdf, &old, &mut all, nodes, known);
    let mut dict = Dict::default()
        .with("Fields", Object::List(fields))
        .with("DR", uses);
    if let Object::List(mut order) = pdf.file.find(&old, "CO") {
        order.retain(|o| o.reference().is_some_and(|n| !all.gone.contains(&n)));
        dict.set("CO", Object::List(order));
    }
    all.form = Some(dict);
    Ok(NewForm {
        changes: all,
        places: HashMap::new(),
        faults,
    })
}

/// Gives the typefaces of a form names that no other form has, and has its fields say these: what the form uses then.
fn named<'a>(
    pdf: &'a Pdf,
    form: &Dict<'a>,
    all: &mut Changes<'a>,
    nodes: impl IntoIterator<Item = u32>,
    known: &mut HashMap<Vec<u8>, Object<'a>>,
) -> Object<'a> {
    let mut own = Dict::default();
    let mut renamed: HashMap<Vec<u8>, Vec<u8>> = HashMap::new();
    for (name, font) in fonts(pdf, form).0 {
        let says = pdf.file.follow(&font);
        let mut free = name.to_vec();
        let mut count = 1;
        while known
            .get(&free)
            .is_some_and(|k| *k != says || says.refers())
        {
            count += 1;
            free = [&*name, format!("_{count}").as_bytes()].concat();
        }
        known.insert(free.clone(), says);
        if free != *name {
            renamed.insert(name.to_vec(), free.clone());
        }
        own.0.push((free.into(), font));
    }
    for number in nodes.into_iter().filter(|_| !renamed.is_empty()) {
        let mut dict = all.dict(&pdf.file, number);
        if let Object::Text(style) = pdf.file.find(&dict, "DA") {
            dict.set("DA", Object::Text(with_names(&style, &renamed).into()));
        }
        all.objects.insert(number, Object::Dict(dict));
    }
    Object::Dict(Dict::default().with("Font", Object::Dict(own)))
}

/// The one thing that hangs in a group of names.
fn fields_parent(own: &Object<'_>, all: &Changes<'_>) -> Option<u32> {
    let dict = all.objects.get(&own.reference()?)?.dict()?;
    dict.get("Kids")?.list()?.first()?.reference()
}

/// How a text looks, with other names of typefaces.
fn with_names(style: &[u8], renamed: &HashMap<Vec<u8>, Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::with_capacity(style.len());
    let mut rest = style;
    while let Some(at) = memchr::memchr(b'/', rest) {
        let (before, name) = rest.split_at(at + 1);
        out.extend_from_slice(before);
        let is_end = |b: &u8| b.is_ascii_whitespace() || b"/[]<>()%{}".contains(b);
        let end = name.iter().position(is_end).unwrap_or(name.len());
        let (name, after) = name.split_at(end);
        out.extend_from_slice(renamed.get(name).map_or(name, |n| n));
        rest = after;
    }
    out.extend_from_slice(rest);
    out
}

/// The typefaces the form of the file that goes on names.
pub(crate) fn known<'a>(pdf: &'a Pdf) -> HashMap<Vec<u8>, Object<'a>> {
    let root = dict_of(pdf.file.get(pdf.file.root));
    let form = dict_of(pdf.file.find(&root, "AcroForm"));
    let all = fonts(pdf, &form).0.into_iter();
    all.map(|(n, o)| (n.into_owned(), pdf.file.follow(&o)))
        .collect()
}

/// A file with nothing in it: new fields are written as if they came from one.
pub(crate) fn none() -> Result<Pdf, Error> {
    let none = "%PDF-1.7\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj 2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj 3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 1 1]>>endobj trailer<</Root 1 0 R>>";
    Pdf::open(none, &crate::file::OpenOptions::default())
}
