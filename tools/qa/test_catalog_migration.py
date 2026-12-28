"""Independent v3 CLI fixture and failure tests. Does not launch native-host."""
from copy import deepcopy
import hashlib
import json
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import unittest

import catalog_migration as probe


def encode(data):
    return json.dumps(data, separators=(",", ":")).encode()


def slot(profile, state):
    image = dict(schema=3, rules=list(hashlib.sha256(profile).digest()), regions=None, state=state)
    return encode(dict(session=image, sha256=hashlib.sha256(encode(image)).hexdigest()))


def state_at(tick, selected=True, spawn=True):
    held = 1 if selected else None
    own = dict(id=1, kind=13, quality=93, fill_percent=80, water=0, place=dict(page=2))
    other = dict(id=2, kind=13, quality=47, fill_percent=62, water=0, place=dict(page=8))
    kit = dict(in_hand=held, quick=dict(items=[1] + [None]*7, selected=held), items=[own],
               distant=[other] if spawn else [], next_id=3 if spawn else 2)
    physics = dict(active=[dict(id=2, velocity=[0, -0.5, 0])] if spawn else [],
                   sleeping=[], pending=[])
    return dict(world=dict(tick=tick), kit=kit, physics=physics, life=dict(food=73))


def frame(state):
    result = dict(tick=state["world"]["tick"], held=state["kit"]["in_hand"])
    if state["kit"]["distant"]:
        result["ground"] = dict(count=1, sample=state["kit"]["distant"][0])
    return result


def exchange(args):
    def address(option):
        ip, port = args[option].split(":")
        if ip != "127.0.0.1":
            raise ValueError("not loopback")
        return ip, int(port)

    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sock:
        sock.settimeout(3)
        sock.bind(address("--listen"))
        peer = address("--peer")
        sock.sendto(encode(dict(version=2, snapshot=frame(state_at(1, False)))), peer)
        data, sender = sock.recvfrom(1201)
        if sender != peer or json.loads(data) != dict(version=2, tick=7, command=dict(slot=2)):
            raise ValueError("unexpected input")
        state = state_at(48)
        sock.sendto(encode(dict(version=2, snapshot=frame(state))), peer)
        return state


def refuse(message):
    print(message, file=sys.stderr)
    return 1


def fixture(fault, argv):
    """Toy process. Unexpected arguments/errors must never count as a refusal."""
    args = dict(zip(argv[::2], argv[1::2], strict=True))
    data = Path(args["--rules"]).read_bytes()
    rules = json.loads(data)
    if "spawns" in rules and not all("ground" in r for r in rules["catalog"]):
        return refuse("invalid standalone profile")
    if "--resume" in args:
        source = Path(args["--resume"])
        image = json.loads(source.read_bytes())["session"]
        state = image["state"]
    if "--migrate-from-rules" in args:
        if argv[::2] != ["--migrate-from-rules", "--rules", "--resume", "--save"]:
            raise ValueError("migration takes exactly four options")
        target = Path(args["--save"])
        original = Path(args["--migrate-from-rules"]).read_bytes()
        if image["rules"] != list(hashlib.sha256(original).digest()):
            return refuse("unrelated" if fault == "foreign" else "session integrity, schema or rules mismatch")
        if target == source:
            return refuse("unrelated" if fault == "same-path" else "output conflicts with input")
        if target.exists():
            return refuse("unrelated" if fault == "occupied" else "refusing to overwrite an unrelated file")
        base = deepcopy(rules)
        added = base["catalog"].pop()
        if base != json.loads(original):
            return refuse("incompatible catalog extension")
        if "ground" not in added:
            return refuse("incompatible catalog extension: catalog[1].ground id=14")
        if fault == "state":
            state["life"]["food"] += 1
        if fault == "id":
            state["kit"]["distant"][0]["id"] = 14
        if fault != "missing":
            target.write_bytes(slot(data, state))
        print(json.dumps(dict(schema=3, tick=state["world"]["tick"], added=1)))
        return 0

    ticks = int(args["--ticks"])
    if "--resume" in args:
        if image["rules"] != list(hashlib.sha256(data).digest()):
            return refuse("session integrity, schema or rules mismatch")
        state["world"]["tick"] += ticks
        if fault == "next" and len(rules["catalog"]) == 2:
            state["life"]["food"] -= 1
    elif "--listen" in args:
        if ticks != 48:
            raise ValueError("wrong session length")
        state = exchange(args)
    else:
        state = state_at(ticks, selected=False, spawn="spawns" in rules)
    if "--save" in args:
        Path(args["--save"]).write_bytes(slot(data, state))
    print(json.dumps(frame(state)))
    return 0


def command(fault="ok"):
    return [sys.executable, "-B", "-S", Path(__file__).resolve(), "--fixture", fault]



