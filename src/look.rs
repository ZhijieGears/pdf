//! Draws what a field looks like with a value in it, so that every program shows it the same.

use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use crate::content::balance;
use crate::error::Error;
use crate::filter::{Budget, unpack};
use crate::font::Font;
use crate::form::{Field, FieldKind, Found, Value, Widget};
use crate::object::{Dict, Lexer, Object};
use crate::page::{Matrix, around, fitted, number, numbers, ordered, shared};
use crate::pdf::{dict_of, words};
use crate::pen::{Case, Ink, LEADING, Line, Room, With, Written, composed};
use crate::read::{File, Patience};

/// What a place of a field looks like.
#[derive(Clone, Debug)]
pub(crate) struct Look<'a> {
    pub content: Vec<u8>,
    pub around: [f64; 4],
    pub matrix: Option<Matrix>,
    /// What the old look used, where part of it is kept.
    pub uses: Dict<'a>,
    pub with: Vec<(String, With)>,
    /// The field's own typeface.
    pub own: Object<'a>,
}

/// How the text of a field looks, by what the file says: `/Helv 12 Tf 0 g`.
#[derive(Clone, Debug, PartialEq)]
struct Style {
    font: Vec<u8>,
    size: f64,
    color: String,
}

impl Style {
    fn read(text: &[u8]) -> Self {
        let mut style = Self {
            font: b"Helv".to_vec(),
            size: 0.0,
            color: "0 g".to_owned(),
        };
        let mut lexer = Lexer::new(text, 0);
        let mut waiting: Vec<Object<'_>> = Vec::new();
        loop {
            if let Some(word) = lexer.verb() {
                let numbers: Vec<f64> = waiting.iter().filter_map(Object::number).collect();
                match (word, &waiting[..], &numbers[..]) {
                    (b"Tf", [.., Object::Name(name), _], [.., size]) => {
                        style.font = name.to_vec();
                        style.size = if (0.0..1000.0).contains(size) {
                            *size
                        } else {
                            0.0
                        };
                    }
                    (b"g", _, [_]) | (b"rg", _, [_, _, _]) | (b"k", _, [_, _, _, _]) => {
                        style.color = color(&numbers, false).unwrap_or(style.color);
                    }
                    _ => {}
                }
                waiting.clear();
            } else if let Some(object) = lexer.object() {
                waiting.push(object);
            } else {
                return style;
            }
        }
    }
}

/// The word that sets a color, for lines or for all else; none if it is no color.
fn color(numbers: &[f64], lines: bool) -> Option<String> {
    let word = match (numbers.len(), lines) {
        (1, false) => "g",
        (1, true) => "G",
        (3, false) => "rg",
        (3, true) => "RG",
        (4, false) => "k",
        (4, true) => "K",
        _ => return None,
    };
    let all: Vec<String> = numbers.iter().map(|n| number(n.clamp(0.0, 1.0))).collect();
    Some(format!("{} {word}", all.join(" ")))
}

/// The frame of a field.
struct Frame {
    ground: Option<String>,
    line: Option<String>,
    /// How thick its line is; nought without one.
    thick: f64,
    /// `S` solid, `D` dashed, `B` raised, `I` sunken, `U` below only.
    sort: u8,
    dashes: String,
    /// What stands on a button.
    sign: Vec<u8>,
    /// Degrees what is in it is turned to the left.
    turn: i64,
}

impl Frame {
    fn read(file: &File, dict: &Dict<'_>) -> Self {
        let says = dict_of(file.find(dict, "MK"));
        let border = dict_of(file.find(dict, "BS"));
        let paint = |name: &str, lines: bool| color(&numbers(file, &says, name)?, lines);
        let line = paint("BC", true);
        let mut thick = file.find(&border, "W").number();
        if thick.is_none() {
            thick = numbers(file, dict, "Border").and_then(|all| all.get(2).copied());
        }
        let sort = match file.find(&border, "S") {
            Object::Name(n) => n.first().copied().unwrap_or(b'S'),
            _ => b'S',
        };
        let dashes = numbers(file, &border, "D")
            .filter(|all| !all.is_empty() && all.iter().all(|n| *n > 0.0));
        let dashes: Vec<String> = dashes
            .unwrap_or_else(|| vec![3.0])
            .iter()
            .take(8)
            .map(|n| number(*n))
            .collect();
        let sign = file.find(&says, "CA");
        Self {
            thick: if line.is_some() {
                thick.unwrap_or(1.0).clamp(0.0, 100.0)
            } else {
                0.0
            },
            ground: paint("BG", false),
            line,
            sort,
            dashes: dashes.join(" "),
            sign: sign.text().unwrap_or_default().to_vec(),
            turn: file
                .find(&says, "R")
                .number()
                .map_or(0, |n| (n / 90.0).round() as i64)
                .rem_euclid(4)
                * 90,
        }
    }

