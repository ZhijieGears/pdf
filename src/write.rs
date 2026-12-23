//! Writes a file: streams one behind the other, everything small packed together.

use flate2::{Compress, Compression, FlushCompress, Status};
use sha2::{Digest, Sha256};

use crate::crypt::Locker;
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
        }
    }

    /// A number for an object that is written later.
    pub fn number(&mut self) -> u32 {
        self.places.push(Place::Nowhere);
        self.places.len() as u32 - 1
    }

    fn put(&mut self, number: u32, place: Place) {
        if let Some(to) = self.places.get_mut(number as usize) {
            *to = place;
        }
    }

    pub fn object(&mut self, number: u32, object: &Object<'_>) {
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
        self.put(number, Place::At(self.out.len()));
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
        self.out
            .extend_from_slice(format!("{number} 0 obj\n").as_bytes());
        Object::Dict(dict).write(&mut self.out);
        self.out.extend_from_slice(b"\nstream\n");
        self.out.extend_from_slice(data);
        self.out.extend_from_slice(b"\nendstream\nendobj\n");
    }

    /// Writes the table and the end.
    pub fn finish(mut self, root: u32, info: Option<u32>, lock: Option<Dict<'_>>) -> Vec<u8> {
        self.flush();
        let lock = lock.map(|dict| {
            let number = self.number();
            self.put(number, Place::At(self.out.len()));
            self.out
                .extend_from_slice(format!("{number} 0 obj\n").as_bytes());
            Object::Dict(dict).write(&mut self.out);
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
        // The same content has the same name.
        let id: [u8; 32] = Sha256::digest(&self.out).into();
        let id = Object::Text(
            id.first_chunk::<16>()
                .copied()
                .unwrap_or_default()
                .to_vec()
                .into(),
        );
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
