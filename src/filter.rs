//! Unpacks what has to be looked into: lists of objects, mostly. Pages and pictures are copied as they are packed.

use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use flate2::{Decompress, FlushDecompress, Status};

use crate::error::{Error, Limit};
use crate::object::{Dict, Object, from_hex};

/// Bytes that may still be unpacked.
#[derive(Debug)]
pub(crate) struct Budget(AtomicU64, AtomicBool);

impl Budget {
    pub fn new(most: u64) -> Self {
        Self(AtomicU64::new(most), AtomicBool::new(false))
    }

    /// Whether something was left out because there was too much of it.
    pub fn check(&self) -> Result<(), Error> {
        if self.1.load(Ordering::Relaxed) {
            return Err(Error::TooLarge(Limit::Unpacked));
        }
        Ok(())
    }

    pub fn take(&self, bytes: usize) -> Result<(), Error> {
        let bytes = bytes as u64;
        let less = |left: u64| left.checked_sub(bytes);
        let all = self
            .0
            .try_update(Ordering::Relaxed, Ordering::Relaxed, less);
        all.map(|_| ()).map_err(|_| {
            self.1.store(true, Ordering::Relaxed);
            Error::TooLarge(Limit::Unpacked)
        })
    }
}

/// As much as can be unpacked: a stream that is cut off gives what it has.
pub(crate) fn inflate(data: &[u8], budget: &Budget) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    let mut zip = Decompress::new(true);
    loop {
        let more = data.len().clamp(4096, 1 << 20).max(out.len().min(1 << 24));
        budget.take(more)?;
        out.reserve_exact(more);
        let (read, wrote) = (zip.total_in(), zip.total_out());
        let rest = data.get(read as usize..).unwrap_or_default();
        let status = zip.decompress_vec(rest, &mut out, FlushDecompress::None);
        let still = zip.total_in() == read && zip.total_out() == wrote;
        if !matches!(status, Ok(Status::Ok | Status::BufError)) || still {
            return Ok(out);
        }
    }
}

/// Undoes what makes tables of numbers pack better.
fn unpredict(data: Vec<u8>, how: Option<&Dict<'_>>) -> Option<Vec<u8>> {
    let int = |name: &str, usual: i64| {
        how.and_then(|d| d.get(name))
            .and_then(Object::int)
            .unwrap_or(usual)
    };
    let predictor = int("Predictor", 1);
    if predictor == 1 {
        return Some(data);
    }
    let bits = usize::try_from(int("Colors", 1).checked_mul(int("BitsPerComponent", 8))?).ok()?;
    let width = usize::try_from(int("Columns", 1)).ok()?;
    let step = bits.div_ceil(8);
    let row = bits.checked_mul(width)?.div_ceil(8);
    if row == 0 || row > 1 << 26 || step > 64 {
        return None;
    }
    if predictor == 2 {
        let mut data = data;
        for row in data.chunks_mut(row) {
            for n in step..row.len() {
                let left = row.get(n - step).copied()?;
                let b = row.get_mut(n)?;
                *b = b.wrapping_add(left);
            }
        }
        return Some(data);
    }
    let mut out: Vec<u8> = Vec::with_capacity(data.len());
    let mut above = vec![0; row];
    for line in data.chunks(row + 1) {
        let (kind, line) = line.split_first()?;
        let mut now = line.to_vec();
        now.resize(row, 0);
        for n in 0..row {
            let before = |of: &[u8]| {
                n.checked_sub(step)
                    .and_then(|n| of.get(n))
                    .copied()
                    .unwrap_or(0)
            };
            let (a, b, c) = (before(&now), above.get(n).copied()?, before(&above));
            let add = match kind {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => {
                    let (pa, pb) = (b.abs_diff(c), a.abs_diff(c));
                    let pc = (i16::from(a) + i16::from(b) - 2 * i16::from(c)).unsigned_abs();
                    if pa <= pb && u16::from(pa) <= pc {
                        a
                    } else if u16::from(pb) <= pc {
                        b
                    } else {
                        c
                    }
                }
                _ => return None,
            };
            let to = now.get_mut(n)?;
            *to = to.wrapping_add(add);
        }
        out.extend_from_slice(&now);
        above = now;
    }
    Some(out)
}

/// The packing of old files: codes of 9 to 12 bits for what was there before.
fn lzw(data: &[u8], early: bool, budget: &Budget) -> Result<Vec<u8>, Error> {
    const CLEAR: usize = 256;
    const END: usize = 257;
    let mut out: Vec<u8> = Vec::new();
    // Where in `out` what a code stands for begins, and how long it is.
    let mut table: Vec<(usize, usize)> = Vec::new();
    let mut before: Option<(usize, usize)> = None;
    let (mut held, mut bits, mut width) = (0_u32, 0, 9);
    for byte in data {
        held = held << 8 | u32::from(*byte);
        bits += 8;
        if bits < width {
            continue;
        }
        bits -= width;
        let code = (held >> bits) as usize & ((1 << width) - 1);
        held &= (1 << bits) - 1;
        if code == END {
            break;
        }
        if code == CLEAR {
            table.clear();
            (before, width) = (None, 9);
            continue;
        }
        let at = out.len();
        if code < CLEAR {
            budget.take(1)?;
            out.push(code as u8);
        } else {
            let known = table.get(code - 258).copied();
            // The code that is just being made: what was before, and its first byte again.
            let (from, len) = match (known, before) {
                (Some(known), _) => known,
                (None, Some((from, len))) if code - 258 == table.len() => (from, len + 1),
                _ => break,
            };
            budget.take(len)?;
            for n in from..from + len {
                let Some(b) = out.get(n).copied() else { break };
                out.push(b);
            }
        }
        if let Some((from, len)) = before
            && table.len() < 4096 - 258
        {
            table.push((from, len + 1));
        }
        before = Some((at, out.len() - at));
        width = match table.len() + 258 + usize::from(early) {
            0..512 => 9,
            512..1024 => 10,
            1024..2048 => 11,
            _ => 12,
        };
    }
    Ok(out)
}

