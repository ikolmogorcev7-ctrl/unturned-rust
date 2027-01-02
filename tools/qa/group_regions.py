"""Verify two loopback seats crossing a region seam and resuming a group slot."""
import argparse
from dataclasses import dataclass
import hashlib
import json
import math
from pathlib import Path
import subprocess
import tempfile
import time

import group_resume as qa
from group_resume import FIRST, GUEST, ORDER, REVERSED, check, number
from session_stress import profile


PLAYER, ITEM = 1, 4
ROW_Z = 64
WALL = 129.4
SHELF = 2
HALF = 0.18
# The first instance must remain ahead of the second in the initial pending queue.
ANCHORS = {1: [-129, 4, ROW_Z], 2: [257, 4, ROW_Z]}
ITEMS = {1: dict(id=1, kind=13, quality=47, fill_percent=62, water=0),
         2: dict(id=2, kind=13, quality=73, fill_percent=29, water=0)}
BEFORE, CROSS, AIR, END = 12, 34, 56, 180
COMMANDS = {**dict.fromkeys(range(21, 57), 1000),
            **dict.fromkeys(range(145, 171), -1000), 171: -667}


def collider(key, mask, left, right, bottom, top):
    bounds = dict(min=[left, bottom, ROW_Z - 2], max=[right, top, ROW_Z + 2])
    return dict(id=key, mask=mask, bounds=bounds)


def inputs(root):
    rules = profile(2)
    # Zero local offsets make UDP base and physical center directly comparable.
    rules["catalog"][0]["ground"] = dict(half=[HALF] * 3, center=[0] * 3, pivot=[0] * 3, height=HALF)
    for i, spawn in enumerate(rules["spawns"], 1):
        spawn.update(position=ANCHORS[i], quality=ITEMS[i]["quality"], fill_percent=ITEMS[i]["fill_percent"])
    terrain = dict(origin=[-192, 0], spacing=64, dimensions=[9, 3], heights=[0] * 27)
    rules["geometry"] = dict(spawn=[127, 0, ROW_Z], terrain=terrain,
                             box_colliders=[], triangle_colliders=[], ladders=[])
    (root / "rules.json").write_bytes(json.dumps(rules).encode())

    # Each query must pass through the other mask before reaching its own surface.
    cells = {
        33: [collider(1, ITEM, 128.45, 128.65, 0, 3),
             collider(2, PLAYER, WALL, 130, 0, 3)],
        34: [collider(1, PLAYER, 256, 260, 3.2, 3.5),
             collider(2, ITEM, 256, 260, 1.6, SHELF)],
    }
    entries = []
    for x, boxes in cells.items():
        key = dict(x=x, y=32)
        data = json.dumps(dict(schema=1, key=key, colliders=boxes)).encode()
        (root / f"{x}-32.json").write_bytes(data)
        entries.append(dict(key=key, sha256=list(hashlib.sha256(data).digest())))
    index = json.dumps(dict(schema=1, regions=entries)).encode()
    (root / "index.json").write_bytes(index)


def vector(values):
    check(isinstance(values, list) and len(values) == 3 and
          all(type(v) in (float, int) and math.isfinite(v) for v in values), "invalid vector")
    return values


def position(player, tick, point):
    # Independent of packet delivery: 4.5 m/s, 60 Hz, standing radius 0.4 m.
    x = 127
    if player == GUEST:
        x = min(WALL - 0.4, x + max(tick - 20, 0) * 0.075)
        x -= 0.075 * (min(max(tick - 144, 0), 26) + (0.667 if tick >= 171 else 0))
    check(math.dist(vector(point), [x, 0, ROW_Z]) <= 0.002, f"player {player} at {tick}: {point}")


def free_fall(steps):
    # Sum the geometric series for substeps with constant drag, before any contact.
    dt = 1 / 240
    ratio = 1 - 0.5 * dt
    speed = 9.81 * dt * ratio / (1 - ratio)
    n = 4 * steps
    loss = 1 - ratio ** n
    return 4.75 - speed * dt * (n - ratio * loss / (1 - ratio)), -speed * loss


def check_item(item):
    fields = qa.identity(item)
    key = fields["id"]
    check(ITEMS.get(key) == fields, f"wrong item or contents: {fields}")
    return key


def check_center(key, tick, point):
    x, y, z = vector(point)
    if key == 1 or tick <= AIR:
        steps = max(0, tick - CROSS) if key == 2 else 0
        height, _ = free_fall(steps)
        check(math.dist(point, [ANCHORS[key][0], height, ROW_Z]) < 0.0002,
              f"item {key} at {tick}: {point}, expected height {height}")
    elif tick >= 140:
        # A rotated cube's vertical half-extent ranges from h to sqrt(3)*h.
        check(256 < x < 260 and abs(z - ROW_Z) < 2 and
              SHELF + HALF - 0.01 <= y <= SHELF + math.sqrt(3) * HALF + 0.01,
              f"item missed ITEM support: {point}")


