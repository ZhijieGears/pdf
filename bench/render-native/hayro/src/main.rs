//! hayro-native IN OUT DPI REPS renders, with hayro 0.10.0 natively, the first four pages of each PDF file in IN
//! at DPI on white, REPS times each, the same way as the Gear's renderer (data/hayro/src/lib.rs); writes each
//! page's pixels to OUT as <file>-p<page>-<width>x<height>.rgb (RGB, 8 bits a component) and prints, per page, a
//! JSON line with the median time of a render in nanoseconds (bench/render-native/compare.py reads both).
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::peniko::ImageAlphaType;
use hayro::{PixmapSettings, RenderCache, RenderSettings, render};
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (inp, out, dpi, reps): (&str, &str, f32, usize) = (&args[1], &args[2], args[3].parse().unwrap(), args[4].parse().unwrap());
    let mut names: Vec<_> = std::fs::read_dir(inp).unwrap().map(|e| e.unwrap().path()).collect();
    names.sort();
    let scale = dpi / 72.0;
    for path in names {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let bytes = std::fs::read(&path).unwrap();
        let pdf = match Pdf::new(bytes) {
            Ok(p) => p,
            Err(_) => {
                println!("{{\"file\":\"{name}\",\"error\":\"open\"}}");
                continue;
            }
        };
        for (i, page) in pdf.pages().iter().enumerate().take(4) {
            let (w, h) = page.render_dimensions();
            if w * scale < 1.0 || h * scale < 1.0 || w * scale > 20000.0 || h * scale > 20000.0 {
                continue;
            }
            let mut times = Vec::with_capacity(reps);
            let mut last = None;
            for _ in 0..reps {
                let t = Instant::now();
                let cache = RenderCache::new();
                let pixmap = render(
                    page,
                    &cache,
                    &InterpreterSettings::default(),
                    &RenderSettings::default(),
                    &PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE },
                );
                let (pw, ph) = (pixmap.width() as u32, pixmap.height() as u32);
                let rgba = pixmap.take_rgba8(ImageAlphaType::Alpha);
                times.push(t.elapsed().as_nanos());
                last = Some((pw, ph, rgba));
            }
            times.sort();
            let (pw, ph, rgba) = last.unwrap();
            let rgb: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| p[..3].to_vec()).collect();
            std::fs::write(format!("{out}/{name}-p{}-{pw}x{ph}.rgb", i + 1), rgb).unwrap();
            println!("{{\"file\":\"{name}\",\"page\":{},\"ns\":{}}}", i + 1, times[reps / 2]);
        }
    }
}
