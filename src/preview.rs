//! Draws pages as pictures.

use std::sync::Arc;

use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{RenderCache, RenderSettings};
use hayro_interpret::InterpreterSettings;
use hayro_interpret::font::FontQuery;

use crate::build::{Builder, SaveOptions};
use crate::check::{Most, check};
use crate::error::{Error, Limit};
use crate::letters::encoding;
use crate::pdf::{Pdf, Size};
#[cfg(feature = "typefaces")]
use crate::typeface::Typefaces;

/// How to draw a page.
#[derive(Clone, PartialEq, Eq)]
pub struct PreviewOptions {
    /// Dots an inch: 96 for a screen, 200 to read the text on it by machine.
    pub dpi: u32,
    /// A typeface for Chinese, Japanese and Korean that the file only names and does not hold: a file of TTF, OTF, TTC or OTC. Without one such text is left out. With feature `typefaces` also for values of fields that nobody has drawn yet; without one those are boxes.
    pub font: Option<Arc<Vec<u8>>>,
    /// Dots at most, of the picture and of each one on the page.
    pub dots: u64,
    /// Bytes at most of what is unpacked for the page. What is used many times counts each time, a picture with a byte for each dot.
    pub unpacked: u64,
}

impl std::fmt::Debug for PreviewOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewOptions")
            .field("dpi", &self.dpi)
            .field("font", &self.font.as_ref().map(|f| Size(f.len())))
            .field("dots", &self.dots)
            .field("unpacked", &self.unpacked)
            .finish()
    }
}

impl Default for PreviewOptions {
    fn default() -> Self {
        Self {
            dpi: 96,
            font: None,
            dots: 50_000_000,
            unpacked: 256 << 20,
        }
    }
}

impl Pdf {
    /// Draws a page, by its number from 0, as a PNG.
    pub fn preview(&self, page: usize, options: &PreviewOptions) -> Result<Vec<u8>, Error> {
        let mut one = Builder::new();
        one.for_screen = true;
        #[cfg(feature = "typefaces")]
        if let Some(font) = &options.font
            && let Ok(typefaces) = Typefaces::shared([font.clone()])
        {
            one.typefaces(&typefaces);
        }
        one.add_page(self, page)?;
        // A file with this page alone, no longer locked: what draws it finds nothing else.
        let bytes = one.save(&SaveOptions::default())?;
        let most = Most {
            dots: Some(options.dots),
            unpacked: options.unpacked,
            letters: usize::MAX,
        };
        check(&bytes, most)?;
        let size = self.pages().get(page).ok_or(Error::NoPage(page))?;
        let scale = options.dpi as f32 / 72.0;
        let dots = |mm: f64| mm / 25.4 * f64::from(options.dpi);
        let (width, height) = (dots(size.width), dots(size.height));
        if width < 1.0 || height < 1.0 {
            return Err(Error::BadSize);
        }
        let side = f64::from(u16::MAX);
        if width * height > options.dots as f64 || width >= side || height >= side {
            return Err(Error::TooLarge(Limit::Dots));
        }
        let pdf = hayro_interpret::hayro_syntax::Pdf::new(bytes).map_err(|_| Error::Damaged)?;
        let page = pdf.pages().first().ok_or(Error::Damaged)?;
        // What a page is measured in may be another than a point.
        let (own, _) = page.render_dimensions();
        let scale = if own > 0.0 {
            (width as f32 + 0.01) / own
        } else {
            scale
        };
        let font = options.font.clone();
        let settings = InterpreterSettings {
            font_resolver: Arc::new(move |query| match query {
                FontQuery::Standard(font) => Some(font.get_font_data()),
                FontQuery::Fallback(font_asked) => {
                    if font_asked.character_collection.is_some()
                        && let Some(font) = &font
                    {
                        return Some((font.clone(), 0));
                    }
                    Some(font_asked.pick_standard_font().get_font_data())
                }
            }),
            cmap_resolver: Arc::new(encoding),
            ..InterpreterSettings::default()
        };
        let drawn = hayro::render(
            page,
            &RenderCache::new(),
            &settings,
            &RenderSettings {
                x_scale: scale,
                y_scale: scale,
                bg_color: WHITE,
                ..RenderSettings::default()
            },
        );
        let (width, height) = (u32::from(drawn.width()), u32::from(drawn.height()));
        // On white paper nothing shines through.
        let colors: Vec<u8> = drawn
            .data()
            .iter()
            .flat_map(|dot| [dot.r, dot.g, dot.b])
            .collect();
        let mut out = Vec::new();
        let mut writer = png::Encoder::new(&mut out, width, height);
        writer.set_color(png::ColorType::Rgb);
        writer.set_depth(png::BitDepth::Eight);
        writer.set_compression(png::Compression::Fast);
        let metre = (f64::from(options.dpi) / 0.0254).round() as u32;
        writer.set_pixel_dims(Some(png::PixelDimensions {
            xppu: metre,
            yppu: metre,
            unit: png::Unit::Meter,
        }));
        let written = writer.write_header().and_then(|mut w| {
            w.write_image_data(&colors)?;
            w.finish()
        });
        written.map_err(|_| Error::BadSize)?;
        Ok(out)
    }
}
