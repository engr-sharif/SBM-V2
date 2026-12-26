"""An aerial film frame, laid on the ground.

A frame as it was exposed is not a map: a hill leans outward from the point under the camera, by its
height over the flying height times its distance from that point — on this site up to 90 ft in a
1:20,000 frame. So the camera is put back where it was. The frame is matched, place by place, with the
public photograph of the same country whose ground coordinates and elevation are known (NAIP 2022 at
4 ft and the public elevation, both in `data/world`), and the six numbers of the camera's position and
attitude are solved from those places (collinearity, robust least squares). Every pixel of the canvas is
then looked up in the frame through that camera from its own ground elevation: the survey's own grid
where the survey has ground.

The elevation is today's. Where the ground has been moved since the frame was taken a picture is off by
the height moved times (distance from under the camera / flying height): 30 ft of fill is 3 to 9 ft.
"""
import cv2
import numpy as np
from scipy.optimize import least_squares

from pastlib import *

IN_PX = 600.0  # the scans' pixels to an inch of film


def reference():
    """The country's public photograph as one picture: (grey, west, north, feet a pixel)."""
    d = os.path.join(DATA, "world")
    j = json.load(open(os.path.join(d, "world.json")))["near"]
    n, t = j["tiles_per_side"], j["tile_px"]
    m = np.zeros((n * t, n * t), "f4")
    for k in j["tiles"]:
        m[(n - 1 - k["ty"]) * t:(n - k["ty"]) * t, k["tx"] * t:(k["tx"] + 1) * t] = grey(cv2.imread(os.path.join(d, k["file"])))
    return m, j["x0"], j["y0"] + n * t * j["image_res"], float(j["image_res"])


def turn(w, p, k):
    a, b, c = np.cos([w, p, k])
    s, t, u = np.sin([w, p, k])
    return np.array([[b * c, -b * u, t], [s * t * c + a * u, -s * t * u + a * c, -s * b], [-a * t * c + s * u, a * t * u + s * c, a * b]])


class Camera:
    """x, y, z of the lens (feet), three turns (radians); then what film and glass do to a perfect
    picture: stretched along and askew (parts in 1), bent outward with the cube of the distance from the
    middle (pixels at 2000). And the focal length in the frame's pixels."""

    def __init__(self, v, f, mid):
        self.v, self.f, self.mid = np.asarray(v, "f8"), f, mid
        self.bend = None  # what a camera cannot explain: the film's own warp (`warp_of`), pixels

    def terms(self, u, v):
        """The cubic's ten terms at a place in the frame (parts of the frame from its middle)."""
        x, y = (u - self.mid[0]) / self.mid[0], (v - self.mid[1]) / self.mid[1]
        return np.stack([np.ones_like(x), x, y, x * x, x * y, y * y, x * x * x, x * x * y, x * y * y, y * y * y], -1)

    def see(self, X, Y, Z):
        """Where a place falls in the frame: (column, row)."""
        R = turn(*self.v[3:6]).T
        d = [X - self.v[0], Y - self.v[1], Z - self.v[2]]
        a, b, c = (R[i, 0] * d[0] + R[i, 1] * d[1] + R[i, 2] * d[2] for i in range(3))
        a, b = -self.f * a / c, self.f * b / c
        s, k, q = self.v[6:9]
        g = q * (a * a + b * b) / 8e9
        u, v = self.mid[0] + a * (1 + s + g) + b * k, self.mid[1] + b * (1 - s + g)
        if self.bend is not None:
            t = self.terms(u, v)
            u, v = u + t @ self.bend[0], v + t @ self.bend[1]
        return u, v


def first_guess(g, ref, scale, look=(0.5, 0.5, 0.62)):
    """The frame found in the country's photograph as a flat picture turned and scaled: (likeness,
    x, y of its middle, turn, feet a pixel). `look`: the part of the frame looked for — its middle and its
    side, in parts of the frame — where the whole of it reaches past the country the reference has."""
    m, west, north, res = ref
    coarse = 24.0
    k = res / coarse
    a = cv2.resize(m, None, fx=k, fy=k, interpolation=cv2.INTER_AREA)
    ea, _ = even(a, 0.8, 10)
    h, w = g.shape
    best = None
    ft = scale / 12.0 / IN_PX * 1.0  # feet a pixel of the frame
    for s in np.linspace(0.92, 1.08, 9):
        for deg in np.arange(-10, 10.1, 1.0):
            q = ft * s / coarse
            n = int(min(h, w) * look[2] * q)
            M = np.array([[np.cos(np.radians(deg)), np.sin(np.radians(deg))], [-np.sin(np.radians(deg)), np.cos(np.radians(deg))]]) / q
            mid = np.array([w * look[0], h * look[1]])
            A = np.hstack([M, (mid - M @ np.array([n, n]) / 2)[:, None]])
            t = cv2.warpAffine(cv2.GaussianBlur(g, (0, 0), 0.5 / q), A, (n, n), flags=cv2.INTER_LINEAR | cv2.WARP_INVERSE_MAP)
            t, _ = even(t, 0.8, 10)
            r = cv2.matchTemplate(ea, t, cv2.TM_CCOEFF_NORMED)
            _, pk, _, (c, y) = cv2.minMaxLoc(r)
            if best is None or pk > best[0]:
                o = np.linalg.inv(M) @ (np.array([w, h]) / 2 - mid)
                best = (pk, west + (c + n / 2 + o[0]) * coarse, north - (y + n / 2 + o[1]) * coarse, deg, ft * s)
    return best


