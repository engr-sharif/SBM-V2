#!/usr/bin/env python3
"""The groundwater record of the site, tidied into one source for V2.

    python3 tools/build_gwater.py <extraction folder>           # writes data/v2/
    python3 tools/build_gwater.py <extraction folder> --check   # every number of data/v2 against the extraction

The extraction folder holds one CSV a table, read cell by cell from the EA
databases (TO36, TO54/55), EPA's Scribe database (to January 2020) and the PDI
report's workbooks. They are not in this repository; what is taken from them is:

    water_levels_all.csv            every gauging reading, 1999 to 2026
    cmp_well_datum.csv              each well's casing elevation in each source, and the lidar at it
    table_8-1_well_construction.csv the seven wells of 2025
    equis_results.csv               the laboratory and field results (matrices WG and WS)
    water_results.csv               the PDI's own water results (Tables 6-3 and 8-3)
    equis_action_levels.csv         the levels the databases carry by name
    scribe_app_results.csv          Scribe's results on the mine: its wells (WG) and the waters standing and running on it (WS)
    scribe_app_water_levels.csv     the staff gauge of the Northwest Pit
    scribe_app_locations.csv        where Scribe's stations are
    scribe_hg_level.csv             the seasons of dissolved mercury, as first worked out: what --check holds this to

and, from this repository,

    data/datasets/ds_wells.json     where the wells are
    data/v2/clear_lake.json         Clear Lake's level every day, from USGS (tools/build_lake.py): run that first
    data/v2/impoundment.json        the impoundment's level, by hand and logged (tools/build_impoundment.py): and that

It writes four files:

    data/v2/gwater.json     the wells and every level read in them, by round; the waters whose level was read, and when
    data/v2/gwchem.json     the water results, a row each, and the ion balance of each round that has every major ion
    data/v2/ds_wells.json   the wells dataset as the current app has it, with the corrections below: V2's pack
                            is built from it in place of data/datasets/ds_wells.json
    data/v2/ds_water_samples.json   where the waters standing and running on the mine were sampled, a dataset of its own

WHAT IS CHANGED, AND WHY (each is said on the well's own card)

  * Nineteen wells of 1999 to 2001 were tabulated on NGVD29: casing and ground
    are raised to EA's surveyed casing elevation (2.79 to 2.81 ft).
  * MW-03's ground was never tabulated (it was read off a terrain model) and
    would stand over its corrected casing: the lidar's is used.
  * PZ-42's screen is 18 to 33 ft below the top of its casing (its development
    log and Table 8-1), not 31 to 46 ft below ground.
  * MW-76 had no construction: Table 8-1's.
  * MW-30D stands 12 ft from where it was tabulated: at Scribe's position, whose
    ground fits its own better.

THE NORTHWEST PIT'S STAFF reads upwards from its zero: a level is the zero and
the reading together. (EA's database takes the reading away; Scribe adds it.) No
survey of the zero is on record. Read so, the pit's water stands within 0.1 ft of
Clear Lake at 8 of its 12 readings, over a range of three feet and more: the two
are taken to be one water, and the zero to be NAVD88.

THE IMPOUNDMENT is its hydrologist's own record (tools/build_impoundment.py): the
same readings by hand as the databases have, on the staff's zero in NAVD88 and
not on the old datum's, 2.8 to 2.9 ft lower, which both of them hold.

CLEAR LAKE is USGS's own record on USGS's own surveyed zero. Scribe's copy of
it, used before, ends in 2015, stands 0.30 ft higher and has days that are not
the gauge's: none of it is taken.

WHAT IS LEFT OUT

  * remarks on readings (they name people and property owners); a remark that
    says "dry" is kept as that;
  * EA's own elevations of the two staff gauges, and Scribe's of the impoundment's, for the reasons above;
  * in Scribe: two places held back until EPA agrees to them, pore water of the
    lake bed, Clear Lake's own stations, three old mine wells and the stations
    with no position that are not one of the site's waters; results under two
    names nothing else goes by ("Hydrogen Trioxide", "Ammonium Salt");
  * the blanks and standards, the rain gauge, and field notes of colour, odour
    and bubbles; the laboratories' own checks were never in the extraction.
"""
import collections, csv, datetime, json, math, os, re, statistics, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
OUT = os.path.join(ROOT, "data", "v2")
EPOCH = datetime.date(1970, 1, 1)

fl = lambda v: float(v) if v not in ("", None) and re.match(r"^-?[\d.]+(e-?\d+)?$", str(v)) else None
day = lambda s: (datetime.date.fromisoformat(s[:10]) - EPOCH).days
iso = lambda d: (EPOCH + datetime.timedelta(days=d)).isoformat()

# the staff gauges in EA's levels: not read there (their sign is wrong)
GAUGES = {"PIT POLE": "Herman Impoundment", "NW STAFF": "Northwest Pit", "NW Pit": "Northwest Pit"}
# and as they are read here, with the lake's: the water each is of, and what is said of it
WATERS = {
    "NW STAFF": ("Northwest Pit", "staff gauge", "staff gauge, its zero not surveyed: it stands within 0.1 ft of Clear Lake at 8 of 12 readings"),
}
LAKE, HIGH = "Clear Lake (USGS 11450000)", "PIT POLE"
# the lake's days that go with the wells: from the year they were first gauged
LAKE_FROM = datetime.date(1999, 1, 1)


def lake():
    """Clear Lake with the wells: its level each day since they were first gauged, from USGS."""
    q = json.load(open(os.path.join(OUT, "clear_lake.json"), encoding="utf-8"))
    first, zero = day(q["first"]), q["zero"]
    return {"name": "Clear Lake", "by": q["station"], "note": f"USGS gauge at Lakeport, daily mean · its zero {zero:,.2f} ft NAVD88 by GNSS survey, ±{q['zero_within']:.2f} ft",
            "levels": [[first + k, round(zero + h / 100, 2)] for k, h in enumerate(q["h"]) if h is not None and first + k >= day(LAKE_FROM.isoformat())]}


def impoundment():
    """The impoundment's level, by hand and logged (tools/build_impoundment.py): [day, elevation, which of `bys`]."""
    q = json.load(open(os.path.join(OUT, "impoundment.json"), encoding="utf-8"))
    return {"name": q["name"], "by": q["by"][-1], "bys": q["by"], "note": "by hand to 2015, EA's transducer 2016 to 2021 (it dropped a foot in February 2020 with nothing to explain it), and a logger since October 2023 set to the surveyed level of 17 August 2026", "levels": q["levels"]}


