#!/usr/bin/env python3
"""Validate data/world against the survey and write the result into
world.json under `validation`, plus tools/world/check_alignment*.png.

1. Elevation: public minus survey at every near-grid node on valid survey
   ground (data/dem_site.png, decoded the way js/dem.js / test/lib/terrain.mjs
   decode it: v = R*256+G, z = zmin+(v-1)*step, v=0 NoData, PNG row 0 north,
   node i at x0 + i*cell), and the same with the survey shifted 2..8 ft.
2. Imagery: phase correlation of the near NAIP mosaic against the site
   orthophoto (data/ortho_site.jpg over the AREA in data/ortho_site.json),
   and side-by-side crops with gridlines.
3. Sanity: Clear Lake's flat surface, the highest node in the far grid.

Usage:  python tools/world/validate_world.py
"""
import json, os, zlib
os.environ.setdefault("PROJ_NETWORK", "OFF")
import numpy as np
from PIL import Image, ImageDraw
Image.MAX_IMAGE_PIXELS = None

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
OUT = os.path.join(REPO, "data", "world")


def load_elev(meta, name):
    m = meta[name]
    w, h = m["nodes"]["w"], m["nodes"]["h"]
    v = np.frombuffer(zlib.decompress(open(os.path.join(OUT, m["elev_file"]), "rb").read()), "<u2").reshape(h, w)
    z = m["zmin"] + (v.astype(np.float64) - 1) * m["step"]
    z[v == 0] = np.nan
    return z  # south-up


def load_survey():
    d = json.load(open(os.path.join(REPO, "data", "dem_site.json")))
    px = np.asarray(Image.open(os.path.join(REPO, "data", "dem_site.png")).convert("RGB")).astype(np.int32)
    v = px[:, :, 0] * 256 + px[:, :, 1]
    z = d["zmin"] + (v - 1) * d["step"]
    z = np.where(v == 0, np.nan, z)[::-1]  # south-up
    return d, z


def mosaic(meta, name):
    m = meta[name]
    T, P = m["tiles_per_side"], m["tile_px"]
    a = np.zeros((T * P, T * P, 3), np.uint8)   # row 0 = NORTH
    for t in m["tiles"]:
        im = np.asarray(Image.open(os.path.join(OUT, t["file"])).convert("RGB"))
        r0 = (T - 1 - t["ty"]) * P
        a[r0:r0 + P, t["tx"] * P:(t["tx"] + 1) * P] = im
    return a


def phase_shift(a, b):
    """Shift (dx, dy) in pixels that best maps b onto a (subpixel by parabola)."""
    a = a - a.mean(); b = b - b.mean()
    win = np.outer(np.hanning(a.shape[0]), np.hanning(a.shape[1]))
    F = np.fft.fft2(a * win) * np.conj(np.fft.fft2(b * win))
    r = np.real(np.fft.ifft2(F / (np.abs(F) + 1e-9)))
    iy, ix = np.unravel_index(np.argmax(r), r.shape)
    def sub(c, m, p):
        den = m - 2 * c + p
        return 0.0 if den == 0 else 0.5 * (m - p) / den
    H, W = r.shape
    dy = iy + sub(r[iy, ix], r[(iy - 1) % H, ix], r[(iy + 1) % H, ix])
    dx = ix + sub(r[iy, ix], r[iy, (ix - 1) % W], r[iy, (ix + 1) % W])
    if dy > H / 2: dy -= H
    if dx > W / 2: dx -= W
    peak = float(r[iy, ix])
    return dx, dy, peak


