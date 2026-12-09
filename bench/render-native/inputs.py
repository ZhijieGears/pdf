# inputs.py CASES OUT [EXTRA…] (python -I): writes the input file of every case in the directory CASES
# (tests/cases) that opens without a password to OUT as <operation>-<case>.pdf, once each, and copies the PDF
# files of the directories EXTRA as extra-<name>: the files bench/render-native renders (bench/results/2026-12-09-render-native/run.txt).
import base64, hashlib, json, os, shutil, sys

cases, out = sys.argv[1], sys.argv[2]
seen = set()
for fn in sorted(os.listdir(cases)):
    for i, c in enumerate(json.load(open(os.path.join(cases, fn)))["cases"]):
        inp = c.get("input")
        if not isinstance(inp, dict) or "file" not in inp or "password" in inp:
            continue
        data = base64.b64decode(inp["file"])
        h = hashlib.sha256(data).hexdigest()
        if h in seen or not data.startswith(b"%PDF"):
            continue
        seen.add(h)
        open(os.path.join(out, f"{fn[:-5]}-{i}.pdf"), "wb").write(data)
for extra in sys.argv[3:]:
    for fn in sorted(os.listdir(extra)):
        if fn.endswith(".pdf"):
            shutil.copy(os.path.join(extra, fn), os.path.join(out, "extra-" + fn))
