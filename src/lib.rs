//! PDF files: joined, split, stamped, filled in, locked, laid out from data, drawn, read.
#![cfg_attr(
    all(feature = "layout", feature = "preview", feature = "read", feature = "typefaces"),
    doc = include_str!("../README.md")
)]

mod about;
mod append;
mod attached;
#[cfg(feature = "read")]
mod blackout;
#[cfg(feature = "read")]
mod blank;
mod build;
#[cfg(any(feature = "preview", feature = "read"))]
mod check;
#[cfg(feature = "read")]
mod clean;
#[cfg(feature = "read")]
mod compare;
mod content;
mod copy;
mod crypt;
#[cfg(feature = "read")]
mod cut;
mod drawn;
mod error;
mod file;
mod fill;
mod filter;
mod font;
mod form;
mod forms;
mod glyphs;
#[cfg(feature = "read")]
mod grid;
#[cfg(feature = "read")]
mod jpeg;
#[cfg(feature = "layout")]
mod layout;
mod leads;
#[cfg(any(feature = "preview", feature = "read"))]
mod letters;
#[cfg(feature = "read")]
mod lines;
mod look;
mod notes;
mod object;
#[cfg(feature = "read")]
mod ops;
mod outline;
mod page;
mod pdf;
mod pen;
mod picture;
#[cfg(feature = "read")]
mod pictures;
#[cfg(feature = "preview")]
mod preview;
#[cfg(feature = "read")]
mod reader;
#[cfg(feature = "read")]
mod rewrite;
mod scanned;
#[cfg(feature = "read")]
mod seek;
#[cfg(feature = "read")]
mod sheets;
#[cfg(feature = "read")]
mod shrink;
#[cfg(feature = "read")]
mod sweep;
#[cfg(feature = "read")]
mod table;
#[cfg(feature = "read")]
mod text;
#[cfg(feature = "typefaces")]
mod typeface;
#[cfg(feature = "read")]
mod unread;
mod write;

pub use about::About;
pub use attached::{Attachment, Relation};
#[cfg(feature = "read")]
pub use blackout::{BlackOut, BlackedOut};
pub use build::{Builder, Password, SaveOptions, Stamp};
#[cfg(feature = "read")]
pub use clean::{CleanOptions, Unseen};
#[cfg(feature = "read")]
pub use compare::{Change, Comparison};
pub use drawn::Differing;
pub use error::{Error, Fault, FieldFault, Limit, Why};
pub use file::OpenOptions;
pub use fill::{FillOptions, Filled, Flatten};
pub use form::{Choice, Field, FieldKind, FieldPlace, Value};
pub use forms::{FieldStyle, Side};
#[cfg(feature = "layout")]
pub use layout::{Press, PrintOptions, Printed, Standard, Style, Template};
pub use notes::{Note, NoteKind, Target};
pub use outline::Bookmark;
pub use page::{Anchor, Area, Place};
pub use pdf::{Page, Pdf, Rights};
pub use picture::Picture;
#[cfg(feature = "read")]
pub use pictures::{PictureOptions, PlacedPicture};
#[cfg(feature = "preview")]
pub use preview::PreviewOptions;
#[cfg(feature = "read")]
pub use reader::ReadOptions;
pub use scanned::ScannedWord;
#[cfg(feature = "read")]
pub use seek::{Hit, Seek};
#[cfg(feature = "read")]
pub use shrink::{PictureSize, ShrinkOptions, Shrunk};
#[cfg(feature = "read")]
pub use table::{Cell, Table, TableOptions};
#[cfg(feature = "read")]
pub use text::Word;
#[cfg(feature = "typefaces")]
pub use typeface::Typefaces;
