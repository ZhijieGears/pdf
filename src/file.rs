//! Finds the objects of a file: by its own table, or, where that is broken, by looking at all of it.

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

use memchr::memmem;

use crate::crypt::Lock;
use crate::error::{Error, Limit};
use crate::filter::{Budget, unpack};
use crate::object::{Dict, Lexer, Object};

/// How to open a file.
#[derive(Clone, PartialEq, Eq)]
pub struct OpenOptions {
    /// Opens a locked file: the password of its reader or of its owner.
    pub password: String,
    /// Objects at most.
    pub objects: usize,
    /// Pages at most.
    pub pages: usize,
    /// Bytes at most of what is unpacked to find pages and objects. What is on the pages is not unpacked.
    pub unpacked: u64,
    /// Fields of a form at most.
    pub fields: usize,
}

impl std::fmt::Debug for OpenOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Secrets do not go into logs: only whether there is one.
        let password = if self.password.is_empty() { "" } else { "***" };
        f.debug_struct("OpenOptions")
            .field("password", &password)
            .field("objects", &self.objects)
            .field("pages", &self.pages)
            .field("unpacked", &self.unpacked)
            .field("fields", &self.fields)
            .finish()
    }
}

impl Default for OpenOptions {
    fn default() -> Self {
        Self {
            password: String::new(),
            objects: 2_000_000,
            pages: 100_000,
            unpacked: 512 << 20,
            fields: 100_000,
        }
    }
}

thread_local! {
    /// The bytes objects were read from here, over and over again if they were asked for so.
    static READ: Cell<u64> = const { Cell::new(0) };
}

/// Ends work that reads the same large objects again and again: a small file could ask for years of it.
#[derive(Debug)]
pub(crate) struct Patience {
    until: u64,
}

impl Patience {
    pub fn new(file: &File) -> Self {
        Self {
            until: READ.get().saturating_add(file.unpacked),
        }
    }