def check_motion(physics, tick):
    pending = [1, 2] if tick <= CROSS else [1]
    check([m["id"] for m in physics["pending"]] == pending, "wrong pending order or activation")
    phases = {}
    for phase in ("pending", "active", "sleeping"):
        for motion in physics[phase]:
            key = number(motion["id"])
            check(key in ANCHORS and key not in phases, "unexpected or duplicate body")
            phases[key] = phase
            fall = motion["fall"]
            check(vector(fall["anchor"]) == ANCHORS[key], "changed spawn identity")
            check_center(key, tick, fall["center"])
            velocity = vector(fall["velocity"])
            if key == 1 or tick <= CROSS:
                check(velocity == [0, 0, 0], "waiting body moved")
            elif tick <= AIR:
                _, vy = free_fall(tick - CROSS)
                check(phase == "active" and math.dist(velocity, [0, vy, 0]) < 0.0002,
                      f"wrong activation at {tick}: {velocity}")
            elif tick == END:
                check(math.dist(velocity, [0, 0, 0]) < 0.05, "still falling after return")
    check(phases.keys() == ANCHORS.keys(), "missing physical item")


@dataclass
class Terminal:
    """Match the saved order to endpoint identities, independently of CLI order."""
    frames: dict

    def saved(self, state, tick):
        game = state["game"]
        check(number(game["world"]["tick"]) == tick, "wrong absolute tick")
        guests = state["guests"]
        check(number(state["first"]) == FIRST and [number(g["id"]) for g in guests] == [GUEST],
              "wrong saved group")
        for player, seat in ((FIRST, game), (GUEST, guests[0])):
            point = seat["player"]["position"]
            position(player, tick, point)
            frame = self.frames[player]
            check(frame["position"] == point and frame["tick"] == tick, "slot/UDP mismatch")
            kit = seat["kit"]
            check(number(kit["revision"]) - number(kit["projection"]) == number(frame["revision"]),
                  "wrong seat revision")
            check(not kit["items"] and (player == FIRST or not kit["distant"]), "private copy")
        records = game["kit"]["distant"]
        check(sorted(check_item(item) for item in records) == [1, 2] and
              all(item["place"]["page"] == 8 for item in records), "wrong shared inventory")
        check_motion(game["physics"], tick)


def check_slot(raw, rules, index, frames, tick):
    qa.verify_slot(raw, hashlib.sha256(rules).digest(), Terminal(frames), tick)
    session = json.loads(raw)["session"]
    check(session["regions"] == list(hashlib.sha256(index).digest()), "wrong region digest")
    return session["state"]


def report_point(state):
    """Report observed values at the cuts, not the oracle's predictions."""
    game = state["game"]
    physics = game["physics"]
    phase, motion = next((name, m) for name in ("active", "pending", "sleeping")
                         for m in physics[name] if m["id"] == 2)
    return dict(tick=game["world"]["tick"], x=state["guests"][0]["player"]["position"][0],
                pending=[m["id"] for m in physics["pending"]], phase=phase,
                y=motion["fall"]["center"][1], vy=motion["fall"]["velocity"][1])


def observe(trace, player, frame):
    tick = number(frame["tick"])
    position(player, tick, frame["position"])
    ground = frame["ground"]
    check(number(ground["count"]) == 2, "wrong ground count")
    sample = ground["sample"]
    check_center(check_item(sample), tick, sample["base"])
    trace[player, tick] = frame


def drive(pairs, proc, deadline, start, end):
    """Send only absolute ticks in the eight-tick inbox. Never retime a late input."""
    commands = [(t, x) for t, x in COMMANDS.items() if start < t <= end]
    sent = 0
    trace, final = {}, {}
    pending = pairs.copy()
    minimum = start + 1
    while pending:
        frames = qa.receive(pending, minimum, end, deadline, proc)
        if GUEST in frames:
            now = frames[GUEST]["tick"]
            sock, server = pairs[GUEST]
            while sent < len(commands) and commands[sent][0] <= now + 7:
                tick, x = commands[sent]
                check(tick > now, f"missed input {tick} at {now}")
                packet = dict(version=2, tick=tick, command=dict(axes=[x, 0]))
                sock.sendto(json.dumps(packet).encode(), server)
                sent += 1
        for player, frame in frames.items():
            observe(trace, player, frame)
            if frame["tick"] == end:
                final[player] = frame
                del pending[player]
        minimum = min(frame["tick"] for frame in frames.values()) + 1
    check(sent == len(commands), "missing movement inputs")
    return trace, final


