#!/usr/bin/env python3
"""Has the ground changed between two lidar surveys? The public one flown between 29 December 2015 and
14 February 2016 (USGS 3DEP, project CA_LakeCounty_C16, 1-m bare earth) against the site's own of
January 2024.

It measures and prints; it makes nothing for the pack. What it found is in README.md: outside water,
almost all of what differs is the older survey having read brush for ground, or its filter having taken
the tops off small steep heaps under trees. That is a difference of surveys and not of ground, so no
layer of it is shipped.

    python tools/past/ground_change.py --raw DIR
"""
import argparse
import base64

import rasterio
from pyproj import Transformer
from scipy import ndimage as nd

from pastlib import *


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--raw", required=True)
    raw = ap.parse_args().raw
    z, b = dem("dem_site")
    h, w = z.shape
    # the older survey at the newer one's nodes
    s = 64
    cx, cy = np.meshgrid(b["x0"] + np.arange(0, w + s, s) * FT, b["y0"] + (h - 1 - np.arange(0, h + s, s)) * FT)
    e, n = Transformer.from_crs(6418, 26910, always_xy=True).transform(cx, cy)
    cc, rr = np.meshgrid(np.arange(w, dtype="f4") / s, np.arange(h, dtype="f4") / s)
    E, N = (cv2.remap((g - g.mean()).astype("f4"), cc, rr, cv2.INTER_LINEAR).astype("f8") + g.mean() for g in (e, n))
    old = np.full((h, w), np.nan)
    for t in ("x52y432", "x53y432"):
        with rasterio.open(os.path.join(raw, "lidar", f"C16_{t}.tif")) as q:
            a = q.read(1).astype("f4")
            a[a < -1000] = np.nan
            v = cv2.remap(a, (E - q.transform.c - 0.5).astype("f4"), (q.transform.f - N - 0.5).astype("f4"), cv2.INTER_LINEAR, borderValue=float("nan"))
        old = np.where(np.isfinite(old), old, v)
    d = z - old * US_FT

    cover, j = cv2.imread(os.path.join(DATA, "cover.png"))[:, :, ::-1].astype(int), box_of("cover")
    of = {c["key"]: np.all(cover == np.array(c["rgb"]), 2) & np.isfinite(d) for c in j["classes"]}
    spread = lambda v: 1.4826 * np.median(np.abs(v - np.median(v)))
    off = np.median(d[of["paved"]])
    d -= off
    print(f"offset on paved roads {off:+.2f} ft, taken off")
    slope = np.degrees(np.arctan(np.hypot(*np.gradient(cv2.GaussianBlur(np.nan_to_num(z, nan=np.nanmean(z)).astype("f4"), (0, 0), 1.5), FT))))
    t = json.load(open(os.path.join(DATA, "trees_site.json")))
    col = lambda k, f: np.frombuffer(base64.b64decode(t["cols"][k]), f).astype("f8")
    tree = np.zeros((h, w), "u1")
    for x, y, r in zip(t["x0"] + col("x", "<u2") * t["q_xy"], t["y0"] + col("y", "<u2") * t["q_xy"], col("r", "u1") * t["q_r"]):
        cv2.circle(tree, (int((x - b["x0"]) / FT), int(h - 1 - (y - b["y0"]) / FT)), int(np.ceil(r / FT + 2)), 1, -1)
    clear = (tree == 0) & ~of["water"] & ~of["roof"] & np.isfinite(d)
    print("cover, clear of trees: spread (1.4826 x median deviation), 95th percentile of the size, ft")
    for k in ("paved", "gravel", "waste", "grass", "bare"):
        v = d[of[k] & clear]
        print(f"  {k:7} {spread(v):.2f}  {np.percentile(np.abs(v), 95):.2f}")
    print(f"  open water: up {np.median(d[of['water']]):.2f} ft")
    m = nd.median_filter(np.nan_to_num(d), 5)
    k = nd.binary_opening((np.abs(m) > 1.0) & clear & (slope < 30), np.ones((3, 3)))
    lab, c = nd.label(k)
    area = nd.sum(k, lab, range(1, c + 1)) * FT * FT
    vol = nd.sum(m, lab, range(1, c + 1)) * FT * FT / 27
    mid = nd.center_of_mass(k, lab, range(1, c + 1))
    print(f"over 1.0 ft, clear of trees and water, under 30 degrees: {c} patches, {(area > 800).sum()} over 800 sq ft; the largest:")
    for i in np.argsort(-np.abs(vol))[:24]:
        r, q = mid[i]
        print(f"  E {b['x0'] + q * FT:,.0f} N {b['y0'] + (h - 1 - r) * FT:,.0f}: {area[i]:,.0f} sq ft, {vol[i]:+,.0f} yd3")


if __name__ == "__main__":
    main()
