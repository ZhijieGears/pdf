//! Makes files smaller: what nobody uses goes, streams are packed better, and pictures come down to the size they are seen at.

use std::borrow::Cow;
use std::collections::HashMap;

use hayro_interpret::font::Glyph;
use hayro_interpret::{
    BlendMode, ClipPath, Context, Device, GlyphDrawMode, Image, ImageData, InterpreterCache,
    InterpreterSettings, Paint, PathDrawMode, SoftMask, TransformExt, interpret_page,
};
use kurbo::{Affine, BezPath, Rect};
use memchr::memmem;

use crate::build::{Builder, SaveOptions};
use crate::check::{Most, check};
use crate::error::Error;
use crate::file::OpenOptions;
use crate::filter::{Budget, inflate, peel};
use crate::jpeg;
use crate::object::{Dict, Object};
use crate::pdf::{Pdf, dict_of};
use crate::pictures::only_pictures;
use crate::write::tight;

/// How to make a file smaller.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShrinkOptions {
    /// What becomes of the pictures. None: they stay as they are, dot by dot.
    pub pictures: Option<PictureSize>,
    /// Changes a file that is signed, too: its signatures are no longer good then.
    pub signed: bool,
    /// Dots at most of a picture.
    pub dots: u64,
    /// Bytes at most of what is unpacked to look at the pages. What is used many times counts each time.
    pub unpacked: u64,
}

impl Default for ShrinkOptions {
    fn default() -> Self {
        Self {
            pictures: None,
            signed: false,
            dots: 100_000_000,
            unpacked: 4 << 30,
        }
    }
}

/// How good pictures have to be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PictureSize {
    /// Dots an inch at the largest size a picture is seen at: 150 reads well on screens and on paper, 220 prints well, 300 is as good as paper gets.
    pub dpi: f64,
    /// How good a JPEG is, from 1 to 100: at 75 hardly anybody sees a difference.
    pub quality: u8,
}

impl Default for PictureSize {
    fn default() -> Self {
        Self {
            dpi: 150.0,
            quality: 75,
        }
    }
}

/// What became of a file that was made smaller.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shrunk {
    /// Its bytes before.
    pub before: usize,
    /// Its bytes now. The same as before: nothing could be saved, and the file is what it was.
    pub after: usize,
    /// How many pictures have fewer dots now, or are packed as a JPEG of the quality asked for.
    pub pictures: usize,
}

impl Pdf {
    /// Makes the file smaller, as a new one without a password: what nothing leads to goes, and so do earlier versions of it, what is there twice, small pictures of its pages, and what the program that made it keeps in it for itself; all else is packed better. Pages look as they did; pictures change only if asked for.
    ///
    /// One that is signed is an error unless that is allowed.
    pub fn shrink(&self, options: &ShrinkOptions) -> Result<(Vec<u8>, Shrunk), Error> {
        if self.is_signed() && !options.signed {
            return Err(Error::Signed);
        }
        let before = self.file.len();
        let pdf = self.plain()?;
        let mut changed: HashMap<u32, Object<'_>> = HashMap::new();
        let mut pictures = 0;
        if let Some(size) = &options.pictures {
            if !(size.dpi.is_finite() && size.dpi >= 1.0) {
                return Err(Error::BadSize);
            }
            changed = smaller_pictures(&pdf, size, options)?;
            pictures = changed.len();
        }
        let budget = Budget::new(options.unpacked);
        let root = dict_of(pdf.file.get(pdf.file.root));
        let open = root.get("Metadata").and_then(Object::reference);
        let mut numbers: Vec<u32> = pdf.file.numbers().collect();
        numbers.sort_unstable();
        for number in numbers {
            let mut object = match changed.remove(&number) {
                Some(object) => object,
                None => pdf.file.get(number),
            };
            // What only the program that made it reads, and pictures of pages that every program draws by itself.
            if let Object::Dict(dict) | Object::Stream(dict, _) = &mut object {
                for name in ["PieceInfo", "Thumb"] {
                    dict.remove(name);
                }
            }
            if let Object::Stream(dict, data) = &mut object {
                if dict.is("Type", "ObjStm") || dict.is("Type", "XRef") {
                    continue;
                }
                if dict.is("Type", "Metadata") && dict.get("Filter").is_none() {
                    without_room(data);
                }
                // What is said of the whole file stays open: other programs read it without knowing PDF.
                if Some(number) != open {
                    repack(&pdf, dict, data, &budget)?;
                }
            }
            changed.insert(number, object);
        }
        let mut new = Builder::edit(&pdf);
        new.changed = changed;
        let out = new.save(&SaveOptions {
            signed: true,
            ..SaveOptions::default()
        })?;
        if out.len() >= before && self.file.lock().is_none() {
            let same = Shrunk {
                before,
                after: before,
                pictures: 0,
            };
            return Ok((self.file.bytes().to_vec(), same));
        }
        let done = Shrunk {
            before,
            after: out.len(),
            pictures,
        };
        Ok((out, done))
    }

