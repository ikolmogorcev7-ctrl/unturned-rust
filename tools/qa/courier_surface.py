"""Two-stage authored courier fixture. Run once, compose base + jacket + pants
with compose_surface, then pass the same directory and --finish to pin the result.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
from struct import pack

import run_fixture
import walker_fixture as rig

# One 16x32 tile per disconnected shell, in the order of rig.geometry().
# The two sides share their tiles. Every ring has eight vertices.
RINGS = (3, 5, 2, 3, 3, 5, 3, 2, 2)
LIMB = (2, 2, 2, 3, 4, 3, 4, 6, 2, 3, 2)
WIDTH, HEIGHT = (len(RINGS) + len(LIMB))*16, 32
INK, NAVY, STEEL = (19, 30, 48), (35, 57, 84), (76, 105, 127)
TEAL, ORANGE, GOLD = (0, 159, 161), (255, 91, 28), (255, 177, 42)
ICE, LIME, CLEAR = (223, 253, 251), (217, 253, 77), (0, 0, 0, 0)


def uv_stream(generation):
    points = rig.geometry()[0]
    uv = bytearray(b"UVPAIR01" + generation + pack("<III", 1, 0, len(points)))
    start = 0
    for i, count in enumerate(RINGS + LIMB + LIMB):
        tile = i if i < WIDTH//16 else i-len(LIMB)
        shell = points[start:start+8*count]
        start += 8*count
        xs, ys, _ = zip(*shell)
        for x, y, _ in shell:
            u = 16*tile + .5 + 15*(x-min(xs))/(max(xs)-min(xs))
            v = .5 + 31*(max(ys)-y)/(max(ys)-min(ys))
            uv += pack("<2f", u/WIDTH, v/HEIGHT)
    if start != len(points):
        raise ValueError("courier mesh changed")
    return bytes(uv) + sha256(uv).digest()


def paint(tile, x, y):
    """High-visibility sea rescue uniform, warm hard shell and parcel case."""
    edge = min(x, 15-x)
    base = NAVY
    jacket = pants = CLEAR
    if tile == 0:  # overlapping hem and belt
        jacket = (*TEAL, 206)
        pants = (*INK, 222) if y < 14 else (*NAVY, 242)
        if edge >= 6 and 2 <= y <= 11:
            pants = (*GOLD, 255)
    elif tile in (1, 10, 11, 12, 13):  # torso, shoulder and sleeve
        colour = TEAL if edge >= 2 else NAVY
        if tile == 1 and edge == 7:
            colour = INK
        if 15 <= y <= 19 or (tile == 1 and edge == 4 and y < 16):
            colour = ICE if y != 19 else LIME
        if tile in (10, 12) and y < 10:
            colour = ORANGE
        jacket = (*colour, 227 if colour == TEAL else 255)
    elif tile == 3:  # chevron on the case
        base = INK if edge < 2 else ORANGE
        if edge >= 3 and 16 <= y+2*(edge-3) <= 23:
            base = ICE
    elif tile in (4, 9, 17, 19):  # lid, headset, knee pads, boot cuffs
        base = GOLD if 12 <= y <= 17 else INK
    elif tile == 5:
        base = INK if y > 25 else ICE if edge >= 6 else ORANGE
    elif tile == 6:
        base = (73, 222, 243) if y < 6 else (12, 52, 86) if y < 20 else INK
    elif tile == 8:
        base = LIME
    elif tile in (15, 16):
        colour = NAVY if edge > 2 else STEEL
        if tile == 16 and 17 <= y <= 21:
            colour = ICE
        pants = (*colour, 255 if colour == ICE else 216)
    elif tile == 18:
        base = ORANGE if y >= 23 else INK
    return (*base, 255), jacket, pants


def composite(base, jacket, pants):
    # Evaluate all three contributions together, rounding only the final sRGB.
    def linear(c):
        c /= 255
        return c/12.92 if c <= .04045 else ((c+.055)/1.055)**2.4

    def encode(v):
        c = 12.92*v if v <= .0031308 else 1.055*v**(1/2.4)-.055
        return int(255*c + .5)

    a, b = jacket[3]/255, pants[3]/255
    return bytes([encode((1-a)*(1-b)*linear(base[i]) + a*(1-b)*linear(jacket[i])
                         + b*linear(pants[i])) for i in range(3)] + [255])


def generate(output, finish=False):
    positions = rig.fixture_bytes()
    generation = positions[16:48]
    uv = uv_stream(generation)
    idle, walk = rig.clips(generation.hex())
    clips = dict(idle=idle, walk=walk, run=run_fixture.run_clip(generation.hex()))
    files = {"positions.bin": positions, "mesh.uv": uv}
    files.update({name+".json": json.dumps(clip).encode() for name, clip in clips.items()})
    tiles = [paint(x//16, x%16, y) for y in range(HEIGHT) for x in range(WIDTH)]
    for name, layer in zip(("base.raw", "jacket.raw", "pants.raw"), zip(*tiles)):
        files[name] = b"".join(map(bytes, layer))
    keys = dict(generation=generation.hex(), uv_sha256=sha256(uv).hexdigest(),
                width=WIDTH, height=HEIGHT)
    if not finish:
        output.mkdir(exist_ok=False)
        for name, data in files.items():
            with (output/name).open("xb") as stream:
                stream.write(data)
        return keys

    pixels = b"".join(composite(*p) for p in tiles)
    dimensions = pack("<II", WIDTH, HEIGHT)
    image = sha256(dimensions + pixels).digest()
    colour = (b"SURFRG01" + generation + sha256(uv).digest() + pack("<II", 1, 0)
              + dimensions + image + pixels)
    files["colour.rgba"] = colour
    for name, expected in files.items():
        with (output/name).open("rb") as stream:
            if stream.read(len(expected)+1) != expected:
                raise ValueError(f"{name} differs from the authored fixture")
    descriptor = dict(schema=1, root=0, skin_ordinal=0, generation=generation.hex(),
                      colour_sha256=sha256(colour).hexdigest(), image_sha256=image.hex())
    for name in clips:
        descriptor[name+"_sha256"] = sha256(files[name+".json"]).hexdigest()
    data = json.dumps(descriptor).encode()
    with (output/"preview.json").open("xb") as stream:
        stream.write(data)
    return dict(keys, **descriptor, preview_sha256=sha256(data).hexdigest())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--finish", action="store_true")
    args = parser.parse_args()
    try:
        print(json.dumps(generate(args.output, args.finish)))
    except (OSError, ValueError) as error:
        parser.error(str(error))
