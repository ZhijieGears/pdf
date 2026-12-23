//! Takes the pictures out of pages, with where they stand.

use hayro_interpret::font::Glyph;
use hayro_interpret::hayro_syntax::object::{Array, Name, Stream};
use hayro_interpret::{
    BlendMode, ClipPath, Device, GlyphDrawMode, Image, ImageData, LumaData, Paint, PathDrawMode,
    RasterImage, SoftMask,
};
use kurbo::{Affine, BezPath, Rect, Vec2};
use png::{BitDepth, ColorType};

use crate::build::{Builder, SaveOptions};
use crate::check::{Most, check};
use crate::error::{Error, Limit};
use crate::page::{Area, MM};
use crate::pdf::{Pdf, Size};
use crate::picture::Picture;
use crate::reader::interpret;

/// How much to take out of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PictureOptions {
    /// Dots at most of each picture, and of all on the page together ten times that.
    pub dots: u64,
    /// Bytes at most of what is unpacked for the page. What is used many times counts each time.
    pub unpacked: u64,
}

impl Default for PictureOptions {
    fn default() -> Self {
        Self {
            dots: 50_000_000,
            unpacked: 512 << 20,
        }
    }
}

/// A picture as it stands on a page.
#[derive(Clone, PartialEq)]
pub struct PlacedPicture {
    /// The box around it. It may reach over the edge of the page.
    pub place: Area,
    /// Degrees it is turned to the left on the page: 0 for one that stands upright. The bytes are not turned.
    pub turn: f64,
    /// It is seen the other way round on the page, as in a mirror. The bytes are not.
    pub mirrored: bool,
    /// Its width in dots.
    pub width: u32,
    /// Its height in dots.
    pub height: u32,
    /// `image/jpeg` for one that is a JPEG in the file already: these are its very bytes. `image/png` for all others: gray or in color, with what shines through where something does.
    pub media_type: &'static str,
    /// The picture.
    pub bytes: Vec<u8>,
}

impl std::fmt::Debug for PlacedPicture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlacedPicture")
            .field("place", &self.place)
            .field("turn", &self.turn)
            .field("mirrored", &self.mirrored)
            .field("dots", &(self.width, self.height))
            .field("media_type", &self.media_type)
            .field("bytes", &Size(self.bytes.len()))
            .finish()
    }
}

impl Pdf {
    /// The pictures on a page, by its number from 0, in the order they are drawn; one that is drawn twice is there twice. Pictures no program could open are left out, and so are drawings made of lines.
    pub fn pictures(
        &self,
        page: usize,
        options: &PictureOptions,
    ) -> Result<Vec<PlacedPicture>, Error> {
        let mut one = Builder::new();
        one.for_screen = true;
        one.add_page(self, page)?;
        let bytes = one.save(&SaveOptions::default())?;
        let most = Most {
            dots: Some(options.dots),
            unpacked: options.unpacked,
            letters: usize::MAX,
        };
        check(&bytes, most)?;
        let size = self.pages().get(page).ok_or(Error::NoPage(page))?;
        let around = Rect::new(0.0, 0.0, size.width * MM, size.height * MM);
        let mut taker = Taker {
            page,
            around,
            dots: 0,
            most: options.dots.saturating_mul(10),
            all: Vec::new(),
        };
        interpret(bytes, around, &mut taker)?;
        if taker.dots > taker.most {
            return Err(Error::TooLarge(Limit::Dots));
        }
        Ok(taker.all)
    }
}

