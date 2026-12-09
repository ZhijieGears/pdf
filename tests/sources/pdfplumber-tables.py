# pdfplumber-tables.py CASES OUT (uv run --no-project --with pdfplumber==0.11.11 python -I): run pdfplumber 0.11.11 table finder on the inputs of tests/cases/extractTables.json and write
# each table's cells (text and box as displayed) as a reference vector.
import base64, io, json, sys
import pdfplumber

cases = json.load(open(sys.argv[1]))["cases"]
entries = []
for c in cases:
    if "document" not in c:
        continue
    pdf = pdfplumber.open(io.BytesIO(base64.b64decode(c["input"]["file"])))
    pages = c.get("params", {}).get("pages")
    tables = []
    for i, page in enumerate(pdf.pages):
        if pages and str(i + 1) not in pages.split(","):
            continue
        for t in page.find_tables({"vertical_strategy": "lines", "horizontal_strategy": "lines"}):
            cells = []
            for row in t.rows:
                for cell in row.cells:
                    if cell is None:
                        continue
                    text = page.crop(cell).extract_text() or ""
                    cells.append({"text": text, "box": [round(v, 3) for v in cell]})
            tables.append({"page": i + 1, "box": [round(v, 3) for v in t.bbox], "cells": cells})
    entries.append({"note": c["note"], "tables": tables})
json.dump({"reference": {"name": "pdfplumber", "version": pdfplumber.__version__, "runtime": "CPython " + sys.version.split()[0],
           "settings": "find_tables with the lines strategies; cell text from page.crop(cell).extract_text()"},
           "entries": entries}, open(sys.argv[2], "w"), indent=1, ensure_ascii=False)
