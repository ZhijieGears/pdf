//! Where the text of fields stands, as it is read from the pages again.

use pdf::{Builder, FillOptions, Flatten, OpenOptions, Pdf, ReadOptions, Value, Word};

use crate::again;
use crate::form::{at, fields, text, with};

/// What stands on the page when this is filled in and made part of it.
fn words(pdf: &Pdf, values: &[(&str, Value)], options: FillOptions) -> Vec<Word> {
    let mut builder = Builder::edit(pdf);
    let options = FillOptions {
        flatten: Flatten::All,
        ..options
    };
    builder.fill(values, &options).unwrap();
    again(&builder).words(0, &ReadOptions::default()).unwrap()
}

fn one(says: &str, value: &str) -> Vec<Word> {
    words(
        &fields(&[says]),
        &[("a", value.into())],
        FillOptions::default(),
    )
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.3
}

#[test]
fn text_stands_to_its_side_and_in_the_middle() {
    // The field goes from 10 to 70 mm and from 5 to 15 mm.
    let place = |side: u8| {
        let all = one(&format!("/FT/Tx/T(a)/Q {side}/DA(/Helv 12 Tf 0 g)"), "Oslo");
        assert_eq!((all.len(), all[0].size.round() as i64), (1, 12));
        let middle = all[0].top + all[0].height / 2.0;
        assert!((middle - 10.0).abs() < 1.0, "{middle}");
        (all[0].left, all[0].left + all[0].width)
    };
    let pad = 2.0 / 72.0 * 25.4;
    assert!(close(place(0).0, 10.0 + pad), "{:?}", place(0));
    assert!(close(place(1).0 + place(1).1, 80.0), "{:?}", place(1));
    assert!(close(place(2).1, 70.0 - pad), "{:?}", place(2));
}

#[test]
fn text_is_as_large_as_fits() {
    let size = |says: &str, value: &str| one(&format!("/FT/Tx/T(a){says}"), value)[0].size;
    let short = size("", "Oslo");
    assert!((20.0..28.0).contains(&short), "{short}");
    // From the top of an `f` to the foot of a `g` there is room to the frame, 10 mm apart.
    assert!(short * (0.94 + 0.21) < 0.95 * 28.346, "{short}");
    let long = size("", "Llanfairpwllgwyngyllgogerychwyrndrobwll");
    assert!((5.0..12.0).contains(&long), "{long}");
    // What the file says is made smaller only if it has to be.
    assert_eq!(size("/DA(/Helv 9 Tf 0 g)", "Oslo").round(), 9.0);
    let many = size("/Ff 4096", "Oslo\nRome\nParis\nBern\nWien");
    assert!((4.0..6.0).contains(&many), "{many}");
}

#[test]
fn long_lines_are_broken_between_words() {
    let file = with(
        "/Fields[10 0 R]",
        &["<</Subtype/Widget/FT/Tx/T(a)/Ff 4096/DA(/Helv 10 Tf 0 g)/F 4/Rect[0 0 120 200]>>"],
    );
    let all = words(
        &file,
        &[("a", "one two three four five six seven\neight".into())],
        FillOptions::default(),
    );
    let text: Vec<&str> = all.iter().map(|w| w.text.as_str()).collect();
    assert_eq!(text.join(" "), "one two three four five six seven eight");
    let mut lines: Vec<f64> = all.iter().map(|w| w.top).collect();
    lines.dedup();
    assert_eq!(lines.len(), 3);
    let last = all.last().unwrap();
    assert!(close(last.left, all[0].left));
    assert!(all.iter().all(|w| w.left + w.width < 120.0 / 72.0 * 25.4));
}

#[test]
fn each_letter_has_a_box_of_its_own() {
    let comb = |side: u8| {
        let says = format!("/FT/Tx/T(a)/MaxLen 6/Ff 16777216/Q {side}/DA(/Helv 12 Tf 0 g)");
        let all = one(&says, "1234");
        let text: String = all.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(text, "1234");
        all.iter()
            .map(|w| w.left + w.width / 2.0)
            .collect::<Vec<_>>()
    };
    let places = |first: usize| (first..first + 4).map(|n| 15.0 + 10.0 * n as f64);
    for (side, first) in [(0, 0), (1, 1), (2, 2)] {
        let made = comb(side);
        assert!(
            made.iter().zip(places(first)).all(|(a, b)| close(*a, b)),
            "{side}: {made:?}"
        );
    }
}

