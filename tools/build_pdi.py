#!/usr/bin/env python3
"""What is in the ground, by the laboratory: the soil results of the 2025
pre-design investigation (PDI), of EA's mine-area holes (2022-2023) and of
EPA's older ones on the northwest pile (2009, one of 2000), the test pits as they were dug, and the bottom of the waste at each hole that
says it.

    python3 tools/build_pdi.py <extraction>            # write data/pdi/*.json
    python3 tools/build_pdi.py <extraction> --check    # hold them to it again

<extraction> is the folder of CSVs read off the report's own tables, EA's two
databases and EPA's Scribe database (1938 to 2020), one row a result with the sheet and cell (or the database and
test number) it came from. It is not in the repository; what is here is
everything of it the app shows, and nothing it does not.

It writes, into data/pdi/:

  soil_metals.json        every soil sample of the PDI (tables 3-2, 4-2 and
                          5-1), of EA's mine-area holes and of EPA's older ones:
                          23 to 26 metals as the source wrote them, digit for digit,
                          with their qualifiers; a field duplicate beside its
                          sample; the levels they are read against
  ds_testpits2025.json    the 51 pits: where they are, what was found (waste,
                          native contact, boulders, paste pH, refusal)
  ds_borings2025.json     the 44 borings, with what the laboratory found
  ds_neba.json            the 16 points of the NE Borrow Area
  ds_ea_soil.json         EA's mine-area holes that have a soil metal result
  ds_nw_pile.json         the 16 older places EPA's database has a position for
  waste_by_pile.json      and the places it has none for, as ranges by pile: a
                          table, never points
  waste_bottom.json       the bottom of the waste where it is known: the 79
                          points of the June 2026 memo, and the other holes'
                          own contacts

The five ds_ files are datasets as data/datasets/ has them. One of the same
name is the same dataset, corrected and completed: V2's pack is built from
these in preference (data/datasets/ and data/lab_metals.json feed the current
app and are left as they are).

A SAMPLE'S ROW is one string, a word a metal in the order of `symbols`:
"9900" a result, "1.2U" not detected at a limit of 1.2, "3.1J+" a qualified
result, "-" not reported. The words are the source's own digits.

WHOSE GROUND. EA's databases also hold samples from residential parcels, the
Elem Indian Colony's lots, OU-4 land parcels, wetlands and the road south of
the site, some named by their parcel number, and plant and bird tissue. They
are other people's land and food and are NOT here. The rule is a list of what
may be in (EA_AREAS below), not of what may not: a location in none of the
areas listed fails the run, and the pack's --verify holds the same list again.

WHERE THE SOURCES DISAGREE, what is used is in FIXES below and is said on the
hole's own card.
"""
import collections
import csv
import json
import math
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "data", "pdi")
CRS = "EPSG:6418 (NAD83(2011) CA SP Zone 2, ftUS)"

SYMBOLS = ["Hg", "As", "Sb", "Tl", "Pb", "Cu", "Zn", "Cr", "Ni", "Co", "Cd", "Se", "Ag", "Ba", "Be", "V", "Mn", "Fe", "Al", "Ca", "Mg", "K", "Na", "Li", "Mo", "B"]

# The tables of samples, by whose they are.
SECTIONS = ("pdi", "ea", "epa")

# mg/kg. ROD and PMB as the ABP results table carries them; the third is what
# EA's database screens mine soil by, which differs from the ROD for arsenic only.
LEVELS = {
    "ROD": {"Hg": 204, "As": 6.1, "Sb": 51, "Tl": 1.3},
    "PMB": {"Hg": 58, "As": 6.1, "Sb": 0.52, "Tl": 0.47},
    "EA mine soil": {"Hg": 204, "As": 22, "Sb": 51, "Tl": 1.3},
}

# The area code inside a PDI sample's name ("SBM-WRD-SO-SB34-...").
PDI_AREAS = {
    "WRD": "Waste Rock Dam", "WWRP": "West Waste Rock Pile", "TP": "Tailings Pile", "NWRP": "North Waste Rock Pile",
    "OMB": "Old Mine Building", "NP": "Northwest Pit", "DR": "Disturbed Rock", "NEBA": "NE Borrow Area",
    "PBA1": "Potential Borrow Area 1", "PBA2": "Potential Borrow Area 2", "NWWRP": "Northwest Waste Rock Pile",
    "SWRP": "South Waste Rock Pile", "EA": "Extra area",
}

