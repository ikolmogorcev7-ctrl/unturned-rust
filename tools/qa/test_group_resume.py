"""Synthetic fixtures only. No installed host or game files needed."""
import argparse
from contextlib import ExitStack
import hashlib
import json
from pathlib import Path
import socket
import sys
import tempfile
import time
import unittest
from unittest.mock import Mock

import group_resume as qa


ITEM = dict(id=19, kind=13, quality=47, fill_percent=62, water=0)
RULES = bytes(range(32))


def state(tick, owner):
    # Independent example: a projection update does not increment a gameplay revision.
    def kit(player):
        held = [dict(ITEM, place=dict(page=2))] if owner == player else []
        ground = [dict(ITEM, place=dict(page=8))] if player == 500 and owner is None else []
        revision = {None: (1, 0), 500: (2, 0), 101: (3, 1)}[owner][player == 101]
        return dict(items=held, distant=ground, projection=4, revision=revision + 4)

    physics = dict(active=[], pending=[], sleeping=[dict(id=19)] if owner is None else [])
    first, guest = {None: (None, None), 500: ([27, 19, True], [27, 19, False]),
                    101: ([167, 19, True], [281, 19, True])}[owner]
    game = dict(world=dict(tick=tick), kit=kit(500), physics=physics, ack=first)
    return dict(first=500, game=game, guests=[dict(id=101, kit=kit(101), ack=guest)])


def archive(saved, rules=RULES):
    session = dict(schema=5, rules=list(rules), state=saved)
    raw = json.dumps(session, separators=(",", ":")).encode()
    return b'{"session":' + raw + b',"sha256":"' + hashlib.sha256(raw).hexdigest().encode() + b'"}'


