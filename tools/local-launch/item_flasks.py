"""Bind the local refill profiles and Tutorial water volume in a new directory."""
import argparse
import hashlib
import json
from pathlib import Path

from item_world import INVENTORY_LIMIT, checked, encode, indexed


def bind(inventory, ground, reference, bindings):
    tutorial = reference["tutorial"]
    if ground["scene_sha256"] != tutorial["sha256"] or "waters" in ground:
        raise ValueError("unverified scene or existing water volumes")
    volume = tutorial["volume"]
    if volume["shape"] != "open box" or volume["water"] not in (1, 2, 3):
        raise ValueError("unsupported water body")
    records = indexed(inventory["catalog"], True)
    count = 0
    for kind, row in records.items():
        key = str(kind)
        if key not in reference["items"]:
            continue
        item = reference["items"][key]
        model = bindings["items"][key]
        if (item["id"] != kind or item["guid"] != model["guid"]
                or row["name"] != item["name"] or "flask" in row["definition"]
                or row["details"].get("treatment") or row["details"].get("refill")):
            raise ValueError(f"{kind}: wrong item or duplicate binding")
        states = item["states"]
        clean = states[1]["water"]
        if [s["state"] for s in states] != [0, 1, 2, 3] or not 1 <= clean <= 100:
            raise ValueError("invalid flask states")
        for state, factor in zip(states, [None, 1., .25, .6]):
            expected = (round(clean * factor), round(clean * (factor - 1))) if factor else (0, 0)
            if (state["water"], state["immunity"]) != expected:
                raise ValueError(f"{kind}: stock water factors do not apply")
        actions = {}
        for name in ("Equip", "Use", "Refill"):
            clip = model["actions"][name]
            original = reference["animations"][name]
            if (clip["path_id"] != original["path_id"] or clip["ticks"] != original["ticks60"]
                    or not original["enabled"] or not clip["id"]):
                raise ValueError(f"{kind}: wrong clip {name}")
            if name != "Equip":
                actions["drink" if name == "Use" else "refill"] = {
                    "action": clip["id"], "ticks": clip["ticks"]}
        row["definition"]["flask"] = {"clean_water": clean}
        row["details"].update(refill=actions, show_quality=False)
        count += 1
    if not count:
        raise ValueError("no matching items")
    # Leave existing instances unchanged. Missing state is Empty, only
    # a real administrative grant in the game starts with clean water.
    ground["waters"] = [{"center": volume["center_native"], "size": volume["scale"],
                         "water": volume["water"]}]
    return count


def build(base, inventory_sha256, cases, cases_sha256, bindings, bindings_sha256, target):
    inventory = json.loads(checked(base / "inventory.json", inventory_sha256, INVENTORY_LIMIT))
    ground = json.loads(checked(base / "ground.json", inventory["ground_sha256"], 4 * 1024**2))
    reference = json.loads(checked(cases, cases_sha256, 1024**2))
    hand = json.loads(checked(bindings, bindings_sha256, 256 * 1024))
    count = bind(inventory, ground, reference, hand)
    raw = encode(ground, 4 * 1024**2)
    inventory["ground_sha256"] = hashlib.sha256(raw).hexdigest()
    data = encode(inventory, INVENTORY_LIMIT)
    target.mkdir(parents=True, exist_ok=False)
    (target / "ground.json").write_bytes(raw)
    (target / "inventory.json").write_bytes(data)
    return count, hashlib.sha256(data).hexdigest()


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("base", type=Path)
    cli.add_argument("--inventory-sha256", required=True)
    cli.add_argument("cases", type=Path)
    cli.add_argument("--cases-sha256", required=True)
    cli.add_argument("bindings", type=Path)
    cli.add_argument("--bindings-sha256", required=True)
    cli.add_argument("target", type=Path)
    print(build(**vars(cli.parse_args())))
