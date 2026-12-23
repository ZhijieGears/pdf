use pdf::{
    Area, Builder, Choice, Error, Field, FieldFault, FieldKind, FillOptions, Filled, Flatten,
    Limit, OpenOptions, Pdf, Place, SaveOptions, Stamp, Value, Why,
};

use crate::broken::{Chance, spoil};
use crate::{again, bytes, inside, open, save};

/// A file of one page, 100 by 100 mm, with these objects from 10 onwards. Those that are places of fields are on the page.
pub fn with(form: &str, objects: &[&str]) -> Pdf {
    Pdf::open(text(form, "", objects), &OpenOptions::default()).unwrap()
}

pub fn text(form: &str, page: &str, objects: &[&str]) -> String {
    let mut file = format!(
        "%PDF-1.7\n1 0 obj<</Type/Catalog/Pages 2 0 R/AcroForm<<{form}/DA(/Helv 0 Tf 0 g)/DR<</Font<</Helv 5 0 R>>>>>>>>endobj\n\
        2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
        5 0 obj<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>endobj\n"
    );
    let mut places = String::new();
    for (n, object) in objects.iter().enumerate() {
        let number = n + 10;
        file += &format!("{number} 0 obj{object}endobj\n");
        if object.contains("/Widget") {
            places += &format!("{number} 0 R ");
        }
    }
    file += &format!(
        "3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 283.4646 283.4646]/Annots[{places}]{page}>>endobj trailer<</Root 1 0 R>>"
    );
    file
}

/// A field with one place: 60 by 10 mm, 10 mm from the left, by its upper edge.
pub fn at(top: f64, says: &str) -> String {
    let high = (100.0 - top) * 72.0 / 25.4;
    format!(
        "<</Type/Annot/Subtype/Widget/F 4/Rect[28.3465 {} 198.4252 {high}]{says}>>",
        high - 28.3465
    )
}

/// A form whose fields are no part of another.
pub fn fields(says: &[&str]) -> Pdf {
    let all: Vec<String> = says
        .iter()
        .enumerate()
        .map(|(n, s)| at(5.0 + 12.0 * n as f64, s))
        .collect();
    let all: Vec<&str> = all.iter().map(String::as_str).collect();
    let numbers: String = (0..all.len()).map(|n| format!("{} 0 R ", n + 10)).collect();
    with(&format!("/Fields[{numbers}]"), &all)
}

fn fill(pdf: &Pdf, values: &[(&str, Value)]) -> Pdf {
    let mut builder = Builder::edit(pdf);
    let filled = builder.fill(values, &FillOptions::default()).unwrap();
    assert_eq!(filled, Filled::default());
    again(&builder)
}

fn faults(pdf: &Pdf, values: &[(&str, Value)]) -> Vec<(String, &'static str)> {
    match Builder::edit(pdf).fill(values, &FillOptions::default()) {
        Err(Error::BadFields(all)) => all.into_iter().map(|f| (f.field, f.why.code())).collect(),
        other => panic!("{other:?}"),
    }
}

pub fn field(pdf: &Pdf, name: &str) -> Field {
    let all = pdf.fields().unwrap();
    all.into_iter().find(|f| f.name == name).unwrap()
}

pub fn value(pdf: &Pdf, name: &str) -> Value {
    field(pdf, name).value
}

/// Every kind there is: text, a box, round buttons, a list that opens, one that is always seen, a push button, a signature.
fn all_kinds() -> Pdf {
    Pdf::open(kinds(), &OpenOptions::default()).unwrap()
}

pub fn kinds() -> String {
    let place =
        |x: u32, says: &str| format!("<</Subtype/Widget/F 4/Rect[{x} 200 {} 214]{says}>>", x + 14);
    let look = "<</Subtype/Form/BBox[0 0 14 14]/Length 0>>stream\n\nendstream ";
    text(
        "/Fields[10 0 R 11 0 R 15 0 R 16 0 R 17 0 R 18 0 R 19 0 R 20 0 R]",
        "",
        &[
            &at(5.0, "/FT/Tx/T(name)/TU(Who you are)/Ff 2/DV(nobody)"),
            "<</FT/Btn/Ff 32768/T(pay)/V/card/DV/bill/Kids[12 0 R 13 0 R]>>",
            &place(
                10,
                "/Parent 11 0 R/AS/card/AP<</N<</card 14 0 R/Off 14 0 R>>>>",
            ),
            &place(
                40,
                "/Parent 11 0 R/AS/Off/AP<</N<</bill 14 0 R/Off 14 0 R>>>>",
            ),
            look,
            &place(
                70,
                "/FT/Btn/T(agree)/AS/Off/AP<</N<</J#61 14 0 R/Off 14 0 R>>>>",
            ),
            &at(
                30.0,
                "/FT/Ch/Ff 131072/T(land)/Opt[[(DE)(Germany)][(PT)(Portugal)]]/V(PT)",
            ),
            &at(
                42.0,
                "/FT/Ch/Ff 2097152/T(days)/DA(/Helv 8 Tf 0 g)/Opt[(Mon)(Tue)(Wed)]/V[(Tue)(Mon)]",
            ),
            &at(
                54.0,
                "/FT/Btn/Ff 65536/T(send)/MK<</CA(Send)>>/A<</S/JavaScript/JS(x)>>",
            ),
            &at(66.0, "/FT/Sig/T(sign)"),
            "<</T(home)/Kids[21 0 R 22 0 R]>>",
            &at(
                78.0,
                "/Parent 20 0 R/FT/Tx/T(town)/MaxLen 4/Ff 16777217/V(Rom)",
            ),
            &at(
                90.0,
                "/Parent 20 0 R/FT/Tx/T(notes)/Ff 4096/V(a\\rb)/AA<</C<</S/JavaScript/JS(x)>>/K<</S/JavaScript/JS(x)>>>>",
            ),
        ],
    )
}

