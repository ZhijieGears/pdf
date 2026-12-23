//! What is seen of the fields in the end, what is not, and what is told of it.

use pdf::{
    Builder, Differing, Error, FieldFault, FieldKind, FillOptions, Filled, Flatten, OpenOptions,
    Pdf, Place, SaveOptions, Stamp, Value, Why,
};

use crate::form::{at, fields, text, value, with};
use crate::{again, inside, open, save};

fn flat() -> FillOptions {
    FillOptions {
        flatten: Flatten::All,
        ..FillOptions::default()
    }
}

fn filled(pdf: &Pdf, values: &[(&str, Value)], options: &FillOptions) -> (Filled, String) {
    let mut builder = Builder::edit(pdf);
    let filled = builder.fill(values, options).unwrap();
    (filled, inside(&save(&builder)))
}

const LOOK: &str = "<</Subtype/Form/BBox[0 0 14 14]/Length 11>>stream\n0 0 9 9 re f\nendstream ";

#[test]
fn letters_nobody_can_draw_are_told_wherever_a_form_goes() {
    // 张三 in a file that leaves drawing it to others.
    let says = "/FT/Tx/T(name)/V<FEFF5F204E09>";
    let form = fields(&[says, "/FT/Tx/T(b)/V(there)"]);
    let blank = open("plain.pdf");
    let fault = |file: usize| {
        Err(Error::BadFields(vec![FieldFault {
            field: "name".into(),
            why: Why::NoLetters("张三".into()),
            file,
        }]))
    };
    let mut joined = Builder::new();
    joined.add(&form);
    assert_eq!(joined.save(&SaveOptions::default()), fault(0));
    let mut edited = Builder::edit(&blank);
    edited.add(&form);
    assert_eq!(edited.save(&SaveOptions::default()), fault(1));
    let error = edited.save(&SaveOptions::default()).unwrap_err();
    assert_eq!(
        error.to_string(),
        "bad_fields\nfile 1: name: no_letters: 张三"
    );
    let mut put = Builder::edit(&blank);
    put.stamp(0, Stamp::Page(&form, 0), &Place::default())
        .unwrap();
    assert_eq!(put.save(&SaveOptions::default()), fault(1));
    // The form that goes on is left as it is: nothing of it is lost.
    let kept = again(&Builder::edit(&form));
    assert_eq!(value(&kept, "name"), "张三".into());
    // A page that comes twice shows it the second time.
    let mut twice = Builder::edit(&form);
    twice.add(&form);
    assert_eq!(twice.save(&SaveOptions::default()), fault(0));
}

#[test]
fn only_the_pages_that_come_along_have_to_be_drawn() {
    let two = two_pages("/FT/Tx/T(a)/V(there)", "/FT/Tx/T(b)/V<FEFF5F204E09>");
    let mut first = Builder::new();
    first.add_page(&two, 0).unwrap();
    assert!(inside(&save(&first)).contains("<7468657265>"));
    let mut second = Builder::new();
    second.add_page(&two, 1).unwrap();
    assert!(second.save(&SaveOptions::default()).is_err());
    let mut edited = Builder::edit(&two);
    edited.remove(1).unwrap();
    edited
        .fill(&[("a", "x".into())], &FillOptions::default())
        .unwrap();
    save(&edited);
}

/// A field on each of two pages.
fn two_pages(first: &str, second: &str) -> Pdf {
    let file = text("/Fields[10 0 R 11 0 R]", "", &[&at(5.0, first)]);
    let file = file.replace("/Kids[3 0 R]/Count 1", "/Kids[3 0 R 4 0 R]/Count 2");
    let more = format!(
        "11 0 obj{}endobj 4 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 283.4646 283.4646]/Annots[11 0 R]>>endobj trailer",
        at(5.0, second)
    );
    Pdf::open(file.replace("trailer", &more), &OpenOptions::default()).unwrap()
}

