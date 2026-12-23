use pdf::{Anchor, Builder, OpenOptions, Pdf, Place, SaveOptions, Stamp};

use crate::{bytes, open};

/// Numbers that look like chance, and are the same every time.
pub struct Chance(pub u64);

impl Chance {
    pub fn below(&mut self, most: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % most as u64) as usize
    }
}

pub fn spoil(good: &[u8], chance: &mut Chance) -> Vec<u8> {
    const WORDS: [&[u8]; 12] = [
        b"-1",
        b"0",
        b"99999999999999999999",
        b"/Kids",
        b"/Parent",
        b"1 0 R",
        b"<<",
        b"]",
        b"endobj",
        b"stream",
        b"/Length",
        b"4294967295",
    ];
    let mut bytes = good.to_vec();
    for _ in 0..=chance.below(4) {
        let at = chance.below(bytes.len());
        match chance.below(5) {
            0 => bytes[at] = chance.below(256) as u8,
            1 => bytes.truncate(at + 1),
            2 => {
                let word = WORDS[chance.below(WORDS.len())];
                let end = (at + word.len()).min(bytes.len());
                bytes.splice(at..end, word.iter().copied());
            }
            3 => {
                let end = (at + chance.below(200)).min(bytes.len());
                bytes.drain(at..end);
            }
            _ => {
                let end = (at + chance.below(200)).min(bytes.len());
                let part = bytes[at..end].to_vec();
                bytes.splice(at..at, part);
            }
        }
        if bytes.is_empty() {
            break;
        }
    }
    bytes
}

#[test]
fn spoilt_files_never_do_harm() {
    let label = open("label.pdf");
    let mut chance = Chance(0x5EED_1234_5678_9ABC);
    let mut opened = 0;
    for name in [
        "plain",
        "form",
        "packed",
        "open-lock",
        "attached",
        "turned",
        "linear",
        "no-table",
    ] {
        let good = bytes(&format!("{name}.pdf"));
        for _ in 0..800 {
            let Ok(pdf) = Pdf::open(spoil(&good, &mut chance), &OpenOptions::default()) else {
                continue;
            };
            opened += 1;
            let _ = (
                pdf.about().title,
                pdf.is_signed(),
                pdf.rights(),
                pdf.attachments(),
            );
            let mut joined = Builder::new();
            joined.add(&label).add(&pdf);
            let mut edited = Builder::edit(&pdf);
            for n in 0..pdf.pages().len() {
                let place = Place {
                    anchor: Anchor::Top,
                    ..Place::default()
                };
                let _ = edited.stamp(n, Stamp::Page(&label, 0), &place);
                let _ = joined.stamp(0, Stamp::Page(&pdf, n), &place);
            }
            for builder in [joined, edited] {
                if let Ok(made) = builder.save(&SaveOptions::default()) {
                    let pages = Pdf::open(made, &OpenOptions::default())
                        .unwrap()
                        .pages()
                        .len();
                    assert_eq!(pages, builder.pages().len());
                }
            }
        }
    }
    assert!(opened > 3000, "only {opened} opened");
}

#[test]
fn what_goes_round_in_circles_ends() {
    for text in [
        // A tree that holds itself, a list of tables that does, content that leads to itself.
        "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj 2 0 obj<</Type/Pages/Kids[2 0 R 2 0 R 3 0 R]>>endobj 3 0 obj<</Type/Page/Contents 4 0 R/MediaBox 4 0 R>>endobj 4 0 obj 4 0 R endobj trailer<</Root 1 0 R/Prev 0>>",
        "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R/Outlines 5 0 R>>endobj 2 0 obj<</Type/Pages/Kids[3 0 R]>>endobj 3 0 obj<</Type/Page>>endobj 5 0 obj<</First 5 0 R/Next 5 0 R/Dest[3 0 R]>>endobj trailer<</Root 1 0 R>>",
    ] {
        let pdf = Pdf::open(text, &OpenOptions::default()).unwrap();
        let mut builder = Builder::new();
        builder.add(&pdf).bookmark("a", 0, 0).unwrap();
        builder.save(&SaveOptions::default()).unwrap();
    }
    let deep = format!("%PDF-1.4\n1 0 obj{}endobj", "[".repeat(1 << 20));
    assert!(Pdf::open(deep, &OpenOptions::default()).is_err());
}

#[cfg(feature = "preview")]
#[test]
fn spoilt_pages_are_drawn_or_refused() {
    let mut chance = Chance(0xFACE_1234_5678_9ABC);
    let options = pdf::PreviewOptions {
        dpi: 20,
        dots: 1_000_000,
        ..Default::default()
    };
    let mut drawn = 0;
    for name in ["plain", "form", "label", "turned"] {
        let good = bytes(&format!("{name}.pdf"));
        for _ in 0..500 {
            if let Ok(pdf) = Pdf::open(spoil(&good, &mut chance), &OpenOptions::default()) {
                drawn += usize::from(pdf.preview(0, &options).is_ok());
            }
        }
    }
    assert!(drawn > 1000, "only {drawn} drawn");
}
