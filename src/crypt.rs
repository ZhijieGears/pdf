//! Files under a password: RC4 and AES as PDF 1.3 to 2.0 have them. Only AES with 256 bits is written.

use aes::cipher::{BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};
use aes::{Aes128, Aes256};
use md5::Md5;
use sha2::{Digest, Sha256, Sha384, Sha512};

use crate::error::Error;
use crate::object::{Dict, Object};

const PAD: [u8; 32] = [
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08,
    0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Method {
    Open,
    Rc4,
    Aes128,
    Aes256,
}

#[derive(Clone, Debug)]
pub(crate) struct Lock {
    key: Vec<u8>,
    texts: Method,
    streams: Method,
    /// Whether what describes the document is locked too.
    pub metadata: bool,
    /// What the author allows, as bits.
    pub allows: i32,
    /// Whether the password was that of the owner.
    pub owner: bool,
}

fn md5(parts: &[&[u8]]) -> [u8; 16] {
    let mut hash = Md5::new();
    parts.iter().for_each(|p| hash.update(p));
    hash.finalize().into()
}

fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    let mut hash = Sha256::new();
    parts.iter().for_each(|p| hash.update(p));
    hash.finalize().into()
}

fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut s: [u8; 256] = std::array::from_fn(|n| n as u8);
    let at = |s: &[u8; 256], n: u8| s.get(usize::from(n)).copied().unwrap_or(0);
    let mut j = 0_u8;
    for (i, k) in (0..=255_u8).zip(key.iter().cycle()) {
        j = j.wrapping_add(at(&s, i)).wrapping_add(*k);
        s.swap(usize::from(i), usize::from(j));
    }
    let (mut i, mut j) = (0_u8, 0_u8);
    let step = |b: &u8| {
        i = i.wrapping_add(1);
        j = j.wrapping_add(at(&s, i));
        s.swap(usize::from(i), usize::from(j));
        b ^ at(&s, at(&s, i).wrapping_add(at(&s, j)))
    };
    data.iter().map(step).collect()
}

fn xor(a: &mut [u8; 16], b: &[u8; 16]) {
    a.iter_mut().zip(b).for_each(|(a, b)| *a ^= b);
}

/// Unlocks blocks, each mixed with the one before it.
fn unlock<C: BlockCipherDecrypt<BlockSize = aes::cipher::consts::U16> + KeyInit>(
    key: &[u8],
    mut last: [u8; 16],
    data: &[u8],
) -> Vec<u8> {
    let Ok(cipher) = C::new_from_slice(key) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(data.len());
    for block in data.as_chunks::<16>().0 {
        let mut b = (*block).into();
        cipher.decrypt_block(&mut b);
        let mut b: [u8; 16] = b.into();
        xor(&mut b, &last);
        out.extend_from_slice(&b);
        last = *block;
    }
    out
}

fn lock<C: BlockCipherEncrypt<BlockSize = aes::cipher::consts::U16> + KeyInit>(
    key: &[u8],
    mut last: [u8; 16],
    data: &[u8],
    out: &mut Vec<u8>,
) {
    let Ok(cipher) = C::new_from_slice(key) else {
        return;
    };
    for block in data.as_chunks::<16>().0 {
        xor(&mut last, block);
        let mut b = last.into();
        cipher.encrypt_block(&mut b);
        last = b.into();
        out.extend_from_slice(&last);
    }
}

fn unlock_padded<C: BlockCipherDecrypt<BlockSize = aes::cipher::consts::U16> + KeyInit>(
    key: &[u8],
    data: &[u8],
) -> Vec<u8> {
    let Some((first, rest)) = data.split_first_chunk::<16>() else {
        return Vec::new();
    };
    let mut out = unlock::<C>(key, *first, rest);
    let pad = out.last().map_or(0, |b| usize::from(*b));
    if (1..=16).contains(&pad) {
        out.truncate(out.len().saturating_sub(pad));
    }
    out
}

/// The hash of PDF 2.0, slow on purpose.
fn hash(password: &[u8], salt: &[u8], user: &[u8], revision: i64) -> [u8; 32] {
    let first = sha256(&[password, salt, user]);
    if revision < 6 {
        return first;
    }
    let mut k = first.to_vec();
    let mut round = 0;
    loop {
        let one = [password, &k, user].concat();
        let (key, more) = k.split_at_checked(16).unwrap_or_default();
        let from = more.first_chunk::<16>().copied().unwrap_or_default();
        let mut e = Vec::with_capacity(one.len() * 64);
        lock::<Aes128>(key, from, &one.repeat(64), &mut e);
        let sum: u32 = e.iter().take(16).map(|b| u32::from(*b)).sum();
        k = match sum % 3 {
            0 => Sha256::digest(&e).to_vec(),
            1 => Sha384::digest(&e).to_vec(),
            _ => Sha512::digest(&e).to_vec(),
        };
        round += 1;
        let last = e.last().map_or(0, |b| u32::from(*b));
        if round >= 64 && last + 32 <= round {
            break;
        }
    }
    k.first_chunk::<32>().copied().unwrap_or_default()
}

