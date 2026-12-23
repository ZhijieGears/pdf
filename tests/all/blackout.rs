//! What is blacked out is gone from the file.

use pdf::{Area, BlackOut, BlackedOut, Error, OpenOptions, Pdf, PictureOptions, ReadOptions, Seek};

use crate::pictures::dots;
use crate::{bomb, drawn, inside, made, stream};

fn open(file: impl Into<Vec<u8>>) -> Pdf {
    Pdf::open(file, &OpenOptions::default()).unwrap()
}

fn text(pdf: &Pdf, page: usize) -> String {
    pdf.text(page, &ReadOptions::default()).unwrap()
}

fn without(pdf: &Pdf, options: &BlackOut<'_>) -> (Pdf, BlackedOut) {
    let (bytes, report) = pdf.black_out(options).unwrap();
    (open(bytes), report)
}

fn words<'a>(words: &[&'a str]) -> BlackOut<'a> {
    BlackOut {
        words: words.iter().map(|w| Seek::Text(w)).collect(),
        ..BlackOut::default()
    }
}

/// An area by its points from the upper left.
fn part(page: usize, [left, top, width, height]: [f64; 4]) -> Area {
    let mm = 25.4 / 72.0;
    Area {
        page,
        left: left * mm,
        top: top * mm,
        width: width * mm,
        height: height * mm,
    }
}

fn area(own: [f64; 4]) -> BlackOut<'static> {
    BlackOut {
        areas: vec![part(0, own)],
        color: None,
        ..BlackOut::default()
    }
}

/// What the first page of a file is drawn by.
fn content(bytes: &[u8]) -> String {
    inside(bytes).split("stream\n").last().unwrap().to_owned()
}

/// Where each letter begins, by the file itself: in points from the left.
fn begins(pdf: &Pdf, word: &str) -> f64 {
    let all = pdf.words(0, &ReadOptions::default()).unwrap();
    let found = all.iter().find(|w| w.text == word);
    found.unwrap_or_else(|| panic!("{word} in {all:?}")).left * 72.0 / 25.4
}

