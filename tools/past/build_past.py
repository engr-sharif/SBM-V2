#!/usr/bin/env python3
"""The site's earlier photographs: laid on the survey's lattice, measured against the survey's own
photograph, and cut into tiles.

Reads what `fetch_past.py` brought (`--raw`), writes `data/past/<id>.sbpk` (one file of tiles per
photograph) and `data/past/past.json` (what each is, where it came from and how far off it lay).

    python tools/past/build_past.py --raw DIR [--only 1958,2005] [--look DIR]
"""
import argparse
import functools
import io
import struct

from PIL import Image

import frame
import warp
from pastlib import *
from sources import FILMS, NAIP

TILE = 512
TOP_Z = 6        # one tile of 16384 ft holds the site


# ------------------------------------------------------------------- pictures

def film(raw, f, ref, say):
    """A film photograph on the canvas: its frames, each through its own camera, the first where it reaches."""
    out, fits = None, []
    for i, name in enumerate(f["frames"]):
        im = scan(os.path.join(raw, "frames", name + ".tif"))
        say(f" {name}: {im.shape[1]} x {im.shape[0]}")
        # (the coarser scan is matched at the finer ones' size)
        k = 2 if im.shape[0] < 4000 else 1
        if k > 1:
            im = cv2.resize(im, None, fx=k, fy=k, interpolation=cv2.INTER_CUBIC)
        # (a camera once solved is kept: it is the slow part)
        kept = os.path.join(raw, f"camera_{name}.json")
        if os.path.exists(kept):
            j = json.load(open(kept))
            cam, fit = frame.Camera(j["v"], j["f"], j["mid"]), j["fit"]
            cam.bend = np.array(j["bend"])
        else:
            cam, _, fit = frame.place(grey(im), f["scale"], f["lens_in"], ref(), say, *([f["look"]] if i else []))
            json.dump(dict(v=list(cam.v), f=cam.f, mid=list(cam.mid), bend=cam.bend.tolist(), fit=fit), open(kept, "w"))
        p = frame.lay(im, cam)
        fits.append(dict(frame=name, **fit))
        if out is None:
            out = p
            continue
        # the second frame at the first one's lightness: the same ground, seen in both
        both = np.isfinite(out) & np.isfinite(p) & np.isfinite(survey_ground())
        a, b = np.percentile(p[both], (5, 50, 95)), np.percentile(out[both], (5, 50, 95))
        p = np.where(np.isfinite(p), np.interp(np.nan_to_num(p), [0, *a, 255], [0, *b, 255]), np.nan)
        out = join(out, p.astype("f4"))
    return out, fits


def join(a, b, over=60):
    """`a` where it reaches, `b` beyond, the one into the other over `over` pixels of `a`'s edge."""
    d = cv2.distanceTransform(np.isfinite(a).astype("u1"), cv2.DIST_L2, 3)
    w = np.where(np.isfinite(b), np.clip(d / over, 0, 1), 1.0)
    return np.where(np.isfinite(a), np.nan_to_num(a) * w + np.nan_to_num(b) * (1 - w), b).astype("f4")


def scan(path):
    import tifffile

    a = tifffile.imread(path)
    return a[:, :, 2::-1].copy() if a.ndim == 3 else a


def ortho(raw, y):
    """A NAIP photograph on the canvas, in one resampling from its own pixels."""
    import rasterio

    if y["host"] == "cdfw":
        j = json.load(open(os.path.join(raw, "naip", f"{y['id']}.json")))
        im = np.load(os.path.join(raw, "naip", f"{y['id']}.npy"))[:, :, ::-1].copy()
        E, N = warp.grid_to(3857)
        return lambda s: warp.onto(im, j["left"], j["top"], j["res"], *moved(E, N, s, 3857))
    parts = []
    for q in ("se", "ne"):
        with rasterio.open(os.path.join(raw, "naip", f"{y['id']}_{q}.tif")) as s:
            parts.append((np.moveaxis(s.read(), 0, 2)[:, :, ::-1].copy(), s.transform.c, s.transform.f, s.transform.a))
    E, N = warp.grid_to(26910)

    def read(s):
        out = None
        for im, left, top, res in parts:
            p = warp.onto(im, left, top, res, *moved(E, N, s, 26910))
            out = p if out is None else np.where(np.isfinite(out), out, p)
        return out
    return read


