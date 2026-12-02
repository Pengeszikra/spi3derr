# Makes the test data of src/area.rs (python3 make.py): a small tiled GeoTIFF like a Copernicus DEM COG (float32, DEFLATE,
# floating point predictor, 64 x 64 tiles, a pixel 1/3600 degree, the corner at 19.0 E 48.0 N) whose height is
# 100 + 0.5 * column + 0.25 * row (plus a hill), and a small Overpass answer (out geom) with a road and two buildings.
import struct, zlib, math, json

W = H = 120
T = 64
def height(c, r):
    return 100.0 + 0.5 * c + 0.25 * r + 20.0 * math.exp(-((c - 60) ** 2 + (r - 60) ** 2) / 400.0)

def tile(tx, ty):
    rows = []
    for r in range(T):
        vals = []
        for c in range(T):
            cc, rr = tx * T + c, ty * T + r
            vals.append(height(cc, rr) if cc < W and rr < H else 0.0)
        b = b''.join(struct.pack('>f', v) for v in vals)
        # the floating point predictor: the bytes of the row by significance, then each byte minus the one before
        planes = bytes(b[i * 4 + k] for k in range(4) for i in range(T))
        diff = bytes([planes[0]] + [(planes[i] - planes[i - 1]) & 255 for i in range(1, len(planes))])
        rows.append(diff)
    return zlib.compress(b''.join(rows), 9)

tiles = [tile(tx, ty) for ty in range(2) for tx in range(2)]
entries = []
def ent(tag, typ, vals):
    entries.append((tag, typ, vals))
ent(256, 3, [W]); ent(257, 3, [H]); ent(258, 3, [32]); ent(259, 3, [8]); ent(277, 3, [1]); ent(317, 3, [3])
ent(322, 3, [T]); ent(323, 3, [T]); ent(339, 3, [3])
data = bytearray(b'II*\x00\x08\x00\x00\x00')
# the tiles after the IFD: offsets filled in below
size = {3: 2, 4: 4, 12: 8}
ent(324, 4, [0] * 4); ent(325, 4, [len(t) for t in tiles])
ent(33550, 12, [1 / 3600, 1 / 3600, 0.0])
ent(33922, 12, [0.0, 0.0, 0.0, 19.0, 48.0, 0.0])
entries.sort()
n = len(entries)
ifd_len = 2 + 12 * n + 4
extra_at = 8 + ifd_len
extra = bytearray()
offs = {}
for tag, typ, vals in entries:
    if size[typ] * len(vals) > 4:
        offs[tag] = extra_at + len(extra)
        extra += b''.join(struct.pack('<' + {3: 'H', 4: 'I', 12: 'd'}[typ], v) for v in vals)
tiles_at = extra_at + len(extra)
pos = tiles_at
tile_offs = []
for t in tiles:
    tile_offs.append(pos); pos += len(t)
# again with the real offsets
extra = bytearray()
for tag, typ, vals in entries:
    if tag == 324:
        vals[:] = tile_offs
    if size[typ] * len(vals) > 4:
        extra += b''.join(struct.pack('<' + {3: 'H', 4: 'I', 12: 'd'}[typ], v) for v in vals)
ifd = struct.pack('<H', n)
for tag, typ, vals in entries:
    if size[typ] * len(vals) > 4:
        ifd += struct.pack('<HHII', tag, typ, len(vals), offs[tag])
    else:
        v = b''.join(struct.pack('<' + {3: 'H', 4: 'I'}[typ], x) for x in vals).ljust(4, b'\0')
        ifd += struct.pack('<HHI', tag, typ, len(vals)) + v
ifd += b'\0\0\0\0'
data += ifd + extra + b''.join(tiles)
open('dem.tif', 'wb').write(data)

lat0, lon0 = 47.99, 19.01
osm = {"elements": [
    {"type": "way", "id": 1, "tags": {"highway": "residential", "name": "Fő út"},
     "geometry": [{"lat": lat0 - 0.002, "lon": lon0 - 0.003}, {"lat": lat0, "lon": lon0}, {"lat": lat0 + 0.002, "lon": lon0 + 0.003}]},
    {"type": "way", "id": 2, "tags": {"highway": "service", "service": "driveway"},
     "geometry": [{"lat": lat0, "lon": lon0}, {"lat": lat0 + 0.0003, "lon": lon0}]},
    {"type": "way", "id": 3, "tags": {"building": "house", "building:levels": "2"},
     "geometry": [{"lat": lat0 + 0.0002, "lon": lon0 + 0.0003}, {"lat": lat0 + 0.0002, "lon": lon0 + 0.0005},
                  {"lat": lat0 + 0.0004, "lon": lon0 + 0.0005}, {"lat": lat0 + 0.0004, "lon": lon0 + 0.0004},
                  {"lat": lat0 + 0.0003, "lon": lon0 + 0.0004}, {"lat": lat0 + 0.0003, "lon": lon0 + 0.0003},
                  {"lat": lat0 + 0.0002, "lon": lon0 + 0.0003}]},
    {"type": "way", "id": 4, "tags": {"building": "church", "height": "24 m"},
     "geometry": [{"lat": lat0 - 0.0005, "lon": lon0 - 0.0005}, {"lat": lat0 - 0.0007, "lon": lon0 - 0.0005},
                  {"lat": lat0 - 0.0007, "lon": lon0 - 0.0003}, {"lat": lat0 - 0.0005, "lon": lon0 - 0.0003},
                  {"lat": lat0 - 0.0005, "lon": lon0 - 0.0005}]}]}
json.dump(osm, open('osm.json', 'w'), ensure_ascii=False, indent=1)
print(len(data), 'bytes of tif')
