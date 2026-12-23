//! Pictures out of pages, and files made smaller.

use pdf::{
    Anchor, Area, Builder, Error, Limit, OpenOptions, Pdf, Picture, PictureOptions, PictureSize,
    Place, PlacedPicture, ShrinkOptions, Stamp,
};

use crate::{again, bytes, save, sizes};

fn taken(pdf: &Pdf, page: usize) -> Vec<PlacedPicture> {
    pdf.pictures(page, &PictureOptions::default()).unwrap()
}

/// A page of 100 by 100 points with a picture on it, that is said by the first and drawn by the second.
fn page(picture: &str, content: &str) -> Pdf {
    let file = format!(
        "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj 2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj \
        3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 100 100]/Contents 4 0 R/Resources<</XObject<</P 5 0 R>>>>>>endobj \
        4 0 obj<</Length {}>>stream\n{content}\nendstream endobj 5 0 obj<</Subtype/Image{picture}\nendstream endobj trailer<</Root 1 0 R>>",
        content.len()
    );
    Pdf::open(file, &OpenOptions::default()).unwrap()
}

/// Width, height, how many numbers each dot has, and those.
pub fn dots(png: &[u8]) -> (u32, u32, usize, Vec<u8>) {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().unwrap();
    let mut out = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut out).unwrap();
    out.truncate(frame.buffer_size());
    let each = out.len() / (frame.width * frame.height) as usize;
    (frame.width, frame.height, each, out)
}

/// A photo of 600 by 400 dots without any two alike beside each other, as a PNG.
fn photo() -> Picture {
    let mut out = Vec::new();
    let mut writer = png::Encoder::new(&mut out, 600, 400);
    writer.set_color(png::ColorType::Rgb);
    let dot = |x: f64, y: f64| {
        let grain = ((x * 12.9898 + y * 78.233).sin() * 43_758.545).fract() * 9.0;
        [
            x / 3.0 + grain,
            y / 2.0 + grain,
            128.0 + 90.0 * (x / 40.0).sin() * (y / 30.0).cos(),
        ]
        .map(|n| n as u8)
    };
    let dots: Vec<u8> = (0..400)
        .flat_map(|y| (0..600).flat_map(move |x| dot(x.into(), y.into())))
        .collect();
    let mut writer = writer.write_header().unwrap();
    writer.write_image_data(&dots).unwrap();
    writer.finish().unwrap();
    Picture::open(&out).unwrap()
}

fn with_photo(photo: &Picture) -> Vec<u8> {
    let mut builder = Builder::new();
    builder.add_blank(210.0, 297.0).unwrap();
    let place = Place {
        anchor: Anchor::TopLeft,
        x: 10.0,
        y: 20.0,
        width: Some(60.0),
        ..Place::default()
    };
    builder.stamp(0, Stamp::Picture(photo), &place).unwrap();
    save(&builder)
}

#[test]
fn a_jpeg_comes_out_as_it_went_in() {
    let own = bytes("held.jpg");
    // Without what the camera says of how it was held.
    let from = own.windows(4).position(|w| w == b"Exif").unwrap() - 4;
    let long = usize::from(own[from + 2]) << 8 | usize::from(own[from + 3]);
    let own = [&own[..from], &own[from + 2 + long..]].concat();
    let photo = Picture::open(&own).unwrap();
    let mut builder = Builder::new();
    builder.add_blank(100.0, 100.0).unwrap();
    let place = Place {
        anchor: Anchor::TopLeft,
        x: 10.0,
        y: 20.0,
        width: Some(40.0),
        ..Place::default()
    };
    builder.stamp(0, Stamp::Picture(&photo), &place).unwrap();
    let found = &taken(&again(&builder), 0)[0];
    assert_eq!(
        (found.media_type, found.width, found.height),
        ("image/jpeg", 40, 20)
    );
    assert_eq!(found.bytes, own);
    let Area {
        left,
        top,
        width,
        height,
        ..
    } = found.place;
    assert_eq!(
        [left, top, width, height].map(|n| (n * 100.0).round()),
        [1000.0, 2000.0, 4000.0, 2000.0]
    );
    assert_eq!((found.turn, found.mirrored), (0.0, false));
}