fn part(all: &[u8], from: usize, to: usize) -> &[u8] {
    all.get(from..to).unwrap_or_default()
}

/// A password of PDF 2.0 is UTF-8, at most 127 bytes of it.
fn short(password: &[u8]) -> &[u8] {
    password.get(..127).unwrap_or(password)
}

impl Lock {
    /// Opens the lock of a file with a password: that of its reader or that of its owner.
    pub fn open(dict: &Dict<'_>, id: &[u8], password: &str) -> Result<Self, Error> {
        if !dict.is("Filter", "Standard") {
            return Err(Error::UnknownLock);
        }
        let int = |name: &str| dict.get(name).and_then(Object::int);
        let text = |name: &str| dict.get(name).and_then(Object::text).unwrap_or_default();
        let version = int("V").unwrap_or(0);
        let revision = int("R").unwrap_or(0);
        let metadata = dict.get("EncryptMetadata") != Some(&Object::Bool(false));
        let method = |name: &str| -> Result<Method, Error> {
            let Some(Object::Name(which)) = dict.get(name) else {
                return Ok(Method::Open);
            };
            if **which == *b"Identity" {
                return Ok(Method::Open);
            }
            let filters = dict.get("CF").and_then(Object::dict);
            let which = std::str::from_utf8(which).map_err(|_| Error::UnknownLock)?;
            let filter = filters.and_then(|f| f.get(which)).and_then(Object::dict);
            match filter.and_then(|f| f.get("CFM")) {
                Some(o) if o.is_name("V2") => Ok(Method::Rc4),
                Some(o) if o.is_name("AESV2") => Ok(Method::Aes128),
                Some(o) if o.is_name("AESV3") => Ok(Method::Aes256),
                Some(o) if o.is_name("None") => Ok(Method::Open),
                _ => Err(Error::UnknownLock),
            }
        };
        let (texts, streams) = match version {
            1 | 2 => (Method::Rc4, Method::Rc4),
            4 | 5 => (method("StrF")?, method("StmF")?),
            _ => return Err(Error::UnknownLock),
        };
        let allows = int("P").unwrap_or(-1) as i32;
        let (o, u) = (text("O"), text("U"));
        let (key, owner) = match revision {
            2..=4 => {
                let bits = match version {
                    1 => 40,
                    4 => 128,
                    _ => int("Length").unwrap_or(40).clamp(40, 128),
                };
                let old = Old {
                    id,
                    o: part(o, 0, 32),
                    u,
                    allows,
                    revision,
                    bytes: bits as usize / 8,
                    metadata,
                };
                let given: Vec<u8> = password
                    .chars()
                    .map(|c| u8::try_from(c).unwrap_or(b'?'))
                    .collect();
                let owner = old.key(&old.user(&given));
                let is_owner = owner.is_some();
                let key = owner.or_else(|| old.key(&given));
                (key.or_else(|| old.key(b"")), is_owner)
            }
            5 | 6 => {
                let given = short(password.as_bytes());
                let new = |password: &[u8]| {
                    let all = part(u, 0, 48);
                    let ways = [(o, all, text("OE")), (u, &[][..], text("UE"))];
                    for ((from, user, key), owner) in ways.into_iter().zip([true, false]) {
                        if hash(password, part(from, 32, 40), user, revision) == *part(from, 0, 32)
                        {
                            let k = hash(password, part(from, 40, 48), user, revision);
                            let key = unlock::<Aes256>(&k, [0; 16], part(key, 0, 32));
                            return Some((key, owner));
                        }
                    }
                    None
                };
                let found = new(given).or_else(|| new(b""));
                found.map_or((None, false), |(key, owner)| (Some(key), owner))
            }
            _ => return Err(Error::UnknownLock),
        };
        Ok(Self {
            key: key.ok_or(Error::Locked)?,
            texts,
            streams,
            metadata,
            allows,
            owner,
        })
    }

    fn undo(&self, method: Method, data: &[u8], number: u32, version: u16) -> Vec<u8> {
        let key = |more: &[u8]| {
            let [a, b, c, _] = number.to_le_bytes();
            let hash = md5(&[&self.key, &[a, b, c], &version.to_le_bytes(), more]);
            let len = (self.key.len() + 5).min(16);
            hash.get(..len).unwrap_or_default().to_vec()
        };
        match method {
            Method::Open => data.to_vec(),
            Method::Rc4 => rc4(&key(b""), data),
            Method::Aes128 => unlock_padded::<Aes128>(&key(b"sAlT"), data),
            Method::Aes256 => unlock_padded::<Aes256>(&self.key, data),
        }
    }

    pub fn text(&self, data: &[u8], number: u32, version: u16) -> Vec<u8> {
        self.undo(self.texts, data, number, version)
    }

    pub fn stream(&self, data: &[u8], number: u32, version: u16) -> Vec<u8> {
        self.undo(self.streams, data, number, version)
    }
}

/// What the locks before PDF 2.0 reckon with.
struct Old<'a> {
    id: &'a [u8],
    o: &'a [u8],
    u: &'a [u8],
    allows: i32,
    revision: i64,
    bytes: usize,
    metadata: bool,
}

