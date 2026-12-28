"""Verify shoulder and first-person pick decisions from independent loopback v3 resumes."""
import argparse
import json
import math
from pathlib import Path
import subprocess
import tempfile
import time

from catalog_migration import canonical, files, preserved, slot_state
import group_resume as qa
from group_resume import check, identity, number
from session_stress import WIRE_VERSION, profile


START = 120
END = START + 24
HALF = 0.18
SIDES = ("right", "left")
ITEM = dict(id=1, kind=13, quality=47, fill_percent=62, water=0)


def spawn(side):
    check(side in SIDES, "unknown spawn side")
    return [0.8317 if side == "right" else -0.8317, 0, -3.1019]


def rules_for(side):
    data = profile(1)
    check(data["catalog"][0]["ground"]["half"] == [HALF]*3, "unexpected size of pick target")
    data["catalog"][0]["ground"].update(center=[0]*3, pivot=[0]*3, height=0)
    data["spawns"][0].update(position=spawn(side), yaw=0)
    return canonical(data).encode()


def request(view, tick, revision):
    check(view is None or view in SIDES, "unknown camera side")
    command = dict(yaw=0, pitch=-3000, third_person=view is not None,
                   ground=dict(action="pick", id=1, revision=revision))
    if view is not None:
        command["shoulder"] = view
    return canonical(dict(version=WIRE_VERSION, tick=tick, command=command)).encode()


def point(values):
    check(isinstance(values, list) and len(values) == 3 and
          all(type(v) in (float, int) and math.isfinite(v) for v in values), "invalid position")
    return values


def segment_distance(center, view):
    """Standing, clear space, no lean. Transform the point into the steady camera frame."""
    side = {"right": 1, "left": -1, None: 0}[view]
    x, y, z = center
    y -= 2.0 - 0.395 if side else 1.75
    yaw = math.radians(-5 * side)
    lateral = x * math.cos(yaw) + z * math.sin(yaw)
    forward = x * math.sin(yaw) - z * math.cos(yaw)
    # Rotate down 30 degrees. The 2 m boom has local proportions (±4, 1, -6).
    vertical = (math.sqrt(3) * y + forward) / 2
    depth = (math.sqrt(3) * forward - y) / 2
    if side:
        scale = 2 / math.sqrt(53)
        lateral -= side * 4 * scale
        vertical -= scale
        depth += 6 * scale
    reach = 6 if side else 4
    return math.hypot(lateral, vertical, max(0, -depth, depth - reach))


def check_target(center, side):
    # Inscribed and circumscribed spheres prove hit/miss for any final box rotation.
    for view in (side, "left" if side == "right" else "right", None):
        distance = segment_distance(center, view)
        if view == side:
            check(distance < HALF, f"target outside {side} pick segment: {distance:.9g} m")
        else:
            check(distance > math.sqrt(3) * HALF,
                  f"target too close to {view or 'first-person'} pick segment: {distance:.9g} m")


def receipt(actual, expected, source):
    if expected is None:
        check(actual is None, f"{source}: unexpected prior receipt")
        return
    check(isinstance(actual, list) and len(actual) == 3, f"{source}: missing pick receipt")
    check(number(actual[0]) == expected[0], f"{source}: wrong request tick {actual[0]}, expected {expected[0]}")
    check(number(actual[1]) == 1, f"{source}: wrong requested ID")
    check(actual[2] is expected[2], f"{source}: wrong pick decision, expected {expected[2]}")


def snapshot(frame, revision, expected, center):
    picked = expected is not None and expected[2]
    check(point(frame["position"]) == [0, 0, 0], "player moved")
    ground = frame.get("ground")
    check(isinstance(ground, dict), "missing ground snapshot")
    receipt(ground["last_request"], expected, "UDP/snapshot")
    check(number(frame["revision"]) == revision + int(picked), "wrong snapshot revision")
    check(number(ground["count"]) == int(not picked), "wrong ground count")
    sample = ground["sample"]
    if picked:
        check(sample is None, "picked instance still on ground")
    else:
        check(isinstance(sample, dict) and identity(sample) == ITEM, "ground identity or condition changed")
        check(point(sample["base"]) == center, "wire and saved centers differ")


def saved(state, revision, expected, original_body):
    picked = expected is not None and expected[2]
    receipt(state["ack"], expected, "v3")
    check(point(state["player"]["position"]) == [0, 0, 0], "saved player moved")
    kit = state["kit"]
    actual = number(kit["revision"]) - number(kit["projection"])
    check(actual == revision + int(picked), "wrong saved gameplay revision")
    check(number(kit["next_id"]) == 2, "unexpected instance issued")
    items, distant = kit["items"], kit["distant"]
    check(isinstance(items, list) and isinstance(distant, list) and len(items) + len(distant) == 1,
          "missing or duplicated inventory instance")
    record = (items or distant)[0]
    check(identity(record) == ITEM, "saved identity or condition changed")
    # Nearby may project a world instance into items. Only page 2 is personal here.
    check(number(record["place"]["page"]) == (2 if picked else 8) and (not picked or not distant),
          "wrong owner or page")
    physics = state["physics"]
    check(physics["active"] == [] and physics["pending"] == [], "unexpected active or pending body")
    bodies = [] if picked else [original_body]
    check(canonical(physics["sleeping"]) == canonical(bodies), "wrong sleeping bodies")


