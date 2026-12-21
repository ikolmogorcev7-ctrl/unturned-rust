"""Build a separate, bounded menu theme with sliced scrollbars for item cards."""
import argparse
import hashlib
import json
from pathlib import Path

from item_world import checked, encode

SIDE = 512
BOX = ("Box", "Box_Highlighted", "Box_Pressed")


def digest(blob):
    return hashlib.sha256(blob).hexdigest()


def claim(rect, size, taken):
    x, y, w, h = rect
    if (any(type(v) is not int for v in rect) or min(x, y) < 0 or min(w, h) <= 0
            or x + w > size[0] or y + h > size[1]
            or any(x < a + c and a < x + w and y < b + d and b < y + h
                   for a, b, c, d in taken)):
        raise ValueError("invalid or overlapping sprite")
    taken.append(rect)


def rows(rect, stride):
    x, y, w, h = rect
    for v in range(y, y + h):
        start = 4 * (v * stride + x)
        yield slice(start, start + 4 * w)


def sprites(index, atlas, sheet):
    sources = {"atlas.rgba": (atlas, [SIDE, SIDE]), "controls.rgba": (sheet, [64, 32])}
    taken = {k: [] for k in sources}
    for key, (blob, size) in sources.items():
        expected = index["files"][key]
        if (len(blob) != size[0] * size[1] * 4 or size != expected["size"]
                or len(blob) != expected["bytes"] or digest(blob) != expected["sha256"]):
            raise ValueError("unmatched control atlas")
    result = {}
    for theme in ("DarkTheme", "LightTheme"):
        for name in (*BOX, "Slider_Background"):
            region = index["regions"][theme + "/" + name]
            key = "atlas.rgba" if theme == "DarkTheme" and name in BOX else "controls.rgba"
            pixels, size = sources[key]
            rect = region["xywh"]
            claim(rect, size, taken[key])
            edge = 9 if name in BOX else 3
            data = b"".join(pixels[row] for row in rows(rect, size[0]))
            if (region["file"] != key or rect[2:] != [2 * edge + 2] * 2
                    or region["border"] != edge or digest(data) != region["sha256"]):
                raise ValueError("invalid control binding")
            result[theme, name] = data
    return result


def pack(style, index, atlas, sheet, theme, palette):
    if (style["schema"] != 1 or index["schema"] != 1 or "controls" in style
            or style["sha256"] != digest(atlas) or len(style["labels"]) > 256
            or style["buttons"] != [index["regions"]["DarkTheme/" + k]["xywh"] for k in BOX]):
        raise ValueError("unexpected base theme")
    if (set(palette) != {"background", "foreground", "font", "bad"}
            or any(len(rgb) != 3 or any(type(v) is not int or not 0 <= v <= 255 for v in rgb)
                   for rgb in palette.values())):
        raise ValueError("invalid sRGB palette")
    images = sprites(index, atlas, sheet)
    taken = []
    for rect in (*style["buttons"], style["cursor"], style["lock"], *style["faces"]):
        claim(rect, (SIDE, SIDE), taken)
    for label in style["labels"]:
        for rect in label["variants"]:
            claim(rect, (SIDE, SIDE), taken)
    # Use a gap above the font, keeping its first available row unchanged.
    end = max(y + h for x, y, w, h in taken)
    rail = next(([x, y, 8, 8] for y in range(end - 9, 0, -1) for x in range(1, SIDE - 8)
                 if all(x + 9 <= a or x > a + c or y + 9 <= b or y > b + d
                        for a, b, c, d in taken)), None)
    if rail is None:
        raise ValueError("no room for slider in this theme")
    claim(rail, (SIDE, SIDE), taken)
    output = bytearray(atlas)
    for rect, name in zip([*style["buttons"], rail], [*BOX, "Slider_Background"], strict=True):
        image = images[theme, name]
        for src, dst in zip(rows([0, 0, *rect[2:]], rect[2]), rows(rect, SIDE), strict=True):
            output[dst] = image[src]
    return {**style, "sha256": digest(output), "controls": {**palette, "track": rail}}, output


