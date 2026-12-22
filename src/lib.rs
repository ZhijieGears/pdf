//! PDF files: joined, split, stamped, locked, laid out from data, drawn.
#![cfg_attr(
    all(feature = "layout", feature = "preview"),
    doc = include_str!("../README.md")
)]

mod build;
mod crypt;
mod error;
mod filter;
#[cfg(feature = "layout")]
mod layout;
mod object;
mod page;
mod pdf;
mod picture;
#[cfg(feature = "preview")]
mod preview;
mod read;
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
