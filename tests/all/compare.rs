//! Which words of two files differ.

use pdf::{Comparison, OpenOptions, Pdf, ReadOptions};

use crate::{made, stream};

/// Pages of lines, each with where it stands in points from the lower left.
fn pages(all: &[Vec<(f64, f64, String)>]) -> Pdf {
    let count = all.len();
    let kids: String = (0..count).map(|n| format!("{} 0 R ", 10 + 2 * n)).collect();
    let mut objects = vec![
        "<</Type/Catalog/Pages 3 0 R>>".to_owned(),
        "<<>>".to_owned(),
        format!("<</Type/Pages/Kids[{kids}]/Count {count}>>"),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>".to_owned(),
    ];
    objects.resize(9, "null".to_owned());
    for (n, lines) in all.iter().enumerate() {
        objects.push(format!(
            "<</Type/Page/Parent 3 0 R/MediaBox[0 0 400 400]/Contents {} 0 R/Resources<</Font<</F 4 0 R>>>>>>",
            11 + 2 * n
        ));
        let lines = lines
            .iter()
            .map(|(x, y, t)| format!("BT /F 10 Tf {x} {y} Td ({t}) Tj ET\n"));
        objects.push(stream("", &lines.collect::<String>()));
    }
    let objects: Vec<&str> = objects.iter().map(String::as_str).collect();
    Pdf::open(made(&objects), &OpenOptions::default()).unwrap()
}

/// A text laid out in lines of so many letters, so many to a page, with a header and a footer.
fn laid(text: &str, wide: usize, lines: usize) -> Pdf {
    let mut rows = vec![String::new()];
    for word in text.split(' ') {
        if rows.last().unwrap().len() + word.len() > wide {
            rows.push(String::new());
        }
        let row = rows.last_mut().unwrap();
        if !row.is_empty() {
            row.push(' ');
        }
        row.push_str(word);
    }
    let count = rows.len().div_ceil(lines);
    let page = |(n, rows): (usize, &[String])| {
        let mut own = vec![(50.0, 380.0, "Contract 17 of the Example Ltd".to_owned())];
        own.extend(
            rows.iter()
                .enumerate()
                .map(|(k, r)| (50.0, 350.0 - 14.0 * k as f64, r.clone())),
        );
        own.push((180.0, 20.0, format!("Page {} of {count}", n + 1)));
        own
    };
    pages(&rows.chunks(lines).enumerate().map(page).collect::<Vec<_>>())
}

fn text(count: usize) -> Vec<String> {
    let words = [
        "the", "buyer", "pays", "a", "price", "of", "goods", "and", "delivers", "to",
    ];
    (0..count)
        .map(|n| {
            if n % 7 == 3 {
                format!("item{n}")
            } else {
                words[n * n % 10].to_owned()
            }
        })
        .collect()
}

fn told(old: &Pdf, new: &Pdf) -> Vec<(String, String)> {
    let all = old.compare(new, &ReadOptions::default()).unwrap().changes;
    all.into_iter().map(|c| (c.old, c.new)).collect()
}

fn pair(a: &str, b: &str) -> (String, String) {
    (a.to_owned(), b.to_owned())
}

#[test]
fn only_what_changed_is_told_however_the_lines_run() {
    let mut words = text(600);
    let old = laid(&words.join(" "), 50, 20);
    assert_eq!(told(&old, &old), []);
    // The same number of pages, other lines.
    let other = laid(&words.join(" "), 47, 22);
    assert_eq!(old.pages().len(), other.pages().len());
    assert_eq!(told(&old, &other), []);
    words[100] = "changed".into();
    words.splice(300..303, []);
    words.insert(450, "one".into());
    words.insert(451, "more".into());
    let was = text(600);
    let new = laid(&words.join(" "), 47, 22);
    let all = [
        pair(&was[100], "changed"),
        pair(&was[300..303].join(" "), ""),
        pair("", "one more"),
    ];
    assert_eq!(told(&old, &new), all);
    // The other way round.
    let back: Vec<_> = all.iter().map(|(a, b)| pair(b, a)).collect();
    assert_eq!(told(&new, &old), back);
}

#[test]
fn headers_and_page_numbers_are_compared_by_themselves() {
    let words = text(600).join(" ");
    let (old, new) = (laid(&words, 50, 20), laid(&words, 50, 14));
    let all = told(&old, &new);
    // Each page says how many there are, and there are more: nothing is said of the text.
    assert!(new.pages().len() > old.pages().len());
    assert!(
        all.iter()
            .all(|(a, b)| !a.contains("item") && !b.contains("item")),
        "{all:?}"
    );
    assert!(all.iter().any(|(_, b)| b.contains("Contract 17")));
}