#[test]
fn what_is_turned_is_filled_in_turned() {
    let says = |turn: u16| format!("/FT/Tx/T(a)/DA(/Helv 12 Tf 0 g)/MK<</R {turn}>>");
    for (turn, own) in [(0, 0.0), (90, 90.0), (180, 180.0), (270, 270.0)] {
        let all = one(&says(turn), "Oslo");
        let is = all[0].turn.rem_euclid(360.0);
        assert!(close(is, own), "{turn}: {is}");
        let (x, y) = (all[0].left, all[0].top);
        assert!((10.0..70.0).contains(&x) && (5.0..15.0).contains(&y));
    }
    // A form for a page that lies: its fields are turned the other way, and are read straight.
    let file = text("/Fields[10 0 R]", "/Rotate 90", &[&at(5.0, &says(90))]);
    let file = Pdf::open(file, &OpenOptions::default()).unwrap();
    let all = words(&file, &[("a", "Oslo".into())], FillOptions::default());
    assert!(close(all[0].turn.rem_euclid(360.0), 0.0), "{}", all[0].turn);
    assert!((85.0..95.0).contains(&all[0].left));
}

#[test]
fn the_label_is_seen_and_the_value_kept() {
    let all = one(
        "/FT/Ch/Ff 131072/T(a)/Opt[[(DE)(Germany)][(PT)(Portugal)]]",
        "DE",
    );
    assert_eq!(all[0].text, "Germany");
    let list = one(
        "/FT/Ch/T(a)/DA(/Helv 8 Tf 0 g)/Opt[(one)(two)(three)(four)(five)(six)]",
        "five",
    );
    assert!(list.iter().any(|w| w.text == "five"));
}

#[test]
fn the_typeface_of_the_form_is_used_for_what_it_has() {
    // Its codes are its own: `!` is an A there, and it has no more than that.
    let says = "/FT/Tx/T(a)/DA(/Odd 10 Tf 0 g)";
    let form = "/Fields[10 0 R]/DR<</Font<</Odd 11 0 R/Helv 5 0 R>>>>";
    let odd = "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/FirstChar 33/LastChar 33/Widths[900]/Encoding<</Differences[33/A]>>>>";
    let file = with(form, &[&at(5.0, says), odd]);
    let mut builder = Builder::edit(&file);
    let options = FillOptions::default();
    builder.fill(&[("a", "AA".into())], &options).unwrap();
    assert!(crate::inside(&crate::save(&builder)).contains("<2121>"));
}

#[test]
fn a_value_nobody_can_draw_is_still_read() {
    // There is no typeface for it here, and what cannot be drawn must not go unsaid.
    let file = fields(&["/FT/Tx/T(a)/V<FEFF5F204E09>"]);
    let words = file.words(0, &ReadOptions::default()).unwrap();
    let said: Vec<_> = words.iter().map(|w| (w.text.as_str(), w.hidden)).collect();
    assert_eq!(said, [("张三", true)]);
}

#[cfg(feature = "typefaces")]
mod typefaces {
    use pdf::{Error, Place, SaveOptions, Stamp, Typefaces};

    use super::*;
    use crate::{bytes, inside, open};

    /// Typefaces of boxes: a wide one of any weight that draws what is Arabic joined, and one of the other kind.
    fn boxes() -> Typefaces {
        Typefaces::new([bytes("boxes.ttf"), bytes("boxes.otf")]).unwrap()
    }