# a round is every reading of days no more than four apart, over no more than three weeks
GAP_DAYS, ROUND_DAYS = 4, 21

# ------------------------------------------------------------------ the wells

TOC, GROUND, DEPTH = "TOC elev (ft NAVD88)", "Ground elev (ft NAVD88)", "Total depth (ft)"
STOP, SBOT, ETOP, EBOT = "Screen top (ft bgs)", "Screen bottom (ft bgs)", "Screen elev top (ft)", "Screen elev bottom (ft)"


def wells(rows, repo):
    """The dataset with its corrections: (dataset, wells for gwater.json)."""
    d = json.load(open(os.path.join(repo, "data", "datasets", "ds_wells.json"), encoding="utf-8"))
    datum = {r["well"]: r for r in rows("cmp_well_datum.csv")}
    built = {r["well"].replace("PZ 45", "PZ-45"): r for r in rows("table_8-1_well_construction.csv")}
    out = []
    for p in d["points"]:
        a, notes = p["a"], []
        q = datum[p["id"]]
        ref, toc = fl(q["equis_ref"]), a.get(TOC)
        up = ref - toc if ref is not None and toc is not None and ref - toc > 1 else 0.0
        if up:
            a[TOC] = ref
            a[GROUND] = round(a[GROUND] + up, 2)
            notes.append(f"casing and ground corrected from NGVD29: +{up:.2f} ft")
        if toc is not None and a[GROUND] > a[TOC]:
            a[GROUND] = fl(q["lidar"])
            notes = [n.replace("casing and ground corrected", "casing corrected") for n in notes] + ["ground is the lidar's: it was not surveyed at this well"]
        if p["id"] == "MW-30D":
            at = next(r for r in rows("scribe_app_locations.csv") if r["location"] == "MW-30D")
            notes.append(f"moved {math.hypot(fl(at['x_sp']) - p['x'], fl(at['y_sp']) - p['y']):.0f} ft to EPA's Scribe position, whose ground fits its own better")
            p["x"], p["y"] = fl(at["x_sp"]), fl(at["y_sp"])
        if toc is None:
            notes.append("top of casing not surveyed: depths to water have no elevation")
        b = built.get(p["id"])
        if p["id"] in ("PZ-42", "MW-76"):
            up_ = a[TOC] - a[GROUND]
            t, f = (fl(v) for v in b["screen_btoc"].split("–"))
            a[STOP], a[SBOT] = round(t - up_, 2), round(f - up_, 2)
            a[DEPTH] = round(fl(b["depth_btoc"]) - up_, 2)
            a["Casing diameter (in)"] = fl(b["casing_in"])
            a["Casing stickup (ft)"] = round(up_, 2)
            notes.append(f"screen {t:g} to {f:g} ft below the top of casing (development log and Table 8-1)" if p["id"] == "PZ-42" else f"screen {t:g} to {f:g} ft below the top of casing (Table 8-1)")
        if a.get(STOP) is not None and a.get(SBOT) is not None:
            a[ETOP], a[EBOT] = round(a[GROUND] - a[STOP], 2), round(a[GROUND] - a[SBOT], 2)
        if notes:
            a["Note"] = "; ".join(notes)
        # the order of a card's rows: as the dataset has them, the note last
        out.append({k: v for k, v in {
            "id": p["id"], "x": p["x"], "y": p["y"], "toc": a.get(TOC), "ground": a.get(GROUND),
            "depth": a.get(DEPTH), "top": a.get(STOP), "bot": a.get(SBOT), "casing_in": a.get("Casing diameter (in)"),
            "unit": a.get("Lithology at screen"), "installed": a.get("Installed"), "up": round(up, 2) or None, "notes": notes or None,
        }.items() if v is not None})
    d["source"] = d["source"].rstrip(".") + ". Elevations of 19 wells corrected from NGVD29 to EA's surveyed casing elevations; PZ-42 and MW-76 screens from Table 8-1 of the PDI report."
    return d, out


# ------------------------------------------------------------------ the levels

SOURCES = ["EA database TO36", "EA database TO54/55", "PDI Table 8-4"]
SRC = {"TO36": 0, "TO5455": 1, "Table 8-4": 2}


def levels(rows, ws):
    """Each well's readings in date order: day, depth to water, elevation, dry, source."""
    at = {w["id"]: w for w in ws}
    by = collections.defaultdict(dict)
    for r in rows("water_levels_all.csv"):
        if r["well"] in GAUGES:
            continue
        k = (day(r["date"]), r["dtw"], r["dry"])
        got = by[r["well"]].get(k)
        # the same reading entered twice, once without its elevation, is one reading
        if got and not (fl(got["elev"]) is None and fl(r["elev"]) is not None):
            continue
        by[r["well"]][k] = r
    for w in ws:
        rs = sorted(by.get(w["id"], {}).values(), key=lambda r: (r["date"], SRC[r["src"]]))
        # …and a second entry of the same day that only lacks the elevation is not another
        full = {(r["date"], r["dtw"]) for r in rs if fl(r["elev"]) is not None}
        rs = [r for r in rs if fl(r["elev"]) is not None or r["dry"] == "True" or (r["date"], r["dtw"]) not in full]
        w["levels"] = []
        for r in rs:
            z, d = fl(r["elev"]), fl(r["dtw"])
            # what it was measured from: the casing's top as the reading has it (Table 8-4's of a corrected well is its elevation plus its depth)
            mp = round(z + d, 3) if z is not None and d is not None else fl(r["ref"])
            own = mp is not None and w.get("toc") is not None and abs(mp - w["toc"]) > 0.021
            w["levels"].append([day(r["date"]), d, z, 1 if r["dry"] == "True" else 0, SRC[r["src"]]] + ([mp] if own else []))
    unknown = set(by) - set(at)
    assert not unknown, f"readings of wells the dataset has not: {sorted(unknown)}"


def waters(rows):
    """The levels of the site's open waters that were read, by gauge: [day, elevation], in date order."""
    out = {g: {"name": n, "by": by, "note": note, "levels": [], "dry": 0} for g, (n, by, note) in WATERS.items()}
    at = {r["location"]: r for r in rows("scribe_app_locations.csv")}
    for r in rows("scribe_app_water_levels.csv"):
        if r["well"] in (LAKE, HIGH):
            continue
        w = out[r["well"]]
        if r["dry"] == "True":
            w["dry"] += 1
        else:
            w["levels"].append([day(r["date"]), fl(r["elev"])])
    # (the pit's gauge is a place in it: its water is a pool at the bottom, not the outline drawn of it)
    out["NW STAFF"]["at"] = [fl(at["Northwest Pit"]["x_sp"]), fl(at["Northwest Pit"]["y_sp"])]
    for w in out.values():
        w["levels"].sort()
        if not w["dry"]:
            del w["dry"]
    return [impoundment(), *out.values(), lake()]


