"""Build the opt-in large Tutorial fixture from a local signed inventory directory.

The output has new gameplay IDs and no extra image, model, or sound payload.
The output directory must be new. No files are modified in the input.
"""
import argparse
import copy
import hashlib
import json
from pathlib import Path
import shutil


def load(root: Path, name: str, expected: str) -> dict:
    data = (root / f"{name}.json").read_bytes()
    if hashlib.sha256(data).hexdigest() != expected:
        raise ValueError(f"{name} checksum mismatch")
    return json.loads(data)


def bind_map(rules, ground, inventory):
    """Export a numeric layout without any graphics or client paths."""
    supported = {row["definition"]["id"] for row in rules["catalog"]}
    quality = {row["definition"]["id"]: row.get("world_quality", {}) for row in inventory["catalog"]}
    rules["spawns"] = [dict(s, world_quality=quality[s["kind"]])
                       for s in ground["spawns"] if s["kind"] in supported]
    rules["waters"] = ground.get("waters", [])


def bind_geometry(rules, ground, scene_bytes):
    """Pin only the physics subset. A headless host never opens the scene."""
    if hashlib.sha256(scene_bytes).hexdigest() != ground["scene_sha256"]:
        raise ValueError("ground and scene hashes differ")
    scene = json.loads(scene_bytes)
    physical = {k: scene[k] for k in ("spawn", "box_colliders", "triangle_colliders")}
    physical["terrain"] = {k: scene["terrain"][k] for k in ("dimensions", "spacing", "origin", "heights")}
    physical["ladders"] = [{k: entry[k] for k in ("anchor", "center", "axes", "half_extents")}
                           for entry in scene["ladders"]]
    rules["geometry"] = physical


def generate(root: Path, output: Path, inventory_sha: str, audio_sha: str) -> None:
    inventory = load(root, "inventory", inventory_sha)
    rules = load(root, "rules", inventory["rules_sha256"])
    ground = load(root, "ground", inventory["ground_sha256"])
    audio = load(root, "interactions", audio_sha)
    current = {row["definition"]["id"] for row in inventory["catalog"]}
    if inventory["schema"] != 2 or not current or max(current) >= 20000 or len(current) >= 4096:
        raise ValueError("Expected the small schema 2 Tutorial catalog")
    if current != {row["definition"]["id"] for row in rules["catalog"]}:
        raise ValueError("Presentation and rules disagree")
    ids = range(20000, 20000 + 4096 - len(current))
    for table in (inventory, rules):
        template = next(row for row in table["catalog"] if row["definition"]["id"] == 13)
        for kind in ids:
            row = copy.deepcopy(template)
            row["definition"]["id"] = kind
            if table is inventory:
                row.update(art_source=13, name=f"Test {kind}")
            table["catalog"].append(row)
        next(item for item in table["items"] if item["kind"] == 13)["kind"] = ids[-1]
    next(item for item in ground["spawns"] if item["kind"] == 13)["kind"] = ids[-1]
    if "spawns" in rules:
        bind_map(rules, ground, inventory)
    binding = next(item for item in audio["items"] if item["kind"] == 13)
    audio["items"].extend({**binding, "kind": kind} for kind in ids)

    if output.is_relative_to(root) or output.exists():
        raise ValueError("Choose a new directory outside the input")
    if any(p.is_symlink() or getattr(p, "is_junction", lambda: False)() for p in root.rglob("*")):
        raise ValueError("Use a regular local bundle")
    shutil.copytree(root, output)

    def write(name: str, table: dict) -> str:
        data = json.dumps(table, separators=(",", ":"), ensure_ascii=False).encode()
        (output / f"{name}.json").write_bytes(data)
        digest = hashlib.sha256(data).hexdigest()
        print(name, len(data), digest)
        return digest

    inventory["rules_sha256"] = write("rules", rules)
    inventory["ground_sha256"] = write("ground", ground)
    write("inventory", inventory)
    write("interactions", audio)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inventory_dir", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("inventory_sha")
    parser.add_argument("audio_sha")
    args = parser.parse_args()
    generate(args.inventory_dir.resolve(strict=True), args.output.resolve(), args.inventory_sha, args.audio_sha)