#[test]
fn places_are_told_in_both() {
    let line = |y: f64, t: &str| (50.0, y, t.to_owned());
    let old = pages(&[vec![
        line(300.0, "The price is 100 EUR"),
        line(286.0, "without tax."),
    ]]);
    let new = pages(&[
        vec![line(300.0, "Terms")],
        vec![
            line(200.0, "The price is 1200 USD"),
            line(186.0, "with tax."),
        ],
    ]);
    let all = old.compare(&new, &ReadOptions::default()).unwrap().changes;
    let [first, second] = &all[..] else {
        panic!("{all:?}")
    };
    assert_eq!(
        (second.old.as_str(), second.new.as_str()),
        ("100 EUR without", "1200 USD with")
    );
    assert_eq!((first.new.as_str(), first.old.as_str()), ("Terms", ""));
    let (was, is) = (&second.old_places, &second.new_places);
    assert_eq!((was.len(), is.len(), was[0].page, is[0].page), (2, 2, 0, 1));
    // By the widths of Helvetica 100 begins 54.46 points after the line does, and is 40.57 long with EUR.
    let mm = 25.4 / 72.0;
    let near = |a: f64, b: f64| (a - b * mm).abs() < 0.05;
    assert!(
        near(was[0].left, 50.0 + 54.46) && near(was[0].width, 40.56),
        "{was:?}"
    );
    assert!(near(was[0].top, 400.0 - 308.0) && near(was[1].left, 50.0));
    // What was put in before all else would stand before the first word of the older file.
    let [gap] = first.old_places[..] else {
        panic!("{first:?}")
    };
    assert!(near(gap.left + gap.width, 50.0) && near(gap.top, 92.0) && gap.width < 1.0);
}

/// Lines below each other.
fn lines(all: &[&str]) -> Pdf {
    let line = |(n, t): (usize, &&str)| (50.0, 350.0 - 14.0 * n as f64, (*t).to_owned());
    pages(&[all.iter().enumerate().map(line).collect()])
}

#[test]
fn what_was_taken_out_has_a_place_in_the_newer_file() {
    let old = lines(&[
        "The seller delivers.",
        "He repairs faults.",
        "The buyer pays.",
    ]);
    let new = lines(&["The seller delivers.", "The buyer pays."]);
    let all = old.compare(&new, &ReadOptions::default()).unwrap().changes;
    let [change] = &all[..] else {
        panic!("{all:?}")
    };
    assert_eq!((&*change.old, &*change.new), ("He repairs faults.", ""));
    // Right behind `delivers.`, as high as that.
    let words = new.words(0, &ReadOptions::default()).unwrap();
    let before = words.iter().find(|w| w.text == "delivers.").unwrap();
    let [gap] = change.new_places[..] else {
        panic!("{change:?}")
    };
    assert!((gap.left - before.left - before.width).abs() < 0.01 && gap.width > 0.0);
    assert_eq!((gap.top, gap.height), (before.top, before.height));
}

#[test]
fn changes_are_cut_where_sentences_begin() {
    let old = lines(&[
        "The seller delivers in two weeks.",
        "The seller repairs faults.",
        "The buyer pays.",
    ]);
    let new = lines(&["The seller delivers in two weeks.", "The buyer pays."]);
    let whole = pair("The seller repairs faults.", "");
    assert_eq!(told(&old, &new), std::slice::from_ref(&whole));
    assert_eq!(told(&new, &old), [(whole.1, whole.0)]);
}

#[test]
fn a_clause_and_the_numbers_after_it_are_changes_of_their_own() {
    let old = lines(&[
        "3. Warranty",
        "The seller answers for two years, and repairs faults.",
        "4. Court",
        "All is settled in Lisbon.",
    ]);
    let new = lines(&[
        "3. Warranty",
        "The seller answers for two years.",
        "4. Secrecy",
        "Nobody tells the price.",
        "5. Court",
        "All is settled in Lisbon.",
    ]);
    assert_eq!(
        told(&old, &new),
        [
            pair("years, and repairs faults.", "years."),
            pair("", "4. Secrecy Nobody tells the price."),
            pair("4.", "5."),
        ]
    );
    assert_eq!(
        told(&new, &old),
        [
            pair("years.", "years, and repairs faults."),
            pair("4. Secrecy Nobody tells the price.", ""),
            pair("5.", "4."),
        ]
    );
}

#[test]
fn pages_nobody_can_compare_are_told() {
    let (text, scan) = (
        lines(&["The price is 100 EUR"]),
        crate::blackout::scan("0 0 400 400"),
    );
    let compare = |a: &Pdf, b: &Pdf| a.compare(b, &ReadOptions::default()).unwrap();
    assert_eq!(compare(&text, &text), Comparison::default());
    let both = compare(&scan, &scan);
    assert_eq!(
        (both.changes.len(), both.old_unread, both.new_unread),
        (0, vec![0], vec![0])
    );
    let one = compare(&text, &scan);
    assert_eq!(
        (one.changes.len(), one.old_unread, one.new_unread),
        (1, vec![], vec![0])
    );
}

#[test]
fn words_parted_at_the_end_of_a_line_are_whole() {
    let line = |y: f64, t: &str| (50.0, y, t.to_owned());
    let whole = pages(&[vec![line(300.0, "a different well-known name")]]);
    let parted = pages(&[vec![
        line(300.0, "a dif-"),
        line(286.0, "ferent well-"),
        line(272.0, "known name"),
    ]]);
    assert_eq!(told(&whole, &parted), []);
    assert_eq!(told(&parted, &whole), []);
    let other = pages(&[vec![line(300.0, "a dif- ferent well-known name")]]);
    assert_eq!(told(&whole, &other), [pair("different", "dif- ferent")]);
}