fn choice(value: &str, label: &str) -> Choice {
    Choice {
        value: value.into(),
        label: label.into(),
    }
}

#[test]
fn fields_are_listed_with_all_there_is_to_know() {
    let all = all_kinds().fields().unwrap();
    let said: Vec<_> = all
        .iter()
        .map(|f| (f.name.as_str(), f.kind, f.value.clone()))
        .collect();
    let days = vec!["Tue".to_owned(), "Mon".to_owned()];
    assert_eq!(
        said,
        [
            ("name", FieldKind::Text, "".into()),
            ("pay", FieldKind::RoundButtons, "card".into()),
            ("agree", FieldKind::TickBox, false.into()),
            ("land", FieldKind::DropDown, "PT".into()),
            ("days", FieldKind::List, days.into()),
            ("send", FieldKind::PushButton, "".into()),
            ("sign", FieldKind::Signature, false.into()),
            ("home.town", FieldKind::Text, "Rom".into()),
            ("home.notes", FieldKind::Text, "a\nb".into()),
        ]
    );
    let [name, pay, agree, land, days, send, _, town, notes] = &all[..] else {
        panic!()
    };
    assert_eq!(name.tooltip, "Who you are");
    assert_eq!(name.default, "nobody".into());
    assert!(name.required && !name.read_only && !name.scripted);
    assert_eq!(pay.default, "bill".into());
    assert_eq!(
        pay.choices,
        [choice("card", "card"), choice("bill", "bill")]
    );
    let stands: Vec<_> = pay.places.iter().map(|p| p.choice.as_str()).collect();
    assert_eq!(stands, ["card", "bill"]);
    assert_eq!(agree.choices, [choice("Ja", "Ja")]);
    assert_eq!(
        land.choices,
        [choice("DE", "Germany"), choice("PT", "Portugal")]
    );
    assert!(!land.several && !land.open && days.several);
    assert!(!send.scripted);
    assert_eq!(
        (town.longest, town.comb, town.read_only),
        (Some(4), true, true)
    );
    assert!(notes.lines && notes.calculated && notes.scripted);
}

#[test]
fn a_file_without_a_form_has_no_fields() {
    assert_eq!(open("plain.pdf").fields().unwrap(), []);
    let file = open("form.pdf");
    let all = file.fields().unwrap();
    assert!(all.len() == 4 && all.iter().all(|f| f.places.len() == 1));
}

#[test]
fn places_are_in_millimetres_as_the_page_is_shown() {
    let says = at(20.0, "/FT/Tx/T(a)");
    let place = |page: &str| {
        let text = text("/Fields[10 0 R]", page, &[&says]);
        let pdf = Pdf::open(text, &OpenOptions::default()).unwrap();
        let area = field(&pdf, "a").places[0].area;
        let Area {
            left,
            top,
            width,
            height,
            ..
        } = area;
        [left, top, width, height].map(|n| n.round() as i64)
    };
    assert_eq!(place(""), [10, 20, 60, 10]);
    assert_eq!(place("/Rotate 90"), [70, 10, 10, 60]);
    assert_eq!(place("/Rotate 180"), [30, 70, 60, 10]);
    // Part of the page is cut away.
    assert_eq!(
        place("/CropBox[14.17323 0 283.4646 254.9]"),
        [5, 10, 60, 10]
    );
}

