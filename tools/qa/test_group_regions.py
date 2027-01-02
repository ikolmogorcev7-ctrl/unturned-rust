"""Independent numeric fixtures for the group region probe. No Rust host required."""
import argparse
from contextlib import ExitStack
from copy import deepcopy
import hashlib
import json
from pathlib import Path
import socket
import sys
import tempfile
import unittest

import group_regions as regions


def player_x(player, tick):
    if player == 500 or tick < 21 or tick >= 171:
        return 127.0
    if tick <= 46:
        return 127 + (tick - 20) * 4.5 / 60
    return 129 - max(0, tick - 144) * 4.5 / 60


def item(key):
    quality, fill = {1: (47, 62), 2: (73, 29)}[key]
    return dict(id=key, kind=13, quality=quality, fill_percent=fill, water=0, place=dict(page=8))


def motion(key, tick):
    # Iterate substeps, independent of the closed form used in the checker.
    x = -129 if key == 1 else 257
    y, vy = 4.75, 0
    if key == 2:
        for _ in range(4 * max(0, tick - 34)):
            vy -= 9.81 / 240
            vy -= vy / 480
            y += vy / 240
            if y <= 2.18:
                y, vy = 2.18, 0
                break
    return dict(id=key, fall=dict(anchor=[x, 4, 64], center=[x, y, 64], velocity=[0, vy, 0]))


def state(tick):
    physics = dict(pending=[motion(1, tick)], active=[], sleeping=[])
    phase = "pending" if tick < 35 else "active" if tick < 110 else "sleeping"
    physics[phase].append(motion(2, tick))
    kit = dict(revision=2, projection=0, items=[], distant=[item(1), item(2)])
    game = dict(world=dict(tick=tick), player=dict(position=[127, 0, 64]), kit=kit, physics=physics)
    guest = dict(id=101, player=dict(position=[player_x(101, tick), 0, 64]),
                 kit=dict(revision=0, projection=0, items=[], distant=[]))
    return dict(first=500, game=game, guests=[guest])


def frames(tick):
    key = 1 + tick % 2
    sample = dict(item(key), base=motion(key, tick)["fall"]["center"])
    ground = dict(count=2, sample=sample)
    return {p: dict(tick=tick, position=[player_x(p, tick), 0, 64],
                    revision=2 if p == 500 else 0, ground=ground) for p in (500, 101)}


def digest(raw):
    return list(hashlib.sha256(raw).digest())


def archive(tick, rules, index):
    image = dict(schema=5, rules=digest(rules), regions=digest(index), state=state(tick))
    raw = json.dumps(image, separators=(",", ":")).encode()
    return b'{"session":' + raw + b',"sha256":"' + hashlib.sha256(raw).hexdigest().encode() + b'"}'