    /// How what is drawn upright in a box as large as this one inside is turned, and how large that is.
    fn turned(&self, width: f64, height: f64) -> (Option<Matrix>, f64, f64) {
        let matrix = match self.turn {
            90 => Matrix([0.0, 1.0, -1.0, 0.0, width, 0.0]),
            180 => Matrix([-1.0, 0.0, 0.0, -1.0, width, height]),
            270 => Matrix([0.0, -1.0, 1.0, 0.0, 0.0, height]),
            _ => return (None, width, height),
        };
        if self.turn == 180 {
            (Some(matrix), width, height)
        } else {
            (Some(matrix), height, width)
        }
    }

    /// How far it goes inwards.
    fn deep(&self) -> f64 {
        if matches!(self.sort, b'B' | b'I') {
            self.thick * 2.0
        } else {
            self.thick
        }
    }

    fn draw(&self, width: f64, height: f64, cells: usize, out: &mut String) {
        if let Some(ground) = &self.ground {
            out.push_str(&format!(
                "{ground} 0 0 {} {} re f\n",
                number(width),
                number(height)
            ));
        }
        let Some(line) = self.line.as_ref().filter(|_| self.thick > 0.0) else {
            return;
        };
        let (t, half) = (self.thick, self.thick / 2.0);
        out.push_str(&format!("q {line} {} w ", number(t)));
        if self.sort == b'D' {
            out.push_str(&format!("[{}] 0 d ", self.dashes));
        }
        if self.sort == b'U' {
            out.push_str(&format!(
                "0 {} m {} {} l S Q\n",
                number(half),
                number(width),
                number(half)
            ));
            return;
        }
        out.push_str(&format!(
            "{} {} {} {} re ",
            number(half),
            number(half),
            number(width - t),
            number(height - t)
        ));
        for n in 1..cells {
            let x = number(width * n as f64 / cells as f64);
            out.push_str(&format!("{x} 0 m {x} {} l ", number(height)));
        }
        out.push_str("S Q\n");
        if matches!(self.sort, b'B' | b'I') {
            // Light from the upper left: on what is raised it falls above, on what is sunken below.
            let (above, below) = if self.sort == b'B' {
                ("1 g", "0.5 g")
            } else {
                ("0.5 g", "0.75 g")
            };
            let (a, b) = (t, t * 2.0);
            let corner = |x: f64, y: f64| format!("{} {} ", number(x), number(y));
            for (paint, all) in [
                (
                    above,
                    [
                        (a, a),
                        (a, height - a),
                        (width - a, height - a),
                        (width - b, height - b),
                        (b, height - b),
                        (b, b),
                    ],
                ),
                (
                    below,
                    [
                        (width - a, height - a),
                        (width - a, a),
                        (a, a),
                        (b, b),
                        (width - b, b),
                        (width - b, height - b),
                    ],
                ),
            ] {
                out.push_str(&format!("q {paint} "));
                for (n, (x, y)) in all.into_iter().enumerate() {
                    out.push_str(&corner(x, y));
                    out.push_str(if n == 0 { "m " } else { "l " });
                }
                out.push_str("f Q\n");
            }
        }
    }
}

/// What stays of an old look: what is drawn before its text.
struct Kept<'a> {
    before: String,
    around: [f64; 4],
    matrix: Option<Matrix>,
    uses: Dict<'a>,
}

