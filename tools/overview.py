"""Rebuild the offline overview using local copies of two public-domain files.

Run: python3 tools/overview.py DIR_WITH_GEOJSON (from the project root).
Source: https://github.com/nvkelso/natural-earth-vector/tree/ca96624a56bd078437bca8184e78163e5039ad19/geojson
"""
import hashlib
import json
import math
from pathlib import Path
import struct
import sys

def load(name, digest):
    source = (Path(sys.argv[1]) / ("ne_110m_" + name + ".geojson")).read_bytes()
    if hashlib.sha256(source).hexdigest() != digest:
        raise ValueError("Unexpected Natural Earth file: " + name)
    return json.loads(source)["features"]

def xy(lon, lat):
    a = math.radians(max(-85.0511287, min(85.0511287, lat)))
    return (lon+180)/360, (1 - math.asinh(math.tan(a))/math.pi) / 2

def rings(feature):
    geom = feature["geometry"]
    polys = [geom["coordinates"]] if geom["type"] == "Polygon" else geom["coordinates"]
    for outer, *_ in polys:
        yield [xy(lon,lat) for lon,lat in outer]

land = load("land","9e0729ee253ca7d7a5c4ae9395fb1902264c5377c52e224d13dd85010e2835d9")
countries = load("admin_0_countries","6866c877d39cba9c357620878839b336d569f8c662d3cfab4cb1dbe2d39c977f")
buf = bytearray()
for layer in (land, countries):
    for f in layer:
        for coords in rings(f):
            buf.extend(struct.pack(">H", len(coords)))
            for x,y in coords:
                buf.extend(struct.pack(">HH", round(x*65535), round(y*65535)))
    buf.extend(b"\0\0")
Path("assets/overview.bin").write_bytes(buf)

rows = []
for f in countries:
    p=f["properties"]
    iso=p["ISO_A2_EH"]
    if len(iso)!=2 or not iso.isalpha() or iso=="XK":
        continue
    lon,lat=p["LABEL_X"],p["LABEL_Y"]
    if not -85 <= lat <=85:
        continue
    cx,cy = xy(lon,lat)
    # Fit the main land mass; remote islands must not pull the view overseas.
    main = max(rings(f), key=len)
    width=max(2*max(abs(x-cx),abs(y-cy)) for x,y in main)
    z=max(2, min(7, int(math.log2(380/(max(0.002,width)*256)))))
    rows.append(f"{iso} {lat:.4f} {lon:.4f} {z} {p['NAME']}")
Path("assets/regions.txt").write_text("\n".join(sorted(rows))+"\n",encoding="utf-8")
print(len(rows), "label points;", len(buf), "bytes of overview geometry")
