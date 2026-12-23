use pdf::{Error, Limit, OpenOptions, Pdf, ReadOptions, Seek, Word};

use crate::{drawn, open};

fn words(pdf: &Pdf) -> Vec<Word> {
    pdf.words(0, &ReadOptions::default()).unwrap()
}

fn texts(words: &[Word]) -> Vec<&str> {
    words.iter().map(|w| w.text.as_str()).collect()
}

#[test]
fn words_are_read_where_they_stand() {
    // 10 mm are 28.35 points; the page is 100 by 50 mm.
    let pdf = drawn(
        "[0 0 283.46 141.73]",
        "BT /F 10 Tf 28.346 113.386 Td (Two words) Tj 0 -20 Td (Be) Tj 40 0 Td (low) Tj ET",
    );
    let words = words(&pdf);
    assert_eq!(texts(&words), ["Two", "words", "Be", "low"]);
    let two = &words[0];
    let near = |a: f64, b: f64| (a - b).abs() < 0.05;
    assert!(near(two.left, 10.0), "{two:?}");
    // The line is 10 mm below the upper edge, the letters stand 8 points above it and 2 below.
    assert!(near(two.top, 10.0 - 8.0 / 72.0 * 25.4), "{two:?}");
    assert!(near(two.height, 10.0 / 72.0 * 25.4), "{two:?}");
    assert_eq!((two.size.round(), two.turn, two.hidden), (10.0, 0.0, false));
    assert!(words[1].left > two.left + two.width);
    assert_eq!(
        pdf.text(0, &ReadOptions::default()).unwrap(),
        "Two words\nBe low"
    );
}

#[test]
fn a_word_goes_the_way_it_is_turned() {
    let pdf = drawn(
        "[0 0 200 200]",
        "BT /F 10 Tf 0 1 -1 0 100 50 Tm (up) Tj 1 0 0 1 0 0 Tm 3 Tr (seen) Tj ET",
    );
    let words = words(&pdf);
    assert_eq!(texts(&words), ["up", "seen"]);
    assert_eq!((words[0].turn.round(), words[0].hidden), (90.0, false));
    assert!(words[0].height > words[0].width);
    assert_eq!((words[1].turn, words[1].hidden), (0.0, true));
}

#[test]
fn letters_drawn_twice_are_read_once() {
    let pdf = drawn(
        "[0 0 200 200]",
        "BT /F 10 Tf 2 Tr 20 100 Td (Bold) Tj 0.3 0 Td (Bold) Tj 0 Tr 0 -30 Td [(K) 20 (ern) -900 (ed)] TJ ET",
    );
    assert_eq!(texts(&words(&pdf)), ["Bold", "Kern", "ed"]);
}

#[test]
fn letters_after_one_unknown_are_not_taken_for_others() {
    // The typeface is only named, as many invoices do; its encoding has no circle.
    let file = "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj 2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj \
        3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]/Contents 4 0 R/Resources<</Font<</F 5 0 R>>>>>>endobj \
        4 0 obj<</Length 56>>stream\nBT /F 10 Tf 20 100 Td <229758F94F705706657400205706> Tj ET\nendstream endobj \
        5 0 obj<</Type/Font/Subtype/Type0/BaseFont/STSong-Light/Encoding/UniGB-UCS2-H/DescendantFonts[<</Type/Font/Subtype/CIDFontType0 \
        /BaseFont/STSong-Light/DW 1000/CIDSystemInfo<</Registry(Adobe)/Ordering(GB1)/Supplement 0>>/FontDescriptor \
        <</Type/FontDescriptor/FontName/STSong-Light/Flags 6/FontBBox[-25 -254 1000 880]/Ascent 752/Descent -271/CapHeight 737/StemV 58/ItalicAngle 0>>>>]>>endobj \
        trailer<</Root 1 0 R>>";
    let pdf = Pdf::open(file, &OpenOptions::default()).unwrap();
    assert_eq!(texts(&words(&pdf)), ["\u{FFFD}壹佰圆整", "圆"]);
}

#[test]
fn files_of_other_programs_are_read() {
    let plain = open("plain.pdf");
    let text = plain.text(0, &ReadOptions::default()).unwrap();
    assert!(!text.contains('\u{FFFD}') && text.len() > 3, "{text}");
    // Turned pages are read as they are shown.
    let turned = open("turned.pdf");
    for (n, page) in turned.pages().iter().enumerate() {
        for word in turned.words(n, &ReadOptions::default()).unwrap() {
            assert!(
                word.left > 0.0 && word.left + word.width < page.width,
                "{word:?}"
            );
            assert!(
                word.top > 0.0 && word.top + word.height < page.height,
                "{word:?}"
            );
        }
    }
    assert_eq!(
        plain.words(9, &ReadOptions::default()).unwrap_err(),
        Error::NoPage(9)
    );
}

