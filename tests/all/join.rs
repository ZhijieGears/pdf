use pdf::{
    About, Anchor, Builder, Error, OpenOptions, Password, Pdf, Picture, Place, Rights, SaveOptions,
    Stamp,
};

use crate::{again, bytes, inside, open, save, sizes};

#[test]
fn files_are_joined_in_order() {
    let (plain, label) = (open("plain.pdf"), open("label.pdf"));
    let mut builder = Builder::new();
    builder.add(&label).add(&plain).add(&label);
    let made = again(&builder);
    let a4 = (210, 297);
    let label = (100, 150);
    assert_eq!(sizes(&made), [label, a4, a4, a4, a4, a4, label]);
    assert_eq!(builder.pages(), made.pages());
}

#[test]
fn the_same_page_twice_costs_nothing_more() {
    let plain = open("plain.pdf");
    let size = |times: usize| {
        let mut builder = Builder::new();
        for _ in 0..times {
            builder.add_page(&plain, 0).unwrap();
        }
        save(&builder).len()
    };
    assert!(size(100) < size(1) + 100 * 40, "{} {}", size(1), size(100));
}

#[test]
fn equal_things_of_different_files_are_there_once() {
    // Five files of the same picture.
    let photo = Picture::open(&bytes("held.jpg")).unwrap();
    let mut one = Builder::new();
    one.add_blank(50.0, 50.0).unwrap();
    one.stamp(0, Stamp::Picture(&photo), &Place::default())
        .unwrap();
    let files: Vec<Pdf> = (0..5).map(|_| again(&one)).collect();
    let mut all = Builder::new();
    files.iter().for_each(|f| {
        all.add(f);
    });
    let made = save(&all);
    assert_eq!(memchr::memmem::find_iter(&made, b"DCTDecode").count(), 1);
}

#[test]
fn pages_are_taken_out_turned_and_removed() {
    let (plain, label) = (open("plain.pdf"), open("label.pdf"));
    let mut builder = Builder::new();
    builder
        .add_page(&label, 0)
        .unwrap()
        .add_page(&plain, 3)
        .unwrap();
    builder
        .turn(0, 1)
        .unwrap()
        .turn(1, 5)
        .unwrap()
        .turn(1, -1)
        .unwrap();
    assert_eq!(sizes(&again(&builder)), [(150, 100), (210, 297)]);
    builder.remove(0).unwrap();
    let made = again(&builder);
    assert_eq!(sizes(&made), [(210, 297)]);
    assert!(inside(&save(&builder)).contains("page 4"));
    assert_eq!(builder.add_page(&plain, 5).unwrap_err(), Error::NoPage(5));
    assert_eq!(builder.turn(1, 1).unwrap_err(), Error::NoPage(1));
    assert_eq!(builder.remove(1).unwrap_err(), Error::NoPage(1));
    let empty = Builder::new().save(&SaveOptions::default());
    assert_eq!(empty.unwrap_err(), Error::NoPage(0));
}

#[test]
fn an_edited_file_keeps_what_it_has() {
    let made = again(&Builder::edit(&open("attached.pdf")));
    assert_eq!(made.attachments().unwrap()[0].name, "rechnung.xml");
    assert_eq!(made.about().title, "Plain ä");
    let form = open("form.pdf");
    let text = inside(&save(&Builder::edit(&form)));
    assert!(text.contains("/AcroForm") && text.contains("/Outlines"));
    let options = SaveOptions {
        about: About {
            title: "Größe 尺寸".into(),
            ..About::default()
        },
        ..SaveOptions::default()
    };
    let bytes = Builder::edit(&form).save(&options).unwrap();
    let made = Pdf::open(bytes, &OpenOptions::default()).unwrap();
    assert_eq!(made.about().title, "Größe 尺寸");
}

#[test]
fn fields_of_a_joined_file_become_what_they_look_like() {
    let form = open("form.pdf");
    let mut builder = Builder::new();
    builder.add(&form);
    let text = inside(&save(&builder));
    assert!(!text.contains("/AcroForm") && !text.contains("/Widget"));
    assert!(text.contains("value 0") && text.contains("/Put0 Do"));
}

