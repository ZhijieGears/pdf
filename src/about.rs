//! What a file says of itself: its title, who made it, and when.

use crate::error::Error;
use crate::object::Object;
use crate::pdf::{Pdf, dict_of, said, words};

/// What a file says of itself. Nothing makes sure that it is true.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct About {
    /// Its title.
    pub title: String,
    /// Who wrote it.
    pub author: String,
    /// What it is about.
    pub subject: String,
    /// Words to find it by.
    pub keywords: String,
    /// The program it was written with.
    pub creator: String,
    /// The program that made a PDF of it.
    pub producer: String,
    /// When it was made, as `2026-12-23T09:30:00+01:00`, or as much of that as the file says; as the file has it if that is no time.
    pub created: String,
    /// When it was last changed, in the same way.
    pub changed: String,
}

/// The names PDF has for them, in the same order; the last two are times.
const NAMES: [&str; 8] = [
    "Title",
    "Author",
    "Subject",
    "Keywords",
    "Creator",
    "Producer",
    "CreationDate",
    "ModDate",
];

impl About {
    fn all(&self) -> [&String; 8] {
        [
            &self.title,
            &self.author,
            &self.subject,
            &self.keywords,
            &self.creator,
            &self.producer,
            &self.created,
            &self.changed,
        ]
    }

    /// Those that are to be said, by the names PDF has for them.
    pub(crate) fn written(&self) -> Result<Vec<(&'static str, Object<'static>)>, Error> {
        let mut out = Vec::new();
        for (n, (name, text)) in NAMES.into_iter().zip(self.all()).enumerate() {
            if text.is_empty() {
                continue;
            }
            let own = if n < 6 { said(text) } else { date(text)? };
            out.push((name, own));
        }
        Ok(out)
    }
}

impl Pdf {
    /// What the file says of itself; empty texts where it says nothing.
    pub fn about(&self) -> About {
        let info = self.file.info.map(|n| dict_of(self.file.get(n)));
        let info = info.unwrap_or_default();
        let text = |name: &str| {
            let own = self.file.find(&info, name);
            own.text().map(words).unwrap_or_default()
        };
        About {
            title: text("Title"),
            author: text("Author"),
            subject: text("Subject"),
            keywords: text("Keywords"),
            creator: text("Creator"),
            producer: text("Producer"),
            created: time(&text("CreationDate")),
            changed: time(&text("ModDate")),
        }
    }
}

/// Takes numbers of so many digits off a text, as long as there are any.
fn numbers<'t>(text: &mut &'t str, wide: &[usize]) -> Option<Vec<&'t str>> {
    let mut out = Vec::new();
    for wide in wide {
        if !text.starts_with(|c: char| c.is_ascii_digit()) {
            break;
        }
        let own = text.get(..*wide)?;
        if !own.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        out.push(own);
        *text = text.get(*wide..)?;
    }
    Some(out)
}

/// Whether there is such a time: year, month, day, hour, minute, second, as far as they are given.
fn is_time(parts: &[&str]) -> bool {
    let own: Vec<u32> = parts.iter().filter_map(|p| p.parse().ok()).collect();
    let part = |n: usize, none: u32| own.get(n).copied().unwrap_or(none);
    let (year, month) = (part(0, 0), part(1, 1));
    let is_leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        2 if is_leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    !own.is_empty()
        && (1..=12).contains(&month)
        && (1..=days).contains(&part(2, 1))
        && part(3, 0) < 24
        && part(4, 0) < 60
        && part(5, 0) < 60
}

/// How far a clock is ahead: `Z`, or a sign, hours and minutes. Nothing may come after it.
fn zone(text: &str, between: char) -> Option<Option<(char, &str, &str)>> {
    let Some(sign) = text.chars().next() else {
        return Some(None);
    };
    let mut rest = text.get(1..)?;
    let hours = numbers(&mut rest, &[2])?;
    rest = rest.strip_prefix(between).unwrap_or(rest);
    let minutes = numbers(&mut rest, &[2])?;
    rest = rest.strip_prefix('\'').unwrap_or(rest);
    let (hours, minutes) = (hours.first().copied(), minutes.first().copied());
    let is_one = is_time(&[
        "2000",
        "01",
        "01",
        hours.unwrap_or("0"),
        minutes.unwrap_or("0"),
    ]);
    match (sign, hours) {
        ('Z', _) if rest.is_empty() => Some(Some(('Z', "", ""))),
        ('+' | '-', Some(hours)) if rest.is_empty() && is_one => {
            Some(Some((sign, hours, minutes.unwrap_or("00"))))
        }
        _ => None,
    }
}

