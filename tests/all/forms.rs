//! New fields, and forms put into one.

use pdf::{
    Area, Builder, Choice, Error, Field, FieldKind, FieldPlace, FieldStyle, FillOptions,
    OpenOptions, Pdf, Side, Value, Why,
};

use crate::form::{field, fields, kinds, with};
use crate::{again, inside, open, save};

fn place(page: usize, top: f64) -> FieldPlace {
    FieldPlace {
        area: Area {
            page,
            left: 20.0,
            top,
            width: 60.0,
            height: 8.0,
        },
        ..FieldPlace::default()
    }
}

fn new(name: &str, kind: FieldKind, top: f64) -> Field {
    Field {
        name: name.into(),
        kind,
        places: vec![place(0, top)],
        ..Field::default()
    }
}

fn choices(all: &[(&str, &str)]) -> Vec<Choice> {
    let one = |(value, label): &(&str, &str)| Choice {
        value: (*value).into(),
        label: (*label).into(),
    };
    all.iter().map(one).collect()
}

/// One field of each kind.
fn all_kinds() -> Vec<Field> {
    let round = |choice: &str, top: f64| FieldPlace {
        choice: choice.into(),
        ..place(0, top)
    };
    vec![
        Field {
            value: "Müller".into(),
            default: "nobody".into(),
            longest: Some(20),
            required: true,
            tooltip: "Who you are".into(),
            ..new("buyer.name", FieldKind::Text, 10.0)
        },
        Field {
            lines: true,
            read_only: true,
            value: "one\ntwo".into(),
            ..new("buyer.address.lines", FieldKind::Text, 20.0)
        },
        Field {
            longest: Some(4),
            comb: true,
            ..new("year", FieldKind::Text, 30.0)
        },
        Field {
            password: true,
            ..new("secret", FieldKind::Text, 35.0)
        },
        Field {
            value: Value::Tick(true),
            default: Value::Tick(false),
            choices: choices(&[("agreed", "agreed")]),
            places: vec![place(0, 40.0), place(1, 40.0)],
            ..new("agree", FieldKind::TickBox, 0.0)
        },
        Field {
            value: "Größe L".into(),
            choices: choices(&[("Größe L", "Größe L"), ("Größe M", "Größe M")]),
            places: vec![round("Größe L", 50.0), round("Größe M", 60.0)],
            ..new("size", FieldKind::RoundButtons, 0.0)
        },
        Field {
            value: "PT".into(),
            choices: choices(&[("DE", "Germany"), ("PT", "Portugal")]),
            open: true,
            ..new("land", FieldKind::DropDown, 70.0)
        },
        Field {
            value: Value::Several(vec!["Mon".into(), "Wed".into()]),
            default: Value::Several(Vec::new()),
            choices: choices(&[("Mon", "Mon"), ("Tue", "Tue"), ("Wed", "Wed")]),
            several: true,
            ..new("days", FieldKind::List, 80.0)
        },
        Field {
            value: Value::Tick(false),
            default: Value::Tick(false),
            ..new("signed", FieldKind::Signature, 95.0)
        },
    ]
}

fn blank(pages: usize) -> Builder<'static> {
    let mut builder = Builder::new();
    for _ in 0..pages {
        builder.add_blank(100.0, 120.0).unwrap();
    }
    builder
}

fn same(a: &Field, b: &Field) {
    let near = |a: &FieldPlace, b: &FieldPlace| {
        let (x, y) = (a.area, b.area);
        let far = [
            x.left - y.left,
            x.top - y.top,
            x.width - y.width,
            x.height - y.height,
        ];
        x.page == y.page && a.choice == b.choice && far.iter().all(|n| n.abs() < 1e-3)
    };
    let all = a.places.iter().zip(&b.places);
    assert!(
        a.places.len() == b.places.len() && all.into_iter().all(|(a, b)| near(a, b)),
        "{a:?} {b:?}"
    );
    let places = Vec::new();
    let plain = |f: &Field| Field {
        places: places.clone(),
        ..f.clone()
    };
    assert_eq!(plain(a), plain(b));
}