#[test]
fn bookmarks_and_links_follow_the_pages_that_are_there() {
    let plain = open("plain.pdf");
    let mut builder = Builder::new();
    builder
        .add_page(&plain, 1)
        .unwrap()
        .add_page(&plain, 2)
        .unwrap();
    builder.bookmark("Anfang é", 0, 0).unwrap();
    let text = inside(&save(&builder));
    let count = |what: &str| text.matches(what).count();
    // Page 2 leads to 3, which is here; 3 to 4, which is not. The web stays.
    assert_eq!((count("/S/GoTo"), count("https://example.com/a")), (1, 2));
    assert_eq!(count("/Title(Plain 2)") + count("/Title(Plain 3)"), 2);
    assert_eq!(count("/Title(Plain 1)") + count("/Title(Plain 4)"), 0);
    assert_eq!(builder.bookmark("x", 2, 0).unwrap_err(), Error::NoPage(2));
    for mut builder in [builder, Builder::edit(&plain)] {
        builder.bookmark("Alone", 1, 0).unwrap();
        let only = SaveOptions {
            only_bookmarks: true,
            ..SaveOptions::default()
        };
        let text = inside(&builder.save(&only).unwrap());
        assert!(text.contains("/Title(Alone)") && !text.contains("/Title(Plain 2)"));
    }
}

#[test]
fn stamps_change_nothing_of_the_page_itself() {
    let plain = open("plain.pdf");
    let stamp = Picture::open(&bytes("stamp.png")).unwrap();
    assert_eq!(stamp.dots(), (30, 30));
    let mut builder = Builder::edit(&plain);
    let corner = Place {
        anchor: Anchor::BottomRight,
        x: 10.0,
        y: 10.0,
        opacity: 0.5,
        ..Place::default()
    };
    builder.stamp(0, Stamp::Picture(&stamp), &corner).unwrap();
    let text = inside(&save(&builder));
    // A PNG counts dots a metre: 2835, so 30 dots are 29.99625 points. 10 mm from the right and
    // from below are 28.34646, and 595.2756 - 28.34646 - 29.99625 = 536.93289.
    let drawn = "/Seen0 gs 29.99625 0 0 29.99625 536.93289 28.34646 cm /Put0 Do Q";
    assert!(text.contains(drawn));
    assert!(text.contains("(Plain page 1)") && text.contains("/ca 0.5"));
}

#[test]
fn photos_stand_as_the_camera_was_held() {
    assert_eq!(Picture::open(&bytes("held.jpg")).unwrap().dots(), (20, 40));
}

#[test]
fn a_page_already_stamped_can_be_stamped_again() {
    let label = open("label.pdf");
    let mut first = Builder::edit(&label);
    first
        .stamp(0, Stamp::Page(&label, 0), &Place::default())
        .unwrap();
    let once = again(&first);
    let mut second = Builder::edit(&once);
    second
        .stamp(0, Stamp::Page(&label, 0), &Place::default())
        .unwrap();
    let text = inside(&save(&second));
    assert!(text.contains("/Put0 Do") && text.contains("/Put_0 Do"));
}

#[test]
fn places_that_are_none_are_refused() {
    let label = open("label.pdf");
    let mut builder = Builder::edit(&label);
    for place in [
        Place {
            x: f64::NAN,
            ..Place::default()
        },
        Place {
            width: Some(0.0),
            ..Place::default()
        },
        Place {
            height: Some(-1.0),
            ..Place::default()
        },
        Place {
            opacity: f64::INFINITY,
            ..Place::default()
        },
    ] {
        let error = builder
            .stamp(0, Stamp::Page(&label, 0), &place)
            .unwrap_err();
        assert_eq!(error, Error::BadSize, "{place:?}");
    }
    assert_eq!(builder.add_blank(0.0, 10.0).unwrap_err(), Error::BadSize);
    assert_eq!(builder.add_blank(10.0, 6000.0).unwrap_err(), Error::BadSize);
    assert_eq!(Picture::open(b"GIF89a").unwrap_err(), Error::BadPicture);
    let stamp = builder.stamp(0, Stamp::Page(&label, 1), &Place::default());
    assert_eq!(stamp.unwrap_err(), Error::NoPage(1));
}

fn lock(reader: &str, owner: &str) -> SaveOptions {
    let password = Password {
        reader: reader.into(),
        owner: owner.into(),
        rights: Rights {
            copy: false,
            ..Rights::ALL
        },
        seed: [7; 32],
    };
    SaveOptions {
        password: Some(password),
        ..SaveOptions::default()
    }
}

#[test]
fn a_locked_file_opens_with_its_passwords() {
    let plain = open("plain.pdf");
    let bytes = Builder::edit(&plain)
        .save(&lock("geheim ü", "chef"))
        .unwrap();
    assert!(!inside(&bytes).contains("page 1"));
    let open = |password: &str| {
        let options = OpenOptions {
            password: password.into(),
            ..OpenOptions::default()
        };
        Pdf::open(bytes.clone(), &options)
    };
    assert_eq!(open("").unwrap_err(), Error::Locked);
    for password in ["geheim ü", "chef"] {
        let pdf = open(password).unwrap();
        assert_eq!(
            (pdf.pages().len(), pdf.about().title),
            (5, "Plain ä".into())
        );
        assert_eq!(
            pdf.rights(),
            Some(Rights {
                copy: false,
                ..Rights::ALL
            })
        );
        assert!(inside(&save(&Builder::edit(&pdf))).contains("(Plain page 1)"));
    }
}