def rounds(ws):
    """The days readings were taken on, gathered into rounds; in each, the last reading of each well."""
    days = sorted({l[0] for w in ws for l in w["levels"]})
    ev = []
    for d in days:
        if ev and d - ev[-1][1] <= GAP_DAYS and d - ev[-1][0] <= ROUND_DAYS:
            ev[-1][1] = d
        else:
            ev.append([d, d])
    return ev


# ------------------------------------------------------------------ the water results

# what the two sources call the same thing, and the unit each is kept in
NAMES = {
    "Alkalinity, total (as CaCO3)": "Alkalinity, total (as CaCO3)", "Alkalinity, Total (as CaCO3)": "Alkalinity, total (as CaCO3)",
    "Alkalinity, Bicarbonate (as Caco3)": "Alkalinity, bicarbonate (as CaCO3)", "Alkalinity, Bicarbonate (as CaCO3)": "Alkalinity, bicarbonate (as CaCO3)",
    "Alkalinity, Carbonate (as Caco3)": "Alkalinity, carbonate (as CaCO3)", "Alkalinity, Carbonate (as CaCO3)": "Alkalinity, carbonate (as CaCO3)",
    "Alkalinity, Hydroxide (as Caco3)": "Alkalinity, hydroxide (as CaCO3)", "Alkalinity, Hydroxide (as CaCO3)": "Alkalinity, hydroxide (as CaCO3)",
    "Nitrogen (ammonia as N)": "Ammonia (as N)", "Ammonia as N": "Ammonia (as N)", "Nitrate + Nitrite as N": "Nitrate + nitrite (as N)",
    "Total Dissolved Solids": "Total dissolved solids", "Total Suspended Solids": "Total suspended solids", "Total Organic Carbon": "Total organic carbon",
    "HARDNESS (Total)": "Hardness", "Dissolved Oxygen": "Dissolved oxygen", "Dissolved Oxygen (%)": "Dissolved oxygen, saturation",
    "Specific Conductance": "Specific conductance", "Oxidation Reduction Potential": "Oxidation-reduction potential", "Oxidation-Reduction Potential": "Oxidation-reduction potential",
    "Oxygen Ratio Delta 18O of Water": "δ18O of water", "Deuterium Ratio Delta 2H of Water": "δ2H of water",
    "Oxygen Ratio Delta 18O of Solids/Liquids": "δ18O of sulfate", "Oxygen Ratio Delta 18O of Sulfate": "δ18O of sulfate",
    "Sulfur Ratio Delta 34S of Solids/Liquids": "δ34S of sulfate", "Sulfur Ratio Delta 34S of Sulfate": "δ34S of sulfate",
}
NAMES.update({
    "Nitrogen, Nitrate (as N)": "Nitrate (as N)", "Nitrogen, Nitrite (as N)": "Nitrite (as N)", "Phosphorus, Total Orthophosphate (as P)": "Orthophosphate (as P)",
    "Sulfide ion": "Sulfide", "Silicon Dioxide": "Silica", "Iron II": "Iron(II)", "Tritium (Hydrogen-3)": "Tritium", "Methyl mercury": "Methylmercury", "Dissolved Organic Carbon": "Dissolved organic carbon",
})
UNITS = {"ug/l": "µg/L", "µg/l": "µg/L", "mg/l": "mg/L", "su": "pH units", "ph units": "pH units", "deg c": "°C", "ºc": "°C", "us/cm": "µS/cm", "µs/cm": "µS/cm", "ntu": "NTU", "fnu": "FNU", "mv": "mV"}
NOT_NUMBERS = {"Odor", "Bubbles", "Initial Water Color"}
MAJOR = ["Calcium", "Magnesium", "Sodium", "Potassium", "Alkalinity, total (as CaCO3)", "Alkalinity, bicarbonate (as CaCO3)", "Alkalinity, carbonate (as CaCO3)", "Sulfate", "Chloride", "Fluoride"]
FIELD = {"pH", "Temperature", "Specific conductance", "Dissolved oxygen", "Dissolved oxygen, saturation", "Oxidation-reduction potential", "Turbidity"}
# the surface waters sampled: which of the site's water bodies each is
# (Scribe's stations: those of the site's own waters by the water, the rest by their own names)
SCRIBE_SURFACE = {**{k: "Herman Impoundment" for k in ("HI", "HI-Mid-D", "HI-Mid-S", "HINW", "Herman Impoundment", "Herman Impoundment1", "Herman Pit", "Herman Pit 1", "Herman Pit 2", "NE-HP", "V-HP", "P2", "P3", "P4", "P5")},
                  "Northwest Pit": "Northwest Pit", "FP": "Frog Pond", "FP-D": "Frog Pond", "FP-S": "Frog Pond", "Green Pond": "Green Pond", "SBM-GP": "Green Pond", "MW-4": "Runoff at MW-04"}
# three whose State Plane pair is the row above's in the database: placed by the latitude and longitude beside it
BY_LATLON = {"HIPR-12": (39.0039, -122.666603), "HIPR-13": (39.001913, -122.664926), "HIPR-14": (39.002162, -122.664895)}
# what a station is, where its own name does not say
STATION = {"GPI": "Green Pond, inflow", "GPO": "Green Pond, outflow at the lake", "TP": "Terminal Pond discharge", "HINE": "runoff into the impoundment", "NWWR": "runoff, Northwest Waste Rock Pile", "TA": "runoff, Tailings Pile",
           "WRD1": "runoff, Waste Rock Dam", "WRD2": "runoff, Waste Rock Dam", "WRD3": "runoff, Waste Rock Dam", "WRD4": "runoff, Waste Rock Dam", "Runoff at MW-04": "runoff, Waste Rock Dam", "Acid drainage pond": "north of the impoundment"}
PUMPS = {"Peristaltic": "peristaltic pump", "ded-Bladder": "bladder pump", "port-Bladder": "bladder pump", "Bladder": "bladder pump", "Monsoon": "submersible pump", "Grundfos": "submersible pump", "Bailer": "bailer", "Bail": "bailer"}
SURFACE = {"HI": "Herman Impoundment", "HI USGS": "Herman Impoundment", "HI-North-01": "Herman Impoundment", "HI-North-02": "Herman Impoundment", "Herman Impoundment": "Herman Impoundment",
           "Clear Lake": "Clear Lake", "Clear Lake USGS": "Clear Lake", "NW Pit-01": "Northwest Pit", "NW Pit-02": "Northwest Pit", "SW-001": "Northwest Pit", "SW-002": "Frog Pond", "AMD Pond": "Acid drainage pond"}