/// A time of a file as everybody writes it; as it is if it is none.
pub(crate) fn time(text: &str) -> String {
    let own = || {
        let mut rest = text.trim();
        rest = rest.strip_prefix("D:").unwrap_or(rest);
        let parts = numbers(&mut rest, &[4, 2, 2, 2, 2, 2])?;
        let zone = zone(rest, '\'')?;
        if !is_time(&parts) {
            return None;
        }
        let mut out = String::new();
        for (part, before) in parts.iter().zip(["", "-", "-", "T", ":", ":"]) {
            out.push_str(before);
            out.push_str(part);
        }
        if parts.len() > 3 {
            out.push_str(":00:00".get(3 * (parts.len() - 4)..).unwrap_or_default());
            match zone {
                Some(('Z', ..)) => out.push('Z'),
                Some((sign, hours, minutes)) => {
                    out.push(sign);
                    out.push_str(&format!("{hours}:{minutes}"));
                }
                None => {}
            }
        }
        Some(out)
    };
    own().unwrap_or_else(|| text.to_owned())
}

/// A time as a file has it.
pub(crate) fn date(text: &str) -> Result<Object<'static>, Error> {
    let own = || {
        let mut rest = text;
        let mut parts = Vec::new();
        for (before, wide) in [("", 4), ("-", 2), ("-", 2), ("T", 2), (":", 2), (":", 2)] {
            let Some(after) = rest.strip_prefix(before).filter(|r| !r.is_empty()) else {
                break;
            };
            // What comes after the minus may be a zone, but only after an hour.
            let mut after = after;
            let part = numbers(&mut after, &[wide])?;
            parts.push(*part.first()?);
            rest = after;
        }
        // Less than a second is not said.
        if let Some(after) = rest.strip_prefix('.').filter(|_| parts.len() == 6) {
            rest = after.trim_start_matches(|c: char| c.is_ascii_digit());
        }
        let zone = zone(rest, ':')?;
        // An hour alone is no time.
        let is_whole = parts.len() != 4 && (zone.is_none() || parts.len() > 4);
        if !is_whole || !is_time(&parts) {
            return None;
        }
        let zone = match zone {
            Some(('Z', ..)) => "Z".to_owned(),
            Some((sign, hours, minutes)) => format!("{sign}{hours}'{minutes}'"),
            None => String::new(),
        };
        Some(format!("D:{}{zone}", parts.concat()))
    };
    let own = own().ok_or_else(|| Error::BadTime(text.to_owned()))?;
    Ok(Object::Text(own.into_bytes().into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_go_there_and_back() {
        for (file, own, back) in [
            ("D:20261223093005+01'00'", "2026-12-23T09:30:05+01:00", ""),
            (
                "D:20261223093005-0330",
                "2026-12-23T09:30:05-03:30",
                "D:20261223093005-03'30'",
            ),
            ("D:20240229235959Z", "2024-02-29T23:59:59Z", ""),
            (
                "20261223093005Z00'00'",
                "2026-12-23T09:30:05Z",
                "D:20261223093005Z",
            ),
            ("D:20261223093005", "2026-12-23T09:30:05", ""),
            ("D:202612230930", "2026-12-23T09:30:00", "D:20261223093000"),
            ("D:2026122309", "2026-12-23T09:00:00", "D:20261223090000"),
            ("D:20261223", "2026-12-23", ""),
            ("D:2026", "2026", ""),
        ] {
            assert_eq!(time(file), own);
            let back = if back.is_empty() { file } else { back };
            let written = date(own).map(|o| o.text().map(<[u8]>::to_vec));
            assert_eq!(written, Ok(Some(back.as_bytes().to_vec())), "{own}");
        }
        for none in [
            "Tue Dec 1 2026",
            "D:20261323",
            "D:20230229",
            "D:20261223093005+",
            "",
            "D:202612230",
            "D:20261223256060",
        ] {
            assert_eq!(time(none), none);
        }
        for none in [
            "2026-13-01",
            "26-12-23",
            "2026-12-23T09",
            "2026-12-23 09:30",
            "2026-12-23T09:30x",
            "2026-12-23T09:30+25:00",
            "",
            "é",
            "2026-1é",
            "2026-12-23Z",
        ] {
            assert_eq!(date(none), Err(Error::BadTime(none.to_owned())));
        }
        assert!(date("2026-12-23T09:30:05.123456Z").is_ok());
    }
}