def moved(E, N, s, epsg):
    """The places to read, for a photograph that lies `s(X, Y)` feet from where it should."""
    if s is None:
        return E, N
    X, Y = centres()
    dx, dy = s(X, Y)
    # a foot east on the lattice, in the other system's units (they are turned a degree or so from each other)
    ex, ny = (E[:, 1:2] - E[:, :1]).mean() / FT, (N[:1, :] - N[1:2, :]).mean() / FT
    nx, ey = (N[:, 1:2] - N[:, :1]).mean() / FT, (E[:1, :] - E[1:2, :]).mean() / FT
    return E + dx * ex + dy * ey, N + dx * nx + dy * ny


# --------------------------------------------------------------- registration

def correction(o):
    """How a photograph lies off the survey's, as something to take away: a constant when the places
    agree on one, a plane when they plainly do not (its offset differs by more than 5 ft across the
    site), nothing under a foot. And in words."""
    if len(o) < 40:
        return None, "not corrected: too few places agree"
    m = np.median(o[:, 2:4], 0)
    q = [np.median(o[k, 2:4], 0) for a in (0, 1) for b in (0, 1) if (k := ((o[:, 0] > OX + 4850) == a) & ((o[:, 1] > OY + 4450) == b)).sum() >= 5]
    apart = max(float(np.hypot(*(a - b))) for a in q for b in q) if q else 0.0
    if apart > 5:
        x, y = (o[:, 0] - OX - 4850) / 4850, (o[:, 1] - OY - 4450) / 4450
        A = np.stack([np.ones(len(o)), x, y], 1)
        w = np.ones(len(o))
        for _ in range(30):
            c = np.linalg.lstsq(A * w[:, None], o[:, 2:4] * w[:, None], rcond=None)[0]
            r = np.hypot(*(o[:, 2:4] - A @ c).T)
            w = 1 / np.sqrt(1 + (r / 2.0) ** 2)
        f = lambda X, Y: [c[0, i] + c[1, i] * (X - OX - 4850) / 4850 + c[2, i] * (Y - OY - 4450) / 4450 for i in (0, 1)]
        return f, f"moved {-c[0, 0]:+.1f} ft east, {-c[0, 1]:+.1f} ft north at the middle of the site, and evenly more or less across it ({-c[1, 0]:+.1f}, {-c[1, 1]:+.1f} per 4,850 ft east; {-c[2, 0]:+.1f}, {-c[2, 1]:+.1f} per 4,450 ft north)"
    if np.hypot(*m) < 1:
        return None, "not moved: under a foot off"
    return (lambda X, Y: (np.full_like(X, m[0]), np.full_like(Y, m[1]))), f"moved {-m[0]:+.1f} ft east, {-m[1]:+.1f} ft north"


def centre(o):
    """The one offset most of the places crowd about, found by narrowing down on it, and how many lie
    within 4 ft of it. Film is so unlike a photograph of today that three places in four are chance:
    those lie anywhere in the search, and the ones that are right lie together."""
    c = np.median(o[:, 2:4], 0)
    for s in (12, 8, 5, 4) + (3,) * 60:
        w = 1 / (1 + (np.hypot(*(o[:, 2:4] - c).T) / s) ** 2) ** 2
        c = (o[:, 2:4] * w[:, None]).sum(0) / w.sum()
    return c, int((np.hypot(*(o[:, 2:4] - c).T) < 4).sum())


def film_correction(o):
    """A film's own: the camera was solved from everything in the picture, trees and their shadows with it,
    and a shadow that falls the other way in the afternoon carries the trees' places with it (19 ft, in
    1993). What is flat on the ground says how far."""
    c, n = centre(o)
    said = dict(places=len(o), together=n, east_ft=round(float(c[0]), 1), north_ft=round(float(c[1]), 1))
    # (chance alone would put one in a hundred and thirty of them within 4 ft of any one offset)
    if n < 60 or n < len(o) / 12 or np.hypot(*c) < 1:
        return None, said, "not moved" + ("" if np.hypot(*c) >= 1 else ": under a foot off")
    return (lambda X, Y: (np.full_like(X, c[0]), np.full_like(Y, c[1]))), said, f"moved {-c[0]:+.1f} ft east, {-c[1]:+.1f} ft north"


# --------------------------------------------------------------------- tiles