fn run_length(data: &[u8], budget: &Budget) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    let mut rest = data;
    while let Some((n, more)) = rest.split_first() {
        let n = usize::from(*n);
        if n == 128 {
            break;
        }
        if n < 128 {
            let (now, more) = more.split_at((n + 1).min(more.len()));
            budget.take(now.len())?;
            out.extend_from_slice(now);
            rest = more;
        } else {
            let Some((byte, more)) = more.split_first() else {
                break;
            };
            budget.take(257 - n)?;
            out.resize(out.len() + 257 - n, *byte);
            rest = more;
        }
    }
    Ok(out)
}

fn ascii85(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() / 5 * 4);
    let (mut value, mut count) = (0_u32, 0);
    for byte in data {
        match byte {
            b'z' if count == 0 => out.extend_from_slice(&[0; 4]),
            b'!'..=b'u' => {
                value = value.wrapping_mul(85).wrapping_add(u32::from(byte - b'!'));
                count += 1;
                if count == 5 {
                    out.extend_from_slice(&value.to_be_bytes());
                    (value, count) = (0, 0);
                }
            }
            b'~' => break,
            _ => {}
        }
    }
    if count > 1 {
        for _ in count..5 {
            value = value.wrapping_mul(85).wrapping_add(84);
        }
        let last = value.to_be_bytes();
        out.extend(last.iter().take(count - 1));
    }
    out
}

/// What came out of a stream, and what that is still packed with: a picture mostly.
type Peeled<'a> = (Cow<'a, [u8]>, Option<&'a [u8]>);

/// Unpacks a stream as far as it goes.
pub(crate) fn peel<'a>(
    dict: &'a Dict<'_>,
    data: &'a [u8],
    budget: &Budget,
) -> Result<Peeled<'a>, Error> {
    let filter = dict.get("Filter").or_else(|| dict.get("F"));
    let how = dict.get("DecodeParms");
    let filters: Vec<(&Object<'_>, Option<&Dict<'_>>)> = match filter {
        None => Vec::new(),
        Some(Object::List(all)) => {
            let how = |n: usize| how?.list()?.get(n)?.dict();
            all.iter().enumerate().map(|(n, f)| (f, how(n))).collect()
        }
        Some(one) => vec![(
            one,
            how.and_then(|h| h.list().map_or(h.dict(), |l| l.first()?.dict())),
        )],
    };
    let mut out = Cow::Borrowed(data);
    for (n, (filter, how)) in filters.into_iter().enumerate() {
        let Object::Name(name) = filter else {
            return Ok((out, Some(b"")));
        };
        if n >= 4 {
            return Ok((out, Some(name)));
        }
        let next = match &**name {
            b"FlateDecode" | b"Fl" => unpredict(inflate(&out, budget)?, how),
            b"LZWDecode" | b"LZW" => {
                let early = how.and_then(|h| h.get("EarlyChange")).and_then(Object::int);
                unpredict(lzw(&out, early != Some(0), budget)?, how)
            }
            b"RunLengthDecode" | b"RL" => Some(run_length(&out, budget)?),
            b"ASCII85Decode" | b"A85" => {
                let from = if out.starts_with(b"<~") { 2 } else { 0 };
                Some(ascii85(out.get(from..).unwrap_or_default()))
            }
            b"ASCIIHexDecode" | b"AHx" => {
                let end = memchr::memchr(b'>', &out).unwrap_or(out.len());
                Some(from_hex(out.get(..end).unwrap_or_default()))
            }
            _ => None,
        };
        match next {
            Some(next) => out = Cow::Owned(next),
            None => return Ok((out, Some(name))),
        }
    }
    Ok((out, None))
}

/// What is in a stream; none if it is packed in a way that only pictures are.
pub(crate) fn unpack(
    dict: &Dict<'_>,
    data: &[u8],
    budget: &Budget,
) -> Result<Option<Vec<u8>>, Error> {
    let (out, still) = peel(dict, data, budget)?;
    if let Cow::Borrowed(data) = &out {
        budget.take(data.len())?;
    }
    Ok(still.is_none().then(|| out.into_owned()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;

    #[test]
    fn old_packings_are_undone() {
        let budget = Budget::new(1 << 20);
        // The example of the standard itself.
        let packed = [0x80, 0x0B, 0x60, 0x50, 0x22, 0x0C, 0x0C, 0x85, 0x01];
        assert_eq!(lzw(&packed, true, &budget).unwrap(), b"-----A---B");
        assert_eq!(
            run_length(&[2, 1, 2, 3, 254, 9, 128, 7], &budget).unwrap(),
            [1, 2, 3, 9, 9, 9]
        );
        assert_eq!(ascii85(b"87cURD]i,\"Ebo80~>"), b"Hello World!");
        assert_eq!(ascii85(b"z87cUR~>"), b"\0\0\0\0Hell");
        assert!(run_length(&[129, 0].repeat(20), &Budget::new(1000)).is_err());
    }
}