class CatalogMigration(unittest.TestCase):
    def test_only_one_unused_physical_definition_added(self):
        old, new = probe.profiles()
        for name, variant in probe.incompatible_profiles(new).items():
            expected = deepcopy(new)
            if name == "size":
                expected["catalog"][0]["definition"]["size"] = [2, 1]
            elif name == "duration":
                expected["catalog"][0]["action"]["consume"]["ticks"] = 13
            elif name == "initial":
                expected["items"][0]["quality"] = 92
            self.assertNotEqual(new, variant)
            self.assertEqual(expected, variant)
        extra = new["catalog"].pop()
        self.assertEqual(old, new)
        self.assertEqual(extra["definition"]["id"], 14)
        self.assertEqual(extra["ground"], old["catalog"][0]["ground"])
        self.assertEqual(old["catalog"][0]["definition"]["id"], 13)
        self.assertEqual(old["catalog"][0]["action"]["consume"]["ticks"], 12)
        self.assertEqual([x["kind"] for x in old["items"] + old["spawns"]], [13, 13])
        self.assertEqual(old["shortcuts"][0], 1)

    def test_complete_run(self):
        report = probe.exercise(command())
        self.assertEqual([report[k] for k in ("schema", "tick", "added", "held", "ground", "next_tick")],
                         [3, 48, 1, 1, 2, 49])
        self.assertNotEqual(report["source_rules"], report["target_rules"])
        self.assertCountEqual(report["rejected"], ["old-with-B", "new-with-A", "size", "duration",
                                                   "initial", "foreign", "occupied", "same-path",
                                                   "missing-ground"])

    def test_success_exit_and_receipt_do_not_prove_publication(self):
        for fault, expected in (("id", "changed or duplicate"), ("state", "state changed"),
                                ("next", "next tick differs"), ("missing", "nonempty slot")):
            with self.subTest(fault=fault), self.assertRaisesRegex(ValueError, expected):
                probe.exercise(command(fault))

    def test_receipt_requires_three_integers(self):
        for raw in (b"", b"0", b"{}", b"[]", b"null",
                    encode(dict(schema=3, tick=48, added=0)),
                    encode(dict(schema=3, tick=48, added=True)),
                    encode(dict(schema=3, tick="48", added=1)),
                    encode(dict(schema=3, tick=49, added=1)),
                    encode(dict(schema=5, tick=48, added=1))):
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                probe.receipt(raw)

    def test_nested_checksum_and_exact_profile_bytes(self):
        raw = slot(b"rules", state_at(48))
        probe.slot_state(raw, b"rules", 48)
        for data, rules, tick in ((raw.replace(b'"food":73', b'"food":72'), b"rules", 48),
                                  (raw, b"rules ", 48), (raw, b"rules", 49)):
            with self.subTest(tick=tick, rules=rules), self.assertRaises(ValueError):
                probe.slot_state(data, rules, tick)

    def test_selection_counter_ground_and_physics_are_independent(self):
        for phase in ("active", "pending", "sleeping"):
            state = state_at(48)
            physics = state["physics"]
            physics[phase] = physics.pop("active")
            physics.setdefault("active", [])
            probe.check_instances(state)
            physics[phase][0]["id"] = 1
            with self.assertRaises(ValueError):
                probe.check_instances(state)
        for field in ("next_id", "in_hand", "selected"):
            state = state_at(48)
            kit = state["kit"]
            target = kit["quick"] if field == "selected" else kit
            target[field] = 2
            with self.subTest(field=field), self.assertRaises(ValueError):
                probe.check_instances(state)
        state = state_at(48)
        state["kit"]["items"].extend(state["kit"]["distant"])
        with self.assertRaises(ValueError):
            probe.check_instances(state)

    def test_every_file_is_protected_on_refusal(self):
        before = dict(source=b"original", other=b"unrelated")
        for after in (dict(before, source=b""), dict(before, other=b"replacement"),
                      dict(before, partial=b""), dict(source=b"original")):
            with self.subTest(after=after), self.assertRaises(ValueError):
                probe.preserved(before, after, None)
        with self.assertRaises(ValueError):
            probe.preserved(before, dict(before, new=b""), "new")
        with self.assertRaises(ValueError):
            probe.preserved(before, before, "source")

    def test_wrong_exit_or_unrelated_error_cannot_pass(self):
        with tempfile.TemporaryDirectory() as temp:
            for status, err in ((0, "incompatible catalog extension"), (1, "wrong command"),
                                (2, "incompatible catalog extension")):
                script = f"import sys; print({err!r},file=sys.stderr); sys.exit({status})"
                with self.subTest(status=status), self.assertRaisesRegex(ValueError, "rejection"):
                    probe.invoke([sys.executable, "-B", "-S", "-c", script], Path(temp), [],
                                 reject=(probe.INCOMPATIBLE,))

    def test_each_path_refusal_requires_its_own_diagnostic(self):
        for fault in ("foreign", "occupied", "same-path"):
            with self.subTest(fault=fault), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                a, b = probe.profiles()
                old = probe.write_rules(root, "a", a)
                new = probe.write_rules(root, "b", b)
                source = root / "old.slot"
                source.write_bytes(slot(old.read_bytes(), state_at(48)))
                with self.assertRaisesRegex(ValueError, "rejection: b'unrelated"):
                    probe.path_refusals(command(fault), old, new, source, root / "refused.slot")

    def test_empty_expected_reason_is_invalid(self):
        with tempfile.TemporaryDirectory() as temp:
            for reject in ((), (b"",)):
                with self.subTest(reject=reject), self.assertRaisesRegex(ValueError, "missing refusal"):
                    probe.invoke(command(), Path(temp), [], reject=reject)

    def test_deadline_stops_child(self):
        from unittest.mock import patch

        slow = [sys.executable, "-B", "-S", "-c", "import time; time.sleep(20)"]
        with tempfile.TemporaryDirectory() as temp, patch.object(probe, "remaining", return_value=0.05):
            with self.assertRaises(subprocess.TimeoutExpired):
                probe.invoke(slow, Path(temp), [])


if __name__ == "__main__":
    if sys.argv[1:2] == ["--fixture"]:
        try:
            sys.exit(fixture(sys.argv[2], sys.argv[3:]))
        except Exception as error:
            print(repr(error), file=sys.stderr)
            sys.exit(70)
    unittest.main()