impl Old<'_> {
    fn padded(password: &[u8]) -> Vec<u8> {
        password.iter().chain(&PAD).take(32).copied().collect()
    }

    /// The key of the file, if this is the password of its reader.
    fn key(&self, password: &[u8]) -> Option<Vec<u8>> {
        let open: &[u8] = if self.revision >= 4 && !self.metadata {
            &[0xFF; 4]
        } else {
            &[]
        };
        let allows = self.allows.to_le_bytes();
        let mut key = md5(&[&Self::padded(password), self.o, &allows, self.id, open]);
        if self.revision >= 3 {
            for _ in 0..50 {
                key = md5(&[key.get(..self.bytes)?]);
            }
        }
        let key = key.get(..self.bytes)?.to_vec();
        let fits = if self.revision == 2 {
            rc4(&key, &PAD) == part(self.u, 0, 32)
        } else {
            let mut check = rc4(&key, &md5(&[&PAD, self.id]));
            for n in 1..20 {
                let k: Vec<u8> = key.iter().map(|b| b ^ n).collect();
                check = rc4(&k, &check);
            }
            check == part(self.u, 0, 16)
        };
        fits.then_some(key)
    }

    /// The password of the reader, by that of the owner.
    fn user(&self, owner: &[u8]) -> Vec<u8> {
        let mut key = md5(&[&Self::padded(owner)]);
        if self.revision >= 3 {
            for _ in 0..50 {
                key = md5(&[&key]);
            }
        }
        let key = part(&key, 0, self.bytes);
        if self.revision == 2 {
            return rc4(key, self.o);
        }
        (0..20).rev().fold(self.o.to_vec(), |o, n| {
            let k: Vec<u8> = key.iter().map(|b| b ^ n).collect();
            rc4(&k, &o)
        })
    }
}

/// Locks a new file.
pub(crate) struct Locker {
    key: [u8; 32],
    seed: [u8; 32],
    used: u64,
}

impl Locker {
    /// The lock, and what the file says of it.
    pub fn new(user: &str, owner: &str, allows: i32, seed: [u8; 32]) -> (Self, Dict<'static>) {
        let mut locker = Self {
            key: sha256(&[&seed, b"key"]),
            seed,
            used: 0,
        };
        let (user, owner) = (short(user.as_bytes()), short(owner.as_bytes()));
        let mut two = |password: &[u8], of: &[u8]| {
            let salts = locker.chance();
            let (check, other) = salts.split_at(8);
            let all = [&hash(password, check, of, 6)[..], check, other].concat();
            let mut key = Vec::new();
            lock::<Aes256>(
                &hash(password, other, of, 6),
                [0; 16],
                &locker.key,
                &mut key,
            );
            (all, key)
        };
        let (u, ue) = two(user, b"");
        let (o, oe) = two(owner, &u);
        let mut says = [0xFF; 16];
        let plain = allows.to_le_bytes();
        let more = locker.chance();
        let all = plain
            .iter()
            .chain(&[0xFF; 4])
            .chain(b"Tadb")
            .chain(more.iter());
        says.iter_mut().zip(all).for_each(|(to, b)| *to = *b);
        let mut perms = Vec::new();
        lock::<Aes256>(&locker.key, [0; 16], &says, &mut perms);
        let text = |bytes: Vec<u8>| Object::Text(bytes.into());
        let filter = Dict::default()
            .with("CFM", Object::name("AESV3"))
            .with("AuthEvent", Object::name("DocOpen"))
            .with("Length", Object::Int(32));
        let dict = Dict::default()
            .with("Filter", Object::name("Standard"))
            .with("V", Object::Int(5))
            .with("R", Object::Int(6))
            .with("Length", Object::Int(256))
            .with("P", Object::Int(allows.into()))
            .with(
                "CF",
                Object::Dict(Dict::default().with("StdCF", Object::Dict(filter))),
            )
            .with("StmF", Object::name("StdCF"))
            .with("StrF", Object::name("StdCF"))
            .with("U", text(u))
            .with("UE", text(ue))
            .with("O", text(o))
            .with("OE", text(oe))
            .with("Perms", text(perms));
        (locker, dict)
    }

    /// Bytes nobody can guess who does not know the seed; never the same twice.
    fn chance(&mut self) -> [u8; 16] {
        self.used += 1;
        let hash = sha256(&[&self.seed, b"chance", &self.used.to_le_bytes()]);
        hash.first_chunk::<16>().copied().unwrap_or_default()
    }

    pub fn lock(&mut self, data: &[u8]) -> Vec<u8> {
        let from = self.chance();
        let mut out = Vec::with_capacity(data.len() + 32);
        out.extend_from_slice(&from);
        let whole = data.len() / 16 * 16;
        let (blocks, rest) = data.split_at_checked(whole).unwrap_or_default();
        lock::<Aes256>(&self.key, from, blocks, &mut out);
        let last = out.last_chunk::<16>().copied().unwrap_or_default();
        let mut end = [16 - rest.len() as u8; 16];
        end.iter_mut().zip(rest).for_each(|(to, b)| *to = *b);
        lock::<Aes256>(&self.key, last, &end, &mut out);
        out
    }
}
