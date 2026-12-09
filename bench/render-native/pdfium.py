# pdfium.py IN OUT DPI REPS (uv run --no-project --with pypdfium2==5.15.2 python -I): renders, with PDFium (the
# build pypdfium2 5.15.2 ships), the first four pages of each PDF file in IN at DPI on white with annotations,
# REPS times each; writes each page's pixels to OUT as <file>-p<page>-<width>x<height>.rgb (RGB) and prints, per
# page, a JSON line with the median time of a render in nanoseconds, as hayro/src/main.rs does.
import json, os, sys, time
import pypdfium2 as pdfium

inp, out, dpi, reps = sys.argv[1], sys.argv[2], float(sys.argv[3]), int(sys.argv[4])
scale = dpi / 72
for name in sorted(os.listdir(inp)):
    try:
        pdf = pdfium.PdfDocument(os.path.join(inp, name))
    except Exception:
        print(json.dumps({"file": name, "error": "open"}))
        continue
    for i in range(min(4, len(pdf))):
        page = pdf[i]
        w, h = page.get_size()
        if w * scale < 1 or h * scale < 1 or w * scale > 20000 or h * scale > 20000:
            continue
        times = []
        for _ in range(reps):
            t = time.perf_counter_ns()
            bitmap = page.render(scale=scale, fill_color=(255, 255, 255, 255), draw_annots=True, rev_byteorder=True)
            data = bytes(bitmap.buffer)
            times.append(time.perf_counter_ns() - t)
        bw, bh, stride = bitmap.width, bitmap.height, bitmap.stride
        n = len(data) // (bh * bw) if bh * bw else 3
        rows = [data[y * stride:y * stride + bw * n] for y in range(bh)]
        px = b"".join(rows)
        if n == 4:
            px = b"".join(px[k:k + 3] for k in range(0, len(px), 4))
        with open(os.path.join(out, f"{name}-p{i + 1}-{bw}x{bh}.rgb"), "wb") as f:
            f.write(px)
        times.sort()
        print(json.dumps({"file": name, "page": i + 1, "ns": times[reps // 2]}))