def run(host, root, used, end, source=None):
    order = REVERSED if source else ORDER
    start, saved = source if source else (0, None)
    slot = root / f"{start}-{end}.json"
    rules, index = root / "rules.json", root / "index.json"
    rule_bytes, index_bytes = rules.read_bytes(), index.read_bytes()
    args = [*host, "--rules", rules, "--regions", index, "--workers", "1",
            "--save", slot, "--ticks", str(end - start)]
    if saved:
        original = qa.read_slot(saved)
        args += ["--resume", saved]
    with qa.seats(used) as pairs:
        used.update(a for pair in qa.addresses(pairs, order).values() for a in pair)
        with qa.child([*args, *qa.endpoints(pairs, order)]) as (proc, output):
            deadline = time.monotonic() + 12
            try:
                trace, final = drive(dict(zip(order, pairs)), proc, deadline, start, end)
            except (ValueError, OSError) as exc:
                raise ValueError(f"group ticks {start + 1}..{end}: {exc}") from exc
            proc.wait(timeout=qa.remaining(deadline))
    check(proc.returncode == 0, f"host failed: {output['stderr'][:250]!r}")
    if saved:
        check(qa.read_slot(saved) == original, "host changed its source slot")
    qa.check_final(output["stdout"], final, end)
    check(qa.read_slot(rules) == rule_bytes and qa.read_slot(index) == index_bytes, "changed inputs")
    state = check_slot(qa.read_slot(slot), rule_bytes, index_bytes, final, end)
    return (end, slot), trace, state


def mismatch(status, out, err, unchanged, created):
    check(unchanged and not created, "foreign manifest changed or published a slot")
    check(status == 1 and not out.strip() and b"group region manifest mismatch" in err,
          f"expected manifest rejection, got {status}: {err[:250]!r}")


def reject(host, root, saved):
    original = qa.read_slot(saved)
    destination = root / "forbidden.json"
    # Keep path, parsed contents and cell files identical. Change only the bytes.
    index = root / "index.json"
    altered = index.read_bytes() + b" "
    index.write_bytes(altered)
    for output_args in (["--save", destination], ["--checkpoint", saved]):
        with qa.seats() as pairs:
            args = [*host, "--rules", root / "rules.json", "--regions", index,
                    "--workers", "1", "--ticks", "1", "--resume", saved, *output_args,
                    *qa.endpoints(pairs, REVERSED)]
            with qa.child(args) as (proc, output):
                proc.wait(timeout=5)
        mismatch(proc.returncode, output["stdout"], output["stderr"],
                 original == qa.read_slot(saved), destination.exists())
        check(index.read_bytes() == altered, "changed manifest on rejection")


def compare(direct, replay):
    for player in ORDER:
        common = {t for p, t in direct.keys() & replay.keys() if p == player}
        # Don't require delivery of any particular intermediate UDP datagram.
        for lo, hi in ((1, 12), (21, 33), (34, 46), (48, 56), (140, 144), (145, 170), (END, END)):
            check(any(lo <= t <= hi for t in common), f"no paired sample for {player} in {lo}..{hi}")
        for tick in sorted(common):
            check(direct[player, tick] == replay[player, tick], f"replay diverged for {player} at {tick}")
        check({direct[player, t]["ground"]["sample"]["id"] for t in common} == {1, 2},
              "both objects must reach both peers")
    return len(direct.keys() & replay.keys())


def matching_slot_sha256(first, second):
    actual = qa.read_slot(first)
    check(actual == qa.read_slot(second), "final group slot bytes differ")
    return hashlib.sha256(actual).hexdigest()


def exercise(host):
    with tempfile.TemporaryDirectory(prefix="group-regions-") as temp:
        root = Path(temp)
        inputs(root)
        used = set()
        whole, direct, reference = run(host, root, used, END)
        before, replay, start = run(host, root, used, BEFORE)
        points = [report_point(start)]
        # Branch from the earlier save twice. Neither probe needs to send a
        # command on the first resumed tick or receive a specific UDP sample.
        for tick in (CROSS, CROSS + 1):
            _, _, probe = run(host, root, used, tick, before)
            points.append(report_point(probe))
        air, middle, falling = run(host, root, used, AIR, before)
        split, tail, restored = run(host, root, used, END, air)
        points.extend((report_point(falling), report_point(restored)))
        replay.update(middle)
        replay.update(tail)
        compared = compare(direct, replay)
        check(reference == restored, "final group states differ")
        digest = matching_slot_sha256(whole[1], split[1])
        reject(host, root, air[1])
        return dict(players=ORDER, checkpoints=points, compared=compared,
                    final_sha256=digest, rejected=2)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("host", type=Path)
    try:
        print(json.dumps(exercise([parser.parse_args().host.resolve(strict=True)])))
    except (OSError, ValueError, KeyError, IndexError, TypeError, subprocess.SubprocessError) as error:
        parser.exit(1, f"group regions failed: {str(error)[:400]}\n")