def add_craft(style, output, folder):
    """Reuse free texels above the distance font. Never move a prior binding."""
    import io
    from PIL import Image
    index = json.loads(checked(folder / "icons.json",
                               "ade05e786cbd53ce8b12f73d881c88af7c36cd59a24edd31594ec0c48e8ba4aa", 65536))
    png = checked(folder / "craft.png", index["sha256"], 1024 * 1024)
    with Image.open(io.BytesIO(png)) as image:
        if image.mode != "RGBA" or image.size != (512, 326):
            raise ValueError("invalid craft atlas")
        raw = image.tobytes()
    taken = [*style["buttons"], style["cursor"], style["lock"], *style["faces"],
             style["controls"]["track"], *(r for label in style["labels"] for r in label["variants"])]
    end = max(y + h for x, y, w, h in taken)
    boxes = []
    # The left column groups four categories per row. Keep the 11 source
    # icons at native resolution. Pack the 80px action buttons at display size.
    for name in ("CraftIcon", "CancelFiltering", "Arrow", "Ammo", "Apparel",
                 "Barricade", "Furniture", "Gear", "Repair", "Salvage", "Structure",
                 "Supply", "Tool", "Utilities", "BlueprintVisibleIcon", "BlueprintHiddenIcon", "FavoriteBlueprintIcon"):
        binding = index["region"][name]
        rect = binding["xywh"]
        size = 80 if name in ("CraftIcon", "CancelFiltering", "BlueprintVisibleIcon", "BlueprintHiddenIcon", "FavoriteBlueprintIcon") else 40
        claim(rect, (512, 326), [])
        data = b"".join(raw[row] for row in rows(rect, SIDE))
        if rect[2:] != [size, size] or digest(data) != binding["rgba_sha256"]:
            raise ValueError("invalid recipe control")
        if size == 80:
            size = 20 if "Blueprint" in name else 40
            if size == 20:
                # The UI samples four central texels at the destination pixel
                # center. A 4x4 box average erases thin strokes in the eye.
                coords = [4 * i + j for i in range(20) for j in (1, 2)]
                data = b"".join(data[4*(y*80+x):4*(y*80+x+1)] for y in coords for x in coords)
            data = Image.frombytes("RGBA", (2*size, 2*size), data).resize(
                (size, size), Image.Resampling.BOX).tobytes()
        slot = next(([x, y, size, size] for y in range(end-size-1, 0, -1) for x in range(1, SIDE-size)
                     if all(x+size+1 <= a or x > a+c or y+size+1 <= b or y > b+d
                            for a, b, c, d in taken)), None)
        if slot is None:
            raise ValueError("no room for recipe controls")
        claim(slot, (SIDE, SIDE), taken)
        for src, dst in zip(rows([0, 0, size, size], size), rows(slot, SIDE), strict=True):
            output[dst] = data[src]
        boxes.append(slot)
    style["controls"]["craft"] = boxes
    style["sha256"] = digest(output)


def build(base, player_sha256, controls, controls_sha256, target, theme, craft=None, **palette):
    profile = json.loads(checked(base / "player.json", player_sha256, 2048))
    if profile["schema"] != 1:
        raise ValueError("expected menu profile")
    style = json.loads(checked(base / "style.json", profile["style_sha256"], 16384))
    atlas = checked(base / "atlas.rgba", style["sha256"], SIDE * SIDE * 4)
    index = json.loads(checked(controls / "controls.json", controls_sha256, 4096))
    sheet = checked(controls / "controls.rgba", index["files"]["controls.rgba"]["sha256"], 8192)
    result, output = pack(style, index, atlas, sheet, theme, palette)
    if craft:
        add_craft(result, output, craft)
    raw = encode(result, 16384)
    player = encode({**profile, "style_sha256": digest(raw)}, 2048)
    target.mkdir(parents=True, exist_ok=False)
    (target / "atlas.rgba").write_bytes(output)
    (target / "style.json").write_bytes(raw)
    (target / "player.json").write_bytes(player)
    return digest(player)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("base", type=Path)
    cli.add_argument("--player-sha256", required=True)
    cli.add_argument("controls", type=Path)
    cli.add_argument("--controls-sha256", required=True)
    cli.add_argument("target", type=Path)
    cli.add_argument("--craft", type=Path)
    cli.add_argument("--theme", choices=("DarkTheme", "LightTheme"), default="DarkTheme")
    for color in ("background", "foreground", "font", "bad"):
        cli.add_argument("--" + color, type=int, nargs=3,
                         default=[191, 31, 31] if color == "bad" else [230] * 3)
    print(build(**vars(cli.parse_args())))