OTHER = {"Borehole-01": "Borehole 01 (open hole)"}
# how a sample was taken, from the station name the database gives it
def method_of(location, task, code):
    if re.search(r" F[AU]\d$", location):
        return "filter test"
    if location.endswith("(PDB)"):
        return "diffusion bag"
    if location.endswith("(P)"):
        return "purge"
    return "at installation" if task.endswith("MW Install") else "low flow"


def group_of(name, sym):
    if name in FIELD:
        return "Field readings"
    if name.startswith("δ"):
        return "Isotopes"
    if name in MAJOR:
        return "Major ions"
    if sym or name in ("Iron(II)", "Methylmercury"):
        return "Metals"
    if name in ("Silica", "Silicon", "Nitrate (as N)", "Nitrite (as N)", "Orthophosphate (as P)", "Sulfide", "Sulfur", "Tritium", "Dissolved organic carbon", "Bromide", "Ammonia (as N)", "Nitrate + nitrite (as N)", "Alkalinity, hydroxide (as CaCO3)", "Total dissolved solids", "Total suspended solids", "Total organic carbon", "Hardness"):
        return "Other chemistry"
    return "Organics"


def chem_rows(rows, ids):
    """Every water result taken, as (site, station, day, code, kind, method, source, name, sym, unit, fraction, value, nondetect, qualifier, split)."""
    for r in rows("equis_results.csv"):
        if r["matrix"] not in ("WG", "WS") or r["app_id"].startswith("TS-") or r["analyte"] in NOT_NUMBERS or r["loc_class"] not in ("mine", "wetlands"):
            continue
        site = r["app_id"] if r["app_id"] in ids else SURFACE.get(r["app_id"]) or OTHER.get(r["app_id"])
        if site is None:
            yield ("skip", r["app_id"], r["loc_class"])
            continue
        sym = r["sym"]
        name = NAMES.get(r["analyte"], r["analyte"])
        unit = UNITS.get(r["unit"].lower(), r["unit"])
        # a U, the laboratory's or the validator's, is a non-detect; its limit is what is said of it
        nd = r["detected"] == "N" or r["qualifier"] == "U"
        lim = next((v for v in (fl(r["value"]) if nd else None, fl(r["rl"]), fl(r["mdl"])) if v is not None), None)
        v = lim if nd else fl(r["value"])
        surface = site not in ids and site not in OTHER.values()
        how = "grab" if surface else method_of(r["location"], r["task"], r["sample_code"])
        yield ("row", site, r["app_id"], day(r["date"]), r["sample_code"], "FD" if r["sample_type"] == "FD" else "N", how, 0 if r["db"] == "TO36" else 1, name, sym, unit, "D" if r["fraction"] == "D" else "T", v, nd, r["qualifier"], "_EPA" in r["sample_code"], (r["db"], r["test_id"], r["cas_rn"]))
    for r in rows("water_results.csv"):
        site = r["loc_id"] if r["loc_id"] in ids else SURFACE[r["loc_id"]]
        nd = r["detected"] == "N"
        yield ("row", site, r["loc_id"], day(r["date"]), r["sample_id"], "FD" if r["sample_type"] == "Field Duplicate" else "N", "grab" if site not in ids else "pumping test" if r["loc_id"].startswith("PW-") else "low flow", 2,
               NAMES.get(r["analyte"], r["analyte"]), r["sym"], UNITS.get(r["unit"].lower(), r["unit"]), "D" if r["fraction"] == "Dissolved" else "T", fl(r["value"]), nd, r["qualifier"], False, (r["src_file"], r["src_sheet"], r["src_cell"]))
    placed = {r["location"] for r in rows("scribe_app_locations.csv") if r["x_sp"]}
    for r in rows("scribe_app_results.csv"):
        if r["matrix"] not in ("WG", "WS") or r["loc_class"] != "mine":
            continue
        surface = r["matrix"] == "WS"
        site = SCRIBE_SURFACE.get(r["location"], r["location"] if r["location"] in placed and r["app_id"] not in ids else None) if surface else r["app_id"] if r["app_id"] in ids else None
        if site is None or r["analyte"] in ("Hydrogen Trioxide", "Ammonium Salt"):
            yield ("skip", "Scribe", r["location"] if site is None else r["analyte"])
            continue
        name = NAMES.get(r["analyte"], r["analyte"])
        nd = r["detected"] == "N" or r["qualifier"].startswith("U")
        v = next((v for v in (fl(r["value"]), fl(r["rl"]) if nd else None, fl(r["mdl"]) if nd else None) if v is not None), None)
        unit, v = kept_in(name, r["sym"], r["unit"], v)
        how = "grab" if surface else PUMPS.get(r["sample_method"], "way of sampling not recorded")
        yield ("row", site, r["location"] if surface else site, day(r["date"]), r["sample_code"], "FD" if r["sample_type"] == "FD" else "N", how, 3, name, r["sym"], unit, "D" if r["fraction"] == "D" else "T", v, nd, r["qualifier"], False, ("SCRIBE", r["test_id"], r["cas_rn"]))


def kept_in(name, sym, unit, v):
    """A Scribe result in the unit the analyte is kept in: metals and the major cations in µg/L, the rest in mg/L."""
    u = unit.lower()
    if name == "Tritium":
        return "TU", v  # (entered as NTU, which is a turbidity's)
    if u == "per ml":
        return "‰", v
    if u == "mmhos/cm":
        return "µS/cm", v and round(v * 1000, 9)
    if u in ("mg/l", "ug/l", "ng/l"):
        to = "ng/L" if name == "Methylmercury" else "µg/L" if sym or name == "Iron(II)" else "mg/L"
        k = {"mg/l": 1e6, "ug/l": 1e3, "ng/l": 1}[u] / {"mg/L": 1e6, "µg/L": 1e3, "ng/L": 1}[to]
        return to, v if v is None or k == 1 else float(f"{v * k:.10g}")
    return UNITS.get(u, unit), v


