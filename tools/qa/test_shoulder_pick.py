"""Synthetic loopback host for shoulder_pick. The oracle is a fixed table, not a ray."""
from copy import deepcopy
import hashlib
import json
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import unittest

import shoulder_pick as probe


CENTER_X = 0.832
# Distinct first ticks and revisions ensure a probe cannot hard-code the first reply.
CASES = {
    "right": (121, 5, {"right": True, "left": False, None: False}),
    "left": (123, 9, {"right": False, "left": True, None: False}),
}


def encode(data):
    return json.dumps(data, separators=(",", ":"), sort_keys=True).encode()


def archive(rules, state):
    # The outer file order is part of the v3 checksum reader's contract.
    image = encode(dict(schema=3, rules=list(hashlib.sha256(rules).digest()), regions=None, state=state))
    return b'{"session":' + image + b',"sha256":"' + hashlib.sha256(image).hexdigest().encode() + b'"}'


def sample(side):
    sign = 1 if side == "right" else -1
    return dict(id=1, kind=13, quality=47, fill_percent=62, water=0,
                base=[sign * CENTER_X, 0.18, -3.155], rotation=[0, 0, 0, 1])


def frame(side, tick, ack=None):
    taken = ack is not None and ack[2]
    ground = dict(count=0 if taken else 1, sample=None if taken else sample(side), last_request=ack)
    return dict(position=[0, 0, 0], tick=tick, revision=CASES[side][1] + int(taken), ground=ground)


def state(side, tick, ack=None):
    snap = frame(side, tick, ack)
    taken = snap["ground"]["count"] == 0
    item = sample(side)
    center = item.pop("base")
    item.pop("rotation")
    item["place"] = dict(page=2 if taken else 8, cell=[0, 0])
    kit = dict(revision=snap["revision"] + 3, projection=3, next_id=2,
               items=[item] if taken else [], distant=[] if taken else [item])
    anchor = [0.8317 if side == "right" else -0.8317, 0, -3.1019]
    body = dict(id=1, asleep=True, fall=dict(anchor=anchor, center=center))
    physics = dict(active=[], pending=[], sleeping=[] if taken else [body])
    return dict(world=dict(tick=tick), player=dict(position=[0, 0, 0]), kit=kit, physics=physics, ack=ack)


def endpoint(value):
    ip, port = value.split(":")
    if ip != "127.0.0.1":
        raise ValueError("non-local address")
    return ip, int(port)


def respond(args, side, fault):
    first, revision, table = CASES[side]
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sock:
        sock.bind(endpoint(args["--listen"]))
        sock.settimeout(3)
        peer = endpoint(args["--peer"])

        def send(snap):
            sock.sendto(encode(dict(version=2, snapshot=snap)), peer)

        send(frame(side, first))
        raw, sender = sock.recvfrom(1201)
        packet = json.loads(raw)
        target = packet["tick"]
        view = packet["command"].get("shoulder")
        expected = dict(yaw=0, pitch=-3000, third_person=view is not None,
                        ground=dict(id=1, action="pick", revision=revision))
        if view is not None:
            expected["shoulder"] = view
        if (sender != peer or target not in (first + 5, first + 6) or
                encode(packet) != encode(dict(version=2, tick=target, command=expected))):
            raise ValueError("unexpected control packet")
        hit = table[view]
        if fault == "inverted":
            hit = not hit
        ack = [target, 1, hit]
        if fault == "wrong-tick":
            ack[0] += 1
        send(frame(side, target - 1))
        if fault != "lost-frame":
            send(frame(side, target, None if fault == "missing" else ack))
        final = frame(side, 144, ack)
        send(final)
        return final, state(side, 144, ack.copy())


def fixture(fault, argv):
    args = dict(zip(argv[::2], argv[1::2], strict=True))
    rules = Path(args["--rules"]).read_bytes()
    side = "right" if json.loads(rules)["spawns"][0]["position"][0] > 0 else "left"
    initial = state(side, 120)
    if "--resume" in args:
        source = Path(args["--resume"])
        if source.read_bytes() != archive(rules, initial) or args["--ticks"] != "24":
            raise ValueError("wrong starting checkpoint or duration")
        final, saved = respond(args, side, fault)
        if fault == "source":
            source.write_bytes(b"changed")
        if fault == "copy":
            saved["kit"]["items"][0]["id"] = 2
        if fault == "duplicate":
            saved["kit"]["items"] *= 2
        if fault == "ground-duplicate":
            saved["kit"]["items"].extend(saved["kit"]["distant"])
        if fault == "late-slot":
            saved["ack"][0] += 1
        if fault == "body":
            saved["physics"] = initial["physics"]
        if fault == "stdout":
            final["revision"] += 1
    else:
        if set(args) != {"--ticks", "--checkpoint", "--rules"} or args["--ticks"] != "120":
            raise ValueError("expected independent seed")
        final, saved = frame(side, 120), initial
    Path(args["--checkpoint"]).write_bytes(archive(rules, saved))
    print(encode(final).decode())