    pub fn check(&self) -> Result<(), Error> {
        if READ.get() > self.until {
            return Err(Error::TooLarge(Limit::Unpacked));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Entry {
    Free,
    /// Where it begins.
    At(usize),
    /// In a packed list of objects: its number, and which one of them it is.
    In(u32, u32),
}

impl Entry {
    /// An object at this place. None is where the file begins: some programs say so of numbers they never used.
    fn of(at: u64) -> Self {
        if at == 0 {
            Self::Free
        } else {
            Self::At(at as usize)
        }
    }
}

/// How a file ends.
#[derive(Clone, Debug, Default)]
pub(crate) struct End {
    /// Where its newest table begins.
    pub table: u64,
    /// That table is one of lines, as all were once.
    pub is_old: bool,
    /// The first number no object has.
    pub next: u32,
    /// Numbers that were used again after their first object was gone, and how often.
    pub late: BTreeMap<u32, u16>,
}

/// Objects packed together.
#[derive(Debug)]
struct Packed {
    bytes: Vec<u8>,
    /// Their numbers, and where each begins.
    places: Vec<(u32, usize)>,
}

/// A page as the file has it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Leaf {
    pub number: u32,
    /// The object each of [`HANDED_DOWN`] is found in: the page itself, or one it is under.
    from: [Option<u32>; 4],
}

/// What a page has from those above it if it does not say so itself.
pub(crate) const HANDED_DOWN: [&str; 4] = ["Resources", "MediaBox", "CropBox", "Rotate"];

#[derive(Debug)]
pub(crate) struct File {
    bytes: Vec<u8>,
    entries: HashMap<u32, Entry>,
    packed: HashMap<u32, OnceLock<Option<Packed>>>,
    lock: Option<Lock>,
    lock_at: Option<u32>,
    /// What it was called when it was first made.
    pub id: Vec<u8>,
    pub budget: Budget,
    pub root: u32,
    pub info: Option<u32>,
    /// Its table was no good: its objects were looked for.
    pub repaired: bool,
    pub leaves: Vec<Leaf>,
    /// The pages and the nodes above them.
    pub tree: HashSet<u32>,
    /// Objects at most.
    pub most: usize,
    /// Fields at most.
    pub fields: usize,
    /// Bytes at most of what is unpacked for one question.
    pub unpacked: u64,
}

/// What the end of a file says.
#[derive(Clone, Debug, Default)]
struct Trailer {
    root: Option<u32>,
    info: Option<u32>,
    lock: Option<Object<'static>>,
    id: Vec<u8>,
}

fn owned(object: &Object<'_>) -> Object<'static> {
    match object {
        Object::Null | Object::Stream(..) => Object::Null,
        Object::Bool(yes) => Object::Bool(*yes),
        Object::Int(n) => Object::Int(*n),
        Object::Real(_) | Object::Num(_) => Object::Num(object.number().unwrap_or(0.0)),
        Object::Text(text) => Object::Text(Cow::Owned(text.to_vec())),
        Object::Name(name) => Object::Name(Cow::Owned(name.to_vec())),
        Object::List(list) => Object::List(list.iter().map(owned).collect()),
        Object::Dict(dict) => {
            let all = dict
                .0
                .iter()
                .map(|(n, o)| (Cow::Owned(n.to_vec()), owned(o)));
            Object::Dict(Dict(all.collect()))
        }
        Object::Ref(n) | Object::New(n) => Object::Ref(*n),
    }
}

impl Trailer {
    /// What is said first counts: the newest part of a file is read first.
    fn add(&mut self, dict: &Dict<'_>) {
        let number = |name: &str| dict.get(name).and_then(Object::reference);
        self.root = self.root.or_else(|| number("Root"));
        self.info = self.info.or_else(|| number("Info"));
        if self.lock.is_none() {
            self.lock = dict.get("Encrypt").map(owned);
        }
        if self.id.is_empty() {
            let id = dict.get("ID").and_then(Object::list).and_then(<[_]>::first);
            self.id = id.and_then(Object::text).unwrap_or_default().to_vec();
        }
    }
}

impl File {
    /// Its bytes, counted.
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    #[cfg(feature = "read")]
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    pub fn open(bytes: Vec<u8>, options: &OpenOptions) -> Result<Self, Error> {
        let mut file = Self {
            bytes,
            entries: HashMap::new(),
            packed: HashMap::new(),
            lock: None,
            lock_at: None,
            id: Vec::new(),
            budget: Budget::new(options.unpacked),
            root: 0,
            info: None,
            repaired: false,
            leaves: Vec::new(),
            tree: HashSet::new(),
            most: options.objects,
            fields: options.fields,
            unpacked: options.unpacked,
        };
        let mut trailer = Trailer::default();
        let found = file.table(&mut trailer)? && file.is_true();
        if found {
            match file.enter(&trailer, options) {
                Err(Error::Damaged) => {}
                other => return other.map(|()| file),
            }
        }
        // Its table is broken or tells what is not so: every object is looked for.
        file.repaired = true;
        file.scan(&mut trailer, options)?;
        file.enter(&trailer, options)?;
        Ok(file)
    }

    /// Opens the lock and finds the pages.
    fn enter(&mut self, trailer: &Trailer, options: &OpenOptions) -> Result<(), Error> {
        self.unlock(trailer, options)?;
        let is_root = |n: &u32| {
            let root = self.get(*n);
            root.dict().is_some_and(|d| d.get("Pages").is_some())
        };
        let root = trailer.root.filter(is_root);
        self.root = root.ok_or(Error::Damaged)?;
        self.info = trailer.info;
        self.id.clone_from(&trailer.id);
        self.leaves(options.pages)?;
        self.budget.check()
    }

    fn unlock(&mut self, trailer: &Trailer, options: &OpenOptions) -> Result<(), Error> {
        if self.lock.is_some() {
            return Ok(());
        }
        let Some(said) = &trailer.lock else {
            return Ok(());
        };
        self.lock_at = said.reference();
        let dict = match said {
            Object::Ref(n) => owned(&self.get(*n)),
            other => other.clone(),
        };
        let dict = dict.into_dict().ok_or(Error::Damaged)?;
        self.lock = Some(Lock::open(&dict, &trailer.id, &options.password)?);
        // What was unpacked before the lock was open is not what it says.
        self.packed.values_mut().for_each(|p| *p = OnceLock::new());
        Ok(())
    }

    /// The numbers of all its objects.
    #[cfg(any(feature = "preview", feature = "read"))]
    pub fn numbers(&self) -> impl Iterator<Item = u32> {
        self.entries.keys().copied()
    }

    /// Whether there is, or was, an object of this number.
    pub fn has(&self, number: u32) -> bool {
        self.entries.contains_key(&number)
    }

    /// What one has to know to write something behind it; none if its table is no good.
    pub fn end(&self) -> Option<End> {
        let at = memmem::rfind(&self.bytes, b"startxref").filter(|_| !self.repaired)?;
        let table = Lexer::new(&self.bytes, at + 9).count()?;
        let is_old = Lexer::new(&self.bytes, usize::try_from(table).ok()?).word("xref");
        let next = self.entries.keys().max()?.checked_add(1)?;
        let late = self.entries.iter().filter_map(|(number, entry)| {
            let Entry::At(at) = entry else { return None };
            let (_, late) = Lexer::new(&self.bytes, *at).head()?;
            (late > 0).then_some((*number, late))
        });
        Some(End {
            table,
            is_old,
            next,
            late: late.collect(),
        })
    }

    pub fn lock(&self) -> Option<&Lock> {
        self.lock.as_ref()
    }

    /// Reads the tables, the newest first. False if there is none, or a broken one.
    fn table(&mut self, trailer: &mut Trailer) -> Result<bool, Error> {
        let tail = self.bytes.len().saturating_sub(2048);
        let end = self.bytes.get(tail..).unwrap_or_default();
        let Some(at) = memmem::rfind(end, b"startxref") else {
            return Ok(false);
        };
        let mut lexer = Lexer::new(&self.bytes, tail + at + 9);
        let mut next = lexer.count();
        let mut seen = HashSet::new();
        let mut entries = HashMap::new();
        let mut waiting = Vec::new();
        while let Some(at) = next.take().or_else(|| waiting.pop()) {
            if !seen.insert(at) {
                continue;
            }
            let Ok(at) = usize::try_from(at) else {
                return Ok(false);
            };
            let mut lexer = Lexer::new(&self.bytes, at);
            let dict = if lexer.word("xref") {
                let Some(dict) = old_table(&mut lexer, &mut entries, self.most)? else {
                    return Ok(false);
                };
                dict
            } else {
                let Some(dict) = self.new_table(&mut lexer, &mut entries)? else {
                    return Ok(false);
                };
                dict
            };
            trailer.add(&dict);
            let offset = |name: &str| {
                let n = dict.get(name).and_then(Object::number)?;
                (n >= 0.0).then_some(n as u64)
            };
            // Objects only newer programs know of count before what is older.
            waiting.extend(offset("Prev"));
            next = offset("XRefStm");
        }
        self.entries = entries;
        self.find_packed();
        Ok(trailer.root.is_some())
    }

    /// A table that is itself an object: numbers in columns of bytes.
    fn new_table<'a>(
        &'a self,
        lexer: &mut Lexer<'a>,
        entries: &mut HashMap<u32, Entry>,
    ) -> Result<Option<Dict<'a>>, Error> {
        let Some(Object::Stream(dict, data)) = lexer.head().and_then(|_| self.body(lexer)) else {
            return Ok(None);
        };
        if !dict.is("Type", "XRef") {
            return Ok(None);
        }
        let Some(data) = unpack(&dict, &data, &self.budget)? else {
            return Ok(None);
        };
        let numbers = |name: &str| -> Option<Vec<usize>> {
            let list = dict.get(name)?.list()?;
            list.iter()
                .map(|o| o.int().and_then(|n| usize::try_from(n).ok()))
                .collect()
        };
        let Some([kind, one, two]) = numbers("W").and_then(|w| <[usize; 3]>::try_from(w).ok())
        else {
            return Ok(None);
        };
        let row = kind.saturating_add(one).saturating_add(two);
        if row == 0 || row > 24 {
            return Ok(None);
        }
        let size = dict.get("Size").and_then(Object::int).unwrap_or(0);
        let index = numbers("Index").unwrap_or_else(|| vec![0, usize::try_from(size).unwrap_or(0)]);
        let mut rows = data.chunks_exact(row);
        let read = |bytes: Option<&[u8]>| {
            bytes
                .unwrap_or_default()
                .iter()
                .fold(0_u64, |n, b| n << 8 | u64::from(*b))
        };
        for part in index.as_chunks::<2>().0 {
            let [first, count] = *part;
            for (n, row) in (first..first.saturating_add(count)).zip(rows.by_ref()) {
                let sort = if kind == 0 { 1 } else { read(row.get(..kind)) };
                let a = read(row.get(kind..kind + one));
                let b = read(row.get(kind + one..));
                let Ok(n) = u32::try_from(n) else { break };
                entries.entry(n).or_insert(match sort {
                    1 => Entry::of(a),
                    2 => Entry::In(a as u32, b as u32),
                    _ => Entry::Free,
                });
                if entries.len() > self.most {
                    return Err(Error::TooLarge(Limit::Objects));
                }
            }
        }
        Ok(Some(dict))
    }

    fn find_packed(&mut self) {
        let lists = self.entries.values().filter_map(|e| match e {
            Entry::In(list, _) => Some(*list),
            Entry::Free | Entry::At(_) => None,
        });
        self.packed = lists.map(|n| (n, OnceLock::new())).collect();
    }

    /// Whether at every place the table names there is that object.
    fn is_true(&self) -> bool {
        self.entries.iter().all(|(n, entry)| match entry {
            Entry::Free => true,
            Entry::At(at) => {
                let head = Lexer::new(&self.bytes, *at).head();
                head.is_some_and(|(number, _)| number == *n)
            }
            Entry::In(list, _) => matches!(self.entries.get(list), Some(Entry::At(_))),
        })
    }

    /// Looks for every object there is; of several of one number, the last counts.
    fn scan(&mut self, trailer: &mut Trailer, options: &OpenOptions) -> Result<(), Error> {
        let mut entries: HashMap<u32, Entry> = HashMap::new();
        let mut lists = Vec::new();
        let mut roots = Vec::new();
        let mut said = Vec::new();
        let mut at = 0;
        let finder = memmem::Finder::new(b"obj");
        while let Some(found) = self.bytes.get(at..).and_then(|rest| finder.find(rest)) {
            let word = at + found;
            // An old kind of end may stand between two objects.
            let between = self.bytes.get(at..word).unwrap_or_default();
            if let Some(n) = memmem::rfind(between, b"trailer") {
                said.push(at + n + 7);
            }
            at = word + 3;
            let Some(from) = begins(&self.bytes, word) else {
                continue;
            };
            let mut lexer = Lexer::new(&self.bytes, from);
            let Some((number, _)) = lexer.head() else {
                continue;
            };
            let Some(object) = self.body(&mut lexer) else {
                continue;
            };
            at = lexer.at.max(at);
            if let Some(dict) = object.dict() {
                if dict.is("Type", "ObjStm") {
                    lists.push(number);
                } else if dict.is("Type", "XRef") {
                    trailer.add(dict);
                } else if dict.is("Type", "Catalog") {
                    roots.push(number);
                }
            }
            entries.insert(number, Entry::At(from));
            if entries.len() > self.most {
                return Err(Error::TooLarge(Limit::Objects));
            }
        }
        let rest = self.bytes.get(at..).unwrap_or_default();
        said.extend(memmem::rfind(rest, b"trailer").map(|n| at + n + 7));
        for at in said.into_iter().rev() {
            if let Some(Object::Dict(dict)) = Lexer::new(&self.bytes, at).object() {
                trailer.add(&dict);
            }
        }
        self.entries = entries;
        self.packed = lists.iter().map(|n| (*n, OnceLock::new())).collect();
        self.unlock(trailer, options)?;
        let mut more = Vec::new();
        for list in &lists {
            let places = self.list(*list).map_or(&[][..], |p| &p.places);
            let all = (0..)
                .zip(places)
                .map(|(n, (number, _))| (*number, Entry::In(*list, n)));
            more.extend(all);
        }
        for (number, entry) in more {
            // One that stands on its own is taken before one in a list: the list may be older.
            if !matches!(self.entries.get(&number), Some(Entry::At(_))) {
                self.entries.insert(number, entry);
            }
            if self.entries.len() > self.most {
                return Err(Error::TooLarge(Limit::Objects));
            }
        }
        let is_root = |n: &u32| {
            self.get(*n)
                .dict()
                .is_some_and(|d| d.get("Pages").is_some())
        };
        if !trailer.root.as_ref().is_some_and(is_root) {
            let in_lists = self.entries.keys().copied().filter(|n| {
                matches!(self.entries.get(n), Some(Entry::In(..)))
                    && self.get(*n).dict().is_some_and(|d| d.is("Type", "Catalog"))
            });
            let best = roots.iter().rev().copied().find(|n| is_root(n));
            trailer.root = best.or_else(|| in_lists.max());
        }
        Ok(())
    }

    /// Reads an object behind its number, with the bytes of a stream as they are packed and locked.
    fn body<'a>(&'a self, lexer: &mut Lexer<'a>) -> Option<Object<'a>> {
        let object = lexer.object()?;
        let Object::Dict(dict) = object else {
            return Some(object);
        };
        let after = lexer.at;
        if !lexer.word("stream") {
            lexer.at = after;
            return Some(Object::Dict(dict));
        }
        let from = match self.bytes.get(lexer.at..)? {
            [b'\r', b'\n', ..] => lexer.at + 2,
            [b'\n' | b'\r', ..] => lexer.at + 1,
            _ => lexer.at,
        };
        let len = match dict.get("Length") {
            Some(Object::Int(n)) => usize::try_from(*n).ok(),
            Some(Object::Ref(n)) => self.length(*n),
            _ => None,
        };
        // The length is believed if the stream ends there.
        let to = len.and_then(|n| from.checked_add(n)).filter(|to| {
            *to <= self.bytes.len() && {
                let mut end = Lexer::new(&self.bytes, *to);
                end.space();
                self.bytes
                    .get(end.at..)
                    .is_some_and(|b| b.starts_with(b"endstream"))
            }
        });
        let to = to.unwrap_or_else(|| {
            let rest = self.bytes.get(from..).unwrap_or_default();
            let end = memmem::find(rest, b"endstream").or_else(|| memmem::find(rest, b"endobj"));
            let end = end.unwrap_or(rest.len());
            let last = rest.get(..end).unwrap_or_default();
            let line = if last.ends_with(b"\r\n") {
                2
            } else {
                usize::from(last.ends_with(b"\n") || last.ends_with(b"\r"))
            };
            from + end - line
        });
        lexer.at = to;
        let data = self.bytes.get(from..to)?;
        Some(Object::Stream(dict, Cow::Borrowed(data)))
    }

    /// The length of a stream, where that is an object of its own.
    fn length(&self, number: u32) -> Option<usize> {
        let Some(Entry::At(at)) = self.entries.get(&number) else {
            return None;
        };
        let mut lexer = Lexer::new(&self.bytes, *at);
        lexer.head().filter(|(n, _)| *n == number)?;
        usize::try_from(lexer.count()?).ok()
    }

    fn list(&self, number: u32) -> Option<&Packed> {
        let read = || {
            let Some(Entry::At(at)) = self.entries.get(&number) else {
                return None;
            };
            let object = self.at(number, *at)?;
            let Object::Stream(dict, data) = &object else {
                return None;
            };
            let bytes = unpack(dict, data, &self.budget).ok()??;
            let int = |name: &str| usize::try_from(dict.get(name)?.int()?).ok();
            let (count, first) = (int("N")?, int("First")?);
            let mut lexer = Lexer::new(&bytes, 0);
            let mut places = Vec::new();
            for _ in 0..count.min(self.most) {
                let (Some(n), Some(at)) = (lexer.count(), lexer.count()) else {
                    break;
                };
                places.push((u32::try_from(n).ok()?, first.saturating_add(at as usize)));
            }
            Some(Packed { bytes, places })
        };
        self.packed.get(&number)?.get_or_init(read).as_ref()
    }

    fn at(&self, number: u32, at: usize) -> Option<Object<'_>> {
        let mut lexer = Lexer::new(&self.bytes, at);
        let (_, version) = lexer.head().filter(|(n, _)| *n == number)?;
        let mut object = self.body(&mut lexer)?;
        // What is in a stream is only read if it is unlocked.
        let held = match &object {
            Object::Stream(_, data) if self.lock.is_none() => data.len(),
            _ => 0,
        };
        READ.set(READ.get() + (lexer.at - at).saturating_sub(held) as u64);
        let Some(lock) = &self.lock else {
            return Some(object);
        };
        if self.lock_at == Some(number) {
            return Some(object);
        }
        object.texts(&mut |text| lock.text(text, number, version));
        if let Object::Stream(dict, data) = &mut object {
            let open = dict.is("Type", "XRef") || (dict.is("Type", "Metadata") && !lock.metadata);
            // A filter of its own says that this stream is not locked, or not as the others are.
            let own = match dict.get("Filter") {
                Some(Object::List(all)) => all.first().is_some_and(|f| f.is_name("Crypt")),
                Some(one) => one.is_name("Crypt"),
                None => false,
            };
            if !open && !own {
                *data = Cow::Owned(lock.stream(data, number, version));
            }
        }
        Some(object)
    }

