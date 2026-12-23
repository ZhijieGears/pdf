//! What a PDF file is made of: numbers, names, texts, lists of them, and references from one object to another.

use std::borrow::Cow;
use std::collections::BTreeMap;

/// How deep one thing may be in another: nothing real comes near.
const DEEPEST: usize = 100;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Object<'a> {
    #[default]
    Null,
    Bool(bool),
    Int(i64),
    /// With its digits as they stand there.
    Real(&'a [u8]),
    /// One of our own.
    Num(f64),
    Text(Cow<'a, [u8]>),
    Name(Cow<'a, [u8]>),
    List(Vec<Object<'a>>),
    Dict(Dict<'a>),
    Ref(u32),
    /// A reference that has the number of the new file already.
    New(u32),
    Stream(Dict<'a>, Cow<'a, [u8]>),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Dict<'a>(pub Vec<(Cow<'a, [u8]>, Object<'a>)>);

impl<'a> Dict<'a> {
    pub fn get(&self, name: &str) -> Option<&Object<'a>> {
        let found = self.0.iter().find(|(n, _)| **n == *name.as_bytes());
        found.map(|(_, o)| o).filter(|o| **o != Object::Null)
    }

    pub fn set(&mut self, name: &'static str, object: Object<'a>) {
        self.remove(name);
        self.0.push((Cow::Borrowed(name.as_bytes()), object));
    }

    pub fn with(mut self, name: &'static str, object: Object<'a>) -> Self {
        self.set(name, object);
        self
    }

    pub fn remove(&mut self, name: &str) -> Option<Object<'a>> {
        let at = self.0.iter().position(|(n, _)| **n == *name.as_bytes())?;
        Some(self.0.remove(at).1)
    }

    pub fn is(&self, name: &str, value: &str) -> bool {
        self.get(name).is_some_and(|o| o.is_name(value))
    }
}

impl<'a> Object<'a> {
    pub fn name(name: &'static str) -> Self {
        Self::Name(Cow::Borrowed(name.as_bytes()))
    }

    pub fn is_name(&self, name: &str) -> bool {
        matches!(self, Self::Name(n) if **n == *name.as_bytes())
    }

    pub fn int(&self) -> Option<i64> {
        if let Self::Int(n) = self {
            Some(*n)
        } else {
            None
        }
    }

    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Int(n) => Some(*n as f64),
            Self::Num(n) => Some(*n),
            Self::Real(digits) => std::str::from_utf8(digits).ok()?.parse().ok(),
            Self::Null
            | Self::Bool(_)
            | Self::Text(_)
            | Self::Name(_)
            | Self::List(_)
            | Self::Dict(_)
            | Self::Ref(_)
            | Self::New(_)
            | Self::Stream(..) => None,
        }
    }

    pub fn dict(&self) -> Option<&Dict<'a>> {
        if let Self::Dict(dict) | Self::Stream(dict, _) = self {
            Some(dict)
        } else {
            None
        }
    }

    pub fn into_dict(self) -> Option<Dict<'a>> {
        if let Self::Dict(dict) | Self::Stream(dict, _) = self {
            Some(dict)
        } else {
            None
        }
    }

    pub fn list(&self) -> Option<&[Object<'a>]> {
        if let Self::List(list) = self {
            Some(list)
        } else {
            None
        }
    }

    pub fn text(&self) -> Option<&[u8]> {
        if let Self::Text(text) = self {
            Some(text)
        } else {
            None
        }
    }

    pub fn reference(&self) -> Option<u32> {
        if let Self::Ref(n) = self {
            Some(*n)
        } else {
            None
        }
    }

    /// The same, with nothing of it in what it was read from.
    #[cfg(feature = "read")]
    pub fn owned(self) -> Object<'static> {
        let dict = |d: Dict<'a>| {
            let each = d.0.into_iter();
            Dict(
                each.map(|(n, o)| (Cow::Owned(n.into_owned()), o.owned()))
                    .collect(),
            )
        };
        match self {
            Self::Null => Object::Null,
            Self::Bool(b) => Object::Bool(b),
            Self::Int(n) => Object::Int(n),
            Self::Real(_) => Object::Num(self.number().unwrap_or(0.0)),
            Self::Num(n) => Object::Num(n),
            Self::Text(text) => Object::Text(Cow::Owned(text.into_owned())),
            Self::Name(name) => Object::Name(Cow::Owned(name.into_owned())),
            Self::List(all) => Object::List(all.into_iter().map(Self::owned).collect()),
            Self::Dict(own) => Object::Dict(dict(own)),
            Self::Ref(n) => Object::Ref(n),
            Self::New(n) => Object::New(n),
            Self::Stream(own, data) => Object::Stream(dict(own), Cow::Owned(data.into_owned())),
        }
    }

    /// Whether it names another object.
    pub fn refers(&self) -> bool {
        match self {
            Self::Ref(_) | Self::New(_) => true,
            Self::List(list) => list.iter().any(Self::refers),
            Self::Dict(dict) | Self::Stream(dict, _) => dict.0.iter().any(|(_, o)| o.refers()),
            Self::Null
            | Self::Bool(_)
            | Self::Int(_)
            | Self::Real(_)
            | Self::Num(_)
            | Self::Text(_)
            | Self::Name(_) => false,
        }
    }

    /// Every dictionary in it, itself first.
    #[cfg(feature = "read")]
    pub fn dicts(&self) -> Vec<&Dict<'a>> {
        let mut all = Vec::new();
        let mut waiting = vec![self];
        while let Some(object) = waiting.pop() {
            match object {
                Self::Dict(dict) | Self::Stream(dict, _) => {
                    all.push(dict);
                    waiting.extend(dict.0.iter().map(|(_, o)| o));
                }
                Self::List(list) => waiting.extend(list),
                _ => {}
            }
        }
        all
    }

    /// Changes every text in it.
    pub fn texts(&mut self, change: &mut impl FnMut(&[u8]) -> Vec<u8>) {
        match self {
            Self::Text(text) => *text = Cow::Owned(change(text)),
            Self::List(list) => list.iter_mut().for_each(|o| o.texts(change)),
            Self::Dict(dict) | Self::Stream(dict, _) => {
                dict.0.iter_mut().for_each(|(_, o)| o.texts(change));
            }
            Self::Null
            | Self::Bool(_)
            | Self::Int(_)
            | Self::Real(_)
            | Self::Num(_)
            | Self::Name(_)
            | Self::Ref(_)
            | Self::New(_) => {}
        }
    }

    /// As it stands in a file. Of a stream only its dictionary: the bytes are written by who has them.
    pub fn write(&self, out: &mut Vec<u8>) {
        self.write_with(&BTreeMap::new(), out);
    }

    /// Writes it for a file in which some numbers were used again: how often is said with each.
    pub fn write_with(&self, late: &BTreeMap<u32, u16>, out: &mut Vec<u8>) {
        match self {
            Self::Null => out.extend_from_slice(b"null"),
            Self::Bool(yes) => out.extend_from_slice(if *yes { b"true" } else { b"false" }),
            Self::Int(n) => out.extend_from_slice(n.to_string().as_bytes()),
            Self::Real(digits) => out.extend_from_slice(digits),
            Self::Num(n) => out.extend_from_slice(crate::page::number(*n).as_bytes()),
            Self::Text(text) => write_text(text, out),
            Self::Name(name) => write_name(name, out),
            Self::Ref(n) | Self::New(n) => {
                let late = late.get(n).copied().unwrap_or(0);
                out.extend_from_slice(format!("{n} {late} R").as_bytes());
            }
            Self::List(list) => {
                out.push(b'[');
                for (n, o) in list.iter().enumerate() {
                    if n > 0 {
                        out.push(b' ');
                    }
                    o.write_with(late, out);
                }
                out.push(b']');
            }
            Self::Dict(dict) | Self::Stream(dict, _) => {
                out.extend_from_slice(b"<<");
                for (name, o) in dict.0.iter().filter(|(_, o)| *o != Self::Null) {
                    write_name(name, out);
                    if !matches!(
                        o,
                        Self::Name(_) | Self::Text(_) | Self::List(_) | Self::Dict(_)
                    ) {
                        out.push(b' ');
                    }
                    o.write_with(late, out);
                }
                out.extend_from_slice(b">>");
            }
        }
    }
}