# EA's locations that may be in: what each name must look like, and the area it is. All mine ground.
EA_AREAS = [
    (r"ABWP0[12]-\d\d", "Area between the waste rock piles"),
    (r"PBA01-\d\d", "Potential Borrow Area 1"),
    (r"PBA02-\d\d", "Potential Borrow Area 2"),
    (r"NWP-\d\d", "Northwest Pit"),
    (r"NWRP-\d\d", "North Waste Rock Pile"),
    (r"NWWRP-\d\d", "Northwest Waste Rock Pile"),
    (r"SWRP-\d\d", "South Waste Rock Pile"),
    (r"WWRP-\d\d", "West Waste Rock Pile"),
    (r"DR-\d\d", "Disturbed Rock"),
    (r"TP-\d\d", "Tailings Pile"),
    (r"MW-(4[1-6]|47[IS]|48)", "Waste Rock Dam"),
    (r"MW-(49|51|52)", "Area between the waste rock piles"),
    (r"MW-(53|54)", "Disturbed Rock"),
    (r"MW-(55|56|57)", "North Waste Rock Pile"),
    (r"MW-(58|59|60)", "South Waste Rock Pile"),
    (r"MW-70", "North of the Northwest Waste Rock Pile"),
    (r"MW-74", "East side of the study area"),
    (r"MW-75", "East of the South Waste Rock Pile"),
]
# Classed as mine ground by the extraction, and on OU-4 land: one by EA's own name for it, two by where they stand.
EA_NOT_MINE = {"MW-73", "PBA02-02", "PBA02-03"}
# Two names each mean two holes (EA's, and one of 2025): EA's is said to be EA's.
EA_PREFIXED = re.compile(r"TP-\d\d$")

# EPA's older places on the northwest pile and beside the pit: these names and no others, with the year after each,
# because EA's NWP-01 of 2022 and EPA's NWP01 of 2009 are two holes. (That database's SB-7 and SB-9 are the wells of the
# 1990s, not the borings of 2025: nothing is taken from it by a name the investigation has.) Its matrix for them is
# SE, sediment, for the pit's sake; they are pile and pit material. Clear Lake's bed is SE too and is not soil: left.
EPA_PLACES = [(r"NWP\d\d(-\d)?", 2009), (r"NWR088", 2000)]
# The piles whose places have no position, and the site area each is shown on.
PILES = {"North Waste Rock Pile": "North Waste Rock Cell", "West Waste Rock Pile": "West Waste Rock Cell", "South Waste Rock Pile": "South Waste Rock Cell"}

FIXES = {
    "TP70": "also recorded 2,083 ft south, at E 6,373,549 N 2,126,888; the newest coordinate sheet, its surveyed ground and the pit's own area put it here",
    "NWWRP-01": "EA's database gives it WWRP-01's position; placed from the figure of historical borings",
    "WWRP-01": "no position in EA's database; placed from the June 2026 memo",
    "MW-48": "no position in EA's database; placed from the figure of historical borings",
    "MW-53": "no position in EA's database; placed where the well is",
}
# Two of EA's samples are down with the wrong base in its database (15 ft to 15 ft): the interval in the sample's own name is used.
EA_BASES = {"MW-75-SB-10-15_20230913": 15, "MW-75-SB-15-20_20230913": 20}
# Table 4-1's native contact where the logger's own remark says otherwise: the remark is used.
TABLE_41 = {"SB-7": 7.5, "SB-22": 22, "SB-23": 20, "SB-31": 7.5}


def die(why):
    sys.exit("build_pdi: " + why)


def fl(v):
    """A number as a number: whole where it is whole. (EA's database keeps depths in single precision.)"""
    f = round(float(v), 6)
    return int(f) if f == int(f) else f


def rows_of(folder, name):
    with open(os.path.join(folder, name), newline="", encoding="utf-8") as f:
        return list(csv.DictReader(f))


def base_points(name):
    with open(os.path.join(ROOT, "data", "datasets", name), encoding="utf-8") as f:
        return json.load(f)


def word(text, q):
    """A result as one word: the source's own digits, and its qualifier."""
    text = text.strip().replace(",", "")
    if not re.fullmatch(r"\d+(\.\d+)?|\.\d+", text) or not re.fullmatch(r"(U|J|J\+|J-|UJ|)", q):
        die(f"not a result: {text!r} {q!r}")
    return text + q


def split(w):
    """(value, qualifier, detected) of a word; None for one that says nothing."""
    m = re.fullmatch(r"(\d*\.?\d+)([UJ+-]*)", w)
    return (float(m.group(1)), m.group(2), not m.group(2).startswith("U")) if m else None


# ------------------------------------------------------------------ the samples

def intervals(samples):
    """Samples of one hole, top down, a duplicate beside what it is a duplicate of."""
    main = [s for s in samples if not s["fd"]]
    dups = [s for s in samples if s["fd"]]
    main.sort(key=lambda s: (s["top"], s["base"], s["id"]))
    out = []
    for s in main:
        iv = [s["top"], s["base"], s["id"], s["date"], " ".join(s["m"].get(k, "-") for k in SYMBOLS)]
        # (EA's says whose it is; the investigation's is named after its sample)
        d = next((d for d in dups if d["of"] == s["id"]), None)
        if d:
            dups.remove(d)
            iv.append(" ".join(d["m"].get(k, "-") for k in SYMBOLS))
        out.append(iv)
    if dups:
        die(f"a duplicate of nothing: {[d['id'] for d in dups]}")
    return out


