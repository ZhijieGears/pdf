//! PDF files: joined, split, stamped, filled in, locked, laid out from data, drawn, read.
#![cfg_attr(
    all(feature = "layout", feature = "preview", feature = "text", feature = "typefaces"),
    doc = include_str!("../README.md")
)]

mod build;
#[cfg(any(feature = "preview", feature = "text"))]
mod check;
mod content;
mod crypt;
mod drawn;
mod error;
mod fill;
mod filter;
mod font;
mod form;
mod glyphs;
#[cfg(feature = "layout")]
mod layout;
#[cfg(any(feature = "preview", feature = "text"))]
mod letters;
mod look;
mod object;
mod page;
mod pdf;
mod pen;
mod picture;
#[cfg(feature = "preview")]
mod preview;
mod read;
#[cfg(feature = "text")]
mod text;
#[cfg(feature = "typefaces")]
mod typeface;
mod write;

pub use build::{Builder, Password, SaveOptions, Stamp};
pub use drawn::Differing;
pub use error::{Error, Fault, FieldFault, Limit, Why};
pub use fill::{FillOptions, Filled, Flatten};
pub use form::{Choice, Field, FieldKind, FieldPlace, Value};
#[cfg(feature = "layout")]
pub use layout::{Press, PrintOptions, Printed, Standard, Style, Template};
pub use page::{Anchor, Place};
pub use pdf::{Attachment, Page, Pdf, Rights};
pub use picture::Picture;
#[cfg(feature = "preview")]
pub use preview::PreviewOptions;
pub use read::OpenOptions;
#[cfg(feature = "text")]
pub use text::{TextOptions, Word};
#[cfg(feature = "typefaces")]
pub use typeface::Typefaces;
