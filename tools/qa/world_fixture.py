"""Synthetic single-root UPOSCHR1 marker. No external files or dependencies.

write_fixture(path) returns generation hex, native XYZ triples and flat indices.
The base center is (0,0,0). The long low nose points forward (-Z), and the
high fin sticks out on the right (+X). Aim the camera at about Y=1.
Use only the points below for world placement. The encoded source translation
is deliberately large and must cancel when evaluating in frame 0.
"""
import argparse
import hashlib
import json
from pathlib import Path
from struct import pack

SOURCE_TRANSLATION = (8192.0, 1024.0, -4096.0)
ROOT = 0
# Horizontal sections in sixteenths of a unit. Exact in binary32 even with
# SOURCE_TRANSLATION. Each ring visits the four corners in the same order.
#   y   xmin  xmax  zmin  zmax
_RINGS = (
    (0,   -4,    4,   -4,   4),
    (3,   -4,    4,   -4,   4),
    (5,   -3,    3,   -3,   3),
    (11,  -3,    3,   -3,   3),
    (13,  -3,    3,  -13,   3),
    (16,  -3,    3,  -13,   3),
    (18,  -3,    3,   -3,   3),
    (21,  -3,    3,   -3,   3),
    (23,  -3,   11,   -3,   3),
    (27,  -3,   11,   -3,   3),
    (29,  -3,    3,   -3,   3),
    (31,  -3,    3,   -3,   3),
)
NATIVE_POINTS = tuple(
    (x / 16, y / 16, z / 16)
    for y, left, right, front, back in _RINGS
    for x, z in ((left, front), (right, front), (right, back), (left, back))
)


def _faces():
    yield (0, 1, 2)
    yield (0, 2, 3)
    top = len(NATIVE_POINTS) - 4
    for base in range(0, top, 4):
        for corner in range(4):
            i, j = base + corner, base + (corner + 1) % 4
            yield (i, i + 4, j + 4)
            yield (i, j + 4, j)
    yield (top, top + 2, top + 1)
    yield (top, top + 3, top + 2)


NATIVE_TRIANGLES = tuple(_faces())
NATIVE_INDICES = tuple(i for triangle in NATIVE_TRIANGLES for i in triangle)
_DOMAIN = b"unturned.position-only-character-cache/v1\0" + pack("<I", 1)
_NAME = b"world-fixture.assets"


def _string(s):
    return pack("<I", len(s)) + s


def _identity(pid, cls):
    return _string(_NAME) + pack("<qiQ", pid, cls, 64) + bytes([pid]) * 32


def fixture_bytes():
    """Return the full immutable envelope. Header bytes 16..48 are generation."""
    vertices, indices = len(NATIVE_POINTS), len(NATIVE_INDICES)
    data = bytearray(b"\x01" * 4)
    for tag in (1, 2, 3):
        data += bytes([tag]) * 32
    data += pack("<I", 1) + _string(b"fixtures/" + _NAME)
    data += pack("<Q", 4096) + b"\x04" * 32

    data += pack("<I", 1) + _identity(10, 4) + _identity(20, 1)
    data += pack("<I3f4f3f", 0xffffffff, *SOURCE_TRANSLATION, 0, 0, 0, 1, 1, 1, 1)
    data += pack("<I", 1) + _identity(30, 137) + _identity(40, 43)
    data += pack("<5I", ROOT, ROOT, 1, ROOT, 1)
    data += pack("<16f", 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1)

    # Convert the expected native geometry back to source Z and winding.
    data += pack("<I", vertices)
    for x, y, z in NATIVE_POINTS:
        data += pack("<3f", x, y, -z)
    data += pack("<BI", 2, 2 * vertices) + pack("<2f", 1, 0) * vertices
    data += pack("<I", 2 * vertices) + pack("<2I", 0, 0) * vertices
    data += pack("<2I", indices, indices)
    for a, b, c in NATIVE_TRIANGLES:
        data += pack("<3I", a, c, b)
    data += pack("<I", 1) + pack("<5Ii3I", 0, 0, indices, 0, indices, 0, 0, 0, vertices)
    digest = hashlib.sha256(_DOMAIN + data).digest()
    return pack("<8sII32s", b"UPOSCHR1", 1, len(data), digest) + bytes(data)


def write_fixture(path):
    """Create one new .bin file. Never overwrite an existing file."""
    target = Path(path)
    if target.suffix.lower() != ".bin" or ":" in target.name:
        raise ValueError("Choose a new .bin filename")
    blob = fixture_bytes()
    with target.open("xb") as stream:
        stream.write(blob)
    return blob[16:48].hex(), NATIVE_POINTS, NATIVE_INDICES


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("filename", nargs="?", help="New .bin output path, omit for dry run")
    args = parser.parse_args()
    generation = write_fixture(args.filename)[0] if args.filename else fixture_bytes()[16:48].hex()
    print(json.dumps({"generation": generation, "frame": ROOT, "skin": 0,
                      "points": NATIVE_POINTS, "indices": NATIVE_INDICES}))