def pdi_samples(folder):
    """Every PDI soil sample by hole. A result is taken once (two borings are printed in two tables)."""
    by = {}
    for r in rows_of(folder, "soil_results.csv"):
        if r["area_code"] not in PDI_AREAS:
            die(f"{r['sample_id']}: area {r['area_code']} is not one of the investigation's")
        if r["unit"] != "mg/kg" or r["medium"] != "soil":
            die(f"{r['sample_id']}: {r['unit']} of {r['medium']}")
        sid = re.sub(r"\s+", "", r["sample_id"])
        # the interval is the one in the sample's own name (three rows of the printed depths disagree with it,
        # and two duplicates have none), and the printed one where the name was mistyped
        top, base = r["top_in_id"] or r["top_ft"], r["base_in_id"] or r["base_ft"]
        fd = r["sample_type"] == "Field Duplicate"
        s = by.setdefault(r["loc_id"], {}).setdefault(sid, {"id": sid, "top": fl(top), "base": fl(base), "date": r["date"], "fd": fd, "of": re.sub(r"-FD$", "", sid), "m": {}, "area": PDI_AREAS[r["area_code"]]})
        w = word(r["value_text"], r["qualifier"])
        if s["m"].setdefault(r["sym"], w) != w:
            die(f"{sid} {r['sym']}: two tables print two values")
    return {k: list(v.values()) for k, v in by.items()}


def ea_area(loc):
    return next((a for pat, a in EA_AREAS if re.fullmatch(pat, loc)), None)


def ea_samples(folder):
    """EA's laboratory metals of mine-area soil by hole; and how many locations were left out."""
    by, out = {}, set()
    for r in rows_of(folder, "equis_results.csv"):
        if r["matrix"] != "SO" or r["method"] != "SFAM01.1" or r["unit"] != "mg/kg":
            continue
        loc = r["location"]
        if r["loc_class"] != "mine" or loc in EA_NOT_MINE:
            out.add(loc)
            continue
        if ea_area(loc) is None:
            die(f"EA's location {loc} is in none of the areas that may be in")
        if r["fraction"] != "T" or r["sample_type"] not in ("N", "FD") or (r["detected"] == "N") != r["qualifier"].startswith("U"):
            die(f"{r['sample_code']} {r['sym']}: {r['fraction']} {r['sample_type']} {r['detected']} {r['qualifier']}")
        s = by.setdefault(loc, {}).setdefault(r["sample_code"], {"id": r["sample_code"], "top": fl(r["top_ft"]), "base": EA_BASES.get(r["sample_code"]) or fl(r["base_ft"]), "date": r["date"][:10], "fd": r["sample_type"] == "FD", "of": r["parent_sample"], "m": {}, "area": ea_area(loc)})
        w = word(r["value"], r["qualifier"])
        if s["m"].setdefault(r["sym"], w) != w:
            die(f"{r['sample_code']} {r['sym']}: twice")
    return {k: list(v.values()) for k, v in by.items()}, out


def said(ivs):
    """What a hole's row says of its results: how many samples, the highest mercury and arsenic, what is over the ROD level."""
    most, over = {}, []
    for iv in ivs:
        for k, w in zip(SYMBOLS, iv[4].split(" ")):
            v = split(w)
            if v and v[2]:
                most[k] = max(most.get(k, 0), v[0])
    over = [k for k, l in LEVELS["ROD"].items() if most.get(k, 0) > l]
    return {
        "Intervals sampled": len(ivs),
        "Max Hg (mg/kg)": fl(most["Hg"]) if "Hg" in most else None,
        "Max As (mg/kg)": fl(most["As"]) if "As" in most else None,
        "Exceeds ROD": ", ".join(over) or "none",
    }


# ------------------------------------------------------------------- the holes

def dataset(did, name, kind, field, id_field, style, source, points, on=True):
    d = {"id": did, "name": name, "kind": kind, "idField": id_field, "depthField": field, "style": style, "source": source, "crs": CRS, "baked": True, "points": points}
    if not on:
        d["defaultOn"] = False
    return d


def no_blank(a):
    return {k: v for k, v in a.items() if v is not None and v != ""}


