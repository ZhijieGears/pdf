//! Where links and lines of a table of contents lead to.

use std::collections::HashMap;

use crate::file::File;
use crate::object::{Dict, Object};
use crate::pdf::{Pdf, dict_of, names};

/// Finds where something in a file leads.
pub(crate) struct Leads<'a> {
    pdf: &'a Pdf,
    /// Places that have a name.
    named: Option<HashMap<Vec<u8>, Object<'a>>>,
    pages: HashMap<u32, usize>,
}

impl<'a> Leads<'a> {
    pub fn new(pdf: &'a Pdf) -> Self {
        let pages = pdf.file.leaves.iter().enumerate();
        Self {
            pdf,
            named: None,
            pages: pages.map(|(n, leaf)| (leaf.number, n)).collect(),
        }
    }

    /// Something said by [`leads_to`] without names: a page, and what of it is shown.
    pub fn place(&mut self, dest: Object<'a>) -> Option<Vec<Object<'a>>> {
        let file = &self.pdf.file;
        let mut dest = dest;
        if let Object::Text(name) | Object::Name(name) = &dest {
            let all = self.named.get_or_insert_with(|| {
                let mut all: HashMap<_, _> = names(file, "Dests").into_iter().collect();
                let root = dict_of(file.get(file.root));
                let old = dict_of(file.find(&root, "Dests"));
                all.extend(old.0.into_iter().map(|(n, o)| (n.into_owned(), o)));
                all
            });
            dest = file.follow(all.get(&**name)?);
        }
        if let Object::Dict(dict) = &dest {
            dest = file.find(dict, "D");
        }
        match dest {
            Object::List(list) => Some(list),
            _ => None,
        }
    }

    /// The page it is, from 0.
    pub fn page(&mut self, dest: Object<'a>) -> Option<usize> {
        let place = self.place(dest)?;
        self.pages.get(&place.first()?.reference()?).copied()
    }
}

/// Where a link or a line of a table of contents leads to in its file, as it is said there; nothing if it leads nowhere, or does something else.
pub(crate) fn leads_to<'a>(file: &'a File, dict: &Dict<'a>) -> Object<'a> {
    let action = dict_of(file.find(dict, "A"));
    if action.is("S", "GoTo") {
        file.find(&action, "D")
    } else if action.0.is_empty() {
        file.find(dict, "Dest")
    } else {
        Object::Null
    }
}
