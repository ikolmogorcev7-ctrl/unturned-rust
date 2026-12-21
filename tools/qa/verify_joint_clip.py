"""Generate and independently verify a four-channel clip for pose_fixture.py --linked.

generate fixture.json clip.json
check fixture.json clip.json report.json frame.png --ticks 12 --ordinal 0 [--alpha 1]
"""
import argparse
import json
import math
from pathlib import Path
from struct import pack, unpack
import sys

import b2b2d_png_oracle as oracle
from b2b2d_png_oracle import ensure, read_bounded, require_vector
from pose_fixture import fixture_bytes
from verify_pose_swing import compare, posed_mesh, project, read_pixels, rotate


def generate(fixture):
    ensure(fixture["generation"] == fixture_bytes(linked=True)[16:48].hex(),
           "expected linked fixture generation")
    for ordinal in (0, 1):
        posed_mesh(fixture, ordinal, 0, child=(0, "z"))

    def track(node, channel, a, b):
        return dict(node=node, channel=channel, keys=[[0, 0, 0, 0], a, b, [24, 0, 0, 0]])

    # [tick, value, incoming slope, outgoing slope]. Slopes are per tick.
    return dict(schema=1, generation=fixture["generation"], duration_ticks=24, playback="loop",
                tracks=[
                    track(2, "rz", [5, 18, 3.5, 4], [14, 45, -0.25, -1.5]),
                    track(1, "tx", [7, -0.125, 0.015625, 0.03125], [16, 0.25, -0.0078125, -0.015625]),
                    track(2, "rx", [6, 14, -1, -3], [15, -32, -0.5, 1.5]),
                    track(1, "ry", [4, -23, -1.25, 2], [13, 38, 1, -1.75]),
                ])


def hermite(keys, time, duration):
    ensure(2 <= len(keys) <= 1024, "invalid key count")
    rows = [require_vector(key, 4) for key in keys]
    ensure(rows[0][0] == 0 and rows[-1][0] == duration and
           all(left[0] < right[0] for left, right in zip(rows, rows[1:])), "invalid key times")
    # Convert the segment to cubic Bezier controls, then evaluate in binary64.
    for (t0, v0, _, out0), (t1, v1, in1, _) in zip(rows, rows[1:]):
        if time <= t1:
            dt = t1 - t0
            u = (time - t0) / dt
            v = 1 - u
            p = v0 + out0 * dt / 3
            q = v1 - in1 * dt / 3
            return v**3 * v0 + 3*v*v*u*p + 3*v*u*u*q + u**3 * v1
    raise ValueError("outside curve")


def indexed(tracks):
    result = {}
    for track in tracks:
        key = track["node"], track["channel"]
        ensure(type(key[0]) is int and key not in result, "invalid or repeated channel")
        result[key] = track
    ensure(result.keys() == {(1, "ry"), (1, "tx"), (2, "rx"), (2, "rz")}, "channel set mismatch")
    return result


def near(value, expected, tolerance):
    return type(value) in (int, float) and math.isfinite(value) and abs(value - expected) <= tolerance


def f32(n):
    return unpack("<f", pack("<f", n))[0]


def sample_values(clip, sample, ticks, alpha):
    duration, mode = clip["duration_ticks"], clip["playback"]
    ensure(type(ticks) is int and 0 <= ticks < 2**64 and type(alpha) in (int, float)
           and 0 <= alpha <= 1, "invalid reference clock")
    ensure(type(duration) is int and 0 < duration <= 60000 and mode in ("loop", "once")
           and sample["duration_ticks"] == duration and sample["playback"] == mode,
           "duration or playback mismatch")
    # Reduce integer ticks before converting to double. Redraws do not advance time.
    previous = max(0, ticks - 1)
    elapsed = (previous % duration if mode == "loop" else min(previous, duration))
    # Wrap the exact seam first. If quantizing the preceding fractional
    # step reaches duration, use the largest binary32 time still inside.
    elapsed += f32(alpha) if ticks else 0
    time = f32(elapsed % duration if mode == "loop" else min(elapsed, duration))
    if mode == "loop" and time == duration:
        bits = unpack("<I", pack("<f", time))[0]
        time = unpack("<f", pack("<I", bits - 1))[0]
    ensure(type(sample["completed_ticks"]) is int and sample["completed_ticks"] == ticks
           and near(sample["alpha"], alpha, 1e-7) and near(sample["time_ticks"], time, 2e-6),
           "clip clock mismatch")
    tracks = indexed(clip["tracks"])
    actual = indexed(sample["tracks"])
    values = {}
    for key, track in tracks.items():
        keys = track["keys"]
        expected = hermite(keys, time, duration)
        ensure(mode != "loop" or keys[0][1] == keys[-1][1], "open loop")
        ensure(actual[key].get("keys", len(keys)) == len(keys), "key count mismatch")
        ensure(near(actual[key]["value"], expected, 1e-6 if key[1] == "tx" else 2e-5),
               f"curve value mismatch for {key}")
        values[key] = expected
    return time, values