def pits(folder, S):
    old = {p["id"]: p for p in base_points("ds_testpits2025.json")["points"]}
    at = {r["loc_id"]: r for r in rows_of(folder, "coords_testpits.csv")}
    table = {r["loc_id"]: r for r in rows_of(folder, "table_3-1_testpits.csv")}
    if not set(old) == set(at) == set(table) == {k for k in S if k.startswith("TP")}:
        die("the pits of the tables are not the pits of the results")
    out = []
    for k in sorted(table):
        t, c, ivs = table[k], at[k], intervals(S[k])
        deep = max(float(t["refusal_ft"]), max(i[1] for i in ivs))
        boulders = [f"{a}–{a + 5} ft {round(float(t[f'boulder_{a}_{a + 5}']) * 100)} %{' ' + t[f'size_{a}_{a + 5}'] if t[f'size_{a}_{a + 5}'] not in ('-', '') else ''}" for a in (0, 5, 10, 15) if float(t[f"boulder_{a}_{a + 5}"] or 0) > 0]
        # (who said it is not what was seen)
        notes = re.sub(r"\s*\(per [A-Z][a-z]+\)", "", t["notes"]).strip()
        a = {
            "Waste area": t["area"],
            "Ground elev (ft)": fl(c["elev"]),
            "Total depth (ft)": fl(deep),
            "Waste depth (ft)": fl(t["waste_ft"]) if t["native_ft"] != "N/A" else f"at least {fl(t['waste_ft'])}: native soil not reached",
            "Native contact (ft)": fl(t["native_ft"]) if t["native_ft"] != "N/A" else "not reached",
            "Refusal or full depth (ft)": fl(t["refusal_ft"]),
            "Paste pH": t["paste_pH"],
            "Boulders by volume": " · ".join(boulders) or "none seen",
            "Largest boulders": {"S": "6–12 in", "M": "1–3 ft", "L": "over 3 ft"}.get(t["coarsest"]),
            **said(ivs),
            "Pit (ft)": f"{t['length_ft']} long, {t['width_ft']} wide",
            "Dug": t["date"],
            "Notes": notes,
            "Position": FIXES.get(k),
            "Latitude": fl(c["lat"]), "Longitude": fl(c["lon"]),
        }
        out.append({"id": k, "x": round(float(c["x"]), 2), "y": round(float(c["y"]), 2), "a": no_blank(a)})
    return dataset("testpits2025", "Test pits (2025)", "borings", "Total depth (ft)", "Test pit", {"color": "#C98B4F", "shape": "square", "size": 6, "labels": False, "stick3d": True},
                   "2025 pre-design investigation: Table 3-1 (pit characteristics), its coordinate sheet, and Tables 3-2 and 5-1 (laboratory results). tools/build_pdi.py.", out)


def borings(S):
    d = base_points("ds_borings2025.json")
    held = {k for k in S if k.startswith("SB-")}
    if not held <= {p["id"] for p in d["points"]}:
        die("results of a boring there is not")
    for p in d["points"]:
        a = p["a"]
        a.update(no_blank(said(intervals(S[p["id"]]))) if p["id"] in held else {"Intervals sampled": 0})
        if p["id"] in TABLE_41:
            a["Native contact, Table 4-1 (ft)"] = TABLE_41[p["id"]]
        # (who logged it is on the log itself)
        p["a"] = {k: v for k, v in a.items() if v is not None and k != "Logged by"}
    d["source"] += " Laboratory results: Tables 4-2 and 5-1 of the pre-design investigation, tools/build_pdi.py."
    return d


def neba(folder, S):
    out = []
    for c in rows_of(folder, "coords_NEBA.csv"):
        k = c["loc_id"]
        ivs = intervals(S[k]) if k in S else []
        a = {"Waste area": "NE Borrow Area", "Ground elev (ft)": fl(c["elev"])}
        if ivs:
            a["Total depth (ft)"] = fl(max(i[1] for i in ivs))
            a.update(no_blank(said(ivs)))
            a["Sampled"] = ivs[0][3]
        else:
            a["Notes"] = "sampled for soil health only: no metals"
        a.update({"Latitude": fl(c["lat"]), "Longitude": fl(c["lon"])})
        out.append({"id": k, "x": round(float(c["x"]), 2), "y": round(float(c["y"]), 2), "a": a})
    return dataset("neba", "NE Borrow Area (2025)", "borings", "Total depth (ft)", "Point", {"color": "#8FBF6B", "shape": "diamond", "size": 6, "labels": False, "stick3d": True},
                   "2025 pre-design investigation: the NE Borrow Area coordinate sheet and Table 5-1. tools/build_pdi.py.", out, on=False)