#[test]
fn buttons_for_the_screen_stay_off_the_paper() {
    let button = |n: u32, flags: u32, says: &str| {
        format!(
            "<</Subtype/Widget/F {flags}/Rect[{n} 200 {} 214]/FT/Btn/Ff 65536/T(b{n}){says}>>",
            n + 14
        )
    };
    let look = "/AP<</N 14 0 R>>";
    let file = with(
        "/Fields[10 0 R 11 0 R 12 0 R 13 0 R]",
        &[
            // It prints the form: on paper it is no use. The other is on the paper, too.
            &button(10, 0, look),
            &button(40, 4, look),
            &at(20.0, "/FT/Tx/T(hidden)/V(secret)").replace("/F 4", "/F 6"),
            // Not to be printed, and what is in it still counts.
            &at(40.0, "/FT/Tx/T(note)").replace("/F 4", "/F 0"),
            LOOK,
        ],
    );
    let (_, all) = filled(&file, &[("note", "kept".into())], &flat());
    assert_eq!(all.matches(" Do Q").count(), 2, "one button and the note");
    assert!(all.contains("<6B657074>") && !all.contains("/Widget"));
    // The same when it is joined or put on another page.
    let mut joined = Builder::new();
    joined.add(&file);
    assert_eq!(inside(&save(&joined)).matches("0 0 9 9 re").count(), 1);
    assert_eq!(inside(&save(&joined)).matches(" Do Q").count(), 1);
}

#[test]
fn letters_written_as_two_are_put_together() {
    // As macOS has them.
    let file = fields(&["/FT/Tx/T(a)/MaxLen 6", "/FT/Ch/T(b)/Opt[<FEFF004D00FC>]"]);
    let values = [("a", "Ju\u{308}rgen".into()), ("b", "Mu\u{308}".into())];
    let (_, all) = filled(&file, &values, &FillOptions::default());
    assert!(all.contains("<4AFC7267656E>"));
    let mut builder = Builder::edit(&file);
    builder.fill(&values, &FillOptions::default()).unwrap();
    let made = again(&builder);
    assert_eq!(value(&made, "a"), "Jürgen".into());
    assert_eq!(value(&made, "b"), "Mü".into());
    // Letters that are one stay what they are: 塚 in names of people is not 塚.
    let error = Builder::edit(&file).fill(&[("a", "\u{FA10}e\u{301}".into())], &flat());
    let Err(Error::BadFields(all)) = error else {
        panic!()
    };
    assert_eq!(all[0].why, Why::NoLetters("\u{FA10}".into()));
}

#[test]
fn values_that_are_seen_nowhere_are_named() {
    let place = |rect: &str, says: &str| {
        format!("<</Subtype/Widget/F 4/FT/Tx/Rect[{rect}]/DA(/Helv 9 Tf 0 g){says}>>")
    };
    let fields: Vec<String> = vec![
        place("10 10 100 30", "/T(fine)"),
        place("10 40 100 60", "/T(hidden)").replace("/F 4", "/F 2"),
        place("400 10 500 30", "/T(beside)"),
        place("10 70 10 70", "/T(point)"),
        "<</FT/Tx/T(nowhere)>>".into(),
        place("10 100 100 120", "/T(lost)").replace("/Widget", "/Wid"),
        place("10 130 100 150", "/T(twice)").replace("/F 4", "/F 2/Parent 17 0 R"),
        "<</FT/Tx/T(two)/Kids[18 0 R 19 0 R]>>".into(),
        place("10 160 100 180", "/Parent 17 0 R").replace("/F 4", "/F 2"),
        place("10 190 100 210", "/Parent 17 0 R"),
        place("10 220 10000000 240", "/T(endless)"),
    ];
    let all: Vec<&str> = fields.iter().map(String::as_str).collect();
    let file = with(
        "/Fields[10 0 R 11 0 R 12 0 R 13 0 R 14 0 R 15 0 R 17 0 R 20 0 R]",
        &all,
    );
    let names = [
        "fine", "hidden", "beside", "point", "nowhere", "lost", "two", "endless",
    ];
    let values: Vec<(&str, Value)> = names.iter().map(|n| (*n, "x".into())).collect();
    let gone = ["hidden", "beside", "point", "nowhere", "lost", "endless"];
    for options in [flat(), FillOptions::default()] {
        let (told, _) = filled(&file, &values, &options);
        assert_eq!(told.unseen, gone);
        assert!(told.cut.is_empty(), "{:?}", told.cut);
    }
    // Nothing to be seen of an empty one, and what was filled in before counts, too.
    let mut builder = Builder::edit(&file);
    let values = [("hidden", "".into()), ("beside", "x".into())];
    builder.fill(&values, &FillOptions::default()).unwrap();
    assert_eq!(builder.fill(&[], &flat()).unwrap().unseen, ["beside"]);
    // A page that was taken out before.
    let two = two_pages("/FT/Tx/T(a)", "/FT/Btn/T(b)");
    let mut builder = Builder::edit(&two);
    builder.remove(1).unwrap();
    let values = [("a", "x".into()), ("b", true.into())];
    let told = builder.fill(&values, &FillOptions::default()).unwrap();
    assert_eq!(told.unseen, ["b"]);
}