    /// The same file written anew: without a lock, without what nothing leads to, and every object with its number.
    pub(crate) fn plain(&self) -> Result<Self, Error> {
        let whole = OpenOptions {
            password: String::new(),
            objects: usize::MAX,
            pages: usize::MAX,
            unpacked: self.file.unpacked,
            fields: self.file.fields,
        };
        Self::open(
            Builder::edit(self).save(&SaveOptions {
                signed: true,
                ..SaveOptions::default()
            })?,
            &whole,
        )
    }
}

/// Takes out the empty lines that metadata has at its end, so that a program can write more into it.
fn without_room(data: &mut Cow<'_, [u8]>) {
    let Some(end) = memmem::rfind(data, b"<?xpacket end") else {
        return;
    };
    let before = data.get(..end).unwrap_or_default().trim_ascii_end().len();
    if before + 1 < end {
        let own = data.to_mut();
        own.drain(before + 1..end);
        if let Some(b) = own.get_mut(before) {
            *b = b'\n';
        }
    }
}

/// Packs a stream anew, if that is smaller.
fn repack<'a>(
    pdf: &'a Pdf,
    dict: &mut Dict<'a>,
    data: &mut Cow<'a, [u8]>,
    budget: &Budget,
) -> Result<(), Error> {
    let mut how = Dict::default();
    for name in ["Filter", "DecodeParms"] {
        let object = pdf.file.find(dict, name);
        if object != Object::Null {
            how.set(name, object);
        }
    }
    let (plain, None) = peel(&how, data, budget)? else {
        return Ok(());
    };
    let mut best: Option<(Vec<u8>, Option<Dict<'a>>)> = None;
    let mut offer = |packed: Vec<u8>, how: Option<Dict<'a>>| {
        let least = best.as_ref().map_or(data.len(), |(b, _)| b.len());
        if packed.len() < least {
            best = Some((packed, how));
        }
    };
    offer(tight(&plain), None);
    // Rows of a picture may be packed by what differs from the row above.
    let int =
        |name: &str| usize::try_from(pdf.file.find(dict, name).int().unwrap_or(0)).unwrap_or(0);
    let (width, height) = (int("Width"), int("Height"));
    if dict.is("Subtype", "Image") && int("BitsPerComponent") == 8 && width > 0 && height > 0 {
        let gray = plain.len() == width * height;
        if (gray || plain.len() == width * height * 3)
            && let Some((packed, how)) = rows(&plain, width, height, gray)
        {
            offer(packed, Some(how));
        }
    }
    let is_flate = |o: &Object<'_>| {
        o.is_name("FlateDecode")
            || matches!(o, Object::List(l) if matches!(&l[..], [one] if one.is_name("FlateDecode")))
    };
    if how.get("Filter").is_some_and(is_flate)
        && let Some(old) = how.get("DecodeParms")
    {
        let old = match old {
            Object::List(all) => all.first().cloned().unwrap_or_default(),
            one => one.clone(),
        };
        if let Object::Dict(old) = old {
            offer(tight(&inflate(data, budget)?), Some(old));
        }
    }
    let Some((packed, how)) = best else {
        return Ok(());
    };
    dict.set("Filter", Object::name("FlateDecode"));
    dict.remove("DecodeParms");
    if let Some(how) = how {
        dict.set("DecodeParms", Object::Dict(how));
    }
    *data = Cow::Owned(packed);
    Ok(())
}

/// Packs rows of dots by what differs from their neighbours, as a PNG does.
pub(crate) fn rows(
    dots: &[u8],
    width: usize,
    height: usize,
    gray: bool,
) -> Option<(Vec<u8>, Dict<'static>)> {
    let mut file = Vec::new();
    let (w, h) = (u32::try_from(width).ok()?, u32::try_from(height).ok()?);
    let mut writer = png::Encoder::new(&mut file, w, h);
    writer.set_color(if gray {
        png::ColorType::Grayscale
    } else {
        png::ColorType::Rgb
    });
    writer.set_depth(png::BitDepth::Eight);
    writer.set_compression(png::Compression::High);
    let mut writer = writer.write_header().ok()?;
    writer.write_image_data(dots).ok()?;
    writer.finish().ok()?;
    // What is packed in it is just what a PDF wants.
    let mut packed = Vec::with_capacity(file.len());
    let mut rest = file.get(8..)?;
    while let Some((length, more)) = rest.split_first_chunk::<4>() {
        let length = u32::from_be_bytes(*length) as usize;
        if more.starts_with(b"IDAT") {
            packed.extend_from_slice(more.get(4..4 + length)?);
        }
        rest = more.get(8 + length..)?;
    }
    let how = Dict::default()
        .with("Predictor", Object::Int(15))
        .with("Colors", Object::Int(if gray { 1 } else { 3 }))
        .with("Columns", Object::Int(w.into()));
    Some((packed, how))
}