def ea_places(folder):
    """Where each of EA's holes is: its database's survey, except where that has none or another hole's."""
    at = {r["location"]: r for r in rows_of(folder, "equis_locations.csv")}
    wells = {p["id"]: p for p in base_points("ds_wells.json")["points"]}
    old = {p["id"]: p for p in base_points("ds_borings_hist.json")["points"]}
    memo = {r["id"]: r for r in rows_of(folder, "cmp_memo_waste_bottom.csv")}

    def place(k):
        # the wells stand where the wells' own table has them (EA's latitudes are to 4 ft, and two are exchanged)
        if k in wells:
            return wells[k]["x"], wells[k]["y"]
        if k == "NWWRP-01":
            return old["NWWRP-1-SB"]["x"], old["NWWRP-1-SB"]["y"]
        if k == "MW-48":
            return old["MW-48"]["x"], old["MW-48"]["y"]
        if k == "WWRP-01":
            return float(memo[k]["x"]), float(memo[k]["y"])
        if at[k]["x_sp"]:
            return float(at[k]["x_sp"]), float(at[k]["y_sp"])
        return None
    return place


def ea_label(loc):
    return "EA " + loc if EA_PREFIXED.match(loc) else loc


def ea_soil(folder, E):
    place, out, nowhere = ea_places(folder), [], []
    for k in sorted(E):
        ivs, xy = intervals(E[k]), place(k)
        if not xy:
            nowhere.append(k)
            continue
        a = {"Waste area": E[k][0]["area"], "Total depth (ft)": fl(max(i[1] for i in ivs)), **said(ivs), "Sampled": min(i[3] for i in ivs), "Position": FIXES.get(k)}
        out.append({"id": ea_label(k), "x": round(xy[0], 2), "y": round(xy[1], 2), "a": no_blank(a)})
    return dataset("ea_soil", "Soil — EA, mine area (2022–2023)", "borings", "Total depth (ft)", "Location", {"color": "#D98CB3", "shape": "circle", "size": 5, "labels": False, "stick3d": True},
                   "EA Engineering's sampling database (tasks TO36 and TO54/55): laboratory metals of mine-area soil, field samples only. Depth is the deepest sample's. tools/build_pdi.py.", out, on=False), nowhere


# ------------------------------------------------------------ EPA's older places

def epa_name(loc):
    """A place's name here, with its year; None for a place that is not one of these."""
    return next((f"{loc} ({y})" for pat, y in EPA_PLACES if re.fullmatch(pat, loc)), None)


def epa_solids(folder):
    """The rows of EPA's database that are a metal in a solid: not a leach test's extract, and only what may be in the app."""
    for r in rows_of(folder, "scribe_app_results.csv"):
        if r["unit"] == "mg/kg" and r["loc_class"] == "mine" and r["fraction"] == "T" and r["sym"]:
            yield r


def epa_samples(folder):
    by = {}
    for r in epa_solids(folder):
        k = epa_name(r["location"])
        if not k:
            continue
        if r["sample_type"] not in ("N", "FD") or (r["detected"] == "N") != r["qualifier"].startswith("U"):
            die(f"{r['sample_code']} {r['sym']}: {r['sample_type']} {r['detected']} {r['qualifier']}")
        top = fl(r["top_ft"])
        # (a sample off the surface with no base on record is drawn half a foot long, and its card says so)
        s = by.setdefault(k, {}).setdefault(r["sample_code"], {"id": r["sample_code"], "top": top, "base": fl(r["base_ft"] or top + 0.5), "open": not r["base_ft"], "date": r["date"][:10], "fd": r["sample_type"] == "FD", "of": r["parent_sample"], "m": {}})
        w = word(r["value"], r["qualifier"])
        if s["m"].setdefault(r["sym"], w) != w:
            die(f"{r['sample_code']} {r['sym']}: twice")
    return {k: list(v.values()) for k, v in by.items()}


def nw_pile(folder, O):
    at = {epa_name(r["location"]): r for r in rows_of(folder, "scribe_app_locations.csv")}
    out = []
    for k in sorted(O):
        ivs = intervals(O[k])
        a = {"Waste area": at[k]["loc_desc"], "Total depth (ft)": fl(max(i[1] for i in ivs)), **said(ivs), "Sampled": min(i[3] for i in ivs),
             "Basis": "dry or wet weight not stated", "Notes": "the sample's base is not on record: shown as half a foot" if any(s["open"] for s in O[k]) else None}
        out.append({"id": k, "x": round(float(at[k]["x_sp"]), 2), "y": round(float(at[k]["y_sp"]), 2), "a": no_blank(a)})
    return dataset("nw_pile", "Northwest pile — EPA (2009)", "borings", "Total depth (ft)", "Location", {"color": "#9DB4E0", "shape": "circle", "size": 5, "labels": False, "stick3d": True},
                   "EPA's Scribe database: 15 places on the northwest pile and beside the pit, December 2009, and one of November 2000 on the north pile. Dry or wet weight is not stated. Depth is the deepest sample's. tools/build_pdi.py.", out, on=False)


