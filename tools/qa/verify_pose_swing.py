"""Verify a synthetic pose against an independently supplied axis and angle.

python -B tools/qa/verify_pose_swing.py fixture.json report.json frame.png --angle 60 --ordinal 0

The world supplies the observer and feet. The authored fixture supplies native
rest positions, triangles and moving flags. Only the marker reserves its tint.
"""
import argparse
from collections import Counter
from hashlib import sha256
from io import BytesIO
import json
import math
import re
from struct import unpack_from
import sys

from PIL import Image

import b2b2d_png_oracle as oracle
from b2b2d_png_oracle import ensure, read_bounded, require_vector
from world_verify import project


def posed_mesh(fixture, ordinal, angle, axis="z"):
    ensure(axis in ("x", "y", "z"), "unexpected rotation axis")
    ensure(fixture["root"] == 0 and fixture["node"] == 1, "unexpected fixture nodes")
    px, py, pz = require_vector(fixture["pivot"], 3)
    ensure((px, py, pz) == (0, 1, 0), "unexpected fixture pivot")
    meshes = fixture["geometry"]
    ensure([mesh["ordinal"] for mesh in meshes] == [0, 1], "unordered fixture meshes")
    mesh = meshes[ordinal]
    points, indices, moving = mesh["points"], mesh["indices"], mesh["moving"]
    ensure((len(points), len(indices)) == ((9, 15), (8, 12))[ordinal], "fixture shape")
    ensure(len(moving) == len(points) and all(type(flag) is bool for flag in moving),
           "invalid moving flags")
    ensure(all(type(i) is int and 0 <= i < len(points) for i in indices) and
           len(set(indices)) == len(points), "invalid or unused vertices")
    faces = [indices[i:i+3] for i in range(0, len(indices), 3)]
    ensure(all(len(set(face)) == 3 and len({moving[i] for i in face}) == 1 for face in faces),
           "invalid triangle or mixed rigid parts")

    theta = math.radians(angle)
    c, s = math.cos(theta), math.sin(theta)
    local = []
    for point, rotates in zip(points, moving):
        x, y, z = require_vector(point, 3)
        if rotates:
            # Right-handed rotation about the authored native pivot, before
            # perspective projection. Depth changes on both transverse axes.
            dx, dy, dz = x - px, y - py, z - pz
            if axis == "x":
                y, z = py + c*dy - s*dz, pz + s*dy + c*dz
            elif axis == "y":
                x, z = px + c*dx + s*dz, pz - s*dx + c*dz
            else:
                x, y = px + c*dx - s*dy, py + s*dx + c*dy
        local.append((x, y, z))
    return local, faces, moving


def read_pixels(data, extent, info):
    ensure(info["bytes"] == len(data) and info["sha256"] == sha256(data).hexdigest(),
           "PNG length or digest mismatch")
    ensure(len(data) >= 45 and data[:16] == b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR" and
           unpack_from(">2I", data, 16) == extent and data[24:28] == bytes((8, 6, 0, 0)) and
           data.endswith(b"\0\0\0\0IEND\xaeB\x60\x82"), "expected complete RGBA8 PNG")
    with Image.open(BytesIO(data), formats=("PNG",)) as image:
        ensure(image.mode == "RGBA" and image.size == extent and image.n_frames == 1,
               "expected a single RGBA8 frame")
        image.verify()
    with Image.open(BytesIO(data), formats=("PNG",)) as image:
        return image.tobytes()


def distance(x, y, a, b):
    # Euclidean distance to a finite segment, including its endpoint regions.
    dx, dy = b[0] - a[0], b[1] - a[1]
    length_sq = dx*dx + dy*dy
    ensure(length_sq > 0, "collapsed projected edge")
    t = max(0., min(1., ((x - a[0])*dx + (y - a[1])*dy) / length_sq))
    return math.hypot(x - a[0] - t*dx, y - a[1] - t*dy)