#[test]
fn nothing_secret_or_endless_is_printed_for_programmers() {
    let options = OpenOptions {
        password: "hunter2".into(),
        ..OpenOptions::default()
    };
    let said = format!("{options:?}");
    assert!(
        !said.contains("hunter2") && said.contains("objects"),
        "{said}"
    );
    let file = fields(&[
        "/FT/Tx/T(pin)/Ff 8192/V(hunter2)/DV(hunter3)",
        "/FT/Tx/T(a)/V(seen)",
    ]);
    let said = format!("{:?}", file.fields().unwrap());
    assert!(!said.contains("hunter") && said.contains("seen"), "{said}");
    let mut builder = Builder::edit(&file);
    builder
        .fill(&[("a", "told".into())], &FillOptions::default())
        .unwrap();
    for said in [
        format!("{file:?}"),
        format!("{builder:?}"),
        format!("{:?}", Stamp::Page(&file, 0)),
    ] {
        assert!(said.len() < 300, "{said}");
        assert!(!said.contains("104, 117") && !said.contains("hunter"));
    }
    let attachment = pdf::Attachment {
        name: "a.xml".into(),
        media_type: String::new(),
        bytes: vec![7; 1000],
    };
    assert!(format!("{attachment:?}").len() < 200);
}

#[test]
fn ticks_turn_with_their_field() {
    let place = |turn: u16| {
        let says = format!("/FT/Btn/T(a)/MK<</CA(4)/BC[0]/R {turn}>>");
        let (_, all) = filled(&fields(&[&says]), &[("a", true.into())], &flat());
        // The matrix of what is drawn.
        all.contains("/Matrix[0 1 -1 0") as u8 + 2 * all.contains("/Matrix[-1 0 0 -1") as u8
    };
    assert_eq!([0, 90, 180].map(place), [0, 1, 2]);
}

#[test]
fn a_text_is_cut_only_if_some_of_it_is_not_seen() {
    let cut = |width: f64, height: f64, says: &str, value: &str| {
        let own = format!(
            "<</Subtype/Widget/F 4/FT/Tx/T(a)/DA(/Helv 4 Tf 0 g)/Rect[10 10 {} {}]{says}>>",
            10.0 + width,
            10.0 + height
        );
        let file = with("/Fields[10 0 R]", &[&own]);
        !filled(&file, &[("a", value.into())], &FillOptions::default())
            .0
            .cut
            .is_empty()
    };
    // `R90 abc` is 14.9 wide at 4 points.
    assert!(!cut(18.1, 10.0, "", "R90 abc"));
    assert!(!cut(18.1, 10.0, "/Q 2", "R90 abc"));
    assert!(cut(14.0, 10.0, "", "R90 abc"));
    // Letters below the line need more room.
    assert!(!cut(60.0, 5.0, "", "Rome"));
    assert!(!cut(60.0, 5.0, "/MK<</BC[0]>>", "ROME"));
    assert!(cut(60.0, 5.0, "/MK<</BC[0]>>", "gypsy"));
    assert!(cut(60.0, 4.0, "/MK<</BC[0]>>", "ROME"));
    // One letter to a box, and more letters than boxes.
    assert!(!cut(40.0, 10.0, "/MaxLen 8/Ff 16777216", "12345678"));
    // Several lines: the last one has to be seen whole.
    assert!(!cut(60.0, 17.0, "/Ff 4096", "One\nTwo\nMan"));
    assert!(cut(60.0, 12.0, "/Ff 4096", "One\nTwo\nMan"));
}