def match(g, cam, ref, half, reach, step, ft, box=None, peak=0.4, margin=0.05, use=None):
    """The frame, laid flat through the camera as it now stands, against the reference: the ground places
    and where in the frame each was found."""
    m, west, north, res = ref
    x0, y0, x1, y1 = box
    n, k = int((x1 - x0) / res), int((y1 - y0) / res)
    X, Y = np.meshgrid(x0 + (np.arange(n) + 0.5) * res, y1 - (np.arange(k) + 0.5) * res)
    Z = country_ground(X, Y).astype("f8")
    u, v = cam.see(X, Y, Z)
    s = max(res / ft, 1.0)
    im = cv2.GaussianBlur(g, (0, 0), 0.42 * s) if s > 1.2 else g
    a = cv2.remap(im, u.astype("f4"), v.astype("f4"), cv2.INTER_LINEAR, borderValue=0).astype("f4")
    a[(u < 250) | (v < 250) | (u > g.shape[1] - 250) | (v > g.shape[0] - 250)] = np.nan
    c0, r0 = int((x0 - west) / res), int((north - y1) / res)
    b = m[r0:r0 + k, c0:c0 + n].copy()
    ea, oka = even(b)
    eb, okb = even(a)
    out = []
    for r in range(half + reach, k - half - reach, step):
        for c in range(half + reach, n - half - reach, step):
            q = shift_at(ea, eb, oka, okb, r, c, half, reach)
            if q and q[2] > peak and q[3] > margin:
                # the ground place at (r, c) is seen in the frame where the canvas place (dx, dy) away is
                x, y = X[r, c], Y[r, c]
                xx, yy = x + q[0] * res, y + q[1] * res
                uu, vv = cam.see(xx, yy, float(country_ground(xx, yy)[0, 0]))
                out.append((x, y, Z[r, c], uu, vv, q[2]))
    return np.array(out).reshape(-1, 6)


def solve(p, cam, loose):
    """The camera that sees those places where they were found. `loose`: the pixels a place may be off
    by before it starts to count for less."""
    def e(v):
        u, w = Camera(v, cam.f, cam.mid).see(p[:, 0], p[:, 1], p[:, 2])
        return np.concatenate([u - p[:, 3], w - p[:, 4]])
    s = np.array([100, 100, 100, 1e-2, 1e-2, 1e-2, 1e-3, 1e-3, 3])
    r = least_squares(e, cam.v, x_scale=s, loss="soft_l1", f_scale=loose, max_nfev=400)
    out = Camera(r.x, cam.f, cam.mid)
    q = e(r.x).reshape(2, -1)
    return out, np.hypot(*q)


def warp_of(p, cam):
    """The warp of the film (or of its scan) over the places found: a smooth cubic across the frame, by
    robust least squares, of how far each was found from where the camera sees it."""
    u, v = cam.see(p[:, 0], p[:, 1], p[:, 2])
    A = cam.terms(u, v)
    e = np.stack([p[:, 3] - u, p[:, 4] - v], 1)
    w = np.ones(len(p))
    for _ in range(40):
        c = np.linalg.lstsq(A * w[:, None], e * w[:, None], rcond=None)[0]
        q = np.hypot(*(e - A @ c).T)
        w = 1 / np.sqrt(1 + (q / 1.0) ** 2)
    return c.T