class ResumeChecks(unittest.TestCase):
    def setUp(self):
        self.expected = qa.Expected(ITEM, {500: 2, 101: 0},
                                    {500: [27, 19, True], 101: [27, 19, False]}, 500)
        self.saved = state(160, 500)
        self.frames = {
            p: dict(tick=160, revision=self.expected.revisions[p],
                    ground=dict(count=0, sample=None, last_request=list(ack)))
            for p, ack in self.expected.receipts.items()
        }

    def test_loss_and_two_owners(self):
        carried = self.saved["game"]["kit"]["items"]
        for copies in (0, 2):
            saved = state(160, 500)
            if copies:
                saved["guests"][0]["kit"]["items"] = carried
            else:
                saved["game"]["kit"]["items"] = []
            with self.subTest(copies=copies), self.assertRaises(ValueError):
                self.expected.saved(saved, 160)

    def test_stale_ground_record_or_body(self):
        for bucket in ("active", "sleeping", "pending", "distant"):
            game = state(160, 500)["game"]
            (game["kit"] if bucket == "distant" else game["physics"])[bucket].append(dict(id=19))
            with self.subTest(bucket=bucket), self.assertRaises(ValueError):
                self.expected.saved(dict(self.saved, game=game), 160)

    def test_each_field_and_location(self):
        for key in ITEM:
            saved = state(160, 500)
            saved["game"]["kit"]["items"][0][key] += 1
            with self.subTest(key=key), self.assertRaises(ValueError):
                self.expected.saved(saved, 160)
        self.saved["game"]["kit"]["items"][0]["place"]["page"] = 8
        with self.assertRaises(ValueError):
            self.expected.saved(self.saved, 160)

    def test_order_in_file_and_on_wire(self):
        self.saved["first"], self.saved["guests"][0]["id"] = 101, 500
        with self.assertRaisesRegex(ValueError, "order"):
            self.expected.saved(self.saved, 160)
        with self.assertRaisesRegex(ValueError, "stdout/UDP"):
            qa.check_final(json.dumps([self.frames[101], self.frames[500]]), self.frames, 160)
        with self.assertRaisesRegex(ValueError, "revision"):
            self.expected.snapshot(500, self.frames[101])

    def test_reverse_both_lists_does_not_move_players(self):
        with qa.seats() as pairs:
            old = qa.addresses(pairs, (500, 101))
            moved = qa.addresses(pairs, (101, 500))
            qa.check_move(old, moved)
            for unchanged in (qa.addresses(pairs[::-1], (101, 500)),
                              {**moved, 101: (moved[101][0], old[101][1])},
                              {**moved, 500: (old[500][0], moved[500][1])}):
                with self.assertRaisesRegex(ValueError, "endpoint reused"):
                    qa.check_move(old, unchanged)

    def test_a_late_contest_cannot_succeed_on_a_previous_receipt(self):
        with self.assertRaisesRegex(ValueError, "missed command window"):
            qa.issue({}, self.expected, {500: dict(tick=154), 101: dict(tick=153)},
                     "nearby", (101, 500), 500, 160)

    def test_guest_must_acknowledge_loss_at_the_same_tick(self):
        for ack in (None, [27, 19, True], [26, 19, False], [27, 20, False], [27, 19, 0]):
            self.frames[101]["ground"]["last_request"] = ack
            with self.subTest(ack=ack), self.assertRaises(ValueError):
                self.expected.snapshot(101, self.frames[101])
            self.saved["guests"][0]["ack"] = ack
            with self.subTest(saved_ack=ack), self.assertRaises(ValueError):
                self.expected.saved(self.saved, 160)

    def test_stale_tick_hash_or_rules(self):
        good = archive(self.saved)
        qa.verify_slot(good, RULES, self.expected, 160)
        for raw in (archive(state(159, 500)), archive(self.saved, RULES[::-1]),
                    good.replace(b'"schema":5', b'"schema":4'), good[:-8]):
            with self.assertRaises(ValueError):
                qa.verify_slot(raw, RULES, self.expected, 160)

    def test_bad_socket_version_length_and_stale_tick(self):
        frame = dict(version=2, snapshot=dict(tick=161))
        exited = Mock()
        exited.poll.return_value = 0
        with qa.seats() as pairs:
            peer, _ = pairs[0]
            sender, _ = pairs[1]
            source = sender.getsockname()
            for packet, expected_source, reason in (
                (json.dumps(frame).encode(), pairs[0][1], "source"),
                (json.dumps(dict(frame, version=1)).encode(), source, "version"),
                (b"x" * 1201, source, "size"),
                (json.dumps(frame).encode(), source, "past end"),
                (json.dumps(dict(frame, snapshot=dict(tick=20))).encode(), source, "exited"),
            ):
                sender.sendto(packet, peer.getsockname())
                with self.subTest(reason=reason), self.assertRaisesRegex(ValueError, reason):
                    qa.receive({500: (peer, expected_source)}, 21, 160, time.monotonic() + 2, exited)

    def test_rejection_must_be_specific_and_leave_slot_intact(self):
        error = b"group player ids do not match"
        for status, out, err, after in ((1, b"", error, b"changed"), (0, b"", error, b"x"),
                                        (1, b"[]", error, b"x"), (1, b"", b"bad file", b"x")):
            with self.assertRaises(ValueError):
                qa.check_rejection(status, out, err, b"x", after)

    def test_sibling_temp_does_not_count_as_publication(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / "slot"
            path.with_suffix(".tmp").write_bytes(archive(self.saved))
            with qa.child([sys.executable, "-B", "-c", "import time; time.sleep(20)"]) as (proc, _):
                with self.assertRaises(TimeoutError):
                    qa.published(path, proc, time.monotonic() + 0.05)
            self.assertIsNotNone(proc.poll())

    def test_bounded_output(self):
        for pipe in ("stdout", "stderr"):
            command = [sys.executable, "-B", "-c", f"import sys; sys.{pipe}.write('x'*66000)"]
            with self.assertRaisesRegex(ValueError, "too large"):
                with qa.child(command) as (proc, _):
                    proc.wait(timeout=5)

    def test_two_real_loopback_peers_with_scripted_host(self):
        result = qa.exercise([sys.executable, "-B", "-O", Path(__file__).resolve(), "--fixture"])
        self.assertEqual((result["winner"], result["owner"]), (500, 101))
        self.assertEqual((result["claim_tick"], result["drop_tick"], result["pickup_tick"]),
                         (27, 167, 281))
        self.assertEqual((result["checkpoint"], result["recovered"]), (320, 332))
        rules = hashlib.sha256(json.dumps(qa.profile(1)).encode()).digest()
        for field, tick in (("checkpoint", 320), ("recovered", 332)):
            expected = hashlib.sha256(archive(state(tick, 101), rules)).hexdigest()
            self.assertEqual(result[field + "_sha256"], expected)
        self.assertEqual(result["sha256"], result["checkpoint_sha256"])
        self.assertNotEqual(result["checkpoint_sha256"], result["recovered_sha256"])
        self.assertEqual(result["control_tick"], 27)
        self.assertEqual(result["control_winner"], 500)


def fixture():
    """Answer only the milestones in the handoff. No simulation or real host."""
    parser = argparse.ArgumentParser()
    for flag in ("rules", "save", "resume", "checkpoint"):
        parser.add_argument("--" + flag, type=Path)
    for flag in ("listen", "peer", "extra-seat"):
        parser.add_argument("--" + flag)
    for flag in ("ticks", "workers", "checkpoint-interval"):
        parser.add_argument("--" + flag, type=int)
    parser.add_argument("--player-id", type=int, action="append")
    options = parser.parse_args(sys.argv[2:])
    start = 0
    if options.resume:
        saved = json.loads(options.resume.read_bytes())["session"]["state"]
        start = saved["game"]["world"]["tick"]
    if options.player_id in ([500, 999], [500, 500]):
        sys.exit("group player ids do not match")
    control = start == 20 and options.ticks == 40
    if options.player_id != ([101, 500] if start and not control else [500, 101]):
        sys.exit("wrong CLI order")

    def address(text):
        ip, port = text.split(":")
        if ip != "127.0.0.1":
            sys.exit("unexpected address")
        return ip, int(port)

    with ExitStack() as stack:
        peers = {}
        pairs = [(options.listen, options.peer), options.extra_seat.split("=")]
        for player, (local, remote) in zip(options.player_id, pairs):
            sock = stack.enter_context(socket.socket(socket.AF_INET, socket.SOCK_DGRAM))
            sock.bind(address(local))
            sock.settimeout(3)
            peers[player] = sock, address(remote)

        def send(tick):
            frames = []
            for player in (500, 101):
                revision, ack = (1, None) if player == 500 else (0, None)
                if tick >= 27:
                    revision, ack = (2 if player == 500 else 0), [27, 19, player == 500]
                if tick >= 167 and player == 500:
                    revision, ack = 3, [167, 19, True]
                if tick >= 281 and player == 101:
                    revision, ack = 1, [281, 19, True]
                ground = tick < 27 or 167 <= tick < 281
                snap = dict(tick=tick, revision=revision,
                            ground=dict(count=int(ground), sample=ITEM if ground else None,
                                        last_request=ack))
                sock, remote = peers[player]
                sock.sendto(json.dumps(dict(version=2, snapshot=snap)).encode(), remote)
                frames.append(snap)
            return frames

        def request(player, tick, action, revision):
            sock, remote = peers[player]
            raw, source = sock.recvfrom(1201)
            ground = dict(id=19, action=action, revision=revision)
            if source != remote or json.loads(raw) != dict(version=2, tick=tick, command=dict(ground=ground)):
                sys.exit("unexpected command")

        send(start + 1)
        if start == 20:
            request(101, 27, "nearby", 0)
            request(500, 27, "nearby", 1)
            send(27)
        if start == 160:
            request(500, 167, "drop", 2)
            send(167)
            send(275)
            request(101, 281, "nearby", 0)
            send(281)
        digest = hashlib.sha256(options.rules.read_bytes()).digest()
        if options.checkpoint:
            data = archive(state(start + options.checkpoint_interval, 101), digest)
            temp = options.checkpoint.with_suffix(".tmp")
            temp.write_bytes(data)
            temp.replace(options.checkpoint)
            time.sleep(15)  # parent must interrupt us instead of waiting for normal exit
            sys.exit("missed interruption")
        end = start + options.ticks
        owner = {20: None, 60: 500, 160: 500, 332: 101}[end]
        options.save.write_bytes(archive(state(end, owner), digest))
        print(json.dumps(send(end)))


if __name__ == "__main__":
    if sys.argv[1:2] == ["--fixture"]:
        fixture()
    else:
        unittest.main()
