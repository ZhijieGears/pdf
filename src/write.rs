//! Writes a file: streams one behind the other, everything small packed together.

use std::collections::BTreeMap;

use flate2::{Compress, Compression, FlushCompress, Status};
use sha2::{Digest, Sha256};

use crate::crypt::Locker;
use crate::file::End;
use crate::object::{Dict, Object};

#[derive(Clone, Copy)]
enum Place {
    Nowhere,
    At(usize),
    In(u32, u32),
}

pub(crate) struct Writer {
    pub out: Vec<u8>,
    places: Vec<Place>,
    /// Small objects that wait to be packed together: their numbers with where they begin, and what they are.
    heads: Vec<(u32, usize)>,
    bodies: Vec<u8>,
    locker: Option<Locker>,
    zip: Compress,
    /// The end of the file it goes on behind.
    end: Option<End>,
    /// Objects of that file that are written anew: where.
    again: BTreeMap<u32, usize>,
}

/// So many objects are packed together: more pack better, but all of them are unpacked to look at one.
const TOGETHER: usize = 200;

fn pack(zip: &mut Compress, data: &[u8]) -> Vec<u8> {
    zip.reset();
    let mut out = Vec::with_capacity(data.len() / 2 + 64);
    loop {
        let read = zip.total_in() as usize;
        let rest = data.get(read..).unwrap_or_default();
        match zip.compress_vec(rest, &mut out, FlushCompress::Finish) {
            Ok(Status::StreamEnd) | Err(_) => return out,
            Ok(Status::Ok | Status::BufError) => out.reserve(out.capacity().max(1024)),
        }
    }
}

/// Packs as small as can be, which takes longer.
#[cfg(feature = "read")]
pub(crate) fn tight(data: &[u8]) -> Vec<u8> {
    pack(&mut Compress::new(Compression::new(9), true), data)
}

impl Writer {
    pub fn new(version: &[u8], locker: Option<Locker>) -> Self {
        let mut out = b"%PDF-".to_vec();
        out.extend_from_slice(version);
        out.extend_from_slice(b"\n%\xE2\xE3\xCF\xD3\n");
        Self {
            out,
            places: vec![Place::Nowhere],
            heads: Vec::new(),
            bodies: Vec::new(),
            locker,
            zip: Compress::new(Compression::new(6), true),
            end: None,
            again: BTreeMap::new(),
        }
    }

    /// Goes on behind a file. Nothing is packed together: what others have to look through stands open.
    pub fn behind(bytes: &[u8], end: End) -> Self {
        let mut out = bytes.to_vec();
        if out.last().is_none_or(|b| *b != b'\n') {
            out.push(b'\n');
        }
        Self {
            out,
            places: Vec::new(),
            end: Some(end),
            ..Self::new(b"", None)
        }
    }

    /// The number of its first object.
    fn first(&self) -> u32 {
        self.end.as_ref().map_or(0, |end| end.next)
    }

    /// A number for an object that is written later.
    pub fn number(&mut self) -> u32 {
        self.places.push(Place::Nowhere);
        self.first() + self.places.len() as u32 - 1
    }

    fn put(&mut self, number: u32, place: Place) {
        match (number.checked_sub(self.first()), place) {
            (Some(n), _) => {
                if let Some(to) = self.places.get_mut(n as usize) {
                    *to = place;
                }
            }
            (None, Place::At(at)) => {
                self.again.insert(number, at);
            }
            (None, _) => {}
        }
    }

    /// Begins an object here.
    fn begin(&mut self, number: u32) {
        self.put(number, Place::At(self.out.len()));
        let late = self.end.as_ref().and_then(|end| end.late.get(&number));
        let late = late.copied().unwrap_or(0);
        self.out
            .extend_from_slice(format!("{number} {late} obj\n").as_bytes());
    }