def compare(points, faces, moving, extent, pixels):
    w, h = extent
    ensure(all(1.5 < x < w - 1.5 and 1.5 < y < h - 1.5 for x, y in points),
           "fixture too close to viewport edge")
    # Use the shared scanner's exact nominal mask. Its wider conservative bands
    # are used only to require independently visible controls on both parts.
    parts = [oracle.coverage(points, [f for f in faces if moving[f[0]] == flag], extent)
             for flag in (False, True)]
    for inside, other in ((parts[0][0], parts[1][2]), (parts[1][0], parts[0][2])):
        ensure(any(a and not b for a, b in zip(inside, other)), "insufficient visible controls")
    # Each part is a triangulated convex polygon. Shared diagonals are interior.
    edges = Counter(tuple(sorted((u, v))) for a, b, c in faces
                    for u, v in ((a, b), (b, c), (c, a)))
    boundary = [[(points[i], points[j]) for (i, j), n in edges.items()
                 if n == 1 and moving[i] == flag] for flag in (False, True)]
    ensure([len(part) for part in boundary] == [4, len(points) - 4], "unexpected fixture boundary")
    r, g, b, alpha = oracle.srgb(oracle.TINT)
    observed = predicted = extra = missing = 0
    worst = 0.
    for i, (left, right) in enumerate(zip(parts[0][1], parts[1][1])):
        expected = bool(left or right)
        j = i * 4
        tinted = (abs(pixels[j] - r) <= 2 and abs(pixels[j + 1] - g) <= 2
                  and abs(pixels[j + 2] - b) <= 2)
        if tinted:
            ensure(pixels[j + 3] == alpha, "nonopaque tint")
        predicted += expected
        observed += tinted
        if expected != tinted:
            x, y = i % w, i // w
            # A missing pixel must be near the boundary of every part that
            # covers it. An unrelated edge cannot excuse a hole in the base.
            distances = [min(distance(x + .5, y + .5, a, b) for a, b in segments)
                         for segments, covers in zip(boundary, (left, right)) if covers or not expected]
            d = max(distances) if expected else min(distances)
            ensure(d <= 1., f"silhouette mismatch at ({x},{y}), {d:.5f} px from edge")
            worst = max(worst, d)
            extra += tinted
            missing += expected
    return dict(predicted_pixels=predicted, observed_tint_pixels=observed,
                extra_edge_pixels=extra, missing_edge_pixels=missing,
                max_edge_distance_px=worst, edge_margin_pixels=1)


def verify(fixture, report, data, angle, ordinal, axis="z"):
    world = report["character_world"]
    ensure(re.fullmatch(r"[a-f0-9]{64}", fixture["generation"]) and
           world["cache_generation"] == fixture["generation"], "generation mismatch")
    ensure(world["root"] == fixture["root"] and world["selected_skin_ordinal"] == ordinal,
           "root or skin ordinal mismatch")
    ensure(require_vector(world["tint"], 4) == oracle.TINT and world["yaw_radians"] == 0,
           "unexpected tint or yaw")
    sample = world["pose_sample"]
    actual = sample["angle_degrees"]
    ensure(type(actual) in (float, int) and math.isfinite(angle) and math.isfinite(actual)
           and abs(actual - angle) <= 1e-4, "angle mismatch")
    ensure(sample["node"] == fixture["node"] and sample["axis"] == axis, "node or axis mismatch")
    ensure(sample["evaluated_skins"] == 2, "expected both ordered skins to be evaluated")
    extent = tuple(world["extent"])
    oracle.check_extent(extent)
    ensure(extent[0] <= 1024 and extent[1] <= 768, "extent outside preview limits")
    local, faces, moving = posed_mesh(fixture, ordinal, angle, axis)
    ensure(world["vertices"] == len(local), "vertex count mismatch")
    points = project(extent, world["observer_eye"], world["observer_target"], world["feet"], 0, local)
    pixels = read_pixels(data, extent, world["png"])
    result = compare(points, faces, moving, extent, pixels)
    ensure(result["observed_tint_pixels"] == world["png"]["tint_candidates"], "tint count mismatch")
    return dict(ordinal=ordinal, axis=axis, angle_degrees=angle, vertices=len(local), triangles=len(faces),
                png_sha256=world["png"]["sha256"], **result)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("fixture")
    parser.add_argument("report")
    parser.add_argument("png")
    parser.add_argument("--axis", choices=("x", "y", "z"), default="z")
    parser.add_argument("--angle", type=float, required=True)
    parser.add_argument("--ordinal", type=int, choices=(0, 1), required=True)
    args = parser.parse_args()
    return verify(json.loads(read_bounded(args.fixture, 65536)),
                  json.loads(read_bounded(args.report, 1048576)),
                  read_bounded(args.png, oracle.MAX_PNG), args.angle,
                  args.ordinal, args.axis)


if __name__ == "__main__":
    try:
        print(json.dumps(main(), sort_keys=True))
    except (ValueError, KeyError, TypeError, OSError, ArithmeticError, SyntaxError) as error:
        sys.exit("Pose verification failed: " + str(error))
