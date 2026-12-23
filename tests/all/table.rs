//! Tables on pages: with lines, without them, over several pages.

use pdf::{Area, Builder, Error, Pdf, ReadOptions, Table, TableOptions};

use crate::drawn;

const A4: &str = "[0 0 595 842]";

fn found(pdf: &Pdf) -> Vec<Table> {
    let pages = 0..pdf.pages().len();
    pdf.tables(pages, &TableOptions::default()).unwrap()
}

fn texts(pdf: &Pdf) -> Vec<Vec<String>> {
    let mut all = found(pdf);
    assert_eq!(all.len(), 1, "{all:?}");
    all.remove(0).texts()
}

/// Words at places from the lower left, in points.
fn words(all: &[(f64, f64, &str)]) -> String {
    let word = |(x, y, text): &(f64, f64, &str)| format!("BT /F 10 Tf {x} {y} Td ({text}) Tj ET\n");
    all.iter().map(word).collect()
}

/// Rows of words below each other, from this height down.
fn rows(top: f64, step: f64, xs: &[f64], rows: &[&[&str]]) -> String {
    let mut out = String::new();
    for (n, row) in rows.iter().enumerate() {
        let y = top - n as f64 * step;
        let all: Vec<_> = xs.iter().zip(*row).map(|(x, t)| (*x, y, *t)).collect();
        out += &words(&all);
    }
    out
}

const PRICES: [&[&str]; 4] = [
    &["Code", "Article", "Price"],
    &["A-1", "Steel bolt", "12.50"],
    &["A-2", "", "3.00"],
    &["A-3", "Copper wire", "104.00"],
];

fn lined() -> String {
    let mut out = rows(706.0, 20.0, &[60.0, 160.0, 300.0], &PRICES);
    for n in 0..=4 {
        let y = 720 - n * 20;
        out += &format!("50 {y} m 380 {y} l S\n");
    }
    for x in [50, 150, 290, 380] {
        out += &format!("{x} 720 m {x} 640 l S\n");
    }
    out
}

#[test]
fn a_table_with_lines_is_read_cell_by_cell() {
    let pdf = drawn(A4, &lined());
    let all = found(&pdf);
    assert_eq!(all.len(), 1);
    let table = &all[0];
    assert_eq!((table.rows, table.columns, table.head), (4, 3, 0));
    assert_eq!(table.texts(), PRICES);
    // Empty ones are told too, each with its place: 100 by 20 points, 50 and 122 from the corner.
    assert_eq!(table.cells.len(), 12);
    let first = &table.cells[0];
    let near = |a: f64, b: f64| (a - b * 25.4 / 72.0).abs() < 0.01;
    assert!(
        near(first.place.left, 50.0) && near(first.place.top, 122.0),
        "{first:?}"
    );
    assert!(
        near(first.place.width, 100.0) && near(first.place.height, 20.0),
        "{first:?}"
    );
    assert!(near(table.places[0].width, 330.0) && near(table.places[0].height, 80.0));
}

#[test]
fn cells_that_span_are_there_once() {
    // A head over two columns, and a cell beside two rows.
    let text = words(&[
        (60.0, 706.0, "Area"),
        (200.0, 706.0, "Both years"),
        (160.0, 686.0, "2025"),
        (240.0, 686.0, "2026"),
        (60.0, 666.0, "North"),
        (160.0, 666.0, "17"),
        (240.0, 666.0, "18"),
    ]);
    let lines = "50 720 270 -60 re S 50 680 m 320 680 l S 150 720 m 150 660 l S 150 700 m 320 700 l S 235 700 m 235 660 l S ";
    let table = &found(&drawn(A4, &format!("{lines}{text}")))[0];
    let cells: Vec<_> = table
        .cells
        .iter()
        .map(|c| (c.row, c.column, c.rows, c.columns, c.text.as_str()))
        .collect();
    assert_eq!(
        cells,
        [
            (0, 0, 2, 1, "Area"),
            (0, 1, 1, 2, "Both years"),
            (1, 1, 1, 1, "2025"),
            (1, 2, 1, 1, "2026"),
            (2, 0, 1, 1, "North"),
            (2, 1, 1, 1, "17"),
            (2, 2, 1, 1, "18"),
        ]
    );
    assert_eq!(table.texts()[0], ["Area", "Both years", ""]);
}

#[test]
fn a_table_without_lines_is_told_by_its_words() {
    let title = words(&[(
        60.0,
        740.0,
        "All that we have in our store at the end of this year",
    )]);
    let text = rows(706.0, 14.0, &[60.0, 160.0, 300.0], &PRICES);
    let pdf = drawn(A4, &(title + &text));
    assert_eq!(texts(&pdf), PRICES);
    let only_lined = TableOptions {
        only_lined: true,
        ..TableOptions::default()
    };
    assert_eq!(pdf.tables(0..1, &only_lined).unwrap(), []);
}

#[test]
fn lines_only_across_leave_the_columns_to_the_words() {
    let mut text = rows(706.0, 20.0, &[60.0, 160.0, 300.0], &PRICES);
    for n in 0..=4 {
        // Thin boxes, as many programs draw their lines.
        text += &format!("50 {} 330 0.5 re f\n", 720 - n * 20);
    }
    assert_eq!(texts(&drawn(A4, &text)), PRICES);
}

