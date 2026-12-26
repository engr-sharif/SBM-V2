"""The photographs, and what each is. Dates are the ones on the film or in the file's own name.

`finest`: the finest level packed (a tile of 512 pixels over 256 * 2^z feet: level 2 is 2 ft to a
pixel, level 3 is 4 ft). `q`: how hard the tiles are pressed, chosen by eye against the canvas. `look`: the part of a second
frame that is looked for in the country's photograph (frame.first_guess)."""

UCSB = "https://mil.library.ucsb.edu/ap_images/"
PD = "Public domain: a work of the United States government"
NAIP_IS = "National Agriculture Imagery Program (NAIP), U.S. Department of Agriculture, Farm Service Agency"
NAPP_IS = "National Aerial Photography Program (NAPP), U.S. Geological Survey"
SCAN = "film scanned at 600 dpi and offered for free download by the UCSB Library, Geospatial Collection"
CDFW = "https://gis.wildlife.ca.gov/images/rest/services/Base_Remote_Sensing/"
AZURE = "https://naipeuwest.blob.core.windows.net/naip/v002/ca/"

FILMS = [
    dict(id="past1958", label="1958", date="1958-08-26", what="black-and-white film, 1:20,000",
         source="U.S. Department of Agriculture aerial survey of Lake County (flight CVM), frame 9V-51", by="USDA", via=SCAN, licence=PD,
         native="2.8 ft a scan pixel", frames=["cvm-1958_9v-51"], urls=[UCSB + "cvm-1958/cvm-1958_9v-51.tif"],
         scale=20000, lens_in=8.25, finest=2, q=34),
    dict(id="past1987", label="1987", date="1987-07-12", what="colour-infrared film, 1:40,000: living leaves are red",
         source=NAPP_IS + ", frame 523-97", by="USGS", via=SCAN.replace("600", "300"), licence=PD,
         native="11 ft a scan pixel", frames=["napp_523-97"], urls=[UCSB + "napp/napp_523-97.tif"],
         scale=40000, lens_in=6, finest=3, q=60),
    dict(id="past1993", label="1993", date="1993-07-10", what="black-and-white film, 1:40,000",
         source=NAPP_IS + ", frames 6361-51 and 6361-49", by="USGS", via=SCAN, licence=PD,
         native="5.6 ft a scan pixel", frames=["napp-2c_6361-51", "napp-2c_6361-49"], urls=[UCSB + "napp-2c/napp-2c_6361-51.tif", UCSB + "napp-2c/napp-2c_6361-49.tif"],
         scale=40000, lens_in=6, finest=3, q=62, look=(0.5, 0.27, 0.42)),
    dict(id="past1998", label="1998", date="1998-08-26", what="black-and-white film, 1:40,000",
         source=NAPP_IS + ", frames 10530-116 and 10530-118", by="USGS", via=SCAN, licence=PD,
         native="5.4 ft a scan pixel", frames=["napp-3c_10530-116", "napp-3c_10530-118"], urls=[UCSB + "napp-3c/napp-3c_10530-116.tif", UCSB + "napp-3c/napp-3c_10530-118.tif"],
         scale=40000, lens_in=6, finest=3, q=62, look=(0.5, 0.27, 0.42)),
]


def _cdfw(year, day, files):
    return dict(id=f"past{year}", label=str(year), date=day, what="natural colour, 1 m", source=NAIP_IS, by="USDA",
                via="California Department of Fish and Wildlife image service (the pixels it holds, unresampled)", licence=PD,
                native="1 m", files=files, urls=[f"{CDFW}NAIP_{year}/ImageServer"], host="cdfw", finest=2, q=30)


def _azure(year, day, res, se, ne):
    d = f"{AZURE}{year}/ca_{'060' if res < 1 else '100'}cm_{year}/"
    return dict(id=f"past{year}", label=str(year), date=day, what=f"natural colour, {'60 cm' if res < 1 else '1 m'}", source=NAIP_IS, by="USDA",
                via="Microsoft Planetary Computer (the cloud-optimised originals, read in windows)", licence=PD,
                native=f"{res} m", files=[se, ne], urls=[d + "39122/" + se, d + "38122/" + ne], host="azure", finest=2, q=30)


NAIP = [
    _cdfw(2005, "2005-06-22", ["n_3912259_se_10_1_20050622.tif"]),
    _cdfw(2009, "2009-06-27", ["m_3912259_se_10_1_20090627.tif"]),
    _azure(2012, "2012-05-23", 1, "m_3912259_se_10_1_20120523.tif", "m_3812203_ne_10_1_20120523.tif"),
    _azure(2014, "2014-06-04", 1, "m_3912259_se_10_1_20140604.tif", "m_3812203_ne_10_1_20140604.tif"),
    _azure(2016, "2016-05-31", 0.6, "m_3912259_se_10_h_20160531.tif", "m_3812203_ne_10_h_20160531.tif"),
    _azure(2018, "2018-07-18", 0.6, "m_3912259_se_10_060_20180718_20190210.tif", "m_3812203_ne_10_060_20180718_20190210.tif"),
    _azure(2020, "2020-06-02", 0.6, "m_3912259_se_10_060_20200602.tif", "m_3812203_ne_10_060_20200602.tif"),
    _azure(2022, "2022-05-24", 0.6, "m_3912259_se_10_060_20220524.tif", "m_3812203_ne_10_060_20220524.tif"),
]