const HEX: &[u8; 16] = b"0123456789ABCDEF";

fn hex(b: u8, out: &mut Vec<u8>) {
    out.extend(
        [b >> 4, b & 15]
            .iter()
            .filter_map(|n| HEX.get(usize::from(*n))),
    );
}

fn write_name(name: &[u8], out: &mut Vec<u8>) {
    out.push(b'/');
    for &b in name {
        if b.is_ascii_graphic() && !is_delimiter(b) && b != b'#' {
            out.push(b);
        } else {
            out.push(b'#');
            hex(b, out);
        }
    }
}

fn write_text(text: &[u8], out: &mut Vec<u8>) {
    if text.iter().filter(|b| !(b' '..=b'~').contains(*b)).count() * 4 > text.len() {
        out.push(b'<');
        text.iter().for_each(|b| hex(*b, out));
        out.push(b'>');
        return;
    }
    out.push(b'(');
    for &b in text {
        match b {
            b'(' | b')' | b'\\' => out.extend([b'\\', b]),
            b'\r' => out.extend_from_slice(b"\\r"),
            _ => out.push(b),
        }
    }
    out.push(b')');
}

pub(crate) fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\n' | b'\r' | b'\t' | 0 | 0x0C)
}

fn is_delimiter(b: u8) -> bool {
    matches!(
        b,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

fn is_regular(b: u8) -> bool {
    !is_space(b) && !is_delimiter(b)
}

/// Goes through the bytes of a file.
#[derive(Clone, Debug)]
pub(crate) struct Lexer<'a> {
    pub bytes: &'a [u8],
    pub at: usize,
}

impl<'a> Lexer<'a> {
    pub fn new(bytes: &'a [u8], at: usize) -> Self {
        Self { bytes, at }
    }

    fn rest(&self) -> &'a [u8] {
        self.bytes.get(self.at..).unwrap_or_default()
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    /// Goes past space and comments.
    pub fn space(&mut self) {
        while let Some(b) = self.peek() {
            if b == b'%' {
                let end = memchr::memchr2(b'\n', b'\r', self.rest());
                self.at = end.map_or(self.bytes.len(), |n| self.at + n);
            } else if is_space(b) {
                self.at += 1;
            } else {
                break;
            }
        }
    }

    fn while_(&mut self, fits: impl Fn(u8) -> bool) -> &'a [u8] {
        let rest = self.rest();
        let len = rest.iter().position(|b| !fits(*b)).unwrap_or(rest.len());
        self.at += len;
        rest.get(..len).unwrap_or_default()
    }

    /// Takes a word if it is next.
    pub fn word(&mut self, word: &str) -> bool {
        self.space();
        let rest = self.rest();
        let ends = rest.get(word.len()).is_none_or(|b| !is_regular(*b));
        let there = rest.starts_with(word.as_bytes()) && ends;
        if there {
            self.at += word.len();
        }
        there
    }

    /// The word that is next, if it is one that does something: neither a number nor a name.
    pub fn verb(&mut self) -> Option<&'a [u8]> {
        self.space();
        let begins = |b: u8| b.is_ascii_alphabetic() || matches!(b, b'\'' | b'"');
        self.peek().filter(|b| begins(*b))?;
        Some(self.while_(is_regular))
    }

    /// A whole number without a sign.
    pub fn count(&mut self) -> Option<u64> {
        self.space();
        let from = self.at;
        let digits = self.while_(|b| b.is_ascii_digit());
        let n = std::str::from_utf8(digits).ok()?.parse().ok();
        if n.is_none() {
            self.at = from;
        }
        n
    }

    /// The number and the version of an object that begins here: `12 0 obj`.
    pub fn head(&mut self) -> Option<(u32, u16)> {
        let number = u32::try_from(self.count()?).ok()?;
        let version = u16::try_from(self.count()?).ok()?;
        self.space();
        // Some write `obj` and what follows as one word.
        self.rest().starts_with(b"obj").then(|| {
            self.at += 3;
            (number, version)
        })
    }

    pub fn object(&mut self) -> Option<Object<'a>> {
        self.object_in(0)
    }

    fn object_in(&mut self, depth: usize) -> Option<Object<'a>> {
        if depth > DEEPEST {
            return None;
        }
        self.space();
        match self.peek()? {
            b'/' => Some(Object::Name(self.name())),
            b'(' => self.text().map(Object::Text),
            b'<' if self.rest().get(1) == Some(&b'<') => {
                self.at += 2;
                let mut dict = Dict::default();
                loop {
                    self.space();
                    match self.peek()? {
                        b'/' => {
                            let name = self.name();
                            self.space();
                            // A name without a value: seen in real files.
                            if self.rest().starts_with(b">>") {
                                continue;
                            }
                            dict.0.push((name, self.object_in(depth + 1)?));
                        }
                        b'>' if self.rest().get(1) == Some(&b'>') => {
                            self.at += 2;
                            return Some(Object::Dict(dict));
                        }
                        _ => return None,
                    }
                }
            }
            b'<' => {
                self.at += 1;
                let digits = self.while_(|b| b != b'>');
                self.at += 1;
                Some(Object::Text(Cow::Owned(from_hex(digits))))
            }
            b'[' => {
                self.at += 1;
                let mut list = Vec::new();
                loop {
                    self.space();
                    if self.peek()? == b']' {
                        self.at += 1;
                        return Some(Object::List(list));
                    }
                    list.push(self.object_in(depth + 1)?);
                }
            }
            b if b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.') => self.number(),
            _ => {
                for (word, object) in [
                    ("null", Object::Null),
                    ("true", Object::Bool(true)),
                    ("false", Object::Bool(false)),
                ] {
                    if self.word(word) {
                        return Some(object);
                    }
                }
                None
            }
        }
    }

    fn number(&mut self) -> Option<Object<'a>> {
        let digits = self.while_(is_regular);
        let plain = std::str::from_utf8(digits).ok()?;
        if let Ok(n) = plain.parse::<i64>() {
            // Two whole numbers and an R are a reference.
            if n >= 0 && plain.bytes().all(|b| b.is_ascii_digit()) {
                let after = self.at;
                if self.count().is_some() && self.word("R") {
                    return Some(u32::try_from(n).map_or(Object::Null, Object::Ref));
                }
                self.at = after;
            }
            return Some(Object::Int(n));
        }
        let fine = plain
            .bytes()
            .enumerate()
            .all(|(n, b)| b.is_ascii_digit() || b == b'.' || (n == 0 && matches!(b, b'+' | b'-')));
        if fine && plain.parse::<f64>().is_ok() {
            return Some(Object::Real(digits));
        }
        // `--5`, `1.2.3`, `0.-3`: other programs take such a number for nought.
        plain
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+'))
            .then_some(Object::Int(0))
    }

    fn name(&mut self) -> Cow<'a, [u8]> {
        self.at += 1;
        let raw = self.while_(is_regular);
        if !raw.contains(&b'#') {
            return Cow::Borrowed(raw);
        }
        let mut out = Vec::with_capacity(raw.len());
        let mut rest = raw;
        while let Some((&b, more)) = rest.split_first() {
            rest = more;
            let digits = (b == b'#').then(|| more.get(..2)).flatten();
            match digits.and_then(|d| Some(digit(*d.first()?)? << 4 | digit(*d.get(1)?)?)) {
                Some(b) => {
                    out.push(b);
                    rest = more.get(2..).unwrap_or_default();
                }
                None => out.push(b),
            }
        }
        Cow::Owned(out)
    }

    fn text(&mut self) -> Option<Cow<'a, [u8]>> {
        self.at += 1;
        let rest = self.rest();
        let special = |b: &u8| matches!(b, b'(' | b')' | b'\\' | b'\r');
        let first = rest.iter().position(special)?;
        if rest.get(first) == Some(&b')') {
            self.at += first + 1;
            return rest.get(..first).map(Cow::Borrowed);
        }
        let mut out = rest.get(..first)?.to_vec();
        self.at += first;
        let mut open = 0;
        loop {
            let b = self.peek()?;
            self.at += 1;
            match b {
                b'(' => open += 1,
                b')' if open == 0 => return Some(Cow::Owned(out)),
                b')' => open -= 1,
                b'\r' => {
                    if self.peek() == Some(b'\n') {
                        self.at += 1;
                    }
                    out.push(b'\n');
                    continue;
                }
                b'\\' => {
                    let b = self.peek()?;
                    self.at += 1;
                    match b {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'\n' => {}
                        b'\r' => {
                            if self.peek() == Some(b'\n') {
                                self.at += 1;
                            }
                        }
                        b'0'..=b'7' => {
                            let mut n = u32::from(b - b'0');
                            for _ in 0..2 {
                                let Some(d @ b'0'..=b'7') = self.peek() else {
                                    break;
                                };
                                n = n * 8 + u32::from(d - b'0');
                                self.at += 1;
                            }
                            out.push(n as u8);
                        }
                        other => out.push(other),
                    }
                    continue;
                }
                _ => {}
            }
            out.push(b);
        }
    }
}

