"""Bind static card fields and font spacing to a finished local inventory."""
import argparse
import copy
import hashlib
import json
import re
from pathlib import Path

from item_world import INVENTORY_LIMIT, checked, encode, indexed


def with_spacing(metrics, spacing):
    """Bind the optional layout supplement to this exact face and SDF atlas."""
    face = json.loads(metrics)
    if (face["schema"] != 1 or "typography" in face or spacing["schema"] != 1
            or spacing["for_glyphs_sha256"] != hashlib.sha256(metrics).hexdigest()
            or spacing["for_r8_sha256"] != face["sha256"]
            or spacing["shadow"]["packed_pad"] != face["padding"]):
        raise ValueError("unmatched card metrics")
    advances = {g["code"]: g["advance"] for g in face["glyphs"]}
    size = face["point_size"]
    line = spacing["line_height"]
    pad = spacing["shadow"]["source_quad_pad"]
    shear = spacing["rules"]["italic_shear"]
    if (not 0.5 * size <= line <= 2 * size or not face["padding"] <= pad <= 128
            or not 0 <= shear <= 1):
        raise ValueError("invalid card layout parameters")
    pairs = {}
    for left, right, delta in spacing["pairs"]:
        if (type(left) is not int or type(right) is not int or type(delta) not in (int, float)
                or left not in advances or right not in advances or (left, right) in pairs
                or not abs(delta) <= size or advances[left] + delta <= 0):
            raise ValueError("invalid or duplicate card pair")
        pairs[left, right] = delta
    face["typography"] = {
        "line_height": line, "source_padding": pad, "italic_shear": shear,
        "pairs": [[chr(a), chr(b), pairs[a, b]] for a, b in sorted(pairs)],
    }
    return encode(face, 32768)


def notes(lines):
    result = []
    for line in lines:
        if not line and result and not result[-1].get("gap_after"):
            result[-1]["gap_after"] = True
            continue
        warning = re.fullmatch(r"<color=#BF1F1F>([^<>]+)</color>", line)
        text = warning[1] if warning else line
        if (not text.strip() or len(text.encode()) > 128 or not text.isprintable()
                or "<" in text or ">" in text or len(result) >= 16):
            raise ValueError("invalid static card row")
        result.append({"text": text, "warning": bool(warning)})
    return result


def enrich(profile, interface):
    result = copy.deepcopy(profile)
    entries = indexed(result["catalog"], True)
    for code, card in interface["by_id"].items():
        entry = entries[int(code)]
        fields = entry["details"]
        if (str(card["id"]) != code or card["name"] != entry["name"]
                or card["description"] != fields["description"]
                or card["size"] != entry["definition"]["size"]
                or card["rarity"].lower() != entry["rarity"] or "notes" in fields):
            raise ValueError("different inventory or repeated card input")
        categories, extra = set(), set()
        for row in card["variants"].values():
            legacy, lines = row["legacy"], row["lines"]
            if not legacy or lines[:len(legacy)] != legacy:
                raise ValueError("inconsistent source rows")
            heading = re.fullmatch(r"<color=#[0-9A-F]{6}>([^<>]+)</color>", legacy[0])
            if not heading or not heading[1].startswith(card["rarity"] + " "):
                raise ValueError("inconsistent category")
            categories.add(heading[1].split(" ", 1)[1])
            extra.add(tuple(lines[len(legacy):]))
        if len(categories) != 1:
            raise ValueError("category varies between states")
        fields["category"] = categories.pop()
        if not 1 <= len(fields["category"].encode()) <= 32:
            raise ValueError("invalid category length")
        # Never freeze simulated condition or generated stats into the text.
        if any(fields.get(k) for k in ("refill", "treatment", "water", "food", "health",
                                      "bleeding", "bones", "fill_label")):
            continue
        if len(extra) != 1:
            raise ValueError("dynamic rows require an item binding")
        rows = extra.pop()
        if rows:
            if rows[0]:
                raise ValueError("missing paragraph separator")
            fields["notes"] = notes(rows[1:])
    return result


def build(base, inventory_sha256, interface, interface_sha256, spacing, spacing_sha256, target):
    profile = json.loads(checked(base / "inventory.json", inventory_sha256, INVENTORY_LIMIT))
    info = json.loads(checked(interface, interface_sha256, 1024 * 1024))
    profile = enrich(profile, info)
    face = checked(base / "glyphs.json", profile["distance_font_sha256"], 32768)
    layout = json.loads(checked(spacing, spacing_sha256, 32768))
    checked(base / "glyphs.r8", layout["for_r8_sha256"], 512 ** 2 * 2)
    metrics = with_spacing(face, layout)
    profile["distance_font_sha256"] = hashlib.sha256(metrics).hexdigest()
    raw = encode(profile, INVENTORY_LIMIT)
    # A two-file overlay. Preserve every other member of the verified kit.
    target.mkdir(parents=True, exist_ok=False)
    (target / "inventory.json").write_bytes(raw)
    (target / "glyphs.json").write_bytes(metrics)
    return hashlib.sha256(raw).hexdigest()


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("base", type=Path)
    cli.add_argument("--inventory-sha256", required=True)
    for name in ("interface", "spacing"):
        cli.add_argument(name, type=Path)
        cli.add_argument("--" + name + "-sha256", required=True)
    cli.add_argument("target", type=Path)
    print(build(**vars(cli.parse_args())))
