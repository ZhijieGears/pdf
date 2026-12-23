//! Notes, links, bookmarks and what pages are called.

use pdf::{About, Area, Builder, Error, Note, NoteKind, OpenOptions, Pdf, SaveOptions, Target};

use crate::{again, inside, made, open, save};

fn part(page: usize, [left, top, width, height]: [f64; 4]) -> Area {
    Area {
        page,
        left,
        top,
        width,
        height,
    }
}

fn note(kind: NoteKind, place: Area) -> Note {
    Note {
        kind,
        places: vec![place],
        ..Note::default()
    }
}

/// Two pages of 72 by 144 points, the second turned; with all kinds of notes.
fn noted() -> Pdf {
    let page = |more: &str| {
        format!("<</Type/Page/Parent 3 0 R/MediaBox[0 0 72 144]/Resources<<>>{more}>>")
    };
    let objects = [
        "<</Type/Catalog/Pages 3 0 R/Outlines 14 0 R/Names<</Dests<</Names[(second)[5 0 R/Fit]]>>>>/PageLabels<</Nums[0<</S/r/St 4>>1<</P(A-)/S/D>>]>>>>".to_owned(),
        "<</Title(T)/Author<FEFF00E9>/Keywords(a, b)/CreationDate(D:20260203040506+01'00')/ModDate(soon)>>".to_owned(),
        "<</Type/Pages/Kids[4 0 R 5 0 R]/Count 2>>".to_owned(),
        page("/Annots[6 0 R 7 0 R 8 0 R 9 0 R 10 0 R 11 0 R 12 0 R 13 0 R 19 0 R 20 0 R]"),
        page("/Rotate 90/Annots[<</Subtype/FreeText/Rect[0 0 36 72]/Contents(on it)/C[0 0 0 1]>>]"),
        "<</Subtype/Text/Rect[0 124 20 144]/Contents(Right?)/T(Ann)/M(D:20261223093000Z)/C[1 .5 0]>>".to_owned(),
        "<</Subtype/Text/Rect[0 124 20 144]/Contents(Yes)/T(Bob)/IRT 6 0 R/F 2/CreationDate(D:20261224)>>".to_owned(),
        "<</Subtype/Highlight/Rect[0 0 72 144]/QuadPoints[0 144 72 144 0 72 72 72 0 72 36 72 0 0 36 0]/C[]>>".to_owned(),
        "<</Subtype/Link/Rect[0 0 72 72]/A<</S/URI/URI(https://example.com/?a=1)>>>>".to_owned(),
        "<</Subtype/Link/Rect[0 0 72 72]/Dest(second)>>".to_owned(),
        "<</Subtype/Link/Rect[72 72 0 0]/A<</S/GoToR/F(other.pdf)/D[0/Fit]>>>>".to_owned(),
        "<</Subtype/Link/Rect[0 0 72 72]/A<</S/JavaScript/JS(x)>>>>".to_owned(),
        "<</Subtype/Popup/Rect[0 0 72 72]>>".to_owned(),
        "<</First 15 0 R/Last 18 0 R>>".to_owned(),
        "<</Title(One)/Dest[4 0 R/Fit]/First 16 0 R/Next 18 0 R>>".to_owned(),
        "<</Title(Under)/A<</S/GoTo/D(second)>>/Next 17 0 R>>".to_owned(),
        // Goes round in a circle.
        "<</Title(Web)/A<</S/URI/URI(x)>>/Next 16 0 R>>".to_owned(),
        "<</Title(Two)/Dest[5 0 R/Fit]>>".to_owned(),
        "<</Subtype/Link/Rect[0 0 72 72]/A<</S/Launch/F<</UF(run.exe)>>>>>>".to_owned(),
        "<</Subtype/Link/Rect[0 0 72 72]>>".to_owned(),
    ];
    let objects: Vec<&str> = objects.iter().map(String::as_str).collect();
    Pdf::open(made(&objects), &OpenOptions::default()).unwrap()
}

#[test]
fn notes_are_read() {
    let own = noted().notes().unwrap();
    let kinds: Vec<&NoteKind> = own.iter().map(|n| &n.kind).collect();
    let link = |to: Target| NoteKind::Link(to);
    assert_eq!(
        kinds,
        [
            &NoteKind::Comment,
            &NoteKind::Comment,
            &NoteKind::Highlight,
            &link(Target::Web("https://example.com/?a=1".into())),
            &link(Target::Page(1)),
            &link(Target::File("other.pdf".into())),
            &link(Target::Other("JavaScript".into())),
            &link(Target::File("run.exe".into())),
            &link(Target::Other(String::new())),
            &NoteKind::Other("FreeText".into()),
        ]
    );
    let first = &own[0];
    assert_eq!(
        (first.text.as_str(), first.author.as_str()),
        ("Right?", "Ann")
    );
    assert_eq!(
        (first.time.as_str(), first.color),
        ("2026-12-23T09:30:00Z", Some([255, 128, 0]))
    );
    let answer = &own[1];
    assert_eq!(
        (answer.answers, answer.hidden, answer.time.as_str()),
        (Some(0), true, "2026-12-24")
    );
    let inch = 25.4;
    assert_eq!(
        own[2].places,
        [
            part(0, [0.0, 0.0, inch, inch]),
            part(0, [0.0, inch, inch / 2.0, inch])
        ]
    );
    assert_eq!(own[2].color, None);
    // Of a turned page as people see it: the lower left corner is the upper left one.
    assert_eq!(own[9].places, [part(1, [0.0, 0.0, inch, inch / 2.0])]);
    assert_eq!(
        (own[9].color, own[9].text.as_str()),
        (Some([0, 0, 0]), "on it")
    );
}