    /// An object by its number; nothing where there is none, or one that cannot be read.
    pub fn get(&self, number: u32) -> Object<'_> {
        let object = match self.entries.get(&number) {
            None | Some(Entry::Free) => None,
            Some(Entry::At(at)) => self.at(number, *at),
            Some(Entry::In(list, nth)) => self.list(*list).and_then(|packed| {
                let named = packed
                    .places
                    .get(*nth as usize)
                    .filter(|(n, _)| *n == number);
                let place = named.or_else(|| packed.places.iter().find(|(n, _)| *n == number))?;
                let mut lexer = Lexer::new(&packed.bytes, place.1);
                let object = lexer.object();
                READ.set(READ.get() + lexer.at.saturating_sub(place.1) as u64);
                object
            }),
        };
        object.unwrap_or_default()
    }

    /// Follows a reference, and one that leads to another.
    pub fn follow<'a>(&'a self, object: &Object<'a>) -> Object<'a> {
        let mut object = object.clone();
        for _ in 0..8 {
            match object {
                Object::Ref(n) => object = self.get(n),
                other => return other,
            }
        }
        Object::Null
    }

    pub fn find<'a>(&'a self, dict: &Dict<'a>, name: &str) -> Object<'a> {
        dict.get(name).map_or(Object::Null, |o| self.follow(o))
    }

    /// Goes through the tree of pages.
    fn leaves(&mut self, most: usize) -> Result<(), Error> {
        let mut leaves = Vec::new();
        let mut nodes = HashSet::new();
        let root = self.get(self.root);
        let first = root
            .dict()
            .and_then(|d| d.get("Pages"))
            .and_then(Object::reference);
        let mut waiting = vec![(first.ok_or(Error::Damaged)?, [None; 4])];
        while let Some((number, mut from)) = waiting.pop() {
            let object = self.get(number);
            let Some(dict) = object.dict() else {
                continue;
            };
            for (name, from) in HANDED_DOWN.iter().zip(&mut from) {
                if dict.get(name).is_some() {
                    *from = Some(number);
                }
            }
            if let Object::List(kids) = self.find(dict, "Kids") {
                if nodes.insert(number) {
                    waiting.extend(
                        kids.iter()
                            .rev()
                            .filter_map(Object::reference)
                            .map(|n| (n, from)),
                    );
                }
                // No file has more nodes than objects, but one may name each of them often.
                if waiting.len() > self.most {
                    return Err(Error::TooLarge(Limit::Objects));
                }
            } else {
                leaves.push(Leaf { number, from });
                if leaves.len() > most {
                    return Err(Error::TooLarge(Limit::Pages));
                }
            }
        }
        if leaves.is_empty() {
            return Err(Error::Damaged);
        }
        nodes.extend(leaves.iter().map(|leaf| leaf.number));
        self.leaves = leaves;
        self.tree = nodes;
        Ok(())
    }

    /// What a page has of [`HANDED_DOWN`], by its place there.
    pub fn handed<'a>(&'a self, leaf: &Leaf, which: usize) -> Object<'a> {
        let from = leaf.from.get(which).copied().flatten();
        let name = HANDED_DOWN.get(which).copied().unwrap_or_default();
        let object = from.map_or(Object::Null, |n| self.get(n));
        object
            .dict()
            .and_then(|d| d.get(name))
            .cloned()
            .unwrap_or_default()
    }
}