CHEM_SOURCES = ["EA database TO36", "EA database TO54/55", "PDI Tables 6-3 and 8-3", "EPA Scribe database"]
# an equivalent weight, mg a milliequivalent
EQ = {"Calcium": 20.04, "Magnesium": 12.15, "Sodium": 22.99, "Potassium": 39.10, "Aluminum": 8.99, "Iron": 27.92, "Manganese": 27.47, "Ammonia (as N)": 14.01,
      "Alkalinity, total (as CaCO3)": 50.04, "Sulfate": 48.03, "Chloride": 35.45}


def chemistry(rows, ws):
    ids = {w["id"] for w in ws}
    analytes, samples, out, skipped = {}, {}, [], collections.Counter()
    order = {"Major ions": 0, "Metals": 1, "Other chemistry": 2, "Field readings": 3, "Isotopes": 4, "Organics": 5}
    raw = []
    for r in chem_rows(rows, ids):
        if r[0] == "skip":
            skipped[r[1:]] += 1
            continue
        if r[12] is None:
            skipped["a row with neither a value nor a limit"] += 1
            continue
        raw.append(r[1:])
    for site, station, d, code, kind, how, src, name, sym, unit, frac, v, nd, q, split, key in raw:
        analytes.setdefault((name, sym, unit), 0)
        analytes[(name, sym, unit)] += 1
    # a turbidity in FNU and one in NTU are two instruments' readings: kept as two
    names = sorted(analytes, key=lambda k: (order[group_of(k[0], k[1])], MAJOR.index(k[0]) if k[0] in MAJOR else 99, 0 if k[1] == "Hg" else 1 if k[1] == "As" else 2, k[0], k[2]))
    ai = {k: i for i, k in enumerate(names)}
    # a sample is a station, a day, how it was taken and whether it is a duplicate: its bottles are its results
    for site, station, d, code, kind, how, src, *_ in raw:
        samples.setdefault((site, d, how, kind, station, src), set()).add(code)
    keys = sorted(samples, key=lambda k: (k[0], k[1], k[3] == "FD", k[2], k[4]))
    si = {k: i for i, k in enumerate(keys)}
    for site, station, d, code, kind, how, src, name, sym, unit, frac, v, nd, q, split, key in raw:
        out.append([si[(site, d, how, kind, station, src)], ai[(name, sym, unit)], 1 if frac == "D" else 0, v, q, 1 if nd else 0, 1 if split else 0])
    out.sort(key=lambda r: (r[0], r[1], r[2], r[6]))
    lev = {}
    for r in rows("equis_action_levels.csv"):
        if r["level"] in ("SBMM_Aq", "EPA_MCL_MAY2024") and fl(r["value"]) is not None and r["unit"].lower() in ("ug/l", "mg/l"):
            nm, unit = NAMES.get(r["analyte"], r["analyte"]), UNITS[r["unit"].lower()]
            for (n, s, u), i in ai.items():
                if (s and s == r["sym"]) or n == nm:
                    if u in ("µg/L", "mg/L"):
                        k = {("µg/L", "µg/L"): 1, ("mg/L", "mg/L"): 1, ("mg/L", "µg/L"): 1000, ("µg/L", "mg/L"): 0.001}[(unit, u)]
                        lev.setdefault("site" if r["level"] == "SBMM_Aq" else "mcl", {})[str(i)] = round(fl(r["value"]) * k, 9)
    chem = {
        "about": "Water results of the mine site: groundwater at its wells and the waters standing on it. A row of `results` is [sample, analyte, dissolved, value, qualifier, non-detect, split]: a non-detect's value is its limit; a split was run by EPA's own laboratory beside the contract laboratory; a result qualified R was rejected at validation and is not a value.",
        "sources": CHEM_SOURCES,
        "levels": {"site": {"name": "SBMM water screening level", "of": "SBMM_Aq, EA database TO36", "at": lev["site"]}, "mcl": {"name": "EPA MCL", "of": "EPA maximum contaminant levels, May 2024", "at": lev["mcl"]}},
        "analytes": [{k: v for k, v in {"name": n, "sym": s, "unit": u, "group": group_of(n, s)}.items() if v} for n, s, u in names],
        "samples": [{k: v for k, v in {"site": k[0], "day": k[1], "how": k[2], "dup": k[3] == "FD", "station": k[4] if k[4] != k[0] else None, "src": k[5], "codes": sorted(samples[k])}.items() if v is not None and v is not False} for k in keys],
        "results": out,
    }
    chem["ions"] = ions(chem)
    return chem, skipped, raw


def ions(chem):
    """Each round of a site that has every major ion: milliequivalents a litre, and how the two sides balance.
    The routine sample first (low flow, then a grab, then a purge), the dissolved metal before the total; days no more than ten apart are a round."""
    A = chem["analytes"]
    ix = {a["name"]: i for i, a in enumerate(A) if a["unit"] in ("µg/L", "mg/L", "pH units")}
    rank = {"low flow": 0, "grab": 0, "pumping test": 0, "peristaltic pump": 0, "bladder pump": 0, "submersible pump": 0, "bailer": 0, "way of sampling not recorded": 0, "purge": 1, "diffusion bag": 2, "filter test": 3, "at installation": 4}
    by = collections.defaultdict(list)
    for r in chem["results"]:
        by[r[0]].append(r)
    sites = collections.defaultdict(list)
    for i, s in enumerate(chem["samples"]):
        if not s.get("dup"):
            # (the two stations of a body of water are two waters)
            sites[(s["site"], s.get("station", s["site"]), s["src"])].append(i)
    out = []
    for (site, station, src), ss in sorted(sites.items()):
        ev = []
        for i in sorted(ss, key=lambda i: chem["samples"][i]["day"]):
            d = chem["samples"][i]["day"]
            if ev and d - ev[-1]["last"] <= 10:
                ev[-1]["s"].append(i)
                ev[-1]["last"] = d
            else:
                ev.append({"day": d, "last": d, "s": [i]})
        # (a balance is of one water: the samples taken one way, the most routine way that has every major ion)
        ways = [dict(e, s=[i for i in e["s"] if chem["samples"][i]["how"] == how], how=how, of=n) for n, e in enumerate(ev) for how in sorted({chem["samples"][i]["how"] for i in e["s"]}, key=rank.get)]
        done = set()
        for e in ways:
            if e["of"] in done:
                continue

            def get(name, fr=(1, 0)):
                a = ix.get(name)
                for f in fr:
                    c = [(rank[chem["samples"][i]["how"]], r[6], n, r) for n, i in enumerate(e["s"]) for r in by[i] if r[1] == a and r[2] == f and r[4] != "R"]
                    if c:
                        r = min(c, key=lambda t: t[:3])[3]
                        v = 0.0 if r[5] else r[3]
                        return v / 1000 if A[a]["unit"] == "µg/L" else v
                return None
            m = {n: get(n) for n in ("Calcium", "Magnesium", "Sodium", "Potassium")}
            alk, so4, cl = get("Alkalinity, total (as CaCO3)", (0, 1)), get("Sulfate", (0, 1)), get("Chloride", (0, 1))
            if any(v is None for v in m.values()) or None in (alk, so4, cl):
                continue
            q = {n: v / EQ[n] for n, v in m.items()}
            other = sum((get(n) or 0) / EQ[n] for n in ("Aluminum", "Iron", "Manganese")) + (get("Ammonia (as N)", (0, 1)) or 0) / EQ["Ammonia (as N)"]
            ph = get("pH", (0,))
            other += 1000 * 10 ** -ph if ph else 0
            an = {"HCO3": alk / EQ["Alkalinity, total (as CaCO3)"], "SO4": so4 / EQ["Sulfate"], "Cl": cl / EQ["Chloride"]}
            cat, ani = sum(q.values()) + other, sum(an.values())
            if cat + ani <= 0:
                continue
            done.add(e["of"])
            r4 = lambda v: float(f"{v:.4g}")
            tds = get("Total dissolved solids", (0, 1))
            out.append({k: v for k, v in {"site": site, "station": station if station != site else None, "day": e["day"], "how": e["how"], "src": src,
                        "ca": r4(q["Calcium"]), "mg": r4(q["Magnesium"]), "na": r4(q["Sodium"]), "k": r4(q["Potassium"]), "other": r4(other), "hco3": r4(an["HCO3"]), "so4": r4(an["SO4"]), "cl": r4(an["Cl"]),
                        "ph": ph, "tds": tds, "balance": round(100 * (cat - ani) / (cat + ani), 1)}.items() if v is not None})
    return out


