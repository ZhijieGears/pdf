//! What people do not see of a file, and files without it.

use pdf::{CleanOptions, Error, OpenOptions, Pdf, ReadOptions, Unseen};

use crate::form::fields;
use crate::{inside, made, stream};

/// All kinds of things that are not to be seen, or that do something.
fn full() -> Pdf {
    let content = "BT /F 12 Tf 20 250 Td (Plain) Tj 3 Tr 0 -20 Td (unseen) Tj 0 Tr 0 500 Td (beyond) Tj ET \
        /OC /Off BDC 0 0 m 50 60 l S 0 0 7 7 re W f BT /F 12 Tf 20 100 Td (draft) Tj ET /X Do EMC \
        /OC /On BDC BT /F 12 Tf 20 80 Td (shown) Tj ET EMC /OC /Both BDC BT /F 12 Tf 20 60 Td (both) Tj ET EMC \
        /OC /Rule BDC BT /F 12 Tf 20 40 Td (rule) Tj ET EMC /Layered Do";
    let form = "/Subtype/Form/BBox[0 0 300 300]/Resources<</Font<</F 6 0 R>>>>/PTEX.FileName(/home/maker/form.pdf)";
    let objects = [
        "<</Type/Catalog/Pages 3 0 R/Metadata 9 0 R/OpenAction<</S/JavaScript/JS(app.beep\\(\\))>>/Names<</EmbeddedFiles<</Names[(a)10 0 R]>>\
        /JavaScript<</Names[(j)<</S/JavaScript/JS(run)>>]>>>>/AcroForm<</Fields[16 0 R]/XFA 9 0 R>>/OCProperties<</OCGs[12 0 R 13 0 R]\
        /D<</Order[12 0 R 13 0 R]/OFF[12 0 R]>>>>>>".to_owned(),
        "<</Title(Offer)/Author(Ann)/Producer(Maker 1)/CreationDate(D:20260102030405Z)>>".to_owned(),
        "<</Type/Pages/Kids[4 0 R]/Count 1>>".to_owned(),
        "<</Type/Page/Parent 3 0 R/MediaBox[0 0 300 300]/Contents 5 0 R/Thumb 7 0 R/AA<</O<</S/Launch/F(x.exe)>>>>/Annots[14 0 R 15 0 R 16 0 R 17 0 R 18 0 R]\
        /Resources<</Font<</F 6 0 R>>/XObject<</X 7 0 R/Layered 8 0 R/Never 20 0 R>>/Properties<</Off 12 0 R/On 13 0 R/Both 19 0 R\
        /Rule<</Type/OCMD/VE[/Not[/Or 12 0 R 13 0 R]]>>>>>>>>".to_owned(),
        stream("", content),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>".to_owned(),
        stream(form, "BT /F 12 Tf 200 100 Td (in a form) Tj ET"),
        stream(&(form.to_owned() + "/OC 12 0 R"), "BT /F 12 Tf 200 120 Td (layered) Tj ET"),
        stream("/Type/Metadata/Subtype/XML", "<x>Ann</x>"),
        "<</Type/Filespec/F(data.xml)/EF<</F 11 0 R>>>>".to_owned(),
        stream("/Type/EmbeddedFile", "attached"),
        "<</Type/OCG/Name(Draft)>>".to_owned(),
        "<</Type/OCG/Name(Final)>>".to_owned(),
        "<</Type/Annot/Subtype/Link/Rect[0 0 9 9]/A<</S/URI/URI(https://example.com/a)/Next<</S/JavaScript/JS(then)>>>>>>".to_owned(),
        "<</Type/Annot/Subtype/Link/Rect[0 0 9 9]/A<</S/GoTo/D[4 0 R/Fit]>>>>".to_owned(),
        "<</Type/Annot/Subtype/Widget/FT/Tx/T(sum)/V(7)/Rect[200 100 280 120]/AA<</C<</S/JavaScript/JS(sum)>>>>>>".to_owned(),
        "<</Type/Annot/Subtype/Highlight/Rect[0 0 9 9]/Contents(look)>>".to_owned(),
        "<</Type/Annot/Subtype/Screen/Rect[0 0 9 9]/A<</S/Rendition/OP 0/AN 18 0 R>>>>".to_owned(),
        "<</Type/OCMD/OCGs[12 0 R 13 0 R]/P/AllOn>>".to_owned(),
        stream("/Subtype/Image/Width 1/Height 1/BitsPerComponent 8/ColorSpace/DeviceGray", "z"),
    ];
    let objects: Vec<&str> = objects.iter().map(String::as_str).collect();
    Pdf::open(made(&objects), &OpenOptions::default()).unwrap()
}

fn text(pdf: &Pdf) -> String {
    pdf.text(0, &ReadOptions::default()).unwrap()
}