/// Why no look could be made: letters no typeface has, or something of the file.
pub(crate) enum Bad {
    Letters(String),
    Error(Error),
}

impl From<Error> for Bad {
    fn from(error: Error) -> Self {
        Self::Error(error)
    }
}

/// What is seen of a value in every place of its field.
pub(crate) struct Seen<'v> {
    /// The text, for people.
    text: &'v str,
    /// Those of a list that are chosen: of several with one value the first.
    chosen: BTreeSet<usize>,
}

impl<'v> Seen<'v> {
    pub fn new(field: &'v Field, value: &'v Value) -> Self {
        let mut seen = Self {
            text: "",
            chosen: BTreeSet::new(),
        };
        match value {
            Value::Text(one) if field.kind != FieldKind::List => {
                let known = field.choices.iter().find(|c| c.value == *one);
                seen.text = known.map_or(one, |c| &c.label);
            }
            Value::Text(_) | Value::Several(_) => {
                let places = field.choice_places();
                let one = |v: &str| places.get(v).copied();
                seen.chosen = match value {
                    Value::Text(text) => one(text).into_iter().collect(),
                    Value::Several(all) => all.iter().filter_map(|v| one(v)).collect(),
                    Value::Tick(_) => BTreeSet::new(),
                };
            }
            Value::Tick(_) => {}
        }
        seen
    }
}

/// Draws the fields of one file.
pub(crate) struct Painter<'a, 't> {
    pub file: &'a File,
    /// The typefaces the form names, by their names there.
    named: Dict<'a>,
    known: HashMap<Vec<u8>, (Object<'a>, Option<Rc<Font>>)>,
    budget: Budget,
    pub patience: Patience,
    pub case: Case<'t>,
    pub smallest: f64,
}

impl<'a, 't> Painter<'a, 't> {
    pub fn new(file: &'a File, form: &Dict<'a>, case: Case<'t>, smallest: f64) -> Self {
        let named = dict_of(file.find(form, "DR"));
        Self {
            file,
            named: dict_of(file.find(&named, "Font")),
            known: HashMap::new(),
            budget: Budget::new(file.unpacked),
            patience: Patience::new(file),
            case,
            smallest,
        }
    }

    /// The typeface a field names, from the form or from its old look.
    fn font(
        &mut self,
        name: &[u8],
        widget: &Widget<'a>,
    ) -> Result<(Object<'a>, Option<Rc<Font>>), Error> {
        if let Some(known) = self.known.get(name) {
            return Ok(known.clone());
        }
        let file = self.file;
        let plain = |dict: &Dict<'a>| {
            dict.0
                .iter()
                .find(|(n, _)| **n == *name)
                .map(|(_, o)| o.clone())
        };
        let mut object = plain(&self.named);
        let shared = object.is_some();
        if !shared {
            let looks = dict_of(file.find(&widget.dict, "AP"));
            let old = dict_of(file.find(&looks, "N"));
            let uses = dict_of(file.find(&old, "Resources"));
            object = plain(&dict_of(file.find(&uses, "Font")));
        }
        let Some(object) = object else {
            return Ok((Object::Null, None));
        };
        let dict = dict_of(file.follow(&object));
        let font = Rc::new(Font::read(file, &dict, &self.budget)?);
        let all = (object, Some(font));
        if shared {
            self.known.insert(name.to_vec(), all.clone());
        }
        Ok(all)
    }

