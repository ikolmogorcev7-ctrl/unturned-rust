"""Author a two-mesh UPOSCHR1 pivot test. Omit the .bin path for a dry run.

JSON describes the native rest geometry. For each true moving flag, rotate the
corresponding point around pivot in native space. With --linked, first rotate
it about child_pivot, then rotate the result about pivot. Both pivots are
rest points relative to the root, excluding the distant source origin.
"""
import argparse
import hashlib
import json
from pathlib import Path
from struct import pack

ROOT, NODE, CHILD = 0, 1, 2
PIVOT = (0, 1, 0)
_CHILD_OFFSET = (0.5, 0, 0)
CHILD_PIVOT = tuple(a + b for a, b in zip(PIVOT, _CHILD_OFFSET))
_SOURCE_ORIGIN = (8192, 1024, -4096)
_NAME = b"pose-fixture.assets"
_DOMAIN = b"unturned.position-only-character-cache/v1\0" + pack("<I", 1)

# Separate convex outlines in sixteenths of a unit, counterclockwise from +Z.
# Each pair contains a stationary base and a rotating indicator.
_OUTLINES = (
    (((-18, 0), (4, 0), (0, 9), (-14, 9)),
     ((2, 13), (17, 13), (24, 16), (17, 19), (2, 19))),
    (((-3, 0), (18, 0), (18, 6), (0, 10)),
     ((3, 20), (16, 21), (16, 29), (6, 28))),
)


def _geometry(ordinal, outlines):
    points, indices, moving = [], [], []
    for dynamic, polygon in zip((False, True), outlines):
        first = len(points)
        z = 1 if dynamic else -1
        points.extend((x / 16, y / 16, z / 16) for x, y in polygon)
        moving.extend([dynamic] * len(polygon))
        for i in range(first + 1, len(points) - 1):
            indices.extend((first, i, i + 1))
    return dict(ordinal=ordinal, points=tuple(points), indices=tuple(indices), moving=tuple(moving))


def _string(s):
    return pack("<I", len(s)) + s


def _identity(pid, cls):
    return _string(_NAME) + pack("<qiQ", pid, cls, 64) + bytes([pid]) * 32


def _skin(ordinal, points, indices, moving, linked):
    data = bytearray(_identity(30 + ordinal, 137) + _identity(40 + ordinal, 43))
    joint, pivot = (CHILD, CHILD_PIVOT) if linked else (NODE, PIVOT)
    bones = (ROOT, joint) if ordinal == 0 else (joint, ROOT)
    # Distinct renderer nodes, shared root-relative frame for both meshes.
    data += pack("<6I", ordinal, ROOT, 2, *bones, 2)
    for bone in bones:
        # Inverse of the bone's rest transform relative to the root.
        x, y, z = pivot if bone == joint else (0, 0, 0)
        data += pack("<16f", 1, 0, 0, -x, 0, 1, 0, -y, 0, 0, 1, -z, 0, 0, 0, 1)

    n, count = len(points), len(indices)
    data += pack("<I", n)
    for x, y, z in points:
        data += pack("<3f", x, y, -z)
    data += pack("<BI", 2, 2 * n) + pack("<2f", 1, 0) * n
    data += pack("<I", 2 * n)
    for dynamic in moving:
        slot = bones.index(joint if dynamic else ROOT)
        data += pack("<2I", slot, 1 - slot)
    data += pack("<2I", count, count)
    for i in range(0, count, 3):
        a, b, c = indices[i:i + 3]
        data += pack("<3I", a, c, b)  # Reflect winding when converting to source Z.
    data += pack("<I", 1) + pack("<5Ii3I", 0, 0, count, 0, count, 0, 0, 0, n)
    return data


def geometry():
    """Return fresh mesh descriptions in cache order, with flat native indices."""
    return tuple(_geometry(i, pair) for i, pair in enumerate(_OUTLINES))


def fixture_bytes(linked=False):
    """Build the complete envelope in memory. Bytes 16..48 contain the generation."""
    data = bytearray(b"\x01" * 4)
    for tag in (1, 2, 3):
        data += bytes([tag]) * 32
    data += pack("<I", 1) + _string(b"fixtures/" + _NAME)
    data += pack("<Q", 4096) + b"\x04" * 32
    nodes = [(ROOT, 0xffffffff, _SOURCE_ORIGIN), (NODE, ROOT, PIVOT)]
    if linked:
        nodes.append((CHILD, NODE, _CHILD_OFFSET))
    data += pack("<I", len(nodes))
    for node, parent, xyz in nodes:
        data += _identity(10 + node, 4) + _identity(20 + node, 1)
        data += pack("<I3f4f3f", parent, *xyz, 0, 0, 0, 1, 1, 1, 1)
    meshes = geometry()
    data += pack("<I", len(meshes))
    for mesh in meshes:
        data += _skin(linked=linked, **mesh)
    digest = hashlib.sha256(_DOMAIN + data).digest()
    return pack("<8sII32s", b"UPOSCHR1", 1, len(data), digest) + bytes(data)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("filename", nargs="?", type=Path, help="New .bin output path")
    parser.add_argument("--linked", action="store_true", help="Bind indicators to a second pivot")
    args = parser.parse_args()
    target = args.filename
    blob = fixture_bytes(linked=args.linked)
    if target is not None:
        if target.suffix.lower() != ".bin" or ":" in target.name:
            parser.error("Choose a new .bin filename")
        with target.open("xb") as stream:
            stream.write(blob)
    report = dict(generation=blob[16:48].hex(), root=ROOT, node=NODE,
                  pivot=PIVOT, geometry=geometry())
    if args.linked:
        report.update(child=CHILD, child_pivot=CHILD_PIVOT)
    print(json.dumps(report))
