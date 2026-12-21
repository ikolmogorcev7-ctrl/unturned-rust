"""Create signed local overlays for supported personal recipes and their sounds.

The recipe references and PCM are reviewed, local-only inputs. No assumptions
about instance IDs, hotkeys or available inventory space enter the profiles.
"""
import argparse
import hashlib
import json
from pathlib import Path
import tempfile

from item_world import checked, encode, indexed


def digest(b):
    return hashlib.sha256(b).hexdigest()


def recipes(reference):
    data = json.loads(checked(reference, "7d2eb2e8e9d5de992b495295b2e3d8a425cc60f4385fe766066e937408c8d0f3", 65536))
    # Personal actions without a station, skill or tool. No station bypass
    # for Dressing. Never infer a blueprint from two similar item names.
    result = [dict(product=out, material=src, count=2, operation="combine")
              for src, out in [(66, 393), (393, 95)]]
    result.extend(dict(product=row["id"], material=data["input"], count=1, operation="purify")
                  for row in data["recipes"])
    return result


def profile(root, pin, book):
    ui = json.loads(checked(root / "inventory.json", pin, 4 << 20))
    rules = json.loads(checked(root / "rules.json", ui["rules_sha256"], 16 << 20))
    catalog, numeric = [indexed(p["catalog"], True) for p in (ui, rules)]
    if ("recipes" in rules or rules["schema"] != 1 or catalog.keys() != numeric.keys()
            or any(r[k] not in catalog for r in book for k in ("material", "product"))):
        raise ValueError("Missing or incompatible recipe inputs")
    raw = encode({**rules, "recipes": book}, 16 << 20)
    return {"rules.json": raw, "inventory.json": encode({**ui, "rules_sha256": digest(raw)}, 4 << 20)}


def audio(root, pin, rip, wrench):
    data = json.loads(checked(root / "interactions.json", pin, 4 << 20))
    pcm = bytearray(checked(root / "interactions.pcm", data["pcm_sha256"], 40 << 20))
    for label, file, frames, sha in (
        ("rip", rip, 33408, "e43eadb16211d948e906ee534d3c6807abd92da3c80ad08b19572e072cbc7b45"),
        ("wrench", wrench, 37616, "19f0dd4254db5d14fe04f35bcccc88ae2be611069633c0d2647da1a8e25b794d")
    ):
        if label in data or (len(pcm) + 8 * frames > 40 << 20):
            raise ValueError("Unexpected event or PCM size")
        pcm.extend(checked(file, sha, frames * 8))
        data[label] = len(data["definitions"])
        data["definitions"].append(dict(clips=[len(data["clips"])], volume=.33,
                                        min_pitch=.9, max_pitch=1.1))
        data["clips"].append(dict(frames=frames, channels=2, sample_rate=48000))
    data["pcm_sha256"] = digest(pcm)
    return {"interactions.json": encode(data, 4 << 20), "interactions.pcm": pcm}


def build(base, inventory, normal, bank, reference, rip, wrench, output):
    if output.exists() or output.resolve().is_relative_to(base.resolve()):
        raise ValueError("Use a new folder outside the source")
    book = recipes(reference)
    result = {}
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        stage = Path(tmp) / "overlays"
        for name, pin in [("inventory", inventory), ("normal", normal)]:
            blobs = profile(base / name, pin, book)
            if name == "inventory":
                blobs.update(audio(base / name, bank, rip, wrench))
            (stage / name).mkdir(parents=True)
            for path, data in blobs.items():
                (stage / name / path).write_bytes(data)
                result[name + "/" + path] = digest(data)
        stage.rename(output)
    return result


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    for key in ("base", "reference", "rip", "wrench", "output"):
        cli.add_argument(key, type=Path)
    for key in ("inventory", "normal", "bank"):
        cli.add_argument("--" + key, required=True)
    print(json.dumps(build(**vars(cli.parse_args())), indent=2))