/// Finds out how large each picture is seen.
#[derive(Default)]
struct Sizes {
    /// By the number of a picture: how many of its dots make an inch, where it is seen largest.
    dense: HashMap<u32, f64>,
}

impl<'a> Device<'a> for Sizes {
    only_pictures!();

    fn draw_image(&mut self, image: Image<'a, '_>, to: Affine) {
        let Image::Raster(raster) = &image else {
            return;
        };
        let [a, b, c, d, _, _] = to.as_coeffs();
        // Points a dot, along and across.
        let large = a.hypot(b).max(c.hypot(d));
        let Ok(number) = u32::try_from(raster.stream().obj_id().obj_number) else {
            return;
        };
        if large.is_finite() && large > 0.0 {
            let dense = self.dense.entry(number).or_insert(f64::MAX);
            *dense = dense.min(72.0 / large);
        }
    }
}

/// Makes the pictures smaller that are worth it.
struct Smaller<'p, 'o> {
    pdf: &'p Pdf,
    size: &'o PictureSize,
    dense: HashMap<u32, f64>,
    done: HashMap<u32, Object<'p>>,
}

impl<'a> Device<'a> for Smaller<'_, '_> {
    only_pictures!();

    fn draw_image(&mut self, image: Image<'a, '_>, _: Affine) {
        let Image::Raster(raster) = &image else {
            return;
        };
        let Ok(number) = u32::try_from(raster.stream().obj_id().obj_number) else {
            return;
        };
        // Each once.
        let Some(dense) = self.dense.remove(&number) else {
            return;
        };
        let Object::Stream(dict, data) = self.pdf.file.get(number) else {
            return;
        };
        let find = |name: &str| self.pdf.file.find(&dict, name);
        // Black and white has no dots to spare; a color that is not to be seen would be another one after this.
        let is_plain = find("BitsPerComponent").int() != Some(1)
            && !matches!(find("Mask"), Object::List(_))
            && find("SMaskInData").int().unwrap_or(0) == 0
            && find("SMask")
                .dict()
                .is_none_or(|m| m.get("Matte").is_none());
        if !is_plain {
            return;
        }
        let filter = match find("Filter") {
            Object::List(all) => all
                .last()
                .map(|o| self.pdf.file.follow(o))
                .unwrap_or_default(),
            one => one,
        };
        if ["CCITTFaxDecode", "CCF", "JBIG2Decode"]
            .iter()
            .any(|n| filter.is_name(n))
        {
            return;
        }
        let was_lossy = ["DCTDecode", "DCT", "JPXDecode"]
            .iter()
            .any(|n| filter.is_name(n));
        let mut made = None;
        raster.with_rgba(
            |image, _| made = smaller(&image, dense / self.size.dpi, self.size.quality, was_lossy),
            None,
        );
        let Some(made) = made else { return };
        // One that is hardly smaller is not worth what it loses.
        if made.bytes.len() * 4 > data.len() * 3 {
            return;
        }
        let mut new = dict.clone();
        for name in [
            "Decode",
            "DecodeParms",
            "Intent",
            "SMaskInData",
            "Alternates",
            "OPI",
            "Length",
        ] {
            new.remove(name);
        }
        new.set("Width", Object::Int(made.width as i64));
        new.set("Height", Object::Int(made.height as i64));
        new.set("BitsPerComponent", Object::Int(8));
        new.set(
            "ColorSpace",
            Object::name(if made.gray { "DeviceGray" } else { "DeviceRGB" }),
        );
        new.set(
            "Filter",
            Object::name(if made.how.is_some() {
                "FlateDecode"
            } else {
                "DCTDecode"
            }),
        );
        if let Some(how) = made.how {
            new.set("DecodeParms", Object::Dict(how));
        }
        self.done
            .insert(number, Object::Stream(new, made.bytes.into()));
    }
}

struct Made {
    width: usize,
    height: usize,
    gray: bool,
    bytes: Vec<u8>,
    /// How its rows are packed; none for a JPEG.
    how: Option<Dict<'static>>,
}