#[test]
fn what_is_filled_in_is_read_back() {
    let days = Value::Several(vec!["Wed".into(), "Mon".into()]);
    let filled = fill(
        &all_kinds(),
        &[
            ("name", "Jürgen Größe".into()),
            ("pay", "bill".into()),
            ("agree", true.into()),
            ("land", "DE".into()),
            ("days", days),
            ("home.town", "Oslo".into()),
            ("home.notes", "one\r\ntwo".into()),
        ],
    );
    assert_eq!(value(&filled, "name"), "Jürgen Größe".into());
    assert_eq!(value(&filled, "pay"), "bill".into());
    assert_eq!(value(&filled, "agree"), true.into());
    assert_eq!(value(&filled, "land"), "DE".into());
    // In the order the list has them.
    let days = Value::Several(vec!["Mon".into(), "Wed".into()]);
    assert_eq!(value(&filled, "days"), days);
    assert_eq!(value(&filled, "home.town"), "Oslo".into());
    assert_eq!(value(&filled, "home.notes"), "one\ntwo".into());
    // All of it can be taken out again.
    let empty = fill(
        &filled,
        &[
            ("name", "".into()),
            ("pay", "".into()),
            ("agree", false.into()),
            ("land", "".into()),
            ("days", Value::Several(Vec::new())),
        ],
    );
    for name in ["name", "pay", "land"] {
        assert_eq!(value(&empty, name), "".into(), "{name}");
    }
    assert_eq!(value(&empty, "agree"), false.into());
    assert_eq!(value(&empty, "days"), Value::Several(Vec::new()));
    assert_eq!(value(&empty, "home.town"), "Oslo".into());
}

#[test]
fn the_same_goes_in_the_same_way() {
    let make = || {
        let file = all_kinds();
        let mut builder = Builder::edit(&file);
        let values = [("name", "a".into()), ("pay", "bill".into())];
        builder.fill(&values, &FillOptions::default()).unwrap();
        save(&builder)
    };
    assert_eq!(make(), make());
}

#[test]
fn all_that_is_wrong_is_told_at_once() {
    let file = all_kinds();
    let told = faults(
        &file,
        &[
            ("nmae", "a".into()),
            ("name", true.into()),
            ("pay", "cash".into()),
            ("agree", "Ja".into()),
            ("land", "Germany".into()),
            ("days", Value::Several(vec!["Mon".into(), "Sun".into()])),
            ("send", "a".into()),
            ("sign", "a".into()),
            ("home.town", "Lagos".into()),
            ("name", "two\nlines".into()),
            ("name", "张".into()),
        ],
    );
    let told: Vec<_> = told.iter().map(|(f, w)| (f.as_str(), *w)).collect();
    assert_eq!(
        told,
        [
            ("nmae", "unknown"),
            ("name", "wrong_kind"),
            ("pay", "no_choice"),
            ("agree", "wrong_kind"),
            ("land", "no_choice"),
            ("days", "no_choice"),
            ("send", "wrong_kind"),
            ("sign", "wrong_kind"),
            ("home.town", "too_long"),
            ("name", "one_line"),
            ("name", "no_letters"),
        ]
    );
    let secret = fields(&["/FT/Tx/T(pin)/Ff 8192"]);
    assert_eq!(
        faults(&secret, &[("pin", "1".into())]),
        [("pin".into(), "password")]
    );
    let mut builder = Builder::edit(&file);
    let error = builder.fill(&[("name", "张a三".into())], &FillOptions::default());
    let fault = FieldFault {
        field: "name".into(),
        why: Why::NoLetters("张三".into()),
        file: 0,
    };
    assert_eq!(error, Err(Error::BadFields(vec![fault])));
    // Nothing of it is in the file.
    assert_eq!(value(&again(&builder), "name"), "".into());
    let mut fresh = Builder::new();
    let error = fresh.fill(&[("name", "a".into())], &FillOptions::default());
    assert_eq!(error.unwrap_err().code(), "bad_fields");
}

#[test]
fn a_list_that_is_open_takes_other_texts() {
    let file = fields(&[
        "/FT/Ch/Ff 393216/T(a)/Opt[(x)(y)]",
        "/FT/Ch/T(b)/Opt[(x)(y)]",
    ]);
    assert!(field(&file, "a").open);
    assert_eq!(value(&fill(&file, &[("a", "z".into())]), "a"), "z".into());
    let two = Value::Several(vec!["x".into(), "y".into()]);
    assert_eq!(faults(&file, &[("b", two)]), [("b".into(), "wrong_kind")]);
    assert_eq!(value(&fill(&file, &[("b", "y".into())]), "b"), "y".into());
}

#[test]
fn one_name_is_one_field_wherever_it_stands() {
    let file = with(
        "/Fields[10 0 R 11 0 R 12 0 R]",
        &[
            &at(5.0, "/FT/Tx/T(a)"),
            &at(20.0, "/FT/Tx/T(a)"),
            "<</FT/Tx/T(b)/Kids[13 0 R 14 0 R]>>",
            &at(35.0, "/Parent 12 0 R"),
            &at(50.0, "/Parent 12 0 R"),
        ],
    );
    let all = file.fields().unwrap();
    let places: Vec<_> = all
        .iter()
        .map(|f| (f.name.as_str(), f.places.len()))
        .collect();
    assert_eq!(places, [("a", 2), ("b", 2)]);
    let filled = fill(&file, &[("a", "one".into()), ("b", "two".into())]);
    let bytes = save(&Builder::edit(&filled));
    // Each place has its own look: <6F6E65> is one, <74776F> two.
    assert_eq!(inside(&bytes).matches("<6F6E65>").count(), 2);
    assert_eq!(inside(&bytes).matches("<74776F>").count(), 2);
}

