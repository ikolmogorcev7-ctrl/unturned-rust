"""Pack unique, rigid, textured inventory models into a new local profile.

Each child folder of --source contains item.json and image.rgba. Positions
are in metres in the template socket basis, UVs in [0,1] from top left.
Each [x,y,z,u,v] vertex may be referenced by multiple indexed triangles.
An icon subrectangle shares the same straight-alpha sRGB texture.
"""
import argparse
import copy
import hashlib
import json
import math
from pathlib import Path
import shutil
import struct
import tempfile

from inventory_variants import bind_map, load


def stress(total, side):
    # Every mesh varies in physical dimensions, every image has distinct RGB.
    for i in range(total):
        x, y, z = 0.06 + i * 0.000004, 0.083 + i % 23 * 0.001, 0.095 + i % 9 * 0.002
        vertices = [[x * a, y * b, z * c, u, v] for a, b, c in (
            (-1, -1, -1), (1, -1, -1), (1, 1, -1), (-1, 1, -1),
            (-1, -1, 1), (1, -1, 1), (1, 1, 1), (-1, 1, 1))
            for u, v in [((a + 1) / 2, (b + 1) / 2)]]
        indices = [0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4,
                   2, 3, 7, 2, 7, 6, 0, 4, 7, 0, 7, 3, 1, 2, 6, 1, 6, 5]
        color = bytes([i * 101 % 256, (i // 256 * 59 + 50) % 256, i * 17 % 256, 255])
        stripe = color * (side - 4) + bytes([255] * 16)
        yield dict(id=20000 + i, template=13, name=f"Test {i}", width=side, height=side,
                   vertices=vertices, indices=indices), stripe * side


def detailed(total):
    """Sweep the byte budget with different outlines, UVs and inventory footprints."""
    for i in range(total):
        vertices, indices = [], []
        for j in range(17):
            z = (j - 8) * 0.015
            radius = 0.06 + i * 0.00001 + 0.01 * math.sin(j * 0.5 + i * 0.067)
            for k in range(33):
                angle = math.tau * k / 32
                vertices.append([round(math.cos(angle) * radius, 7), round(math.sin(angle) * radius, 7),
                                 round(z, 6), k / 32, j / 16])
                if k < 32 and j < 16:
                    b = j * 33 + k
                    indices.extend([b, b + 1, b + 33, b + 1, b + 34, b + 33])
        row = dict(name=f"Cylinder {i}", template=13, width=256, height=256, vertices=vertices,
                   indices=indices, id=40000 + i, icon=[32, 32, 190, 190])
        if i % 2 == 0:
            row["size"] = [1, 2]
        color = bytes([i * 83 % 256, (1 + i // 256) * 54 % 256, i * 59 % 256, 255])
        yield row, (color * 224 + bytes([5, 90, 90, 255]) * 32) * 256


def authored(source):
    for folder in sorted(source.iterdir()):
        if folder.is_dir():
            yield json.loads((folder / "item.json").read_bytes()), (folder / "image.rgba").read_bytes()


def encode(row, pixels):
    w, h = row["width"], row["height"]
    verts, indices = row["vertices"], row["indices"]
    icon = row.get("icon", [0, 0, w, h])
    a, b, c, d = icon
    if not (all(type(v) is int for v in [w, h, *icon])
            and 0 <= a < a + c <= w <= 1024 and 0 <= b < b + d <= h <= 1024
            and len(pixels) == w * h * 4 and 3 <= len(verts) <= 65536
            and 3 <= len(indices) <= 65536 and len(indices) % 3 == 0
            and all(type(i) is int and 0 <= i < len(verts) for i in indices)):
        raise ValueError(f"Bad layout for {row['id']}")
    if not all(all(abs(v) <= 4 for v in p[:3]) and all(0 <= v <= 1 for v in p[3:]) for p in verts):
        raise ValueError("Invalid vertex")
    vertices = b"".join(struct.pack("<5f", *v) for v in verts)
    triangles = struct.pack(f"<{len(indices)}I", *indices)
    geometry = vertices + triangles
    raw = list(struct.iter_unpack("<5f", vertices))
    xyz = [(raw[i][0], -raw[i][2], raw[i][1]) for i in indices]
    ranges = [(min(axis), max(axis)) for axis in zip(*xyz)]
    half = [(hi - lo) / 2 for lo, hi in ranges]
    pivot = [-(hi + lo) / 2 for lo, hi in ranges]
    pivot[1] = -ranges[1][0]
    if min(half) <= 0 or not all(map(math.isfinite, pivot)):
        raise ValueError("Expected a three-dimensional model")
    meta = dict(id=row["id"], width=w, height=h, vertices=len(verts), count=len(indices),
                half=half, pivot=pivot, icon=icon, sha256=hashlib.sha256(geometry + pixels).hexdigest())
    # Physical half extents are stored in the item's local frame.
    collider = dict(half=[half[0], half[2], half[1]], pivot=pivot,
                    center=[0, half[1], 0], height=half[1])
    return meta, collider, geometry


def build(root, output, pin, sounds, records, test=False):
    inventory = load(root, "inventory", pin)
    rules = load(root, "rules", inventory["rules_sha256"])
    ground = load(root, "ground", inventory["ground_sha256"])
    audio = load(root, "interactions", sounds)
    catalog, logic = [{r["definition"]["id"]: r for r in table["catalog"]}
                      for table in (inventory, rules)]
    bindings = {r["kind"]: r for r in audio["items"]}
    if inventory["schema"] != 2 or catalog.keys() != logic.keys() or "pages_sha256" in inventory:
        raise ValueError("Expected the matching base profile without extra pages")
    if output.is_relative_to(root) or output.exists():
        raise ValueError("Choose a new directory outside the input")
    if any(p.is_symlink() or getattr(p, "is_junction", lambda: False)() for p in root.rglob("*")):
        raise ValueError("Use a regular local bundle")
    output.parent.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        dest = Path(tmp) / "bundle"
        shutil.copytree(root, dest)
        entries, ids, meshes, images = [], set(), set(), set()
        with (dest / "items.pages").open("xb") as f:
            for row, pixels in records:
                k, base = row["id"], row["template"]
                if (type(k) is not int or not 1 <= k <= 65535 or k in catalog or k in ids
                        or len(catalog) + len(ids) >= 16384 or catalog[base].get("art_source")
                        or not row["name"].strip() or len(row["name"].encode()) > 48):
                    raise ValueError(f"Invalid ID, name or template for {k}")
                ids.add(k)
                meta, collider, geo = encode(row, pixels)
                entries.append(meta)
                f.write(geo)
                f.write(pixels)
                meshes.add(hashlib.sha256(geo).digest())
                images.add(hashlib.sha256(pixels).digest())
                art, rule = copy.deepcopy(catalog[base]), copy.deepcopy(logic[base])
                art["definition"]["id"] = rule["definition"]["id"] = k
                art.update(art_source=base, name=row["name"])
                if "size" in row:
                    size = row["size"]
                    if len(size) != 2 or not all(type(v) is int and 1 <= v <= 16 for v in size):
                        raise ValueError(f"Invalid grid size for {k}")
                    art["definition"]["size"] = rule["definition"]["size"] = size
                rule["ground"] = collider
                inventory["catalog"].append(art)
                rules["catalog"].append(rule)
                if base in bindings:
                    audio["items"].append({**bindings[base], "kind": k})
        if not ids:
            raise ValueError("No item definitions")
        if test:
            if len(ids) != len(meshes) or len(ids) != len(images):
                raise ValueError("Duplicate stress geometry or image")
            for table in inventory, rules:
                next(item for item in table["items"] if item["kind"] == 13)["kind"] = max(ids)
            next(item for item in ground["spawns"] if item["kind"] == 13)["kind"] = max(ids)
        # Refresh the numeric map only if this profile pins its starts.
        if "spawns" in rules:
            bind_map(rules, ground, inventory)
        print("unique meshes", len(meshes), "unique textures", len(images), "pack", output,
              (dest / "items.pages").stat().st_size)

        def write(name, table, mib):
            data = json.dumps(table, separators=(",", ":"), ensure_ascii=False, allow_nan=False).encode()
            if len(data) > mib << 20:
                raise ValueError(f"{name} exceeds {mib} MiB")
            (dest / f"{name}.json").write_bytes(data)
            digest = hashlib.sha256(data).hexdigest()
            print(name, len(data), digest)
            return digest

        inventory["pages_sha256"] = write("items.pages", dict(schema=1, entries=entries), 8)
        inventory["rules_sha256"] = write("rules", rules, 16)
        inventory["ground_sha256"] = write("ground", ground, 4)
        write("inventory", inventory, 16)
        write("interactions", audio, 4)
        dest.rename(output)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inventory_dir", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("inventory_sha")
    parser.add_argument("audio_sha")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--source", type=Path)
    mode.add_argument("--stress", type=int)
    mode.add_argument("--detailed", type=int, choices=range(2, 1025, 2), metavar="EVEN_COUNT_2_TO_1024")
    parser.add_argument("--side", type=int, default=128, choices=[32, 64, 128, 256, 512, 1024])
    args = parser.parse_args()
    if args.source:
        models = authored(args.source)
    elif args.detailed:
        models = detailed(args.detailed)
    else:
        models = stress(args.stress, args.side)
    build(args.inventory_dir.resolve(strict=True), args.output.resolve(), args.inventory_sha, args.audio_sha,
          models, args.source is None)