#[test]
fn what_is_chosen_of_a_list_is_seen_or_told() {
    // Room for two lines and a half.
    let list = |chosen: &[&str]| {
        let own = "<</Subtype/Widget/F 4/FT/Ch/Ff 2097152/T(a)/DA(/Helv 10 Tf 0 g)/Rect[10 10 100 38.9]/Opt[(one)(two)(three)(four)(five)(six)]>>";
        let file = with("/Fields[10 0 R]", &[own]);
        let all: Vec<String> = chosen.iter().map(|c| (*c).to_owned()).collect();
        filled(&file, &[("a", all.into())], &FillOptions::default())
            .0
            .cut
            .len()
    };
    assert_eq!(list(&["one", "two"]), 0);
    assert_eq!(list(&["two", "three"]), 0, "moved up by one line");
    assert_eq!(list(&["one", "three"]), 1);
    assert_eq!(list(&["six"]), 0);
}

#[test]
fn a_push_button_without_a_look_gets_one() {
    let says = "/FT/Btn/Ff 65536/T(send)/MK<</CA(Send)/BG[0 1 0]/BC[0]>>";
    let file = fields(&[says, "/FT/Tx/T(a)"]);
    for options in [flat(), FillOptions::default()] {
        let (_, all) = filled(&file, &[("a", "x".into())], &options);
        assert!(all.contains("<53656E64>") && all.contains("0 1 0 rg"));
    }
    // One that is there already is not drawn anew, whatever the file says.
    let own = at(
        5.0,
        "/FT/Btn/Ff 65536/T(send)/MK<</CA(Send)>>/AP<</N 11 0 R>>",
    );
    let file = with("/NeedAppearances true/Fields[10 0 R]", &[&own, LOOK]);
    let (_, all) = filled(&file, &[], &flat());
    assert!(all.contains("0 0 9 9 re") && !all.contains("<53656E64>"));
}

#[test]
fn a_long_list_takes_no_longer_than_it_has_to() {
    let all: Vec<String> = (0..20_000).map(|n| format!("o{n}")).collect();
    let list: String = all.iter().map(|o| format!("({o})")).collect();
    let says = format!("/FT/Ch/Ff 2097152/T(a)/Opt[{list}]");
    let file = fields(&[&says]);
    let begun = std::time::Instant::now();
    let mut backwards = all.clone();
    backwards.reverse();
    let mut builder = Builder::edit(&file);
    builder
        .fill(&[("a", backwards.into())], &FillOptions::default())
        .unwrap();
    assert_eq!(value(&again(&builder), "a"), Value::Several(all));
    // With each looked for among all it takes many seconds.
    assert!(begun.elapsed().as_secs() < 10, "{:?}", begun.elapsed());
}

#[test]
fn nothing_is_left_of_a_form_that_became_part_of_the_page() {
    let file = with(
        "/Fields[10 0 R 12 0 R]",
        &[
            // One place that is not there, and one that is.
            "<</FT/Tx/T(a)/V(old)/Kids[99 0 R 11 0 R 13 0 R]>>",
            &at(5.0, "/Parent 10 0 R"),
            // Nobody knows what this is.
            &at(20.0, "/T(odd)/AP<</N 14 0 R>>"),
            "(nothing)",
            LOOK,
        ],
    );
    let (_, all) = filled(&file, &[("a", "new".into())], &flat());
    assert!(!all.contains("/AcroForm") && !all.contains("/Widget"));
    assert!(all.contains("<6E6577>") && all.contains("0 0 9 9 re"));
}

#[test]
fn fields_that_do_not_turn_with_their_page_stand_as_they_are_seen() {
    // Its upper left corner stays, and it stands upright from there: 10 mm from the left and 20 from above in the file.
    let own = at(20.0, "/FT/Tx/T(a)/V(x)").replace("/F 4", "/F 20");
    let place = |page: &str| {
        let pdf = Pdf::open(
            text("/Fields[10 0 R]", page, &[&own]),
            &OpenOptions::default(),
        );
        let place = pdf.unwrap().fields().unwrap()[0].places[0].clone();
        [place.left, place.top, place.width, place.height].map(|n| n.round() as i64)
    };
    assert_eq!(place(""), [10, 20, 60, 10]);
    assert_eq!(place("/Rotate 90"), [80, 10, 60, 10]);
    assert_eq!(place("/Rotate 180"), [90, 80, 60, 10]);
    assert_eq!(place("/Rotate 270"), [20, 90, 60, 10]);
    let pdf = Pdf::open(
        text("/Fields[10 0 R]", "/Rotate 90", &[&own]),
        &OpenOptions::default(),
    );
    let (_, all) = filled(&pdf.unwrap(), &[], &flat());
    // Turned back by what is put before it on the page.
    assert!(all.contains("q 0 1 -1 0 "), "{all}");
}