#[test]
fn boxes_of_one_name_exclude_each_other() {
    let look = |on: &str| format!("/Parent 10 0 R/AS/Off/AP<</N<</{on} 13 0 R/Off 13 0 R>>>>");
    let file = with(
        "/Fields[10 0 R]",
        &[
            "<</FT/Btn/T(sex)/Kids[11 0 R 12 0 R]/Opt[(woman)(man)]>>",
            &at(5.0, &look("0")),
            &at(20.0, &look("1")),
            "<</Subtype/Form/BBox[0 0 14 14]/Length 0>>stream\n\nendstream ",
        ],
    );
    let own = field(&file, "sex");
    assert_eq!(own.kind, FieldKind::RoundButtons);
    assert_eq!(
        own.choices,
        [choice("woman", "woman"), choice("man", "man")]
    );
    let filled = fill(&file, &[("sex", "man".into())]);
    assert_eq!(value(&filled, "sex"), "man".into());
    let bytes = save(&Builder::edit(&filled));
    let all = inside(&bytes);
    assert!(all.contains("/V/1") && all.contains("/AS/1") && all.contains("/AS/Off"));
}

#[test]
fn every_place_gets_a_look_of_its_own() {
    // No program has to draw it: not even one that is told to by the file.
    let file = with(
        "/NeedAppearances true/Fields[10 0 R 11 0 R 12 0 R]",
        &[
            &at(5.0, "/FT/Tx/T(a)/V(there)"),
            &at(20.0, "/FT/Btn/T(b)/V/On/AS/On/MK<</CA(8)/BC[1 0 0]>>"),
            &at(35.0, "/FT/Tx/T(c)"),
        ],
    );
    let mut builder = Builder::edit(&file);
    let values = [("c", "new".into())];
    builder.fill(&values, &FillOptions::default()).unwrap();
    let bytes = save(&builder);
    let all = inside(&bytes);
    assert!(!all.contains("NeedAppearances"));
    assert!(all.contains("<7468657265>") && all.contains("<6E6577>"));
    assert_eq!(all.matches("/AP<<").count(), 3);
    assert!(all.contains("1 0 0 RG"));
}

#[test]
fn an_empty_field_is_seen_by_its_frame() {
    let file = fields(&["/FT/Tx/T(a)", "/FT/Tx/T(b)/MK<</BG[0 1 0]>>", "/FT/Tx/T(c)"]);
    let mut builder = Builder::edit(&file);
    builder
        .fill(&[("a", "x".into())], &FillOptions::default())
        .unwrap();
    let all = inside(&save(&builder));
    assert!(all.contains("0 1 0 rg"));
    assert_eq!(all.matches("/AP<<").count(), 2);
}

#[test]
fn a_form_is_drawn_before_its_page_goes_elsewhere() {
    // The fault of 0.2: a value without a look was lost, and nothing said so.
    let file = fields(&["/FT/Tx/T(a)/V(there)", "/FT/Btn/T(b)/V/On/AS/On"]);
    let blank = open("plain.pdf");
    let mut joined = Builder::new();
    joined.add(&file);
    let mut put = Builder::edit(&blank);
    put.stamp(0, Stamp::Page(&file, 0), &Place::default())
        .unwrap();
    for builder in [joined, put] {
        let bytes = save(&builder);
        assert!(inside(&bytes).contains("<7468657265>"));
        assert_eq!(again(&builder).fields().unwrap(), []);
    }
}

#[test]
fn ticks_are_seen_whatever_they_are_called() {
    // Japanese forms name them in letters of their own, which are no UTF-8.
    let look = "<</Subtype/Form/BBox[0 0 14 14]/Length 11>>stream\n0 0 9 9 re f\nendstream ";
    let none = "<</Subtype/Form/BBox[0 0 14 14]/Length 0>>stream\n\nendstream ";
    let file = with(
        "/Fields[10 0 R]",
        &[
            &at(
                5.0,
                "/FT/Btn/T(a)/AS/Off/AP<</N<</#82#CD 11 0 R/Off 12 0 R>>>>",
            ),
            look,
            none,
        ],
    );
    let filled = fill(&file, &[("a", true.into())]);
    assert_eq!(value(&filled, "a"), true.into());
    let mut joined = Builder::new();
    joined.add(&filled);
    assert!(inside(&save(&joined)).contains("0 0 9 9 re"));
}

