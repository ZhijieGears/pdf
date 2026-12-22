//! Pictures to put on pages.

use png::{BitDepth, ColorType, Transformations};

use crate::error::Error;
use crate::page::Matrix;
use crate::pdf::Size;

/// A PNG or a JPEG, made ready to be put on pages.
#[derive(Clone)]
pub struct Picture {
    /// In dots.
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// How large it is by itself, in points.
    pub(crate) size: (f64, f64),
    pub(crate) bits: u8,
    pub(crate) colors: u8,
    /// Colors that are written the other way round, as Adobe does.
    pub(crate) turned: bool,
    /// The bytes of a JPEG as they are, or rows of dots.
    pub(crate) data: Vec<u8>,
    pub(crate) jpeg: bool,
    /// How a camera was held, as EXIF counts it: 1 is upright.
    pub(crate) held: u8,
    /// How much of each dot is seen.
    pub(crate) mask: Option<Vec<u8>>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Picture")
            .field("dots", &self.dots())
            .field("bytes", &Size(self.data.len()))
            .finish_non_exhaustive()
    }
}

/// More dots than this no paper shows; what they unpack to stays below 400 MB.
const MOST: u64 = 100_000_000;

impl Picture {
    /// Reads a PNG or a JPEG. Keep it, and put it on as many pages as you like: a file has it once.
    pub fn open(bytes: &[u8]) -> Result<Self, Error> {
        let made = if bytes.starts_with(b"\x89PNG") {
            Self::png(bytes)
        } else if bytes.starts_with(&[0xFF, 0xD8]) {
            Self::jpeg(bytes)
        } else {
            None
        };
        made.filter(|p| p.width > 0 && p.height > 0)
            .ok_or(Error::BadPicture)
    }

    /// Its width and height in dots, as it is seen.
    pub fn dots(&self) -> (u32, u32) {
        if self.held >= 5 {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        }
    }