#[test]
fn two_kinds_of_one_name_take_what_is_theirs() {
    let file = fields(&["/FT/Tx/T(x)", "/FT/Btn/T(x)", "/FT/Tx/T(y)"]);
    let mut builder = Builder::edit(&file);
    let values = [("x", "text".into()), ("x", true.into())];
    builder.fill(&values, &FillOptions::default()).unwrap();
    let all = again(&builder).fields().unwrap();
    let said: Vec<_> = all.iter().map(|f| (f.kind, f.value.clone())).collect();
    assert_eq!(
        said[..2],
        [
            (FieldKind::Text, "text".into()),
            (FieldKind::TickBox, true.into())
        ]
    );
    // What goes into none of them is told once.
    let several = Value::Several(Vec::new());
    let error = Builder::edit(&file).fill(&[("x", several)], &FillOptions::default());
    let fault = FieldFault {
        field: "x".into(),
        why: Why::WrongKind,
        file: 0,
    };
    assert_eq!(error, Err(Error::BadFields(vec![fault])));
}

#[test]
fn lines_of_pages_that_are_gone_go_with_them() {
    let two = two_pages("/FT/Tx/T(a)", "/FT/Tx/T(b)");
    let mut marked = Builder::edit(&two);
    marked
        .bookmark("First", 0, 0)
        .unwrap()
        .bookmark("Second", 1, 0)
        .unwrap();
    let marked = save(&marked);
    let pdf = Pdf::open(marked, &OpenOptions::default()).unwrap();
    let mut builder = Builder::edit(&pdf);
    assert!(inside(&save(&builder)).contains("(Second)"));
    builder.remove(1).unwrap();
    let all = inside(&save(&builder));
    assert!(all.contains("(First)") && !all.contains("(Second)"));
    assert!(all.contains("/Count 1"));
    builder.add_blank(100.0, 100.0).unwrap().remove(0).unwrap();
    let all = inside(&save(&builder));
    assert!(!all.contains("(First)") && !all.contains("/Outlines"));
}

#[test]
fn lines_under_one_that_is_gone_take_its_place() {
    // A line to the web, one to the first page with one under it to the second, in red.
    let file = open("plain.pdf");
    let count = file.pages().len();
    assert!(count >= 2);
    let body = text("/Fields[]", "", &[]);
    let body = body
        .replace("/Kids[3 0 R]/Count 1", "/Kids[3 0 R 4 0 R]/Count 2")
        .replace("/Type/Catalog", "/Type/Catalog/Outlines 20 0 R")
        .replace(
            "trailer",
            "4 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 9 9]>>endobj \
            20 0 obj<</First 21 0 R/Last 22 0 R/Count 2>>endobj \
            21 0 obj<</Title(web)/Parent 20 0 R/Next 22 0 R/A<</S/URI/URI(https://example.org)>>>>endobj \
            22 0 obj<</Title(one)/Parent 20 0 R/Prev 21 0 R/First 23 0 R/Last 23 0 R/Count -1/Dest[3 0 R/Fit]>>endobj \
            23 0 obj<</Title(two)/Parent 22 0 R/C[1 0 0]/Dest[4 0 R/XYZ 1 2 3]>>endobj trailer",
        );
    let pdf = Pdf::open(body, &OpenOptions::default()).unwrap();
    let mut builder = Builder::edit(&pdf);
    builder.remove(0).unwrap();
    let all = inside(&save(&builder));
    assert!(all.contains("(web)") && all.contains("(two)") && !all.contains("(one)"));
    // As it was: its color, and the place on its page.
    assert!(all.contains("/C[1 0 0]") && all.contains("/XYZ 1 2 3"));
    assert!(all.contains("/Count 2") && !all.contains("null"), "{all}");
}

