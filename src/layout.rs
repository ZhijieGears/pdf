//! Lays out files from data and a template, with Typst.

use std::collections::{BTreeSet, HashMap};

use serde::Serialize;
use typst::diag::{FileError, FileResult, SourceDiagnostic};
use typst::foundations::{Bytes, Datetime, Duration, Smart};
use typst::layout::{Frame, FrameItem};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World, WorldExt, comemo};
use typst_layout::PagedDocument;
use typst_pdf::{PdfOptions, PdfStandard, PdfStandards};

use crate::build::{Builder, SaveOptions};
use crate::error::{Error, Fault, Limit};
use crate::pdf::{Pdf, Size};
use crate::read::OpenOptions;

/// What the template reads its data from.
const DATA: &str = "data.json";

/// The typefaces, ready to lay out. Making one reads them all: keep it.
pub struct Press {
    library: LazyHash<Library>,
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
}

impl std::fmt::Debug for Press {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Press")
            .field("families", &self.families())
            .finish()
    }
}

/// How something is laid out: what it says in Typst, and the files that go with it. Keep it: it is read once.
#[derive(Clone, Debug)]
pub struct Template {
    main: Source,
    sources: HashMap<FileId, Source>,
    files: HashMap<FileId, Bytes>,
}

/// For what a file is made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Standard {
    /// To be read and printed.
    #[default]
    Plain,
    /// To be kept for years: PDF/A-2b. Dates and all else must be said by the template.
    Archive,
    /// To be kept, with files in it: PDF/A-3b.
    ArchiveWithFiles,
    /// To be read aloud without gaps: PDF/UA-1. Every picture needs a text in the template.
    Accessible,
}

/// How to print.
#[derive(Clone, PartialEq, Eq)]
pub struct PrintOptions {
    /// Pictures and other files of this one print, by the names the template uses.
    pub files: Vec<(String, Vec<u8>)>,
    /// For what it is made.
    pub standard: Standard,
    /// Says in the file what is a heading, a table, a paragraph, for those who have it read aloud. About three times the size.
    pub tagged: bool,
    /// Bytes of data at most, as JSON. Laying out takes about 1500 times as much memory as that.
    pub data: usize,
}

impl std::fmt::Debug for PrintOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let files = self.files.iter().map(|(name, b)| (name, Size(b.len())));
        f.debug_struct("PrintOptions")
            .field("files", &files.collect::<Vec<_>>())
            .field("standard", &self.standard)
            .field("tagged", &self.tagged)
            .field("data", &self.data)
            .finish()
    }
}

impl Default for PrintOptions {
    fn default() -> Self {
        Self {
            files: Vec::new(),
            standard: Standard::Plain,
            tagged: true,
            data: 1 << 20,
        }
    }
}

/// What came out.
#[derive(Clone, PartialEq, Eq)]
pub struct Printed {
    /// The PDF.
    pub bytes: Vec<u8>,
    /// How many pages it has.
    pub pages: usize,
    /// Letters none of the typefaces has: they are boxes on the page.
    pub missing: Vec<char>,
    /// What the template should see to, a family that is not there for one.
    pub warnings: Vec<Fault>,
}

impl std::fmt::Debug for Printed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Printed")
            .field("bytes", &Size(self.bytes.len()))
            .field("pages", &self.pages)
            .field("missing", &self.missing)
            .field("warnings", &self.warnings)
            .finish()
    }
}

/// How words look that are put on pages.
#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    /// The families to take letters from, the first first. Empty: whatever has them.
    pub families: Vec<String>,
    /// How high the letters are, in points: 72 are an inch.
    pub size: f64,
    /// Red, green and blue.
    pub color: [u8; 3],
    /// Bold.
    pub bold: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            families: Vec::new(),
            size: 9.0,
            color: [0, 0, 0],
            bold: false,
        }
    }
}

fn id(name: &str) -> Option<FileId> {
    let path = VirtualPath::new(name).ok()?;
    Some(RootedPath::new(VirtualRoot::Project, path).intern())
}

impl Template {
    /// One of a single file. It finds its data with `json("data.json")`.
    pub fn new(typst: impl Into<String>) -> Self {
        let main = Source::detached(typst);
        Self {
            sources: HashMap::from([(main.id(), main.clone())]),
            main,
            files: HashMap::new(),
        }
    }