def main():
    meta = json.load(open(os.path.join(OUT, "world.json")))
    val = {}

    # ---- 1. elevation vs survey -------------------------------------------
    near = load_elev(meta, "near")
    nm = meta["near"]
    sd, sz = load_survey()
    # survey node index of near node i: (x0n + 8i - x0s) / 2
    fi = (nm["x0"] - sd["x0"]) / sd["cell"]; k = nm["cell"] / sd["cell"]
    fj = (nm["y0"] - sd["y0"]) / sd["cell"]
    assert fi == int(fi) and fj == int(fj) and k == int(k), "near nodes not on survey nodes"
    fi, fj, k = int(fi), int(fj), int(k)
    I = np.arange(nm["nodes"]["w"]); J = np.arange(nm["nodes"]["h"])

    def compare(ds, dt):  # survey shifted by (ds, dt) survey cells
        si = fi + k * I + ds; sj = fj + k * J + dt
        okI = (si >= 0) & (si < sd["w"]); okJ = (sj >= 0) & (sj < sd["h"])
        sub = sz[np.ix_(sj[okJ], si[okI])]
        pub = near[np.ix_(J[okJ], I[okI])]
        d = (pub - sub).ravel()
        d = d[np.isfinite(d)]
        q1, med, q3 = np.percentile(d, [25, 50, 75])
        return dict(n=int(d.size), median_ft=round(float(med), 3), iqr_ft=[round(float(q1), 3), round(float(q3), 3)],
                    sd_ft=round(float(d.std()), 3), mean_ft=round(float(d.mean()), 3),
                    within_1ft=round(float(np.mean(np.abs(d - med) < 1)), 4),
                    within_2ft=round(float(np.mean(np.abs(d - med) < 2)), 4),
                    p05_p95_ft=[round(float(v), 3) for v in np.percentile(d, [5, 95])]), d

    base, d0 = compare(0, 0)
    # robust spread on open ground: sd after trimming the worst 2 % (pits, buildings, edits)
    lo, hi = np.percentile(d0, [1, 99]); base["sd_trimmed_1_99_ft"] = round(float(d0[(d0 > lo) & (d0 < hi)].std()), 3)
    shifts = []
    for dx in range(-4, 5):
        for dy in range(-4, 5):
            s, _ = compare(dx, dy)
            shifts.append(dict(dx_ft=-dx * 2, dy_ft=-dy * 2, sd_ft=s["sd_ft"], median_ft=s["median_ft"]))
    best = min(shifts, key=lambda s: s["sd_ft"])
    val["elevation_vs_survey"] = dict(
        survey="data/dem_site.png (2-ft site grid, Jan 2024 lidar bare earth)",
        method="public minus survey at every near-grid node on valid survey ground (near nodes coincide with survey nodes)",
        **base,
        shift_test=dict(note="dx/dy = shift applied to the PUBLIC grid (ft); survey sampled at the matching offset",
                        best=best, zero=dict(dx_ft=0, dy_ft=0, sd_ft=base["sd_ft"]),
                        all=shifts))
    print("elevation:", json.dumps(base), "best shift", best)

    # ---- 2. imagery vs site ortho -----------------------------------------
    oj = json.load(open(os.path.join(REPO, "data", "ortho_site.json")))
    oim = Image.open(os.path.join(REPO, "data", "ortho_site.jpg")).convert("RGB")
    ow, oh = oim.size
    resx = (oj["x1"] - oj["x0"]) / ow; resy = (oj["y1"] - oj["y0"]) / oh
    nimg = mosaic(meta, "near")
    res = nm["image_res"]
    # common window inside the ortho (whole survey area)
    X0 = np.ceil(oj["x0"] / res) * res + 64; X1 = np.floor(oj["x1"] / res) * res - 64
    Y0 = np.ceil(oj["y0"] / res) * res + 64; Y1 = np.floor(oj["y1"] / res) * res - 64
    W = int((X1 - X0) / res); H = int((Y1 - Y0) / res)
    c0 = int(round((X0 - nm["x0"]) / res)); r0 = int(round((nm["y0"] + nm["image_px"]["h"] * res - Y1) / res))
    pub = nimg[r0:r0 + H, c0:c0 + W]
    box = ((X0 - oj["x0"]) / resx, (oj["y1"] - Y1) / resy, (X1 - oj["x0"]) / resx, (oj["y1"] - Y0) / resy)
    ort = np.asarray(oim.resize((W, H), Image.BOX, box=box))
    g = lambda a: a.astype(np.float64).mean(axis=2)
    # edge images so the two seasons/sensors correlate on structure
    def edges(a):
        a = g(a); gx = np.zeros_like(a); gy = np.zeros_like(a)
        gx[:, 1:-1] = a[:, 2:] - a[:, :-2]; gy[1:-1] = a[2:] - a[:-2]
        return np.hypot(gx, gy)
    dx, dy, peak = phase_shift(edges(ort), edges(pub))
    # tiles of the window too, to see whether a shift is uniform
    parts = []
    for ty in range(2):
        for tx in range(2):
            sl = (slice(ty * H // 2, (ty + 1) * H // 2), slice(tx * W // 2, (tx + 1) * W // 2))
            a, b_, p = phase_shift(edges(ort[sl]), edges(pub[sl]))
            parts.append(dict(quadrant=["NW", "NE", "SW", "SE"][ty * 2 + tx],
                              dx_ft=round(a * res, 2), dy_ft=round(-b_ * res, 2), peak=round(p, 3)))
    val["imagery_vs_site_ortho"] = dict(
        reference="data/ortho_site.jpg (1.5-ft site orthophoto, area bounds in data/ortho_site.json)",
        window=dict(x0=X0, y0=Y0, x1=X1, y1=Y1, res_ft=res),
        method="phase correlation of gradient-magnitude images at 4 ft/px",
        shift_ft=dict(dx=round(dx * res, 2), dy=round(-dy * res, 2), peak=round(peak, 3),
                      meaning="displacement of the NAIP picture relative to the site ortho (+x east, +y north)"),
        quadrants=parts,
        figures=["tools/world/check_alignment.png", "tools/world/check_alignment_zoom.png"])
    print("imagery shift ft:", val["imagery_vs_site_ortho"]["shift_ft"], parts)

    def grid(im, x0, y1, r, step):
        d = ImageDraw.Draw(im)
        for x in np.arange(np.ceil(x0 / step) * step, x0 + im.size[0] * r, step):
            c = (x - x0) / r; d.line([(c, 0), (c, im.size[1])], fill=(255, 0, 255), width=1)
        for y in np.arange(np.ceil((y1 - im.size[1] * r) / step) * step, y1, step):
            rr = (y1 - y) / r; d.line([(0, rr), (im.size[0], rr)], fill=(255, 0, 255), width=1)
        return im

    def side_by_side(a, b, x0, y1, r, step, path, title, shrink=1):
        A = grid(Image.fromarray(a), x0, y1, r, step); B = grid(Image.fromarray(b), x0, y1, r, step)
        im = Image.new("RGB", (A.size[0] * 2 + 12, A.size[1] + 22), (255, 255, 255))
        im.paste(A, (0, 22)); im.paste(B, (A.size[0] + 12, 22))
        d = ImageDraw.Draw(im)
        d.text((4, 4), "public NAIP (data/world near) - " + title, fill=(0, 0, 0))
        d.text((A.size[0] + 16, 4), f"survey site ortho (data/ortho_site.jpg) - grid every {step} ft EPSG:6418", fill=(0, 0, 0))
        if shrink > 1:
            im = im.resize((im.size[0] // shrink, im.size[1] // shrink), Image.LANCZOS)
        im.save(path, optimize=True)

    side_by_side(pub, ort, X0, Y1, res, 1000, os.path.join(HERE, "check_alignment.png"), "whole survey, 8 ft/px display", shrink=2)
    # a 2x zoom on a road/shore area near the south-west of the survey
    zx0, zy1, zn = 6369400.0, 2126800.0, 300
    zr = 2.0
    zc = int((zx0 - nm["x0"]) / res); zrw = int((nm["y0"] + nm["image_px"]["h"] * res - zy1) / res)
    pz = np.asarray(Image.fromarray(nimg[zrw:zrw + zn, zc:zc + zn]).resize((zn * 2, zn * 2), Image.BILINEAR))
    ozbox = ((zx0 - oj["x0"]) / resx, (oj["y1"] - zy1) / resy,
             (zx0 + zn * res - oj["x0"]) / resx, (oj["y1"] - (zy1 - zn * res)) / resy)
    oz = np.asarray(oim.resize((zn * 2, zn * 2), Image.BILINEAR, box=ozbox))
    side_by_side(pz, oz, zx0, zy1, zr, 200, os.path.join(HERE, "check_alignment_zoom.png"), "zoom, 2 ft/px display")

    # ---- 3. sanity ---------------------------------------------------------
    far = load_elev(meta, "far"); fm = meta["far"]
    vals = near[np.isfinite(near)]
    hist, edges_ = np.histogram(vals, bins=np.arange(np.floor(vals.min()), np.ceil(vals.max()) + 0.1, 0.1))
    mode = float(edges_[np.argmax(hist)] + 0.05)
    flat = np.abs(near - mode) < 0.25
    # largest flat region = the lake: report its spread over the near box
    lake = near[flat]
    val["clear_lake"] = dict(mode_ft=round(mode, 2), nodes_within_0p25ft=int(flat.sum()),
                             area_acres=round(float(flat.sum()) * nm["cell"] ** 2 / 43560, 1),
                             min_ft=round(float(lake.min()), 2), max_ft=round(float(lake.max()), 2),
                             note="the most common elevation in the near grid; the lake surface is hydro-flattened in 3DEP")
    j, i = np.unravel_index(np.nanargmax(far), far.shape)
    x, y = fm["x0"] + i * fm["cell"], fm["y0"] + j * fm["cell"]
    import pyproj
    lon, lat = pyproj.Transformer.from_crs(6418, 4326, always_xy=True).transform(x, y)
    val["highest_far_node"] = dict(z_ft=round(float(far[j, i]), 1), x=x, y=y, lon=round(lon, 5), lat=round(lat, 5),
                                   from_origin_ft=[x - meta["origin"]["OX"], y - meta["origin"]["OY"]])
    # Mount Konocti summit (Wright Peak) ~ 38.9758 N, 122.7631 W
    kx, ky = pyproj.Transformer.from_crs(4326, 6418, always_xy=True).transform(-122.7631, 38.9758)
    ki, kj = int(round((kx - fm["x0"]) / fm["cell"])), int(round((ky - fm["y0"]) / fm["cell"]))
    r = 40
    win = far[kj - r:kj + r + 1, ki - r:ki + r + 1]
    val["mount_konocti"] = dict(peak_within_2560ft_ft=round(float(np.nanmax(win)), 1),
                                note="max of the far grid within 40 cells of 38.9758 N 122.7631 W")
    val["nodata"] = dict(near=int(np.isnan(near).sum()), far=int(np.isnan(far).sum()))
    print(json.dumps({k: val[k] for k in ("clear_lake", "highest_far_node", "mount_konocti", "nodata")}, indent=1))

    meta["validation"] = val
    json.dump(meta, open(os.path.join(OUT, "world.json"), "w"), indent=1)


if __name__ == "__main__":
    main()