/// A device that only looks at pictures.
macro_rules! only_pictures {
    () => {
        fn set_soft_mask(&mut self, _: Option<SoftMask<'a>>) {}
        fn draw_path(&mut self, _: &BezPath, _: Affine, _: &Paint<'a>, _: &PathDrawMode) {}
        fn set_blend_mode(&mut self, _: BlendMode) {}
        fn push_clip_path(&mut self, _: &ClipPath) {}
        fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}
        fn draw_glyph(
            &mut self,
            _: &Glyph<'a>,
            _: Affine,
            _: Affine,
            _: &Paint<'a>,
            _: &GlyphDrawMode,
        ) {
        }
        fn pop_clip_path(&mut self) {}
        fn pop_transparency_group(&mut self) {}
    };
}
pub(crate) use only_pictures;

struct Taker {
    page: usize,
    around: Rect,
    dots: u64,
    most: u64,
    all: Vec<PlacedPicture>,
}

impl<'a> Device<'a> for Taker {
    only_pictures!();

    fn draw_image(&mut self, image: Image<'a, '_>, to: Affine) {
        let (width, height) = (image.width(), image.height());
        let place = to.transform_rect_bbox(Rect::new(0.0, 0.0, width.into(), height.into()));
        if !place.is_finite() || place.intersect(self.around).is_zero_area() {
            return;
        }
        self.dots += u64::from(width) * u64::from(height);
        if self.dots > self.most {
            return;
        }
        let made = match &image {
            Image::Raster(raster) => own_jpeg(raster).or_else(|| {
                let mut made = None;
                raster.with_rgba(|image, mask| made = png(&image, mask.as_ref()), None);
                made
            }),
            Image::Stencil(stencil) => {
                let mut made = None;
                stencil.with_stencil(|mask, paint| made = painted(&mask, paint), None);
                made
            }
        };
        let Some((media_type, width, height, bytes)) = made else {
            return;
        };
        let [a, b, c, d, _, _] = to.as_coeffs();
        let along = Vec2::new(a, b);
        self.all.push(PlacedPicture {
            place: Area {
                page: self.page,
                left: place.x0 / MM,
                top: place.y0 / MM,
                width: place.width() / MM,
                height: place.height() / MM,
            },
            turn: (-along.y).atan2(along.x).to_degrees().rem_euclid(360.0) % 360.0 + 0.0,
            mirrored: a * d - b * c < 0.0,
            width,
            height,
            media_type,
            bytes,
        });
    }
}

type Made = (&'static str, u32, u32, Vec<u8>);

/// What the colors of a picture are called.
pub(crate) fn space(stream: &Stream<'_>) -> Vec<u8> {
    let dict = stream.dict();
    let name = dict
        .get::<Name<'_>>("ColorSpace")
        .or_else(|| dict.get("CS"));
    let first = || {
        dict.get::<Array<'_>>("ColorSpace")?
            .iter::<Name<'_>>()
            .next()
    };
    name.or_else(first).map(|n| n.to_vec()).unwrap_or_default()
}

/// The bytes of a picture that is a JPEG, if nothing more than those is needed to see it as it is on the page.
fn own_jpeg(raster: &RasterImage<'_>) -> Option<Made> {
    let stream = raster.stream();
    let dict = stream.dict();
    if ["SMask", "Mask", "Decode"]
        .iter()
        .any(|n| dict.contains_key(*n))
    {
        return None;
    }
    let plain = [
        &b"DeviceGray"[..],
        b"DeviceRGB",
        b"CalGray",
        b"CalRGB",
        b"ICCBased",
        b"G",
        b"RGB",
    ];
    if !plain.contains(&&space(stream)[..]) {
        return None;
    }
    let bytes = stream.raw_data();
    // One that is packed once more, or held another way by the camera, is not the same outside.
    let picture = Picture::open(&bytes)
        .ok()
        .filter(|p| p.jpeg && p.colors < 4 && p.held == 1)?;
    let (width, height) = picture.dots();
    Some(("image/jpeg", width, height, picture.data))
}

/// Writes a PNG of dots with so many numbers each.
fn write(width: u32, height: u32, color: ColorType, depth: BitDepth, dots: &[u8]) -> Option<Made> {
    let mut out = Vec::new();
    let mut writer = png::Encoder::new(&mut out, width, height);
    writer.set_color(color);
    writer.set_depth(depth);
    let mut writer = writer.write_header().ok()?;
    writer.write_image_data(dots).ok()?;
    writer.finish().ok()?;
    Some(("image/png", width, height, out))
}

/// What of a mask stands at each dot of a picture that is so large: the two need not have as many dots.
fn stretched(mask: &LumaData, width: u32, height: u32) -> Vec<u8> {
    if (mask.width, mask.height) == (width, height) {
        return mask.data.clone();
    }
    let mut out = Vec::with_capacity(width as usize * height as usize);
    let at =
        |n: u32, of: u32, own: u32| (u64::from(n) * u64::from(own) / u64::from(of.max(1))) as usize;
    let rows: Vec<&[u8]> = mask.data.chunks(mask.width.max(1) as usize).collect();
    for y in 0..height {
        let row = rows
            .get(at(y, height, mask.height))
            .copied()
            .unwrap_or_default();
        out.extend((0..width).map(|x| row.get(at(x, width, mask.width)).copied().unwrap_or(255)));
    }
    out
}

fn png(image: &ImageData, mask: Option<&LumaData>) -> Option<Made> {
    let (width, height) = (image.width(), image.height());
    let mask = mask.map(|m| stretched(m, width, height));
    let mask = mask.filter(|m| m.iter().any(|b| *b != 255));
    match (image, mask) {
        (ImageData::Luma(own), None) => {
            if own.data.iter().any(|b| !matches!(b, 0 | 255)) {
                return write(
                    width,
                    height,
                    ColorType::Grayscale,
                    BitDepth::Eight,
                    &own.data,
                );
            }
            // Only black and white: eight dots a byte.
            let mut bits = Vec::with_capacity(own.data.len() / 8 + height as usize);
            for row in own.data.chunks(width.max(1) as usize) {
                bits.extend(row.chunks(8).map(|dots| {
                    let ones = dots.iter().zip([128, 64, 32, 16, 8, 4, 2, 1]);
                    ones.map(|(dot, bit)| dot & bit).sum::<u8>()
                }));
            }
            write(width, height, ColorType::Grayscale, BitDepth::One, &bits)
        }
        (ImageData::Rgb(own), None) => {
            write(width, height, ColorType::Rgb, BitDepth::Eight, &own.data)
        }
        (ImageData::Luma(own), Some(mask)) => {
            let dots: Vec<u8> = own
                .data
                .iter()
                .zip(&mask)
                .flat_map(|(a, b)| [*a, *b])
                .collect();
            write(
                width,
                height,
                ColorType::GrayscaleAlpha,
                BitDepth::Eight,
                &dots,
            )
        }
        (ImageData::Rgb(own), Some(mask)) => {
            let dots = own.data.as_chunks::<3>().0.iter().zip(&mask);
            let dots: Vec<u8> = dots.flat_map(|([r, g, b], a)| [*r, *g, *b, *a]).collect();
            write(width, height, ColorType::Rgba, BitDepth::Eight, &dots)
        }
    }
}

/// A stencil, in the color it is painted with.
fn painted(mask: &LumaData, paint: &Paint<'_>) -> Option<Made> {
    let [r, g, b, _] = match paint {
        Paint::Color(color) => color.to_rgba().to_rgba8(),
        Paint::Pattern(_) => [0, 0, 0, 255],
    };
    let dots: Vec<u8> = mask.data.iter().flat_map(|a| [r, g, b, *a]).collect();
    write(
        mask.width,
        mask.height,
        ColorType::Rgba,
        BitDepth::Eight,
        &dots,
    )
}