#[test]
fn a_drawing_that_says_something_else_is_told() {
    let look = |content: &str| {
        format!(
            "<</Subtype/Form/BBox[0 0 170 28]/Resources<</Font<</Helv 5 0 R>>>>/Length {}>>stream\n{content}\nendstream ",
            content.len()
        )
    };
    let drawn = |says: &str, content: &str| {
        let own = at(5.0, &format!("/T(a){says}/AP<</N 11 0 R>>"));
        let file = with("/Fields[10 0 R]", &[&own, &look(content)]);
        file.differing().unwrap()
    };
    let differs = |shown: Option<&str>| {
        vec![Differing {
            field: "a".into(),
            shown: shown.map(str::to_owned),
        }]
    };
    let old = "/Tx BMC q BT /Helv 9 Tf 0 g 2 9 Td (old va) Tj [(l) -20 (ue)] TJ ET Q EMC";
    assert_eq!(drawn("/FT/Tx/V(old value)", old), []);
    // Where lines end says nothing.
    assert_eq!(drawn("/FT/Tx/Ff 4096/V(old\\nvalue)", old), []);
    assert_eq!(drawn("/FT/Tx/V(new)", old), differs(Some("old value")));
    assert_eq!(drawn("/FT/Tx/V(new)", "/Tx BMC EMC"), differs(Some("")));
    assert_eq!(drawn("/FT/Tx", "/Tx BMC EMC"), []);
    // The label is what people see.
    let list = "/FT/Ch/Ff 131072/Opt[[(o)(old value)][(n)(new)]]";
    assert_eq!(drawn(&format!("{list}/V(o)"), old), []);
    assert_eq!(
        drawn(&format!("{list}/V(n)"), old),
        differs(Some("old value"))
    );
    // Letters of a typeface nobody knows, and things that are drawn in another way.
    let unknown = "BT /Odd 9 Tf (old value) Tj ET";
    assert_eq!(drawn("/FT/Tx/V(new)", unknown), differs(None));
    assert_eq!(drawn("/FT/Tx/V(new)", "/Fm0 Do"), differs(None));
    // Secrets are not drawn, and not told.
    assert_eq!(drawn("/FT/Tx/Ff 8192/V(new)", old), []);
    // Whoever opens it draws it anew.
    let own = at(5.0, "/T(a)/FT/Tx/V(new)/AP<</N 11 0 R>>");
    let file = with("/NeedAppearances true/Fields[10 0 R]", &[&own, &look(old)]);
    assert_eq!(file.differing().unwrap(), []);
    // Nobody has drawn it.
    let file = fields(&["/FT/Tx/T(a)/V(new)", "/FT/Tx/T(b)"]);
    assert_eq!(file.differing().unwrap(), differs(Some("")));
}

#[test]
fn a_tick_that_is_not_drawn_is_told() {
    let button = |says: &str| {
        let own = at(5.0, &format!("/FT/Btn/T(a){says}/AP<</N<</On 11 0 R>>>>"));
        let file = with("/Fields[10 0 R]", &[&own, LOOK]);
        let all = file.differing().unwrap();
        all.first().map(|d| d.shown.clone())
    };
    assert_eq!(button("/V/On/AS/On"), None);
    assert_eq!(button("/V/Off/AS/Off"), None);
    assert_eq!(button("/V/On/AS/Off"), Some(Some("".into())));
    assert_eq!(button("/V/Off/AS/On"), Some(Some("On".into())));
}

#[test]
fn what_is_drawn_here_agrees_with_itself() {
    let form = open("order.pdf");
    let values = [
        ("customer.name", "Jürgen Weiß".into()),
        ("customer.country", "PT".into()),
        (
            "notes",
            "Ring twice, please, and wait until somebody comes.\nSecond floor.".into(),
        ),
        ("express", true.into()),
        ("pay", "transfer".into()),
    ];
    let mut builder = Builder::edit(&form);
    builder.fill(&values, &FillOptions::default()).unwrap();
    assert_eq!(again(&builder).differing().unwrap(), []);
}
