"""Check one or two local rotations against independently supplied axes and angles.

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


def rotate(point, pivot, angle, axis):
    ensure(axis in ("x", "y", "z") and math.isfinite(angle), "invalid reference rotation")
    x, y, z = point
    px, py, pz = pivot
    dx, dy, dz = x - px, y - py, z - pz
    c, s = math.cos(math.radians(angle)), math.sin(math.radians(angle))
    if axis == "x":
        return x, py + c*dy - s*dz, pz + s*dy + c*dz
    if axis == "y":
        return px + c*dx + s*dz, y, pz - s*dx + c*dz
    return px + c*dx - s*dy, py + s*dx + c*dy, z


def posed_mesh(fixture, ordinal, angle, axis="z", *, child=None):
    ensure(fixture["root"] == 0 and fixture["node"] == 1, "unexpected fixture nodes")
    pivot = tuple(require_vector(fixture["pivot"], 3))
    ensure(pivot == (0, 1, 0), "unexpected fixture pivot")
    if child is None:
        ensure("child" not in fixture and "child_pivot" not in fixture, "missing child expectation")
    else:
        child_pivot = tuple(require_vector(fixture["child_pivot"], 3))
        ensure(fixture["child"] == 2 and child_pivot == (0.5, 1, 0), "unexpected child pivot")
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

    local = []
    for point, rotates in zip(points, moving):
        native = tuple(require_vector(point, 3))
        if rotates:
            # At rest the two joint bases differ only by a translation.
            # Rotate around the child's rest pivot in parent space, then
            # carry that result (including the pivot offset) with the parent.
            if child is not None:
                native = rotate(native, child_pivot, *child)
            native = rotate(native, pivot, angle, axis)
        local.append(native)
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


def check_track(track, node, angle, axis):
    ensure(track["node"] == node and track["axis"] == axis, "node or axis mismatch")
    actual = track["angle_degrees"]
    ensure(type(actual) in (float, int) and math.isfinite(angle) and math.isfinite(actual)
           and abs(actual - angle) <= 1e-4, "angle mismatch")


def verify(fixture, report, data, angle, ordinal, axis="z", *, child=None):
    world = report["character_world"]
    ensure(re.fullmatch(r"[a-f0-9]{64}", fixture["generation"]) and
           world["cache_generation"] == fixture["generation"], "generation mismatch")
    ensure(world["root"] == fixture["root"] and world["selected_skin_ordinal"] == ordinal,
           "root or skin ordinal mismatch")
    ensure(require_vector(world["tint"], 4) == oracle.TINT and world["yaw_radians"] == 0,
           "unexpected tint or yaw")
    sample = world["pose_sample"]
    if child is None:
        ensure("tracks" not in sample, "unexpected pair")
        check_track(sample, fixture["node"], angle, axis)
    else:
        tracks = sample["tracks"]
        ensure(isinstance(tracks, list) and len(tracks) == 2 and
               all(isinstance(t, dict) and type(t.get("node")) is int for t in tracks),
               "expected two tracks")
        parent, descendant = sorted(tracks, key=lambda t: t["node"])
        check_track(parent, 1, angle, axis)
        check_track(descendant, 2, *child)
    ensure(sample["evaluated_skins"] == 2, "expected both ordered skins to be evaluated")
    extent = tuple(world["extent"])
    oracle.check_extent(extent)
    ensure(extent[0] <= 1024 and extent[1] <= 768, "extent outside preview limits")
    local, faces, moving = posed_mesh(fixture, ordinal, angle, axis, child=child)
    ensure(world["vertices"] == len(local), "vertex count mismatch")
    points = project(extent, world["observer_eye"], world["observer_target"], world["feet"], 0, local)
    pixels = read_pixels(data, extent, world["png"])
    result = compare(points, faces, moving, extent, pixels)
    ensure(result["observed_tint_pixels"] == world["png"]["tint_candidates"], "tint count mismatch")
    if child is not None:
        result.update(child_angle_degrees=child[0], child_axis=child[1])
    return dict(ordinal=ordinal, axis=axis, angle_degrees=angle, vertices=len(local),
                triangles=len(faces), png_sha256=world["png"]["sha256"], **result)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("fixture")
    parser.add_argument("report")
    parser.add_argument("png")
    parser.add_argument("--axis", choices=("x", "y", "z"), default="z")
    parser.add_argument("--angle", type=float, required=True)
    parser.add_argument("--ordinal", type=int, choices=(0, 1), required=True)
    parser.add_argument("--child-axis", choices=("x", "y", "z"))
    parser.add_argument("--child-angle", type=float)
    args = parser.parse_args()
    if (args.child_axis is None) != (args.child_angle is None):
        parser.error("--child-axis and --child-angle must be given together")
    child = None if args.child_axis is None else (args.child_angle, args.child_axis)
    return verify(json.loads(read_bounded(args.fixture, 65536)),
                  json.loads(read_bounded(args.report, 1048576)),
                  read_bounded(args.png, oracle.MAX_PNG), args.angle,
                  args.ordinal, args.axis, child=child)


if __name__ == "__main__":
    try:
        print(json.dumps(main(), sort_keys=True))
    except (ValueError, KeyError, TypeError, OSError, ArithmeticError, SyntaxError) as error:
        sys.exit("Pose verification failed: " + str(error))
