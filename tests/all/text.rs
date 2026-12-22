use pdf::{Error, Limit, OpenOptions, Pdf, TextOptions, Word};

use crate::{drawn, open};

fn words(pdf: &Pdf) -> Vec<Word> {
    pdf.words(0, &TextOptions::default()).unwrap()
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
        pdf.text(0, &TextOptions::default()).unwrap(),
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
    let text = plain.text(0, &TextOptions::default()).unwrap();
    assert!(!text.contains('\u{FFFD}') && text.len() > 3, "{text}");
    // Turned pages are read as they are shown.
    let turned = open("turned.pdf");
    for (n, page) in turned.pages().iter().enumerate() {
        for word in turned.words(n, &TextOptions::default()).unwrap() {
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
        plain.words(9, &TextOptions::default()).unwrap_err(),
        Error::NoPage(9)
    );
}

#[test]
fn a_page_with_too_much_on_it_is_not_read() {
    let pdf = drawn("[0 0 200 200]", "BT /F 10 Tf (Twelve letter) Tj ET");
    let options = TextOptions {
        letters: 5,
        ..TextOptions::default()
    };
    assert_eq!(
        pdf.words(0, &options).unwrap_err(),
        Error::TooLarge(Limit::Letters)
    );
    let options = TextOptions {
        unpacked: 10,
        ..TextOptions::default()
    };
    assert_eq!(
        pdf.words(0, &options).unwrap_err(),
        Error::TooLarge(Limit::Unpacked)
    );
    let bomb = Pdf::open(crate::bomb(), &OpenOptions::default()).unwrap();
    assert_eq!(
        bomb.words(0, &TextOptions::default()).unwrap_err(),
        Error::TooLarge(Limit::Unpacked)
    );
}