#[test]
fn new_fields_are_read_back_as_they_were_made() {
    let mut builder = blank(2);
    let all = all_kinds();
    for own in &all {
        builder.field(own.clone(), &FieldStyle::default()).unwrap();
    }
    let made = again(&builder);
    let read = made.fields().unwrap();
    let mut names: Vec<&str> = read.iter().map(|f| f.name.as_str()).collect();
    names.sort_unstable();
    let mut own: Vec<&str> = all.iter().map(|f| f.name.as_str()).collect();
    own.sort_unstable();
    assert_eq!(names, own);
    for own in &all {
        same(&field(&made, &own.name), own);
    }
    // They can be filled in as any others, and are drawn.
    let mut filled = Builder::edit(&made);
    let values = [
        ("buyer.name", "Ann".into()),
        ("agree", false.into()),
        ("size", "Größe M".into()),
        ("land", "elsewhere".into()),
        ("days", Value::Several(vec!["Tue".into()])),
    ];
    filled.fill(&values, &FillOptions::default()).unwrap();
    let filled = again(&filled);
    for (name, value) in values {
        assert_eq!(field(&filled, name).value, value);
    }
}

#[cfg(feature = "read")]
#[test]
fn what_is_in_a_new_field_is_seen_whichever_way_the_page_is_turned() {
    let turned = open("turned.pdf");
    for page in 0..4 {
        let mut builder = Builder::edit(&turned);
        let mut own = new("a", FieldKind::Text, 100.0);
        own.places[0].area.page = page;
        own.value = "Seen".into();
        let style = FieldStyle {
            size: 10.0,
            side: Side::Right,
            line: None,
            ground: Some([255, 255, 0]),
            ..FieldStyle::default()
        };
        builder.field(own, &style).unwrap();
        let made = again(&builder);
        let words = made.words(page, &pdf::ReadOptions::default()).unwrap();
        let seen = words.iter().find(|w| w.text == "Seen").unwrap();
        let end = seen.left + seen.width;
        assert!(
            (end - 80.0).abs() < 1.5 && seen.turn == 0.0,
            "{page} {seen:?}"
        );
        assert!(
            seen.top > 100.0 && seen.top + seen.height < 108.0,
            "{page} {seen:?}"
        );
        assert!((seen.size - 10.0).abs() < 0.01, "{page} {seen:?}");
    }
}

