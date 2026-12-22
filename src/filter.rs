//! Unpacks what has to be looked into: lists of objects, mostly. Pages and pictures are copied as they are packed.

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

    fn take(&self, bytes: usize) -> Result<(), Error> {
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
fn inflate(data: &[u8], budget: &Budget) -> Result<Vec<u8>, Error> {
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

/// What is in a stream; none if it is packed in a way that only pictures are.
pub(crate) fn unpack(
    dict: &Dict<'_>,
    data: &[u8],
    budget: &Budget,
) -> Result<Option<Vec<u8>>, Error> {
    let filter = dict.get("Filter");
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
    if filters.len() > 4 {
        return Ok(None);
    }
    let mut out: Option<Vec<u8>> = None;
    for (filter, how) in filters {
        let data = out.as_deref().unwrap_or(data);
        let next = if filter.is_name("FlateDecode") || filter.is_name("Fl") {
            unpredict(inflate(data, budget)?, how)
        } else if filter.is_name("ASCIIHexDecode") || filter.is_name("AHx") {
            let end = memchr::memchr(b'>', data).unwrap_or(data.len());
            Some(from_hex(data.get(..end).unwrap_or_default()))
        } else {
            None
        };
        match next {
            Some(next) => out = Some(next),
            None => return Ok(None),
        }
    }
    Ok(Some(match out {
        Some(out) => out,
        None => {
            budget.take(data.len())?;
            data.to_vec()
        }
    }))
}