# ------------------------------------------------------------------ where the waters were sampled

def stations(rows, chem, repo):
    """The waters on the mine, a point each: where, what, how often, and the most mercury found in it."""
    A = json.load(open(os.path.join(repo, "data", "affine.json"), encoding="utf-8"))
    det = A["lon"][0] * A["lat"][1] - A["lon"][1] * A["lat"][0]
    def plane(lat, lon):
        a, b = lon - A["lon"][2], lat - A["lat"][2]
        return [round((a * A["lat"][1] - b * A["lon"][1]) / det, 1), round((b * A["lon"][0] - a * A["lat"][0]) / det, 1)]
    at = {r["location"]: [fl(r["x_sp"]), fl(r["y_sp"])] for r in rows("scribe_app_locations.csv") if r["x_sp"]}
    at.update({k: plane(*v) for k, v in BY_LATLON.items()})
    names = {v: k for k, v in reversed(SCRIBE_SURFACE.items()) if k in at}
    names.update({"Herman Impoundment": "HI", "Green Pond": "Green Pond", "Frog Pond": "FP"})
    hg = [i for i, a in enumerate(chem["analytes"]) if a["name"] == "Mercury"]
    most, days = {}, collections.defaultdict(set)
    for r in chem["results"]:
        s = chem["samples"][r[0]]
        days[s["site"]].add(s["day"])
        if r[1] in hg and not r[5] and r[4] != "R":
            k = (s["site"], r[2])
            most[k] = max(most.get(k, 0), r[3])
    pts, away = [], []
    for site in sorted({s["site"] for s in chem["samples"] if s["how"] == "grab"}):
        xy = at.get(names.get(site, site))
        if xy is None or site == "Clear Lake":
            away.append(site)
            continue
        what = STATION.get(site) or ("runoff into the impoundment" if site.startswith("HIPR") else "standing water")
        # (a water that is drawn as an outline too has that name there: its point has its station's code before it)
        code = {"Herman Impoundment": "HI", "Northwest Pit": "NWP", "Frog Pond": "FP", "Green Pond": "GP"}.get(site)
        pts.append({"id": f"{code} · {site}" if code else site, "x": xy[0], "y": xy[1], "a": {k: v for k, v in {
            "What": what, "Days sampled": len(days[site]), "First sample": iso(min(days[site])), "Last sample": iso(max(days[site])),
            "Highest total mercury (µg/L)": most.get((site, 0)), "Highest dissolved mercury (µg/L)": most.get((site, 1)),
            "Note": "placed by its latitude and longitude: its State Plane pair in the database is another station's" if site in BY_LATLON else None}.items() if v is not None}})
    return {"id": "water_samples", "name": "Surface water samples", "kind": "generic", "defaultOn": False, "style": {"color": "#4FA3F7", "shape": "diamond", "size": 6, "labels": False}, "idField": "Station",
            "source": "The waters standing and running on the mine, where they were sampled: EPA's Scribe database (1976 to January 2020) and EA's databases (2020 to 2023). Stations of one water are one point. Clear Lake's own stations are not here.",
            "points": pts, "crs": "EPSG:6418 (NAD83(2011) CA SP Zone 2, ftUS)", "baked": True}, away


# ------------------------------------------------------------------ writing and checking

def build(folder):
    rows = lambda n: csv.DictReader(open(os.path.join(folder, n), encoding="utf-8"))
    data, ws = wells(rows, ROOT)
    levels(rows, ws)
    ev = rounds(ws)
    chem, skipped, _ = chemistry(rows, ws)
    gw = {
        "about": "The site's wells and every water level read in them, 1999 to 2026. Elevations are feet NAVD88; depths of a screen and of a well are feet below ground; a reading is [day since 1970-01-01, depth to water below the top of casing, elevation of the water, dry, source] and, where it was measured from a point other than the casing's top as it now is, that point's elevation. An elevation is null where the casing was not surveyed or the well was dry. `up` is what a well's casing was raised by, from NGVD29. `waters` are the open waters whose level was read: [day, elevation]; a staff gauge's is its zero and the reading together.",
        "sources": SOURCES,
        "waters": waters(rows),
        "rounds": ev,
        "wells": ws,
    }
    places, away = stations(rows, chem, ROOT)
    skipped["with no point: " + ", ".join(away)] = len(away)
    return data, gw, chem, places, skipped


def dump(path, v):
    """JSON with a line an item of each list of the top level: small, and a difference can be read."""
    enc = lambda o: json.dumps(o, ensure_ascii=False, separators=(",", ":"))
    out = []
    for k, x in v.items():
        if isinstance(x, list) and x and isinstance(x[0], (dict, list)):
            out.append(f"{enc(k)}:[\n" + ",\n".join(enc(i) for i in x) + "\n]")
        else:
            out.append(f"{enc(k)}:{enc(x)}")
    with open(path, "w", encoding="utf-8") as f:
        f.write("{\n" + ",\n".join(out) + "\n}\n")