/// A file that has one name wherever a file can have it.
pub fn everywhere() -> String {
    let page = |content: u8, more: &str| {
        format!(
            "<</Type/Page/Parent 3 0 R/MediaBox[0 0 300 300]/Contents {content} 0 R/Resources 12 0 R{more}>>"
        )
    };
    let utf16: String = "Kowalski"
        .encode_utf16()
        .map(|u| format!("{u:04X}"))
        .collect();
    let first = "BT /F 12 Tf 20 250 Td (Paid to Jan Kowalski today) Tj 3 Tr 0 -20 Td (hidden KOWALSKI) Tj 0 Tr ET /Letterhead Do \
        /Span <</ActualText(Kowalski)>> BDC BT /F 12 Tf 20 150 Td (JK) Tj ET EMC \
        /OC /Off BDC BT /F 12 Tf 20 130 Td (layer Kowalski) Tj ET EMC BT /F 0 Tf 20 100 Td (no size Kowalski) Tj ET \
        /P <</MCID 0>> BDC BT /F 12 Tf 20 80 Td [(Ko) -20 (wal) 15 (ski)] TJ ( stays) Tj ET EMC";
    let objects = [
        "<</Type/Catalog/Pages 3 0 R/Outlines 13 0 R/Metadata 15 0 R/Names<</EmbeddedFiles<</Names[(a)16 0 R(b)29 0 R]>>\
        /JavaScript<</Names[(j)<</S/JavaScript/JS 18 0 R>>]>>/Dests<</Names[(Kowalski)[4 0 R/Fit]]>>>>/AcroForm<</Fields[22 0 R 23 0 R]/XFA 18 0 R>>\
        /StructTreeRoot 25 0 R/OCProperties<</OCGs[27 0 R]/D<</OFF[27 0 R]>>>>>>"
            .to_owned(),
        format!("<</Title<FEFF{utf16}>/Subject(Mr kowalski)/Author(Ann)>>"),
        "<</Type/Pages/Kids[4 0 R 5 0 R]/Count 2>>".to_owned(),
        page(6, "/Annots[19 0 R 20 0 R 21 0 R 22 0 R 28 0 R]/PieceInfo<</X<</Private(Kowalski)>>>>/Thumb 8 0 R"),
        page(7, "/Annots[24 0 R 23 0 R]"),
        stream("", first),
        stream("", "BT /F 12 Tf 20 250 Td (Second page) Tj ET /Letterhead Do"),
        stream("/Width 1/Height 1/BitsPerComponent 8/ColorSpace/DeviceGray", "K"),
        stream("/Subtype/Form/BBox[0 0 300 300]/PTEX.FileName(/home/kowalski/head.pdf)", "BT /F 12 Tf 20 280 Td (Kowalski & Sons Ltd) Tj ET"),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>".to_owned(),
        // Nobody draws it.
        stream("/Subtype/Form/BBox[0 0 300 300]/Resources 12 0 R", "BT /F 12 Tf 20 280 Td (draft: Kowalski) Tj ET"),
        "<</Font<</F 10 0 R>>/XObject<</Letterhead 9 0 R/Draft 11 0 R>>/Properties<</Off 27 0 R>>>>".to_owned(),
        "<</First 14 0 R/Last 14 0 R/Count 1>>".to_owned(),
        "<</Title(File of Kowalski)/Parent 13 0 R/Dest[4 0 R/Fit]>>".to_owned(),
        stream("/Type/Metadata/Subtype/XML", "<x:xmpmeta><dc:creator>Kow&#x61;lski Kowalski</dc:creator></x:xmpmeta>"),
        "<</Type/Filespec/F(letter.txt)/EF<</F 17 0 R>>>>".to_owned(),
        stream("/Type/EmbeddedFile", "Dear Mr Kowalski"),
        stream("", "app.alert('Kowalski')"),
        "<</Type/Annot/Subtype/Text/Rect[200 20 220 40]/Contents(ask Kowalski)/Popup 21 0 R/T(Ann)>>".to_owned(),
        "<</Type/Annot/Subtype/Text/Rect[230 20 250 40]/Contents(I did)/IRT 19 0 R/T(Bob)>>".to_owned(),
        "<</Type/Annot/Subtype/Popup/Rect[0 0 300 300]/Parent 19 0 R>>".to_owned(),
        "<</Type/Annot/Subtype/Widget/FT/Tx/T(name)/V(Kowalski)/Rect[200 100 280 120]/DA(/F 10 Tf)>>".to_owned(),
        "<</Type/Annot/Subtype/Widget/FT/Tx/T(town)/V(Oslo)/Rect[200 100 280 120]/DA(/F 10 Tf)>>".to_owned(),
        "<</Type/Annot/Subtype/Link/Rect[200 200 280 220]/A<</S/URI/URI(mailto:kowalski@example.com)>>>>".to_owned(),
        "<</Type/StructTreeRoot/K[26 0 R]>>".to_owned(),
        "<</Type/StructElem/S/P/P 25 0 R/Pg 4 0 R/K[0]/ActualText(K. stays)/Alt(Kowalski)>>".to_owned(),
        "<</Type/OCG/Name(Notes on Kowalski)>>".to_owned(),
        "<</Type/Annot/Subtype/Square/Rect[100 10 120 30]/Contents(fine)/T(Ann)>>".to_owned(),
        "<</Type/Filespec/F(other.txt)/EF<</F 30 0 R>>>>".to_owned(),
        stream("/Type/EmbeddedFile", "Nothing here"),
    ];
    let objects: Vec<&str> = objects.iter().map(String::as_str).collect();
    // An earlier version of an object is in it, too.
    "%PDF-1.7\n5 0 obj(old Kowalski)endobj\n".to_owned() + &made(&objects)
}

