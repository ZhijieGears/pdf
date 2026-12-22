# pdf

PDF files for programs written in Rust:

- **Pages**: joins files, takes pages out, turns them, puts pictures, page numbers, watermarks and other pages on them, writes a table of contents, locks with a password.
- **Layouts** (feature `layout`): makes a file from data and a template: invoices, packing lists, labels, reports of a hundred pages with the head of the table on each. Laid out by [Typst](https://typst.app/docs), which is built in: no other program is started.
- **Previews** (feature `preview`): draws a page as a PNG.
- **Words** (feature `text`): takes the words out of a page, with where each stands.

Everything is a plain function: no file is opened, no network, clock or random source is used, and what one print laid out is forgotten when it ends. The same input gives the same bytes. There is no `unsafe` code in this crate. Only Typst uses threads, those of `rayon` for the whole program; one is as fast for files of this kind.

What it does **not** do: change the text in a file, turn files into Word or HTML, read scanned pages (they are pictures), find out what is a table, fill in fields, sign or check signatures, repair what is drawn on a page.

```toml
[dependencies]
pdf = { git = "https://github.com/ZhijieGears/pdf", tag = "v0.2.0", features = ["layout", "preview", "text"] }
```

Without features it is small and builds in seconds. `layout` adds about 60 MB to the program and some minutes to its first build; `preview` about 10 MB, `text` about 6 MB, both together as much as `preview` alone.

Pages, stamps, pictures and typefaces are counted **from 0**; only the lines and columns of a `Fault` count from 1. Lengths are millimetres as `f64`, the size of letters is in points.

## Join, split, turn

```rust
use pdf::{Builder, Error, OpenOptions, Pdf, SaveOptions};

fn join(offer: Vec<u8>, terms: Vec<u8>) -> Result<Vec<u8>, Error> {
    let offer = Pdf::open(offer, &OpenOptions::default())?;
    let terms = Pdf::open(terms, &OpenOptions { password: "secret".into(), ..OpenOptions::default() })?;
    let mut new = Builder::new();
    new.add(&offer)               // all its pages
        .add_page(&terms, 0)?     // one page
        .add_blank(210.0, 297.0)? // an empty one, width and height
        .turn(1, 1)?              // the second one, a quarter to the right; -1 to the left
        .bookmark("Terms", 1)?;   // a line in the table of contents
    new.save(&SaveOptions::default())
}
# let mut page = Builder::new();
# page.add_blank(100.0, 150.0)?;
# let page = page.save(&SaveOptions::default())?;
# let made = Pdf::open(join(page.clone(), page)?, &OpenOptions::default())?;
# assert_eq!(made.pages().len(), 3);
# assert_eq!(made.pages()[1].width.round(), 150.0);
# Ok::<(), Error>(())
```

There are two ways to begin:

| | Keeps |
| --- | --- |
| `Builder::new()`, then `add` | The pages as they look. Fields and notes become part of the page. Links within the pages that came along and to the web stay, and the lines of the table of contents whose pages are there. A page may come twice |
| `Builder::edit(&pdf)`, then more | All the first file has: fields that can be filled in, attachments, notes, what makes it PDF/A. Only its lock is gone, see below. More pages can be added, as above |

The table of contents goes by the pages. A line of `bookmark` stands before the lines the files have for the same page; `only_bookmarks` leaves those of the files out. All of `SaveOptions`:

| Field | Without | |
| --- | --- | --- |
| `title: String` | empty | The title. Empty: the one the file of `edit` has |
| `only_bookmarks: bool` | `false` | Only the lines of `bookmark` in the table of contents |
| `password: Option<Password>` | `None` | Locks it, see below |

Equal typefaces and pictures of all files are written once: a thousand labels of the same carrier are hardly larger than what differs on them.

Each file is opened by itself, so the one that is locked or damaged is known. `remove(page)` takes a page out again, `pages()` tells the sizes there are now.

```rust
use pdf::{OpenOptions, Pdf};

# let mut page = pdf::Builder::new();
# page.add_blank(100.0, 150.0)?;
# let bytes = page.save(&pdf::SaveOptions { title: "Label".into(), ..Default::default() })?;
let file = Pdf::open(bytes, &OpenOptions::default())?;
assert_eq!(file.title(), "Label");
assert_eq!(file.pages()[0].width.round(), 100.0); // as it is shown, turned or not
assert!(!file.is_signed());         // any change makes a signature invalid
assert!(!file.is_repaired());       // its table of objects was broken: something may be lost, the title say
assert!(file.is_owner());           // not locked, or opened with the password of the owner
assert!(file.rights().is_none());   // Some(Rights { .. }) if it is locked
for inside in file.attachments()? { // the XML of an electronic invoice, say
    println!("{} ({}): {} bytes", inside.name, inside.media_type, inside.bytes.len());
}
# Ok::<(), pdf::Error>(())
```

## Put something on pages

```rust
use pdf::{Anchor, Builder, Error, OpenOptions, Pdf, Picture, Place, SaveOptions, Stamp};

fn stamp(contract: &Pdf, letterhead: &Pdf, seal: &[u8]) -> Result<Vec<u8>, Error> {
    let seal = Picture::open(seal)?; // PNG or JPEG
    let mut new = Builder::edit(contract);
    let last = new.pages().len() - 1;
    // 40 mm wide, its sides 20 mm from the right and 30 mm from below.
    let place = Place { anchor: Anchor::BottomRight, x: 20.0, y: 30.0, width: Some(40.0), ..Place::default() };
    new.stamp(last, Stamp::Picture(&seal), &place)?;
    // A page of another file, as large as it is, behind what is there.
    new.stamp(0, Stamp::Page(letterhead, 0), &Place { behind: true, ..Place::default() })?;
    new.save(&SaveOptions::default())
}
# let mut page = Builder::new();
# page.add_blank(210.0, 297.0)?;
# let page = Pdf::open(page.save(&SaveOptions::default())?, &OpenOptions::default())?;
# let seal = page_png();
# assert!(stamp(&page, &page, &seal).is_ok());
# fn page_png() -> Vec<u8> {
#     let mut page = Builder::new();
#     page.add_blank(10.0, 10.0).unwrap();
#     let page = page.save(&SaveOptions::default()).unwrap();
#     Pdf::open(page, &OpenOptions::default()).unwrap().preview(0, &Default::default()).unwrap()
# }
# Ok::<(), Error>(())
```

What was on the page is not touched. `Place` in full:

| Field | Without | |
| --- | --- | --- |
| `anchor` | `Center` | `TopLeft`, `Top`, `TopRight`, `Left`, `Center`, `Right`, `BottomLeft`, `Bottom`, `BottomRight` of the page as people see it |
| `x`, `y` | 0 | From that edge inwards; from the middle, to the right and down |
| `width`, `height` | `None` | As large as fits both, never distorted; with none of them its own size (a picture that does not say has 96 dots an inch) |
| `turn` | 0 | Degrees to the left, about its middle |
| `opacity` | 1 | 0 is not seen, 1 covers |
| `behind` | `false` | Behind what is on the page. A page with a painted background hides it |

Several labels on a sheet are pages put on an empty page:

```rust
# use pdf::{Anchor, Builder, OpenOptions, Pdf, Place, SaveOptions, Stamp};
# let mut page = Builder::new();
# page.add_blank(100.0, 150.0)?;
# let labels = Pdf::open(page.save(&SaveOptions::default())?, &OpenOptions::default())?;
let mut sheets = Builder::new();
for n in 0..labels.pages().len() {
    if n % 4 == 0 {
        sheets.add_blank(210.0, 297.0)?;
    }
    let (column, row) = ((n % 2) as f64, (n % 4 / 2) as f64);
    let place = Place { anchor: Anchor::TopLeft, x: column * 105.0, y: row * 148.5, width: Some(105.0), height: Some(148.5), ..Place::default() };
    sheets.stamp(n / 4, Stamp::Page(&labels, n), &place)?;
}
# assert_eq!(sheets.pages().len(), 1);
# Ok::<(), pdf::Error>(())
```

## Lock with a password

```rust
use pdf::{Builder, Error, OpenOptions, Password, Pdf, Rights, SaveOptions};

fn lock(file: &Pdf, seed: [u8; 32]) -> Result<Vec<u8>, Error> {
    let password = Password {
        reader: "to read".into(),  // empty: everybody can read it
        owner: "to change".into(), // empty: the same as the other
        rights: Rights { copy: false, change: false, ..Rights::ALL },
        seed, // 32 bytes from the random source of the system, new for every file
    };
    Builder::edit(file).save(&SaveOptions { password: Some(password), ..SaveOptions::default() })
}
# let mut page = Builder::new();
# page.add_blank(100.0, 150.0)?;
# let page = Pdf::open(page.save(&SaveOptions::default())?, &OpenOptions::default())?;
# let locked = lock(&page, [1; 32])?;
# assert_eq!(Pdf::open(locked, &OpenOptions::default()).unwrap_err(), Error::Locked);
# Ok::<(), Error>(())
```

It is written with AES of 256 bits (PDF 2.0). Files locked in any of the ways of PDF 1.1 to 2.0 that go by a password are read.

- `Rights`, all `bool`: `print`; `change` the text and pictures; `copy` them out; `annotate`, write notes; `fill` in fields; `assemble`, add, remove and turn pages. For a file nobody may change all but `print` and `copy` are `false`. Programs keep to them of their own accord; only a reader's password keeps anybody out.
- `rights()` says what a reader may do, whoever opened the file; `is_owner()` whether the password was the owner's. A file that everybody can read opens with any password, a wrong one too: ask `is_owner()`.
- A file saved without `password` is not locked any more, even if it was. Whether that may be is for the caller to say, by `is_owner()` and `rights()`. A lock cannot be kept, only made anew, with passwords you know.

## Lay out from data

```rust
use pdf::{Error, Press, PrintOptions, Template};
use serde_json::json;

// Once, when the program starts: typefaces (TTF, OTF, TTC, OTC) and templates are kept.
let press = Press::new([/* std::fs::read("NotoSansCJK-Regular.ttc")? */])?;
let template = Template::new(r##"
#let d = json("data.json")
#set document(title: "Packing list " + d.number)
#set page(paper: "a4", margin: 20mm, footer: context align(center, counter(page).display("1 / 1", both: true)))
#set text(font: "Libertinus Serif", size: 10pt, lang: "en")
= Packing list #d.number
#image(bytes(d.code), format: "svg", height: 12mm, alt: d.number)
#table(
  columns: (auto, 1fr, auto),
  table.header[No][Item][Quantity],
  ..d.lines.map(l => (l.no, l.item, l.quantity)).flatten(),
)"##);

// For each file:
let data = json!({
    "number": "P-100",
    "code": r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 3"><path d="M0 0h1v3H0zM2 0h3v3H2z"/></svg>"#,
    "lines": [{ "no": "1", "item": "Bolt M8", "quantity": "40" }],
});
let printed = press.print(&template, &data, &PrintOptions::default())?;
assert_eq!(printed.pages, 1);
assert!(printed.missing.is_empty());  // letters no typeface has: boxes on the page
assert!(printed.warnings.is_empty()); // what the template should see to
assert!(printed.bytes.starts_with(b"%PDF"));
# Ok::<(), Error>(())
```

- Data is anything that is `serde::Serialize`. The template finds it with `json("data.json")`. Amounts and quantities go in as texts, ready to be shown: numbers would lose places. Texts from people are shown as they are, whatever is in them; never put them together with the text of a template.
- A template reaches nothing but its data and its files. More files come with `Template::new(..).with(name, bytes)?` (other `.typ` files, a logo; kept; `bad_layout` for a name that cannot be one) or with `PrintOptions::files` (of this one print), and are used by their names: `image("logo.png")`. It has no packages, no network, and no clock: a date is data.
- Labels are pages of their size: `#set page(width: 100mm, height: 150mm, margin: 5mm)`.
- Three families are always there: Libertinus Serif, New Computer Modern, DejaVu Sans Mono. Chinese, Japanese and Korean need a typeface from you, and so does a sans serif: give its bytes to `Press::new`, and name it in the template, `#set text(font: ("Libertinus Serif", "Noto Sans CJK SC"), lang: "zh")`: each letter comes from the first that has it. `press.families()` tells the names, a `Vec<String>`. A family that is not there is a warning.
- Laying out takes memory by the amount of data (below). For longer lists print parts, join them with `Builder`, and put page numbers on with `words`.

`Printed { bytes: Vec<u8>, pages: usize, missing: Vec<char>, warnings: Vec<Fault> }`: a letter no typeface has is in `missing`, not in `warnings`.

`PrintOptions`:

| Field | Without | |
| --- | --- | --- |
| `files` | none | `Vec<(String, Vec<u8>)>`: name and bytes |
| `standard` | `Plain` | `Archive` (PDF/A-2b), `ArchiveWithFiles` (PDF/A-3b, files put in with Typst's `pdf.attach`), `Accessible` (PDF/UA-1). For all but the first the template has to say title, date and a text for each picture; a letter that no typeface has is then an error |
| `tagged` | `true` | Tells programs that read aloud what is a heading and what a table. For long tables `false` makes files less than half the size |
| `data` | 1 MiB | Bytes of data at most |

Page numbers and watermarks for files that are there already are pages just as large as their words, from the top of the letters to the line they stand on. `Style { families, size, color, bold }`: any typeface, 9 points, black and not bold if you do not say.

```rust
use pdf::{Anchor, Builder, Error, Pdf, Place, Press, SaveOptions, Stamp, Style};

fn number(press: &Press, file: &Pdf) -> Result<Vec<u8>, Error> {
    let count = file.pages().len();
    let texts: Vec<String> = (1..=count).map(|n| format!("Page {n} of {count}")).collect();
    let numbers = press.words(&texts, &Style::default())?;
    let copy = press.words(&["COPY"], &Style { size: 90.0, color: [200, 0, 0], bold: true, families: vec![] })?;
    let mut new = Builder::edit(file);
    for n in 0..count {
        new.stamp(n, Stamp::Page(&numbers, n), &Place { anchor: Anchor::Bottom, y: 8.0, ..Place::default() })?;
        new.stamp(n, Stamp::Page(&copy, 0), &Place { turn: 45.0, opacity: 0.15, ..Place::default() })?;
    }
    new.save(&SaveOptions::default())
}
# let press = Press::new([])?;
# let mut page = Builder::new();
# page.add_blank(210.0, 297.0)?;
# let page = Pdf::open(page.save(&SaveOptions::default())?, &Default::default())?;
# assert!(number(&press, &page).is_ok());
# Ok::<(), Error>(())
```

## Preview

```rust
use pdf::{Error, Pdf, PreviewOptions};

fn thumbnail(file: &Pdf) -> Result<Vec<u8>, Error> {
    file.preview(0, &PreviewOptions { dpi: 60, ..PreviewOptions::default() }) // a PNG
}
# let mut page = pdf::Builder::new();
# page.add_blank(210.0, 297.0)?;
# let page = Pdf::open(page.save(&Default::default())?, &Default::default())?;
# assert!(thumbnail(&page)?.starts_with(b"\x89PNG"));
# Ok::<(), Error>(())
```

`PreviewOptions { dpi, font, dots, unpacked }`: 96 dots an inch usually. `font: Option<Arc<Vec<u8>>>` is for Chinese, Japanese and Korean text whose typeface the file names and does not hold.

## Words

```rust
use pdf::{Error, Pdf, TextOptions, Word};

fn total(invoice: &Pdf) -> Result<Option<String>, Error> {
    let words: Vec<Word> = invoice.words(0, &TextOptions::default())?;
    let Some(label) = words.iter().find(|w| w.text == "Total") else { return Ok(None) };
    // What stands on the same line, to the right of it.
    let beside = words.iter().filter(|w| (w.top - label.top).abs() < 1.0 && w.left > label.left);
    Ok(beside.min_by(|a, b| a.left.total_cmp(&b.left)).map(|w| w.text.clone()))
}
# let press = pdf::Press::new([])?;
# let template = pdf::Template::new("#set page(width: 100mm, height: 50mm)\nTotal #h(20mm) 12.50\n\nThank you");
# let bytes = press.print(&template, &(), &Default::default())?.bytes;
let invoice = Pdf::open(bytes, &Default::default())?;
assert_eq!(total(&invoice)?.as_deref(), Some("12.50"));
assert_eq!(invoice.text(0, &TextOptions::default())?, "Total 12.50\nThank you"); // to search in, say
# Ok::<(), Error>(())
```

`words` gives the words of one page, `text` the same words as one `String`: a space between words of a line, a new line wherever the next word is on another. Both keep the order the file has, which is mostly, not always, the order people read in; a program that needs places goes by `left` and `top`.

A `Word` is letters that stand together with no space in them, so a line of Chinese is one. Its fields:

| Field | |
| --- | --- |
| `text: String` | Its letters. One the file does not tell is `\u{FFFD}`; if all are, the file was made without saying which letters it shows |
| `left`, `top`, `width`, `height` | Millimetres from the upper left of the page as it is shown; the height is that of any letter, not of these |
| `size` | Of its letters, in points |
| `turn` | Degrees to the left: 0 upright, 90 upwards, -90 downwards, as Chinese written in columns |
| `hidden: bool` | It is there and not seen: the words put behind the picture of a scanned page |

Words outside the page are left out; words drawn twice to look bolder come once. A page that is only a picture has none. Notes and filled fields are read as they look.

## Errors

`Error::code()` never changes once published; `to_string()` adds what it holds. The variants are called as the codes are: `no_page` is `Error::NoPage(n)`.

| Code | Holds | When | What to do |
| --- | --- | --- | --- |
| `damaged` | | No PDF, or its pages cannot be found, not even by looking at every object | Ask for the file again |
| `locked` | | The password is missing or wrong | Ask for the password |
| `unknown_lock` | | Locked with a certificate, or by a program of its own | Ask for an open file |
| `too_large` | `(Limit)` | More than a limit: `objects`, `pages`, `unpacked`, `data`, `dots`, `letters` | Refuse, or raise that limit |
| `no_page` | `(usize)` | No page of this number; `save` without any page | Fix the call |
| `bad_picture` | | Neither PNG nor JPEG, broken, or above 100 million dots | Ask for another picture |
| `bad_size` | | A length, size or place that is nought, less, not a number or beyond all paper; `words` without texts | Fix the call |
| `bad_font` | `(usize)` | This one of the typefaces is none | Fix the file |
| `bad_data` | | The data cannot be said in JSON | Fix the type |
| `bad_layout` | `(Vec<Fault>)` | The template has faults, or asks for what the data has not | Show them to whoever writes templates |

`Fault { file, line, column, message }`: line and column from 1, 0 if it has none; the template itself is called `main.typ`; the message is that of Typst, in English. Typst stops at the first thing the data has not.

## Limits

| Limit | Usual |
| --- | --- |
| `OpenOptions { objects, pages, unpacked }`: objects and pages of a file; bytes unpacked to find them, and for `attachments()` | 2000000; 100000; 512 MiB |
| `PrintOptions { data }` | 1 MiB |
| `PreviewOptions { dots, unpacked }`: dots of the picture drawn, and of each on the page; bytes unpacked for it | 50000000; 256 MiB |
| `TextOptions { letters, unpacked }`: letters on the page; bytes unpacked for it | 1000000; 256 MiB |

What a page uses many times counts each time in `unpacked`, a picture with a byte for each dot: a file of a few KB can ask for a drawing within a drawing without end, and is refused. Within the limit a page made to be slow can still take minutes to draw: lower it for files of strangers, or draw them where they can be stopped.

Measured on one core of a laptop (Intel Core i5-12450H). Memory is what comes on top of the program and its typefaces (56 MB with a Chinese one of 19 MB):

| | Time | Memory at most |
| --- | --- | --- |
| Open a file of 69 pages | 0.002 s | about its size |
| Join 100 files of 5 pages | 0.008 s | 2 MB |
| Join 1000 labels, each with the letters it needs, 7 MB together | 0.04 s | about their size, and 17 MB |
| Put page numbers on 69 pages | 0.06 s | 18 MB |
| Draw a page of A4 at 96 dots an inch | 0.011 s | 15 MB |
| Read the words of 75 pages with 3000 lines | 0.11 s | 5 MB |
| Lay out 1 page; 7 pages with 300 lines; 69 pages with 3000 lines, 146 KB of data | 0.0015 s; 0.05 s; 0.5 s | 10 MB; 31 MB; 220 MB |

An opened file keeps its bytes, and a table of where its objects are; what is on the pages is copied as it is packed. `Press`, `Template`, `Pdf` and `Picture` are `Send` and `Sync`: keep one of each, and share it between threads.

## Why not other libraries

| For | Looked at | Why not |
| --- | --- | --- |
| Laying out | typst 0.15.1 | Used. Writes each small object by itself; packed again here, files with tags are a fifth |
| | krilla 0.8 | Draws at places it is told: lines, tables and pages would have to be broken by hand. Typst writes its files with it |
| | A browser without a window | Another program to install, start and keep up to date on every system |
| Joining and stamping | lopdf 0.48 | Works on single objects: pages, names, fields and tables of contents are left to the caller |
| | hayro-write 0.7 | Drops links and notes; only reads locked files |
| | qpdf, pdfium | C++: another compiler for every system, and a way in for hostile files |
| Previews and words | hayro 0.7 | Used, in the version Typst has, so that it is there once. Knows no limits: they are checked here before. Loses its place after a letter that a named Chinese typeface has not: put right here |
| Words | pdf-extract 0.12, lopdf 0.48 | Text only, or not where it stands |

## Licence

Apache-2.0. With `layout` the program holds typefaces under their own licences, which let them be given on and put in files: Libertinus Serif (SIL Open Font License 1.1), New Computer Modern (GUST Font License), DejaVu (Bitstream Vera).