#[test]
fn notes_are_written_and_read_again() {
    let plain = open("turned.pdf");
    let before = plain.notes().unwrap().len();
    let mut all = Vec::new();
    for page in 0..plain.pages().len() {
        for (n, kind) in [
            NoteKind::Highlight,
            NoteKind::Underline,
            NoteKind::StrikeOut,
            NoteKind::Frame,
            NoteKind::Link(Target::Page(0)),
            NoteKind::Link(Target::Web("https://example.com/?q=1&b=(2)".into())),
        ]
        .into_iter()
        .enumerate()
        {
            all.push(Note {
                kind,
                places: vec![part(page, [10.0, 10.0 * n as f64, 30.0, 5.0])],
                text: "Größe 尺寸".into(),
                author: "Ann".into(),
                time: "2026-12-23T09:30:00+01:00".into(),
                color: (n < 4).then_some([0, 128, 255]),
                ..Note::default()
            });
        }
    }
    all[0].places.push(part(0, [10.0, 80.0, 10.0, 5.0]));
    let mut builder = Builder::edit(&plain);
    for note in &all {
        builder.note(note.clone()).unwrap();
    }
    let new = again(&builder);
    let read = new.notes().unwrap();
    assert_eq!(read.len(), all.len() + before);
    for own in &all {
        let near = |a: &Area, b: &Area| {
            let far = [
                a.left - b.left,
                a.top - b.top,
                a.width - b.width,
                a.height - b.height,
            ];
            a.page == b.page && far.iter().all(|n| n.abs() < 1e-3)
        };
        let is_it = |n: &&Note| {
            n.places.len() == own.places.len()
                && n.places.iter().zip(&own.places).all(|(a, b)| near(a, b))
        };
        let there = read
            .iter()
            .find(is_it)
            .unwrap_or_else(|| panic!("{own:?} {read:?}"));
        let places = own.places.clone();
        assert_eq!(
            &Note {
                places,
                ..there.clone()
            },
            own
        );
    }
    // Once more changed, all are still there; a page that goes takes the links to it along.
    let mut fewer = Builder::edit(&new);
    fewer.remove(0).unwrap();
    let left = again(&fewer).notes().unwrap();
    assert!(
        left.iter()
            .all(|n| n.kind != NoteKind::Link(Target::Page(0))),
        "{left:?}"
    );
    builder.remove(0).unwrap();
    let left = again(&builder).notes().unwrap();
    let mut own = left.iter().filter(|n| n.author == "Ann");
    assert!(own.all(|n| !matches!(n.kind, NoteKind::Link(Target::Page(_)))));
}

#[test]
fn a_comment_is_a_sign_of_one_size() {
    let mut builder = Builder::new();
    builder.add_blank(100.0, 100.0).unwrap();
    let mut own = note(NoteKind::Comment, part(0, [10.0, 20.0, 0.0, 0.0]));
    own.text = "look".into();
    builder.note(own).unwrap();
    let new = again(&builder);
    let place = new.notes().unwrap()[0].places[0];
    let size = 18.0 / 72.0 * 25.4;
    let far = [
        place.left - 10.0,
        place.top - 20.0,
        place.width - size,
        place.height - size,
    ];
    assert!(far.iter().all(|n| n.abs() < 1e-3), "{place:?}");
}

#[test]
fn an_address_has_only_letters_every_program_knows() {
    let mut builder = Builder::new();
    builder.add_blank(100.0, 100.0).unwrap();
    let to = Target::Web("https://example.com/größe a".into());
    builder
        .note(note(NoteKind::Link(to), part(0, [1.0, 1.0, 9.0, 9.0])))
        .unwrap();
    assert!(inside(&save(&builder)).contains("(https://example.com/gr%C3%B6%C3%9Fe%20a)"));
}