def filled(p, land):
    """The picture where there is ground under it, and beyond that its own colours carried outward and
    out of focus: what no one sees must not cost a reader of tiles anything, nor bleed into what is seen."""
    k = cv2.dilate(land.astype("u1"), np.ones((25, 25), "u1")).astype(bool) & np.isfinite(p).all(2)
    a = np.where(k[:, :, None], np.nan_to_num(p), 0).astype("f4")
    w = k.astype("f4")
    out = a.copy()
    have = k.copy()
    s = 8
    while not have.all() and s < 4096:
        n = (max(1, W // s), max(1, H // s))
        sa, sw = cv2.resize(a, n, interpolation=cv2.INTER_AREA), cv2.resize(w, n, interpolation=cv2.INTER_AREA)
        up = cv2.resize(sa / np.maximum(sw, 1e-6)[:, :, None] * (sw > 0.02)[:, :, None], (W, H), interpolation=cv2.INTER_LINEAR)
        uw = cv2.resize((sw > 0.02).astype("f4"), (W, H), interpolation=cv2.INTER_LINEAR)
        take = ~have & (uw > 0.99)
        out[take] = up[take]
        have |= take
        s *= 2
    out[~have] = out[k].mean(0)
    return out


def tiles(p, land, finest, q):
    """The pyramid: `[(key, jpeg)]`, finest level first. A tile no ground is under is left out."""
    side = TILE << (TOP_Z - 2)
    big = np.empty((side, side, 3), "f4")
    big[:] = p.reshape(-1, 3).mean(0)
    big[side - H:, :W] = p
    g = np.zeros((side, side), "f4")
    g[side - H:, :W] = cv2.dilate(land.astype("u1"), np.ones((9, 9), "u1"))
    out = []
    for z in range(2, TOP_Z + 1):
        n = big.shape[0] // TILE
        if z >= finest:
            for y in range(n):
                for x in range(n):
                    r0 = (n - 1 - y) * TILE
                    if g[r0:r0 + TILE, x * TILE:(x + 1) * TILE].max() <= 0:
                        continue
                    t = np.clip(big[r0:r0 + TILE, x * TILE:(x + 1) * TILE] + 0.5, 0, 255).astype("u1")
                    b = io.BytesIO()
                    if np.array_equal(t[:, :, 0], t[:, :, 1]) and np.array_equal(t[:, :, 1], t[:, :, 2]):
                        Image.fromarray(t[:, :, 0]).save(b, "JPEG", quality=q, optimize=True, progressive=True)
                    else:
                        Image.fromarray(t[:, :, ::-1]).save(b, "JPEG", quality=q, optimize=True, progressive=True, subsampling="4:2:0")
                    out.append((f"{z}/{x}/{y}", b.getvalue()))
        big, g = cv2.resize(big, None, fx=0.5, fy=0.5, interpolation=cv2.INTER_AREA), cv2.resize(g, None, fx=0.5, fy=0.5, interpolation=cv2.INTER_AREA)
    return out


def bundle(entries):
    out = [b"SBPK", struct.pack("<I", len(entries))]
    for k, v in entries:
        out += [struct.pack("<I", len(k)), k.encode(), struct.pack("<I", len(v)), v]
    return b"".join(out)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--raw", required=True)
    ap.add_argument("--only", default="")
    ap.add_argument("--look", default="", help="also write each as one picture here, to look at")
    a = ap.parse_args()
    only = [s for s in a.only.split(",") if s]
    out = os.path.join(DATA, "past")
    os.makedirs(out, exist_ok=True)
    path = os.path.join(out, "past.json")
    meta = json.load(open(path)) if os.path.exists(path) else {}
    old = {p["id"]: p for p in meta.get("photographs", [])}

    land = np.isfinite(survey_ground())
    use = open_ground()
    site = photo("ortho_site")
    site[~land] = np.nan
    newest = None
    ref = functools.lru_cache(None)(frame.reference)
    for y in FILMS + NAIP:
        if only and y["id"] not in only:
            continue
        print(y["id"], y["date"])
        rec = {k: v for k, v in y.items() if k not in ("host", "scale", "lens_in", "finest", "q", "frames", "look")}
        if y in FILMS:
            p, fits = film(a.raw, y, ref, print)
            rec["frames"], rec["camera"] = y["frames"], fits
            read = lambda s, p=p: shifted(p, s)
        else:
            read = ortho(a.raw, y)
        p = read(None)
        # Each is held against another on OPEN ground: a NAIP photograph against the survey's own; film, which is too
        # unlike that (it was a winter noon), against NAIP 2022 as that was placed.
        if y in FILMS:
            if newest is None:
                n = NAIP[-1]
                r = ortho(a.raw, n)
                f, _ = correction(offsets(site, r(None), half=48, reach=14, step=64, peak=0.45, use=use))
                newest = r(f)
                newest[~land] = np.nan
            look = lambda p: offsets(newest, p, half=36, reach=20, step=24, peak=0.3, margin=0.04, use=use)
            fix, was, said = film_correction(look(p))
            reg = dict(against="NAIP 2022 as placed, on open ground, 72-pixel places", as_solved=was, done=said)
            if fix:
                p = read(fix)
                reg["as_shown"] = film_correction(look(p))[1]
            # nine in ten of the places each camera was solved from lie within this of where it sees them
            rec["within_ft"] = max(np.ceil(c["after_p90_ft"] * 2) / 2 for c in fits)
            rec["placed"] = f"laid on the lidar ground through its camera ({fits[0]['warp_places']:,} places, nine in ten within {rec['within_ft']:g} ft), then {said} by what is flat on the ground"
        else:
            look = lambda p: offsets(site, p, half=48, reach=14, step=64, peak=0.45, use=use)
            o = look(p)
            fix, said = correction(o)
            reg = dict(against="data/ortho_site.jpg on open ground, 96-pixel places", as_delivered=about(o), done=said)
            if fix:
                p = read(fix)
                o = look(p)
                reg["as_shown"] = about(o)
            rec["within_ft"] = np.ceil(np.percentile(np.hypot(o[:, 2], o[:, 3]), 90) * 2) / 2
            rec["placed"] = f"{said}; of {len(o)} places on open ground compared with the survey's photograph, nine in ten within {rec['within_ft']:g} ft"
        rec["registration"] = reg
        print("  ", reg)
        if y in FILMS:
            # a colour film band by band: its dyes have faded unevenly, and the scan has a cast
            p = p if p.ndim == 3 else p[:, :, None]
            lo, hi = np.nanpercentile(p[land], (0.5, 99.5), axis=0)
            p = np.clip((p - lo) / (hi - lo), 0, 1) * 235 + 10
            p = p if p.shape[2] == 3 else np.repeat(p, 3, 2)
            rec["tone"] = "each band's darkest and lightest half per cent of the site taken to near black and white"
        miss = land & ~np.isfinite(p).all(2)
        rec["ground_without_picture_pct"] = round(100 * float(miss.sum() / land.sum()), 2)
        p = filled(p, land)
        t = tiles(p, land, y["finest"], y["q"])
        blob = bundle(t)
        open(os.path.join(out, y["id"] + ".sbpk"), "wb").write(blob)
        rec.update(file=y["id"] + ".sbpk", tiles=len(t), bytes=len(blob), pixel_ft=2.0 * 2 ** (y["finest"] - 2))
        print(f"   {len(t)} tiles, {len(blob) / 1e6:.2f} MB; ground without a picture {rec['ground_without_picture_pct']} %")
        old[y["id"]] = rec
        if a.look:
            os.makedirs(a.look, exist_ok=True)
            cv2.imwrite(os.path.join(a.look, y["id"] + ".jpg"), np.clip(p, 0, 255).astype("u1"), [1, 88])
        meta = dict(
            what="Earlier photographs of the site, on its own lattice (EPSG:6418, US survey feet, origin 6368100, 2122800). Made by tools/past/build_past.py; the pack carries the tiles as they are.",
            tile_px=TILE, top_level=TOP_Z,
            tiles="<id>.sbpk: the pack's bundle format; key z/x/y, a tile of 256 * 2^z ft from the lattice's south-west corner, 512 pixels a side",
            photographs=[old[v["id"]] for v in FILMS + NAIP if v["id"] in old])
        json.dump(meta, open(path, "w"), indent=1)
    print(sum(p["bytes"] for p in meta["photographs"]) / 1e6, "MB in", len(meta["photographs"]))


def shifted(p, s):
    if s is None:
        return p
    X, Y = centres()
    dx, dy = s(X, Y)
    c, r = np.meshgrid(np.arange(W, dtype="f4"), np.arange(H, dtype="f4"))
    return cv2.remap(p, (c + dx / FT).astype("f4"), (r - dy / FT).astype("f4"), cv2.INTER_CUBIC, borderValue=float("nan"))


if __name__ == "__main__":
    main()