def place(g, scale, inches, ref, say=print, look=(0.5, 0.5, 0.62)):
    """Find the camera of a frame: its scan `g` (grey), its nominal scale, its lens."""
    pk, x, y, deg, ft = first_guess(g, ref, scale, look)
    say(f"  found at E {x:.0f} N {y:.0f}, turned {deg:.0f} deg, {ft:.2f} ft a pixel (match {pk:.2f})")
    f = inches * IN_PX
    ground = float(np.nanmedian(country_ground(np.linspace(x - 5000, x + 5000, 40)[None], np.full((1, 40), y))))
    cam = Camera([x, y, ground + f * ft, 0, 0, np.radians(-deg), 0, 0, 0], f, (g.shape[1] / 2, g.shape[0] / 2))
    span = 0.5 * max(g.shape) * ft
    box = [x - span, y - span, x + span, y + span]
    m, west, north, res = ref
    box = [max(box[0], west), max(box[1], north - m.shape[0] * res), min(box[2], west + m.shape[1] * res), min(box[3], north)]
    box = [round(b / res) * res + (west % res if i % 2 == 0 else north % res) for i, b in enumerate(box)]
    site = [OX - 1200, OY - 800, OX + W * FT + 1200, TOP + 800]
    # the whole frame, then the site and what is about it: it is there the picture has to lie right
    for half, reach, step, loose, peak, where in ((90, 90, 90, 20, 0.30, box), (60, 40, 110, 8, 0.35, box), (40, 16, 90, 3, 0.4, box), (40, 12, 36, 2, 0.4, site)):
        where = [max(where[0], box[0]), max(where[1], box[1]), min(where[2], box[2]), min(where[3], box[3])]
        where = [box[0] + round((where[0] - box[0]) / res) * res, box[1] + round((where[1] - box[1]) / res) * res, box[0] + round((where[2] - box[0]) / res) * res, box[1] + round((where[3] - box[1]) / res) * res]
        p = match(g, cam, ref, half, reach, step, ft, where, peak)
        if len(p) < 12:
            say(f"  only {len(p)} places")
            continue
        for _ in range(3):
            cam, r = solve(p, cam, loose)
            keep = r < max(4 * np.median(r), 2.0)
            p = p[keep]
        cam, r = solve(p, cam, loose)
        say(f"  {len(p)} places, off by {np.median(r) * ft:.1f} ft in the middle, {np.percentile(r, 90) * ft:.1f} at the ninth tenth; camera {np.round(cam.v[:3])} {np.round(np.degrees(cam.v[3:6]), 2)} film {np.round(cam.v[6:8] * 1e3, 2)} glass {cam.v[8]:.1f}")
    said = dict(places=len(p), median_ft=round(float(np.median(r) * ft), 1), p90_ft=round(float(np.percentile(r, 90) * ft), 1))
    # the warp, from places over the site and a mile about it, found afresh with it in and out again
    wide = [max(site[0] - 4000, box[0]), max(site[1] - 4000, box[1]), min(site[2] + 4000, box[2]), min(site[3] + 4000, box[3])]
    wide = [box[i % 2] + round((v - box[i % 2]) / res) * res for i, v in enumerate(wide)]
    p = match(g, cam, ref, 60, 16, 50, ft, wide, 0.35)
    cam.bend = warp_of(p, cam)
    u, v = cam.see(p[:, 0], p[:, 1], p[:, 2])
    q = np.hypot(u - p[:, 3], v - p[:, 4])
    bent = np.hypot(*(cam.terms(u, v) @ cam.bend.T).T)
    said.update(warp_places=len(p), warp_ft=round(float(np.percentile(bent, 90) * ft), 1), after_median_ft=round(float(np.median(q) * ft), 1), after_p90_ft=round(float(np.percentile(q, 90) * ft), 1))
    say(f"  the film's own warp, up to {said['warp_ft']} ft, taken out: {len(p)} places off by {said['after_median_ft']} ft in the middle, {said['after_p90_ft']} at the ninth tenth")
    return cam, ft, said


def lay(im, cam):
    """The frame on the canvas, through the camera, each pixel from its own ground. The frame's margin is
    left out: the camera's marks, the data strip and the numbers written on it are not the ground."""
    X, Y = centres()
    z = survey_ground()
    z = np.where(np.isfinite(z), z, country_ground(X, Y))
    u, v = cam.see(X, Y, z)
    out = cv2.remap(im, u.astype("f4"), v.astype("f4"), cv2.INTER_CUBIC, borderValue=0).astype("f4")
    h, w = im.shape[:2]
    m = 0.04 * w
    edge = (u < m) | (v < m) | (u > w - m) | (v > h - m)
    for a, b in ((w / 2, 0), (w / 2, h), (0, h / 2), (w, h / 2)):
        edge |= np.hypot(u - a, v - b) < 0.085 * w
    out[edge] = np.nan
    return out