#[test]
fn joined_forms_never_share_a_field() {
    let one = fill(&fields(&["/FT/Tx/T(a)"]), &[("a", "one".into())]);
    let two = fill(&fields(&["/FT/Tx/T(a)"]), &[("a", "two".into())]);
    let mut joined = Builder::new();
    joined.add(&one).add(&two);
    let all = inside(&save(&joined));
    assert!(all.contains("<6F6E65>") && all.contains("<74776F>"));
    assert_eq!(again(&joined).fields().unwrap(), []);
    // The form of the file that goes on stays one, and only that.
    let mut edited = Builder::edit(&one);
    edited.add(&two);
    let made = again(&edited);
    let [only] = &made.fields().unwrap()[..] else {
        panic!()
    };
    assert_eq!((only.value.clone(), only.places.len()), ("one".into(), 1));
    assert!(inside(&save(&edited)).contains("<74776F>"));
}

#[test]
fn fields_go_with_their_page() {
    let form = open("form.pdf");
    let all: Vec<String> = form.fields().unwrap().into_iter().map(|f| f.name).collect();
    let mut builder = Builder::edit(&form);
    builder
        .fill(&[("f1", "there".into())], &FillOptions::default())
        .unwrap();
    builder.remove(0).unwrap();
    let left = again(&builder).fields().unwrap();
    assert!(left.len() < all.len() && !left.is_empty());
    assert!(
        left.iter()
            .all(|f| f.places.len() == 1 && f.places[0].area.page == 0)
    );
    assert!(!inside(&save(&builder)).contains("(f0)"));
    // A page that comes twice has its fields once: the second shows what is in them.
    let mut twice = Builder::edit(&form);
    twice
        .fill(&[("f0", "there".into())], &FillOptions::default())
        .unwrap();
    twice.add_page(&form, 0).unwrap();
    let made = again(&twice).fields().unwrap();
    assert_eq!(made.len(), all.len());
    assert!(made.iter().all(|f| f.places.len() == 1));
}

#[test]
fn fields_become_part_of_the_page() {
    let file = fields(&["/FT/Tx/T(a)", "/FT/Tx/T(b)", "/FT/Sig/T(s)"]);
    let make = |flatten: Flatten| {
        let mut builder = Builder::edit(&file);
        let options = FillOptions {
            flatten,
            ..FillOptions::default()
        };
        let values = [("a", "one".into()), ("b", "two".into())];
        builder.fill(&values, &options).unwrap();
        let bytes = save(&builder);
        assert!(inside(&bytes).contains("<6F6E65>") && inside(&bytes).contains("<74776F>"));
        let made = Pdf::open(bytes, &OpenOptions::default()).unwrap();
        let left = made.fields().unwrap();
        left.into_iter().map(|f| f.name).collect::<Vec<_>>()
    };
    assert_eq!(make(Flatten::No), ["a", "b", "s"]);
    assert_eq!(make(Flatten::These(vec!["b".into()])), ["a", "s"]);
    // Somebody is still to sign.
    assert_eq!(make(Flatten::All), ["s"]);
    let options = FillOptions {
        flatten: Flatten::These(vec!["c".into()]),
        ..FillOptions::default()
    };
    let error = Builder::edit(&file).fill(&[], &options).unwrap_err();
    assert_eq!(error.to_string(), "bad_fields\nc: unknown");
}

#[test]
fn a_form_without_fields_left_is_no_form() {
    let file = fields(&["/FT/Tx/T(a)"]);
    let mut builder = Builder::edit(&file);
    let options = FillOptions {
        flatten: Flatten::All,
        ..FillOptions::default()
    };
    builder.fill(&[("a", "one".into())], &options).unwrap();
    let bytes = save(&builder);
    let all = inside(&bytes);
    assert!(!all.contains("/AcroForm") && !all.contains("/Widget"));
}

