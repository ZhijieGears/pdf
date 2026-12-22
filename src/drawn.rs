//! Tells whether people see in a field what programs read from it.

use std::collections::HashMap;
use std::rc::Rc;

use crate::error::Error;
use crate::fill::{is_stale, lacks_look};
use crate::filter::{Budget, unpack};
use crate::font::{Font, is_joined};
use crate::form::{Field, FieldKind, Form, Value, Widget};
use crate::object::{Dict, Lexer, Object};
use crate::pdf::{Pdf, dict_of};
use crate::pen::{composed, is_silent};
use crate::read::{File, Patience};

/// A field that people see something else in than its value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Differing {
    /// Its full name.
    pub field: String,
    /// What people see: the text, of round buttons and boxes the choice that is ticked. None: what is drawn there cannot be read here, so look at it.
    pub shown: Option<String>,
}

impl Pdf {
    /// The fields whose drawing shows another value than they have, or may: some programs fill in a value and leave the old drawing, and people then see one thing and programs read another.
    ///
    /// Goes by the texts and ticks that are drawn. It is no proof against somebody who wants to deceive. None of a file that asks programs to draw all fields anew.
    pub fn differing(&self) -> Result<Vec<Differing>, Error> {
        let form = Form::read(self)?;
        if form.is_foreign(self) {
            return Err(Error::Xfa);
        }
        if is_stale(&self.file, &form.dict) {
            return Ok(Vec::new());
        }
        let named = dict_of(self.file.find(&form.dict, "DR"));
        let mut eye = Eye {
            file: &self.file,
            named: dict_of(self.file.find(&named, "Font")),
            known: HashMap::new(),
            budget: Budget::new(self.file.unpacked),
            patience: Patience::new(&self.file),
        };
        let mut all = Vec::new();
        for found in &form.fields {
            let mut other: Option<Option<String>> = None;
            for widget in found.widgets.iter().filter(|w| w.part.is_some()) {
                eye.patience.check()?;
                if let Sight::Other(shown) = eye.look(&found.field, widget)? {
                    // Of several places the one that says most.
                    let long = |o: &Option<String>| o.as_ref().map_or(0, |t| t.len() + 1);
                    other = other.filter(|o| long(o) >= long(&shown)).or(Some(shown));
                }
            }
            all.extend(other.map(|shown| Differing {
                field: found.field.name.clone(),
                shown,
            }));
        }
        Ok(all)
    }
}

/// Whether what is drawn is the value.
enum Sight {
    Same,
    /// This is seen; none if it cannot be read.
    Other(Option<String>),
}

/// Reads what is drawn in fields.
struct Eye<'a> {
    file: &'a File,
    /// The typefaces of the form, by their names there.
    named: Dict<'a>,
    /// Those that were read, by their numbers in the file.
    known: HashMap<u32, Rc<Font>>,
    budget: Budget,
    patience: Patience,
}

/// The texts in a drawing.
#[derive(Default)]
struct Drawing {
    /// Letters of one height, with the line they stand on and their size.
    rows: Vec<(f64, f64, String)>,
    /// From where to where bars of color go: what is chosen of a list lies on one.
    bars: Vec<(f64, f64)>,
    /// Something in it could not be read.
    unsure: bool,
}

/// What of a text counts: neither where its lines end, nor how its letters are put together.
fn plain(text: &str) -> String {
    let all = composed(text);
    let all = all.chars().filter(|c| !c.is_whitespace() && !is_silent(*c));
    all.collect()
}

impl Drawing {
    fn text(&self) -> String {
        let rows: Vec<&str> = self.rows.iter().map(|(_, _, t)| t.as_str()).collect();
        rows.join("\n")
    }

    /// Compares it with a text.
    fn is(&self, value: &str) -> Sight {
        let shown = self.text();
        if plain(&shown) == plain(value) {
            return Sight::Same;
        }
        // Letters from right to left stand in the drawing as they are seen, not as they are read.
        let other_way = |t: &str| t.contains(is_joined);
        let known = !self.unsure && !other_way(&shown) && !other_way(value);
        Sight::Other(known.then_some(shown))
    }

    /// Compares the lines that lie on bars with those that are chosen.
    fn has_chosen(&self, labels: &[&str]) -> Sight {
        let labels: Vec<String> = labels.iter().map(|l| plain(l)).collect();
        let (mut marked, mut fits) = (Vec::new(), true);
        for (y, size, text) in &self.rows {
            let on = |(low, high): &(f64, f64)| low <= y && y <= high && high - low < size * 2.5;
            let is_marked = self.bars.iter().any(on);
            fits &= is_marked == labels.contains(&plain(text));
            if is_marked {
                marked.push(text.as_str());
            }
        }
        if fits && marked.is_empty() == labels.is_empty() {
            return Sight::Same;
        }
        Sight::Other((!self.unsure).then(|| marked.join("\n")))
    }

    fn put(&mut self, y: f64, size: f64, text: &str) {
        match self.rows.last_mut() {
            Some((last, _, row)) if (*last - y).abs() < 0.1 => row.push_str(text),
            _ => self.rows.push((y, size, text.to_owned())),
        }
    }
}

/// How texts are drawn at some place in a drawing.
#[derive(Clone, Default)]
struct Hand {
    font: Option<Rc<Font>>,
    size: f64,
    hidden: bool,
    leading: f64,
}

