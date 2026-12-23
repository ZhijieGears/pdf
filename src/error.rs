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
    /// Letters on a page, or in the values of a form.
    Letters,
    /// Fields of a form, or how deep one is in others.
    Fields,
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
            Self::Fields => "fields",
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

/// Why a value cannot be filled in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// There is no field of this name.
    Unknown,
    /// It takes a value of another kind, or none at all: a push button, a signature.
    WrongKind,
    /// It is none of those the field lets one choose from.
    NoChoice,
    /// It has more letters than this.
    TooLong(usize),
    /// It has several lines, and the field takes one.
    OneLine,
    /// It is asked for by the field in a way that must not be written into a file: a password.
    Password,
    /// Somebody signed the file, and with it that this field stays as it is.
    Sealed,
    /// There is a field of this name already, or a group of fields.
    Taken,
    /// These letters are in no typeface of the form, and in none that was given.
    NoLetters(String),
}

impl Why {
    /// What it is called: never changes once published.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::WrongKind => "wrong_kind",
            Self::NoChoice => "no_choice",
            Self::TooLong(_) => "too_long",
            Self::OneLine => "one_line",
            Self::Password => "password",
            Self::Sealed => "sealed",
            Self::Taken => "taken",
            Self::NoLetters(_) => "no_letters",
        }
    }
}

/// A field that cannot be filled in as asked, or whose value cannot be drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldFault {
    /// Its full name.
    pub field: String,
    /// What is wrong.
    pub why: Why,
    /// The file it is in, by the order they were given to the [`Builder`](crate::Builder): 0 is the first, the one that is filled in.
    pub file: usize,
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
    /// No file of this name is in it.
    NoAttachment(String),
    /// A note of a kind that is only read, without a place, or with more places than it can have.
    BadNote,
    /// This is no time: `2026-12-23T09:30:00+01:00` is one, `2026-12-23` a day.
    BadTime(String),
    /// The typeface at this place of those given, from 0, is none or broken; of a form also: no typeface has the family at this place.
    BadFont(usize),
    /// The data cannot be said in JSON.
    BadData,
    /// The layout has faults, or does not fit the data.
    BadLayout(Vec<Fault>),
    /// These values cannot be filled in.
    BadFields(Vec<FieldFault>),
    /// Its form is of another kind, XFA, that only programs of Adobe know.
    Xfa,
    /// Somebody signed it, and writing it anew would make that invalid: [`Builder::append`](crate::Builder::append) does not, or say that it may be.
    Signed,
    /// Whoever signed it did not allow this from then on.
    Sealed,
    /// This cannot be put behind a file, only written with [`Builder::save`](crate::Builder::save): `pages` were added, moved, turned or taken out, or new `words`, `labels`, `attachments`, `bookmarks` or `fields` made; fields are to `flatten`; a stamp is `behind` the page; the file has a form of Adobe (`xfa`) or is signed by it (`rights`), is `locked`, or its table is `damaged`.
    NeedsSave(&'static str),
    /// Its author does not allow filling it in, and it was not opened with the password of the owner.
    NotAllowed,
    /// Words were to be blacked out, and these pages, from 0, hold something that may be letters and cannot be read: a scan, a large picture, letters drawn as lines or without a meaning. Somebody has to look at them: [`BlackOut::looked_at`](crate::BlackOut).
    Unread(Vec<usize>),
    /// Something of what was to be blacked out is still on this page, from 0: the file made is not given out. A fault of this library.
    StillThere(usize),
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
            Self::NoAttachment(_) => "no_attachment",
            Self::BadNote => "bad_note",
            Self::BadTime(_) => "bad_time",
            Self::BadFont(_) => "bad_font",
            Self::BadData => "bad_data",
            Self::BadLayout(_) => "bad_layout",
            Self::BadFields(_) => "bad_fields",
            Self::Xfa => "xfa",
            Self::Signed => "signed",
            Self::Sealed => "sealed",
            Self::NeedsSave(_) => "needs_save",
            Self::NotAllowed => "not_allowed",
            Self::Unread(_) => "unread",
            Self::StillThere(_) => "still_there",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())?;
        match self {
            Self::TooLarge(limit) => write!(f, ": {}", limit.code()),
            Self::NoPage(n) | Self::BadFont(n) | Self::StillThere(n) => write!(f, ": {n}"),
            Self::Unread(pages) => {
                let all: Vec<String> = pages.iter().map(usize::to_string).collect();
                write!(f, ": {}", all.join(", "))
            }
            Self::NeedsSave(what) => write!(f, ": {what}"),
            Self::BadTime(text) | Self::NoAttachment(text) => write!(f, ": {text}"),
            Self::BadLayout(faults) => faults.iter().try_for_each(|fault| {
                let Fault {
                    file,
                    line,
                    column,
                    message,
                } = fault;
                write!(f, "\n{file}:{line}:{column}: {message}")
            }),
            Self::BadFields(faults) => faults.iter().try_for_each(|fault| {
                f.write_str("\n")?;
                if fault.file > 0 {
                    write!(f, "file {}: ", fault.file)?;
                }
                write!(f, "{}: {}", fault.field, fault.why.code())?;
                match &fault.why {
                    Why::TooLong(most) => write!(f, ": {most}"),
                    Why::NoLetters(letters) => write!(f, ": {letters}"),
                    Why::Unknown
                    | Why::WrongKind
                    | Why::NoChoice
                    | Why::OneLine
                    | Why::Password
                    | Why::Sealed
                    | Why::Taken => Ok(()),
                }
            }),
            Self::Damaged
            | Self::Locked
            | Self::UnknownLock
            | Self::BadPicture
            | Self::BadSize
            | Self::BadNote
            | Self::BadData
            | Self::Xfa
            | Self::Signed
            | Self::Sealed
            | Self::NotAllowed => Ok(()),
        }
    }
}

impl std::error::Error for Error {}