    /// What is around the text of the old look, if the file says it nowhere else.
    fn kept(&self, widget: &Widget<'a>) -> Result<Option<Kept<'a>>, Error> {
        let file = self.file;
        let looks = dict_of(file.find(&widget.dict, "AP"));
        let Object::Stream(dict, data) = file.find(&looks, "N") else {
            return Ok(None);
        };
        let Some(content) = unpack(&dict, &data, &self.budget)? else {
            return Ok(None);
        };
        let Some(at) = memchr::memmem::find(&content, b"/Tx") else {
            return Ok(None);
        };
        let after = content.get(at + 3..).unwrap_or_default().trim_ascii_start();
        let before = content.get(..at).unwrap_or_default();
        let around = numbers(file, &dict, "BBox").and_then(|b| <[f64; 4]>::try_from(b).ok());
        let Some([a, b, c, d]) = around.filter(|_| after.starts_with(b"BMC")) else {
            return Ok(None);
        };
        if before.trim_ascii().is_empty() || a == c || b == d {
            return Ok(None);
        }
        let matrix = numbers(file, &dict, "Matrix")
            .and_then(|m| <[f64; 6]>::try_from(m).ok())
            .map(Matrix);
        let (open, _) = balance(before);
        let Ok(before) = std::str::from_utf8(before) else {
            return Ok(None);
        };
        let before = format!("q {before}{}Q\n", "Q ".repeat(open));
        Ok(Some(Kept {
            before,
            around: ordered([a, b, c, d]),
            matrix,
            uses: dict_of(file.find(&dict, "Resources")),
        }))
    }

    /// Whether a place has a ground or a border.
    pub fn is_framed(&self, widget: &Widget<'a>) -> bool {
        let frame = Frame::read(self.file, &widget.dict);
        frame.ground.is_some() || frame.line.is_some()
    }

    /// Draws a place of a text, a drop-down, a list or a push button. The other tells whether all of the value is seen; there is no look where there is no room.
    pub fn text(
        &mut self,
        found: &Found<'a>,
        widget: &Widget<'a>,
        value: &Seen<'_>,
    ) -> Result<Option<(Look<'a>, bool)>, Bad> {
        let file = self.file;
        let Some((width, height)) = widget.size() else {
            return Ok(None);
        };
        let field = &found.field;
        let frame = Frame::read(file, &widget.dict);
        let (matrix, width, height) = frame.turned(width, height);
        let mut look = Look {
            content: Vec::new(),
            around: [0.0, 0.0, width, height],
            matrix,
            uses: Dict::default(),
            with: Vec::new(),
            own: Object::Null,
        };
        let cells = field.longest.filter(|_| field.comb);
        let mut out = String::new();
        let plain = frame.ground.is_none() && frame.line.is_none();
        let old = if plain { self.kept(widget)? } else { None };
        if let Some(old) = old {
            out = old.before;
            (look.around, look.matrix, look.uses) = (old.around, old.matrix, old.uses);
        } else {
            frame.draw(width, height, cells.unwrap_or(1).min(1000), &mut out);
        }
        let [left, low, right, top] = look.around;
        let edge = frame.deep();
        // Text stands a little away from the frame, as Adobe's programs have it.
        let aside = 2.0 * edge.max(1.0);
        let clip = [
            left + edge,
            low + edge,
            (right - edge).max(left + edge),
            (top - edge).max(low + edge),
        ];
        // A page may end in the middle of a field.
        let back = fitted(look.matrix, look.around, widget.rect).and_then(Matrix::back);
        let on_page = widget.part.filter(|p| *p != widget.rect).zip(back);
        let view = on_page.map_or(clip, |(part, back)| {
            shared(clip, around(back, part)).unwrap_or([0.0; 4])
        });
        let style = found_style(&found.style, &widget.dict, file);
        self.budget.take(style.len())?;
        let style = Style::read(&style);
        let (object, font) = self.font(&style.font, widget)?;
        let own = font.as_deref();
        let wide = own.is_some_and(|f| f.wide);
        let mut written = Written::default();
        // What the file calls its typeface goes into the look: letters and digits only.
        let ink = Ink {
            color: &style.color,
            own: "Own",
        };
        let mut seen;
        let mut ground = String::new();
        let mut room = Room {
            left: left + aside,
            low: low + edge,
            width: right - left - 2.0 * aside,
            height: top - low - 2.0 * edge,
            side: found.side,
            size: style.size,
            smallest: self.smallest,
            clip,
            view,
        };
        let case = &mut self.case;
        let mut lay = |text: &str, apart: bool| -> Result<Vec<Line>, Bad> {
            let shown = text.replace('\t', " ");
            let lines = case.lines(own, &composed(&shown), apart)?;
            lines.map_err(Bad::Letters)
        };
        match field.kind {
            FieldKind::List => {
                room.size = if room.size > 0.0 { room.size } else { 12.0 };
                let step = room.size * LEADING;
                let count = (room.height / step).floor().max(1.0) as usize;
                let mut top = found.top;
                // All that are chosen are seen, or, if they are too far from each other, the first.
                if let (Some(first), Some(last)) = (value.chosen.first(), value.chosen.last()) {
                    top = top.max((last + 1).saturating_sub(count)).min(*first);
                }
                top = top.min(field.choices.len().saturating_sub(count));
                // One more may be seen in part.
                let some = top..top + count + 1;
                seen = value.chosen.iter().all(|n| some.contains(n));
                for (n, choice) in some.zip(field.choices.iter().skip(top)) {
                    let low = room.low + room.height - step * (n - top + 1) as f64;
                    let chosen = value.chosen.contains(&n);
                    if chosen {
                        let all = [clip[0], low, clip[2] - clip[0], step].map(number);
                        let all = all.join(" ");
                        ground.push_str(&format!("0.6 0.75686 0.8549 rg {all} re f\n"));
                    }
                    let own = Room {
                        low,
                        height: step,
                        smallest: room.size,
                        ..room
                    };
                    for one in lay(&choice.label.replace('\n', " "), false)? {
                        let whole = own.one(&one, &ink, wide, &mut written);
                        seen &= whole || !chosen;
                    }
                }
            }
            _ => {
                let mut text = value.text.to_owned();
                if field.kind == FieldKind::PushButton {
                    text = words(&frame.sign);
                    room.side = 1;
                    // As large as what else is written on a form, not as large as the button.
                    room.size = if room.size > 0.0 { room.size } else { 12.0 };
                }
                if field.password {
                    text = "*".repeat(text.chars().count());
                }
                if !field.lines {
                    text = text.replace('\n', " ");
                }
                let lines = lay(&text, cells.is_some())?;
                match (cells, &lines[..]) {
                    (Some(cells), [one]) => {
                        let own = Room {
                            left,
                            width: right - left,
                            ..room
                        };
                        seen = own.boxes(one, cells, &ink, wide, &mut written);
                    }
                    (None, [one]) if !field.lines => seen = room.one(one, &ink, wide, &mut written),
                    _ => seen = room.many(&lines, &ink, wide, &mut written),
                }
            }
        }
        let clip = [clip[0], clip[1], clip[2] - clip[0], clip[3] - clip[1]];
        let clip = clip.map(number).join(" ");
        out.push_str(&format!(
            "/Tx BMC\nq {clip} re W n\n{ground}{}Q\nEMC\n",
            written.out
        ));
        look.content = out.into_bytes();
        look.with = written.with.iter().map(|w| (ink.name(*w), *w)).collect();
        if written.with.contains(&With::Own) {
            look.own = object;
        }
        Ok(Some((look, seen)))
    }

    /// Draws a box or a round button, ticked or not, where the file has no look for it.
    pub fn tick(&self, found: &Found<'a>, widget: &Widget<'a>, on: bool) -> Option<Look<'a>> {
        let (width, height) = widget.size()?;
        let frame = Frame::read(self.file, &widget.dict);
        let (matrix, width, height) = frame.turned(width, height);
        let round =
            found.field.kind == FieldKind::RoundButtons && matches!(&frame.sign[..], b"" | b"l");
        let mut out = String::new();
        let side = width.min(height);
        let (x, y) = (width / 2.0, height / 2.0);
        if round {
            if let Some(ground) = &frame.ground {
                out.push_str(&format!("{ground} "));
                circle(x, y, side / 2.0, &mut out);
                out.push_str("f\n");
            }
            if let Some(line) = frame.line.as_ref().filter(|_| frame.thick > 0.0) {
                out.push_str(&format!("q {line} {} w ", number(frame.thick)));
                circle(x, y, (side - frame.thick) / 2.0, &mut out);
                out.push_str("S Q\n");
            }
        } else {
            frame.draw(width, height, 1, &mut out);
        }
        if on {
            let style = Style::read(found_style(&found.style, &widget.dict, self.file).as_ref());
            out.push_str(&format!("q {} ", style.color));
            let own = (side - 4.0 * frame.deep().max(1.0)).max(side / 2.0);
            let own = if style.size > 0.0 {
                own.min(style.size)
            } else {
                own
            };
            sign(
                if round {
                    b'l'
                } else {
                    frame.sign.first().copied().unwrap_or(b'4')
                },
                x,
                y,
                own,
                &mut out,
            );
            out.push_str("f Q\n");
        }
        Some(Look {
            content: out.into_bytes(),
            around: [0.0, 0.0, width, height],
            matrix,
            uses: Dict::default(),
            with: Vec::new(),
            own: Object::Null,
        })
    }
}

