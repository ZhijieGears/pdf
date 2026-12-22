use pdf::{Builder, Error, Limit, OpenOptions, Pdf, Picture, Place, PreviewOptions, Stamp};

use crate::{again, bytes, open};

fn dots(png: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .unwrap();
    let mut out = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut out).unwrap();
    (info.width, info.height, out)
}

#[test]
fn a_page_is_drawn_as_people_see_it() {
    let turned = open("turned.pdf");
    let options = PreviewOptions {
        dpi: 72,
        ..PreviewOptions::default()
    };
    let (width, height, colors) = dots(&turned.preview(1, &options).unwrap());
    assert_eq!((width, height), (842, 595));
    assert!(colors.iter().any(|b| *b < 50));
    assert_eq!(turned.preview(5, &options).unwrap_err(), Error::NoPage(5));
}

#[test]
fn a_photo_on_a_page_stands_upright() {
    let photo = Picture::open(&bytes("held.jpg")).unwrap();
    let mut builder = Builder::new();
    builder.add_blank(25.4, 50.8).unwrap();
    let whole = Place {
        width: Some(25.4),
        ..Place::default()
    };
    builder.stamp(0, Stamp::Picture(&photo), &whole).unwrap();
    let options = PreviewOptions {
        dpi: 72,
        ..PreviewOptions::default()
    };
    let (width, _, colors) = dots(&again(&builder).preview(0, &options).unwrap());
    let at = |x: usize, y: usize| {
        let n = (y * width as usize + x) * 3;
        (colors[n] > 150, colors[n + 2] > 150)
    };
    // What lay left when it was taken, blue, is above when it is held right.
    assert_eq!((at(36, 20), at(36, 124)), ((false, true), (true, false)));
}

#[test]
fn a_picture_too_large_is_not_drawn() {
    let plain = open("plain.pdf");
    let options = PreviewOptions {
        dpi: 5000,
        ..PreviewOptions::default()
    };
    assert_eq!(
        plain.preview(0, &options).unwrap_err(),
        Error::TooLarge(Limit::Dots)
    );
    let bomb = "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj 2 0 obj<</Type/Pages/Kids[3 0 R]>>endobj \
        3 0 obj<</Type/Page/MediaBox[0 0 72 72]/Contents 4 0 R/Resources<</XObject<</A 5 0 R>>>>>>endobj \
        4 0 obj<</Length 5>>stream\n/A Do\nendstream endobj \
        5 0 obj<</Subtype/Image/Width 65000/Height 65000/BitsPerComponent 8/ColorSpace/DeviceRGB/Length 1>>stream\n1\nendstream endobj \
        trailer<</Root 1 0 R>>";
    let pdf = Pdf::open(bomb, &OpenOptions::default()).unwrap();
    let error = pdf.preview(0, &PreviewOptions::default()).unwrap_err();
    assert_eq!(error, Error::TooLarge(Limit::Dots));
    let options = PreviewOptions {
        unpacked: 10,
        ..PreviewOptions::default()
    };
    assert_eq!(
        plain.preview(0, &options).unwrap_err(),
        Error::TooLarge(Limit::Unpacked)
    );
}

#[test]
fn a_page_that_never_ends_is_not_drawn() {
    let bomb = Pdf::open(crate::bomb(), &OpenOptions::default()).unwrap();
    assert_eq!(
        bomb.preview(0, &PreviewOptions::default()).unwrap_err(),
        Error::TooLarge(Limit::Unpacked)
    );
    // It may be longer than most, as long as it ends.
    assert!(
        drawn_often(20)
            .preview(0, &PreviewOptions::default())
            .is_ok()
    );
}

/// The same picture many times.
fn drawn_often(times: usize) -> Pdf {
    let mark = Picture::open(&bytes("stamp.png")).unwrap();
    let mut builder = Builder::new();
    builder.add_blank(50.0, 50.0).unwrap();
    for _ in 0..times {
        builder
            .stamp(0, Stamp::Picture(&mark), &Place::default())
            .unwrap();
    }
    again(&builder)
}
