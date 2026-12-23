//! Takes parts out of a picture.

use std::collections::HashMap;

use hayro_interpret::font::Glyph;
use hayro_interpret::{
    BlendMode, ClipPath, Device, GlyphDrawMode, Image, ImageData, Paint, PathDrawMode, SoftMask,
};
use kurbo::{Affine, BezPath, Point, Rect};

use crate::check::{Most, check};
use crate::error::Error;
use crate::jpeg;
use crate::object::{Dict, Object};
use crate::page::Shape;
use crate::pdf::Pdf;
use crate::pictures::only_pictures;
use crate::reader::interpret;
use crate::shrink::rows;
use crate::write::tight;

/// How good a picture is packed that was not whole before either.
const QUALITY: u8 = 92;

/// A picture without what of it lies in some boxes on a page, and what shines through it; none if no program can open it. It stands where a square of one by one is brought by a matrix. The number is one the file does not have.
pub(crate) fn blank<'p>(
    pdf: &'p Pdf,
    picture: &Object<'p>,
    to: Affine,
    boxes: &[Rect],
    dots: u64,
    free: u32,
) -> Result<Option<(Object<'p>, Option<Object<'p>>)>, Error> {
    let Object::Stream(dict, _) = pdf.file.follow(picture) else {
        return Ok(None);
    };
    let mut changed = HashMap::new();
    let mut own = picture.clone();
    if let Object::Stream(dict, data) = own {
        changed.insert(free + 1, Object::Stream(dict, data));
        own = Object::Ref(free + 1);
    }
    // Drawn by itself, without what may hide it.
    if let Some(n) = own.reference()
        && let Object::Stream(mut dict, data) = pdf.file.follow(&own)
        && dict.remove("OC").is_some()
    {
        changed.insert(n, Object::Stream(dict, data));
    }
    let uses = Dict::default().with("XObject", Object::Dict(Dict::default().with("I", own)));
    let content = b"100 0 0 100 0 0 cm /I Do".to_vec();
    changed.insert(free, Object::Stream(Dict::default(), content.into()));
    let shape = Shape::blank(100.0, 100.0);
    let seen = Object::List(shape.seen.iter().map(|n| Object::Num(*n)).collect());
    let page = Dict::default()
        .with("MediaBox", seen.clone())
        .with("CropBox", seen)
        .with("Resources", Object::Dict(uses))
        .with("Contents", Object::Ref(free));
    let bytes = crate::build::Builder::alone(pdf, page, shape, changed)?;
    let most = Most {
        dots: Some(dots),
        unpacked: u64::MAX,
        letters: usize::MAX,
    };
    check(&bytes, most)?;
    let last = match pdf.file.find(&dict, "Filter") {
        Object::List(all) => all.last().map(|o| pdf.file.follow(o)).unwrap_or_default(),
        one => one,
    };
    let mut taker = Blanker {
        to,
        boxes,
        was_lossy: ["DCTDecode", "DCT", "JPXDecode"]
            .iter()
            .any(|n| last.is_name(n)),
        made: None,
    };
    interpret(bytes, Rect::new(0.0, 0.0, 100.0, 100.0), &mut taker)?;
    Ok(taker.made)
}

struct Blanker<'b> {
    to: Affine,
    boxes: &'b [Rect],
    was_lossy: bool,
    made: Option<(Object<'static>, Option<Object<'static>>)>,
}

impl Blanker<'_> {
    /// Fills the dots that touch a box, of a picture with so many bytes a dot.
    fn fill(&self, dots: &mut [u8], width: u32, height: u32, bytes: usize, with: u8) {
        let (w, h) = (f64::from(width), f64::from(height));
        // From dots, counted from the upper left, to the page.
        let whole = self.to * Affine::new([1.0 / w, 0.0, 0.0, -1.0 / h, 0.0, 1.0]);
        let back = whole.inverse();
        let [a, b, c, d, _, _] = whole.as_coeffs();
        let is_straight = (a.abs() < 1e-9 && d.abs() < 1e-9) || (b.abs() < 1e-9 && c.abs() < 1e-9);
        let near = (a.hypot(b) + c.hypot(d)) / 2.0;
        for own in self.boxes {
            let all = if back.is_finite() {
                back.transform_rect_bbox(*own)
            } else {
                Rect::new(0.0, 0.0, w, h)
            };
            // One dot more than is needed: what a picture was made smaller from reaches over.
            let from = |n: f64| (n - 1.0).floor().max(0.0) as usize;
            let to = |n: f64, most: f64| (n + 1.0).ceil().clamp(0.0, most) as usize;
            let row = width as usize * bytes;
            for y in from(all.y0)..to(all.y1, h) {
                for x in from(all.x0)..to(all.x1, w) {
                    let is_in = is_straight || {
                        let at = whole * Point::new(x as f64 + 0.5, y as f64 + 0.5);
                        own.inflate(near, near).contains(at)
                    };
                    let at = y * row + x * bytes;
                    if is_in && let Some(dot) = dots.get_mut(at..at + bytes) {
                        dot.fill(with);
                    }
                }
            }
        }
    }
}