def by_pile(folder):
    """The places with no position, as what each pile's samples run from and to. A median counts a non-detect at its limit."""
    at = {r["location"]: r for r in rows_of(folder, "scribe_app_locations.csv")}
    got = {p: {} for p in PILES}
    seen = {p: {} for p in PILES}
    for r in epa_solids(folder):
        l = at[r["location"]]
        if l["loc_desc"] in PILES and not l["x_sp"] and r["sample_type"] == "N":
            got[l["loc_desc"]].setdefault(r["sym"], []).append((float(r["value"]), r["detected"] == "Y"))
            seen[l["loc_desc"]][r["sample_code"]] = (r["date"][:4], float(r["base_ft"] or r["top_ft"] or 0))
    out = []
    for p, area in PILES.items():
        ms = {}
        for k in SYMBOLS:
            v = sorted(got[p].get(k, []))
            if v:
                n = len(v)
                ms[k] = {"n": n, "found": sum(d for _, d in v), "min": fl(v[0][0]), "median": fl((v[(n - 1) // 2][0] + v[n // 2][0]) / 2), "max": fl(v[-1][0])}
        out.append({"pile": p, "area": area, "samples": len(seen[p]), "from": min(y for y, _ in seen[p].values()), "to": max(y for y, _ in seen[p].values()), "deepest_ft": fl(max(b for _, b in seen[p].values())), "metals": ms})
    return {"about": "Metals in the waste rock by pile, mg/kg, from EPA's Scribe database: places with no position on record, so a table and never points. `found`: how many of the `n` were detected; a non-detect is counted at its limit. Dry or wet weight is not stated.", "piles": out}


# ------------------------------------------------------- the bottom of the waste

def waste_bottom(folder, S):
    """Feet of waste below the ground wherever a hole says it. Depth, not elevation: the ground is the lidar's, and
    the memo's own ground was wrong at two holes and on another datum at a third."""
    memo = rows_of(folder, "cmp_memo_waste_bottom.csv")
    logs = {h["id"]: h for h in json.load(open(os.path.join(ROOT, "data", "borings_logs.json"), encoding="utf-8"))["holes"]}
    wells = {p["id"]: p for p in base_points("ds_wells.json")["points"]}
    at = {r["loc_id"]: r for r in rows_of(folder, "coords_testpits.csv")}
    table = {r["loc_id"]: r for r in rows_of(folder, "table_3-1_testpits.csv")}
    ea_at = ea_places(folder)
    num = lambda v: fl(v) if re.fullmatch(r"\d+(\.\d+)?", v or "") else None
    pts, have = [], set()
    for r in memo:
        k, note, x, y = r["id"], None, float(r["x"]), float(r["y"])
        if r["kind"] == "2025 pit":
            k = k.replace("TP-", "TP")
            x, y = float(at[k]["x"]), float(at[k]["y"])
            if k == "TP70":
                note = "the memo has it 2,083 ft south"
            if k == "TP62":
                note = "the memo's ground is 47 ft low here: its depth is used"
        elif r["kind"] == "2025 boring":
            k = re.sub(r"^SB-0*", "SB-", k)
            x, y = logs[k]["x"], logs[k]["y"]
        elif k == "SB-7":
            # two holes share the name: this is the well of 1988, which the memo plots at the boring of 2025
            x, y, k, note = wells[k]["x"], wells[k]["y"], "SB-7 (1988 well)", "the memo plots it at the 2025 boring of the same name, 1,671 ft away"
        elif k == "MW-30D":
            x, y, note = wells[k]["x"], wells[k]["y"], "the memo has it at MW-31D, 831 ft away"
        elif r["kind"] == "EA 2022-23":
            w = ea_at(k)
            if w and k in wells:
                x, y = w
            if EA_PREFIXED.match(k):
                k = ea_label(k)
        pts.append(no_blank({"id": k, "x": round(x, 2), "y": round(y, 2), "ft": fl(r["selected_ft"]), "from": "memo", "hole": r["kind"], "lithology_ft": num(r["lith_ft"]), "ph_ft": num(r["pH_ft"]), "mercury_ft": num(r["hg_ft"]), "arsenic_ft": num(r["as_ft"]), "note": note}))
        have.add(k)
    short = []
    for k, h in logs.items():
        if k not in have:
            pts.append({"id": k, "x": h["x"], "y": h["y"], "ft": fl(h["contacts"]["native_contact"]), "from": "log", "hole": "2025 boring", "lithology_ft": fl(h["contacts"]["native_contact"])})
    for k, t in sorted(table.items()):
        if k in have:
            continue
        p = {"id": k, "x": round(float(at[k]["x"]), 2), "y": round(float(at[k]["y"]), 2)}
        if t["native_ft"] == "N/A":
            short.append({**p, "ft": fl(t["waste_ft"]), "from": "pit", "hole": "2025 pit"})
        else:
            pts.append({**p, "ft": fl(t["native_ft"]), "from": "pit", "hole": "2025 pit", "lithology_ft": fl(t["native_ft"])})
    return {
        "about": "The bottom of the waste, feet below the ground, where a hole says it. `from`: memo = the depth selected at that point by the waste-bottom memo of 25 June 2026 (Table 5-1) from the lithology, the paste pH, mercury and arsenic, each as the memo has it; log = the native contact the logger wrote down; pit = Table 3-1's native contact. `not_reached`: pits that ended in waste, so that it goes at least that deep.",
        "crs": CRS, "points": pts, "not_reached": short,
    }


# ------------------------------------------------------------------------ all

def build(folder):
    P = pdi_samples(folder)
    E, left = ea_samples(folder)
    ea, nowhere = ea_soil(folder, E)
    P_rec = {k: intervals(v) for k, v in P.items()}
    E_rec = {ea_label(k): intervals(v) for k, v in E.items() if k not in nowhere}
    O = epa_samples(folder)
    metals = {
        "about": "Laboratory metals in soil by depth. An interval is [top, base, sample, date, results, field duplicate's results where one was taken]; results are a word a metal in the order of `symbols`: the source's own digits and qualifier (U: not detected at that limit; J, J+, J-: estimated), - where none was reported.",
        "units": "mg/kg", "symbols": SYMBOLS, "levels": LEVELS,
        "sources": {
            "pdi": "2025 pre-design investigation, Tables 3-2, 4-2 and 5-1 (final, 3 August 2026), 1 August to 18 December 2025",
            "ea": "EA Engineering's sampling database, tasks TO36 and TO54/55: method SFAM01.1, field samples of mine-area soil, March 2022 to September 2023",
            "epa": "EPA's Scribe database: the northwest pile, December 2009, and one place of November 2000; dry or wet weight not stated",
        },
        "left_out": {"unplaced": sorted(nowhere)},
        "pdi": {k: P_rec[k] for k in sorted(P_rec)}, "ea": {k: E_rec[k] for k in sorted(E_rec)}, "epa": {k: intervals(O[k]) for k in sorted(O)},
    }
    out = {
        "soil_metals.json": metals, "ds_testpits2025.json": pits(folder, P), "ds_borings2025.json": borings(P),
        "ds_neba.json": neba(folder, P), "ds_ea_soil.json": ea, "ds_nw_pile.json": nw_pile(folder, O), "waste_by_pile.json": by_pile(folder),
        "waste_bottom.json": waste_bottom(folder, P),
    }
    return out, left


def text_of(name, d):
    """JSON a person can read a line of: a line a hole, a line a point."""
    j = lambda v: json.dumps(v, ensure_ascii=False, separators=(",", ":"))
    if name == "soil_metals.json":
        parts = [f"{j(k)}:{j(v)}" for k, v in d.items() if k not in SECTIONS]
        for s in SECTIONS:
            parts.append(f"{j(s)}:{{\n" + ",\n".join(f"{j(k)}:[\n " + ",\n ".join(j(i) for i in v) + "]" for k, v in d[s].items()) + "\n}")
    else:
        lists = [k for k, v in d.items() if isinstance(v, list) and v and isinstance(v[0], dict)]
        parts = [f"{j(k)}:{j(v)}" for k, v in d.items() if k not in lists]
        parts += [f"{j(k)}:[\n" + ",\n".join(j(p) for p in d[k]) + "\n]" for k in lists]
    return "{" + ",\n".join(parts) + "}\n"


def check(folder):
    """The files against the extraction, read again by other code: every result of it is there once with its digits and
    its qualifier, and there is no result the extraction does not have; and no location that is left out is named."""
    with open(os.path.join(OUT, "soil_metals.json"), encoding="utf-8") as f:
        D = json.load(f)
    got = {}
    for sec in SECTIONS:
        for hole, ivs in D[sec].items():
            for iv in ivs:
                for dup, row in enumerate(iv[4:]):
                    ws = row.split(" ")
                    if len(ws) != len(D["symbols"]):
                        die(f"{hole} {iv[2]}: {len(ws)} words")
                    for sym, w in zip(D["symbols"], ws):
                        if w != "-":
                            got[(sec, hole, *(iv[:3] if not dup else ("duplicate of", iv[2], "")), sym)] = w
    want = {}
    for r in rows_of(folder, "soil_results.csv"):
        sid = r["sample_id"].replace(" ", "")
        plain = sid.replace("..", ".")
        m = re.search(r"-(\d+(?:\.\d+)?)\.?/(\d+(?:\.\d+)?)(?:-\w+)?$", plain)
        key = (float(m.group(1)), float(m.group(2)), sid) if r["sample_type"] == "Primary" else ("duplicate of", sid[:-3], "")
        want[("pdi", r["loc_id"], *key, r["sym"])] = r["value_text"].replace(",", "") + r["qualifier"]
    named = set()
    for r in rows_of(folder, "equis_results.csv"):
        if r["loc_class"] != "mine" or r["location"] in EA_NOT_MINE:
            named.add(r["location"])
        elif r["matrix"] == "SO" and r["method"] == "SFAM01.1" and r["unit"] == "mg/kg" and r["location"] not in D["left_out"]["unplaced"]:
            k = "EA " + r["location"] if r["location"].startswith("TP-") else r["location"]
            base = {"MW-75-SB-10-15_20230913": "15", "MW-75-SB-15-20_20230913": "20"}.get(r["sample_code"], r["base_ft"])
            key = (round(float(r["top_ft"]), 6), round(float(base), 6), r["sample_code"]) if r["sample_type"] == "N" else ("duplicate of", r["parent_sample"], "")
            want[("ea", k, *key, r["sym"])] = r["value"] + r["qualifier"]
    for r in rows_of(folder, "scribe_app_results.csv"):
        k = re.fullmatch(r"NWP\d\d(?:-\d)?|NWR088", r["location"])
        if k and r["unit"] == "mg/kg":
            top = float(r["top_ft"])
            key = (top, float(r["base_ft"]) if r["base_ft"] else 0.5, r["sample_code"]) if r["sample_type"] == "N" else ("duplicate of", r["parent_sample"], "")
            want[("epa", f"{r['location']} ({r['date'][:4]})", *key, r["sym"])] = r["value"] + r["qualifier"]
    if got != want:
        off = [(k, got.get(k), want.get(k)) for k in set(got) | set(want) if got.get(k) != want.get(k)]
        die(f"{len(off)} results are not the extraction's: {off[:5]}")
    # the ranges by pile, against the extraction's own summary of them (which counts the one place that has a position)
    piles = {p["pile"]: p for p in json.load(open(os.path.join(OUT, "waste_by_pile.json"), encoding="utf-8"))["piles"]}
    placed = [r for r in rows_of(folder, "scribe_app_results.csv") if r["location"] == "NWR088" and r["unit"] == "mg/kg"]
    for r in rows_of(folder, "scribe_waste_by_area.csv"):
        if r["desc"] in piles and r["sym"] in ("Hg", "As"):
            m, here = piles[r["desc"]]["metals"][r["sym"]], r["desc"] == "North Waste Rock Pile"
            top = max([m["max"]] + [float(x["value"]) for x in placed if here and x["sym"] == r["sym"]])
            if m["n"] + here != int(r["n"]) or m["min"] != float(r["min"]) or top != float(r["max"]):
                die(f"{r['desc']} {r['sym']}: {m} is not the extraction's {r['n']}, {r['min']} to {r['max']}")
    named |= {r["location"] for r in rows_of(folder, "scribe_location_notes.csv") if r["app"] in ("out", "hold")}
    # nothing that is left out is named in any of the files
    named = {n for n in named if len(n) >= 5}
    for f in sorted(os.listdir(OUT)):
        text = open(os.path.join(OUT, f), encoding="utf-8").read()
        hit = [n for n in named if re.search(r"(?<![\w-])" + re.escape(n) + r"(?![\w-])", text)]
        # (the unplaced hole is named to say that it is unplaced)
        if hit:
            die(f"{f} names a location that is left out")
    n = collections.Counter(k[0] for k in got)
    print(f"checked: {n['pdi']} results of the investigation, {n['ea']} of EA's and {n['epa']} of EPA's older ones, each the extraction's digits and qualifier, none missing and none more; none of the {len(named)} left-out locations is named")


def main():
    if len(sys.argv) < 2:
        die(__doc__.split("\n\n")[1].strip())
    folder = sys.argv[1]
    if "--check" not in sys.argv:
        os.makedirs(OUT, exist_ok=True)
        files, left = build(folder)
        for name, d in files.items():
            with open(os.path.join(OUT, name), "w", encoding="utf-8") as f:
                f.write(text_of(name, d))
            print(f"{name:24s} {os.path.getsize(os.path.join(OUT, name)):8d} bytes", end="  ")
            if name == "soil_metals.json":
                for s in SECTIONS:
                    print(f"{s}: {len(d[s])} holes, {sum(map(len, d[s].values()))} samples, {sum(len(i) > 5 for v in d[s].values() for i in v)} duplicates", end="; ")
                print(f"no position: {d['left_out']['unplaced']}; {len(left)} other locations with soil metals left out")
            elif "piles" in d:
                print(", ".join(f"{p['pile']} {p['samples']} samples" for p in d["piles"]))
            else:
                print(f"{len(d['points'])} points" + (f", {len(d['not_reached'])} not reached" if "not_reached" in d else ""))
    check(folder)


if __name__ == "__main__":
    main()
