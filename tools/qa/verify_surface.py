"""Check a textured pair world preview with the observer facing straight down -Z.

python -B tools/qa/verify_surface.py report.json frame.png --ordinal 0 --angle 60

Use surface_fixture.py --rig pair. Set the angle to 0 for the static case.
The scene must leave the fixture unobstructed and reserve its two palettes.
"""
import argparse
from hashlib import sha256
import json
import math
from struct import iter_unpack, pack
import sys

import b2b2d_png_oracle as oracle
from b2b2d_png_oracle import ensure, read_bounded, require_vector
import pose_fixture
from verify_pose_swing import check_track, read_pixels, rotate
from world_verify import project


def texel(ordinal, column, row):
    return 23 + 29*column, 32 + 61*row, 73 + 124*ordinal, 255


def image_key(ordinal):
    rgba = bytes(channel for v in range(4) for u in range(8)
                 for channel in texel(ordinal, u, v))
    return sha256(pack("<II", 8, 4) + rgba).hexdigest()


def check_report(report, ordinal, angle):
    world = report["character_world"]
    ensure(report["validation_errors"] == world["validation_warnings"] ==
           world["character_cleanup_losses"] == 0, "renderer reported errors or warnings")
    ensure(world["cache_generation"] == pose_fixture.fixture_bytes()[16:48].hex(),
           "expected pair position generation")
    ensure(world["root"] == 0 and world["selected_skin_ordinal"] == ordinal and
           world["vertices"] == (9, 8)[ordinal], "wrong mesh selection")
    surface = world["surface"]
    ensure(surface["skin_ordinal"] == ordinal and surface["image_sha256"] == image_key(ordinal)
           and (surface["width"], surface["height"]) == (8, 4), "wrong surface")
    uv_bytes = 8 * world["vertices"]
    ensure(surface["uv_bytes"] == uv_bytes and surface["pixel_bytes"] == 8*4*4 and
           surface["upload_payload_bytes"] == uv_bytes + 8*4*4 and
           surface["sampling"] == "nearest_clamp_srgb", "unexpected UV or pixel payload")
    stats = world["character_stats"]
    ensure(stats["uv_upload_bytes"] == uv_bytes, "wrong number of uploaded UV bytes")
    ensure(stats["uv_uploads"] == stats["texture_uploads"] == stats["index_uploads"] == 1,
           "expected one static upload per resource")
    ensure(stats["position_frame_uploads"] == stats["completed_frames"] > 0,
           "inconsistent position uploads")
    if angle or "pose_sample" in world:
        sample = world["pose_sample"]
        check_track(sample, pose_fixture.NODE, angle, "z")
        ensure(sample["evaluated_skins"] == 2, "incomplete pose update")
    return world


def check_pixels(world, pixels, ordinal, angle):
    mesh = pose_fixture.geometry()[ordinal]
    rest, moving, indices = mesh["points"], mesh["moving"], mesh["indices"]
    posed = [rotate(p, pose_fixture.PIVOT, angle, "z") if flag else p
             for p, flag in zip(rest, moving, strict=True)]
    extent = width, height = tuple(world["extent"])
    eye, target, feet = (require_vector(world[k], 3) for k in ("observer_eye", "observer_target", "feet"))
    ensure(eye[:2] == target[:2] and eye[2] > target[2] and world["yaw_radians"] == 0,
           "expected front observer and zero yaw")
    projected = project(extent, eye, target, feet, 0, posed)
    faces = [indices[i:i+3] for i in range(0, len(indices), 3)]
    masks = [oracle.coverage(projected, [t for t in faces if moving[t[0]] == part], extent)
             for part in (False, True)]
    # For this fixture the blue channel selects the mesh, red the column,
    # green the row. The sRGB round trip permits two code values per channel.
    reds = {23 + 29*x + d for x in range(8) for d in range(-2, 3)}
    greens = {32 + 61*y + d for y in range(4) for d in range(-2, 3)}
    observed = 0
    for i, (r, g, b, alpha) in enumerate(iter_unpack("4B", pixels)):
        if r in reds and g in greens and min(abs(b-73), abs(b-197)) <= 2:
            ensure(masks[0][2][i] or masks[1][2][i], f"extra surface pixel at {i%width},{i//width}")
            ensure(abs(b - (73 + 124*ordinal)) <= 2 and alpha == 255, "wrong surface palette or alpha")
            observed += 1
        elif masks[0][0][i] or masks[1][0][i]:
            raise ValueError(f"missing interior pixel at {i%width},{i//width}")

    # Invert the projection at pixel centres on each rigid part's plane.
    # Undo the pose to get the point in the original UV chart. This avoids
    # taking coordinates or the expected image from the files under test.
    xs, ys, _ = zip(*rest)
    left, top = min(xs), max(ys)
    step_u, step_v = 7 / (max(xs) - left), 3 / (top - min(ys))
    focal = height / (2 * math.tan(math.radians(32.5)))
    checks, colours, max_error = [0, 0], [set(), set()], 0
    for part, (inside, _, _) in enumerate(masks):
        z, = {p[2] for p, flag in zip(rest, moving, strict=True) if flag == part}
        scale = (eye[2] - feet[2] - z) / focal
        for i, certain in enumerate(inside):
            if not certain or masks[1-part][2][i]:
                continue
            x, y = i % width, i // width
            a = eye[0] - feet[0] + (x + .5 - width/2) * scale
            b = eye[1] - feet[1] - (y + .5 - height/2) * scale
            if part:
                a, b, _ = rotate((a, b, z), pose_fixture.PIVOT, -angle, "z")
            u = .5 + (a - left) * step_u
            v = .5 + (top - b) * step_v
            if min(abs(u - round(u)), abs(v - round(v))) < .05:
                continue  # Uncertain nearest-neighbour decision.
            col, row = math.floor(u), math.floor(v)
            expected = texel(ordinal, col, row)
            actual = tuple(pixels[4*i:4*i+4])
            error = max(abs(a-b) for a, b in zip(actual, expected, strict=True))
            ensure(error <= 2, f"at {x},{y} expected texel {col},{row} {expected}, got {actual}")
            max_error = max(max_error, error)
            checks[part] += 1
            colours[part].add((col, row))
        ensure(checks[part] >= 16 and len(colours[part]) >= 3, f"insufficient controls on part {part}")
    ensure({0, 3} <= {v for _, v in colours[0] | colours[1]}, "missing top/bottom controls")
    return dict(observed_pixels=observed, controls=checks, distinct_texels=list(map(len, colours)),
                max_channel_error=max_error, triangle_margin_px=oracle.PIXEL_MARGIN)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report")
    parser.add_argument("png")
    parser.add_argument("--ordinal", type=int, required=True, choices=(0, 1))
    parser.add_argument("--angle", type=float, required=True)
    args = parser.parse_args()
    world = check_report(json.loads(read_bounded(args.report, 1048576)), args.ordinal, args.angle)
    extent = tuple(world["extent"])
    oracle.check_extent(extent)
    pixels = read_pixels(read_bounded(args.png, oracle.MAX_PNG), extent, world["png"])
    result = check_pixels(world, pixels, args.ordinal, args.angle)
    return dict(ordinal=args.ordinal, angle=args.angle, png_sha256=world["png"]["sha256"], **result)


if __name__ == "__main__":
    try:
        print(json.dumps(main(), sort_keys=True))
    except (ValueError, KeyError, TypeError, OSError, ArithmeticError, SyntaxError) as error:
        sys.exit("Surface verification failed: " + str(error))
