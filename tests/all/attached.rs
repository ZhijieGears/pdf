//! Files inside a file.

use pdf::{Attachment, Builder, Error, OpenOptions, Pdf, Relation};

use crate::{again, inside, made, open, save, stream};

fn attachment(name: &str, bytes: &[u8]) -> Attachment {
    Attachment {
        name: name.into(),
        media_type: "text/csv".into(),
        bytes: bytes.into(),
        ..Attachment::default()
    }
}

fn names(pdf: &Pdf) -> Vec<String> {
    pdf.attachments()
        .unwrap()
        .into_iter()
        .map(|a| a.name)
        .collect()
}

#[test]
fn files_are_put_in_and_taken_out() {
    let plain = open("plain.pdf");
    let mut builder = Builder::edit(&plain);
    let large = vec![b'x'; 100_000];
    let all = [
        attachment("Größen.csv", &large),
        attachment("b.csv", b"1;2\n"),
        attachment("a", b""),
    ];
    for one in &all {
        builder.attach(one.clone());
    }
    let bytes = save(&builder);
    assert!(bytes.len() < 10_000);
    let with = again(&builder);
    let mut found = with.attachments().unwrap();
    found.sort_by_key(|a| a.name.len());
    assert_eq!(found, [&all[2], &all[1], &all[0]].map(Clone::clone));
    // They are found by names in order, as programs look for them.
    let text = inside(&bytes);
    let (_, list) = text.split_once("/EmbeddedFiles").unwrap();
    assert!(list.starts_with("<</Names[(a)"));
    assert!(list.find("(b.csv)") < list.find("<FEFF"));

    // Of a file that has some: one is replaced, one goes.
    let mut builder = Builder::edit(&with);
    builder
        .attach(attachment("b.csv", b"3"))
        .detach("a")
        .unwrap();
    let now = again(&builder);
    assert_eq!(names(&now).len(), 2);
    let own = now.attachments().unwrap();
    assert!(own.contains(&attachment("b.csv", b"3")) && own.contains(&all[0]));
    let mut none = Builder::edit(&now);
    none.detach("b.csv").unwrap().detach("Größen.csv").unwrap();
    assert!(!inside(&save(&none)).contains("EmbeddedFile"));

    // What was put in goes out again; what is not there cannot.
    let mut builder = Builder::edit(&plain);
    builder.attach(all[1].clone()).detach("b.csv").unwrap();
    let error = Error::NoAttachment("b.csv".into());
    assert_eq!(builder.detach("b.csv").unwrap_err(), error);
    assert_eq!(error.to_string(), "no_attachment: b.csv");
    assert!(names(&again(&builder)).is_empty());
    builder
        .attach(all[1].clone())
        .attach(attachment("b.csv", b"4"));
    assert_eq!(
        again(&builder).attachments().unwrap(),
        [attachment("b.csv", b"4")]
    );
}

#[test]
fn what_else_the_names_say_stays() {
    // Two files under one key, a list that also says where links lead, and files that belong to the whole.
    let file = made(&[
        "<</Type/Catalog/Pages 3 0 R/AF[6 0 R 7 0 R]/Names<</Dests<</Names[(here)[4 0 R/Fit]]>>/EmbeddedFiles<</Names[(one)6 0 R(two)7 0 R]>>>>>>",
        "<<>>",
        "<</Type/Pages/Kids[4 0 R]/Count 1>>",
        "<</Type/Page/Parent 3 0 R/MediaBox[0 0 100 100]>>",
        &stream("/Type/EmbeddedFile", "one is 11"),
        "<</Type/Filespec/F(first)/EF<</F 5 0 R>>>>",
        "<</Type/Filespec/F(second)/EF<</F 8 0 R>>>>",
        &stream("/Type/EmbeddedFile", "two is 22"),
    ]);
    let pdf = Pdf::open(file, &OpenOptions::default()).unwrap();
    let mut builder = Builder::edit(&pdf);
    // Its name is the key of another.
    builder
        .attach(attachment("two", b"33"))
        .detach("first")
        .unwrap();
    let text = inside(&save(&builder));
    assert!(!text.contains("one is 11") && text.contains("two is 22"));
    assert!(
        text.contains("(here)") && text.contains("(two_2)"),
        "{text}"
    );
    let now = again(&builder);
    assert_eq!(names(&now), ["second", "two"]);
    // Files of another file are not there by themselves.
    let mut joined = Builder::new();
    joined.add(&pdf);
    assert!(names(&again(&joined)).is_empty());
    joined.attach(pdf.attachments().unwrap().remove(1));
    assert_eq!(names(&again(&joined)), ["second"]);
}

#[test]
fn what_a_file_is_to_the_pages_is_said() {
    let plain = open("plain.pdf");
    let invoice = Attachment {
        name: "factur-x.xml".into(),
        media_type: "text/xml".into(),
        description: "The invoice as data".into(),
        relation: Relation::Alternative,
        bytes: b"<x/>".to_vec(),
    };
    let own = Attachment {
        name: "own.json".into(),
        relation: Relation::Other("Schema".into()),
        ..Attachment::default()
    };
    let mut builder = Builder::edit(&plain);
    builder.attach(invoice.clone()).attach(own.clone());
    builder.attach(attachment("c", b""));
    let with = again(&builder);
    let mut all = with.attachments().unwrap();
    all.sort_by_key(|a| a.name.len());
    assert_eq!(all, [attachment("c", b""), own, invoice]);
    // The catalogue names those that say it, once each, whatever is done to them later.
    let named = |builder: &Builder<'_>| {
        let text = inside(&save(builder));
        let list = text.split_once("/AF[").map(|(_, l)| l.to_owned());
        list.map_or(0, |l| l.split_once(']').unwrap().0.matches(" R").count())
    };
    assert_eq!(named(&builder), 2);
    let mut later = Builder::edit(&with);
    later.attach(Attachment {
        relation: Relation::Data,
        ..attachment("factur-x.xml", b"<y/>")
    });
    assert_eq!(named(&later), 2);
    later
        .detach("factur-x.xml")
        .unwrap()
        .detach("own.json")
        .unwrap();
    assert_eq!(named(&later), 0);
}