#[test]
fn notes_that_cannot_be_written_are_errors() {
    let mut builder = Builder::new();
    builder.add_blank(100.0, 100.0).unwrap();
    let place = part(0, [1.0, 1.0, 9.0, 9.0]);
    let mut error = |own: Note| builder.note(own).map(|_| ()).unwrap_err();
    for kind in [
        NoteKind::Other("Ink".into()),
        NoteKind::Link(Target::File("a".into())),
        NoteKind::Link(Target::Other(String::new())),
    ] {
        assert_eq!(error(note(kind, place)), Error::BadNote);
    }
    assert_eq!(error(Note::default()), Error::BadNote);
    let mut two = note(NoteKind::Frame, place);
    two.places.push(place);
    assert_eq!(error(two.clone()), Error::BadNote);
    two.kind = NoteKind::Highlight;
    two.places[1].page = 1;
    assert_eq!(error(two), Error::BadNote);
    assert_eq!(
        error(note(NoteKind::Frame, part(1, [1.0; 4]))),
        Error::NoPage(1)
    );
    assert_eq!(
        error(note(NoteKind::Link(Target::Page(7)), place)),
        Error::NoPage(7)
    );
    for bad in [
        [1.0, 1.0, 0.0, 1.0],
        [f64::NAN, 1.0, 1.0, 1.0],
        [1e9, 1.0, 1.0, 1.0],
    ] {
        assert_eq!(error(note(NoteKind::Frame, part(0, bad))), Error::BadSize);
    }
    let mut late = note(NoteKind::Frame, place);
    late.time = "tomorrow".into();
    let own = error(late);
    assert_eq!(own, Error::BadTime("tomorrow".into()));
    assert_eq!(
        (own.code(), own.to_string().as_str()),
        ("bad_time", "bad_time: tomorrow")
    );
}

#[test]
fn bookmarks_are_read_and_written_as_deep_as_they_are() {
    let lines = |pdf: &Pdf| -> Vec<(String, Option<usize>, usize)> {
        let all = pdf.bookmarks().unwrap().into_iter();
        all.map(|b| (b.title, b.page, b.level)).collect()
    };
    let say = |all: &[(&str, Option<usize>, usize)]| {
        let own = all.iter().map(|(t, p, l)| ((*t).to_owned(), *p, *l));
        own.collect::<Vec<_>>()
    };
    let noted = noted();
    let is = [
        ("One", Some(0), 0),
        ("Under", Some(1), 1),
        ("Web", None, 1),
        ("Two", Some(1), 0),
    ];
    assert_eq!(lines(&noted), say(&is));

    let mut builder = Builder::new();
    for _ in 0..4 {
        builder.add_blank(100.0, 100.0).unwrap();
    }
    for (title, page, level) in [
        ("a", 0, 0),
        ("a1", 1, 1),
        ("a11", 2, 2),
        ("a2", 2, 1),
        ("b", 3, 7),
        ("c", 3, 0),
    ] {
        builder.bookmark(title, page, level).unwrap();
    }
    // The one of b is as deep as there are lines above it.
    let all = [
        ("a", Some(0), 0),
        ("a1", Some(1), 1),
        ("a11", Some(2), 2),
        ("a2", Some(2), 1),
        ("b", Some(3), 2),
        ("c", Some(3), 0),
    ];
    assert_eq!(lines(&again(&builder)), say(&all));
    builder.remove(1).unwrap();
    let all = [
        ("a", Some(0), 0),
        ("a11", Some(1), 1),
        ("a2", Some(1), 1),
        ("b", Some(2), 2),
        ("c", Some(2), 0),
    ];
    assert_eq!(lines(&again(&builder)), say(&all));
}

#[test]
fn pages_are_called_what_they_were() {
    let noted = noted();
    assert_eq!(noted.labels().unwrap(), ["iv", "A-1"]);
    assert_eq!(open("plain.pdf").labels().unwrap()[0], "1");
    let mut builder = Builder::edit(&noted);
    assert_eq!(again(&builder).labels().unwrap(), ["iv", "A-1"]);
    builder.remove(0).unwrap();
    builder.add_blank(10.0, 10.0).unwrap().add(&noted);
    assert_eq!(again(&builder).labels().unwrap(), ["A-1", "2", "iv", "A-1"]);
    builder
        .label(1, "12")
        .unwrap()
        .label(2, "13")
        .unwrap()
        .label(3, "")
        .unwrap();
    let new = again(&builder);
    assert_eq!(new.labels().unwrap(), ["A-1", "12", "13", ""]);
    assert_eq!(builder.label(4, "x").unwrap_err(), Error::NoPage(4));
}

#[test]
fn what_a_file_says_of_itself_is_read_and_written() {
    let own = noted().about();
    let is = About {
        title: "T".into(),
        author: "é".into(),
        keywords: "a, b".into(),
        created: "2026-02-03T04:05:06+01:00".into(),
        changed: "soon".into(),
        ..About::default()
    };
    assert_eq!(own, is);
    let all = About {
        title: "1".into(),
        author: "2 尺".into(),
        subject: "3".into(),
        keywords: "4".into(),
        creator: "5".into(),
        producer: "6".into(),
        created: "2026-12-23".into(),
        changed: "2026-12-23T01:02:03Z".into(),
    };
    let options = SaveOptions {
        about: all.clone(),
        ..SaveOptions::default()
    };
    let noted = noted();
    let bytes = Builder::edit(&noted).save(&options).unwrap();
    assert_eq!(
        Pdf::open(bytes, &OpenOptions::default()).unwrap().about(),
        all
    );
    let options = SaveOptions {
        about: own,
        ..SaveOptions::default()
    };
    let error = Builder::edit(&noted).save(&options).unwrap_err();
    assert_eq!(error, Error::BadTime("soon".into()));
}