#[test]
fn a_word_is_gone_wherever_it_was() {
    let pdf = open(everywhere());
    assert!(text(&pdf, 0).contains("Paid to Jan Kowalski today"));
    let (bytes, report) = pdf.black_out(&words(&["kowalski"])).unwrap();
    let all = inside(&bytes).to_lowercase();
    let there: Vec<_> = all
        .match_indices("kowalski")
        .map(|(n, _)| &all[n.saturating_sub(60)..n + 9])
        .collect();
    assert!(there.is_empty(), "{there:?}");
    assert!(!all.contains("k\0o\0w"), "UTF-16");
    // What is told in pieces, or by codes.
    for gone in [
        "(wal)",
        "k\\141walski",
        "app.alert",
        "piece",
        "thumb",
        "xfa",
        "i did",
        "old",
    ] {
        assert!(!all.contains(gone), "{gone}");
    }
    let new = open(bytes);
    let own = text(&new, 0);
    assert_eq!(own, "Paid to Jan today\nhidden\n& Sons Ltd\nlayer\nstays");
    assert_eq!(text(&new, 1), "Second page\n& Sons Ltd\nOslo");
    let names = |pdf: &Pdf| {
        pdf.fields()
            .unwrap()
            .into_iter()
            .map(|f| f.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&new), ["town"]);
    let files: Vec<String> = new
        .attachments()
        .unwrap()
        .into_iter()
        .map(|a| a.name)
        .collect();
    assert_eq!(files, ["other.txt"]);
    assert_eq!(new.about().title, "");
    assert_eq!(report.fields, ["name"]);
    // The note, the answer to it, and the link.
    assert_eq!((report.notes, report.attachments), (3, 1));
    assert!(report.unread.is_empty());
    let pages: Vec<usize> = report.places.iter().map(|p| p.page).collect();
    assert_eq!(pages, [0, 0, 0, 0, 0, 1], "{:?}", report.places);
    // Nothing is told of what was found.
    assert!(
        !format!("{report:?} {:?}", words(&["kowalski"]))
            .to_lowercase()
            .contains("kowalski")
    );
    assert!(all.contains("(ann)") && all.contains("fine") && all.contains("oslo"));
}

#[test]
fn the_rest_of_a_line_stays_where_it_was() {
    // By steps of every kind: with spaces of its own, stretched, with moves between letters, and lines that begin anew.
    for content in [
        "BT /F 10 Tf 20 100 Td (one secret two) Tj ET",
        "BT /F 10 Tf 2 Tc 5 Tw 80 Tz 20 100 Td (one secret two) Tj ET",
        "BT /F 10 Tf 20 100 Td [(one s) 120 (ec) -150 (ret) 50 ( two)] TJ ET",
        "BT /F 10 Tf 20 100 Td (one ) Tj (secret) Tj ( two) Tj ET",
        "BT /F 1 Tf 10 0 0 10 20 100 Tm 12 TL (one ) Tj (s) Tj (e) Tj (c) Tj (r) Tj (et) Tj ( two) Tj T* (next) Tj ET",
        "BT /F 10 Tf 12 TL 20 112 Td (one secret two) ' 2 1 (secret two) \" ET",
        "BT /F 10 Tf 20 100 Td (one secret) Tj 0 -20 TD (two) Tj T* (three) Tj ET",
        "BT /F 10 Tf 0 1 -1 0 50 20 Tm (one secret two) Tj ET",
    ] {
        let pdf = drawn("[0 0 200 200]", content);
        let (new, report) = without(&pdf, &words(&["secret"]));
        let read = |pdf: &Pdf| pdf.words(0, &ReadOptions::default()).unwrap();
        let mut before = read(&pdf);
        before.retain(|w| w.text != "secret");
        let after = read(&new);
        assert_eq!(after.len(), before.len(), "{content} {after:?}");
        for (a, b) in after.iter().zip(&before) {
            let far = (a.left - b.left).abs() + (a.top - b.top).abs();
            assert!(a.text == b.text && far < 0.001, "{content} {a:?} {b:?}");
        }
        assert!(!report.places.is_empty());
    }
}

