//! What a page is drawn by, one step after the other, with what each is told.

use std::borrow::Cow;

use crate::object::{Dict, Lexer, Object, is_space};

/// One step.
#[derive(Clone, Debug)]
pub(crate) struct Op<'a> {
    /// Which of all it is, from 0.
    pub number: usize,
    pub verb: &'a [u8],
    pub told: Vec<Object<'a>>,
    /// The bytes of a picture that stands in the content itself. What it is told is then one dictionary, its names written out.
    pub picture: Option<&'a [u8]>,
}

impl Op<'_> {
    pub fn numbers<const N: usize>(&self) -> Option<[f64; N]> {
        let from = self.told.len().checked_sub(N)?;
        let mut out = [0.0; N];
        for (n, o) in out.iter_mut().zip(self.told.get(from..)?) {
            *n = o.number().filter(|n| n.is_finite())?;
        }
        Some(out)
    }

    /// The name it is told, last of all.
    pub fn name(&self) -> Option<&str> {
        match self.told.last()? {
            Object::Name(name) => std::str::from_utf8(name).ok(),
            _ => None,
        }
    }

    pub fn write(&self, out: &mut Vec<u8>) {
        if let Some(data) = self.picture {
            out.extend_from_slice(b"BI\n");
            for (name, object) in self
                .told
                .first()
                .and_then(Object::dict)
                .iter()
                .flat_map(|d| &d.0)
            {
                Object::Name(name.clone()).write(out);
                out.push(b' ');
                object.write(out);
                out.push(b'\n');
            }
            out.extend_from_slice(b"ID ");
            out.extend_from_slice(data);
            out.extend_from_slice(b"\nEI\n");
            return;
        }
        for object in &self.told {
            object.write(out);
            out.push(b' ');
        }
        out.extend_from_slice(self.verb);
        out.push(b'\n');
    }
}

/// What a step may be told at most; those of a picture's colors are the longest.
const MOST_TOLD: usize = 64;

pub(crate) struct Ops<'a> {
    lexer: Lexer<'a>,
    number: usize,
}

impl<'a> Ops<'a> {
    pub fn new(content: &'a [u8]) -> Self {
        Self {
            lexer: Lexer::new(content, 0),
            number: 0,
        }
    }

    /// A picture in the content itself, after its `BI`.
    fn picture(&mut self) -> (Dict<'a>, &'a [u8]) {
        let mut dict = Dict::default();
        while !self.lexer.word("ID") {
            let Some(Object::Name(name)) = self.lexer.object() else {
                return (dict, b"");
            };
            let Some(value) = self.lexer.object() else {
                return (dict, b"");
            };
            let long = |short: Cow<'a, [u8]>, all: &[(&str, &'static str)]| {
                let found = all.iter().find(|(s, _)| s.as_bytes() == &*short);
                found.map_or(short, |(_, long)| Cow::Borrowed(long.as_bytes()))
            };
            let name = long(name, &NAMES);
            let value = match value {
                Object::Name(own) => Object::Name(long(own, &VALUES)),
                Object::List(all) if *name != *b"Decode" => {
                    let each = all.into_iter().map(|o| match o {
                        Object::Name(own) => Object::Name(long(own, &VALUES)),
                        other => other,
                    });
                    Object::List(each.collect())
                }
                other => other,
            };
            dict.0.push((name, value));
        }
        let from = self.lexer.at + 1;
        let bytes: &'a [u8] = self.lexer.bytes;
        let rest = bytes.get(from..).unwrap_or_default();
        // One that is not packed says how long it is.
        let int = |name: &str| {
            dict.get(name)
                .and_then(Object::int)
                .and_then(|n| u64::try_from(n).ok())
        };
        let colors = match dict.get("ColorSpace") {
            Some(o) if o.is_name("DeviceRGB") => 3,
            Some(o) if o.is_name("DeviceCMYK") => 4,
            _ => 1,
        };
        let bits = int("BitsPerComponent").unwrap_or(1);
        let least = || {
            let row = int("Width")?
                .checked_mul(bits)?
                .checked_mul(colors)?
                .div_ceil(8);
            usize::try_from(row.checked_mul(int("Height")?)?).ok()
        };
        let least = if dict.get("Filter").is_none() {
            least()
        } else {
            None
        };
        let least = least.unwrap_or(0).min(rest.len());
        let tail = rest.get(least..).unwrap_or_default();
        let end = memchr::memmem::find_iter(tail, b"EI").find(|n| {
            let before = (least + n)
                .checked_sub(1)
                .and_then(|n| rest.get(n))
                .copied();
            let after = tail.get(n + 2..).unwrap_or_default();
            // What follows is a content again, not more of the picture.
            let is_content = after
                .iter()
                .take(12)
                .all(|b| is_space(*b) || b.is_ascii_graphic());
            before.is_none_or(|b| is_space(b) || *n == 0)
                && after.first().is_none_or(|b| is_space(*b))
                && is_content
        });
        let end = end.map_or(rest.len(), |n| least + n);
        self.lexer.at = (from + end + 2).min(bytes.len());
        let mut data = rest.get(..end).unwrap_or_default();
        // The space before the end is not of it.
        if data.len() > least && data.last().is_some_and(|b| is_space(*b)) {
            data = data.get(..data.len() - 1).unwrap_or_default();
        }
        (dict, data)
    }
}