    fn with_boxes<'a>(pdf: &'a Pdf, families: &[&str]) -> Builder<'a> {
        let mut builder = Builder::edit(pdf);
        builder.typefaces(&boxes().starting_with(families).unwrap());
        builder
    }

    fn seen(mut builder: Builder<'_>, values: &[(&str, Value)]) -> Vec<Word> {
        let options = FillOptions {
            flatten: Flatten::All,
            ..FillOptions::default()
        };
        builder.fill(values, &options).unwrap();
        again(&builder).words(0, &ReadOptions::default()).unwrap()
    }

    #[test]
    fn letters_the_form_lacks_come_from_those_given() {
        let file = fields(&["/FT/Tx/T(a)", "/FT/Tx/T(b)"]);
        assert_eq!(boxes().families(), ["Boxes", "Fine Boxes"]);
        let values = [("a", "张三公司。".into()), ("b", "Zoë".into())];
        for (families, kind) in [(&[][..], "/FontFile2"), (&["Fine Boxes"], "/FontFile3")] {
            let mut builder = with_boxes(&file, families);
            builder.fill(&values, &FillOptions::default()).unwrap();
            let made = save(&builder);
            let all = inside(&made);
            assert_eq!(all.matches("/FontFile").count(), 1);
            assert!(all.contains(kind));
            let form = Pdf::open(made, &OpenOptions::default()).unwrap();
            let own = form.fields().unwrap();
            assert_eq!(own[0].value, "张三公司。".into());
            assert_eq!(own[1].value, "Zoë".into());
            let seen = seen(with_boxes(&file, families), &values);
            assert_eq!(seen[0].text, "张三公司。");
            assert_eq!(seen[1].text, "Zoë");
        }
    }

    fn save(builder: &Builder<'_>) -> Vec<u8> {
        builder.save(&SaveOptions::default()).unwrap()
    }

    #[test]
    fn only_the_letters_used_go_into_the_file() {
        let file = fields(&["/FT/Tx/T(a)"]);
        let widths = |value: &str| {
            let mut builder = with_boxes(&file, &[]);
            let values = [("a", value.into())];
            builder.fill(&values, &FillOptions::default()).unwrap();
            let all = inside(&save(&builder));
            let from = all.find("/W[0 [").unwrap() + 6;
            all[from..].split(']').next().unwrap().to_owned()
        };
        // Of the weight of plain text, though the file begins with the lightest.
        assert_eq!(widths("张张"), "0 1188");
        assert_eq!(widths("张b三"), "0 1188 594 1188");
    }

    #[test]
    fn letters_that_join_are_joined() {
        let file = fields(&["/FT/Tx/T(a)/DA(/Helv 10 Tf 0 g)"]);
        let mut builder = with_boxes(&file, &[]);
        let values = [("a", "ببب با".into())];
        builder.fill(&values, &FillOptions::default()).unwrap();
        let all = inside(&save(&builder));
        // Drawn from the right: the last letter first. Each shape differs by where in its word it stands.
        eprintln!(
            "{}",
            all.chars().filter(|c| c.is_ascii()).collect::<String>()
        );
        let from = all.find("Td [<").unwrap() + 5;
        let codes: String = all[from..]
            .split(">]")
            .next()
            .unwrap()
            .chars()
            .filter(char::is_ascii_hexdigit)
            .collect();
        assert_eq!(codes.len(), 6 * 4);
        let mut own: Vec<&str> = codes
            .as_bytes()
            .chunks(4)
            .map(|c| std::str::from_utf8(c).unwrap())
            .collect();
        let first = (own[1], own[5]);
        assert_eq!(first.0, first.1, "both words begin alike");
        own.sort_unstable();
        own.dedup();
        assert_eq!(own.len(), 5);
        assert_eq!(crate::form::value(&again(&builder), "a"), "ببب با".into());
    }

    #[test]
    fn typefaces_that_are_none_are_told() {
        let error = Typefaces::new([bytes("boxes.ttf"), bytes("plain.pdf")]).unwrap_err();
        assert_eq!(error, Error::BadFont(1));
        let file = fields(&["/FT/Tx/T(a)"]);
        let error = boxes().starting_with(&["Boxes", "Songs"]).unwrap_err();
        assert_eq!(error, Error::BadFont(1));
        let values = [("a", "字".into())];
        let error = with_boxes(&file, &[]).fill(&values, &FillOptions::default());
        assert_eq!(
            error.unwrap_err().to_string(),
            "bad_fields\na: no_letters: 字"
        );
    }

    #[test]
    fn a_form_made_elsewhere_takes_any_letters() {
        let form = open("form.pdf");
        let seen = seen(with_boxes(&form, &[]), &[("f0", "张三".into())]);
        assert!(seen.iter().any(|w| w.text == "张三"));
    }

    #[test]
    fn values_nobody_has_drawn_are_drawn_with_them_wherever_a_form_goes() {
        // The fault of 0.2: empty boxes on the page, and nothing said so.
        let file = fields(&["/FT/Tx/T(a)/V<FEFF5F204E09>"]);
        let blank = open("plain.pdf");
        let mut joined = Builder::new();
        joined.typefaces(&boxes()).add(&file);
        let mut put = Builder::edit(&blank);
        put.typefaces(&boxes())
            .stamp(0, Stamp::Page(&file, 0), &Place::default())
            .unwrap();
        for builder in [joined, put] {
            let words = again(&builder).words(0, &ReadOptions::default()).unwrap();
            assert!(words.iter().any(|w| w.text == "张三" && !w.hidden));
        }
    }

    #[test]
    fn letters_right_to_left_are_not_said_to_differ() {
        let file = fields(&["/FT/Tx/T(a)", "/FT/Tx/T(b)"]);
        let mut builder = with_boxes(&file, &[]);
        let values = [("a", "张三 abc".into()), ("b", "ببب".into())];
        builder.fill(&values, &FillOptions::default()).unwrap();
        let told = again(&builder).differing().unwrap();
        assert!(told.iter().all(|d| d.field == "b" && d.shown.is_none()));
    }

    #[test]
    fn spoilt_typefaces_are_used_or_refused() {
        let form = open("order.pdf");
        let mut chance = crate::broken::Chance(0xF0E7_1234_5678_9ABC);
        let mut used = 0;
        for good in [bytes("boxes.ttf"), bytes("boxes.otf")] {
            for _ in 0..1500 {
                let spoilt = crate::broken::spoil(&good, &mut chance);
                let Ok(typefaces) = Typefaces::new([spoilt]) else {
                    continue;
                };
                let mut builder = Builder::edit(&form);
                builder.typefaces(&typefaces);
                let values = [("notes", "张三 A ببا".into())];
                if builder.fill(&values, &FillOptions::default()).is_ok() {
                    save(&builder);
                    used += 1;
                }
            }
        }
        assert!(used > 300, "only {used} used");
    }
}