    fn write(&mut self, object: &Object<'_>) {
        match &self.end {
            Some(end) => object.write_with(&end.late, &mut self.out),
            None => object.write(&mut self.out),
        }
    }

    pub fn object(&mut self, number: u32, object: &Object<'_>) {
        if self.end.is_some() {
            self.begin(number);
            self.write(object);
            self.out.extend_from_slice(b"\nendobj\n");
            return;
        }
        // What is in a packed list is locked with it.
        self.heads.push((number, self.bodies.len()));
        object.write(&mut self.bodies);
        self.bodies.push(b'\n');
        if self.heads.len() >= TOGETHER {
            self.flush();
        }
    }

    pub fn add(&mut self, object: &Object<'_>) -> u32 {
        let number = self.number();
        self.object(number, object);
        number
    }

    fn flush(&mut self) {
        if self.heads.is_empty() {
            return;
        }
        let list = self.number();
        let mut all = Vec::with_capacity(self.bodies.len() + self.heads.len() * 12);
        for (n, (number, at)) in (0..).zip(std::mem::take(&mut self.heads)) {
            all.extend_from_slice(format!("{number} {at} ").as_bytes());
            self.put(number, Place::In(list, n));
        }
        let count = all.iter().filter(|b| **b == b' ').count() / 2;
        let first = all.len();
        all.append(&mut self.bodies);
        let dict = Dict::default()
            .with("Type", Object::name("ObjStm"))
            .with("N", Object::Int(count as i64))
            .with("First", Object::Int(first as i64));
        self.stream(list, dict, &all);
    }

    pub fn pack(&mut self, data: &[u8]) -> Vec<u8> {
        pack(&mut self.zip, data)
    }

    /// Writes a stream that is not packed yet, packed.
    pub fn stream(&mut self, number: u32, dict: Dict<'_>, data: &[u8]) {
        let packed = self.pack(data);
        if packed.len() < data.len() {
            self.raw(
                number,
                dict.with("Filter", Object::name("FlateDecode")),
                &packed,
            );
        } else {
            self.raw(number, dict, data);
        }
    }

    pub fn raw(&mut self, number: u32, mut dict: Dict<'_>, data: &[u8]) {
        self.begin(number);
        let locked = match &mut self.locker {
            Some(locker) if !dict.is("Type", "XRef") => {
                dict.0
                    .iter_mut()
                    .for_each(|(_, o)| o.texts(&mut |t| locker.lock(t)));
                Some(locker.lock(data))
            }
            _ => None,
        };
        let data = locked.as_deref().unwrap_or(data);
        dict.set("Length", Object::Int(data.len() as i64));
        self.write(&Object::Dict(dict));
        self.out.extend_from_slice(b"\nstream\n");
        self.out.extend_from_slice(data);
        self.out.extend_from_slice(b"\nendstream\nendobj\n");
    }

    /// Whether nothing was written behind a file yet.
    pub fn is_empty(&self) -> bool {
        self.places.is_empty() && self.again.is_empty()
    }