def main():
    folder = sys.argv[1]
    if "--check" in sys.argv:
        return check(folder)
    data, gw, chem, places, skipped = build(folder)
    os.makedirs(OUT, exist_ok=True)
    dump(os.path.join(OUT, "ds_wells.json"), data)
    dump(os.path.join(OUT, "gwater.json"), gw)
    dump(os.path.join(OUT, "gwchem.json"), chem)
    dump(os.path.join(OUT, "ds_water_samples.json"), places)
    n = [l for w in gw["wells"] for l in w["levels"]]
    print(f"{len(gw['wells'])} wells, {len(n)} readings ({sum(l[2] is not None for l in n)} with an elevation, {sum(l[3] for l in n)} dry), {len(gw['rounds'])} rounds; waters {[(g['name'], len(g['levels'])) for g in gw['waters']]}; {len(places['points'])} stations")
    print(f"{len(chem['samples'])} samples, {len(chem['results'])} results of {len(chem['analytes'])} analytes; {len(chem['ions'])} rounds with every major ion, {sum(abs(i['balance']) <= 10 for i in chem['ions'])} within 10 %; left out {dict(skipped)}")
    for f in ("ds_wells.json", "gwater.json", "gwchem.json", "ds_water_samples.json"):
        print(f, os.path.getsize(os.path.join(OUT, f)))