/// The style of a place, where it has one of its own.
fn found_style(field: &[u8], widget: &Dict<'_>, file: &File) -> Vec<u8> {
    let own = file.find(widget, "DA");
    own.text().unwrap_or(field).to_vec()
}

fn circle(x: f64, y: f64, r: f64, out: &mut String) {
    // Four curves, as near to a circle as anybody can see.
    let k = r * 0.5523;
    out.push_str(&format!("{} {} m ", number(x + r), number(y)));
    for [a, b, c, d, e, f] in [
        [r, k, k, r, 0.0, r],
        [-k, r, -r, k, -r, 0.0],
        [-r, -k, -k, -r, 0.0, -r],
        [k, -r, r, -k, r, 0.0],
    ] {
        let all = [x + a, y + b, x + c, y + d, x + e, y + f].map(number);
        out.push_str(&format!("{} c ", all.join(" ")));
    }
}

/// The sign of a ticked box, by the letter that draws it in the typeface of signs: drawn here, so that no program needs that.
fn sign(letter: u8, x: f64, y: f64, size: f64, out: &mut String) {
    let cross: &[(f64, f64)] = &[
        (-0.5, -0.38),
        (-0.12, 0.0),
        (-0.5, 0.38),
        (-0.38, 0.5),
        (0.0, 0.12),
        (0.38, 0.5),
        (0.5, 0.38),
        (0.12, 0.0),
        (0.5, -0.38),
        (0.38, -0.5),
        (0.0, -0.12),
        (-0.38, -0.5),
    ];
    let points: &[(f64, f64)] = match letter {
        b'8' => cross,
        b'n' => &[(-0.42, -0.42), (0.42, -0.42), (0.42, 0.42), (-0.42, 0.42)],
        b'u' => &[(0.0, -0.5), (0.5, 0.0), (0.0, 0.5), (-0.5, 0.0)],
        b'H' => &[
            (0.0, 0.5),
            (0.118, 0.155),
            (0.476, 0.155),
            (0.19, -0.062),
            (0.294, -0.405),
            (0.0, -0.2),
            (-0.294, -0.405),
            (-0.19, -0.062),
            (-0.476, 0.155),
            (-0.118, 0.155),
        ],
        b'l' => return circle(x, y, size * 0.4, out),
        _ => &[
            (-0.48, -0.02),
            (-0.36, 0.1),
            (-0.15, -0.14),
            (0.36, 0.46),
            (0.48, 0.36),
            (-0.14, -0.42),
        ],
    };
    for (n, (a, b)) in points.iter().enumerate() {
        let word = if n == 0 { "m" } else { "l" };
        out.push_str(&format!(
            "{} {} {word} ",
            number(x + a * size),
            number(y + b * size)
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_style_of_a_field_is_read() {
        let is = |text: &str, font: &str, size: f64, color: &str| {
            let style = Style {
                font: font.into(),
                size,
                color: color.into(),
            };
            assert_eq!(Style::read(text.as_bytes()), style, "{text}");
        };
        is("/Helv 12 Tf 0 g", "Helv", 12.0, "0 g");
        is(
            "0.000 0.000 0.502 rg /HelveticaLTStd-Bold  9.00 Tf",
            "HelveticaLTStd-Bold",
            9.0,
            "0 0 0.502 rg",
        );
        is(
            "/My#20Font 0 Tf 0 0 0 1 k 0 Tr",
            "My Font",
            0.0,
            "0 0 0 1 k",
        );
        is("", "Helv", 0.0, "0 g");
        is("/F -3 Tf 1 2 g ] Tj", "F", 0.0, "0 g");
    }
}