#[test]
fn nothing_tells_how_wide_each_letter_was() {
    let single =
        "(s) Tj 5 0 Td (e) Tj 5.56 0 Td (c) Tj 5 0 Td (r) Tj 3.33 0 Td (e) Tj 5.56 0 Td (t) Tj";
    let pdf = drawn(
        "[0 0 200 200]",
        &format!("BT /F 10 Tf 20 100 Td {single} 2.78 0 Td (x) Tj ET"),
    );
    let (bytes, _) = pdf.black_out(&words(&["secret"])).unwrap();
    let own = content(&bytes);
    assert!(!own.contains("3.33") && !own.contains("5.56"), "{own}");
    assert!((begins(&open(bytes), "x") - 47.23).abs() < 0.01);
}

#[test]
fn letters_that_are_partly_in_an_area_go() {
    // By the widths of Helvetica the second l begins at 34.4, W ends at 55.0.
    let pdf = drawn(
        "[0 0 200 200]",
        "BT /F 10 Tf 20 100 Td (Hello World) Tj 0 -30 Td (below) Tj ET",
    );
    let (new, report) = without(&pdf, &area([35.0, 90.0, 20.0, 15.0]));
    assert_eq!(text(&new, 0), "Hel orld\nbelow");
    assert_eq!(report.places, [part(0, [35.0, 90.0, 20.0, 15.0])]);
    // An area that touches nothing changes nothing.
    let (new, _) = without(&pdf, &area([100.0, 10.0, 20.0, 15.0]));
    assert_eq!(text(&new, 0), "Hello World\nbelow");
}

#[test]
fn lines_and_shapes_are_cut() {
    let pdf = drawn(
        "[0 0 100 100]",
        "0 50 m 100 50 l S 40 40 20 20 re f q 45 45 10 10 re 0 0 5 5 re W n 0 0 100 100 re f Q 0 0 100 100 re f",
    );
    let (bytes, _) = pdf.black_out(&area([30.0, 30.0, 40.0, 40.0])).unwrap();
    let own = content(&bytes);
    assert!(
        own.contains("0 50 m\n30 50 l\n70 50 m\n100 50 l\nS"),
        "{own}"
    );
    for gone in ["40 40 20", "45 45"] {
        assert!(!own.contains(gone), "{own}");
    }
    // What is only a ground stays whole, and so does a small shape beside.
    assert!(
        own.contains("0 0 100 100 re\nf") && own.contains("0 0 5 5 re"),
        "{own}"
    );
}

#[test]
fn a_picture_loses_what_is_in_the_area_and_no_more() {
    // Two by two dots over the whole page: black, dark, gray, light. By itself, in the content, and as a stencil.
    let own = |said: &str, data: &str, content: &str| {
        let page = "<</Type/Page/Parent 3 0 R/MediaBox[0 0 100 100]/Contents 5 0 R/Resources<</XObject<</P 6 0 R>>>>>>";
        let pages = "<</Type/Pages/Kids[4 0 R]/Count 1>>";
        let content = stream("", content);
        let picture = stream(
            &format!("/Subtype/Image/Width 2/Height 2{said}/Filter/ASCIIHexDecode"),
            data,
        );
        open(made(&[
            "<</Type/Catalog/Pages 3 0 R>>",
            "<<>>",
            pages,
            page,
            &content,
            &picture,
        ]))
    };
    let gray = "/BitsPerComponent 8/ColorSpace/DeviceGray";
    let taken = |pdf: &Pdf| {
        let all = pdf.pictures(0, &PictureOptions::default()).unwrap();
        let (_, _, each, dots) = dots(&all[0].bytes);
        dots.into_iter()
            .skip(each - 1)
            .step_by(each)
            .collect::<Vec<u8>>()
    };
    let corner = area([75.0, 75.0, 25.0, 25.0]);
    let whole = "100 0 0 100 0 0 cm /P Do";
    let pdf = own(gray, "00406080>", whole);
    let (bytes, _) = pdf.black_out(&corner).unwrap();
    assert!(!inside(&bytes).contains("00406080"));
    // One dot more than it covers goes: here all.
    assert_eq!(taken(&open(bytes)), [255; 4]);
    // Wholly in it: it is not there at all.
    let (new, _) = without(&own(gray, "00406080>", "20 0 0 20 77 3 cm /P Do"), &corner);
    assert_eq!(new.pictures(0, &PictureOptions::default()).unwrap(), []);
    // Not in it: as it was.
    let (new, _) = without(&own(gray, "00406080>", "20 0 0 20 3 3 cm /P Do"), &corner);
    assert_eq!(taken(&new), [0, 0x40, 0x60, 0x80]);
    let inline = "100 0 0 100 0 0 cm BI /W 2 /H 2 /BPC 8 /CS /G /F /AHx ID 00406080> EI";
    let (bytes, _) = own(gray, "00", inline).black_out(&corner).unwrap();
    assert!(!inside(&bytes).contains("406080"));
    let (bytes, _) = own("/ImageMask true/BitsPerComponent 1", "0000>", whole)
        .black_out(&corner)
        .unwrap();
    assert_eq!(taken(&open(bytes)), [0; 4]);
}

