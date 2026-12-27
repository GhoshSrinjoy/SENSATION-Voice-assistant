"""Writes a small invented village as a file of OpenStreetMap, to test the way from such a file to a spoken sentence.

Main Street goes north. At 100 m Mill Lane crosses it, with a traffic light. At 200 m there are 12 steps down."""

import struct

LAT, LON = 53.0, 8.0
METRE = 1 / 111_320  # degrees of latitude
EAST = METRE / 0.6018  # degrees of longitude at 53 degrees north


def _number(v):
    out = b""
    while v > 127:
        out, v = out + bytes([v & 127 | 128]), v >> 7
    return out + bytes([v])


def _signed(v):
    return _number(v << 1 if v >= 0 else (-v << 1) - 1)


def _field(n, value):
    if isinstance(value, int):
        return _number(n << 3) + _number(value)
    return _number(n << 3 | 2) + _number(len(value)) + value


def _differences(values):
    out, last = b"", 0
    for v in values:
        out, last = out + _signed(v - last), v
    return out


def _blob(kind, data):
    body = _field(1, data) + _field(2, len(data))
    head = _field(1, kind) + _field(3, len(body))
    return struct.pack(">I", len(head)) + head + body


def village(path):
    points = {  # id: (metres east, metres north, tags)
        1: (0, -60, {}),
        2: (0, 100, {"highway": "crossing", "crossing": "traffic_signals", "traffic_signals:sound": "yes"}),
        3: (0, 200, {}),
        4: (0, 206, {}),
        5: (0, 320, {}),
        6: (-150, 100, {}),
        7: (150, 100, {}),
        8: (4, 40, {"highway": "bus_stop", "name": "Village Green"}),
        9: (-8, 45, {"amenity": "pharmacy", "name": "Rose Pharmacy"}),
        10: (12, 150, {"addr:street": "Main Street", "addr:housenumber": "7"}),
        11: (140, 104, {"shop": "bakery", "name": "Corner Bakery"}),
    }
    ways = [
        ([1, 2, 3], {"highway": "residential", "name": "Main Street"}),
        ([3, 4], {"highway": "steps", "step_count": "12", "incline": "down", "handrail": "yes"}),
        ([4, 5], {"highway": "footway", "name": "Garden Path"}),
        ([6, 2, 7], {"highway": "secondary", "name": "Mill Lane"}),
    ]
    words = [""]

    def word(w):
        if w not in words:
            words.append(w)
        return words.index(w)

    pairs = b"".join(b"".join(_number(word(k)) + _number(word(v)) for k, v in t.items()) + b"\0" for _, _, t in points.values())
    north = _differences(round((LAT + y * METRE) * 1e7) for _, y, _ in points.values())
    east = _differences(round((LON + x * EAST) * 1e7) for x, _, _ in points.values())
    dense = _field(1, _differences(points)) + _field(8, north) + _field(9, east) + _field(10, pairs)
    groups = _field(2, _field(2, dense))
    for i, (nodes, tags) in enumerate(ways, 1):
        way = _field(1, i) + _field(2, b"".join(_number(word(k)) for k in tags)) + _field(3, b"".join(_number(word(v)) for v in tags.values()))
        groups += _field(2, _field(3, way + _field(8, _differences(nodes))))
    table = _field(1, b"".join(_field(1, w.encode()) for w in words))
    header = _field(4, b"OsmSchema-V0.6") + _field(4, b"DenseNodes") + _field(32, 1_798_329_600)  # 2026-12-27
    path.write_bytes(_blob(b"OSMHeader", header) + _blob(b"OSMData", table + groups))


def position(east, north):
    return LAT + north * METRE, LON + east * EAST
