use pdf::{Error, Limit, OpenOptions, Pdf, Rights};

use crate::{bytes, open, sizes, with};

#[test]
fn every_way_of_writing_a_file_is_read() {
    for name in [
        "plain",
        "linear",
        "packed",
        "packed-bad",
        "no-table",
        "bad-offset",
        "cut",
    ] {
        let pdf = open(&format!("{name}.pdf"));
        assert_eq!(sizes(&pdf), [(210, 297); 5], "{name}");
        assert_eq!(pdf.rights(), None);
    }
    assert_eq!(open("plain.pdf").about().title, "Plain ä");
}

#[test]
fn turned_and_cut_pages_have_the_size_people_see() {
    let seen = [(210, 297), (297, 210), (106, 141), (594, 420), (210, 297)];
    assert_eq!(sizes(&open("turned.pdf")), seen);
}

#[test]
fn locked_files_open_with_either_password() {
    let ciphers = [
        ("rc4-40", "u"),
        ("rc4-128", "u"),
        ("aes-128", "u"),
        ("aes-256", "ü"),
    ];
    for (name, reader) in ciphers {
        let name = format!("{name}.pdf");
        for password in [reader, "o"] {
            let pdf = with(&name, password).unwrap();
            assert_eq!(
                (pdf.pages().len(), pdf.about().title),
                (5, "Plain ä".into()),
                "{name}"
            );
            assert_eq!(pdf.is_owner(), password == "o", "{name}");
        }
        for password in ["", "x"] {
            assert_eq!(with(&name, password).unwrap_err(), Error::Locked, "{name}");
        }
    }
    let locked = open("open-lock.pdf");
    assert!(!locked.is_owner() && open("plain.pdf").is_owner());
    // Everybody can read it: a password that is none does not keep them out.
    assert!(!with("open-lock.pdf", "x").unwrap().is_owner());
    assert!(with("open-lock.pdf", "o").unwrap().is_owner());
    assert!(open("no-table.pdf").is_repaired() && !open("plain.pdf").is_repaired());
    let rights = locked.rights().unwrap();
    let says = Rights {
        copy: false,
        change: false,
        ..Rights::ALL
    };
    assert_eq!(
        (rights.print, rights.change, rights.copy),
        (says.print, says.change, says.copy)
    );
}

#[test]
fn a_lock_nobody_knows_is_said() {
    let file = String::from_utf8_lossy(&bytes("aes-128.pdf")).into_owned();
    // Another program of locking than the one everybody has.
    let bytes = bytes("aes-128.pdf");
    assert!(file.contains("/Filter /Standard"));
    let at = memchr::memmem::find(&bytes, b"/Filter /Standard").unwrap();
    let mut other = bytes;
    other[at + 9..at + 17].copy_from_slice(b"Notknown");
    let error = Pdf::open(other, &OpenOptions::default()).unwrap_err();
    assert_eq!(error, Error::UnknownLock);
}

#[test]
fn files_inside_come_out() {
    let files = open("attached.pdf").attachments().unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].name, "rechnung.xml");
    assert_eq!(files[0].media_type, "text/xml");
    assert_eq!(files[0].bytes, "<a>é</a>".as_bytes());
    assert_eq!(open("plain.pdf").attachments().unwrap(), []);
}

#[test]
fn signed_files_say_so() {
    let signed = |value: &str| {
        let text = format!(
            "%PDF-1.7\n1 0 obj<</Type/Catalog/Pages 2 0 R/AcroForm<</SigFlags 1/Fields[4 0 R]>>>>endobj\n\
            2 0 obj<</Type/Pages/Count 1/Kids[3 0 R]>>endobj 3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 72 72]>>endobj\n\
            4 0 obj<</FT/Sig/T(a){value}>>endobj trailer<</Root 1 0 R>>"
        );
        let pdf = Pdf::open(text, &OpenOptions::default()).unwrap();
        assert!((pdf.pages()[0].width - 25.4).abs() < 1e-9);
        pdf.is_signed()
    };
    assert!(!open("form.pdf").is_signed());
    assert!(signed("/V<</Type/Sig/Filter/Adobe.PPKLite/Contents<00>>>"));
    // A place to sign is no signature.
    assert!(!signed(""));
}

#[test]
fn an_opened_file_is_asked_again_and_again() {
    let options = OpenOptions {
        unpacked: 100_000,
        ..OpenOptions::default()
    };
    let pdf = Pdf::open(crate::bytes("attached.pdf"), &options).unwrap();
    for _ in 0..200 {
        assert!(!pdf.attachments().unwrap().is_empty());
    }
}

#[test]
fn what_is_no_pdf_is_damaged() {
    for bytes in [&b""[..], b"hello", b"PK\x03\x04", b"%PDF-1.7\n%%EOF"] {
        assert_eq!(
            Pdf::open(bytes, &OpenOptions::default()).unwrap_err(),
            Error::Damaged
        );
    }
}

#[test]
fn limits_hold() {
    let usual = OpenOptions::default;
    let cases = [
        (
            OpenOptions {
                objects: 10,
                ..usual()
            },
            Limit::Objects,
        ),
        (
            OpenOptions {
                pages: 4,
                ..usual()
            },
            Limit::Pages,
        ),
        (
            OpenOptions {
                unpacked: 100,
                ..usual()
            },
            Limit::Unpacked,
        ),
    ];
    for (options, limit) in cases {
        let error = Pdf::open(bytes("packed.pdf"), &options).unwrap_err();
        assert_eq!(error, Error::TooLarge(limit));
        assert_eq!(error.to_string(), format!("too_large: {}", limit.code()));
    }
}

#[test]
fn a_number_that_was_never_used_is_no_damage() {
    // As older programs write it: in use, at the very beginning.
    let file = "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 3 0 R>>endobj\n\
        3 0 obj<</Type/Pages/Kids[4 0 R]/Count 1>>endobj\n\
        4 0 obj<</Type/Page/Parent 3 0 R/MediaBox[0 0 100 100]>>endobj\n";
    let at = |n: usize| file.find(&format!("\n{n} 0 obj")).map_or(0, |at| at + 1);
    let rows: String = (1..5)
        .map(|n| format!("{:010} {:05} n \n", at(n), if n == 2 { 65536 } else { 0 }))
        .collect();
    let whole = format!(
        "{file}xref\n0 5\n0000000000 65535 f \n{rows}trailer<</Size 5/Root 1 0 R>>\nstartxref\n{}\n%%EOF",
        file.len()
    );
    let pdf = Pdf::open(whole, &OpenOptions::default()).unwrap();
    assert!(!pdf.is_repaired() && pdf.pages().len() == 1);
}
