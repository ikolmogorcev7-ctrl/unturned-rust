"""Pack grid and HUD regions plus lossless 8x8 preview blocks for the local overlay."""
import hashlib
from io import BytesIO
import json
import re
from PIL import Image

from item_world import checked, encode, indexed

SIDE = 512
ROW = SIDE * 4
PAGE = ROW * SIDE
MAX_PAGES = 16
BLOCK = 8


def digest(blob):
    return hashlib.sha256(blob).hexdigest()


def preview_size(size):
    w, h = size
    if w == h:
        return [200, 200]
    return [500, 200] if w > h else [200, 300]


class Cards:
    """The renderer reads two alpha bytes per index, independent of sRGB decoding."""

    def __init__(self):
        self.by_image = {}
        self.blocks = {}
        self.addresses = []

    def insert(self, raw, width, height):
        if (not 1 <= width <= SIDE or not 1 <= height <= SIDE
                or len(raw) != width * height * 4):
            raise ValueError("invalid card pixels")
        key = (width, height, digest(raw))
        if key in self.by_image:
            return self.by_image[key]
        start = len(self.addresses)
        for y in range(0, height, BLOCK):
            for x in range(0, width, BLOCK):
                # Pad the last block of a row without reading the next row.
                span = 4 * min(BLOCK, width - x)
                tile = bytearray(BLOCK * BLOCK * 4)
                for j in range(min(BLOCK, height - y)):
                    src = 4 * ((y + j) * width + x)
                    dst = j * BLOCK * 4
                    tile[dst:dst+span] = raw[src:src+span]
                index = self.blocks.setdefault(bytes(tile), len(self.blocks))
                if index >= 65536 or len(self.addresses) >= 256 * 4096:
                    raise ValueError("card table exceeds budget")
                self.addresses.append(index)
        self.by_image[key] = start
        return start

    def append(self, rgba):
        # Rows contain 256 two-texel indices or 64 eight-texel blocks.
        count, unique = len(self.addresses), len(self.blocks)
        rows = (count + 255) // 256
        height = rows + BLOCK * ((unique + 63) // 64)
        if not count or len(rgba) % PAGE or len(rgba) + height * ROW > MAX_PAGES * PAGE:
            raise ValueError("invalid or oversized icon sheet")
        top = len(rgba)
        rgba.extend(bytes(height * ROW))
        for i, index in enumerate(self.addresses):
            rgba[top + 8*i + 3] = index & 255
            rgba[top + 8*i + 7] = index >> 8
        top += rows * ROW
        for tile, index in self.blocks.items():
            begin = top + (index // 64) * BLOCK * ROW + (index % 64) * 32
            for j in range(BLOCK):
                pos = begin + j * ROW
                rgba[pos:pos+32] = tile[j*32:j*32+32]


def small_icon(pages, region, expected):
    page = region["page"]
    x, y, w, h = region["xywh"]
    if (any(type(n) is not int for n in (page, x, y, w, h))
            or [w, h] != region["wh"] or [w, h] != expected
            or not 0 <= page < len(pages) or min(x, y, w, h) <= 0
            or x + w >= SIDE or y + h >= SIDE):
        raise ValueError("invalid small icon")
    raw = b"".join(pages[page][j*ROW+4*x:j*ROW+4*(x+w)] for j in range(y, y+h))
    if digest(raw) != region["rgba_sha256"]:
        raise ValueError("incorrect icon pixels")
    return [x, page * SIDE + y, w, h]


def pack(folder, manifest_sha256, inventory, identities):
    pins = json.loads(checked(folder / "files.json", manifest_sha256, 256 * 1024))

    def asset(name, limit):
        pin = pins[name]
        data = checked(folder / name, pin["sha256"], limit)
        if len(data) != pin["bytes"]:
            raise ValueError(f"{name}: wrong length")
        return data

    source = json.loads(asset("index.json", 256 * 1024))
    if not 1 <= len(source["pages"]) < MAX_PAGES:
        raise ValueError("bad icon page count")
    pages = []
    for i, meta in enumerate(source["pages"]):
        raw = asset(f"page_{i}.rgba", PAGE)
        if len(raw) != PAGE or digest(raw) != meta["rgba_sha256"]:
            raise ValueError("invalid icon page")
        pages.append(raw)
    catalog = indexed(inventory["catalog"], True)
    ids = {int(k) for k in source["by_id"]}
    if (ids != set(identities) or not ids <= catalog.keys() or not ids
            or len(ids) != len(source["by_guid"]) or len(ids) != len(source["by_id"])
            or len(source["regions"]) != 3 * len(ids)):
        raise ValueError("incomplete icon coverage")
    entries, cards = [], Cards()
    for kind in sorted(ids):
        row, ref = catalog[kind], source["by_id"][str(kind)]
        if (ref["id"] != kind or ref["name"] != row["name"] or ref["guid"] != identities[kind]
                or source["by_guid"][ref["guid"]] != kind
                or ref["keys"] != [f"{k}_{kind}" for k in ("item", "hud", "preview")]):
            raise ValueError(f"{kind}: incorrect icon identity")
        grid, hud, card = (source["regions"][k] for k in ref["keys"])
        size = row["definition"]["size"]
        shape = preview_size(size)
        path = card["path"]
        if (not re.fullmatch(r"cards/preview_[1-9][0-9]{0,4}\.png", path)
                or card["wh"] != shape or ref["layout"]["card"] != shape
                or card["png_sha256"] != pins[path]["sha256"]):
            raise ValueError(f"{kind}: wrong card")
        with Image.open(BytesIO(asset(path, PAGE)), formats=["PNG"]) as image:
            if list(image.size) != shape or image.mode != "RGBA" or image.n_frames != 1:
                raise ValueError(f"{kind}: bad preview format")
            pixels = image.tobytes()
        if digest(pixels) != card["rgba_sha256"]:
            raise ValueError(f"{kind}: wrong card pixels")
        entries.append(dict(kind=kind, name=row["name"],
                            grid=small_icon(pages, grid, [n*50 for n in size]),
                            hud=small_icon(pages, hud, [n*25 for n in size]),
                            first=cards.insert(pixels, *shape)))
    data = bytearray().join(pages)
    cards.append(data)
    index = dict(schema=1, pages=len(pages), count=len(cards.addresses), blocks=len(cards.blocks),
                 entries=entries, sha256=digest(data))
    return encode(index, 128 * 1024), data