#[test]
fn what_is_signed_stays_as_it_is() {
    let signed = fields(&["/FT/Tx/T(a)", "/FT/Sig/T(s)/V<</Type/Sig/Contents<00>>>"]);
    assert!(signed.is_signed());
    assert_eq!(value(&signed, "s"), true.into());
    let values = [("a", "one".into())];
    let mut builder = Builder::edit(&signed);
    builder.fill(&values, &FillOptions::default()).unwrap();
    let error = builder.save(&SaveOptions::default());
    assert_eq!(error, Err(Error::Signed));
    let options = SaveOptions {
        signed: true,
        ..SaveOptions::default()
    };
    let anew = Pdf::open(builder.save(&options).unwrap(), &OpenOptions::default()).unwrap();
    assert_eq!(value(&anew, "a"), "one".into());
    // The signature would not be good any more: it is gone, and its field can be signed again.
    assert!(!anew.is_signed());
    assert_eq!(value(&anew, "s"), false.into());
    // Wherever it was written, and with all that says there is one.
    let above = crate::made(&[
        "<</Type/Catalog/Pages 3 0 R/DSS<</Certs[]>>/Perms<</DocMDP 6 0 R>>/AcroForm<</Fields[5 0 R]/SigFlags 3>>>>",
        "<<>>",
        "<</Type/Pages/Kids[4 0 R]/Count 1>>",
        "<</Type/Page/Parent 3 0 R/MediaBox[0 0 200 200]/Annots[7 0 R]>>",
        "<</FT/Sig/T(p)/V 6 0 R/Kids[7 0 R]>>",
        "<</Type/Sig/Contents<00>/Name(Ann)>>",
        "<</Type/Annot/Subtype/Widget/T(s)/Parent 5 0 R/Rect[0 0 50 50]>>",
    ]);
    let above = Pdf::open(above, &OpenOptions::default()).unwrap();
    assert!(above.is_signed());
    let bytes = Builder::edit(&above).save(&options).unwrap();
    let all = inside(&bytes);
    for gone in ["Ann)", "DSS", "Perms", "SigFlags"] {
        assert!(!all.contains(gone), "{gone}");
    }
    let anew = Pdf::open(bytes, &OpenOptions::default()).unwrap();
    assert_eq!(field(&anew, "p.s").kind, FieldKind::Signature);
    assert!(!anew.is_signed());
    // A place to sign is no signature, and is still there when the rest is filled in.
    let empty = fields(&["/FT/Tx/T(a)", "/FT/Sig/T(s)"]);
    let filled = fill(&empty, &values);
    assert_eq!(field(&filled, "s").kind, FieldKind::Signature);
    assert!(!filled.is_signed());
}

#[test]
fn rights_are_kept() {
    let file = fields(&["/FT/Tx/T(a)"]);
    let lock = |fill: bool| {
        let rights = pdf::Rights {
            fill,
            change: fill,
            annotate: fill,
            ..pdf::Rights::ALL
        };
        let options = SaveOptions {
            password: Some(pdf::Password {
                reader: "r".into(),
                owner: "o".into(),
                rights,
                seed: [7; 32],
            }),
            ..SaveOptions::default()
        };
        Builder::edit(&file).save(&options).unwrap()
    };
    let open = |bytes: Vec<u8>, password: &str| {
        let options = OpenOptions {
            password: password.into(),
            ..OpenOptions::default()
        };
        Pdf::open(bytes, &options).unwrap()
    };
    let try_it = |pdf: &Pdf| {
        let values = [("a", "one".into())];
        Builder::edit(pdf).fill(&values, &FillOptions::default())
    };
    let locked = lock(false);
    let reader = open(locked.clone(), "r");
    assert_eq!(reader.fields().unwrap().len(), 1);
    assert_eq!(try_it(&reader), Err(Error::NotAllowed));
    try_it(&open(locked, "o")).unwrap();
    try_it(&open(lock(true), "r")).unwrap();
}

#[test]
fn forms_of_the_other_kind_are_refused() {
    let cover = with(
        "/Fields[]/XFA 10 0 R",
        &["<</Length 0>>stream\n\nendstream "],
    );
    assert_eq!(cover.fields(), Err(Error::Xfa));
    let error = Builder::edit(&cover).fill(&[], &FillOptions::default());
    assert_eq!(error, Err(Error::Xfa));
    // One that is both is filled in here, and the other kind taken out: it would say other values.
    let field = at(5.0, "/FT/Tx/T(a)");
    let both = with(
        "/Fields[10 0 R]/XFA 11 0 R",
        &[&field, "<</Length 0>>stream\n\nendstream "],
    );
    let mut builder = Builder::edit(&both);
    assert!(inside(&save(&builder)).contains("/XFA"));
    let values = [("a", "one".into())];
    builder.fill(&values, &FillOptions::default()).unwrap();
    assert!(!inside(&save(&builder)).contains("/XFA"));
}

#[test]
fn a_form_is_filled_in_step_by_step() {
    let file = fields(&["/FT/Tx/T(a)", "/FT/Tx/T(b)"]);
    let mut builder = Builder::edit(&file);
    let flat = FillOptions {
        flatten: Flatten::These(vec!["a".into()]),
        ..FillOptions::default()
    };
    builder
        .fill(&[("a", "one".into())], &FillOptions::default())
        .unwrap();
    builder.fill(&[("b", "two".into())], &flat).unwrap();
    let bytes = save(&builder);
    assert!(inside(&bytes).contains("<6F6E65>"));
    let left = again(&builder).fields().unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].value, "two".into());
}

#[test]
fn text_that_does_not_fit_is_told() {
    let file = fields(&["/FT/Tx/T(a)", "/FT/Tx/T(b)/Ff 4096/DA(/Helv 20 Tf 0 g)"]);
    let long = "many words ".repeat(60);
    let mut builder = Builder::edit(&file);
    let values = [("a", long.as_str().into()), ("b", long.as_str().into())];
    let filled = builder.fill(&values, &FillOptions::default()).unwrap();
    assert_eq!(filled.cut, ["a", "b"]);
    // All of it is still the value.
    assert_eq!(value(&again(&builder), "a"), long.as_str().into());
    let options = FillOptions {
        smallest: 1.0,
        ..FillOptions::default()
    };
    let filled = builder.fill(&values, &options).unwrap();
    assert_eq!(filled.cut, ["a"]);
}