/// Where the number of an object begins, whose word `obj` is here.
fn begins(bytes: &[u8], word: usize) -> Option<usize> {
    let mut at = word;
    let mut back = |fits: fn(&u8) -> bool| {
        let from = at;
        while at > 0 && bytes.get(at - 1).is_some_and(fits) {
            at -= 1;
        }
        (at < from).then_some(at)
    };
    let space = |b: &u8| crate::object::is_space(*b);
    back(space)?;
    back(u8::is_ascii_digit)?;
    back(space)?;
    back(u8::is_ascii_digit)
}

/// A table in letters: twenty for each object.
fn old_table<'a>(
    lexer: &mut Lexer<'a>,
    entries: &mut HashMap<u32, Entry>,
    most: usize,
) -> Result<Option<Dict<'a>>, Error> {
    loop {
        if lexer.word("trailer") {
            return Ok(lexer.object().and_then(Object::into_dict));
        }
        let (Some(first), Some(count)) = (lexer.count(), lexer.count()) else {
            return Ok(None);
        };
        for n in first..first.saturating_add(count) {
            let (Some(at), Some(_)) = (lexer.count(), lexer.count()) else {
                return Ok(None);
            };
            let entry = if lexer.word("n") {
                Entry::of(at)
            } else if lexer.word("f") {
                Entry::Free
            } else {
                return Ok(None);
            };
            let Ok(n) = u32::try_from(n) else {
                return Ok(None);
            };
            entries.entry(n).or_insert(entry);
            if entries.len() > most {
                return Err(Error::TooLarge(Limit::Objects));
            }
        }
    }
}
