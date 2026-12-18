"""Join verified, local event rules to a compact PCM bank. No game files in Git."""
import argparse
import hashlib
import json
from pathlib import Path


def checked(path, expected, limit):
    with path.open("rb") as stream:
        raw = stream.read(limit + 1)
    if len(raw) > limit or hashlib.sha256(raw).hexdigest() != expected:
        raise ValueError(f"{path.name}: oversized input or SHA-256 mismatch")
    return raw


def unique(entries, key):
    result = {}
    for entry in entries:
        kind = entry[key]
        if type(kind) is not int or not 1 <= kind <= 65535 or kind in result:
            raise ValueError(f"duplicate or invalid {key}")
        result[kind] = entry
    return result


def settings(event):
    fixed, gain = event["fixed_pitch"], event["call_gain"]
    if (type(fixed) is not bool or type(gain) not in (int, float)
            or not 0 <= gain <= 1 or event["onset"] != "action_start"
            or event["spatial"] != "player" or event["rolloff_m"] != [1, 32]
            or event["pitch"] != ([1, 1] if fixed else [0.9, 1.1])):
        raise ValueError("unsupported item use rule")
    return {"gain": gain, "fixed_pitch": fixed}


def join(bank, events):
    items = unique(bank["items"], "kind")
    rules = unique(events["items"], "id")
    if (bank["schema"] != 1 or not 1 <= len(items) <= 256
            or items.keys() != rules.keys()
            or bank["fracture"] != events["fracture"]["definition"]):
        raise ValueError("item audio source sets differ")
    bindings = []
    for kind, binding in items.items():
        entry = dict(binding)
        calls = rules[kind]["events"]
        for name in ("Inventory", "World", "Wear", "Equip", "Use"):
            key = "inventory" if name == "World" else name.lower()
            if entry[key] != calls[name]["definition"]:
                raise ValueError(f"{kind}: {name} definition mismatch")
        if calls["Refill"]["definition"] is not None:
            raise ValueError(f"{kind}: unsupported refill cue")
        if entry["use"] is not None:
            entry["use_settings"] = settings(calls["Use"])
        aid = calls["Aid"]
        if aid["definition"] is not None and (
                aid["definition"] != entry["use"] or settings(aid) != entry["use_settings"]):
            raise ValueError(f"{kind}: separate aid rule required")
        bindings.append(entry)
    return dict(bank, schema=2, items=bindings)


def build(source, events_sha256, target):
    events = json.loads(checked(source / "events.json", events_sha256, 2 * 1024**2))
    info = events["compact"]
    folder = source / "compact"
    bank = json.loads(checked(folder / "interactions.json", info["manifest_sha256"], 256 * 1024))
    if bank["pcm_sha256"] != info["pcm_sha256"]:
        raise ValueError("mismatched PCM generation")
    pcm = checked(folder / "interactions.pcm", info["pcm_sha256"], 40 * 1024**2)
    result = join(bank, events)
    payload = json.dumps(result, sort_keys=True, separators=(",", ":"), allow_nan=False).encode()
    if len(payload) > 256 * 1024:
        raise ValueError("manifest too large")
    target.mkdir(parents=True, exist_ok=False)
    (target / "interactions.pcm").write_bytes(pcm)
    (target / "interactions.json").write_bytes(payload)
    return hashlib.sha256(payload).hexdigest()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("--events-sha256", required=True)
    parser.add_argument("target", type=Path, help="new directory outside the repository")
    args = parser.parse_args()
    print(build(args.source, args.events_sha256, args.target))