#[test]
fn a_page_with_too_much_on_it_is_not_read() {
    let pdf = drawn("[0 0 200 200]", "BT /F 10 Tf (Twelve letter) Tj ET");
    let options = ReadOptions {
        letters: 5,
        ..ReadOptions::default()
    };
    assert_eq!(
        pdf.words(0, &options).unwrap_err(),
        Error::TooLarge(Limit::Letters)
    );
    let options = ReadOptions {
        unpacked: 10,
        ..ReadOptions::default()
    };
    assert_eq!(
        pdf.words(0, &options).unwrap_err(),
        Error::TooLarge(Limit::Unpacked)
    );
    let bomb = Pdf::open(crate::bomb(), &OpenOptions::default()).unwrap();
    assert_eq!(
        bomb.words(0, &ReadOptions::default()).unwrap_err(),
        Error::TooLarge(Limit::Unpacked)
    );
    // Twenty million letters are not read to see that they are too many; and a state of drawing takes more room than its letter.
    let letters = format!("BT /F 1 Tf ({}) Tj ET", "a ".repeat(10_000_000));
    let states = "q ".repeat(1_000_000);
    for (content, limit) in [(letters, Limit::Letters), (states, Limit::Unpacked)] {
        let pdf = crate::drawn("[0 0 200 200]", &content);
        assert_eq!(
            pdf.words(0, &ReadOptions::default()).unwrap_err(),
            Error::TooLarge(limit)
        );
    }
}

#[test]
fn the_text_of_a_part_of_a_page_is_read() {
    let pdf = crate::drawn(
        "[0 0 200 200]",
        "BT /F 10 Tf 20 100 Td (Total: 12.50 EUR) Tj 0 -20 Td (Tax: 1.20 EUR) Tj ET",
    );
    let part = |left: f64, top: f64, width: f64, height: f64| {
        let [left, top, width, height] = [left, top, width, height].map(|n| n * 25.4 / 72.0);
        pdf::Area {
            page: 0,
            left,
            top,
            width,
            height,
        }
    };
    let own = |areas: &[pdf::Area]| pdf.text_in(areas, &ReadOptions::default()).unwrap();
    // By the widths of Helvetica the number of the first line begins at 48.9 and ends at 73.9.
    assert_eq!(own(&[part(47.0, 90.0, 28.0, 14.0)]), "12.50");
    assert_eq!(
        own(&[part(47.0, 90.0, 28.0, 14.0), part(0.0, 110.0, 200.0, 14.0)]),
        "12.50\nTax: 1.20 EUR"
    );
    assert_eq!(
        own(&[part(0.0, 0.0, 200.0, 200.0)]),
        "Total: 12.50 EUR\nTax: 1.20 EUR"
    );
    assert_eq!(own(&[part(0.0, 0.0, 10.0, 10.0)]), "");
    let error = pdf.text_in(
        &[pdf::Area {
            page: 1,
            ..part(0.0, 0.0, 1.0, 1.0)
        }],
        &ReadOptions::default(),
    );
    assert_eq!(error.unwrap_err(), pdf::Error::NoPage(1));
}

fn beside(content: &str, label: &str) -> Vec<String> {
    let pdf = drawn("[0 0 400 200]", &format!("BT /F 10 Tf {content} ET"));
    let hits = pdf.beside(0..1, Seek::Text(label), &ReadOptions::default());
    hits.unwrap().into_iter().map(|h| h.text).collect()
}

#[test]
fn what_stands_beside_a_label_is_told() {
    let near = "20 100 Td (Invoice no.: A 17 b Date: 1 May 2026        Place) Tj";
    assert_eq!(beside(near, "invoice no."), ["A 17 b"]);
    assert_eq!(beside(near, "Date:"), ["1 May 2026"]);
    // Nothing stands beside the last; and what does not begin there is no label.
    assert_eq!(beside(near, "Place"), [""; 0]);
    // The sum is far away, or behind dots; the line below is another.
    let far = "20 100 Td (Total a pagar) Tj 250 0 Td (1.093,20 EUR) Tj 100 0 Td (x) Tj -350 -12 Td (Other 5) Tj";
    assert_eq!(beside(far, "Total a pagar"), ["1.093,20 EUR"]);
    assert_eq!(beside("20 100 Td (Sum ........ 5.00) Tj", "Sum"), ["5.00"]);
    // The next label right behind an empty one is no value.
    assert_eq!(beside("20 100 Td (Name: Town: Oslo) Tj", "Name"), [""; 0]);
    // It has a place: right of the label, on its line.
    let pdf = drawn("[0 0 400 200]", &format!("BT /F 10 Tf {near} ET"));
    let hits = pdf
        .beside(0..1, Seek::Word("Date"), &ReadOptions::default())
        .unwrap();
    let words = words(&pdf);
    let first = words.iter().find(|w| w.text == "1").unwrap();
    let place = hits[0].places[0];
    assert!((place.left - first.left).abs() < 0.1 && (place.top - first.top).abs() < 0.1);
    // Over pages: one that is not there is an error.
    let error = pdf.beside(0..2, Seek::Word("Date"), &ReadOptions::default());
    assert_eq!(error, Err(Error::NoPage(1)));
    let found = pdf.find(0..1, Seek::Text("a"), &ReadOptions::default());
    assert_eq!(found.unwrap().len(), 4);
}
