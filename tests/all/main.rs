//! Everything together, on files other programs made.
#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "tests"
)]

mod append;
mod attached;
#[cfg(feature = "read")]
mod blackout;
mod broken;
#[cfg(feature = "read")]
mod clean;
#[cfg(feature = "read")]
mod compare;
#[cfg(feature = "read")]
mod drawn;
mod form;
mod forms;
mod join;
#[cfg(feature = "layout")]
mod layout;
mod notes;
mod open;
#[cfg(feature = "read")]
mod pictures;
#[cfg(feature = "preview")]
mod preview;
#[cfg(feature = "read")]
mod scanned;
mod seen;
#[cfg(feature = "read")]
mod table;
#[cfg(feature = "read")]
mod text;

use pdf::{Builder, Error, OpenOptions, Pdf, SaveOptions};

fn bytes(name: &str) -> Vec<u8> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/");
    std::fs::read(format!("{path}{name}")).unwrap()
}

fn open(name: &str) -> Pdf {
    Pdf::open(bytes(name), &OpenOptions::default()).unwrap()
}

fn with(name: &str, password: &str) -> Result<Pdf, Error> {
    let options = OpenOptions {
        password: password.into(),
        ..OpenOptions::default()
    };
    Pdf::open(bytes(name), &options)
}

fn save(builder: &Builder<'_>) -> Vec<u8> {
    builder.save(&SaveOptions::default()).unwrap()
}

fn again(builder: &Builder<'_>) -> Pdf {
    Pdf::open(save(builder), &OpenOptions::default()).unwrap()
}

/// The sizes of the pages in whole millimetres.
fn sizes(pdf: &Pdf) -> Vec<(i64, i64)> {
    let round = |p: &pdf::Page| (p.width.round() as i64, p.height.round() as i64);
    pdf.pages().iter().map(round).collect()
}

/// All that is packed in a file, unpacked: to look for words in it.
fn inside(bytes: &[u8]) -> String {
    let mut all = String::from_utf8_lossy(bytes).into_owned();
    let mut at = 0;
    while let Some(n) = memchr::memmem::find(&bytes[at..], b"stream\n") {
        at += n + 7;
        let mut out = Vec::new();
        let mut unzip = flate2::read::ZlibDecoder::new(&bytes[at..]);
        if std::io::Read::read_to_end(&mut unzip, &mut out).is_ok() {
            all.push('\n');
            all.push_str(&String::from_utf8_lossy(&out));
        }
    }
    all
}

/// A file of these objects, numbered from 1; the first is the catalog.
fn made(objects: &[&str]) -> String {
    let objects = objects.iter().enumerate();
    let all: String = objects
        .map(|(n, o)| format!("{} 0 obj{o}endobj\n", n + 1))
        .collect();
    format!("%PDF-1.7\n{all}trailer<</Root 1 0 R/Info 2 0 R>>")
}

/// An object that is a stream.
fn stream(said: &str, content: &str) -> String {
    let long = content.len();
    format!("<<{said}/Length {long}>>stream\n{content}\nendstream ")
}

/// A page drawn by these words, with Helvetica as `F`.
#[cfg(feature = "read")]
fn drawn(size: &str, content: &str) -> Pdf {
    let file = format!(
        "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj 2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj \
        3 0 obj<</Type/Page/Parent 2 0 R/MediaBox{size}/Contents 4 0 R/Resources<</Font<</F 5 0 R>>>>>>endobj \
        4 0 obj<</Length {}>>stream\n{content}\nendstream endobj \
        5 0 obj<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>endobj trailer<</Root 1 0 R>>",
        content.len()
    );
    Pdf::open(file, &OpenOptions::default()).unwrap()
}

/// A small file whose page uses something ten times that uses something else ten times, thirty times over.
#[cfg(any(feature = "read", feature = "preview"))]
fn bomb() -> String {
    let mut file = String::from(
        "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj 2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj \
        3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 72 72]/Contents 10 0 R/Resources<</XObject<</A 11 0 R>>>>>>endobj ",
    );
    let content = "/A Do ".repeat(10);
    for n in 10..40 {
        file += &format!(
            "{n} 0 obj<</Subtype/Form/BBox[0 0 72 72]/Resources<</XObject<</A {} 0 R>>>>/Length {}>>stream\n{content}\nendstream endobj ",
            n + 1,
            content.len()
        );
    }
    file + "trailer<</Root 1 0 R>>"
}