def check(folder):
    """data/v2 against the extraction, by other code: row by row, every number, and nothing over."""
    rows = lambda n: list(csv.DictReader(open(os.path.join(folder, n), encoding="utf-8")))
    load = lambda n: json.load(open(os.path.join(OUT, n), encoding="utf-8"))
    gw, chem, ds = load("gwater.json"), load("gwchem.json"), load("ds_wells.json")
    bad = []
    say = lambda *a: bad.append(" ".join(map(str, a)))
    # the levels: every reading of the extraction is here once, with its own numbers, and every one here is one of them
    have = collections.defaultdict(list)
    for w in gw["wells"]:
        for l in w["levels"]:
            have[(w["id"], iso(l[0]))].append(l)
    seen, n = set(), 0
    for r in rows("water_levels_all.csv"):
        if r["well"] in GAUGES:
            continue
        c = have[(r["well"], r["date"])]
        e, d = fl(r["elev"]), fl(r["dtw"])
        hit = [i for i, l in enumerate(c) if l[1] == d and (l[2] == e or (e is None and l[2] is not None)) and bool(l[3]) == (r["dry"] == "True" or bool(l[3]))]
        if not hit:
            say("level", r["well"], r["date"], r["elev"], r["dtw"], "is not here:", c)
        else:
            exact = [i for i in hit if c[i][2] == e] or hit
            seen.add((r["well"], r["date"], exact[0]))
            n += 1
    over = [(k, i) for k, c in have.items() for i in range(len(c)) if (*k, i) not in seen]
    if over:
        say(len(over), "readings here are not the extraction's:", over[:4])
    # an elevation is its measuring point less its depth: the casing this file gives the well, or the reading's own
    toc = {w["id"]: w.get("toc") for w in gw["wells"]}
    off = [(w["id"], iso(l[0]), l) for w in gw["wells"] for l in w["levels"] if l[2] is not None and l[1] is not None and toc[w["id"]] is not None and abs((l[5] if len(l) > 5 else toc[w["id"]]) - l[1] - l[2]) > 0.022]
    if off:
        say(len(off), "elevations are not the casing less the depth:", off[:5])
    # the wells: each casing elevation is the surveyed one the databases use, where they have it
    for r in rows("cmp_well_datum.csv"):
        w = next(w for w in gw["wells"] if w["id"] == r["well"])
        want = fl(r["equis_ref"]) if fl(r["app_toc"]) is not None and fl(r["equis_ref"]) is not None else fl(r["app_toc"])
        if w.get("toc") != want:
            say("casing", r["well"], w.get("toc"), "is", want)
        p = next(p for p in ds["points"] if p["id"] == r["well"])["a"]
        if (p.get(TOC), p.get(GROUND), p.get(STOP), p.get(SBOT), p.get(DEPTH)) != (w.get("toc"), w.get("ground"), w.get("top"), w.get("bot"), w.get("depth")):
            say("the dataset and the record differ at", r["well"])
    if sum(1 for w in gw["wells"] if w.get("up")) != 19:
        say("not nineteen wells corrected")
    # the rounds, against the event table made when the data were first read (where its well is one of these)
    ev = {(r["start"], r["end"]): int(r["wells_with_level"]) for r in rows("equis_wl_events.csv")}
    mine = {}
    for a, b in gw["rounds"]:
        mine[(iso(a), iso(b))] = sum(any(a <= l[0] <= b and l[2] is not None for l in w["levels"]) for w in gw["wells"])
    # (that table's rounds run on over days when only a staff gauge was read: matched by the day each begins)
    big = {k[0]: v for k, v in ev.items() if v >= 30}
    first = {k[0]: v for k, v in mine.items()}
    for k, v in big.items():
        if first.get(k) != v:
            say("round", k, "has", first.get(k), "wells with a level, the event table", v)
    # the results: a multiset of (site, day, code, analyte, fraction, value, qualifier) either side
    A, S = chem["analytes"], chem["samples"]
    codes = collections.defaultdict(set)
    for s in S:
        codes[(s["site"], s["day"])] |= set(s["codes"])
    got = collections.Counter((S[r[0]]["site"], S[r[0]]["day"], bool(S[r[0]].get("dup")), A[r[1]]["name"], A[r[1]]["unit"], r[2], r[3], r[4], r[5]) for r in chem["results"])
    ids = {w["id"] for w in gw["wells"]}
    want = collections.Counter()
    for r in chem_rows(rows, ids):
        if r[0] == "row":
            _, site, _st, d, code, kind, _how, _src, name, _sym, unit, frac, v, nd, q, _sp, _k = r
            if v is None:
                continue
            want[(site, d, kind == "FD", name, unit, 1 if frac == "D" else 0, v, q, 1 if nd else 0)] += 1
            if code not in codes[(site, d)]:
                say("sample", code, "is not named")
    if got != want:
        say("results differ:", list((got - want).items())[:3], list((want - got).items())[:3])
    # and the raw numbers behind them, read again without the tidying: every value of the source is a value here
    raw = collections.Counter()
    for r in rows("equis_results.csv"):
        if r["matrix"] in ("WG", "WS") and not r["app_id"].startswith("TS-") and r["analyte"] not in NOT_NUMBERS and r["loc_class"] in ("mine", "wetlands") and (r["app_id"] in ids or r["app_id"] in SURFACE or r["app_id"] in OTHER) and fl(r["value"]) is not None:
            raw[fl(r["value"])] += 1
    for r in rows("water_results.csv"):
        raw[fl(r["value"])] += 1
    # (Scribe's are kept in one unit an analyte: each is here as it was reported or a thousand times it, or a thousandth)
    vals = collections.Counter(r[3] for r in chem["results"])
    lost = 0
    for r in rows("scribe_app_results.csv"):
        v = fl(r["value"])
        if r["matrix"] in ("WG", "WS") and r["loc_class"] == "mine" and (r["app_id"] in ids or r["location"] in SCRIBE_SURFACE or r["location"].startswith(("HIPR-1", "WRD", "GP"))) and r["analyte"] not in ("Hydrogen Trioxide", "Ammonium Salt") and r["location"] != "HIPR-11" and v is not None:
            lost += not any(float(f"{v * k:.10g}") in vals for k in (1, 1000, 0.001))
    if lost:
        say(lost, "of Scribe's values are not here")
    # the waters: every reading of the pit's staff that was not dry, zero plus reading, and how it stands with the lake;
    # the impoundment's and the lake's as their own files have them
    want = collections.defaultdict(list)
    for r in rows("scribe_app_water_levels.csv"):
        if r["dry"] != "True":
            want[r["well"]].append((day(r["date"]), fl(r["elev"])))
            if abs(fl(r["ref"]) + fl(r["dtw"]) - fl(r["elev"])) > 0.011:
                say("gauge", r["well"], r["date"], "is not its zero and its reading")
    by_name = {w["name"]: w for w in gw["waters"]}
    stage = dict(map(tuple, by_name["Clear Lake"]["levels"]))
    if sum(abs(z - stage[d]) <= 0.1 for d, z in want["NW STAFF"]) != 8 or len(want["NW STAFF"]) != 12:
        say("the pit does not stand with the lake as is said of it")
    if by_name["Herman Impoundment"] != impoundment():
        say("the impoundment's levels are not its own file's")
    for g, w in WATERS.items():
        have_ = by_name[w[0]]
        if w[0] != have_["name"] or sorted(want[g]) != [tuple(l) for l in have_["levels"]]:
            say("the levels of", w[0], "are not the gauge's")
    # and the lake's: USGS's days, one for one, and Scribe's copy of them the same readings on its own zero but for the days that are not
    q, L = json.load(open(os.path.join(OUT, "clear_lake.json"), encoding="utf-8")), gw["waters"][-1]
    usgs = {day(q["first"]) + k: round(q["zero"] + h / 100, 2) for k, h in enumerate(q["h"]) if h is not None}
    if L["name"] != "Clear Lake" or any(usgs.get(d) != z for d, z in L["levels"]) or len(L["levels"]) != sum(d >= day(LAKE_FROM.isoformat()) for d in usgs):
        say("the lake's levels are not USGS's")
    apart = [z - usgs[d] for d, z in want[LAKE] if d in usgs]
    print(f"Clear Lake: {len(L['levels'])} days of USGS's; Scribe's {len(apart)} stand {statistics.median(apart):+.2f} ft off them, {sum(abs(a - statistics.median(apart)) > 0.5 for a in apart)} of them by half a foot more or less than that")
    # dissolved mercury by season, against what was worked out when the data were first read: the day's median of the routine samples
    S_, hg = chem["samples"], next(i for i, a in enumerate(A) if a["name"] == "Mercury")
    seasons = 0
    for q in rows("scribe_hg_level.csv"):
        d = collections.defaultdict(list)
        for r in chem["results"]:
            x = S_[r[0]]
            if r[1] == hg and r[2] == 1 and x["site"] == q["well"] and not x.get("dup"):
                d[x["day"]].append(r[3])
        by = {n: [statistics.median(v) for k, v in d.items() if int(iso(k)[5:7]) in m] for n, m in (("spring", (3, 4, 5, 6)), ("autumn", (9, 10, 11, 12)))}
        got_ = (len(d), len(by["spring"]), round(statistics.median(by["spring"]), 1), len(by["autumn"]), statistics.median(by["autumn"]))
        exp = (int(q["days"]), int(q["spring_n"]), float(q["spring_median"]), int(q["autumn_n"]), float(q["autumn_median"]))
        if got_[:2] != exp[:2] or got_[3] != exp[3] or abs(got_[2] - exp[2]) > 0.06 or abs(got_[4] - exp[4]) > 0.0051 + 0.0001 * exp[4]:
            say("the seasons of", q["well"], got_, "are", exp)
        else:
            seasons += 1
    print(f"seasons of dissolved mercury: {seasons} wells as first worked out")
    if raw - vals:
        say("values of the source not here:", list((raw - vals).items())[:5])
    # the ion balances, against those worked out when the data were first read
    bal = [(r["app_id"], r["start"], float(r["charge_balance_pct"])) for r in rows("equis_gw_events.csv") if r["charge_balance_pct"]]
    gone, moved = 0, []
    for site, start, b in bal:
        s = site if site in ids else SURFACE.get(site) or OTHER.get(site)
        c = [i for i in chem["ions"] if i["site"] == s and i.get("station", s) in (site, s) and abs(i["day"] - day(start)) <= 10]
        if not c:
            gone += 1
        elif min(abs(i["balance"] - b) for i in c) > 0.35:
            moved.append((site, start, b, [i["balance"] for i in c]))
    print(f"levels: {n} readings of the extraction found, each with its own numbers; {len(mine)} rounds, the {len(big)} of thirty wells or more as the event table has them")
    print(f"results: {sum(got.values())} rows, each the source's own; {len(raw)} distinct values all present")
    print(f"ion balances: {len(bal) - gone - len(moved)} of {len(bal)} as first worked out; {len(moved)} differ {moved[:4]}; {gone} not here")
    if gone:
        say(gone, "rounds with every major ion are not here")
    text = json.dumps([gw, chem, ds], ensure_ascii=False)
    for word in ("Pluth", "Brandon", "owner", "EIC", "Elem"):
        if word.lower() in text.lower():
            say("a name that must not be here:", word)
    for b in bad:
        print("FAIL", b)
    print("PASS" if not bad else f"{len(bad)} FAILED")
    sys.exit(bool(bad))


if __name__ == "__main__":
    main()