#[test]
fn what_shines_through_does_so_in_the_png() {
    let stamp = Picture::open(&bytes("stamp.png")).unwrap();
    let mut builder = Builder::new();
    builder.add_blank(100.0, 100.0).unwrap();
    builder
        .stamp(0, Stamp::Picture(&stamp), &Place::default())
        .unwrap();
    let found = &taken(&again(&builder), 0)[0];
    assert_eq!(found.media_type, "image/png");
    assert_eq!(dots(&found.bytes), dots(&bytes("stamp.png")));
}

#[test]
fn faxes_and_stencils_are_read() {
    // Drawn with Pillow: 24 by 8 dots, black from 4 to 11 and from 2 to 5, packed as Group 4.
    let fax = "/Width 24/Height 8/BitsPerComponent 1/Filter[/ASCIIHexDecode/CCITTFaxDecode]/DecodeParms[null<</K -1/BlackIs1 true/Columns 24/Rows 8>>]/Length 23";
    let hex = "26a05f973fffc780080080>";
    let black = |x: usize, y: usize| (4..=11).contains(&x) && (2..=5).contains(&y);
    let pdf = page(
        &format!("{fax}/ColorSpace/DeviceGray>>stream\n{hex}"),
        "48 0 0 16 10 10 cm /P Do",
    );
    let found = &taken(&pdf, 0)[0];
    let (width, height, each, own) = dots(&found.bytes);
    assert_eq!((width, height, each), (24, 8, 1));
    for (n, dot) in own.iter().enumerate() {
        assert_eq!(*dot == 0, black(n % 24, n / 24), "{n}");
    }
    // As a stencil it is painted red, and nothing where it is white.
    let pdf = page(
        &format!("{fax}/ImageMask true>>stream\n{hex}"),
        "1 0 0 rg 0 48 -16 0 50 10 cm /P Do",
    );
    let found = &taken(&pdf, 0)[0];
    let (_, _, each, own) = dots(&found.bytes);
    assert_eq!((each, found.turn), (4, 90.0));
    for (n, dot) in own.chunks(4).enumerate() {
        assert_eq!(dot[3] == 255, black(n % 24, n / 24), "{n}");
        assert_eq!(dot[..3], [255, 0, 0]);
    }
}

#[test]
fn a_picture_can_be_mirrored_and_off_the_page() {
    let gray = "/Width 2/Height 1/ColorSpace/DeviceGray/BitsPerComponent 8/Filter/ASCIIHexDecode/Length 5>>stream\n10F0>";
    let found = taken(
        &page(
            gray,
            "q -20 0 0 10 90 80 cm /P Do Q q 20 0 0 10 200 200 cm /P Do Q",
        ),
        0,
    );
    assert_eq!(found.len(), 1);
    assert!(found[0].mirrored);
    // From 70 to 90 points, and 10 down from the upper edge.
    assert_eq!((found[0].place.left * 72.0 / 25.4).round(), 70.0);
    assert_eq!((found[0].place.top * 72.0 / 25.4).round(), 10.0);
    assert_eq!(dots(&found[0].bytes), (2, 1, 1, vec![0x10, 0xF0]));
}

#[test]
fn too_much_of_pictures_is_an_error() {
    let pdf = Pdf::open(with_photo(&photo()), &OpenOptions::default()).unwrap();
    let options = PictureOptions {
        dots: 1000,
        ..PictureOptions::default()
    };
    assert_eq!(pdf.pictures(0, &options), Err(Error::TooLarge(Limit::Dots)));
    assert_eq!(pdf.pictures(1, &options), Err(Error::NoPage(1)));
}