#[test]
fn fields_that_cannot_be_made_are_errors() {
    let old = fields(&["/FT/Tx/T(name)", "/FT/Tx/T(a.b)"]);
    let mut builder = Builder::edit(&old);
    builder
        .field(
            new("buyer.name", FieldKind::Text, 10.0),
            &FieldStyle::default(),
        )
        .unwrap();
    builder
        .field(
            new("buyer.town", FieldKind::Text, 10.0),
            &FieldStyle::default(),
        )
        .unwrap();
    let mut why = |own: Field| match builder.field(own, &FieldStyle::default()).map(|_| ()) {
        Err(Error::BadFields(all)) => all[0].why.clone(),
        other => panic!("{other:?}"),
    };
    let text = |name: &str| new(name, FieldKind::Text, 10.0);
    for taken in [
        "name",
        "name.x",
        "a.c",
        "buyer",
        "buyer.name",
        "buyer.name.first",
    ] {
        assert_eq!(why(text(taken)), Why::Taken, "{taken}");
    }
    for none in ["", "x.", ".x", "x..y"] {
        assert_eq!(why(text(none)), Why::Unknown);
    }
    assert_eq!(
        why(Field {
            places: Vec::new(),
            ..text("x")
        }),
        Why::Unknown
    );
    assert_eq!(why(new("x", FieldKind::PushButton, 10.0)), Why::WrongKind);
    assert_eq!(why(new("x", FieldKind::RoundButtons, 10.0)), Why::NoChoice);
    let double = Field {
        choices: choices(&[("a", "a"), ("a", "b")]),
        ..new("x", FieldKind::List, 10.0)
    };
    assert_eq!(why(double), Why::NoChoice);
    assert_eq!(
        why(Field {
            comb: true,
            ..text("x")
        }),
        Why::WrongKind
    );
    assert_eq!(
        why(Field {
            value: true.into(),
            ..text("x")
        }),
        Why::WrongKind
    );
    assert_eq!(
        why(Field {
            value: "a\nb".into(),
            ..text("x")
        }),
        Why::OneLine
    );
    assert_eq!(
        why(Field {
            default: "abc".into(),
            longest: Some(2),
            ..text("x")
        }),
        Why::TooLong(2)
    );

    let style = FieldStyle::default();
    let mut far = text("x");
    far.places[0].area.page = 9;
    assert_eq!(builder.field(far, &style).unwrap_err(), Error::NoPage(9));
    let mut flat = text("x");
    flat.places[0].area.height = 0.0;
    assert_eq!(builder.field(flat, &style).unwrap_err(), Error::BadSize);
    let style = FieldStyle {
        size: f64::NAN,
        ..style
    };
    assert_eq!(
        builder.field(text("x"), &style).unwrap_err(),
        Error::BadSize
    );
    // None of these is in the file; those that were made are.
    assert_eq!(again(&builder).fields().unwrap().len(), 4);

    // A letter no typeface has.
    let mut builder = blank(1);
    let own = Field {
        value: "尺".into(),
        ..text("x")
    };
    builder.field(own, &FieldStyle::default()).unwrap();
    let error = builder.save(&pdf::SaveOptions::default()).unwrap_err();
    assert!(
        matches!(&error, Error::BadFields(all) if all[0].why == Why::NoLetters("尺".into())),
        "{error}"
    );
}

#[test]
fn new_fields_go_with_their_pages() {
    let mut builder = blank(3);
    let mut own = new("a", FieldKind::Text, 10.0);
    own.places = vec![place(0, 10.0), place(2, 10.0)];
    builder.field(own, &FieldStyle::default()).unwrap();
    let mut other = new("g.b", FieldKind::Text, 10.0);
    other.places = vec![place(1, 10.0)];
    builder.field(other, &FieldStyle::default()).unwrap();
    builder.remove(1).unwrap();
    let all = again(&builder).fields().unwrap();
    let places: Vec<(&str, Vec<usize>)> = all
        .iter()
        .map(|f| {
            (
                f.name.as_str(),
                f.places.iter().map(|p| p.area.page).collect(),
            )
        })
        .collect();
    assert_eq!(places, [("a", vec![0, 1])]);
}

