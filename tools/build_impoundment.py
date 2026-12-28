#!/usr/bin/env python3
"""The Herman Impoundment's level, 2000 to now, what its logger reads, and the rain.

    python3 tools/build_impoundment.py <folder>           writes data/v2/impoundment.json
    python3 tools/build_impoundment.py <folder> --check   is what is written what the workbooks say

<folder> has the hydrogeologist's files (they are not in this repository; needs
openpyxl):

    ClearlakeStage.xlsx          its sheet HI: the level by hand, 2000 to 2015,
                                 and EA's transducer, 2016 to 2021, a day's mean
    EPA_Herman_StagePPT_*.xlsx   the logger in the impoundment, every half hour
                                 since October 2023: depth, conductance, water
                                 temperature. The latest by the date in its name
                                 is read
    30-min Tempest data.csv      the weather station, every half hour since August
                                 2025: its rain

TO BRING IT UP TO DATE put the newer export beside the older, run this and then
tools/build_gwater.py, and make the pack again.

WHAT THE LEVELS ARE

Feet NAVD88. The logger measures the depth of water over itself; its level is
that depth on 1,331.39 ft, which puts the water at the 1,336.45 ft surveyed on
17 August 2026 (the workbook does this itself: the elevation is not used from
its sheet of an older estimate, 0.22 ft higher, that ClearlakeStage.xlsx and the
earlier exports still have). The lidar's flat return of 30 January 2024 is
0.34 ft under it.

By hand, the staff's zero is 1,334.49 ft. EPA's database has the same readings
on 1,331.68 and, from December 2006, 1,331.57 ft: the old datum, 2.8 and 2.9 ft
low. With them the impoundment would have stood lower in the wet years to 2006
than it has in any year it was logged; they are not used.

WHAT IS LEFT OUT, each with its number in `left_out`

  * by hand: 1,334.29 ft, four times over: 0.20 ft under the staff's zero, the
    water at or below its foot and not a level;
  * EA's transducer from 27 May 2021, when it begins to jump by a foot a day,
    and a day that stands over a quarter of a foot off both its neighbours;
  * the logger: days with under half of their readings;
  * the logger's own rain. Over the months the weather station has run too it
    caught a quarter of what the station did: 6.6 in of 27.2, October 2025 to
    May 2026.

EA's transducer drops 1.0 ft from 14 to 17 February 2020 with nothing on record
to let the water out: what follows may be read low by as much. It is kept, and
said.
"""

import csv
import datetime as dt
import glob
import json
import os
import re
import sys

OUT = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "data", "v2", "impoundment.json")
EPOCH = dt.date(1970, 1, 1)
SURVEYED = ("2026-08-17", 1336.45)
AT_ZERO, EA_UNTIL = 1334.29, dt.date(2021, 5, 26)
BYS = ["read by hand on the staff", "EA's transducer, daily mean", "the logger, daily mean"]


def day(d):
    return (d - EPOCH).days


def num(v):
    return isinstance(v, (int, float)) and not isinstance(v, bool)


def mean(v):
    v = [x for x in v if num(x)]
    return sum(v) / len(v) if v else None


def open_(path):
    import openpyxl
    return openpyxl.load_workbook(path, read_only=True, data_only=True)


def before(folder):
    """By hand and by EA's transducer: {day: (level, which)}, and what is left out."""
    ws = open_(os.path.join(folder, "ClearlakeStage.xlsx"))["HI"]
    got, out = {}, {"at the foot of the staff": 0, "EA's transducer, jumping": 0, "EA's transducer, a day on its own": 0}
    ea = []
    for d, z, by in ws.iter_rows(min_row=2, max_col=3, values_only=True):
        if d is None:
            continue
        d = d.date()
        assert num(z) and 1300 < z < 1360 and by in ("Manual Reading", "EA Transducer"), (d, z, by)
        if by == "EA Transducer":
            if d > EA_UNTIL:
                out["EA's transducer, jumping"] += 1
            else:
                ea.append((day(d), z))
        elif abs(z - AT_ZERO) < 0.001:
            out["at the foot of the staff"] += 1
        else:
            got[day(d)] = (round(z, 2), 0)
    for k, (d, z) in enumerate(ea):
        near = [ea[j] for j in (k - 1, k + 1) if 0 <= j < len(ea) and abs(ea[j][0] - d) == 1]
        off = [z - q[1] for q in near]
        if len(off) == 2 and min(abs(o) for o in off) > 0.25 and off[0] * off[1] > 0:
            out["EA's transducer, a day on its own"] += 1
        else:
            got[d] = (round(z, 2), 1)
    return got, out


