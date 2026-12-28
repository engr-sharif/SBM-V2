#!/usr/bin/env python3
"""Clear Lake's level, every day since 1913, from the USGS gauge at Lakeport.

    python3 tools/build_lake.py            # fetches the record and writes data/v2/clear_lake.json
    python3 tools/build_lake.py --check    # fetches it again and holds the file to it, day for day

USGS 11450000, "Clear Lk a Lakeport CA": the daily mean gauge height, feet.
A gauge reads upwards from its zero, so the lake's elevation is the zero and
the reading together. The zero is USGS's own: 1,320.74 ft NAVD88, by a
survey-grade GNSS survey, to within 0.16 ft. It is read from the station's
record here and written beside the readings, so that the day USGS changes it
the file says so.

EPA's Scribe database carries a copy of the same readings (to December 2015)
on a zero of 1,321.04 ft: the gauge's old zero on NGVD29 (1,318.26 ft) and a
computed 2.78 ft. That copy was used before this file was. It stands 0.30 ft
over the surveyed zero, which is more than several wells by the shore stand
over the lake: read against it they are under the lake, and water seems to run
in from it. And some days of it are not the gauge's (4 May 2009 is 3.9 ft over
what the gauge has).

The lake is one level surface to within a wind's work: the gauge is at
Lakeport, 13 miles from the mine by water. A strong wind stands the water up
at the lee shore, for hours, by tenths of a foot; a daily mean has little of
that left in it.

The file keeps the readings in hundredths of a foot over the zero, a number a
day from the first (null where USGS has none), with the day from which they
are provisional: USGS may still revise those.

Run it again to bring the record up to date, then `tools/build_gwater.py`.
"""
import datetime, json, os, sys, urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(os.path.dirname(HERE), "data", "v2", "clear_lake.json")
SITE = "11450000"
BASE = "https://waterservices.usgs.gov/nwis"


def rdb(url):
    """The rows of a USGS tab-delimited answer, as dictionaries."""
    with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "python"}), timeout=120) as r:
        lines = [l for l in r.read().decode("utf-8").splitlines() if l and not l.startswith("#")]
    head = lines[0].split("\t")
    return [dict(zip(head, l.split("\t"))) for l in lines[2:]]


def record(today):
    site = rdb(f"{BASE}/site/?format=rdb&sites={SITE}&siteOutput=expanded")[0]
    if site["alt_datum_cd"] != "NAVD88":
        raise SystemExit(f"the gauge's zero is on {site['alt_datum_cd']}, not NAVD88: its levels are not the wells'")
    rows = rdb(f"{BASE}/dv/?format=rdb&sites={SITE}&parameterCd=00065&statCd=00003&startDT=1900-01-01&endDT={today}")
    col = next(k for k in rows[0] if k.endswith("_00065_00003"))
    got = {}
    for r in rows:
        v = r[col].strip()
        try:
            got[datetime.date.fromisoformat(r["datetime"])] = (round(float(v) * 100), r[col + "_cd"])
        except ValueError:
            pass    # a day with a word for a reading ("Eqp", "Ice") has none
    first, last = min(got), max(got)
    days = [first + datetime.timedelta(days=k) for k in range((last - first).days + 1)]
    held = [d for d in days if d in got and "P" in got[d][1].split(":")]
    return {
        "about": "Clear Lake's daily mean level from the USGS gauge at Lakeport. Made by tools/build_lake.py.",
        "station": f"USGS {SITE}", "name": "Clear Lake at Lakeport", "of": f"https://waterdata.usgs.gov/monitoring-location/USGS-{SITE}/",
        "zero": float(site["alt_va"]), "zero_within": float(site["alt_acy_va"]), "datum": "NAVD88", "zero_by": "USGS GNSS survey",
        "read": today, "first": first.isoformat(), "last": last.isoformat(),
        "provisional_from": held[0].isoformat() if held else None,
        "estimated": [d.isoformat() for d in days if d in got and "e" in got[d][1].split(":")],
        "h": [got[d][0] if d in got else None for d in days],
    }


def main():
    today = datetime.date.today().isoformat()
    new = record(today)
    n = sum(v is not None for v in new["h"])
    if "--check" in sys.argv:
        old = json.load(open(OUT, encoding="utf-8"))
        # USGS may revise what is provisional; what it has approved, the station and its zero are to be the same
        sure = (datetime.date.fromisoformat(old["provisional_from"] or old["last"]) - datetime.date.fromisoformat(old["first"])).days
        off = [k for k in ("station", "zero", "datum", "first") if old[k] != new[k]] + [i for i, v in enumerate(old["h"][:sure]) if v != new["h"][i]]
        print(f"{OUT}: {sure:,} approved days held to USGS as it is today: " + ("all the same" if not off else f"{len(off)} differ, first {off[:5]}"))
        sys.exit(bool(off))
    with open(OUT, "w", encoding="utf-8") as f:
        json.dump(new, f, separators=(",", ":"), ensure_ascii=False)
        f.write("\n")
    print(f"{OUT}: {n:,} days, {new['first']} to {new['last']}, provisional from {new['provisional_from']}, zero {new['zero']} ft NAVD88 ± {new['zero_within']}; {os.path.getsize(OUT):,} bytes")


if __name__ == "__main__":
    main()