def run(host, rules, destination, *, resume=None, extra=(), exchange=None):
    """Use one new output per child. Compare every preexisting file byte for byte."""
    before = files(rules.parent)
    tick = START if resume is None else END
    steps = START if resume is None else END - START
    args = [*host, "--rules", rules, "--ticks", str(steps), "--checkpoint", destination, *extra]
    if resume is not None:
        args.extend(["--resume", resume])
    with qa.child(args) as (proc, output):
        deadline = time.monotonic() + 8
        observation = exchange(proc, deadline) if exchange else None
        proc.wait(timeout=qa.remaining(deadline))
    check(proc.returncode == 0, f"host exit {proc.returncode}: {output['stderr'][:240]!r}")
    after = files(rules.parent)
    preserved(before, after, destination)
    frame = json.loads(output["stdout"])
    check(number(frame["tick"]) == tick, f"wrong final snapshot, expected tick {tick}")
    return frame, slot_state(after[destination], before[rules], tick), observation


def prepare(host, root, side):
    rules = root / f"{side}.json"
    rules.write_bytes(rules_for(side))
    source = root / f"{side}.slot"
    frame, state, _ = run(host, rules, source)
    sleeping = state["physics"]["sleeping"]
    check(isinstance(sleeping, list) and len(sleeping) == 1, "expected one sleeping body at tick 120")
    body = sleeping[0]
    check(number(body["id"]) == 1 and body["asleep"] is True, "wrong initial body")
    anchor = point(body["fall"]["anchor"])
    check(math.dist(anchor, spawn(side)) < 1e-6, "wrong spawn anchor")
    center = point(body["fall"]["center"])
    check_target(center, side)
    revision = number(frame["revision"])
    saved(state, revision, None, body)
    snapshot(frame, revision, None, center)
    return rules, source, revision, body


def resume(host, seed, side, view, used):
    rules, source, revision, body = seed
    destination = source.with_name(f"{side}-{view or 'first'}.slot")
    center = body["fall"]["center"]
    with qa.seats(used) as pairs:
        peer, server = pairs[0]
        used.update((peer.getsockname(), server))
        args = ["--listen", f"{qa.LOOPBACK}:{server[1]}",
                "--peer", f"{qa.LOOPBACK}:{peer.getsockname()[1]}"]
        channel = {0: (peer, server)}

        def exchange(proc, deadline):
            first = qa.receive(channel, START, END, deadline, proc)[0]
            snapshot(first, revision, None, center)
            target = first["tick"] + qa.LEAD
            check(target < END, "first snapshot too late for pick")
            expected = [target, 1, side == view]
            peer.sendto(request(view, target, first["revision"]), server)
            # Verify the transition at the intended tick, not only a later repeated ack.
            frame = first
            while frame["tick"] < END:
                tick = frame["tick"]
                frame = qa.receive(channel, tick + 1, END, deadline, proc)[0]
                now = frame["tick"]
                check(not tick < target < now, f"missing UDP snapshot at request tick {target}")
                snapshot(frame, revision, expected if now >= target else None, center)
            return expected, frame

        frame, state, (expected, final) = run(host, rules, destination, resume=source,
                                              extra=args, exchange=exchange)
        check(canonical(frame) == canonical(final), "final UDP/stdout mismatch")
        saved(state, revision, expected, body)
        return state["ack"][2]


def exercise(host):
    outcomes = []
    used = set()
    with tempfile.TemporaryDirectory(prefix="shoulder-pick-") as temp:
        for side in SIDES:
            stage = f"{side} spawn"
            try:
                seed = prepare(host, Path(temp), side)
                for view in (*SIDES, None):
                    stage = f"{side} spawn, {view or 'first-person'} view"
                    outcomes.append(resume(host, seed, side, view, used))
            except (OSError, ValueError, KeyError, TypeError, IndexError, OverflowError,
                    subprocess.SubprocessError) as error:
                raise ValueError(f"{stage}: {error}") from error
    return dict(probes=len(outcomes), accepted=outcomes.count(True), rejected=outcomes.count(False))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("host", type=Path, help="path to native-host")
    args = parser.parse_args()
    try:
        print(canonical(exercise([args.host.resolve(strict=True)])))
    except (OSError, ValueError) as error:
        parser.exit(1, f"shoulder pick failed: {error}\n")


if __name__ == "__main__":
    main()
