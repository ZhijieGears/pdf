//! What helps people find a page: the table of contents beside the pages, and what each page is called.

use std::collections::HashSet;

use crate::copy::Copier;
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

/// A line of the table of contents people see beside the pages.
#[derive(Clone, Debug)]
pub(crate) struct Mark {
    pub title: String,
    pub page: usize,
    pub kids: Vec<Mark>,
}

/// How deep lines may be under others.
pub(crate) const DEEPEST: usize = 32;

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

/// Puts a line under the last ones, as deep as asked for or as there are any.
pub(crate) fn under(all: &mut Vec<Mark>, level: usize, mark: Mark) {
    match all.last_mut() {
        Some(last) if level > 0 => under(&mut last.kids, level - 1, mark),
        _ => all.push(mark),
    }
}

/// Lines without those for a page that is no more; those under such a one go up.
pub(crate) fn without(marks: Vec<Mark>, page: usize) -> Vec<Mark> {
    let mut out = Vec::with_capacity(marks.len());
    for mut mark in marks {
        mark.kids = without(mark.kids, page);
        if mark.page == page {
            out.append(&mut mark.kids);
        } else {
            mark.page -= usize::from(mark.page > page);
            out.push(mark);
        }
    }
    out
}

/// A line of a table of contents as its file has it.
struct Line<'a> {
    number: u32,
    dict: Dict<'a>,
    under: Vec<Line<'a>>,
}

