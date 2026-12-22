//! Everything together, on files other programs made.
#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "tests"
)]

mod broken;
mod join;
#[cfg(feature = "layout")]
mod layout;
mod open;
#[cfg(feature = "preview")]
mod preview;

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