#[test]
fn limits_of_forms_hold() {
    let small = |fields: usize| OpenOptions {
        fields,
        ..OpenOptions::default()
    };
    let one = at(5.0, "/FT/Tx/T(a)");
    let two = at(20.0, "/FT/Tx/T(b)");
    let file = text("/Fields[10 0 R 11 0 R]", "", &[&one, &two]);
    let tight = Pdf::open(file.as_str(), &small(1)).unwrap();
    assert_eq!(tight.fields(), Err(Error::TooLarge(Limit::Fields)));
    let open = Pdf::open(file.as_str(), &small(2)).unwrap();
    assert_eq!(open.fields().unwrap().len(), 2);
    let options = FillOptions {
        letters: 5,
        ..FillOptions::default()
    };
    let mut builder = Builder::edit(&open);
    let values = |b: &str| [("a", "123".into()), ("b", b.into())];
    builder.fill(&values("12"), &options).unwrap();
    let error = builder.fill(&values("123"), &options);
    assert_eq!(error, Err(Error::TooLarge(Limit::Letters)));
    let options = FillOptions {
        smallest: 0.0,
        ..FillOptions::default()
    };
    assert_eq!(builder.fill(&[], &options), Err(Error::BadSize));
}

#[test]
fn fields_that_hold_each_other_end() {
    let round = with(
        "/Fields[10 0 R 11 0 R 10 0 R 99 0 R 3 0 R null 7]/CO[10 0 R 10 0 R]",
        &[
            "<</T(a)/Kids[11 0 R 10 0 R]/Parent 11 0 R>>",
            &at(
                5.0,
                "/FT/Tx/T(b)/Kids[10 0 R 11 0 R]/Parent 10 0 R/V 11 0 R/DA 11 0 R/MaxLen -7/Opt 11 0 R",
            ),
        ],
    );
    let names: Vec<String> = round
        .fields()
        .unwrap()
        .into_iter()
        .map(|f| f.name)
        .collect();
    for name in &names {
        let _ = Builder::edit(&round).fill(&[(name, "x".into())], &FillOptions::default());
    }
    save(&Builder::edit(&round));
    // Each in the one before.
    let deep = |count: usize| {
        let all: Vec<String> = (0..count)
            .map(|n| match n + 1 < count {
                true => format!("<</T(a)/Kids[{} 0 R]>>", n + 11),
                false => at(5.0, "/FT/Tx/T(a)"),
            })
            .collect();
        let all: Vec<&str> = all.iter().map(String::as_str).collect();
        with("/Fields[10 0 R]", &all).fields()
    };
    assert_eq!(deep(60).unwrap()[0].name.len(), 119);
    assert_eq!(deep(100), Err(Error::TooLarge(Limit::Fields)));
}

/// What each of many fields leads to is large, and there once.
#[test]
fn small_files_never_ask_for_endless_work() {
    let many = 5_000;
    let kids: String = (0..many).map(|n| format!("{} 0 R ", n + 20)).collect();
    let long = "x".repeat(50_000);
    let list = "(a)".repeat(25_000);
    let states: String = (0..12_000).map(|n| format!("/s{n} 5 0 R")).collect();
    for (says, own) in [
        (format!("/FT/Tx/V({long})"), String::new()),
        ("/FT/Tx/V 11 0 R".into(), String::new()),
        ("/FT/Tx/V(a)/DA 11 0 R".into(), String::new()),
        ("/FT/Ch/Opt 12 0 R".into(), String::new()),
        ("/FT/Btn/Opt 12 0 R".into(), String::new()),
        ("/FT/Btn".into(), "/AP 13 0 R".into()),
        ("/FT/Tx/V(a)".into(), "/AP 13 0 R".into()),
        ("/FT/Tx/V(a)".into(), "/AA 13 0 R/MK 13 0 R".into()),
        ("/FT/Tx/V(a)".into(), "/Rect 12 0 R".into()),
        (format!("/FT/Tx/T({long})"), "/T(a)".into()),
    ] {
        let mut file = format!(
            "%PDF-1.7\n1 0 obj<</Type/Catalog/Pages 2 0 R/AcroForm<</NeedAppearances true/Fields[10 0 R]>>>>endobj\n\
            2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj 3 0 obj<</Type/Page/Parent 2 0 R/Annots[{kids}]>>endobj\n\
            10 0 obj<<{says}/Kids[{kids}]>>endobj 11 0 obj({long})endobj 12 0 obj[{list}]endobj\n\
            13 0 obj<</N<<{states}>>/C 12 0 R>>endobj\n"
        );
        for n in 0..many {
            let name = if n % 2 == 0 { "/T(k)" } else { "" };
            let rect = if own.contains("Rect") {
                ""
            } else {
                "/Rect[0 0 9 9]"
            };
            file += &format!(
                "{} 0 obj<</Subtype/Widget/Parent 10 0 R{name}{rect}{own}>>endobj\n",
                n + 20
            );
        }
        file += "trailer<</Root 1 0 R>>";
        let options = OpenOptions {
            unpacked: 5 << 20,
            ..OpenOptions::default()
        };
        let pdf = Pdf::open(file, &options).unwrap();
        let begun = std::time::Instant::now();
        let _ = pdf.fields();
        let mut builder = Builder::edit(&pdf);
        if builder.fill(&[], &FillOptions::default()).is_ok() {
            let _ = builder.save(&SaveOptions::default());
        }
        let mut joined = Builder::new();
        let _ = joined.add(&pdf).save(&SaveOptions::default());
        eprintln!(
            "{:?} {} {own}",
            begun.elapsed(),
            &says[..12.min(says.len())]
        );
        let took = begun.elapsed().as_secs();
        assert!(
            took < 10,
            "{took} s for {} {own}",
            &says[..12.min(says.len())]
        );
    }
}

