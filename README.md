# pdf

PDF files for programs written in Rust:

| | Needs the feature |
| --- | --- |
| [**Pages**](#join-split-turn): join, split, turn and crop files; [stamps, page numbers, watermarks](#put-something-on-pages); table of contents, what pages are called, attached files; [make them smaller](#make-a-file-smaller); [a password](#lock-with-a-password) | for making smaller `read` |
| [**Forms**](#fill-in-a-form): list the fields, fill them in, make them part of the page; [make new fields, join forms](#make-fields-and-join-forms) | for letters beyond western Europe `typefaces` |
| [**Layouts**](#lay-out-from-data): files from data and a template: invoices, packing lists, labels, reports of a hundred pages with the head of the table on each. Laid out by [Typst](https://typst.app/docs), which is built in: no other program is started | `layout` |
| [**Previews**](#preview): a page as a PNG | `preview` |
| [**Reading**](#read-words-and-tables): words and where they stand, tables, pictures; [what changed between two files](#compare-two-files) | `read` |
| [**Blacking out**](#black-out-and-clean): words and parts of pages taken out for good; what people do not see told, and taken out | `read` |
| [**Notes**](#notes-highlights-links): comments, highlights and links read and written; [the words of a scanned page](#words-of-a-scanned-page) laid over it unseen | |
| [**Signed files**](#signed-files): notes, stamps and values put behind a file, so that its signatures stay intact | |

Everything is a plain function: no file is opened, no network, clock or random source is used, and what one print laid out is forgotten when it ends. The same input gives the same bytes. There is no `unsafe` code in this crate. Only Typst uses threads, those of `rayon` for the whole program; one is as fast for files of this kind.

What it does **not** do: change sentences in a file, turn files into Word or HTML, recognise the letters of scanned pages, run the scripts of a form, sign or check signatures, make a PDF/A of a file that is none, repair what is drawn on a page.

```toml
[dependencies]
pdf = { git = "https://github.com/ZhijieGears/pdf", tag = "v0.4.0", features = ["layout", "preview", "read", "typefaces"] }
```

Without features it is small and builds in seconds, and a program that fills in forms is 1.9 MB large. `read` adds 6.6 MB, `preview` 6.7 MB, both together 7.9 MB, `typefaces` 2.1 MB, most of it there already with `layout`. `layout` is the one that is slow to build: some minutes the first time, and about 60 MB more in the program.

Pages, stamps, pictures and typefaces are counted **from 0**; only the lines and columns of a `Fault` count from 1. Lengths are millimetres as `f64`, from the upper left of the page as it is shown; the size of letters is in points. An `Area { page, left, top, width, height }` is a part of a page: what is found comes with it, and what is put somewhere takes it.

A `Pdf` is a file that was opened, and never changes. A `Builder` makes a new one. Every function that reads has options with limits, and `Default` for all of them is meant to be used.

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
        .bookmark("Terms", 1, 0)?; // a line in the table of contents; 0: under no other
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
| `Builder::new()`, then `add` | The pages as they look. Fields and notes become part of the page, with what is in them: two forms with fields of the same names never mix. Links within the pages that came along and to the web stay, and the lines of the table of contents whose pages are there. A page may come twice. Attached files do not come along |
| `Builder::edit(&pdf)`, then more | All the first file has: its form, the fields of the pages that are left, attachments, notes, what makes it PDF/A. Only its lock is gone, see below. More pages can be added, as above |

Then, in any order:

| | |
| --- | --- |
| `remove(page)` | Takes a page out again, with its fields and the lines of the table of contents that lead to it |
| `turn(page, quarters)`, `crop(&area)` | `crop` shows only a part of a page, or more than there was: an area that goes beyond an edge gives an empty margin. Do it first: what is put on a page is placed by what is shown in the end. What is no longer shown is still in the file; `black_out` takes it out |
| `bookmark(title, page, level)` | A line of the table of contents: 0 stands by itself, 1 under the last one of 0, and so on. The lines go by their pages, before those the files have for the same page |
| `label(page, "iv")` | What the page is called where people see it |
| `attach(Attachment { name, media_type, bytes })`, `detach(name)` | Puts a file in, in place of one of the same name, and takes one out |
| `pages()` | The sizes there are now |

All of `SaveOptions`:

| Field | Without | |
| --- | --- | --- |
| `about: About` | empty | `title`, `author`, `subject`, `keywords`, `creator`, `producer`, `created` and `changed` as `2026-12-23T09:30:00+01:00`. What is empty stays as the file of `edit` has it; no time is written by itself |
| `only_bookmarks: bool` | `false` | Leaves the lines the files have out of the table of contents |
| `password: Option<Password>` | `None` | Locks it, see below |
| `signed: bool` | `false` | Writes a file anew that somebody signed: its signatures are no longer good then, and without this it is the error `signed` |

Equal typefaces and pictures of all files are written once: a thousand labels of the same carrier are hardly larger than what differs on them.

A `Builder` borrows each `Pdf` and `Picture` until it is saved: open them all before, in a `Vec` say, not one by one within the loop that adds them. Each file is opened by itself, so the one that is locked or damaged is known.

```rust
use pdf::{OpenOptions, Pdf};

# let mut page = pdf::Builder::new();
# page.add_blank(100.0, 150.0)?;
# let bytes = page.save(&pdf::SaveOptions { about: pdf::About { title: "Label".into(), ..Default::default() }, ..Default::default() })?;
let file = Pdf::open(bytes, &OpenOptions::default())?;
assert_eq!(file.about().title, "Label");
assert_eq!(file.pages()[0].width.round(), 100.0); // as it is shown, turned or not
assert!(!file.is_signed());         // somebody signed it: see "Signed files"
assert!(!file.is_repaired());       // its table of objects was broken: something may be lost, the title say
assert!(file.is_owner());           // not locked, or opened with the password of the owner
assert!(file.rights().is_none());   // Some(Rights { .. }) if it is locked
assert_eq!(file.labels()?, ["1"]);   // what each page is called
assert!(file.bookmarks()?.is_empty()); // `title`, `page` and `level` of each line of the table of contents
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

Page numbers, headers and watermarks are pages that hold only their words: see "Lay out from data". What takes no function of its own:

- **Several pages on a sheet**, labels or handouts, are pages put on an empty page, as below. A page made larger or smaller for another paper is the same with one.
- **A poster over several sheets** is the same page added several times, each `crop`ped to its part.
- **Splitting** by the table of contents: `bookmarks()` tells the pages the parts begin at; `add_page` those of each part to a `Builder` of its own.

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

## Fill in a form

```rust
use pdf::{Builder, Error, Field, FillOptions, Flatten, OpenOptions, Pdf, SaveOptions, Value};

fn order(form: Vec<u8>) -> Result<Vec<u8>, Error> {
    let form = Pdf::open(form, &OpenOptions::default())?;
    let values: [(&str, Value); 5] = [
        ("customer.name", "Jürgen Weiß".into()),
        ("customer.country", "PT".into()), // the value, not the "Portugal" people see
        ("notes", "Ring twice.\nSecond floor.".into()),
        ("express", true.into()),
        ("pay", "transfer".into()),
    ];
    let mut new = Builder::edit(&form);
    let filled = new.fill(&values, &FillOptions { flatten: Flatten::No, ..FillOptions::default() })?;
    assert!(filled.cut.is_empty()); // names of fields whose text does not fit, however small
    new.save(&SaveOptions::default())
}

# let form = std::fs::read("tests/files/order.pdf").unwrap();
let made = Pdf::open(order(form)?, &OpenOptions::default())?;
let fields: Vec<Field> = made.fields()?;
assert_eq!(fields[0].name, "customer.name");
assert_eq!(fields[0].value, "Jürgen Weiß".into());
assert_eq!(fields[1].choices[1].label, "Portugal");
# Ok::<(), Error>(())
```

`fields()` tells what there is to fill in, an empty list if the file has no form. Names are whole: those of the fields a field is in, and its own, with points between. How a field is filled in goes by its `kind`:

| `FieldKind` | `Value` |
| --- | --- |
| `Text` | `Text`. A new line only where `lines` says so; `\r\n` and `\r` are read back as `\n`, and a tab is drawn as a space |
| `TickBox` | `Tick(true)` or `Tick(false)`. Its `choices` hold one: what the form calls it when it is ticked. Boxes of one name that stand for different things are `RoundButtons` |
| `RoundButtons`, `DropDown` | `Text` with the `value` of one of `choices`; empty for none. A drop-down that is `open` takes any text |
| `List` | The same, or `Several(Vec<String>)` where `several` says so: that is also how it is read back there |
| `PushButton`, `Signature` | Nothing. `Tick(true)` is read from a signature that was given |

The other fields of a `Field`:

| Field | |
| --- | --- |
| `default: Value` | What the form begins with |
| `longest: Option<usize>`, `comb` | Letters at most, `None` if the form does not say; whether there is a box for each |
| `required`, `read_only` | What the form asks of people: told, and not enforced here |
| `password` | People do not see what they write. It cannot be filled in, but if the file holds a password it is in `value`; `{:?}` leaves it out |
| `tooltip: String` | What the form tells people about it: often better to show than its name |
| `calculated`, `scripted` | A script reckons its value; one checks or shapes it. **Scripts are not run**: reckon the total yourself, and fill it in, too, written as people are to see it |
| `places: Vec<FieldPlace>` | The `area` of a page, the `choice` a round button stands for, whether it is `hidden`. A field without places is seen nowhere |

To put a picture where a field is, a photograph or a drawn signature, take its `area` for a `Stamp::Picture`: `Place { anchor: Anchor::TopLeft, x: area.left, y: area.top, width: Some(area.width), height: Some(area.height), ..Place::default() }`.

Every place of a field is drawn here, with its color, border, size, side, boxes and turn, so that it looks the same in every program; text that does not fit is made smaller. All of `FillOptions`:

| Field | Without | |
| --- | --- | --- |
| `flatten` | `No` | `All` or `These(names)` become part of the page: seen, and no field any more, for what is to be kept, or for what the next one is not to change. `All` leaves a place where somebody is still to sign |
| `smallest` | 4 | Points: text is not made smaller than this to make it fit |
| `letters` | 1000000 | Letters at most, of all fields that are drawn |

What `fill` gives back is worth a look:

| `Filled` | Names the fields |
| --- | --- |
| `cut: Vec<String>` | Whose text is not seen whole, however small: by the widths of its letters, not by the ink of each |
| `unseen: Vec<String>` | That you gave a value which is seen on no page: they are hidden, of no size, beside the page or without a place, or their page was taken out before; one that is taken out afterwards is not told. Where such a field becomes part of the page the value is nowhere in the new file |

- **If anything is wrong nothing is filled in**, and all of it is told: `Error::BadFields(Vec<FieldFault { field, why, file }>)`. `why.code()` is `unknown` (no field of this name), `wrong_kind` (a `Value` it does not take), `no_choice`, `too_long` (holds how many letters it takes), `one_line`, `password`, `sealed` (a signature says that it stays as it is), `taken` (a new field, and there is one of this name), `no_letters` (holds the letters no typeface has).
- **Fields you do not name are drawn, too**, if they have a value, a frame or a caption and nobody has drawn them yet: many programs write values and leave drawing them to others. So `no_letters` may name a field you did not fill in, and `letters` counts them.
- The same goes for a form that is joined or put on a page: what nobody has drawn is drawn when it is saved, and if letters are lacking `save` gives `BadFields`, with the `file` it is in, by the order they were given to the `Builder` from 0.
- **What becomes part of the page** is what people see on the screen: hidden fields are left out, and so are buttons that are not to be printed, "Print" or "Next page". A form that is joined or put on a page is treated alike. It is done when the file is saved: until then a later `fill` can change the same field again.
- Of a name that comes twice the last value counts. Where fields of different kinds have one name, each takes the value of its kind.
- Letters written as two, a `u` and the dots over it, as macOS has them, are put together, in the value as well.
- **XFA**, the other kind of form of Adobe's programs: a file that has only that is refused with `xfa`. Many forms of authorities have both; they are filled in, and the XFA part is taken out, as it would show other values.
- **Locked files** whose reader may not fill in fields are refused with `not_allowed` if the password was not the owner's.
- **Signed files** are filled in with `append`, see "Signed files". A place where nobody signed yet stays one.
- A filled file is written without its lock by `save`, as all others are.

### Chinese, and all other letters

A text is written with the typeface the form names, if that has all its letters; else with the first of yours that has them all; else with Helvetica, for the languages of western Europe; else each letter with the first that has it. Chinese, Greek or Russian need a typeface from you in most forms, those made for these languages, too: they often name one and do not hold it. That takes the feature `typefaces`:

```rust
use pdf::{Builder, Error, FillOptions, Pdf, Typefaces};

fn name(form: &Pdf, typefaces: &Typefaces) -> Result<Vec<u8>, Error> {
    let mut new = Builder::edit(form);
    new.typefaces(typefaces); // for all it draws from now on; for `new()` and `add` as well
    new.fill(&[("customer.name", "张三".into())], &FillOptions::default())?;
    new.save(&Default::default())
}
// Once, when the program starts: TTF, OTF, TTC, OTC. Only the letters used go into a file.
let typefaces = Typefaces::new([/* std::fs::read("NotoSansCJK-Regular.ttc")? */])?;
// Which of them to ask first, by its exact name in `families()`; the others follow as they were given.
// let typefaces = typefaces.starting_with(&["Noto Sans CJK SC"])?;
# let typefaces = Typefaces::new([std::fs::read("tests/files/boxes.ttf").unwrap()])?.starting_with(&["Boxes"])?;
# let form = Pdf::open(std::fs::read("tests/files/order.pdf").unwrap(), &Default::default())?;
# name(&form, &typefaces)?;
# Ok::<(), Error>(())
```

A typeface of colored letters or of pictures only, as most of emoji are, cannot be used: `bad_font`, with its number among the files given.

### A form that comes back

`fields()` reads the values a file says. What people see is a drawing beside each, and some programs change the one and leave the other. `differing()` compares them:

```rust
# let form = pdf::Pdf::open(std::fs::read("tests/files/order.pdf").unwrap(), &Default::default())?;
for field in form.differing()? {
    match field.shown {
        Some(text) => println!("{}: people see `{text}`", field.field), // empty: they see nothing
        None => println!("{}: cannot be read here, look at it", field.field),
    }
}
# Ok::<(), pdf::Error>(())
```

An empty list means that all agree. A field whose script shapes the value, `1234.5` to `1,234.50`, is in it as well, and so is one of which only the beginning is drawn. `None` comes with letters from right to left, and with drawings that are pictures or do not say which letters they show. It finds what programs did by mistake, not what somebody wants to hide. Joining, flattening and previews take the drawing as it is.

### Make fields, and join forms

```rust
use pdf::{Area, Builder, Choice, Error, Field, FieldKind, FieldPlace, FieldStyle, Pdf};

fn accept(contract: &Pdf, order: &Pdf, annex: &Pdf) -> Result<Vec<u8>, Error> {
    let area = Area { page: 0, left: 20.0, top: 250.0, width: 60.0, height: 8.0 };
    let place = |area| FieldPlace { area, ..FieldPlace::default() };
    let mut new = Builder::edit(contract);
    new.field(
        Field { name: "accept.name".into(), required: true, tooltip: "Your name".into(), places: vec![place(area)], ..Field::default() },
        &FieldStyle::default(),
    )?;
    let choices = ["yes", "no"].map(|c| Choice { value: c.into(), label: c.into() }).to_vec();
    new.field(
        Field { name: "accept.agree".into(), kind: FieldKind::DropDown, value: "no".into(), choices, places: vec![place(Area { top: 262.0, ..area })], ..Field::default() },
        &FieldStyle { line: None, ground: Some([240, 240, 240]), ..FieldStyle::default() },
    )?;
    // Its pages with their fields, which are called `order.customer.name` and so on now.
    new.add_form(order, "order")?;
    new.add(annex); // the pages of this one as they look
    new.save(&Default::default())
}
# let mut page = Builder::new();
# page.add_blank(210.0, 297.0)?;
# let page = Pdf::open(page.save(&Default::default())?, &Default::default())?;
# let order = Pdf::open(std::fs::read("tests/files/order.pdf").unwrap(), &Default::default())?;
# let made = Pdf::open(accept(&page, &order, &page)?, &Default::default())?;
# for name in ["accept.name", "accept.agree", "order.customer.name"] {
#     assert!(made.fields()?.iter().any(|f| f.name == name), "{name}");
# }
# Ok::<(), Error>(())
```

- **A new field** is told by the same `Field` that `fields()` gives: all of it counts but `calculated`, `scripted` and `hidden`. `value` is also what the form begins with. Round buttons have a place for each choice; a `Signature` is a place for somebody to sign; there are no push buttons, as they only do something. `FieldStyle { size, color, side, line, ground }`: 0 is as large as fits, black, left, a grey line, nothing behind it. Letters a new field needs beyond western Europe are asked for as in all others: `typefaces`.
- **Joined forms** may not have fields whose names begin alike up to the first point: `bad_fields` with `taken`. That is what the second value of `add_form` is for; empty, the names stay. Scripts of fields come along and may look for others by their old names; those of the file do not. A signed form is refused with `signed`: `add` puts what is seen of it on the pages.

### What was tried with forms

Forms of authorities of the United States, Canada, the United Kingdom, Germany, France, Luxembourg, Czechia, Australia, Hong Kong and Japan, and those other programs are tested with; looked at with Poppler, Ghostscript, MuPDF, PDFium and the preview here, read back with pypdf and pikepdf. 54 of them joined to one of 173 pages keep all 3019 fields. Never tried: forms that are written in columns; what a screen reader makes of fields that became part of the page; and see the end of this page.

What others can do and this library cannot: rename fields that are there or change what they ask for; fill in XFA; run the scripts of a form; text of several looks in one field, which is taken out where a new value comes in. FDF, XFDF and JSON are left to you: `fields()` and `fill` are plain names and values.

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

`PreviewOptions { dpi, font, dots, unpacked }`: 96 dots an inch usually. `font: Option<Arc<Vec<u8>>>` is for Chinese, Japanese and Korean text whose typeface the file names and does not hold; with `typefaces` also for values of fields that nobody has drawn yet, which are boxes without it.

## Read words and tables

```rust
use pdf::{Error, Pdf, ReadOptions, Word};

fn total(invoice: &Pdf) -> Result<Option<String>, Error> {
    let words: Vec<Word> = invoice.words(0, &ReadOptions::default())?;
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
assert_eq!(invoice.text(0, &ReadOptions::default())?, "Total 12.50\nThank you"); // to search in, say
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

Words outside the page are left out; words drawn twice to look bolder come once. A page that is only a picture has none. Notes and filled fields are read as they look; a value nobody has drawn yet, in letters the form has no typeface for, comes as `hidden`.

- `text_in(&areas, &options)` gives the text within parts of pages: a field of a printed form, or what a highlight marks.
- `find(page, Seek::Word("total"), &options)` gives each `Hit { text, places }`, with a place for each line it goes over. `Seek::Text` finds letters wherever they stand, `Word` only whole words; large and small letters, `ﬁ` and `fi`, spaces and ends of lines make no difference. `Seek::Any(&|text| ranges)` finds what a function of yours does, numbers of accounts say.

### Tables

```rust
use pdf::{Error, Pdf, Table, TableOptions};

fn rows(list: &Pdf) -> Result<Vec<Vec<String>>, Error> {
    let tables: Vec<Table> = list.tables(0..list.pages().len(), &TableOptions::default())?;
    Ok(tables.iter().flat_map(Table::texts).collect())
}
# let press = pdf::Press::new([])?;
# let template = pdf::Template::new("#set page(width: 100mm, height: 60mm)\n#table(columns: 3, [No], [Item], [Price], [1], [Steel bolt], [12.50], [2], [Nut], [3.00])");
# let bytes = press.print(&template, &(), &Default::default())?.bytes;
let list = Pdf::open(bytes, &Default::default())?;
assert_eq!(rows(&list)?[1], ["1", "Steel bolt", "12.50"]);
# Ok::<(), Error>(())
```

A table is found by the lines around its cells, by lines only across, or by its words alone. One that goes on at the top of the next page is one table, with its head once.

`Table { places, rows, columns, head, cells }`: `head` is how many rows stood again on its next pages, 0 for a table on one page, as nothing tells there what its head is. `Cell { row, column, rows, columns, text, place }`: one that spans several is there once. `texts()` gives plain rows, with empty texts where a cell spans.

| `TableOptions` | Without | |
| --- | --- | --- |
| `within: Option<Area>` | `None` | Looks only at this part of each page; its number does not count |
| `columns: Vec<f64>` | empty | Where columns part, from the left edge, for files of one kind whose columns are not found by themselves |
| `only_lined: bool` | `false` | Only tables with lines around their cells |
| `over_pages: bool` | `true` | Joins what goes on over pages |
| `read: ReadOptions` | | Limits, for each page |

**How good it is.** On the 67 files of the ICDAR 2013 competition for tables (offices of the European Union and the United States, 158 tables, many without lines) 93 of 100 pairs of neighbouring cells are found, and 90 of 100 found are right; the rules were made while looking at these files, so take it as the best case. pdfplumber 0.11.11 with its usual settings and PyMuPDF 1.28 come to 59 and 61 by both together (F), this to 91. On 55 lists and invoices made for this in other ways: 99 and 100 of 100. Weak are: tables without lines whose cells hold paragraphs, titles over several columns, and columns that nearly touch; and charts whose labels stand in rows are taken for tables. **Check what you read**, sums above all, and for files of one kind say `within` and `columns`.

### Pictures

`pictures(page, &PictureOptions::default())` gives each picture of a page as `PlacedPicture { place, turn, mirrored, width, height, media_type, bytes }`: a JPEG is the very file that was put in, `image/jpeg`, all others are `image/png`. `turn` and `mirrored` say how it stands on the page; the bytes are not turned. Drawings made of lines are no pictures; `preview` draws them.

### Compare two files

```rust
use pdf::{Change, Error, Pdf, ReadOptions};

fn changes(old: &Pdf, new: &Pdf) -> Result<Vec<Change>, Error> {
    old.compare(new, &ReadOptions::default())
}
# let press = pdf::Press::new([])?;
# let print = |text: &str| press.print(&pdf::Template::new(format!("#set page(width: 60mm, height: 60mm)\n{text}")), &(), &Default::default());
# let old = Pdf::open(print("The buyer pays within 30 days of delivery.")?.bytes, &Default::default())?;
# let new = Pdf::open(print("The buyer pays the price within 14 days of delivery.")?.bytes, &Default::default())?;
let all = changes(&old, &new)?;
assert_eq!((&*all[0].old, &*all[0].new), ("", "the price"));
assert_eq!((&*all[1].old, &*all[1].new), ("30", "14"));
# Ok::<(), Error>(())
```

The words of all pages are compared, in the order the files have them, and only words: not looks, not pictures. A line that breaks elsewhere, or text that moved to the next page, is no change. `Change { old, new, old_places, new_places }` is ready to be marked: a `Note` takes the places. Headers and page numbers are compared by themselves: where a file has a page more, "Page 1 of 9" is a change on each page. Text that moved elsewhere is told as gone in one place and new in another. Scanned pages say nothing: that there is no change means that no *text* changed.

## Black out and clean

```rust
use pdf::{Area, BlackOut, Error, Pdf, Seek};

fn for_the_public(file: &Pdf) -> Result<Vec<u8>, Error> {
    let (bytes, gone) = file.black_out(&BlackOut {
        words: vec![Seek::Text("Jan Kowalski"), Seek::Word("B-4711")],
        areas: vec![Area { page: 0, left: 120.0, top: 40.0, width: 70.0, height: 25.0 }],
        ..BlackOut::default()
    })?;
    // Pages with letters the file does not say the meaning of: words cannot be found there.
    assert!(gone.unread.is_empty());
    Ok(bytes)
}
# let press = pdf::Press::new([])?;
# let bytes = press.print(&pdf::Template::new("#set document(title: \"For Jan Kowalski\")\nPaid to Jan Kowalski."), &(), &Default::default())?.bytes;
# let file = Pdf::open(bytes, &Default::default())?;
let public = Pdf::open(for_the_public(&file)?, &Default::default())?;
assert_eq!(public.text(0, &Default::default())?, "Paid to .");
assert_eq!(public.about().title, "For");
# Ok::<(), Error>(())
```

What is blacked out is **gone from the file**, not covered: letters, the parts of pictures and lines that were there, notes, links and fields that stand there or tell the same words, and the words in the title, the table of contents, descriptions, scripts and every other text of the file. The file made is read once more, and not given out if something was left (`still_there`). All else stays where it was, and can still be searched.

What to know before you give the file to somebody:

- **Look whether `places` has what you asked for.** A word is found as this library reads it, which is not always as another does: where letters of two cells run together, say.
- **Pictures are not read.** On a scanned page words are found only if somebody laid them over it; else give the area. Look at pages with pictures yourself, or draw them with `preview` and look at that.
- Attached files are searched as plain text only, and go whole if something is found. Take them out with `clean` if you do not know them.
- How long a box is tells how long the word was. An area over the whole line does not.
- Forms of a name that you did not ask for stay: `Kowalski` does not find `Kowalska`, nor a number with points in it.
- A typeface in the file may still hold the shapes of the letters that went, without order: of a rare letter that can say something.

`BlackOut { areas, words, color, signed, dots, read }`: black, `None` leaves the place empty. `BlackedOut { places, notes, fields, texts, attachments, unread }` says what went, without telling it.

`clean` takes out what people do not see, and `unseen` only tells it:

```rust
use pdf::{CleanOptions, Error, Pdf, Unseen};

fn before_sending(file: &Pdf) -> Result<Vec<u8>, Error> {
    let there: Unseen = file.unseen(&Default::default())?;
    println!("{} notes, scripts and the like: {:?}", there.notes, there.actions);
    let (bytes, _went) = file.clean(&CleanOptions { notes: true, ..CleanOptions::default() })?;
    Ok(bytes)
}
# let mut page = pdf::Builder::new();
# page.add_blank(210.0, 297.0)?;
# let page = Pdf::open(page.save(&Default::default())?, &Default::default())?;
# assert!(before_sending(&page).is_ok());
# Ok::<(), Error>(())
```

| `CleanOptions` | Without | |
| --- | --- | --- |
| `about` | `true` | Title, author, program and times; small pictures of pages; what programs keep in the file for themselves |
| `attachments` | `true` | Files in it |
| `actions` | `true` | Whatever does something: scripts, starting programs, sending what was filled in, sound and film |
| `layers` | `true` | Layers that are not shown, with all on them |
| `hidden` | `false` | Letters nobody sees. Those laid over a scanned page are such: it can no longer be searched then |
| `notes` | `false` | Notes, highlights, stamps that somebody put on |
| `links` | `false` | Links to the web |
| `signed` | `false` | Changes a signed file, too; so it is in `BlackOut` and `ShrinkOptions` |

Earlier versions of the file, which many programs leave in it, are gone in both, as in all that `save` writes.

## Notes, highlights, links

```rust
use pdf::{Builder, Error, Note, NoteKind, Pdf, ReadOptions, Seek};

fn mark(file: &Pdf, word: &str) -> Result<Vec<u8>, Error> {
    let mut new = Builder::edit(file);
    for hit in file.find(0, Seek::Word(word), &ReadOptions::default())? {
        new.note(Note {
            kind: NoteKind::Highlight,
            places: hit.places, // one for each line
            text: "Is this still so?".into(),
            author: "Ann".into(),
            time: "2026-12-23T09:30:00+01:00".into(),
            ..Note::default()
        })?;
    }
    new.save(&Default::default())
}
# let press = pdf::Press::new([])?;
# let bytes = press.print(&pdf::Template::new("Paid within 30 days."), &(), &Default::default())?.bytes;
let made = Pdf::open(mark(&Pdf::open(bytes, &Default::default())?, "days")?, &Default::default())?;
let notes = made.notes()?;
assert_eq!((&notes[0].kind, &*notes[0].author), (&NoteKind::Highlight, "Ann"));
// What it marks:
assert_eq!(made.text_in(&notes[0].places, &ReadOptions::default())?, "days");
# Ok::<(), Error>(())
```

`notes()` gives those of all pages: `Note { kind, places, text, author, time, color, answers, hidden }`; `answers` is the number, in this list, of the note it is an answer to. `NoteKind` is `Comment`, `Highlight`, `Underline`, `StrikeOut`, `Frame`, `Link(Target)`, and `Other(name)` for those that are only told: a `FreeText`, an `Ink`. A link is written as `NoteKind::Link(Target::Web("https://example.com/".into()))`, or with `Target::Page(n)`; `Target::File(name)` and `Other(name)` are only told. To clear a page of notes, `clean`; to put a drawing or a stamp on it, `stamp`. Lines go across the place, so mark words that run upwards with a `Frame`.

### Words of a scanned page

What a program for recognising letters found on a scan is laid over it, unseen, so that the page can be searched, copied from and read aloud:

```rust
use pdf::{Area, Builder, Error, Pdf, ScannedWord};

fn searchable(scan: &Pdf) -> Result<Vec<u8>, Error> {
    let mut new = Builder::edit(scan);
    new.scanned(vec![ // in the order people read them
        ScannedWord { text: "Invoice".into(), area: Area { page: 0, left: 20.0, top: 25.0, width: 22.0, height: 6.0 }, turn: 0.0 },
        ScannedWord { text: "发票".into(), area: Area { page: 0, left: 45.0, top: 25.0, width: 12.0, height: 6.0 }, turn: 0.0 },
    ])?;
    new.save(&Default::default())
}
# let mut page = Builder::new();
# page.add_blank(210.0, 297.0)?;
# let page = Pdf::open(page.save(&Default::default())?, &Default::default())?;
let made = Pdf::open(searchable(&page)?, &Default::default())?;
assert_eq!(made.text(0, &Default::default())?, "Invoice 发票");
# Ok::<(), Error>(())
```

It takes no typeface, for any language. `turn` is what the word is turned by, to the left; near 45 degrees a box says too little, and is refused with `bad_size`.

## Make a file smaller

```rust
use pdf::{Error, Pdf, PictureSize, ShrinkOptions};

fn to_send(file: &Pdf) -> Result<Vec<u8>, Error> {
    let pictures = Some(PictureSize { dpi: 150.0, quality: 75 }); // the usual ones
    let (bytes, made) = file.shrink(&ShrinkOptions { pictures, ..ShrinkOptions::default() })?;
    println!("{} bytes, before {}; {} pictures", made.after, made.before, made.pictures);
    Ok(bytes)
}
# let mut page = pdf::Builder::new();
# page.add_blank(210.0, 297.0)?;
# let page = Pdf::open(page.save(&Default::default())?, &Default::default())?;
# assert!(to_send(&page).is_ok());
# Ok::<(), Error>(())
```

Without `pictures` nothing of what is seen changes: what is there twice or used by nobody goes, and all else is packed better. 306 files of all kinds, 33.3 MB, became 26.8 MB (with pikepdf 27.8 MB) and are drawn the same to the dot. With `pictures` those with more dots an inch than asked for lose dots, and photographs become JPEGs. Pictures of black and white only stay as they are, and so do typefaces: none loses letters. A file that cannot be made smaller comes back as it was.

## Signed files

A signature holds for the bytes that were signed, so `save` on a signed file is the error `signed`. `append` writes the file as it is, byte for byte, and behind it what is new:

```rust
use pdf::{Builder, Error, FillOptions, Pdf};

fn second_part(signed: &Pdf) -> Result<Vec<u8>, Error> {
    let mut new = Builder::edit(signed);
    new.fill(&[("notes", "Received.".into())], &FillOptions::default())?;
    new.append()
}
# let signed = Pdf::open(std::fs::read("tests/files/order.pdf").unwrap(), &Default::default())?;
# assert!(second_part(&signed)?.len() > 1000);
# Ok::<(), Error>(())
```

- **What can go behind**: values of fields, notes, and stamps in front of the page, which are notes that look like the stamp here. All else is `needs_save(what)`: `pages`, `words`, `labels`, `attachments`, `bookmarks`, `fields` (new ones), `flatten`, `behind`, `xfa`, `rights`, `locked`, `damaged`.
- **What the signer allows is kept to**: a file signed as final takes nothing, one signed as a form no notes (`sealed`), and fields a signature covers stay as they are (`bad_fields` with `sealed`).
- A form that several people fill in and sign in turn goes so: `fill`, `append`, sign, and again. Signing is left to a library for that; it has to write behind the file, too.
- It also works for files nobody signed, and is quick; but what was there before stays in the file for whoever looks.

**Programs that check signatures judge what came later by rules of their own**, and may warn although the signature is intact. Tried with 31 forms signed by pyHanko in three ways, for approval, for filling in, for notes: of 201 files made of them it calls the signature intact and valid in 186, and cannot read 15. Of what came later it lets values pass in 42 of 57 files, not where a field has several places or held text of several looks; and notes and stamps in none, not even where the signer allowed them. The Gear `signing` lets all 201 pass. Adobe's programs were never tried: try the one your people use.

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

## Errors

`Error::code()` never changes once published; `to_string()` adds what it holds. The variants are called as the codes are: `no_page` is `Error::NoPage(n)`.

| Code | Holds | When | What to do |
| --- | --- | --- | --- |
| `damaged` | | No PDF, or its pages cannot be found, not even by looking at every object | Ask for the file again |
| `locked` | | The password is missing or wrong | Ask for the password |
| `unknown_lock` | | Locked with a certificate, or by a program of its own | Ask for an open file |
| `too_large` | `(Limit)` | More than a limit: `objects`, `pages`, `unpacked`, `fields`, `data`, `dots`, `letters` | Refuse, or raise that limit |
| `no_page` | `(usize)` | No page of this number; `save` without any page | Fix the call |
| `bad_picture` | | Neither PNG nor JPEG, broken, or above 100 million dots | Ask for another picture |
| `bad_size` | | A length, size or place that is nought, less, not a number or beyond all paper; `Press::words` without texts | Fix the call |
| `no_attachment` | `(String)` | `detach`: no file of this name is in it | Look at `attachments()` |
| `bad_note` | | A note of a kind that is only told, without a place, or with several where it can have one | Fix the call |
| `bad_time` | `(String)` | No time as `2026-12-23T09:30:00+01:00` or a part of it from the left | Fix the call |
| `bad_font` | `(usize)` | This one of the typefaces given is none, is broken, or has only colored letters or pictures; `starting_with`: no typeface has this one of the families | Give another file, or the exact name |
| `bad_data` | | The data cannot be said in JSON | Fix the type |
| `bad_fields` | `(Vec<FieldFault>)` | Values that do not go into their fields, or cannot be drawn; `save` too, see above | Show them to whoever filled it in; for `no_letters` give a typeface |
| `xfa` | | The form is of a kind only Adobe's programs know | Ask for a plain one |
| `signed` | | Somebody signed it, and writing it anew would make that invalid | `append`; or say `signed: true` |
| `sealed` | | `append`: whoever signed it allowed nothing of this kind from then on | Leave it |
| `needs_save` | `(&str)` | `append`: this cannot be put behind a file; what, is told | `save` |
| `not_allowed` | | The reader may not fill it in | Open it with the password of the owner |
| `still_there` | `(usize)` | `black_out`: something is still on this page, and no file is given out | A fault of this library: tell us, with a file if you may |
| `bad_layout` | `(Vec<Fault>)` | The template has faults, or asks for what the data has not | Show them to whoever writes templates |

`Fault { file, line, column, message }`: line and column from 1, 0 if it has none; the template itself is called `main.typ`; the message is that of Typst, in English. Typst stops at the first thing the data has not.

## Limits

| Limit | Usual |
| --- | --- |
| `OpenOptions { objects, pages, unpacked }`: objects and pages of a file; bytes unpacked to find them, and for `attachments()` | 2000000; 100000; 512 MiB |
| `OpenOptions { fields }`: fields of its form; one may be in 64 others at most | 100000 |
| `FillOptions { letters }`: letters of all fields that are drawn | 1000000 |
| `PrintOptions { data }` | 1 MiB |
| `PreviewOptions { dots, unpacked }`: dots of the picture drawn, and of each on the page; bytes unpacked for it | 50000000; 256 MiB |
| `ReadOptions { letters, unpacked }`, also `read` in other options: letters on the page; bytes unpacked for it | 1000000; 256 MiB |
| `PictureOptions { dots, unpacked }`: dots of each picture, ten times that for a page; bytes unpacked for it | 50000000; 512 MiB |
| `ShrinkOptions { dots, unpacked }`, `BlackOut { dots }`: dots of each picture; bytes unpacked for all pages | 100000000; 4 GiB |

What a page uses many times counts each time in `unpacked`, a picture with a byte for each dot: a file of a few KB can ask for a drawing within a drawing without end, and is refused. Within the limit a page made to be slow can still take minutes: lower it for files of strangers, or read and draw them where they can be stopped. 25,875 small files that were spoilt by chance went through all that is here without a crash, the slowest step in 0.15 s; files made to be hard, with 100,000 notes, 50,000 fields or 150,000 lines on one page, took up to 10 s and 0.5 GB.

Measured on one core of a laptop (Intel Core i5-12450H). Memory is what comes on top of the program and its typefaces (56 MB with a Chinese one of 19 MB):

| | Time | Memory at most |
| --- | --- | --- |
| Open a file of 69 pages | 0.002 s | about its size |
| Join 100 files of 5 pages | 0.007 s | 4 MB |
| Join 1000 labels, each with the letters it needs, 7 MB together | 0.04 s | about their size, and 17 MB |
| Put page numbers on 69 pages | 0.05 s | 10 MB |
| Put a note behind a file of 69 pages | 0.002 s | 6 MB |
| Fill in a form of 100 fields; with Chinese, from a typeface of 19 MB | 0.004 s; 0.006 s | 4 MB |
| Draw a page of A4 at 96 dots an inch | 0.011 s | 15 MB |
| Read the words of 69 pages with 3000 lines; the table on them | 0.12 s; 0.14 s | 8 MB; 10 MB |
| Compare these with a copy in which three pages are others | 0.25 s | 20 MB |
| Black out a word in them | 0.9 s | 60 MB |
| Clean them; make them smaller | 0.12 s; 0.13 s | 60 MB |
| Lay out 1 page; 7 pages with 300 lines; 69 pages with 3000 lines, 146 KB of data | 0.0015 s; 0.05 s; 0.5 s | 10 MB; 31 MB; 220 MB |

`{:?}` of what holds files, passwords or keys tells how large they are, not what is in them. An opened file keeps its bytes, and a table of where its objects are; what is on the pages is copied as it is packed. `Press`, `Template`, `Pdf` and `Picture` are `Send` and `Sync`: keep one of each, and share it between threads.

## Why not other libraries

| For | Looked at | Why not |
| --- | --- | --- |
| Laying out | typst 0.15.1 | Used. Writes each small object by itself; packed again here, files with tags are a fifth |
| | krilla 0.8 | Draws at places it is told: lines, tables and pages would have to be broken by hand. Typst writes its files with it |
| | A browser without a window | Another program to install, start and keep up to date on every system |
| Joining and stamping | lopdf 0.48 | Works on single objects: pages, names, fields and tables of contents are left to the caller |
| | hayro-write 0.7 | Drops links and notes; only reads locked files |
| | qpdf, pdfium | C++: another compiler for every system, and a way in for hostile files |
| Forms | pdfluent-forms 2.0 | Letters beyond those of western Europe are left for the program that opens the file to draw |
| | pdfcraft-forms 0.3 | Always takes the form out; typefaces of one kind only; not the letters of the form itself |
| | acroform 0.1 | Writes values and draws none |
| | harfrust 0.8, subsetter 0.2 | Used, in versions that go with those Typst has: lay letters out, and take those out that are used. rustybuzz, which Typst has, is no longer looked after |
| Previews and reading | hayro 0.7 | Used, in the version Typst has, so that it is there once. Knows no limits: they are checked here before. Loses its place after a letter that a named Chinese typeface has not: put right here |
| Reading | pdf-extract 0.12, lopdf 0.48 | Text only, or not where it stands |
| Tables, blacking out, comparing, making smaller | pdfplumber, camelot, PyMuPDF, pikepdf, Stirling-PDF | What this was measured by. All need Python, C++ or Java beside the program, and MuPDF is under the AGPL, in its Rust crate too |
| | docling-pdf 2.114, edgeparse-core 0.3, pdfrs 0.2 | Seen on crates.io, not tried. The first finds tables with a trained model, which has to be brought along |
| Writing JPEG | jpeg-encoder, image | Not tried: 400 lines here do it, for gray and color, as small and as good as Pillow does |

## What was tried

Beside the tests, on some 300 files of offices, companies and other programs' own tests, in many languages:

| | Looked at with | Came of it |
| --- | --- | --- |
| A note, a stamp and values put behind 101 files | qpdf, pypdf, MuPDF, PDFium | Opened without complaint, and they look as when saved anew |
| Blacked out, 1218 times: words and areas by chance | MuPDF, pypdf, pikepdf, PDFium | Three words stayed. MuPDF reads each as one, where the text of a cell runs into the next or Arabic stands beside Latin; this library reads them otherwise, and did not find them. All others are gone. At the edge of areas some 40 single marks stayed that MuPDF counts as within, commas and full stops mostly |
| Cleaned | the same | Nothing left that does something; pages the same but for notes that were asked to go |
| Pictures, 404 | MuPDF, Pillow | The same places and dots. Those of eight dots that a pattern is made of are not told |
| Words over scans, 4254 | MuPDF, PDFium, pypdf, Poppler | Found at their places, but for 5 to 24 with ligatures or hyphens, by program |
| Compared with itself, and with a copy without some words, 609 | | No change; and those words, more where the order of reading became another |
| Notes, stamps and values behind signatures, 31 forms, 201 files | pyHanko | See "Signed files": intact in all it could read, but not all of it is a change it lets pass |

Never tried: Adobe's programs, Apple's Preview, browsers (PDFium, which Chrome draws with, was one of those above); whether a PDF/A file is one still when something was done to it, which veraPDF would tell; whether what is blacked out here is enough for a court or an authority, which somebody who knows their rules has to say.

## Licence

Apache-2.0. With `layout` the program holds typefaces under their own licences, which let them be given on and put in files: Libertinus Serif (SIL Open Font License 1.1), New Computer Modern (GUST Font License), DejaVu (Bitstream Vera). The names of letters come from the Adobe Glyph List, whose terms are in the file `NOTICE`; a program that holds this crate has to pass them on.