/// Eight dots a byte: a one where a dot is light.
fn bits(dots: &[u8], width: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(dots.len() / 8 + 1);
    for row in dots.chunks(width.max(1) as usize) {
        out.extend(row.chunks(8).map(|dots| {
            let ones = dots.iter().zip([128, 64, 32, 16, 8, 4, 2, 1]);
            ones.map(|(dot, bit)| if *dot > 127 { bit } else { 0 })
                .sum::<u8>()
        }));
    }
    out
}

fn head(width: u32, height: u32, bits: i64) -> Dict<'static> {
    Dict::default()
        .with("Type", Object::name("XObject"))
        .with("Subtype", Object::name("Image"))
        .with("Width", Object::Int(width.into()))
        .with("Height", Object::Int(height.into()))
        .with("BitsPerComponent", Object::Int(bits))
}

/// Packs dots, each of one byte or of three.
fn packed(
    dots: &[u8],
    width: u32,
    height: u32,
    gray: bool,
    lossy: bool,
) -> Option<Object<'static>> {
    let space = Object::name(if gray { "DeviceGray" } else { "DeviceRGB" });
    if gray && dots.iter().all(|b| matches!(b, 0 | 255)) {
        let dict = head(width, height, 1)
            .with("ColorSpace", space)
            .with("Filter", Object::name("FlateDecode"));
        return Some(Object::Stream(dict, tight(&bits(dots, width)).into()));
    }
    let dict = head(width, height, 8).with("ColorSpace", space);
    if lossy {
        let data = jpeg::encode(dots, width, height, gray, QUALITY)?;
        return Some(Object::Stream(
            dict.with("Filter", Object::name("DCTDecode")),
            data.into(),
        ));
    }
    let (data, how) = rows(dots, width as usize, height as usize, gray)?;
    let dict = dict
        .with("Filter", Object::name("FlateDecode"))
        .with("DecodeParms", Object::Dict(how));
    Some(Object::Stream(dict, data.into()))
}

impl<'a> Device<'a> for Blanker<'_> {
    only_pictures!();

    fn draw_image(&mut self, image: Image<'a, '_>, _: Affine) {
        let mut made = None;
        match &image {
            Image::Raster(raster) => raster.with_rgba(
                |image, mask| {
                    let (width, height) = (image.width(), image.height());
                    let (mut dots, bytes) = match image {
                        ImageData::Luma(own) => (own.data, 1),
                        ImageData::Rgb(own) => (own.data, 3),
                    };
                    self.fill(&mut dots, width, height, bytes, 255);
                    let mask = mask.map(|mut mask| {
                        self.fill(&mut mask.data, mask.width, mask.height, 1, 255);
                        packed(&mask.data, mask.width, mask.height, true, false)
                    });
                    let picture = packed(&dots, width, height, bytes == 1, self.was_lossy);
                    // Better no picture than one that shows what it hid.
                    made = match (picture, mask) {
                        (Some(picture), None) => Some((picture, None)),
                        (Some(picture), Some(Some(mask))) => Some((picture, Some(mask))),
                        _ => None,
                    };
                },
                None,
            ),
            Image::Stencil(stencil) => stencil.with_stencil(
                |mut mask, _| {
                    self.fill(&mut mask.data, mask.width, mask.height, 1, 0);
                    let dict = head(mask.width, mask.height, 1)
                        .with("ImageMask", Object::Bool(true))
                        .with("Decode", Object::List(vec![Object::Int(1), Object::Int(0)]))
                        .with("Filter", Object::name("FlateDecode"));
                    let data = tight(&bits(&mask.data, mask.width));
                    made = Some((Object::Stream(dict, data.into()), None));
                },
                None,
            ),
        }
        self.made = made;
    }
}