impl<'a> Eye<'a> {
    fn look(&mut self, field: &Field, widget: &Widget<'a>) -> Result<Sight, Error> {
        let has_look = !lacks_look(self.file, &widget.dict, &widget.state);
        match field.kind {
            FieldKind::PushButton | FieldKind::Signature => Ok(Sight::Same),
            FieldKind::TickBox | FieldKind::RoundButtons => {
                let now = self.file.find(&widget.dict, "AS");
                let is_on = has_look && matches!(&now, Object::Name(n) if **n == *widget.state);
                let value = match &field.value {
                    Value::Tick(on) => *on,
                    Value::Text(one) => !one.is_empty() && *one == widget.choice,
                    Value::Several(_) => false,
                };
                if is_on == value {
                    return Ok(Sight::Same);
                }
                let choice = if is_on { widget.choice.as_str() } else { "" };
                Ok(Sight::Other(Some(choice.to_owned())))
            }
            FieldKind::Text | FieldKind::DropDown | FieldKind::List if field.password => {
                Ok(Sight::Same)
            }
            FieldKind::Text | FieldKind::DropDown | FieldKind::List => {
                let drawing = if has_look {
                    self.read(widget)?
                } else {
                    Drawing::default()
                };
                let label = |v: &String| {
                    let known = field.choices.iter().find(|c| c.value == *v);
                    known.map_or(v.clone(), |c| c.label.clone())
                };
                Ok(match &field.value {
                    Value::Text(one) if field.kind != FieldKind::List => drawing.is(&label(one)),
                    Value::Text(one) if one.is_empty() => drawing.has_chosen(&[]),
                    Value::Text(one) => drawing.has_chosen(&[&label(one)]),
                    Value::Several(all) => {
                        let places = field.choice_places();
                        let all = all.iter().map(|v| {
                            let known = places.get(v.as_str()).and_then(|n| field.choices.get(*n));
                            known.map_or(v.as_str(), |c| &c.label)
                        });
                        drawing.has_chosen(&all.collect::<Vec<_>>())
                    }
                    Value::Tick(_) => Sight::Same,
                })
            }
        }
    }

    /// The typeface a drawing names, from what it uses or from the form.
    fn font(&mut self, uses: &Dict<'a>, name: &[u8]) -> Result<Option<Rc<Font>>, Error> {
        let find = |all: &Dict<'a>| {
            let own = all.0.iter().find(|(n, _)| **n == *name);
            own.map(|(_, o)| o.clone())
        };
        let Some(object) = find(uses).or_else(|| find(&self.named)) else {
            return Ok(None);
        };
        let number = object.reference();
        if let Some(known) = number.and_then(|n| self.known.get(&n)) {
            return Ok(Some(known.clone()));
        }
        let dict = dict_of(self.file.follow(&object));
        let font = Rc::new(Font::read(self.file, &dict, &self.budget)?);
        if let Some(number) = number {
            self.known.insert(number, font.clone());
        }
        Ok(Some(font))
    }

    /// Goes through the drawing of a place.
    fn read(&mut self, widget: &Widget<'a>) -> Result<Drawing, Error> {
        let mut out = Drawing::default();
        let file = self.file;
        let looks = dict_of(file.find(&widget.dict, "AP"));
        let Object::Stream(dict, data) = file.find(&looks, "N") else {
            return Ok(out);
        };
        let Some(content) = unpack(&dict, &data, &self.budget)? else {
            out.unsure = true;
            return Ok(out);
        };
        let uses = dict_of(file.find(&dict, "Resources"));
        let uses = dict_of(file.find(&uses, "Font"));
        let (mut hand, mut before) = (Hand::default(), Vec::new());
        let (mut y, mut boxes) = (0.0, Vec::new());
        let mut lexer = Lexer::new(&content, 0);
        let mut waiting: Vec<Object<'_>> = Vec::new();
        loop {
            let Some(word) = lexer.verb() else {
                let Some(object) = lexer.object() else {
                    return Ok(out);
                };
                waiting.push(object);
                continue;
            };
            let numbers: Vec<f64> = waiting.iter().filter_map(Object::number).collect();
            match (word, &numbers[..]) {
                (b"q", _) => before.push(hand.clone()),
                (b"Q", _) => hand = before.pop().unwrap_or_default(),
                (b"BT", _) => y = 0.0,
                (b"Td" | b"TD", [_, by]) => {
                    y += by;
                    if word == b"TD" {
                        hand.leading = -by;
                    }
                }
                (b"Tm", [.., at]) => y = *at,
                (b"TL", [by]) => hand.leading = *by,
                (b"T*" | b"'" | b"\"", _) => y -= hand.leading,
                (b"Tr", [mode]) => hand.hidden = *mode == 3.0 || *mode == 7.0,
                (b"Tf", [.., size]) => {
                    if let [.., Object::Name(name), _] = &waiting[..] {
                        hand.font = self.font(&uses, name)?;
                        hand.size = *size;
                    }
                }
                (b"re", [_, low, _, high]) => {
                    boxes.push((low.min(low + high), low.max(low + high)))
                }
                (b"f" | b"F" | b"f*" | b"B" | b"B*", _) => out.bars.append(&mut boxes),
                (b"n" | b"S" | b"s", _) => boxes.clear(),
                // Moved, or drawn elsewhere: where things stand is not known any more, or what they say.
                (b"cm", _) => out.unsure |= numbers != [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                (b"Do", _) => out.unsure = true,
                (b"BI", _) => {
                    out.unsure = true;
                    return Ok(out);
                }
                _ => {}
            }
            if matches!(word, b"Tj" | b"TJ" | b"'" | b"\"") && !hand.hidden {
                let all = match waiting.last() {
                    Some(Object::List(all)) => &all[..],
                    Some(one) => std::slice::from_ref(one),
                    None => &[],
                };
                for text in all.iter().filter_map(Object::text) {
                    self.budget.take(text.len())?;
                    match hand.font.as_ref().and_then(|f| f.read_text(text)) {
                        Some(text) => out.put(y, hand.size, &text),
                        None => out.unsure = true,
                    }
                }
            }
            waiting.clear();
        }
    }
}