    /// Puts it upright in its square.
    pub(crate) fn upright(&self) -> Matrix {
        Matrix(match self.held {
            2 => [-1.0, 0.0, 0.0, 1.0, 1.0, 0.0],
            3 => [-1.0, 0.0, 0.0, -1.0, 1.0, 1.0],
            4 => [1.0, 0.0, 0.0, -1.0, 0.0, 1.0],
            5 => [0.0, -1.0, -1.0, 0.0, 1.0, 1.0],
            6 => [0.0, -1.0, 1.0, 0.0, 0.0, 1.0],
            7 => [0.0, 1.0, 1.0, 0.0, 0.0, 0.0],
            8 => [0.0, 1.0, -1.0, 0.0, 1.0, 0.0],
            _ => [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        })
    }

    fn png(bytes: &[u8]) -> Option<Self> {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
        let mut reader = decoder.read_info().ok()?;
        let info = reader.info();
        let (width, height) = (info.width, info.height);
        if u64::from(width) * u64::from(height) > MOST {
            return None;
        }
        // Dots a metre, if it says so.
        let dense = info
            .pixel_dims
            .filter(|d| d.unit == png::Unit::Meter && d.xppu > 0 && d.yppu > 0);
        let (x, y) = dense.map_or((96.0, 96.0), |d| {
            (f64::from(d.xppu) * 0.0254, f64::from(d.yppu) * 0.0254)
        });
        let mut data = vec![0; reader.output_buffer_size()?];
        let frame = reader.next_frame(&mut data).ok()?;
        data.truncate(frame.buffer_size());
        if frame.bit_depth != BitDepth::Eight {
            return None;
        }
        let split = |data: &[u8], colors: usize| {
            let mut plain = Vec::with_capacity(data.len() / (colors + 1) * colors);
            let mut mask = Vec::with_capacity(data.len() / (colors + 1));
            for dot in data.chunks_exact(colors + 1) {
                if let Some((seen, dot)) = dot.split_last() {
                    plain.extend_from_slice(dot);
                    mask.push(*seen);
                }
            }
            (plain, mask)
        };
        let (data, mask, colors) = match frame.color_type {
            ColorType::Grayscale => (data, None, 1),
            ColorType::Rgb => (data, None, 3),
            ColorType::GrayscaleAlpha => {
                let (plain, mask) = split(&data, 1);
                (plain, Some(mask), 1)
            }
            ColorType::Rgba => {
                let (plain, mask) = split(&data, 3);
                (plain, Some(mask), 3)
            }
            ColorType::Indexed => return None,
        };
        Some(Self {
            width,
            height,
            size: (f64::from(width) * 72.0 / x, f64::from(height) * 72.0 / y),
            bits: 8,
            colors,
            turned: false,
            held: 1,
            data,
            jpeg: false,
            mask: mask.filter(|m| m.iter().any(|b| *b != 255)),
        })
    }

    fn jpeg(bytes: &[u8]) -> Option<Self> {
        let mut rest = bytes.get(2..)?;
        let mut dense = (96.0, 96.0);
        let mut adobe = false;
        let mut held = 1;
        loop {
            let from = rest.iter().position(|b| *b != 0xFF)?;
            let kind = *rest.get(from)?;
            rest = rest.get(from + 1..)?;
            if matches!(kind, 0x01 | 0xD0..=0xD8) {
                continue;
            }
            let len = usize::from(u16::from_be_bytes(*rest.first_chunk::<2>()?));
            let part = rest.get(2..len)?;
            match kind {
                0xE0 if part.starts_with(b"JFIF\0") => {
                    let two = |at: usize| {
                        Some(f64::from(u16::from_be_bytes([
                            *part.get(at)?,
                            *part.get(at + 1)?,
                        ])))
                    };
                    let (x, y) = (two(8)?, two(10)?);
                    let inch = match part.get(7)? {
                        1 => 1.0,
                        2 => 2.54,
                        _ => 0.0,
                    };
                    if inch > 0.0 && x > 0.0 && y > 0.0 {
                        dense = (x * inch, y * inch);
                    }
                }
                0xE1 if part.starts_with(b"Exif\0\0") => {
                    held = part.get(6..).and_then(orientation).unwrap_or(1);
                }
                0xEE if part.starts_with(b"Adobe") => adobe = true,
                0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => {
                    let two = |at: usize| {
                        Some(u32::from(u16::from_be_bytes([
                            *part.get(at)?,
                            *part.get(at + 1)?,
                        ])))
                    };
                    let (height, width) = (two(1)?, two(3)?);
                    let colors = *part.get(5)?;
                    let (w, h) = (
                        f64::from(width) * 72.0 / dense.0,
                        f64::from(height) * 72.0 / dense.1,
                    );
                    return matches!(colors, 1 | 3 | 4).then(|| Self {
                        width,
                        height,
                        size: if held >= 5 { (h, w) } else { (w, h) },
                        held,
                        bits: part.first().copied().unwrap_or(8),
                        colors,
                        turned: adobe && colors == 4,
                        data: bytes.to_vec(),
                        jpeg: true,
                        mask: None,
                    });
                }
                0xD9 | 0xDA => return None,
                _ => {}
            }
            rest = rest.get(len..)?;
        }
    }
}

/// How the camera was held: what a TIFF inside says under 0x0112.
fn orientation(tiff: &[u8]) -> Option<u8> {
    let little = tiff.starts_with(b"II");
    let two = |at: usize| {
        let b = *tiff.get(at..)?.first_chunk::<2>()?;
        Some(if little {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    };
    let first = *tiff.get(4..)?.first_chunk::<4>()?;
    let first = if little {
        u32::from_le_bytes(first)
    } else {
        u32::from_be_bytes(first)
    };
    let first = usize::try_from(first).ok().filter(|n| *n < tiff.len())?;
    let count = usize::from(two(first)?);
    let entry = (0..count)
        .map(|n| first + 2 + n * 12)
        .find(|at| two(*at) == Some(0x0112))?;
    u8::try_from(two(entry + 8)?)
        .ok()
        .filter(|n| (1..=8).contains(n))
}
