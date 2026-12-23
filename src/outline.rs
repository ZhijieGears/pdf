//! What helps people find a page: the table of contents beside the pages, and what each page is called.

use std::collections::HashSet;

use crate::error::Error;
use crate::leads::{Leads, leads_to};
use crate::object::{Dict, Object};
use crate::pdf::{Pdf, dict_of, said, words};

/// A line of the table of contents people see beside the pages.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Bookmark {
    /// What it says.
    pub title: String,
    /// The page it leads to, from 0; none if it leads to none.
    pub page: Option<usize>,
    /// How far it is under others: 0 for those that are under none.
    pub level: usize,
}

/// How deep lines may be under others.
const DEEPEST: usize = 32;

impl Pdf {
    /// The table of contents people see beside the pages, from the first line to the last.
    pub fn bookmarks(&self) -> Result<Vec<Bookmark>, Error> {
        let root = dict_of(self.file.get(self.file.root));
        let top = dict_of(self.file.find(&root, "Outlines"));
        let mut leads = Leads::new(self);
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let first = |dict: &Dict<'_>| dict.get("First").and_then(Object::reference);
        // The next line on each level.
        let mut open = vec![first(&top)];
        while let Some(next) = open.pop() {
            let Some(number) = next.filter(|n| seen.insert(*n)) else {
                continue;
            };
            let line = dict_of(self.file.get(number));
            let title = self.file.find(&line, "Title");
            out.push(Bookmark {
                title: title.text().map(words).unwrap_or_default(),
                page: leads.page(leads_to(&self.file, &line)),
                level: open.len(),
            });
            open.push(line.get("Next").and_then(Object::reference));
            if open.len() < DEEPEST {
                open.push(first(&line));
            }
        }
        self.file.budget.check()?;
        Ok(out)
    }

    /// What each page is called where people see it, `iv` or `A-3`: its number from 1 if the file does not say.
    pub fn labels(&self) -> Result<Vec<String>, Error> {
        let file = &self.file;
        let root = dict_of(file.get(file.root));
        let mut parts: Vec<(usize, Dict<'_>)> = Vec::new();
        let mut seen = HashSet::new();
        let mut waiting = vec![dict_of(file.find(&root, "PageLabels"))];
        while let Some(node) = waiting.pop() {
            if let Object::List(all) = file.find(&node, "Nums") {
                for [from, own] in all.as_chunks::<2>().0 {
                    let from = file
                        .follow(from)
                        .int()
                        .and_then(|n| usize::try_from(n).ok());
                    parts.extend(from.map(|from| (from, dict_of(file.follow(own)))));
                }
            }
            if let Object::List(kids) = file.find(&node, "Kids") {
                let new = kids.iter().filter_map(Object::reference);
                let new = new.filter(|n| seen.insert(*n));
                waiting.extend(new.map(|n| dict_of(file.get(n))));
            }
        }
        file.budget.check()?;
        parts.sort_by_key(|(from, _)| *from);
        let mut out = Vec::with_capacity(self.pages().len());
        for page in 0..self.pages().len() {
            let after = parts.partition_point(|(from, _)| *from <= page);
            let Some((from, own)) = after.checked_sub(1).and_then(|n| parts.get(n)) else {
                out.push((page + 1).to_string());
                continue;
            };
            let first = file
                .find(own, "St")
                .int()
                .and_then(|n| u32::try_from(n).ok());
            let number = first.unwrap_or(1).max(1) as usize + page - from;
            let before = file.find(own, "P").text().map(words).unwrap_or_default();
            let number = match file.find(own, "S") {
                Object::Name(sort) => counted(&sort, number),
                _ => String::new(),
            };
            // Nobody reads a longer one.
            out.push(before.chars().take(1000).chain(number.chars()).collect());
        }
        Ok(out)
    }
}

/// A number as pages are counted.
fn counted(sort: &[u8], number: usize) -> String {
    const ROMAN: [(usize, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let small = match sort {
        b"R" | b"r" if number < 10_000 => {
            let mut left = number;
            let mut out = String::new();
            for (much, letters) in ROMAN {
                while left >= much {
                    left -= much;
                    out.push_str(letters);
                }
            }
            out
        }
        // a to z, then aa to zz, then aaa.
        b"A" | b"a" if number <= 26 * 100 => {
            let letter = b'a' + ((number - 1) % 26) as u8;
            String::from(char::from(letter)).repeat((number - 1) / 26 + 1)
        }
        _ => number.to_string(),
    };
    if matches!(sort, b"R" | b"A") {
        small.to_uppercase()
    } else {
        small
    }
}

/// What pages are called, as a file has it.
pub(crate) fn labels(all: &[String]) -> Object<'static> {
    let mut parts = Vec::new();
    // The number the next page has if it goes on.
    let mut next = None;
    for (page, label) in all.iter().enumerate() {
        let number = label.parse::<u32>().ok();
        let number = number.filter(|n| *n > 0 && n.to_string() == *label);
        if number.is_none() || number != next {
            let own = match number {
                Some(n) => Dict::default()
                    .with("S", Object::name("D"))
                    .with("St", Object::Int(n.into())),
                None => Dict::default().with("P", said(label)),
            };
            parts.extend([Object::Int(page as i64), Object::Dict(own)]);
        }
        next = number.and_then(|n| n.checked_add(1));
    }
    Object::Dict(Dict::default().with("Nums", Object::List(parts)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_counted_as_people_do() {
        for (sort, number, own) in [
            (b"D", 12, "12"),
            (b"r", 1994, "mcmxciv"),
            (b"R", 49, "XLIX"),
            (b"a", 26, "z"),
            (b"A", 27, "AA"),
            (b"A", 53, "AAA"),
            (b"x", 3, "3"),
        ] {
            assert_eq!(counted(sort, number), own);
        }
    }
}