fn digit(b: u8) -> Option<u8> {
    char::from(b).to_digit(16).map(|n| n as u8)
}

pub(crate) fn from_hex(digits: &[u8]) -> Vec<u8> {
    let digits: Vec<u8> = digits.iter().filter_map(|b| digit(*b)).collect();
    let pairs = digits.chunks(2);
    pairs
        .map(|p| p.first().map_or(0, |a| a << 4) | p.get(1).copied().unwrap_or(0))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn again(text: &str) -> String {
        let object = Lexer::new(text.as_bytes(), 0).object();
        let mut out = Vec::new();
        match object {
            Some(object) => object.write(&mut out),
            None => out.extend_from_slice(b"-"),
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    #[test]
    fn objects_are_read_and_written() {
        for (text, is) in [
            (
                "<< /A 1 /B[1 0 R 2 3]/C(x) >>",
                "<</A 1/B[1 0 R 2 3]/C(x)>>",
            ),
            ("% why\n  -0.50", "-0.50"),
            ("+7", "7"),
            ("(a(b)\\)\\101\\\r\nc\r\nd)", "(a\\(b\\)\\)Ac\nd)"),
            ("<48 656C6C6F2>", "(Hello )"),
            ("<00FF>", "<00FF>"),
            ("/A#20B#", "/A#20B#23"),
            ("[true false null]", "[true false null]"),
            ("<</A null/B 1>>", "<</B 1>>"),
            ("<</A>>", "<<>>"),
            ("--5", "0"),
            ("[1 0 obj]", "-"),
            ("(open", "-"),
            ("<</A 1", "-"),
            ("99999999999 0 R", "null"),
        ] {
            assert_eq!(again(text), is, "{text}");
        }
        assert_eq!(again(&"[".repeat(5000)), "-");
    }
}
