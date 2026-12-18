"""Pack PlayerLifeUI sprites in unused space of a *copy* of dashboard art.

The theme has one 512px sheet before dashboard.rgba. The equipment sheet is
reserved in its entirety. Do not resize, recolor or reinterpret source alpha.
"""
import argparse
import hashlib
import json
from pathlib import Path

from PIL import Image

BARS = ("Health", "Food", "Water", "Virus", "Stamina", "Oxygen")
STATUS = ("Bleeding", "Broken", "Starved", "Dehydrated", "Infected", "Drowned",
          "AsphyxiatingStatus")
TEMPERATURE = ("Warm", "Cold", "Covered", "Freezing", "Burning", "Acid")
SIDE = 512


def sha(data):
    return hashlib.sha256(data).hexdigest()


def encode(obj):
    return json.dumps(obj, ensure_ascii=False, separators=(",", ":")).encode()


def pack(source, icons, output):
    profile = json.loads((source / "inventory.json").read_bytes())
    db = (source / "dashboard.json").read_bytes()
    art = json.loads(db)
    pixels = bytearray((source / "dashboard.rgba").read_bytes())
    if (profile["art_sha256"] != sha(db) or art["sha256"] != sha(pixels)
            or len(pixels) != SIDE * art["height"] * 4 or art["height"] > 7 * SIDE):
        raise ValueError("Mismatched input dashboard")
    regions = art["regions"]
    existing = {key for key in regions if key.startswith("life_")}
    base = STATUS + BARS
    if existing and existing != {"life_" + name.lower() for name in base}:
        raise ValueError("Partial or already upgraded HUD")
    names = TEMPERATURE if existing else base + TEMPERATURE
    # Row bitsets make placement deterministic, including two texels of
    # clearance from other art for linear filtering.
    rows = [0] * art["height"]

    def reserve(x, y, w, h):
        if not (0 <= x < x+w <= SIDE and SIDE <= y < y+h <= SIDE+len(rows)):
            raise ValueError("Invalid source region")
        for i in range(y-SIDE, y-SIDE+h):
            rows[i] |= ((1 << w)-1) << x

    for r in regions.values():
        reserve(*r)
    for name in names:
        n = 20 if name in BARS else 40
        with Image.open(icons / (name + ".png")) as im:
            if im.size != (n, n) or im.mode != "RGBA" or im.getextrema()[3] != (0, 255):
                raise ValueError(name)
            buf = im.tobytes()
        mask = (1 << (n+4)) - 1
        for top in range(len(rows)-n-3):
            used = 0
            for row in rows[top:top+n+4]:
                used |= row
            if used.bit_count() > SIDE-n-4:
                continue
            left = next((x for x in range(SIDE-n-3) if not used & (mask << x)), None)
            if left is not None:
                break
        else:
            raise ValueError("No free space in HUD atlas")
        x, y = left + 2, top + 2
        reserve(x, y+SIDE, n, n)
        regions["life_" + name.lower()] = [x, y+SIDE, n, n]
        for j in range(n):
            start = ((y+j)*SIDE+x)*4
            pixels[start:start+n*4] = buf[j*n*4:(j+1)*n*4]
    art["sha256"] = sha(pixels)
    updated = encode(art)
    profile["art_sha256"] = sha(updated)
    manifest = encode(profile)
    output.mkdir(exist_ok=False, parents=True)
    for filename, data in [("dashboard.rgba", pixels), ("dashboard.json", updated),
                           ("inventory.json", manifest)]:
        (output / filename).write_bytes(data)
        print(filename, sha(data))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("source", "icons", "output"):
        parser.add_argument("--"+key, type=Path, required=True)
    args = parser.parse_args()
    pack(args.source, args.icons, args.output)