#[test]
fn text_of_several_lines_stays_in_its_cell() {
    let text = rows(
        706.0,
        12.0,
        &[60.0, 100.0, 300.0],
        &[
            &["No.", "Article", "Price"],
            &["1", "A long lamp for the desk", "12.50"],
            &["", "with two bulbs", ""],
            &["2", "Chair", "3.00"],
            &["3", "Table", "4.00"],
        ],
    );
    assert_eq!(
        texts(&drawn(A4, &text))[1],
        ["1", "A long lamp for the desk\nwith two bulbs", "12.50"]
    );
}

#[test]
fn a_page_that_was_turned_reads_the_same() {
    let pdf = drawn(A4, &lined());
    let mut turned = Builder::edit(&pdf);
    turned.turn(0, 1).unwrap();
    let table = &found(&crate::again(&turned))[0];
    assert_eq!(table.texts(), PRICES);
    // Its first cell stands at the upper right now, lying: 20 wide, 100 high.
    let place = table.cells[0].place;
    let points =
        [place.left, place.top, place.width, place.height].map(|n| (n * 72.0 / 25.4).round());
    assert_eq!(points, [842.0 - 122.0 - 20.0, 50.0, 20.0, 100.0]);
}

/// Pages that go on with the same table, each with its head and a number at its foot.
fn long() -> Pdf {
    let page = |rest: &[&[&str]], n: usize| {
        let mut all: Vec<&[&str]> = vec![&["Day", "Text", "Amount"]];
        all.extend(rest);
        let foot = words(&[(60.0, 40.0, &format!("Page {n}"))]);
        drawn(
            A4,
            &(rows(760.0, 14.0, &[60.0, 160.0, 300.0], &all) + &foot),
        )
    };
    let first = page(
        &[
            &["1", "Rent", "700.00"],
            &["2", "Water", "80.00"],
            &["3", "Light", "60.00"],
        ],
        1,
    );
    let second = page(
        &[
            &["4", "Rent", "710.00"],
            &["5", "Water", "81.00"],
            &["6", "Light", "61.00"],
        ],
        2,
    );
    let mut both = Builder::new();
    both.add(&first);
    both.add(&second);
    crate::again(&both)
}

#[test]
fn a_table_goes_on_over_pages_with_its_head_once() {
    let pdf = long();
    let all = found(&pdf);
    assert_eq!(all.len(), 1);
    assert_eq!((all[0].rows, all[0].head, all[0].places.len()), (7, 1, 2));
    let days: Vec<String> = all[0].texts().into_iter().map(|r| r[0].clone()).collect();
    assert_eq!(days, ["Day", "1", "2", "3", "4", "5", "6"]);
    assert_eq!(all[0].cells.last().unwrap().place.page, 1);

    let apart = TableOptions {
        over_pages: false,
        ..TableOptions::default()
    };
    let all = pdf.tables(0..2, &apart).unwrap();
    assert_eq!(all.iter().map(|t| t.rows).collect::<Vec<_>>(), [4, 4]);
}

#[test]
fn where_to_look_can_be_said() {
    // Two tables one below the other: only the lower one is wanted, and its columns are told.
    let text = rows(706.0, 14.0, &[60.0, 160.0, 300.0], &PRICES)
        + &rows(306.0, 14.0, &[60.0, 90.0, 300.0], &PRICES);
    let pdf = drawn(A4, &text);
    let options = TableOptions {
        within: Some(Area {
            page: 0,
            left: 0.0,
            top: 180.0,
            width: 210.0,
            height: 60.0,
        }),
        columns: vec![30.0, 90.0],
        ..TableOptions::default()
    };
    let all = pdf.tables(0..1, &options).unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].texts(), PRICES);
}

#[test]
fn text_and_lists_are_no_tables() {
    let long = "and so it goes on for the whole of the line, as text does here";
    let column = |x: f64| -> Vec<(f64, f64, &str)> {
        (0..20)
            .map(|n| {
                (
                    x,
                    700.0 - 12.0 * f64::from(n),
                    "words that go on and on in one",
                )
            })
            .collect()
    };
    let two = words(&column(50.0)) + &words(&column(310.0));
    assert_eq!(found(&drawn(A4, &two)), []);
    let list: String = (0..6)
        .map(|n| {
            words(&[
                (50.0, 700.0 - 14.0 * f64::from(n), &format!("{}.", n + 1)),
                (80.0, 700.0 - 14.0 * f64::from(n), long),
            ])
        })
        .collect();
    assert_eq!(found(&drawn(A4, &list)), []);
    // Two frames with one text each.
    let frames = format!(
        "50 700 200 50 re S 50 600 200 50 re S {}",
        words(&[(60.0, 720.0, "One"), (60.0, 620.0, "Two")])
    );
    assert_eq!(found(&drawn(A4, &frames)), []);
}

#[test]
fn what_cannot_be_read_is_an_error() {
    let pdf = drawn(A4, &lined());
    let options = TableOptions::default();
    assert_eq!(pdf.tables(1..2, &options), Err(Error::NoPage(1)));
    let few = TableOptions {
        read: ReadOptions {
            letters: 10,
            ..ReadOptions::default()
        },
        ..options
    };
    assert_eq!(
        pdf.tables(0..1, &few),
        Err(Error::TooLarge(pdf::Limit::Letters))
    );
}

#[test]
fn a_drawing_of_very_many_lines_ends() {
    let mut text = String::new();
    for n in 0..3000 {
        let at = f64::from(n) * 0.2;
        text += &format!("{at} 0 m {at} 800 l S 0 {at} m 590 {at} l S\n");
    }
    let start = std::time::Instant::now();
    let _ = found(&drawn(A4, &text));
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}