const NAMES: [(&str, &str); 9] = [
    ("BPC", "BitsPerComponent"),
    ("CS", "ColorSpace"),
    ("D", "Decode"),
    ("DP", "DecodeParms"),
    ("F", "Filter"),
    ("H", "Height"),
    ("IM", "ImageMask"),
    ("I", "Interpolate"),
    ("W", "Width"),
];

const VALUES: [(&str, &str); 11] = [
    ("G", "DeviceGray"),
    ("RGB", "DeviceRGB"),
    ("CMYK", "DeviceCMYK"),
    ("I", "Indexed"),
    ("AHx", "ASCIIHexDecode"),
    ("A85", "ASCII85Decode"),
    ("LZW", "LZWDecode"),
    ("Fl", "FlateDecode"),
    ("RL", "RunLengthDecode"),
    ("CCF", "CCITTFaxDecode"),
    ("DCT", "DCTDecode"),
];

impl<'a> Iterator for Ops<'a> {
    type Item = Op<'a>;

    fn next(&mut self) -> Option<Op<'a>> {
        let mut told = Vec::new();
        loop {
            self.lexer.space();
            if self.lexer.at >= self.lexer.bytes.len() {
                return None;
            }
            let before = self.lexer.at;
            if let Some(object) = self.lexer.object() {
                if told.len() < MOST_TOLD {
                    told.push(object);
                }
                continue;
            }
            self.lexer.at = before;
            let Some(verb) = self.lexer.verb() else {
                // Nothing that belongs in a content.
                self.lexer.at = before + 1;
                continue;
            };
            let number = self.number;
            self.number += 1;
            let mut picture = None;
            if verb == b"BI" {
                let (dict, data) = self.picture();
                told = vec![Object::Dict(dict)];
                picture = Some(data);
            }
            return Some(Op {
                number,
                verb,
                told,
                picture,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(content: &[u8]) -> String {
        let mut out = Vec::new();
        Ops::new(content).for_each(|op| op.write(&mut out));
        String::from_utf8_lossy(&out)
            .replace('\n', " ")
            .trim()
            .to_owned()
    }

    #[test]
    fn steps_are_read_with_what_they_are_told() {
        for (content, is) in [
            ("q 1 0 0 1 5 5 cm Q", "q 1 0 0 1 5 5 cm Q"),
            (
                "/F 12 Tf(a\\)b)Tj [<41>-20(B)]TJ T*",
                "/F 12 Tf (a\\)b) Tj [(A) -20 (B)] TJ T*",
            ),
            (
                "0 0 0 RG 1 0 0 rg % (secret) Tj\n f*",
                "0 0 0 RG 1 0 0 rg f*",
            ),
            ("(x)' 1 2 (y)\" ) > ] n", "(x) ' 1 2 (y) \" n"),
            (
                "/Span <</MCID 1/ActualText(z)>> BDC EMC",
                "/Span <</MCID 1/ActualText(z)>> BDC EMC",
            ),
            ("true false null xx", "true false null xx"),
            (
                "BI /W 2 /H 1 /BPC 8 /CS /G ID \x20EI EI Q",
                "BI /Width 2 /Height 1 /BitsPerComponent 8 /ColorSpace /DeviceGray ID  EI EI Q",
            ),
            (
                "BI /W 9/H 9/F [/AHx /Fl] ID ab EI\x01 EI Q",
                "BI /Width 9 /Height 9 /Filter [/ASCIIHexDecode /FlateDecode] ID ab EI\x01 EI Q",
            ),
        ] {
            assert_eq!(written(content.as_bytes()), is, "{content}");
        }
    }
}