class RegionalChecks(unittest.TestCase):
    def test_cells_masks_and_index(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            regions.inputs(root)
            rules = json.loads((root / "rules.json").read_bytes())
            self.assertEqual(rules["geometry"]["spawn"], [127, 0, 64])
            self.assertEqual([s["position"] for s in rules["spawns"]], [[-129, 4, 64], [257, 4, 64]])
            self.assertEqual([(x + 4096) // 128 for x in (-129, 127, 129, 257)], [30, 32, 33, 34])
            self.assertEqual(rules["geometry"]["box_colliders"], [])
            self.assertEqual(set(rules["geometry"]["terrain"]["heights"]), {0})
            raw = (root / "index.json").read_bytes()
            index = json.loads(raw)
            self.assertEqual(index["schema"], 1)
            self.assertEqual([r["key"]["x"] for r in index["regions"]], [33, 34])
            for entry in index["regions"]:
                x = entry["key"]["x"]
                data = (root / f"{x}-32.json").read_bytes()
                self.assertEqual(entry["sha256"], digest(data))
                cell = json.loads(data)
                self.assertEqual(cell["key"], dict(x=x, y=32))
                boxes = cell["colliders"]
                self.assertEqual([b["mask"] for b in boxes], [4, 1] if x == 33 else [1, 4])
                if x == 33:
                    self.assertLess(boxes[0]["bounds"]["max"][0], 129)
                    self.assertEqual(boxes[1]["bounds"]["min"][0], 129.4)
                else:
                    self.assertEqual([b["bounds"]["max"][1] for b in boxes], [3.5, 2])

    def test_absolute_steps_and_first_fall(self):
        for tick in (12, 34, 35, 56, 180):
            regions.Terminal(frames(tick)).saved(state(tick), tick)
        for tick in range(34, 57):
            fall = motion(2, tick)["fall"]
            y, vy = regions.free_fall(tick - 34)
            self.assertAlmostEqual(y, fall["center"][1], places=11)
            self.assertAlmostEqual(vy, fall["velocity"][1], places=11)

    def test_blocked_second_and_off_by_one(self):
        for actual, expected in ((34, 35), (34, 56), (35, 34), (55, 56), (57, 56)):
            with self.subTest(actual=actual, expected=expected), self.assertRaises(ValueError):
                regions.check_motion(state(actual)["game"]["physics"], expected)

    def test_bad_velocity_or_nonfinite_position(self):
        physics = state(35)["game"]["physics"]
        physics["active"][0]["fall"]["velocity"] = [0, 0, 0]
        with self.assertRaisesRegex(ValueError, "activation"):
            regions.check_motion(physics, 35)
        for bad in (float("nan"), float("inf"), True):
            with self.subTest(value=bad), self.assertRaisesRegex(ValueError, "vector"):
                regions.position(101, 34, [128.05, bad, 64])

    def test_absolute_tick_and_endpoint_identity(self):
        with self.assertRaisesRegex(ValueError, "absolute tick"):
            regions.Terminal(frames(56)).saved(state(44), 56)
        swapped = frames(56)
        swapped[500], swapped[101] = swapped[101], swapped[500]
        with self.assertRaisesRegex(ValueError, "slot/UDP"):
            regions.Terminal(swapped).saved(state(56), 56)

    def test_queue_order_and_first_body_must_remain_still(self):
        physics = state(12)["game"]["physics"]
        physics["pending"].reverse()
        with self.assertRaisesRegex(ValueError, "pending"):
            regions.check_motion(physics, 12)
        physics = state(180)["game"]["physics"]
        physics["pending"][0]["fall"]["center"][1] -= 0.1
        with self.assertRaisesRegex(ValueError, "item 1"):
            regions.check_motion(physics, 180)

    def test_physical_loss_duplication_and_identity(self):
        for ids in ([], [2, 2], [1], [3]):
            physics = state(56)["game"]["physics"]
            physics["active"] = [dict(motion(2, 56), id=i) for i in ids]
            with self.subTest(ids=ids), self.assertRaises(ValueError):
                regions.check_motion(physics, 56)
        physics = state(56)["game"]["physics"]
        physics["active"][0]["fall"]["anchor"] = [-129, 4, 64]
        with self.assertRaisesRegex(ValueError, "identity"):
            regions.check_motion(physics, 56)

    def test_inventory_loss_duplication_or_corruption(self):
        for records in ([item(1)], [item(2), item(2)], [item(1), dict(item(2), quality=99)]):
            saved = state(56)
            saved["game"]["kit"]["distant"] = records
            with self.assertRaises(ValueError):
                regions.Terminal(frames(56)).saved(saved, 56)
        saved = state(56)
        saved["guests"][0]["kit"]["items"] = [item(2)]
        with self.assertRaisesRegex(ValueError, "private copy"):
            regions.Terminal(frames(56)).saved(saved, 56)
        wire = frames(35)[101]
        wire["ground"]["sample"]["id"] = 1
        with self.assertRaisesRegex(ValueError, "wrong item"):
            regions.observe({}, 101, wire)

    def test_changed_player_order_or_wrong_port(self):
        saved = state(56)
        saved["first"], saved["guests"][0]["id"] = 101, 500
        with self.assertRaisesRegex(ValueError, "saved group"):
            regions.Terminal(frames(56)).saved(saved, 56)
        with self.assertRaisesRegex(ValueError, "player 500"):
            regions.observe({}, 500, frames(56)[101])

    def test_player_and_item_filters(self):
        for x in (127, 128.05, 129.7):  # frozen, blocked by ITEM, through PLAYER
            with self.assertRaises(ValueError):
                regions.position(101, 56, [x, 0, 64])
        for y in (0.18, 3.68, 4.75):
            with self.assertRaises(ValueError):
                regions.check_center(2, 180, [257, y, 64])
        with self.assertRaises(ValueError):
            regions.position(101, 180, [129, 0, 64])

    def test_foreign_manifest_refuses_without_writing(self):
        raw = archive(56, b"rules", b"index")
        with self.assertRaisesRegex(ValueError, "region digest"):
            regions.check_slot(raw, b"rules", b"index ", frames(56), 56)
        error = b"group region manifest mismatch"
        for unchanged, created, msg in ((False, False, error), (True, True, error), (True, False, b"bad")):
            with self.assertRaises(ValueError):
                regions.mismatch(1, b"", msg, unchanged, created)

    def test_partial_udp_overlap_and_divergence(self):
        trace = {(p, t): frame for t in (12, 25, 35, 55, 141, 150, 180)
                 for p, frame in frames(t).items()}
        replay = deepcopy(trace)
        replay[101, 151] = frames(151)[101]
        self.assertEqual(regions.compare(trace, replay), 14)
        replay[101, 35]["revision"] += 1
        with self.assertRaisesRegex(ValueError, "diverged"):
            regions.compare(trace, replay)
        del replay[101, 35]
        with self.assertRaisesRegex(ValueError, "no paired"):
            regions.compare(trace, replay)

    def test_same_parsed_session_with_different_file_bytes_is_distinguished(self):
        raw = archive(180, b"rules", b"index")
        with tempfile.TemporaryDirectory() as temp:
            a, b = Path(temp) / "direct", Path(temp) / "split"
            a.write_bytes(raw)
            b.write_bytes(raw)
            self.assertEqual(regions.matching_slot_sha256(a, b), hashlib.sha256(raw).hexdigest())
            b.write_bytes(raw + b" ")
            self.assertEqual(json.loads(raw), json.loads(b.read_bytes()))
            with self.assertRaisesRegex(ValueError, "slot bytes differ"):
                regions.matching_slot_sha256(a, b)

    def test_scripted_loopback_handoff(self):
        host = [sys.executable, "-B", "-O", Path(__file__).resolve(), "--fixture"]
        result = regions.exercise(host)
        points = result["checkpoints"]
        self.assertEqual([p["tick"] for p in points], [12, 34, 35, 56, 180])
        self.assertEqual([p["pending"] for p in points], [[1, 2], [1, 2], [1], [1], [1]])
        self.assertEqual((points[3]["x"], points[4]["x"], result["rejected"]), (129, 127, 2))
        self.assertAlmostEqual(points[3]["y"], 4.1229171623)


def fixture():
    """Only synthetic frames at milestones. Pace movement by commands, not by sleeping."""
    parser = argparse.ArgumentParser()
    for flag in ("rules", "regions", "save", "resume", "checkpoint"):
        parser.add_argument("--" + flag, type=Path)
    for flag in ("listen", "peer", "extra-seat"):
        parser.add_argument("--" + flag)
    parser.add_argument("--player-id", type=int, action="append")
    parser.add_argument("--workers", type=int)
    parser.add_argument("--ticks", type=int)
    args = parser.parse_args(sys.argv[2:])
    index = args.regions.read_bytes()
    start = 0
    if args.resume:
        saved = json.loads(args.resume.read_bytes())["session"]
        if saved["regions"] != digest(index):
            if not index.endswith(b" ") or saved["regions"] != digest(index[:-1]):
                sys.exit("expected a single changed byte")
            sys.exit("group region manifest mismatch")
        start = saved["state"]["game"]["world"]["tick"]
    if args.player_id != ([101, 500] if start else [500, 101]):
        sys.exit("unexpected CLI order")
    end = start + args.ticks

    def address(text):
        ip, port = text.split(":")
        if ip != "127.0.0.1":
            sys.exit("expected loopback")
        return ip, int(port)

    with ExitStack() as stack:
        peers = {}
        pairs = [(args.listen, args.peer), args.extra_seat.split("=")]
        for player, (local, remote) in zip(args.player_id, pairs):
            sock = stack.enter_context(socket.socket(socket.AF_INET, socket.SOCK_DGRAM))
            sock.bind(address(local))
            sock.settimeout(3)
            peers[player] = sock, address(remote)

        for tick in range(start + 1, end + 1):
            if 21 <= tick <= 56 or 145 <= tick <= 171:
                axis = 1000 if tick <= 56 else (-667 if tick == 171 else -1000)
                sock, remote = peers[101]
                data, source = sock.recvfrom(1201)
                expected = dict(version=2, tick=tick, command=dict(axes=[axis, 0]))
                if source != remote or json.loads(data) != expected:
                    sys.exit("wrong input")
            if tick % 5 == 0 or tick == end:
                for player, snap in frames(tick).items():
                    sock, remote = peers[player]
                    sock.sendto(json.dumps(dict(version=2, snapshot=snap)).encode(), remote)
        args.save.write_bytes(archive(end, args.rules.read_bytes(), index))
        print(json.dumps(list(frames(end).values())))


if __name__ == "__main__":
    if sys.argv[1:2] == ["--fixture"]:
        fixture()
    else:
        unittest.main()