    /// Adds a file it uses, by the name it has there: another `.typ`, a logo.
    pub fn with(mut self, name: &str, bytes: impl Into<Vec<u8>>) -> Result<Self, Error> {
        let bytes = bytes.into();
        let bad = |message: &str| {
            Error::BadLayout(vec![Fault {
                file: name.to_owned(),
                line: 0,
                column: 0,
                message: message.to_owned(),
            }])
        };
        let id = id(name).ok_or_else(|| bad("not a name of a file"))?;
        if name.ends_with(".typ") {
            let text = String::from_utf8(bytes).map_err(|_| bad("not UTF-8"))?;
            self.sources.insert(id, Source::new(id, text));
        } else {
            self.files.insert(id, Bytes::new(bytes));
        }
        Ok(self)
    }
}

/// All a template can reach.
struct Desk<'a> {
    press: &'a Press,
    template: &'a Template,
    files: HashMap<FileId, Bytes>,
}

impl World for Desk<'_> {
    fn library(&self) -> &LazyHash<Library> {
        &self.press.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &self.press.book
    }

    fn main(&self) -> FileId {
        self.template.main.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        let found = self.template.sources.get(&id).cloned();
        found.ok_or_else(|| missing(id))
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        let found = self.files.get(&id).or_else(|| self.template.files.get(&id));
        found.cloned().ok_or_else(|| missing(id))
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.press.fonts.get(index).cloned()
    }

    fn today(&self, _: Option<Duration>) -> Option<Datetime> {
        // The same data gives the same file: a date is data.
        None
    }
}

fn missing(id: FileId) -> FileError {
    if matches!(id.root(), VirtualRoot::Package(_)) {
        return FileError::Other(Some(
            "a template has no packages: add the files it needs".into(),
        ));
    }
    FileError::NotFound(id.vpath().get_without_slash().into())
}

impl Desk<'_> {
    fn faults<'d>(&self, all: impl IntoIterator<Item = &'d SourceDiagnostic>) -> Vec<Fault> {
        let one = |d: &SourceDiagnostic| {
            let at = d.span.id().and_then(|id| {
                let source = self.source(id).ok()?;
                let range = self.range(d.span)?;
                let (line, column) = source.lines().byte_to_line_column(range.start)?;
                Some((line + 1, column + 1))
            });
            let mut message = d.message.to_string();
            for hint in &d.hints {
                message.push_str("; ");
                message.push_str(&hint.v);
            }
            let file = d
                .span
                .id()
                .map(|id| id.vpath().get_without_slash().to_owned());
            let (line, column) = at.unwrap_or((0, 0));
            Fault {
                file: file.unwrap_or_default(),
                line,
                column,
                message,
            }
        };
        all.into_iter().map(one).collect()
    }
}

/// Forgets what was laid out, however the printing ends: it holds the data of people, and grows.
struct Forget;

impl Drop for Forget {
    fn drop(&mut self) {
        comemo::evict(0);
    }
}

impl Press {
    /// Takes the typefaces: files of TTF, OTF, TTC or OTC. Three western ones are there without: Libertinus Serif, New Computer Modern and DejaVu Sans Mono.
    pub fn new(fonts: impl IntoIterator<Item = Vec<u8>>) -> Result<Self, Error> {
        let mut all = Vec::new();
        for (n, bytes) in fonts.into_iter().enumerate() {
            let before = all.len();
            all.extend(Font::iter(Bytes::new(bytes)));
            if all.len() == before {
                return Err(Error::BadFont(n));
            }
        }
        all.extend(typst_assets::fonts().flat_map(|f| Font::iter(Bytes::new(f))));
        Ok(Self {
            library: LazyHash::new(Library::default()),
            book: LazyHash::new(FontBook::from_fonts(&all)),
            fonts: all,
        })
    }

    /// The families there are, by the names templates call them.
    pub fn families(&self) -> Vec<String> {
        self.book
            .families()
            .map(|(name, _)| name.to_owned())
            .collect()
    }

