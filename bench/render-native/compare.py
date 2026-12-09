# compare.py HAYRO_DIR PDFIUM_DIR HAYRO_TIMES PDFIUM_TIMES (uv run --no-project --with numpy==2.3.5 python -I): for
# every page both renderers rendered (bench/render-native), whether the sizes agree (they round a page's fractional
# size differently: at most a pixel or two each way), the mean absolute difference of the pixels (0 to 255) and the share of pixels
# differing by more than 64 in some component over the part both cover, with PDFium as the reference; and the
# median render time of each; one JSON line per page, then a summary line.
import json, os, statistics, sys
import numpy as np

hd, pd, ht, pt = sys.argv[1:5]

def times(path):
    out = {}
    for line in open(path):
        r = json.loads(line)
        if "ns" in r:
            out[(r["file"], r["page"])] = r["ns"]
    return out

def pages(d):
    out = {}
    for fn in os.listdir(d):
        stem, size = fn[:-4].rsplit("-", 1)
        name, page = stem.rsplit("-p", 1)
        w, h = map(int, size.split("x"))
        out[(name, int(page))] = (os.path.join(d, fn), w, h)
    return out

H, P, th, tp = pages(hd), pages(pd), times(ht), times(pt)
diffs, big, ratios = [], [], []
for key in sorted(set(H) & set(P)):
    (hf, hw, hh), (pf, pw, ph) = H[key], P[key]
    row = {"file": key[0], "page": key[1], "hayro_ns": th.get(key), "pdfium_ns": tp.get(key)}
    if (hw, hh) != (pw, ph):
        row["size"] = [[hw, hh], [pw, ph]]
    if abs(hw - pw) <= 2 and abs(hh - ph) <= 2:
        w, h = min(hw, pw), min(hh, ph)
        a = np.fromfile(hf, np.uint8).reshape(hh, hw, 3)[:h, :w].astype(np.int16)
        b = np.fromfile(pf, np.uint8).reshape(ph, pw, 3)[:h, :w].astype(np.int16)
        d = np.abs(a - b)
        row["mean_abs"] = round(float(d.mean()), 3)
        row["over_64"] = round(float((d.max(axis=2) > 64).mean()), 5)
        diffs.append(row["mean_abs"])
        big.append(row["over_64"])
    if th.get(key) and tp.get(key):
        ratios.append(th[key] / tp[key])
    print(json.dumps(row))
print(json.dumps({
    "pages_both": len(set(H) & set(P)), "only_hayro": sorted(map(list, set(H) - set(P))), "only_pdfium": sorted(map(list, set(P) - set(H))),
    "size_differs": sum(1 for k in set(H) & set(P) if H[k][1:] != P[k][1:]), "not_compared": len(set(H) & set(P)) - len(diffs),
    "mean_abs_median": statistics.median(diffs) if diffs else None, "mean_abs_max": max(diffs) if diffs else None,
    "over_64_median": statistics.median(big) if big else None, "pages_over_64_above_1pct": sum(1 for x in big if x > 0.01),
    "time_ratio_hayro_over_pdfium_median": round(statistics.median(ratios), 3) if ratios else None,
    "time_ratio_geomean": round(float(np.exp(np.mean(np.log(ratios)))), 3) if ratios else None,
}))