def host(fault="ok"):
    cmd = [sys.executable, "-B", "-S"]
    if sys.flags.optimize:
        cmd.append("-O")
    return [*cmd, str(Path(__file__).resolve()), "--fixture", fault]



class ShoulderPick(unittest.TestCase):
    def test_six_independent_resumes(self):
        from unittest.mock import patch

        with patch.object(probe, "request", wraps=probe.request) as sent:
            result = probe.exercise(host())
        self.assertEqual(result, dict(probes=6, accepted=2, rejected=4))
        self.assertEqual([call.args for call in sent.call_args_list], [
            ("right", 127, 5), ("left", 127, 5), (None, 127, 5),
            ("right", 129, 9), ("left", 129, 9), (None, 129, 9),
        ])

    def test_two_mirrored_inputs(self):
        for side, x in (("right", 0.8317), ("left", -0.8317)):
            data = json.loads(probe.rules_for(side))
            self.assertEqual(data["items"], [])
            self.assertEqual(data["spawns"], [dict(kind=13, position=[x, 0, -3.1019], yaw=0,
                                                   quality=47, fill_percent=62)])
            self.assertEqual(data["catalog"][0]["ground"],
                             dict(half=[0.18]*3, center=[0]*3, pivot=[0]*3, height=0))

    def test_displaced_center_despite_correct_replies(self):
        # Wire and v3 agree with one another and the spawn anchor has not moved.
        with self.assertRaisesRegex(ValueError, "right spawn: target outside"):
            probe.exercise(host("displaced"))

    def test_settled_center_against_world_space_reference(self):
        # Reference: project the supplied settled point onto each world-space
        # eye-to-endpoint segment. Mirror the whole setup, not the probe inputs.
        for sign, near, far in ((1, "right", "left"), (-1, "left", "right")):
            center = [sign * 0.8319767, 0.18029888, -3.1552365]
            probe.check_target(center, near)
            for view, expected in ((near, 0.027258952502), (far, 1.655680102467),
                                   (None, 0.860118583305)):
                self.assertAlmostEqual(probe.segment_distance(center, view), expected, delta=1e-10)

    def test_segments_stop_at_eye_and_reach(self):
        # Points on each extended line, exactly one metre outside either endpoint.
        for view, behind, beyond in (
                (None, [0, 2.25, 0.866025403784], [0, -0.75, -4.330127018922]),
                ("right", [1.282624449573, 3.167078859408, 2.052178767339],
                 [0.678791751132, -0.832921140592, -4.849660557964])):
            for center in (behind, beyond):
                self.assertAlmostEqual(probe.segment_distance(center, view), 1.0, delta=1e-10)

    def test_wire_controls_only(self):
        for side in ("left", "right", None):
            cmd = dict(ground=dict(id=1, revision=173, action="pick"), yaw=0, pitch=-3000,
                       third_person=side is not None)
            if side is not None:
                cmd["shoulder"] = side
            self.assertEqual(json.loads(probe.request(side, 130, 173)),
                             dict(version=2, tick=130, command=cmd))

    def test_reject_corrupt_process_results(self):
        # Keep each faulty child and its source in a separate temporary directory.
        for fault, view, expected in (
                ("inverted", "right", "wrong pick decision"),
                ("inverted", "left", "wrong pick decision"),
                ("missing", None, "missing pick receipt"),
                ("lost-frame", "left", "missing UDP snapshot"),
                ("wrong-tick", "right", "wrong request tick"),
                ("late-slot", None, "v3: wrong request tick"),
                ("copy", "right", "saved identity"),
                ("duplicate", "right", "duplicated inventory"),
                ("ground-duplicate", "left", "duplicated inventory"),
                ("body", "right", "sleeping bodies"),
                ("source", "left", "changed input"),
                ("stdout", None, "UDP/stdout")):
            with self.subTest(fault=fault, view=view), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                rules, source = root / "rules.json", root / "source.slot"
                rules.write_bytes(probe.rules_for("right"))
                initial = state("right", 120)
                source.write_bytes(archive(rules.read_bytes(), initial))
                seed = (rules, source, 5, initial["physics"]["sleeping"][0])
                with self.assertRaisesRegex(ValueError, expected):
                    probe.resume(host(fault), seed, "right", view, set())

    def test_missing_ack_is_not_a_miss(self):
        with self.assertRaisesRegex(ValueError, "prior receipt"):
            probe.receipt([119, 1, False], None, "v3")
        for wrong in (None, [], [127, 1, 0], [127, True, False], [126, 1, False], [127, 2, False]):
            with self.subTest(wrong=wrong), self.assertRaises(ValueError):
                probe.receipt(wrong, [127, 1, False], "v3")

    def test_revisions_and_saved_item_state(self):
        original = state("left", 120)["physics"]["sleeping"][0]
        for accepted in (False, True):
            ack = [129, 1, accepted]
            valid = state("left", 144, ack)
            bucket = "items" if accepted else "distant"
            probe.saved(valid, 9, ack, original)
            for key in ("id", "kind", "quality", "water", "fill_percent"):
                bad = deepcopy(valid)
                bad["kit"][bucket][0][key] += 1
                with self.subTest(key=key, accepted=accepted), self.assertRaisesRegex(ValueError, "identity"):
                    probe.saved(bad, 9, ack, original)
            for delta in (-1, 1):
                bad = deepcopy(valid)
                bad["kit"]["revision"] += delta
                with self.assertRaisesRegex(ValueError, "revision"):
                    probe.saved(bad, 9, ack, original)
            bad = deepcopy(valid)
            bad["kit"]["next_id"] += 1
            with self.assertRaisesRegex(ValueError, "issued"):
                probe.saved(bad, 9, ack, original)
            bad = deepcopy(valid)
            bad["kit"][bucket][0]["place"]["page"] = 8 if accepted else 2
            with self.assertRaisesRegex(ValueError, "page"):
                probe.saved(bad, 9, ack, original)

    def test_no_hidden_or_moved_bodies(self):
        ack = [127, 1, False]
        valid = state("right", 144, ack)
        original = valid["physics"]["sleeping"][0]
        for phase in ("active", "pending", "sleeping"):
            bad = deepcopy(valid)
            bad["physics"][phase].append(original)
            with self.subTest(phase=phase), self.assertRaises(ValueError):
                probe.saved(bad, 5, ack, original)
        moved = deepcopy(valid)
        moved["physics"]["sleeping"][0]["fall"]["center"][0] += 1
        with self.assertRaisesRegex(ValueError, "sleeping bodies"):
            probe.saved(moved, 5, ack, original)

    def test_reject_wrong_snapshot_before_and_after(self):
        for ack in (None, [127, 1, True], [127, 1, False]):
            good = frame("right", 130, ack)
            center = sample("right")["base"]
            for field in ("count", "position", "revision"):
                bad = deepcopy(good)
                if field == "count":
                    bad["ground"]["count"] += 1
                elif field == "position":
                    bad["position"][2] = 0.1
                else:
                    bad["revision"] += 1
                with self.subTest(ack=ack, field=field), self.assertRaises(ValueError):
                    probe.snapshot(bad, 5, ack, center)

    def test_child_deadline(self):
        from unittest.mock import patch

        slow = [sys.executable, "-B", "-S", "-c", "import time; time.sleep(20)"]
        with tempfile.TemporaryDirectory() as temp, patch.object(probe.qa, "remaining", return_value=0.05):
            with self.assertRaises(subprocess.TimeoutExpired):
                probe.prepare(slow, Path(temp), "right")

    def test_cli_failure_has_no_success_summary(self):
        with tempfile.TemporaryDirectory() as temp:
            missing = Path(temp) / "missing-host"
            run = subprocess.run([sys.executable, "-B", probe.__file__, missing],
                                 capture_output=True, timeout=5)
        self.assertEqual(run.returncode, 1)
        self.assertEqual(run.stdout, b"")
        self.assertIn(b"shoulder pick failed", run.stderr)
        self.assertIn(b"missing-host", run.stderr)


if __name__ == "__main__":
    if sys.argv[1:2] == ["--fixture"]:
        if sys.argv[2] == "displaced":
            CENTER_X = 0.1  # both output channels, unchanged CASES
        fixture(sys.argv[2], sys.argv[3:])
    else:
        unittest.main()