#[test]
fn what_people_do_not_see_is_told() {
    let own = full().unseen(&ReadOptions::default()).unwrap();
    let say = |all: &[&str]| all.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    let is = Unseen {
        about: vec![
            pair("Title", "Offer"),
            pair("Author", "Ann"),
            pair("Producer", "Maker 1"),
            pair("CreationDate", "D:20260102030405Z"),
            pair("XMP", "<x>Ann</x>"),
        ],
        attachments: say(&["data.xml"]),
        actions: say(&["JavaScript", "Launch", "Rendition", "Screen", "XFA"]),
        layers: say(&["Draft"]),
        hidden: vec![0],
        notes: 1,
        links: say(&["https://example.com/a"]),
    };
    assert_eq!(own, is);
}

#[test]
fn what_people_do_not_see_goes() {
    let pdf = full();
    let (file, went) = pdf.clean(&CleanOptions::default()).unwrap();
    let all = inside(&file);
    for gone in [
        "Offer",
        "Ann)",
        "Maker",
        "PTEX",
        "Metadata",
        "Thumb",
        "attached",
        "data.xml",
        "JavaScript",
        "app.beep",
        "x.exe",
        "Rendition",
        "XFA",
        "Draft",
        "draft",
        "in a form",
        "layered",
        "50 60",
        "7 7 re f",
    ] {
        assert!(!all.contains(gone), "{gone}");
    }
    assert_eq!((went.notes, went.hidden.len(), went.links.len()), (0, 0, 0));
    let new = Pdf::open(file, &OpenOptions::default()).unwrap();
    assert_eq!(text(&new), "Plain\nunseen\nshown\n7");
    assert!(all.contains("example.com/a") && all.contains("look") && all.contains("Final"));
    assert!(all.contains("GoTo") && new.fields().unwrap().len() == 1);
    // Once more: nothing is left to take out.
    let (_, went) = new.clean(&CleanOptions::default()).unwrap();
    assert_eq!(went, Unseen::default());

    let whole = CleanOptions {
        hidden: true,
        notes: true,
        links: true,
        ..CleanOptions::default()
    };
    let (file, went) = pdf.clean(&whole).unwrap();
    let all = inside(&file);
    for gone in ["unseen", "beyond", "look", "example.com"] {
        assert!(!all.contains(gone), "{gone}");
    }
    assert_eq!((went.notes, went.hidden, went.links.len()), (1, vec![0], 1));
}

#[test]
fn only_what_was_asked_for_goes() {
    let none = CleanOptions {
        about: false,
        attachments: false,
        actions: false,
        layers: false,
        ..CleanOptions::default()
    };
    let (file, went) = full().clean(&none).unwrap();
    let all = inside(&file);
    for there in [
        "Offer", "<x>Ann", "attached", "app.beep", "x.exe", "XFA", "Draft", "draft", "unseen",
        "beyond",
    ] {
        assert!(all.contains(there), "{there}");
    }
    assert_eq!(went, Unseen::default());
}

#[test]
fn a_signed_file_is_cleaned_only_if_allowed() {
    let signed = fields(&["/FT/Sig/T(s)/V<</Type/Sig/ByteRange[0 1 2 3]/Contents<00>>>"]);
    let error = signed.clean(&CleanOptions::default()).unwrap_err();
    assert_eq!(error, Error::Signed);
    let options = CleanOptions {
        signed: true,
        ..CleanOptions::default()
    };
    let (file, _) = signed.clean(&options).unwrap();
    assert!(!inside(&file).contains("ByteRange"));
}

#[test]
fn what_programs_wrote_where_it_does_not_belong_goes() {
    let file = made(&[
        "<</Type/Catalog/Pages 3 0 R/Lang(en)/Info<</Producer(Maker 7)/Count 1>>/MakersOwn(Ann)/Odd[1]>>",
        "<<>>",
        "<</Type/Pages/Kids[4 0 R]/Count 1>>",
        "<</Type/Page/Parent 3 0 R/MediaBox[0 0 100 100]>>",
    ]);
    let pdf = Pdf::open(file, &OpenOptions::default()).unwrap();
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    let own = pdf.unseen(&ReadOptions::default()).unwrap();
    let is = [
        pair("Producer", "Maker 7"),
        pair("MakersOwn", "Ann"),
        pair("Odd", ""),
    ];
    assert_eq!(own.about, is);
    let (file, went) = pdf.clean(&CleanOptions::default()).unwrap();
    let all = inside(&file);
    assert_eq!(went.about, is);
    for gone in ["Info<", "Maker", "Ann", "Odd"] {
        assert!(!all.contains(gone), "{gone}");
    }
    assert!(all.contains("/Lang(en)"));
}