#[test]
fn forms_are_joined_and_can_still_be_filled_in() {
    let first = Pdf::open(kinds(), &OpenOptions::default()).unwrap();
    let second = with(
        "/Fields[10 0 R]/Q 2/CO[11 0 R]",
        &[
            "<</T(sum)/Kids[11 0 R 12 0 R]>>",
            "<</Parent 10 0 R/T(net)/FT/Tx/V(7)/Subtype/Widget/F 4/Rect[28 200 198 230]>>",
            "<</Parent 10 0 R/T(tax)/FT/Tx/DA(/Helv 9 Tf 1 0 0 rg)/Subtype/Widget/F 4/Rect[28 100 198 130]>>",
        ],
    );
    let mut builder = Builder::new();
    builder.add_form(&first, "").unwrap();
    builder
        .add_form(&second, "a.b")
        .unwrap()
        .add_form(&second, "c")
        .unwrap();
    // Its page once more is only what is seen of it.
    builder.add_page(&second, 0).unwrap();
    let made = again(&builder);
    let all = made.fields().unwrap();
    let mut before = first.fields().unwrap();
    for own in &mut before {
        // It gets its look when the files are joined; all else is as it was.
        same(&field(&made, &own.name), own);
    }
    let names: Vec<&str> = all
        .iter()
        .skip(before.len())
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(
        names,
        ["a.b.sum.net", "a.b.sum.tax", "c.sum.net", "c.sum.tax"]
    );
    assert_eq!(field(&made, "c.sum.net").value, "7".into());
    assert!(field(&made, "c.sum.net").calculated && !field(&made, "c.sum.tax").calculated);
    assert_eq!(field(&made, "c.sum.net").places[0].area.page, 2);
    let mut filled = Builder::edit(&made);
    let values = [
        ("a.b.sum.net", "1".into()),
        ("c.sum.net", "2".into()),
        ("name", "Ann".into()),
    ];
    filled.fill(&values, &FillOptions::default()).unwrap();
    let filled = again(&filled);
    assert_eq!(field(&filled, "a.b.sum.net").value, "1".into());
    assert_eq!(field(&filled, "c.sum.net").value, "2".into());

    // A form that goes on takes others along, too; fields of pages that are taken out again do not come.
    let mut builder = Builder::edit(&first);
    builder
        .add_form(&second, "x")
        .unwrap()
        .add_form(&second, "y")
        .unwrap();
    builder.remove(1).unwrap();
    let made = again(&builder);
    let names: Vec<String> = made.fields().unwrap().into_iter().map(|f| f.name).collect();
    assert_eq!(&names[names.len() - 2..], ["y.sum.net", "y.sum.tax"]);
    assert_eq!(names.len(), before.len() + 2);
}

#[test]
fn typefaces_of_one_name_are_told_apart() {
    let first = fields(&["/FT/Tx/T(a)/V(x)"]);
    let file = crate::form::text(
        "/Fields[10 0 R]",
        "",
        &[&crate::form::at(5.0, "/FT/Tx/T(b)/V(x)")],
    );
    let file = file.replace("/BaseFont/Helvetica/", "/BaseFont/Courier/");
    let second = Pdf::open(file, &OpenOptions::default()).unwrap();
    let mut builder = Builder::edit(&first);
    builder.add_form(&second, "").unwrap();
    builder
        .field(new("c", FieldKind::Text, 50.0), &FieldStyle::default())
        .unwrap();
    let made = again(&builder);
    let mut filled = Builder::edit(&made);
    let values = [
        ("a", "one".into()),
        ("b", "two".into()),
        ("c", "three".into()),
    ];
    filled.fill(&values, &FillOptions::default()).unwrap();
    let all = inside(&save(&filled));
    assert!(all.contains("(/Helv_2 0 Tf 0 g)"), "{all}");
    assert!(all.contains("/Courier"));
}

#[test]
fn forms_that_cannot_be_joined_are_errors() {
    let form = fields(&["/FT/Tx/T(a)"]);
    let signed = fields(&["/FT/Sig/T(s)/V<</Type/Sig/Contents<00>>>"]);
    let foreign = with("/Fields[]/XFA(x)", &[]);
    let mut builder = Builder::edit(&form);
    let taken = |name: &str| {
        let fault = pdf::FieldFault {
            field: name.into(),
            why: Why::Taken,
            file: 1,
        };
        Error::BadFields(vec![fault])
    };
    assert_eq!(builder.add_form(&form, "").unwrap_err(), taken("a"));
    assert_eq!(builder.add_form(&form, "a.b").unwrap_err(), taken("a"));
    assert_eq!(builder.add_form(&signed, "x").unwrap_err(), Error::Signed);
    assert_eq!(builder.add_form(&foreign, "x").unwrap_err(), Error::Xfa);
    assert_eq!(builder.pages().len(), 1);
    // One without a form is only its pages.
    let plain = open("plain.pdf");
    builder.add_form(&plain, "a").unwrap();
    assert_eq!(again(&builder).fields().unwrap().len(), 1);
}