def rained(folder):
    """The weather station's rain: [day, inches], the days by Pacific standard time, whole days only."""
    days = {}
    for r in csv.DictReader(open(os.path.join(folder, "30-min Tempest data.csv"), encoding="utf-8-sig")):
        d = (dt.datetime.strptime(r["timestamp"], "%m/%d/%Y %H:%M") - dt.timedelta(hours=8)).date()
        days.setdefault(d, []).append(float(r["precip_accumulation"] or 0))
    return [[day(d), round(sum(v) / 25.4, 2)] for d, v in sorted(days.items()) if len(v) >= 24]


def logged(folder):
    """The logger, a day at a time: {day: (level, conductance, temperature)}, and where from."""
    files = [(m.group(3) + m.group(1) + m.group(2), f) for f in glob.glob(os.path.join(folder, "EPA_Herman_StagePPT_*.xlsx")) for m in [re.search(r"_(\d\d)(\d\d)(\d\d)\.xlsx$", f)] if m]
    assert files, "no EPA_Herman_StagePPT_mmddyy.xlsx"
    path = max(files)[1]
    ws = open_(path)["SBMM - Herman Impoundment"]
    by, at = {}, []
    for r in ws.iter_rows(min_row=3, max_col=16, values_only=True):
        if isinstance(r[1], dt.datetime) and num(r[7]) and num(r[15]):
            by.setdefault(r[1].date(), []).append((r[15], r[8], r[6]))
            if r[1] == dt.datetime(2026, 8, 17, 11):
                at.append(r[15])
    assert at and abs(at[0] - SURVEYED[1]) < 0.011, f"the logger is not at the surveyed level: {at}"
    out, short = {}, 0
    for d, v in sorted(by.items()):
        if len(v) < 24:
            short += 1
            continue
        c, t = mean([x[1] for x in v]), mean([x[2] for x in v])
        out[day(d)] = (round(mean([x[0] for x in v]), 2), None if c is None else round(c), None if t is None else round(t, 1))
    return out, short, os.path.basename(path)


def build(folder):
    got, left = before(folder)
    log, short, name = logged(folder)
    left["the logger, half a day or less"] = short
    for d, v in log.items():
        got[d] = (v[0], 2)
    return {
        "about": "The Herman Impoundment's level, feet NAVD88: [day since 1970-01-01, level, which of `by`]; its logger's days: [day, conductance in µS/cm, water temperature in °C]; and the weather station's rain: [day, inches]. Made by tools/build_impoundment.py, which says what is left out and why.",
        "name": "Herman Impoundment", "by": BYS, "from": ["ClearlakeStage.xlsx", name, "30-min Tempest data.csv"],
        "surveyed": {"day": SURVEYED[0], "z": SURVEYED[1]}, "left_out": left,
        "levels": [[d, *got[d]] for d in sorted(got)],
        "logger": [[d, *log[d][1:]] for d in sorted(log)],
        "rain": rained(folder),
    }


def dump(v):
    """A row a line."""
    rows = lambda k: f'"{k}":[\n' + ",\n".join(json.dumps(r, ensure_ascii=False, separators=(",", ":")) for r in v[k]) + "\n]"
    head = {k: q for k, q in v.items() if k not in ("levels", "logger", "rain")}
    return json.dumps(head, ensure_ascii=False, separators=(",", ":"))[:-1] + ",\n" + ",\n".join(rows(k) for k in ("levels", "logger", "rain")) + "}\n"


def main():
    a = [x for x in sys.argv[1:] if not x.startswith("--")]
    if len(a) != 1:
        sys.exit(__doc__)
    v = build(a[0])
    if "--check" in sys.argv:
        was = json.load(open(OUT, encoding="utf-8"))
        same = json.loads(json.dumps(v)) == was
        print("PASS" if same else "FAIL", f"{len(was['levels'])} levels, {len(was['logger'])} days of the logger, {len(was['rain'])} of rain: as the workbooks have them")
        sys.exit(not same)
    with open(OUT, "w", encoding="utf-8") as f:
        f.write(dump(v))
    n = [sum(1 for q in v["levels"] if q[2] == k) for k in range(3)]
    print(f"wrote {OUT}: {n[0]} by hand, {n[1]} by EA's transducer, {n[2]} by the logger to {EPOCH + dt.timedelta(v['levels'][-1][0])}; left out {v['left_out']}")


if __name__ == "__main__":
    main()
