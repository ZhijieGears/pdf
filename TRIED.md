# How this was tried, and why not another library

For those who want to know how far they can trust it. How to use it is in [README.md](README.md).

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

## Forms

Forms of authorities of the United States, Canada, the United Kingdom, Germany, France, Luxembourg, Czechia, Australia, Hong Kong and Japan, and those other programs are tested with; looked at with Poppler, Ghostscript, MuPDF, PDFium and the preview here, read back with pypdf and pikepdf. 54 of them joined to one of 173 pages keep all 3019 fields. Never tried: forms that are written in columns; what a screen reader makes of fields that became part of the page; and see "Never tried" in the README.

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