#[test]
fn spoilt_forms_are_filled_in_or_refused() {
    let mut chance = Chance(0xF0F0_1234_5678_9ABC);
    let mut filled = 0;
    for good in [kinds().into_bytes(), bytes("form.pdf")] {
        for n in 0..3000 {
            let spoilt = spoil(&good, &mut chance);
            let Ok(pdf) = Pdf::open(spoilt, &OpenOptions::default()) else {
                continue;
            };
            let Ok(all) = pdf.fields() else {
                continue;
            };
            let values: Vec<(&str, Value)> = all
                .iter()
                .filter_map(|f| {
                    let last = f.choices.last().map(|c| c.value.clone());
                    let value = match f.kind {
                        FieldKind::Text if f.password => return None,
                        FieldKind::Text => "x".into(),
                        FieldKind::TickBox => true.into(),
                        FieldKind::RoundButtons | FieldKind::DropDown => last?.into(),
                        FieldKind::List if f.several => vec![last?].into(),
                        FieldKind::List => last?.into(),
                        FieldKind::PushButton | FieldKind::Signature => return None,
                    };
                    Some((f.name.as_str(), value))
                })
                .collect();
            let mut builder = Builder::edit(&pdf);
            let options = FillOptions {
                flatten: if n % 4 == 0 {
                    Flatten::All
                } else {
                    Flatten::No
                },
                ..FillOptions::default()
            };
            // Two of one name and different kinds take nothing.
            if builder.fill(&values, &options).is_err() {
                continue;
            }
            let anew = SaveOptions {
                signed: true,
                ..SaveOptions::default()
            };
            let Ok(made) = builder.save(&anew) else {
                continue;
            };
            let made = Pdf::open(made, &OpenOptions::default()).unwrap();
            let now = made.fields().unwrap();
            if options.flatten == Flatten::All {
                assert!(
                    now.iter()
                        .all(|f| f.kind == FieldKind::Signature || f.places.is_empty())
                );
                continue;
            }
            for (name, value) in &values {
                let own = now.iter().find(|f| f.name == *name);
                // Fields that stand nowhere are kept, too.
                assert_eq!(own.map(|f| &f.value), Some(value), "{n} {name}");
            }
            filled += 1;
        }
    }
    assert!(filled > 2000, "only {filled} filled in");
}

#[test]
fn what_adobe_let_readers_do_is_no_longer_said() {
    // It is a signature of the file as it was: a change makes it invalid, and their programs then complain.
    let file = text("/Fields[10 0 R]", "", &[&at(5.0, "/FT/Tx/T(a)")]);
    let file = file.replace("/Type/Catalog", "/Type/Catalog/Perms<</UR3<</Type/Sig>>>>");
    let pdf = Pdf::open(file, &OpenOptions::default()).unwrap();
    assert!(!pdf.is_signed());
    assert!(!inside(&save(&Builder::edit(&pdf))).contains("/Perms"));
}

#[test]
fn the_form_of_the_example_is_filled_in() {
    let form = open("order.pdf");
    let kinds: Vec<_> = form.fields().unwrap().iter().map(|f| f.kind).collect();
    assert_eq!(
        kinds,
        [
            FieldKind::Text,
            FieldKind::DropDown,
            FieldKind::Text,
            FieldKind::TickBox,
            FieldKind::RoundButtons,
            FieldKind::Signature,
        ]
    );
    let filled = fill(
        &form,
        &[("customer.country", "CN".into()), ("pay", "card".into())],
    );
    assert_eq!(value(&filled, "customer.country"), "CN".into());
    assert_eq!(value(&filled, "pay"), "card".into());
    assert!(!filled.is_signed());
}
