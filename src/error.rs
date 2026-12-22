use std::fmt;

/// What there may be too much of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Limit {
    /// Objects in a file.
    Objects,
    /// Pages in a file, or in the one being made.
    Pages,
    /// Bytes that had to be unpacked.
    Unpacked,
    /// Bytes of data to lay out.
    Data,
    /// Dots of a picture of a page.
    Dots,
    /// Letters on a page.
    Letters,
}

impl Limit {
    /// Its name in small letters.
    pub fn code(self) -> &'static str {
        match self {
            Self::Objects => "objects",
            Self::Pages => "pages",
            Self::Unpacked => "unpacked",
            Self::Data => "data",
            Self::Dots => "dots",
            Self::Letters => "letters",
        }
    }
}

/// Something wrong with a layout, or worth a look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    /// The file it is in; empty if in none.
    pub file: String,
    /// Its line, from 1; 0 if in none.
    pub line: usize,
    /// Its letter in the line, from 1; 0 if in none.
    pub column: usize,
    /// What is wrong, in English, for those who write layouts.
    pub message: String,
}

/// Why something could not be done. [`Error::code`] is what programs go by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// It is no PDF file, or so broken that its pages cannot be found.
    Damaged,
    /// It opens only with a password, and with another than was given.
    Locked,
    /// It is locked in a way that is not known here.
    UnknownLock,
    /// More than was allowed.
    TooLarge(Limit),
    /// There is no page of this number, from 0.
    NoPage(usize),
    /// Neither a PNG nor a JPEG, or a broken one.
    BadPicture,
    /// A size or place that is none: nought, less, or without end.
    BadSize,
    /// The typeface at this place of those given, from 0, is none.
    BadFont(usize),
    /// The data cannot be said in JSON.
    BadData,
    /// The layout has faults, or does not fit the data.
    BadLayout(Vec<Fault>),
}

impl Error {
    /// What it is called: never changes once published.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Damaged => "damaged",
            Self::Locked => "locked",
            Self::UnknownLock => "unknown_lock",
            Self::TooLarge(_) => "too_large",
            Self::NoPage(_) => "no_page",
            Self::BadPicture => "bad_picture",
            Self::BadSize => "bad_size",
            Self::BadFont(_) => "bad_font",
            Self::BadData => "bad_data",
            Self::BadLayout(_) => "bad_layout",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())?;
        match self {
            Self::TooLarge(limit) => write!(f, ": {}", limit.code()),
            Self::NoPage(n) | Self::BadFont(n) => write!(f, ": {n}"),
            Self::BadLayout(faults) => faults.iter().try_for_each(|fault| {
                let Fault {
                    file,
                    line,
                    column,
                    message,
                } = fault;
                write!(f, "\n{file}:{line}:{column}: {message}")
            }),
            Self::Damaged
            | Self::Locked
            | Self::UnknownLock
            | Self::BadPicture
            | Self::BadSize
            | Self::BadData => Ok(()),
        }
    }
}

impl std::error::Error for Error {}