    /// The same content has the same name.
    fn id(&self) -> Object<'static> {
        let id: [u8; 32] = Sha256::digest(&self.out).into();
        let id = id.first_chunk::<16>().copied().unwrap_or_default();
        Object::Text(id.to_vec().into())
    }

    /// Writes the table of what was put behind a file, and the end; `dict` says the rest of what the file has at its end.
    pub fn finish_behind(mut self, dict: Dict<'_>, first_id: &[u8]) -> Vec<u8> {
        let end = self.end.clone().unwrap_or_default();
        let table = (!end.is_old).then(|| self.number());
        let at = self.out.len();
        if let Some(table) = table {
            self.put(table, Place::At(at));
        }
        let new = (end.next..).zip(&self.places).filter_map(|(n, place)| {
            let Place::At(at) = place else { return None };
            Some((n, *at))
        });
        // All numbers in order; those that follow one another are told together.
        let all: Vec<(u32, usize)> = self
            .again
            .iter()
            .map(|(n, at)| (*n, *at))
            .chain(new)
            .collect();
        let parts = all.chunk_by(|a, b| a.0 + 1 == b.0);
        let id = self.id();
        let first_id = match first_id {
            b"" => id.clone(),
            first => Object::Text(first.to_vec().into()),
        };
        let size = i64::from(end.next) + self.places.len() as i64;
        let dict = dict
            .with("Size", Object::Int(size))
            .with("Prev", Object::Int(end.table as i64))
            .with("ID", Object::List(vec![first_id, id]));
        let late = |n: &u32| end.late.get(n).copied().unwrap_or(0);
        if let Some(table) = table {
            let mut index = Vec::new();
            let mut rows = Vec::with_capacity(all.len() * 11);
            for part in parts {
                let first = part.first().map_or(0, |(n, _)| i64::from(*n));
                index.extend([Object::Int(first), Object::Int(part.len() as i64)]);
                for (n, at) in part {
                    rows.push(1);
                    rows.extend((*at as u64).to_be_bytes());
                    rows.extend(late(n).to_be_bytes());
                }
            }
            let dict = dict
                .with("Type", Object::name("XRef"))
                .with("Index", Object::List(index))
                .with("W", Object::List([1, 8, 2].map(Object::Int).to_vec()));
            self.stream(table, dict, &rows);
        } else {
            let mut rows = b"xref\n".to_vec();
            for part in parts {
                let first = part.first().map_or(0, |(n, _)| *n);
                rows.extend_from_slice(format!("{first} {}\n", part.len()).as_bytes());
                for (n, at) in part {
                    rows.extend_from_slice(format!("{at:010} {:05} n \n", late(n)).as_bytes());
                }
            }
            rows.extend_from_slice(b"trailer\n");
            self.out.append(&mut rows);
            self.write(&Object::Dict(dict));
            self.out.push(b'\n');
        }
        self.out
            .extend_from_slice(format!("startxref\n{at}\n%%EOF\n").as_bytes());
        self.out
    }

    /// Writes the table and the end.
    pub fn finish(mut self, root: u32, info: Option<u32>, lock: Option<Dict<'_>>) -> Vec<u8> {
        self.flush();
        let lock = lock.map(|dict| {
            let number = self.number();
            self.begin(number);
            self.write(&Object::Dict(dict));
            self.out.extend_from_slice(b"\nendobj\n");
            number
        });
        let table = self.number();
        let at = self.out.len();
        self.put(table, Place::At(at));
        let wide = |n: usize| (n.max(1).ilog2() / 8 + 1) as usize;
        let one = wide(at.max(self.places.len()));
        let mut rows = Vec::with_capacity(self.places.len() * (one + 3));
        for place in &self.places {
            let (sort, a, b) = match *place {
                Place::Nowhere => (0_u8, 0, 0),
                Place::At(at) => (1, at, 0),
                Place::In(list, n) => (2, list as usize, n as u16),
            };
            rows.push(sort);
            rows.extend(a.to_be_bytes().iter().skip(8 - one.min(8)));
            rows.extend(b.to_be_bytes());
        }
        let id = self.id();
        let mut dict = Dict::default()
            .with("Type", Object::name("XRef"))
            .with("Size", Object::Int(self.places.len() as i64))
            .with(
                "W",
                Object::List(vec![
                    Object::Int(1),
                    Object::Int(one as i64),
                    Object::Int(2),
                ]),
            )
            .with("Root", Object::Ref(root))
            .with("ID", Object::List(vec![id.clone(), id]));
        if let Some(info) = info {
            dict.set("Info", Object::Ref(info));
        }
        if let Some(lock) = lock {
            dict.set("Encrypt", Object::Ref(lock));
        }
        self.stream(table, dict, &rows);
        self.out
            .extend_from_slice(format!("startxref\n{at}\n%%EOF\n").as_bytes());
        self.out
    }
}
