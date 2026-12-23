//! What is put behind a file, which stays as it is.

use pdf::{
    Anchor, Area, Builder, Error, FillOptions, Flatten, Note, NoteKind, OpenOptions, Pdf, Picture,
    Place, SaveOptions, Stamp, Value,
};

use crate::form::text;
use crate::{bytes, open};

/// Objects written one after the other, with the table that all files had once.
fn tabled(text: &str) -> Vec<u8> {
    let text = text.replace("endobj", "endobj\n").replace("\n\n", "\n");
    let (body, trailer) = text.split_once("trailer<<").unwrap();
    let mut out = body.to_owned();
    let mut places = Vec::new();
    let mut at = 0;
    for line in body.split_inclusive('\n') {
        let line_at = at + line.len() - line.trim_start().len();
        let mut words = line.split([' ', '<']).filter(|w| !w.is_empty());
        if let (Some(Ok(number)), Some(Ok(late)), Some(word)) = (
            words.next().map(str::parse::<usize>),
            words.next().map(str::parse::<usize>),
            words.next(),
        ) && word.starts_with("obj")
        {
            places.push((number, late, line_at));
        }
        at += line.len();
    }
    let table = out.len();
    out += "xref\n0 1\n0000000000 65535 f \n";
    let size = places.iter().map(|p| p.0).max().unwrap() + 1;
    for (number, late, at) in places {
        out += &format!("{number} 1\n{at:010} {late:05} n \n");
    }
    out += &format!("trailer<</Size {size}{trailer}\nstartxref\n{table}\n%%EOF");
    out.into_bytes()
}

/// A form with such fields, of `Value`, `Other` and a signature that says this of what may be changed.
fn signed(says: &str, form: &str) -> Vec<u8> {
    let place = |n: usize, says: &str| {
        let low = 200 - 30 * n;
        format!(
            "<</Type/Annot/Subtype/Widget/Rect[20 {low} 200 {}]{says}>>",
            low + 20
        )
    };
    tabled(&text(
        &format!("/Fields[10 0 R 11 0 R 12 0 R]/SigFlags 3{form}"),
        "",
        &[
            &place(0, "/FT/Tx/T(Value)"),
            &place(1, "/FT/Tx/T(Other)/V(before)"),
            &place(2, "/FT/Sig/T(Who)/V 13 0 R"),
            &format!(
                "<</Type/Sig/Filter/Adobe.PPKLite/ByteRange[0 1 2 3]/Contents<00>/Reference[{says}]>>"
            ),
        ],
    ))
}

fn read(bytes: &[u8]) -> Pdf {
    let pdf = Pdf::open(bytes, &OpenOptions::default()).unwrap();
    assert!(!pdf.is_repaired());
    pdf
}

fn value(pdf: &Pdf, name: &str) -> Value {
    let all = pdf.fields().unwrap();
    all.into_iter().find(|f| f.name == name).unwrap().value
}

fn note(page: usize) -> Note {
    Note {
        kind: NoteKind::Comment,
        places: vec![Area {
            page,
            left: 10.0,
            top: 10.0,
            width: 5.0,
            height: 5.0,
        }],
        text: "Seen".into(),
        ..Note::default()
    }
}

fn filled<'a>(pdf: &'a Pdf, name: &str) -> Builder<'a> {
    let mut builder = Builder::edit(pdf);
    builder
        .fill(&[(name, "now".into())], &FillOptions::default())
        .unwrap();
    builder
}

#[test]
fn what_was_there_stays_byte_for_byte() {
    let old_table = signed("", "");
    // The same with a table packed as an object, and small objects packed together.
    let anew = SaveOptions {
        signed: true,
        ..SaveOptions::default()
    };
    let new_table = Builder::edit(&read(&old_table)).save(&anew).unwrap();
    let picture = Picture::open(&bytes("stamp.png")).unwrap();
    // Written anew it has no signature any more; the first keeps it.
    for (before, is_signed) in [(old_table, true), (new_table, false)] {
        let mut now = before.clone();
        // One after the other, as people do it who sign or say something in turn.
        for (n, name) in ["Value", "Other"].into_iter().enumerate() {
            let pdf = read(&now);
            let mut builder = filled(&pdf, name);
            builder.note(note(0)).unwrap();
            let place = Place {
                width: Some(20.0),
                anchor: Anchor::TopLeft,
                ..Place::default()
            };
            builder.stamp(0, Stamp::Picture(&picture), &place).unwrap();
            let next = builder.append().unwrap();
            assert!(next.starts_with(&now) && next.len() < now.len() + 5000);
            now = next;
            let made = read(&now);
            assert_eq!(value(&made, name), "now".into());
            assert_eq!(value(&made, "Who"), is_signed.into());
            let notes = made.notes().unwrap();
            let own: Vec<_> = notes
                .iter()
                .filter(|n| n.kind == NoteKind::Comment)
                .collect();
            assert_eq!(
                (own.len(), own[0].text.as_str(), notes.len()),
                (n + 1, "Seen", 2 * n + 2)
            );
        }
        // Whoever reads only what was signed sees what was there then.
        assert_eq!(value(&read(&now[..before.len()]), "Other"), "before".into());
    }
}

