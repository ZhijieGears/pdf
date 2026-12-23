//! Words over scanned pages that nobody sees.

use pdf::{Area, Builder, Error, Picture, Place, ReadOptions, ScannedWord, Seek, Stamp};

use crate::{again, bytes, open};

fn word(text: &str, page: usize, [left, top, width, height]: [f64; 4]) -> ScannedWord {
    ScannedWord {
        text: text.into(),
        area: Area {
            page,
            left,
            top,
            width,
            height,
        },
        turn: 0.0,
    }
}

#[test]
fn what_was_recognised_is_found_where_it_stands() {
    let picture = Picture::open(&bytes("stamp.png")).unwrap();
    let mut builder = Builder::new();
    builder.add_blank(100.0, 150.0).unwrap();
    builder
        .stamp(0, Stamp::Picture(&picture), &Place::default())
        .unwrap();
    let mut upwards = word("upwards", 0, [80.0, 50.0, 5.0, 30.0]);
    upwards.turn = 90.0;
    // A box around a word of 40 by 4 mm that is turned by three degrees.
    let (sin, cos) = 3_f64.to_radians().sin_cos();
    let mut askew = word(
        "askew",
        0,
        [10.0, 90.0, 40.0 * cos + 4.0 * sin, 40.0 * sin + 4.0 * cos],
    );
    askew.turn = 3.0;
    let all = vec![
        word("Größe", 0, [10.0, 10.0, 20.0, 5.0]),
        word("尺寸表", 0, [35.0, 10.0, 20.0, 5.0]),
        word("שלום", 0, [60.0, 10.0, 20.0, 5.0]),
        word("wide", 0, [10.0, 20.0, 60.0, 4.0]),
        word("𠀋", 0, [10.0, 30.0, 4.0, 4.0]),
        upwards,
        askew,
    ];
    builder.scanned(all.clone()).unwrap();
    let made = again(&builder);
    let read = made.words(0, &ReadOptions::default()).unwrap();
    assert_eq!(read.len(), all.len(), "{read:?}");
    for (own, read) in all.iter().zip(&read) {
        let is_hebrew = own.text == "שלום";
        let text: String = if is_hebrew {
            own.text.chars().rev().collect()
        } else {
            own.text.clone()
        };
        assert_eq!(read.text, text);
        let far = [
            own.area.left - read.left,
            own.area.top - read.top,
            own.area.width - read.width,
            own.area.height - read.height,
        ];
        assert!(far.iter().all(|n| n.abs() < 0.01), "{own:?} {read:?}");
        assert!(
            read.hidden && (read.turn - own.turn).abs() < 0.01,
            "{read:?}"
        );
        let hits = made
            .find(0..1, Seek::Word(&own.text), &ReadOptions::default())
            .unwrap();
        assert_eq!(hits.len(), 1, "{own:?}");
    }
    // A part of a word is about where one would look for it.
    let hits = made
        .find(0..1, Seek::Text("寸"), &ReadOptions::default())
        .unwrap();
    let place = hits[0].places[0];
    assert!((place.left - 41.667).abs() < 0.01 && (place.width - 6.667).abs() < 0.01);
}

#[test]
fn words_stand_right_on_turned_pages() {
    let turned = open("turned.pdf");
    let mut builder = Builder::edit(&turned);
    let place = [20.0, 30.0, 25.0, 6.0];
    for page in 0..4 {
        builder
            .scanned(vec![word("recognised", page, place)])
            .unwrap();
    }
    let made = again(&builder);
    for page in 0..4 {
        let words = made.words(page, &ReadOptions::default()).unwrap();
        let own = words.iter().find(|w| w.text == "recognised").unwrap();
        let far = [
            own.left - 20.0,
            own.top - 30.0,
            own.width - 25.0,
            own.height - 6.0,
        ];
        assert!(
            far.iter().all(|n| n.abs() < 0.01) && own.turn == 0.0,
            "{page} {own:?}"
        );
        // What was there is still there.
        let before = turned.words(page, &ReadOptions::default()).unwrap();
        assert_eq!(words.len(), before.len() + 1);
    }
}

#[test]
fn words_without_a_place_are_errors() {
    let mut builder = Builder::new();
    builder.add_blank(100.0, 150.0).unwrap();
    let fine = word("a", 0, [1.0, 1.0, 5.0, 5.0]);
    let error = builder
        .scanned(vec![fine.clone(), word("a", 1, [1.0; 4])])
        .unwrap_err();
    assert_eq!(error, Error::NoPage(1));
    let mut slanted = fine.clone();
    slanted.turn = 45.0;
    for bad in [
        word("a", 0, [1.0, 1.0, 0.0, 5.0]),
        word("a", 0, [f64::NAN, 1.0, 5.0, 5.0]),
        slanted,
    ] {
        assert_eq!(builder.scanned(vec![bad]).unwrap_err(), Error::BadSize);
    }
    // One wrong word, and none is put on.
    assert_eq!(
        again(&builder).text(0, &ReadOptions::default()).unwrap(),
        ""
    );
    // Nothing to write is nothing.
    builder
        .scanned(vec![
            word("", 0, [1.0, 1.0, 5.0, 5.0]),
            word("\n", 0, [1.0, 1.0, 5.0, 5.0]),
        ])
        .unwrap();
    assert_eq!(
        again(&builder).text(0, &ReadOptions::default()).unwrap(),
        ""
    );
}
