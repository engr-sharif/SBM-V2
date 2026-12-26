# The site's earlier photographs

`data/past/` holds aerial photographs of the site from 1958 on, laid on the
survey's own lattice and cut into tiles; the pack carries them as they are
(`v2/crates/sbmm-pack/src/past.rs`) and the app shows them on the ground.
`data/past/past.json` is the record: for each its date, source, address,
licence, resolution, how it was laid and how far off it lay.

```
python3 -m venv /path/outside/repo/venv
/path/outside/repo/venv/bin/pip install numpy scipy pillow tifffile imagecodecs pyproj opencv-python-headless rasterio
/path/outside/repo/venv/bin/python tools/past/fetch_past.py --raw /path/outside/repo/raw
/path/outside/repo/venv/bin/python tools/past/build_past.py --raw /path/outside/repo/raw
```

`--only past1958,past2005` does some of them; a frame's camera, once
solved, is kept in the raw folder (`camera_*.json`): delete it to solve it afresh.

## What was used, and what was not

| | what | from |
|---|---|---|
| 1958 | USDA survey of Lake County, 1:20,000, frame 9V-51 | UCSB Library's scans of the film |
| 1987, 1993, 1998 | National Aerial Photography Program (USGS), 1:40,000 | the same |
| 2005, 2009 | NAIP, 1 m | California Department of Fish and Wildlife's image service |
| 2012 – 2022, every other year | NAIP, 1 m, from 2016 60 cm | the cloud-optimised originals on Planetary Computer |

All are works of the United States government. Left out: flights of 1972 and
1983 in the same library, flown by a private company, whose rights are not
known to be open; NAIP 2010 (a year after 2009) and 2024 (four months after the
survey's own photograph). The USDA's own image server and the USGS
single-frame archive could not be read from here (one closes the connection,
the other wants an account).

## How each is laid

- **NAIP** is a map already. It is read once, from its own pixels, onto the
  canvas; then its place is measured against the survey's photograph by
  correlation at places on OPEN ground (no tree nor its shadow: those lie
  differently in every photograph), and what is measured is taken away: a
  constant where the places agree on one, a plane across the site where they
  plainly do not (2005).
- **Film** is not a map. The camera of each frame is solved from some hundreds
  of places found in it and in NAIP 2022, with the lidar's elevations
  (`frame.py`), the film's own smooth warp after it, and every pixel is looked
  up through that camera from its own ground. A camera solved from trees and
  their shadows is carried off by them where the sun stood elsewhere (19 ft in
  1993, an afternoon), so its place is then measured on open ground against
  NAIP 2022 as that was placed, and what is found is taken away.

The elevation is the survey's of 2024. Where ground has been moved since, a film
picture is off by the height moved times its distance from under the camera over
the flying height: 30 ft of fill at the edge of the 1958 frame is about 9 ft.

## Has the ground changed between two lidar surveys?

`ground_change.py` compares the site's lidar (January 2024) with the public one
of 29 December 2015 – 14 February 2016 (USGS 3DEP, CA_LakeCounty_C16, 1 m). The
older one stands 0.18 ft lower on the paved roads; with that taken off the two agree there to
0.16 ft (one standard deviation, robust; 95 % within 0.47 ft), on grass to 0.29.

What is over 1.0 ft, clear of trees, water and steep slopes, is of three kinds:

- the brush of the south leg, 2 ft "lower" over about 9 acres: the older survey
  took the brush for the ground (the photograph of 2018 shows it burned, and the later public
  survey of autumn 2023 has the ground where the site's has it);
- water, reeds and the lake's edge: the impoundment stood 1.1 ft higher in 2024,
  the ponds up to 2 ft;
- small steep heaps under the trees of the waste piles, up to 5 ft "higher": the
  older survey's filter took their tops off. The photographs of 2014 to 2022
  show the trees over them standing undisturbed.

One place looks like work: the levee at E 6,372,613 N 2,130,954, about 0.1 acre.
A layer of these differences would show the errors of a survey and call them
change, so none is shipped.