#[test]
fn a_file_gets_smaller_without_losing_anything() {
    let file = Pdf::open(with_photo(&photo()), &OpenOptions::default()).unwrap();
    let before = dots(&taken(&file, 0)[0].bytes);
    let (out, done) = file.shrink(&ShrinkOptions::default()).unwrap();
    assert_eq!((done.after, done.pictures), (out.len(), 0));
    assert!(done.after < done.before, "{done:?}");
    let small = Pdf::open(out, &OpenOptions::default()).unwrap();
    assert_eq!(dots(&taken(&small, 0)[0].bytes), before);

    // Smaller than small it does not get: then it is the same file.
    let (once, _) = small.shrink(&ShrinkOptions::default()).unwrap();
    let small = Pdf::open(once.clone(), &OpenOptions::default()).unwrap();
    let (twice, done) = small.shrink(&ShrinkOptions::default()).unwrap();
    assert_eq!((once == twice, done.before), (true, done.after));
}

#[test]
fn pictures_come_down_to_what_is_seen_of_them() {
    let file = with_photo(&photo());
    let whole = Pdf::open(file.clone(), &OpenOptions::default()).unwrap();
    let options = ShrinkOptions {
        pictures: Some(PictureSize {
            dpi: 127.0,
            quality: 90,
        }),
        ..ShrinkOptions::default()
    };
    let (out, done) = whole.shrink(&options).unwrap();
    assert_eq!(done.pictures, 1);
    assert!(out.len() * 5 < file.len(), "{done:?}");
    // 60 mm are 300 dots at 127 an inch.
    let small = Pdf::open(out, &OpenOptions::default()).unwrap();
    let found = &taken(&small, 0)[0];
    assert_eq!(
        (found.width, found.height, found.media_type),
        (300, 200, "image/jpeg")
    );
    assert!((found.place.width - 60.0).abs() < 0.01);
    // Each dot is about what the four in its place were.
    #[cfg(feature = "preview")]
    {
        let near = small
            .preview(
                0,
                &pdf::PreviewOptions {
                    dpi: 127,
                    ..Default::default()
                },
            )
            .unwrap();
        let (width, _, _, seen) = dots(&near);
        let old = dots(&taken(&whole, 0)[0].bytes).3;
        let mut off = 0.0;
        for (x, y) in (10..290)
            .step_by(7)
            .flat_map(|x| (10..190).step_by(7).map(move |y| (x, y)))
        {
            // 10 and 20 mm from the corner.
            let at = ((y + 100) * width as usize + x + 50) * 3;
            for color in 0..3 {
                let sum: u32 = [0, 1, 600, 601]
                    .iter()
                    .map(|k| u32::from(old[(y * 1200 + x * 2 + k) * 3 + color]))
                    .sum();
                off += (f64::from(sum) / 4.0 - f64::from(seen[at + color])).abs();
            }
        }
        let count = 280_usize.div_ceil(7) * 180_usize.div_ceil(7) * 3;
        assert!(off / (count as f64) < 6.0, "{}", off / count as f64);
    }
    let bad = ShrinkOptions {
        pictures: Some(PictureSize {
            dpi: f64::NAN,
            quality: 75,
        }),
        ..options
    };
    assert_eq!(whole.shrink(&bad), Err(Error::BadSize));
}

#[test]
fn a_signed_file_is_made_smaller_only_if_said() {
    let signed =
        "/FT/Sig/T(sign)/V<</Type/Sig/Filter/Adobe.PPKLite/ByteRange[0 1 2 3]/Contents<00>>>";
    let pdf = crate::form::fields(&[signed]);
    assert_eq!(pdf.shrink(&ShrinkOptions::default()), Err(Error::Signed));
    let anyway = ShrinkOptions {
        signed: true,
        ..ShrinkOptions::default()
    };
    assert!(pdf.shrink(&anyway).is_ok());
}

#[test]
fn a_locked_file_comes_out_open() {
    let locked = crate::with("aes-256.pdf", "ü").unwrap();
    let (out, _) = locked.shrink(&ShrinkOptions::default()).unwrap();
    let plain = Pdf::open(out, &OpenOptions::default()).unwrap();
    assert_eq!((plain.rights(), sizes(&plain)), (None, sizes(&locked)));
}