#[test]
fn the_same_in_gives_the_same_out() {
    let make = |options: &SaveOptions| {
        let (plain, form) = (open("plain.pdf"), open("form.pdf"));
        let photo = Picture::open(&bytes("held.jpg")).unwrap();
        let mut builder = Builder::edit(&plain);
        builder.add(&form).add(&plain);
        builder
            .stamp(3, Stamp::Picture(&photo), &Place::default())
            .unwrap();
        builder.save(options).unwrap()
    };
    assert_eq!(make(&SaveOptions::default()), make(&SaveOptions::default()));
    assert_eq!(make(&lock("a", "b")), make(&lock("a", "b")));
}

#[test]
fn a_file_ends_with_the_end_of_a_line() {
    // Without it what is added to a file later, or a line of a mail, begins in its last line.
    for name in ["plain.pdf", "form.pdf"] {
        let file = open(name);
        assert!(
            save(&Builder::edit(&file)).ends_with(b"\n%%EOF\n"),
            "{name}"
        );
    }
}

#[cfg(feature = "read")]
#[test]
fn a_page_is_cropped_as_people_see_it() {
    use pdf::{Area, ReadOptions, ScannedWord};
    let mut turned = Builder::new();
    let four = open("turned.pdf");
    turned.add(&four);
    for page in 0..4 {
        let area = Area {
            page,
            left: 20.0,
            top: 30.0,
            width: 25.0,
            height: 6.0,
        };
        let word = ScannedWord {
            text: "here".into(),
            area,
            turn: 0.0,
        };
        turned.scanned(vec![word]).unwrap();
    }
    let turned = again(&turned);
    let options = ReadOptions::default();
    for page in 0..4 {
        let before = turned.words(page, &options).unwrap();
        let word = &before[0];
        let mut builder = Builder::edit(&turned);
        let area = Area {
            page,
            left: word.left - 2.0,
            top: word.top - 3.0,
            width: word.width + 10.0,
            height: word.height + 6.0,
        };
        builder.crop(&area).unwrap();
        let cropped = again(&builder);
        let size = cropped.pages()[page];
        assert!(
            (size.width - area.width).abs() < 0.001 && (size.height - area.height).abs() < 0.001
        );
        let after = cropped.words(page, &options).unwrap();
        assert_eq!(after[0].text, word.text);
        assert!(
            (after[0].left - 2.0).abs() < 0.001 && (after[0].top - 3.0).abs() < 0.001,
            "{after:?}"
        );
        // Back to what it was, and a margin of 10 mm around.
        let whole = turned.pages()[page];
        let mut wider = Builder::edit(&cropped);
        let (left, top) = (-area.left - 10.0, -area.top - 10.0);
        let area = Area {
            page,
            left,
            top,
            width: whole.width + 20.0,
            height: whole.height + 20.0,
        };
        wider.crop(&area).unwrap();
        let wider = again(&wider);
        let after = wider.words(page, &options).unwrap();
        assert_eq!(after.len(), before.len());
        assert!(
            (after[0].left - word.left - 10.0).abs() < 0.001
                && (after[0].top - word.top - 10.0).abs() < 0.001
        );
    }
}

#[test]
fn a_page_is_not_cropped_to_nothing() {
    use pdf::Area;
    let mut builder = Builder::new();
    builder.add_blank(100.0, 50.0).unwrap();
    let area = |left: f64, top: f64, width: f64, height: f64| Area {
        page: 0,
        left,
        top,
        width,
        height,
    };
    for bad in [
        area(0.0, 0.0, 0.0, 10.0),
        area(0.0, 0.0, 10.0, -1.0),
        area(f64::NAN, 0.0, 10.0, 10.0),
        area(0.0, 0.0, 6000.0, 10.0),
        area(100.0, 0.0, 10.0, 10.0),
        area(0.0, -10.0, 10.0, 10.0),
    ] {
        assert_eq!(builder.crop(&bad).unwrap_err(), Error::BadSize, "{bad:?}");
    }
    assert_eq!(
        builder
            .crop(&Area {
                page: 1,
                ..area(0.0, 0.0, 1.0, 1.0)
            })
            .unwrap_err(),
        Error::NoPage(1)
    );
    builder.crop(&area(90.0, 40.0, 20.0, 30.0)).unwrap();
    let size = again(&builder).pages()[0];
    assert!((size.width - 20.0).abs() < 1e-4 && (size.height - 30.0).abs() < 1e-4);
}