def verify(fixture, clip, report, data, ticks, ordinal, alpha=1.0):
    world = report["character_world"]
    ensure(type(clip["schema"]) is int and clip["schema"] == 1 and
           fixture["generation"] == clip["generation"] ==
           world["cache_generation"] == fixture_bytes(linked=True)[16:48].hex(),
           "clip schema or generation mismatch")
    ensure(type(ordinal) is int and ordinal in (0, 1) and world["selected_skin_ordinal"] == ordinal
           and world["root"] == 0 and world["pose_policy"] == "NativeJointClip",
           "skin, root or pose policy mismatch")
    ensure(require_vector(world["tint"], 4) == oracle.TINT and world["yaw_radians"] == 0,
           "unexpected tint or yaw")
    sample = world["pose_sample"]
    revision = sample["local_instance_revision"]
    ensure(sample["evaluated_skins"] == 2 and type(revision) is int and revision >= 1,
           "invalid published pose")
    time, values = sample_values(clip, sample, ticks, alpha)
    local, faces, moving = posed_mesh(fixture, ordinal, 0, child=(0, "z"))
    ensure(world["vertices"] == len(local), "vertex count mismatch")
    for i, dynamic in enumerate(moving):
        if dynamic:
            # X first, then Z at the child. Carry its offset through parent Y.
            p = rotate(local[i], fixture["child_pivot"], values[2, "rx"], "x")
            p = rotate(p, fixture["child_pivot"], values[2, "rz"], "z")
            x, y, z = rotate(p, fixture["pivot"], values[1, "ry"], "y")
            local[i] = (x + values[1, "tx"], y, z)

    extent = tuple(world["extent"])
    oracle.check_extent(extent)
    ensure(extent[0] <= 1024 and extent[1] <= 768, "extent outside preview limits")
    points = project(extent, world["observer_eye"], world["observer_target"], world["feet"], 0, local)
    pixels = read_pixels(data, extent, world["png"])
    result = compare(points, faces, moving, extent, pixels)
    ensure(result["observed_tint_pixels"] == world["png"]["tint_candidates"], "tint count mismatch")
    return dict(ordinal=ordinal, ticks=ticks, alpha=alpha, time_ticks=time,
                playback=clip["playback"], local_instance_revision=revision,
                tracks=[dict(node=n, channel=c, value=v) for (n, c), v in sorted(values.items())],
                png_sha256=world["png"]["sha256"], **result)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    create = commands.add_parser("generate")
    check = commands.add_parser("check")
    for cmd in (create, check):
        cmd.add_argument("fixture")
        cmd.add_argument("clip", type=Path)
    check.add_argument("report")
    check.add_argument("png")
    check.add_argument("--ticks", type=int, required=True)
    check.add_argument("--ordinal", type=int, choices=(0, 1), required=True)
    check.add_argument("--alpha", type=float, default=1.0)
    args = parser.parse_args()
    fixture = json.loads(read_bounded(args.fixture, 65536))
    if args.action == "generate":
        clip = generate(fixture)
        with args.clip.open("x", encoding="utf-8", newline="\n") as out:
            json.dump(clip, out, separators=(",", ":"))
            out.write("\n")
        return clip
    return verify(fixture, json.loads(read_bounded(args.clip, 65536)),
                  json.loads(read_bounded(args.report, 1048576)),
                  read_bounded(args.png, oracle.MAX_PNG), args.ticks, args.ordinal, args.alpha)


if __name__ == "__main__":
    try:
        print(json.dumps(main(), sort_keys=True))
    except (ValueError, KeyError, TypeError, OSError, ArithmeticError, SyntaxError) as error:
        sys.exit("Joint clip verification failed: " + str(error))