#[cfg(feature = "read")]
#[test]
fn stamps_lie_where_they_would_be_drawn() {
    use pdf::PictureOptions;
    let picture = Picture::open(&bytes("stamp.png")).unwrap();
    let (turned, label) = (open("turned.pdf"), open("label.pdf"));
    let mut builder = Builder::edit(&turned);
    for page in 0..4 {
        let place = Place {
            anchor: Anchor::BottomRight,
            x: 7.0,
            y: 9.0,
            width: Some(30.0),
            turn: 20.0,
            opacity: 0.5,
            ..Place::default()
        };
        builder
            .stamp(page, Stamp::Picture(&picture), &place)
            .unwrap();
        builder
            .stamp(page, Stamp::Page(&label, 0), &Place::default())
            .unwrap();
    }
    let in_it = crate::again(&builder);
    let bytes = builder.append().unwrap();
    let behind = read(&bytes);
    for page in 0..4 {
        let places = |pdf: &Pdf| {
            let all = pdf.pictures(page, &PictureOptions::default()).unwrap();
            all.iter()
                .map(|p| {
                    [
                        p.place.left,
                        p.place.top,
                        p.place.width,
                        p.place.height,
                        p.turn,
                    ]
                    .map(|n| (n * 100.0).round())
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(places(&in_it), places(&behind));
        let text = |pdf: &Pdf| pdf.text(page, &pdf::ReadOptions::default()).unwrap();
        assert_eq!(text(&in_it), text(&behind));
    }
}

#[test]
fn what_a_signature_forbids_is_an_error() {
    let says = |how: &str, what: &str| {
        format!(
            "<</Type/SigRef/TransformMethod/{how}/TransformParams<</Type/TransformParams/V/1.2{what}>>>>"
        )
    };
    let try_it = |says: &str, name: Option<&str>| {
        let file = read(&signed(says, ""));
        let mut builder = match name {
            Some(name) => filled(&file, name),
            None => Builder::edit(&file),
        };
        if name.is_none() {
            builder.note(note(0)).unwrap();
        }
        builder.append().map(|_| ()).map_err(|e| e.to_string())
    };
    let sealed = || Err("sealed".to_owned());
    let held = |name: &str| Err(format!("bad_fields\n{name}: sealed"));
    for (says, value, other, note) in [
        (says("DocMDP", "/P 1"), sealed(), sealed(), sealed()),
        (says("DocMDP", "/P 2"), Ok(()), Ok(()), sealed()),
        (says("DocMDP", ""), Ok(()), Ok(()), sealed()),
        (says("DocMDP", "/P 3"), Ok(()), Ok(()), Ok(())),
        (says("DocMDP", "/P 4"), sealed(), sealed(), sealed()),
        (
            says("FieldMDP", "/Action/All"),
            held("Value"),
            held("Other"),
            Ok(()),
        ),
        (
            says("FieldMDP", "/Action/Include/Fields[(Value)]"),
            held("Value"),
            Ok(()),
            Ok(()),
        ),
        (
            says("FieldMDP", "/Action/Include/Fields[(Value.x)(O)]"),
            held("Value"),
            Ok(()),
            Ok(()),
        ),
        (
            says("FieldMDP", "/Action/Exclude/Fields[(Value)]"),
            Ok(()),
            held("Other"),
            Ok(()),
        ),
        (
            says("DocMDP", "/P 2") + &says("FieldMDP", "/Action/Include/Fields[(Value)]"),
            held("Value"),
            Ok(()),
            sealed(),
        ),
    ] {
        assert_eq!(try_it(&says, Some("Value")), value, "{says}");
        assert_eq!(try_it(&says, Some("Other")), other, "{says}");
        assert_eq!(try_it(&says, None), note, "{says}");
    }
}

#[test]
fn fields_nobody_may_change_are_not_drawn_either() {
    let says = "<</TransformMethod/FieldMDP/TransformParams<</Action/Include/Fields[(Other)]>>>>";
    for (says, is_asked) in [("", false), (says, true)] {
        let file = signed(says, "/NeedAppearances true");
        let next = filled(&read(&file), "Value").append().unwrap();
        let new = String::from_utf8_lossy(&next[file.len()..]).into_owned();
        // Without the lock every field has its look, and nobody is asked to draw them.
        assert_eq!(new.contains("(before)"), !is_asked, "{new}");
        assert_eq!(new.contains("/AcroForm"), !is_asked, "{new}");
        assert!(new.contains("(now)") && !new.contains("NeedAppearances"));
    }
}

#[test]
fn numbers_that_were_used_again_are_said_as_they_are() {
    let file = String::from_utf8(signed("", "")).unwrap();
    let (body, _) = file.split_once("xref\n").unwrap();
    let file = body
        .replace("10 0 R", "10 7 R")
        .replace("10 0 obj", "10 7 obj")
        + "trailer<</Root 1 0 R>>";
    let file = tabled(
        &file
            .replace("3 0 R", "3 2 R")
            .replace("3 0 obj", "3 2 obj")
            .replace("13 2", "13 0"),
    );
    let pdf = read(&file);
    let mut builder = filled(&pdf, "Value");
    builder.note(note(0)).unwrap();
    let next = builder.append().unwrap();
    let new = String::from_utf8_lossy(&next[file.len()..]).into_owned();
    assert!(
        new.contains("\n10 7 obj\n") && new.contains("\n3 2 obj\n"),
        "{new}"
    );
    assert!(
        new.contains("/Annots[10 7 R 11 0 R 12 0 R ") && new.contains("/P 3 2 R"),
        "{new}"
    );
    assert!(new.contains(" 00007 n \n") && new.contains(" 00002 n \n"));
    assert_eq!(value(&read(&next), "Value"), "now".into());
}

#[test]
fn what_cannot_stand_behind_is_said() {
    let picture = Picture::open(&bytes("stamp.png")).unwrap();
    let bytes_ = signed("", "");
    let file = read(&bytes_);
    // Nothing new is nothing to write.
    assert_eq!(Builder::edit(&file).append().unwrap(), bytes_);
    // With all fields drawn, filling in nothing neither.
    let drawn = filled(&file, "Value").append().unwrap();
    let again = read(&drawn);
    let mut nothing = Builder::edit(&again);
    nothing.fill(&[], &FillOptions::default()).unwrap();
    assert!(nothing.append().unwrap() == drawn);
    let why = |change: &dyn Fn(&mut Builder<'_>) -> bool| {
        let mut builder = Builder::edit(&file);
        assert!(change(&mut builder));
        match builder.append().unwrap_err() {
            Error::NeedsSave(what) => what,
            other => panic!("{other}"),
        }
    };
    let field = || pdf::Field {
        name: "new".into(),
        places: vec![pdf::FieldPlace {
            area: note(0).places[0],
            ..pdf::FieldPlace::default()
        }],
        ..pdf::Field::default()
    };
    let word = || pdf::ScannedWord {
        text: "a".into(),
        area: note(0).places[0],
        turn: 0.0,
    };
    let behind = Place {
        behind: true,
        ..Place::default()
    };
    let flat = FillOptions {
        flatten: Flatten::All,
        ..FillOptions::default()
    };
    assert_eq!(why(&|b| b.add_blank(9.0, 9.0).is_ok()), "pages");
    assert_eq!(why(&|b| b.turn(0, 1).is_ok()), "pages");
    assert_eq!(why(&|b| b.bookmark("a", 0, 0).is_ok()), "bookmarks");
    assert_eq!(
        why(&|b| b.attach(pdf::Attachment::default()).pages().len() == 1),
        "attachments"
    );
    assert_eq!(why(&|b| b.label(0, "a").is_ok()), "labels");
    assert_eq!(why(&|b| b.scanned(vec![word()]).is_ok()), "words");
    assert_eq!(
        why(&|b| b.field(field(), &Default::default()).is_ok()),
        "fields"
    );
    assert_eq!(why(&|b| b.fill(&[], &flat).is_ok()), "flatten");
    let mut under = Builder::edit(&file);
    under.stamp(0, Stamp::Picture(&picture), &behind).unwrap();
    assert_eq!(under.append().unwrap_err(), Error::NeedsSave("behind"));
    assert_eq!(
        Builder::new().append().unwrap_err(),
        Error::NeedsSave("pages")
    );
    let of = |pdf: &Pdf| Builder::edit(pdf).append().unwrap_err();
    assert_eq!(of(&open("no-table.pdf")), Error::NeedsSave("damaged"));
    assert_eq!(of(&open("open-lock.pdf")), Error::NeedsSave("locked"));
    let foreign = read(&signed("", "/XFA[]"));
    assert_eq!(
        filled(&foreign, "Value").append().unwrap_err(),
        Error::NeedsSave("xfa")
    );
    let text = String::from_utf8(signed("", "")).unwrap();
    let (body, _) = text.split_once("xref\n").unwrap();
    let body = body.replace("/AcroForm", "/Perms<</UR3 13 0 R>>/AcroForm");
    let extended = tabled(&(body + "trailer<</Root 1 0 R>>"));
    assert_eq!(of(&read(&extended)).to_string(), "needs_save: rights");
}
