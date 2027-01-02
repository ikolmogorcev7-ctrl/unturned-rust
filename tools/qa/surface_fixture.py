"""Generate native UV and opaque sRGB sidecars for an existing QA fixture.

Use --rig pair for the two moving indicators or --rig walker for the walk test.
Without an output directory this prints the deterministic keys only.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
from struct import pack

import pose_fixture
import walker_fixture


def _project(points):
    """Project rest XY once. UV remains attached to vertex order through the pose."""
    left, right = min(p[0] for p in points), max(p[0] for p in points)
    bottom, top = min(p[1] for p in points), max(p[1] for p in points)
    # Map into the texel centres of an 8 by 4 image with a top-left origin.
    for x, y, _ in points:
        u = (0.5 + 7 * (x - left) / (right - left)) / 8
        v = (0.5 + 3 * (top - y) / (top - bottom)) / 4
        yield pack("<2f", u, v)


def _texture(ordinal):
    # Every texel identifies its column, row and mesh. No repeated edge colours.
    pixels = bytes(channel for y in range(4) for x in range(8)
                   for channel in (23 + 29*x, 32 + 61*y, 73 + 124*ordinal, 255))
    dimensions = pack("<II", 8, 4)
    key = sha256(dimensions + pixels).digest()
    return pack("<I", ordinal) + dimensions + key + pixels


def produce(rig):
    if rig == "pair":
        positions = pose_fixture.fixture_bytes()
        meshes = [mesh["points"] for mesh in pose_fixture.geometry()]
    elif rig == "walker":
        positions = walker_fixture.fixture_bytes()
        meshes = [walker_fixture.geometry()[0]]
    else:
        raise ValueError("unknown fixture")
    generation = positions[16:48]
    count = pack("<I", len(meshes))
    uv = bytearray(b"UVPAIR01" + generation + count)
    for ordinal, points in enumerate(meshes):
        uv += pack("<II", ordinal, len(points))
        uv += b"".join(_project(points))
    uv += sha256(uv).digest()
    colour = b"SURFRG01" + generation + sha256(uv).digest() + count
    colour += b"".join(_texture(i) for i in range(len(meshes)))
    return positions, bytes(uv), colour


def generate(rig, output):
    positions, uv, colour = produce(rig)
    if output is not None:
        # A fresh directory prevents pairing a new surface with stale positions.
        output.mkdir(exist_ok=False)
        for name, payload in (("positions.bin", positions), ("mesh.uv", uv),
                              ("colour.rgba", colour)):
            with (output / name).open("xb") as stream:
                stream.write(payload)
    return dict(rig=rig, generation=positions[16:48].hex(),
                uv_sha256=sha256(uv).hexdigest(),
                colour_sha256=sha256(colour).hexdigest(),
                image_sha256=[_texture(i)[12:44].hex() for i in range(2 if rig == "pair" else 1)])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rig", choices=("pair", "walker"), required=True)
    parser.add_argument("output", nargs="?", type=Path, help="New output directory")
    args = parser.parse_args()
    print(json.dumps(generate(args.rig, args.output)))
