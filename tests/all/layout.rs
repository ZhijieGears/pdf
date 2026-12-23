use std::sync::LazyLock;

use pdf::{Error, Limit, OpenOptions, Pdf, Press, PrintOptions, Standard, Style, Template};
use serde_json::json;

use crate::{bytes, inside, sizes};

static PRESS: LazyLock<Press> = LazyLock::new(|| Press::new([]).unwrap());

const LIST: &str = r##"#let d = json("data.json")
#set document(title: d.title, date: datetime(year: 2026, month: 12, day: 22))
#set page(width: 100mm, height: 150mm, margin: 8mm)
#set text(lang: "en")
= #d.title
#image("logo.png", width: 10mm, alt: "Logo")
#table(columns: 2, table.header[Item][Amount], ..d.lines.flatten())"##;

fn list() -> Template {
    Template::new(LIST)
        .with("logo.png", bytes("stamp.png"))
        .unwrap()
}

fn data(lines: usize) -> serde_json::Value {
    let lines: Vec<_> = (0..lines)
        .map(|n| [format!("Part {n}"), format!("{n}.50")])
        .collect();
    json!({"title": "Packing list", "lines": lines})
}

#[test]
fn data_becomes_pages() {
    let printed = PRESS
        .print(&list(), &data(60), &PrintOptions::default())
        .unwrap();
    assert_eq!((printed.missing.len(), printed.warnings.len()), (0, 0));
    let pdf = Pdf::open(printed.bytes.clone(), &OpenOptions::default()).unwrap();
    assert!(printed.pages > 1);
    assert_eq!(sizes(&pdf), vec![(100, 150); printed.pages]);
    assert_eq!(pdf.about().title, "Packing list");
    let same = PRESS
        .print(&list(), &data(60), &PrintOptions::default())
        .unwrap();
    assert_eq!(printed, same);
}

#[test]
fn letters_without_a_typeface_are_told() {
    let words = json!({"title": "Größe 尺寸", "lines": []});
    let printed = PRESS
        .print(&list(), &words, &PrintOptions::default())
        .unwrap();
    assert_eq!(printed.missing, ['寸', '尺']);
    let error = PRESS.words(&["页"], &Style::default()).unwrap_err();
    assert_eq!(error.to_string(), "bad_layout\n:0:0: no typeface has: 页");
}

#[test]
fn faults_are_told_with_their_place() {
    let print =
        |typst: &str| PRESS.print(&Template::new(typst), &json!({}), &PrintOptions::default());
    let Err(Error::BadLayout(faults)) = print("= Title\n#json(\"data.json\").nix") else {
        panic!("no error");
    };
    assert_eq!(
        (faults[0].file.as_str(), faults[0].line, faults[0].column),
        ("main.typ", 2, 20)
    );
    assert!(faults[0].message.contains("nix"), "{faults:?}");
    // A template reaches nothing outside: no file, no package, no clock.
    for typst in [
        "#read(\"/etc/passwd\")",
        "#read(\"../../../etc/passwd\")",
        "#import \"@preview/cetz:0.4.0\"",
        "#datetime.today()",
    ] {
        assert!(matches!(print(typst), Err(Error::BadLayout(_))), "{typst}");
    }
    let warned = print("#set text(font: \"Nix\")\nHello").unwrap();
    assert_eq!((warned.warnings.len(), warned.warnings[0].line), (1, 1));
}

#[test]
fn a_template_may_be_several_files() {
    let template = Template::new(
        "#import \"parts/head.typ\": head\n#head(json(\"data.json\"))\n#image(\"code.svg\")",
    )
    .with("parts/head.typ", "#let head(d) = [Hello #d]")
    .unwrap();
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 9 9\"><path d=\"M0 0h2v9H0z\"/></svg>";
    let options = PrintOptions {
        files: vec![("code.svg".into(), svg.into())],
        ..PrintOptions::default()
    };
    assert_eq!(PRESS.print(&template, &"you", &options).unwrap().pages, 1);
    assert!(Template::new("").with("a.typ", [0xFF]).is_err());
}

#[test]
fn files_to_be_kept_are_marked_so() {
    for (standard, mark) in [
        (Standard::Archive, "<pdfaid:part>2<"),
        (Standard::ArchiveWithFiles, "<pdfaid:part>3<"),
        (Standard::Accessible, "<pdfuaid:part>1<"),
    ] {
        let options = PrintOptions {
            standard,
            ..PrintOptions::default()
        };
        let printed = PRESS.print(&list(), &data(3), &options).unwrap();
        // What says so must be readable without unpacking anything.
        assert!(
            String::from_utf8_lossy(&printed.bytes).contains(mark),
            "{standard:?}"
        );
    }
}

#[test]
fn words_are_pages_of_their_size() {
    let style = Style {
        size: 20.0,
        color: [255, 0, 0],
        bold: true,
        families: vec!["Libertinus Serif".into()],
    };
    let words = PRESS.words(&["1 / 2", "2 / 2 and more"], &style).unwrap();
    let [short, long] = words.pages() else {
        panic!("two")
    };
    assert!(short.width < long.width && short.height < 12.0);
    let none: [&str; 0] = [];
    assert_eq!(PRESS.words(&none, &style).unwrap_err(), Error::BadSize);
}

#[test]
fn errors_of_what_is_given() {
    assert_eq!(
        Press::new([bytes("stamp.png")]).unwrap_err(),
        Error::BadFont(0)
    );
    let options = PrintOptions {
        data: 10,
        ..PrintOptions::default()
    };
    let error = PRESS.print(&list(), &data(3), &options).unwrap_err();
    assert_eq!(error, Error::TooLarge(Limit::Data));
    let odd = std::collections::HashMap::from([((1, 2), 3)]);
    let error = PRESS
        .print(&list(), &odd, &PrintOptions::default())
        .unwrap_err();
    assert_eq!(error, Error::BadData);
    assert!(PRESS.families().contains(&"Libertinus Serif".to_owned()));
    assert!(
        inside(
            &PRESS
                .print(&list(), &data(1), &PrintOptions::default())
                .unwrap()
                .bytes
        )
        .contains("StructTreeRoot")
    );
}
