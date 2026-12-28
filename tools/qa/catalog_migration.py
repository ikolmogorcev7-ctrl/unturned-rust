"""Black-box v3 catalog migration check. Only temporary numeric profiles and loopback."""
import argparse
from contextlib import ExitStack
from copy import deepcopy
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import time

from group_resume import LOOPBACK, check, child, identity, number, read_slot, receive, remaining, seats
from session_stress import WIRE_VERSION, profile


TICK = 48
CARRIED = dict(id=1, kind=13, quality=93, fill_percent=80, water=0)
GROUND = dict(id=2, kind=13, quality=47, fill_percent=62, water=0)
INCOMPATIBLE = b"incompatible catalog extension"
MISMATCH = b"session integrity, schema or rules mismatch"


def profiles():
    old = profile(1)
    old["catalog"][0]["action"] = dict(consume=dict(ticks=12, effect=dict(food=3)))
    old["items"] = [dict(CARRIED, place=dict(page=2, cell=[0, 0]))]
    old["shortcuts"][0] = 1
    new = deepcopy(old)
    new["catalog"].append(dict(definition=dict(id=14, size=[1, 1]), usable=False,
                               ground=deepcopy(old["catalog"][0]["ground"])))
    return old, new


def incompatible_profiles(new):
    resized = deepcopy(new)
    resized["catalog"][0]["definition"]["size"] = [2, 1]
    duration = deepcopy(new)
    duration["catalog"][0]["action"]["consume"]["ticks"] = 13
    initial = deepcopy(new)
    initial["items"][0]["quality"] = 92
    return {"size": resized, "duration": duration, "initial": initial}


def canonical(value):
    # Compare every field, including booleans vs integers and the sign of zero.
    return json.dumps(value, sort_keys=True, allow_nan=False, separators=(",", ":"))


def slot_state(raw, rules, tick):
    # Use the exact nested bytes emitted by serde_json, not a Python float roundtrip.
    doc = json.loads(raw)
    prefix = b'{"session":'
    body, separator, _ = raw[len(prefix):].rpartition(b',"sha256":')
    check(raw.startswith(prefix) and separator and hashlib.sha256(body).hexdigest() == doc["sha256"],
          "wrong slot checksum")
    session = doc["session"]
    check(number(session["schema"]) == 3 and session["regions"] is None, "expected standalone v3")
    check(isinstance(session["rules"], list) and
          [number(byte) for byte in session["rules"]] == list(hashlib.sha256(rules).digest()),
          "wrong rules binding")
    state = session["state"]
    check(number(state["world"]["tick"]) == tick, f"expected absolute tick {tick}")
    return state


def check_instances(state):
    kit = state["kit"]
    quick = kit["quick"]
    check(number(kit["in_hand"]) == number(quick["selected"]) == number(quick["items"][0]) == 1,
          "selection or shortcut changed")
    check(number(kit["next_id"]) == 3, "unexpected instance counter")
    carried, ground = [], []
    for bucket in ("items", "distant"):
        for record in kit[bucket]:
            page = number(record["place"]["page"])
            if page == 8:
                ground.append(identity(record))
            else:
                check(page == 2 and bucket == "items", "wrong personal location")
                carried.append(identity(record))
    check(carried == [CARRIED] and ground == [GROUND], "missing, changed or duplicate item")
    physics = state["physics"]
    ids = [number(m["id"]) for phase in ("active", "pending", "sleeping") for m in physics[phase]]
    check(ids == [2], "wrong physical instance")


def snapshot(raw, tick):
    frame = json.loads(raw)
    check(number(frame["tick"]) == tick and number(frame["held"]) == 1, "wrong tick or held item")
    ground = frame["ground"]
    check(number(ground["count"]) == 1 and identity(ground["sample"]) == GROUND, "wrong ground item")
    return frame


def receipt(raw):
    report = json.loads(raw)
    check(isinstance(report, dict) and
          [number(report.get(k)) for k in ("schema", "tick", "added")] == [3, TICK, 1],
          "wrong migration receipt")


def files(root):
    # All entries belong to this temporary test. Include unrelated destinations
    # and check that failed commands did not leave a partial publication.
    return {path: read_slot(path) for path in root.iterdir()}


def preserved(before, after, created):
    if created is not None:
        check(created not in before and after.get(created), "expected a new, nonempty slot")
    check({p: data for p, data in after.items() if p != created} == before,
          "changed input, overwritten destination or unexpected file")


def invoke(host, root, args, *, create=None, reject=None, equip_ticks=None):
    """Only the initial ordinary session receives a command on a local socket."""
    if reject is not None:
        check(reject and all(reject), "missing refusal diagnostic")
    before = files(root)
    with ExitStack() as stack:
        if equip_ticks is not None:
            peer, server = stack.enter_context(seats())[0]
            args = [*args, "--listen", f"{LOOPBACK}:{server[1]}",
                    "--peer", f"{LOOPBACK}:{peer.getsockname()[1]}"]
        with child([*host, *args]) as (proc, output):
            deadline = time.monotonic() + 8
            if equip_ticks is not None:
                pairs = {0: (peer, server)}
                first = receive(pairs, 1, TICK, deadline, proc)[0]
                target = first["tick"] + 6
                check(first["held"] is None and target + equip_ticks < TICK, "no selection window")
                packet = dict(version=WIRE_VERSION, tick=target, command=dict(slot=2))
                peer.sendto(json.dumps(packet).encode(), server)
                final = receive(pairs, TICK, TICK, deadline, proc)[0]
            proc.wait(timeout=remaining(deadline))

    preserved(before, files(root), create)
    out, err = output["stdout"], output["stderr"]
    if reject is not None:
        check(proc.returncode == 1 and not out.strip() and err.strip() and
              all(message in err for message in reject), f"expected specific rejection: {err[:250]!r}")
    else:
        check(proc.returncode == 0, f"host failed: {err[:250]!r}")
        if equip_ticks is not None:
            check(canonical(final) == canonical(json.loads(out)), "UDP/stdout disagreement")
    return out