/// Brings a picture down so many times, and packs it.
fn smaller(image: &ImageData, times: f64, quality: u8, was_lossy: bool) -> Option<Made> {
    let (width, height) = (image.width() as usize, image.height() as usize);
    let (dots, gray) = match image {
        ImageData::Rgb(own) => {
            let gray = own
                .data
                .as_chunks::<3>()
                .0
                .iter()
                .all(|[r, g, b]| r == g && g == b);
            let dots = if gray {
                own.data.iter().step_by(3).copied().collect()
            } else {
                own.data.clone()
            };
            (dots, gray)
        }
        ImageData::Luma(own) => (own.data.clone(), true),
    };
    // A little more than asked for is left as it is: each time a picture is made smaller it gets softer.
    let side = |n: usize| {
        if times > 1.2 {
            ((n as f64 / times - 0.01).ceil() as usize).clamp(1, n)
        } else {
            n
        }
    };
    let (w, h) = (side(width), side(height));
    let dots = if (w, h) == (width, height) {
        dots
    } else {
        average(&dots, width, if gray { 1 } else { 3 }, w, h)
    };
    let jpeg = jpeg::encode(&dots, w as u32, h as u32, gray, quality)?;
    let made = |bytes, how| {
        Some(Made {
            width: w,
            height: h,
            gray,
            bytes,
            how,
        })
    };
    if !was_lossy && let Some((packed, how)) = rows(&dots, w, h, gray) {
        // Drawings and pictures of screens: better without loss, if that costs little.
        if packed.len() * 2 <= jpeg.len() * 3 {
            return made(packed, Some(how));
        }
    }
    made(jpeg, None)
}

/// Fewer dots, each the average of those that were in its place.
fn average(dots: &[u8], width: usize, colors: usize, w: usize, h: usize) -> Vec<u8> {
    let height = dots.len() / (width * colors);
    // For each new dot: the first old one it covers, and how much of each.
    let shares = |old: usize, new: usize| -> Vec<(usize, Vec<f32>)> {
        let step = old as f64 / new as f64;
        let share = |n: usize| {
            let (from, to) = (n as f64 * step, ((n + 1) as f64 * step).min(old as f64));
            let first = from as usize;
            let last = (to.ceil() as usize).clamp(first + 1, old.max(first + 1));
            let own =
                |k: usize| ((to.min((k + 1) as f64) - from.max(k as f64)).max(0.0) / step) as f32;
            (first, (first..last).map(own).collect())
        };
        (0..new).map(share).collect()
    };
    let (across, down) = (shares(width, w), shares(height, h));
    let mut out = Vec::with_capacity(w * h * colors);
    let mut sums = vec![0.0_f32; width * colors];
    for (first, parts) in &down {
        sums.fill(0.0);
        for (row, part) in dots.chunks_exact(width * colors).skip(*first).zip(parts) {
            for (sum, dot) in sums.iter_mut().zip(row) {
                *sum += f32::from(*dot) * part;
            }
        }
        for (first, parts) in &across {
            for color in 0..colors {
                let own = sums.iter().skip(first * colors + color).step_by(colors);
                let sum: f32 = own.zip(parts).map(|(a, b)| a * b).sum();
                out.push(sum.round().clamp(0.0, 255.0) as u8);
            }
        }
    }
    out
}

/// The pictures of a file that can be made smaller, by their numbers.
fn smaller_pictures<'p>(
    pdf: &'p Pdf,
    size: &PictureSize,
    options: &ShrinkOptions,
) -> Result<HashMap<u32, Object<'p>>, Error> {
    let most = Most {
        dots: Some(options.dots),
        unpacked: options.unpacked,
        letters: usize::MAX,
    };
    check(pdf.file.bytes(), most)?;
    let read = hayro_interpret::hayro_syntax::Pdf::new(pdf.file.bytes().to_vec())
        .map_err(|_| Error::Damaged)?;
    let mut sizes = Sizes::default();
    each_page(&read, &mut sizes);
    let mut smaller = Smaller {
        pdf,
        size,
        dense: sizes.dense,
        done: HashMap::new(),
    };
    each_page(&read, &mut smaller);
    Ok(smaller.done)
}

/// Goes through all pages of a file, each as large as it is in points.
fn each_page(pdf: &hayro_interpret::hayro_syntax::Pdf, device: &mut impl for<'a> Device<'a>) {
    let cache = InterpreterCache::new();
    for page in pdf.pages().iter() {
        let start = page.initial_transform(true).to_kurbo();
        let (width, height) = page.render_dimensions();
        let around = Rect::new(0.0, 0.0, width.into(), height.into());
        let mut context = Context::new(
            start,
            around,
            &cache,
            page.xref(),
            InterpreterSettings::default(),
        );
        interpret_page(page, &mut context, device);
    }
}