    /// Lays out data.
    pub fn print(
        &self,
        template: &Template,
        data: &impl Serialize,
        options: &PrintOptions,
    ) -> Result<Printed, Error> {
        let data = serde_json::to_vec(data).map_err(|_| Error::BadData)?;
        if data.len() > options.data {
            return Err(Error::TooLarge(Limit::Data));
        }
        let mut files = HashMap::new();
        for (name, bytes) in &options.files {
            // A name that is none cannot be asked for either.
            if let Some(id) = id(name) {
                files.insert(id, Bytes::new(bytes.clone()));
            }
        }
        files.extend(id(DATA).map(|id| (id, Bytes::new(data))));
        let desk = Desk {
            press: self,
            template,
            files,
        };
        let _forget = Forget;
        let done = typst::compile::<PagedDocument>(&desk);
        let bad = |e: &[SourceDiagnostic]| Error::BadLayout(desk.faults(e));
        let document = done.output.map_err(|e| bad(&e))?;
        let mut boxes = BTreeSet::new();
        for page in document.pages() {
            look(&page.frame, &mut boxes);
        }
        let standards: &[PdfStandard] = match options.standard {
            Standard::Plain => &[],
            Standard::Archive => &[PdfStandard::A_2b],
            Standard::ArchiveWithFiles => &[PdfStandard::A_3b],
            Standard::Accessible => &[PdfStandard::Ua_1],
        };
        let how = PdfOptions {
            creator: Smart::Custom(None),
            standards: PdfStandards::new(standards).map_err(|_| Error::BadLayout(Vec::new()))?,
            tagged: options.tagged || options.standard == Standard::Accessible,
            ..PdfOptions::default()
        };
        let bytes = typst_pdf::pdf(&document, &how).map_err(|e| bad(&e))?;
        let pages = document.pages().len();
        drop(document);
        // Typst writes every small object by itself: packed together they are a fifth.
        let whole = OpenOptions {
            objects: usize::MAX,
            pages: usize::MAX,
            unpacked: u64::MAX,
            ..OpenOptions::default()
        };
        let bytes = Builder::edit(&Pdf::open(bytes, &whole)?).save(&SaveOptions::default())?;
        Ok(Printed {
            bytes,
            pages,
            missing: boxes.into_iter().collect(),
            warnings: desk.faults(&done.warnings),
        })
    }

    /// Makes pages just as large as the words on them, one for each text, to be put on other pages: page numbers, a watermark. Letters that are in no typeface are an error here.
    pub fn words(&self, texts: &[impl AsRef<str>], style: &Style) -> Result<Pdf, Error> {
        if !style.size.is_finite() || style.size <= 0.0 || texts.is_empty() {
            return Err(Error::BadSize);
        }
        const WORDS: &str = r##"#let d = json("data.json")
#set page(width: auto, height: auto, margin: 0pt, fill: none)
#set text(size: d.size * 1pt, fill: rgb(..d.color), weight: d.weight, top-edge: "ascender", bottom-edge: "descender")
#set text(font: d.families) if d.families.len() > 0
#for (n, t) in d.texts.enumerate() { if n > 0 { pagebreak() }; text(t) }"##;
        static TEMPLATE: std::sync::LazyLock<Template> =
            std::sync::LazyLock::new(|| Template::new(WORDS));
        let data = serde_json::json!({
            "size": style.size,
            "color": style.color,
            "weight": if style.bold { 700 } else { 400 },
            "families": style.families,
            "texts": texts.iter().map(AsRef::as_ref).collect::<Vec<&str>>(),
        });
        let options = PrintOptions {
            tagged: false,
            ..PrintOptions::default()
        };
        let made = self.print(&TEMPLATE, &data, &options)?;
        if !made.missing.is_empty() || made.pages != texts.len() {
            let missing: String = made.missing.iter().collect();
            return Err(Error::BadLayout(vec![Fault {
                file: String::new(),
                line: 0,
                column: 0,
                message: format!("no typeface has: {missing}"),
            }]));
        }
        Pdf::open(made.bytes, &OpenOptions::default())
    }
}

/// Finds the letters that were drawn as boxes.
fn look(frame: &Frame, boxes: &mut BTreeSet<char>) {
    for (_, item) in frame.items() {
        match item {
            FrameItem::Group(group) => look(&group.frame, boxes),
            FrameItem::Text(text) => {
                for glyph in text.glyphs.iter().filter(|g| g.id == 0) {
                    boxes.extend(text.text.get(glyph.range()).unwrap_or_default().chars());
                }
            }
            FrameItem::Shape(..)
            | FrameItem::Image(..)
            | FrameItem::Link(..)
            | FrameItem::Tag(_) => {}
        }
    }
}