#[test]
fn a_note_and_a_field_in_an_area_go() {
    let pdf = open(everywhere());
    let own = |page: usize, place: [f64; 4]| BlackOut {
        areas: vec![part(page, place)],
        ..BlackOut::default()
    };
    let (new, report) = without(&pdf, &own(0, [205.0, 185.0, 5.0, 5.0]));
    assert_eq!((report.fields, report.notes), (vec!["name".to_owned()], 0));
    assert_eq!(new.fields().unwrap().len(), 1);
    let (_, report) = without(&pdf, &own(1, [205.0, 85.0, 5.0, 5.0]));
    assert_eq!((report.fields.len(), report.notes), (0, 1));
    // The letterhead stays on the other page.
    let (new, _) = without(&pdf, &own(1, [0.0, 5.0, 300.0, 20.0]));
    assert!(text(&new, 0).contains("Kowalski & Sons") && !text(&new, 1).contains("Sons"));
}

#[test]
fn words_are_found_by_a_function_and_once_more_where_they_went() {
    let pdf = drawn(
        "[0 0 400 200]",
        "BT /F 10 Tf 20 100 Td (IBAN DE12 3456 and GB99 1234, abab) Tj ET",
    );
    let ibans = |text: &str| {
        let starts = text
            .match_indices(|c: char| c.is_ascii_digit())
            .map(|(n, _)| n);
        starts.map(|n| n..n + 1).collect()
    };
    let options = BlackOut {
        words: vec![Seek::Any(&ibans)],
        ..BlackOut::default()
    };
    assert_eq!(text(&without(&pdf, &options).0, 0), "IBAN DE and GB , abab");
    let options = BlackOut {
        words: vec![Seek::Word("ab"), Seek::Word("iban")],
        ..BlackOut::default()
    };
    let (new, report) = without(&pdf, &options);
    assert_eq!(
        (text(&new, 0).as_str(), report.places.len()),
        ("DE12 3456 and GB99 1234, abab", 1)
    );
    let hits = pdf
        .find(0..1, Seek::Text("3456 AND"), &ReadOptions::default())
        .unwrap();
    assert_eq!(hits[0].text, "3456 and");
    assert_eq!(hits[0].places.len(), 1);
}

#[test]
fn what_cannot_be_done_is_said() {
    let pdf = drawn("[0 0 200 200]", "BT /F 10 Tf 20 100 Td (one) Tj ET");
    let beyond = BlackOut {
        areas: vec![part(1, [0.0, 0.0, 1.0, 1.0])],
        ..BlackOut::default()
    };
    assert_eq!(pdf.black_out(&beyond).unwrap_err(), Error::NoPage(1));
    for bad in [[0.0, 0.0, 0.0, 1.0], [f64::NAN, 0.0, 1.0, 1.0]] {
        assert_eq!(pdf.black_out(&area(bad)).unwrap_err(), Error::BadSize);
    }
    let error = open(bomb()).black_out(&words(&["x"])).unwrap_err();
    assert_eq!(error.code(), "too_large");
}