def write_rules(root, name, data):
    path = root / (name + ".json")
    path.write_bytes(canonical(data).encode())
    return path


def migrate(host, old, new, source, destination, reject=None):
    args = ["--migrate-from-rules", old, "--rules", new, "--resume", source, "--save", destination]
    return invoke(host, source.parent, args, create=destination if reject is None else None, reject=reject)


def advance(host, rules, source, output):
    args = ["--rules", rules, "--resume", source, "--save", output, "--ticks", "1"]
    frame = snapshot(invoke(host, rules.parent, args, create=output), TICK + 1)
    state = slot_state(read_slot(output), read_slot(rules), TICK + 1)
    check_instances(state)
    return frame, state


def positive(host, old, new):
    root = old.parent
    source, destination = root / "old.slot", root / "new.slot"
    args = ["--rules", old, "--ticks", str(TICK), "--save", source]
    duration = json.loads(read_slot(old))["catalog"][0]["equip_ticks"]
    snapshot(invoke(host, root, args, create=source, equip_ticks=duration), TICK)
    initial = slot_state(read_slot(source), read_slot(old), TICK)
    check_instances(initial)

    receipt(migrate(host, old, new, source, destination))
    migrated = slot_state(read_slot(destination), read_slot(new), TICK)
    check_instances(migrated)
    check(canonical(initial) == canonical(migrated), "state changed during migration")

    control = advance(host, old, source, root / "control.slot")
    resumed = advance(host, new, destination, root / "continued.slot")
    check(canonical(control) == canonical(resumed), "next tick differs after migration")
    return source, destination, resumed[0]



def standalone(host, rules, save=None):
    args = ["--rules", rules, "--ticks", "1"]
    if save is not None:
        args += ["--save", save]
    frame = json.loads(invoke(host, rules.parent, args, create=save))
    check(number(frame["tick"]) == 1, "profile must be valid on its own")
    if save is not None:
        slot_state(read_slot(save), read_slot(rules), 1)


def path_refusals(host, old, new, source, unused):
    root = old.parent
    # Identical parsed values, different exact bytes. Only the binding should fail.
    foreign = root / "foreign.json"
    foreign.write_bytes(read_slot(old) + b" ")
    occupied = root / "occupied.slot"
    occupied.write_bytes(b"unrelated file\n")
    migrate(host, foreign, new, source, unused, (MISMATCH,))
    migrate(host, old, new, source, occupied, (b"refusing to overwrite an unrelated file",))
    migrate(host, old, new, source, source, (b"output conflicts with input",))
    return ["foreign", "occupied", "same-path"]


def refusals(host, old, new, source, destination):
    root = old.parent
    b = json.loads(read_slot(new))
    unused = root / "refused.slot"
    rejected = []
    for label, rules, slot in (("old-with-B", new, source), ("new-with-A", old, destination)):
        args = ["--rules", rules, "--resume", slot, "--ticks", "1", "--save", unused]
        invoke(host, root, args, reject=(MISMATCH,))
        rejected.append(label)

    for label, data in incompatible_profiles(b).items():
        variant = write_rules(root, label, data)
        standalone(host, variant)
        migrate(host, old, variant, source, unused, (INCOMPATIBLE,))
        rejected.append(label)

    rejected.extend(path_refusals(host, old, new, source, unused))

    # Even spawns=[] requires physical ground. Omit the field from both inputs
    # to isolate the migration guard from the normal profile validation.
    plain, incomplete = json.loads(read_slot(old)), deepcopy(b)
    del plain["spawns"], incomplete["spawns"], incomplete["catalog"][1]["ground"]
    empty = root / "no-spawns.slot"
    base = write_rules(root, "no-spawns", plain)
    extra = write_rules(root, "missing-ground", incomplete)
    standalone(host, base, empty)
    standalone(host, extra)
    migrate(host, base, extra, empty, unused, (INCOMPATIBLE, b"catalog[1].ground id=14"))
    rejected.append("missing-ground")
    return rejected


def exercise(host):
    with tempfile.TemporaryDirectory(prefix="catalog-migration-") as temp:
        root = Path(temp)
        a, b = profiles()
        old = write_rules(root, "a", a)
        new = write_rules(root, "b", b)
        source, destination, continued = positive(host, old, new)
        rejected = refusals(host, old, new, source, destination)
        session = json.loads(read_slot(destination))["session"]
        state = session["state"]
        return dict(schema=session["schema"], tick=state["world"]["tick"],
                    added=len(b["catalog"]) - len(a["catalog"]), held=state["kit"]["in_hand"],
                    ground=continued["ground"]["sample"]["id"], next_tick=continued["tick"],
                    rejected=rejected,
                    source_rules=hashlib.sha256(read_slot(old)).hexdigest(),
                    target_rules=bytes(session["rules"]).hex())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("host", type=Path, help="path to native-host")
    args = parser.parse_args()
    try:
        print(json.dumps(exercise([args.host.resolve(strict=True)])))
    except (OSError, ValueError, TypeError, KeyError, IndexError, subprocess.SubprocessError) as error:
        parser.exit(1, f"catalog migration check failed: {error}\n")


if __name__ == "__main__":
    main()