impl<'a> Copier<'_, 'a> {
    /// The table of contents, put together of those of all files; nothing if that of the first file stays as it is.
    pub fn marks(&mut self, goes_on: bool, only: bool) -> Vec<Mark> {
        let mut all = self.new.marks.clone();
        if only {
            all.sort_by_key(|m| m.page);
            return all;
        }
        let mut own = 0;
        for file in 0..self.new.files.len() {
            let Some(pdf) = self.file(file) else { continue };
            let root = dict_of(pdf.file.get(pdf.file.root));
            let first = dict_of(pdf.file.find(&root, "Outlines"));
            let mut seen = HashSet::new();
            let marks = self.lines(file, pdf, &first, &mut seen, 0);
            if file == 0 {
                own = marks.len();
            }
            all.extend(marks);
        }
        if goes_on && all.len() == own {
            return Vec::new();
        }
        all.sort_by_key(|m| m.page);
        all
    }

    /// The lines under one; of one whose page is not here, those under it.
    fn lines(
        &mut self,
        file: usize,
        pdf: &'a Pdf,
        above: &Dict<'a>,
        seen: &mut HashSet<u32>,
        deep: usize,
    ) -> Vec<Mark> {
        let mut all = Vec::new();
        let mut next = above.get("First").and_then(Object::reference);
        while let Some(number) = next.filter(|n| deep < 32 && seen.insert(*n)) {
            let line = dict_of(pdf.file.get(number));
            next = line.get("Next").and_then(Object::reference);
            let kids = self.lines(file, pdf, &line, seen, deep + 1);
            match self.dest(file, pdf, leads_to(&pdf.file, &line)) {
                Some((page, _)) => {
                    let title = pdf.file.find(&line, "Title");
                    all.push(Mark {
                        title: title.text().map(words).unwrap_or_default(),
                        page,
                        kids,
                    });
                }
                None => all.extend(kids),
            }
        }
        all
    }

    /// Takes the lines out of the table of contents whose pages are not there any more. All others stay as they are.
    pub fn prune(&mut self, pdf: &'a Pdf, root: &mut Dict<'a>) {
        let pages: HashSet<usize> = self.new.pages_of(0).collect();
        let whole = pages.len() == pdf.shapes.len();
        let Some(top) = root.get("Outlines").and_then(Object::reference) else {
            return;
        };
        if whole {
            return;
        }
        let first = dict_of(pdf.file.get(top));
        let lines = self.living(pdf, &first, &mut HashSet::new(), 0);
        if lines.is_empty() {
            root.remove("Outlines");
        } else {
            self.bind(top, first, lines);
        }
    }

    /// The lines under one that still lead somewhere, or never did; of one whose page is gone, those under it.
    fn living(
        &mut self,
        pdf: &'a Pdf,
        above: &Dict<'a>,
        seen: &mut HashSet<u32>,
        deep: usize,
    ) -> Vec<Line<'a>> {
        let mut all = Vec::new();
        let mut next = above.get("First").and_then(Object::reference);
        while let Some(number) = next.filter(|n| deep < 32 && seen.insert(*n)) {
            let dict = dict_of(pdf.file.get(number));
            next = dict.get("Next").and_then(Object::reference);
            let under = self.living(pdf, &dict, seen, deep + 1);
            let dest = leads_to(&pdf.file, &dict);
            if dest == Object::Null || self.dest(0, pdf, dest).is_some() {
                all.push(Line {
                    number,
                    dict,
                    under,
                });
            } else {
                all.extend(under);
            }
        }
        all
    }

    /// Hangs lines under one: gives how many are seen when it is open.
    fn bind(&mut self, above: u32, dict: Dict<'a>, lines: Vec<Line<'a>>) -> i64 {
        let mut dict = dict;
        let numbers: Vec<u32> = lines.iter().map(|l| l.number).collect();
        let mut count = lines.len() as i64;
        for (n, line) in lines.into_iter().enumerate() {
            let mut own = line.dict;
            own.set("Parent", Object::Ref(above));
            let beside = |n: Option<usize>| n.and_then(|n| numbers.get(n)).copied();
            for (name, to) in [
                ("Prev", beside(n.checked_sub(1))),
                ("Next", beside(Some(n + 1))),
            ] {
                own.remove(name);
                if let Some(to) = to {
                    own.set(name, Object::Ref(to));
                }
            }
            let is_open = own.get("Count").and_then(Object::int).unwrap_or(0) > 0;
            let under = self.bind(line.number, own, line.under);
            count += if is_open { under } else { 0 };
        }
        for name in ["First", "Last"] {
            dict.remove(name);
        }
        let is_closed = dict.remove("Count").and_then(|o| o.int()).unwrap_or(0) < 0;
        if let (Some(first), Some(last)) = (numbers.first(), numbers.last()) {
            dict.set("First", Object::Ref(*first));
            dict.set("Last", Object::Ref(*last));
            dict.set("Count", Object::Int(if is_closed { -count } else { count }));
        }
        let changes = self.changes.entry(0).or_default();
        changes.objects.insert(above, Object::Dict(dict));
        count
    }

    /// Writes lines under one another: gives the number of what holds them.
    pub fn outlines(&mut self, marks: &[Mark], line: Option<(u32, Dict<'static>)>) -> u32 {
        let top = line.is_none();
        let (number, mut dict) = line.unwrap_or_else(|| (self.writer.number(), Dict::default()));
        let numbers: Vec<u32> = marks.iter().map(|_| self.writer.number()).collect();
        let count = marks.len() as i64;
        for (n, mark) in marks.iter().enumerate() {
            let page = self.pages.get(mark.page).copied().unwrap_or(0);
            let dest = vec![Object::New(page), Object::name("Fit")];
            let mut own = Dict::default()
                .with("Title", said(&mark.title))
                .with("Parent", Object::New(number))
                .with("Dest", Object::List(dest));
            if let Some(before) = n.checked_sub(1).and_then(|n| numbers.get(n)) {
                own.set("Prev", Object::New(*before));
            }
            if let Some(after) = numbers.get(n + 1) {
                own.set("Next", Object::New(*after));
            }
            let itself = numbers.get(n).copied().unwrap_or(0);
            self.outlines(&mark.kids, Some((itself, own)));
        }
        if let (Some(first), Some(last)) = (numbers.first(), numbers.last()) {
            dict.set("First", Object::New(*first));
            dict.set("Last", Object::New(*last));
            // Shown closed: people open what they look for.
            dict.set("Count", Object::Int(if top { count } else { -count }));
        }
        self.writer.object(number, &Object::Dict(dict));
        number
    }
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