/// A page of 400 by 400 points with a picture of 300 by 300 dots in a box, and some words.
pub fn scan(at: &str) -> Pdf {
    with_scan(at, "")
}

fn with_scan(at: &str, more: &str) -> Pdf {
    let [left, low, wide, high] = at.split(' ').collect::<Vec<_>>()[..] else {
        panic!("{at}")
    };
    let page = format!(
        "q {wide} 0 0 {high} {left} {low} cm /I Do Q BT /F 10 Tf 20 380 Td (Kowalski) Tj ET {more}"
    );
    let objects = [
        "<</Type/Catalog/Pages 3 0 R>>",
        "<<>>",
        "<</Type/Pages/Kids[4 0 R]/Count 1>>",
        "<</Type/Page/Parent 3 0 R/MediaBox[0 0 400 400]/Contents 5 0 R/Resources<</Font<</F 7 0 R>>/XObject<</I 6 0 R>>>>>>",
        &stream("", &page),
        &stream(
            "/Subtype/Image/Width 300/Height 300/BitsPerComponent 1/ColorSpace/DeviceGray",
            &"U".repeat(38 * 300),
        ),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>",
    ];
    open(made(&objects))
}

#[test]
fn a_page_with_a_scan_is_refused_until_somebody_looked_at_it() {
    let name = words(&["kowalski"]);
    let whole = scan("0 0 400 400");
    let error = whole.black_out(&name).unwrap_err();
    assert_eq!(
        (error.code(), error.to_string()),
        ("unread", "unread: 0".to_owned())
    );
    assert_eq!(whole.unread(&ReadOptions::default()).unwrap(), [0]);
    // Somebody looked: there was nothing, or he gave an area for it.
    let looked = BlackOut {
        looked_at: vec![0],
        ..name.clone()
    };
    let (made, report) = without(&whole, &looked);
    assert_eq!((text(&made, 0).as_str(), report.unread), ("", vec![0]));
    let covered = BlackOut {
        areas: vec![part(0, [0.0, 0.0, 400.0, 400.0])],
        ..name.clone()
    };
    assert_eq!(without(&whole, &covered).1.unread, [0_usize; 0]);
    // An area alone asks for no words: nothing was looked for.
    assert_eq!(
        without(&whole, &area([10.0, 10.0, 50.0, 50.0])).1.unread,
        [0_usize; 0]
    );
    // A logo is no scan, and neither is a picture that somebody read.
    let told = "BT 3 Tr /F 10 Tf 50 200 Td (Invoice of Example Ltd) Tj ET";
    for pdf in [scan("20 300 57 57"), with_scan("0 0 400 370", told)] {
        assert_eq!(pdf.unread(&ReadOptions::default()).unwrap(), [0_usize; 0]);
        assert_eq!(without(&pdf, &name).1.places.len(), 1);
    }
}

#[test]
fn letters_drawn_as_shapes_are_told() {
    // Bent shapes: of all sizes, as letters are, or of one, as the dots of a chart.
    let shapes = |sizes: usize| {
        let one = |n: usize| {
            let (x, y) = (20 + n % 30 * 12, 300 - n / 30 * 14);
            let (wide, high) = (3 + n % sizes % 5, 4 + n % sizes / 5);
            format!(
                "{x} {y} m {x} {} {} {} {} {y} c f\n",
                y + high,
                x + wide,
                y + high,
                x + wide
            )
        };
        drawn("[0 0 400 400]", &(0..90).map(one).collect::<String>())
    };
    assert_eq!(shapes(25).unread(&ReadOptions::default()).unwrap(), [0]);
    assert_eq!(
        shapes(1).unread(&ReadOptions::default()).unwrap(),
        [0_usize; 0]
    );
}
