"""Generate and check the authored walk transition in the fixed observer preview.

Use Python with Pillow. The caller supplies simulation ticks, never frame-derived
joint values. See docs/contracts/NATIVE_JOINT_CLIP_V1.md for the fixed inputs.
"""
import argparse
import json
from pathlib import Path

from b2b2d_png_oracle import ensure, read_bounded, MAX_PNG
from verify_joint_clip import hermite
from verify_pose_swing import rotate
import walker_fixture as fixture
from world_verify import verify_bytes

EYE, AIM = (2.1, 1.35, 10.55), (0., .96, 9.)


def generate(prefix):
    data = fixture.fixture_bytes()
    generation = data[16:48].hex()
    idle, walk = fixture.clips(generation)
    for suffix, payload in ((".bin", data), (".idle.json", json.dumps(idle).encode()),
                            (".walk.json", json.dumps(walk).encode())):
        with Path(str(prefix) + suffix).open("xb") as output:
            output.write(payload)
    return generation


def pose(tick, weight):
    # The fixture has one rotation axis per joint and no angle wraps.
    # In this special case scalar angles give an independent reference
    # for quaternion interpolation in the client.
    channels = {}
    for clip, factor in zip(fixture.clips(""), (1 - weight, weight)):
        duration = clip["duration_ticks"]
        for track in clip["tracks"]:
            channel = track["channel"]
            ensure(channel in ("rx", "ry", "ty", "tz"), "unexpected fixture axis")
            node = track["node"]
            values = channels.setdefault(node, {})
            value = hermite(track["keys"], tick % duration, duration)
            values[channel] = values.get(channel, 0.) + factor * value
    points, faces, joints = fixture.geometry()
    result = []
    for point, owner in zip(points, joints, strict=True):
        node = owner
        while node != fixture.ROOT:
            node_id = node
            node, x, y, z = fixture.NODES[node_id]
            pivot = (x/1000, y/1000, z/1000)
            values = channels[node_id]
            ensure(not ("rx" in values and "ry" in values), "mixed rotation axes")
            for axis in ("x", "y"):
                if "r" + axis in values:
                    point = rotate(point, pivot, values["r" + axis], axis)
            px, py, pz = point
            point = (px, py + values.get("ty", 0.), pz + values.get("tz", 0.))
        result.append(point)
    for (_, *_, boot), expected in zip(fixture.SIDES, fixture.soles(tick, weight), strict=True):
        bottom = [p for p, q, j in zip(result, points, joints, strict=True)
                  if j == boot and q[1] == 0]
        ensure(len(bottom) == 8, "sole ring")
        for i in range(3):
            ensure(abs(sum(p[i] for p in bottom)/8 - expected[i]) < 1e-6, "sole contact")
    ensure(abs(min(p[1] for p in result)) < 1e-6, "no support or ground penetration")
    return result, faces


def check(report, png, tick):
    ensure(1 <= tick <= 30, "standing smoke ticks only")
    expected = min(tick, 30 - tick) / 15
    feet = (0., 0., 10. - min(tick, 15) * 7 / 60)
    world = report["character_world"]
    ensure(report["validation_enabled"] and report["validation_errors"] == 0 and
           world["validation_warnings"] == world["character_cleanup_losses"] == 0,
           "Vulkan validation")
    ensure(world["pose_policy"] == "NativeLocomotion" and world["yaw_radians"] == 0 and
           world["extent"] == [860, 360] and report["player"]["grounded"], "preview state")
    ensure(world["cache_generation"] == fixture.fixture_bytes()[16:48].hex(), "fixture identity")
    for seen, required in ((world["feet"], feet), (report["player"]["position"], feet),
                           (world["observer_eye"], EYE), (world["observer_target"], AIM)):
        ensure(all(abs(a-b) < 1e-5 for a, b in zip(seen, required, strict=True)), "placement")
    sample = world["pose_sample"]
    walk = sample["walk"]
    ensure(sample["completed_ticks"] == report["presented_frames"] == tick and
           sample["alpha"] == 1 and sample["bound_nodes"] == 13 and
           walk["fade_ticks"] == 15 and abs(walk["weight"] - expected) < 1e-6,
           "transition phase")
    ensure(sample["time_ticks"] == (tick if expected < 1 else None) and
           walk["time_ticks"] == (tick if expected > 0 else None), "clip clocks")
    stats = world["character_stats"]
    ensure(stats["completed_frames"] == stats["position_frame_uploads"] == tick and
           stats["index_uploads"] == 1, "mesh submissions")
    points, faces = pose(tick, expected)
    verified = verify_bytes(png, EYE, AIM, feet, 0., points, faces)
    ensure(verified["png_sha256"] == world["png"]["sha256"], "PNG hash")
    return dict(tick=tick, walk_weight=expected, gpu=report["gpu"],
                bbox_error_px=verified["bbox_max_error_pixels"],
                controls=verified["interior_grid_controls"], png_sha256=verified["png_sha256"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    sub.add_parser("generate").add_argument("prefix", type=Path)
    verify = sub.add_parser("check")
    verify.add_argument("report", type=Path)
    verify.add_argument("png", type=Path)
    verify.add_argument("tick", type=int)
    args = parser.parse_args()
    if args.action == "generate":
        print(generate(args.prefix))
    else:
        print(json.dumps(check(json.loads(read_bounded(args.report, 2**20)),
                               read_bounded(args.png, MAX_PNG), args.tick)))
