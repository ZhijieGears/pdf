//! PDF files: joined, split, stamped, locked, laid out from data, drawn, read.
#![cfg_attr(
    all(feature = "layout", feature = "preview", feature = "text"),
    doc = include_str!("../README.md")
)]

mod build;
#[cfg(any(feature = "preview", feature = "text"))]
mod check;
mod content;
mod crypt;
mod error;
mod filter;
#[cfg(feature = "layout")]
mod layout;
#[cfg(any(feature = "preview", feature = "text"))]
mod letters;
mod object;
mod page;
mod pdf;
mod picture;
#[cfg(feature = "preview")]
mod preview;
mod read;
#[cfg(feature = "text")]
mod text;
mod write;

pub use build::{Builder, Password, SaveOptions, Stamp};
pub use error::{Error, Fault, Limit};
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
