"""Offline acceptance of the pinned B2B2D UPOSCHR1 diagnostic capture.

Run Python -B b2b2d_png_oracle.py --self-test, or supply --cache PATH
--metadata PATH --png PATH. Success prints compact measurements to stdout.
Metadata needs cache_generation, frame_nodes, selected_skin_ordinal, extent,
eye, target, tint and clear. The actual eye/target/extent must be recorded
on the successful draw. Geometry and expected colors are independent inputs.
"""
import argparse
from hashlib import sha256
from io import BytesIO
import json
import math
import os
import stat
import sys

from PIL import Image

from b2b2d_oracle_mesh import load_mesh


GENERATION = "434c9f2be676f405c4076322235afb85b6888af95b5e47551569183bd74f8239"
TINT = (0.75, 0.125, 0.25, 1.0)
CLEAR = (0.36, 0.60, 0.79, 1.0)
PIXEL_MARGIN = 2.0
MAX_PIXELS = 1024 * 768
MAX_PNG = 4 * 1024 * 1024


def ensure(value, message):
    if not value:
        raise ValueError(message)


def read_bounded(path, limit):
    with open(path, "rb") as stream:
        info = os.fstat(stream.fileno())
        ensure(stat.S_ISREG(info.st_mode) and 0 < info.st_size <= limit, "file size or type")
        data = stream.read(info.st_size + 1)
        ensure(len(data) == info.st_size, "file changed size during read")
        return data


def require_vector(value, length):
    ensure(isinstance(value, (list, tuple)) and len(value) == length and
           all(type(x) in (float, int) and math.isfinite(x) for x in value), "invalid vector")
    return tuple(value)


def check_extent(extent):
    ensure(len(extent) == 2 and all(type(v) is int and 64 <= v <= 4096 for v in extent) and
           extent[0] * extent[1] <= MAX_PIXELS, "extent outside oracle limits")


def project(local, model, extent, eye, target):
    check_extent(extent)
    eye = require_vector(eye, 3)
    target = require_vector(target, 3)
    ensure(eye[:2] == target[:2] and eye[2] > target[2], "expected front view from +Z")
    width, height = extent
    scale = height / (2 * math.tan(math.radians(65.0) / 2))
    result = []
    for point in local:
        v = tuple(point) + (1.0,)
        x, y, z = [sum(a*b for a, b in zip(row, v)) for row in model[:3]]
        depth = eye[2] - z
        ensure(0.05 < depth < 300.0, "source-derived vertex outside camera depth range")
        px = width / 2 + scale * (x - eye[0]) / depth
        py = height / 2 - scale * (y - eye[1]) / depth
        # This original asset is small and numerically well-conditioned.
        ensure(abs(2 * px/width - 1) <= 0.901 and abs(2 * py/height - 1) <= 0.901,
               "source-derived vertex outside diagnostic framing margin")
        result.append((px, py))
    return result


def coverage(points, triangles, extent):
    """Scan horizontal pixel centers against the three signed edge distances.

    inner is a union of eroded triangles. outer conservatively includes points
    within the expanded edge planes and expanded bounding boxes. Only uncertain
    edge pixels between these two masks can differ in geometric classification.
    """
    w, h = extent
    masks = [bytearray(w*h) for _ in range(3)]
    rows_examined = 0
    bytes_painted = 0
    for face in triangles:
        a, b, c = [points[index] for index in face]
        area = (b[0]-a[0])*(c[1]-a[1]) - (b[1]-a[1])*(c[0]-a[0])
        sign = 1.0 if area >= 0 else -1.0
        edges = []
        for u, v in ((a, b), (b, c), (c, a)):
            dx, dy = v[0] - u[0], v[1] - u[1]
            length = math.hypot(dx, dy)
            if length:
                # Signed inward perpendicular distance at (pixel_x, pixel_y).
                edges.append((-sign * dy/length, sign * dx/length, u[0], u[1]))
        for mask, margin in zip(masks, (PIXEL_MARGIN, 0.0, -PIXEL_MARGIN)):
            if margin >= 0 and abs(area) < 1e-10:
                continue
            x_min, x_max = min(a[0], b[0], c[0]) + margin, max(a[0], b[0], c[0]) - margin
            y_min, y_max = min(a[1], b[1], c[1]) + margin, max(a[1], b[1], c[1]) - margin
            start_y, end_y = max(0, math.ceil(y_min-0.5)), min(h-1, math.floor(y_max-0.5))
            rows_examined += max(0, end_y-start_y+1)
            ensure(rows_examined <= 3_000_000, "scanline budget")
            for iy in range(start_y, end_y+1):
                lo, hi = x_min, x_max
                for nx, ny, ox, oy in edges:
                    needed = margin - ny*(iy+0.5-oy)
                    if nx > 0:
                        lo = max(lo, ox+needed/nx)
                    elif nx < 0:
                        hi = min(hi, ox+needed/nx)
                    elif needed > 0:
                        hi = lo - 1
                        break
                l, r = max(0, math.ceil(lo-0.5)), min(w-1, math.floor(hi-0.5))
                if r >= l:
                    n = r-l+1
                    bytes_painted += n
                    ensure(bytes_painted <= 100_000_000, "pixel-span budget")
                    mask[iy*w+l:iy*w+r+1] = b"\x01" * n
    return masks


def srgb(linear):
    def encode(x):
        x = 12.92*x if x <= 0.0031308 else 1.055*(x**(1/2.4))-0.055
        return math.floor(255*x+0.5)
    return tuple(encode(x) for x in linear[:3]) + (255,)


def check_image(png, extent, masks):
    w, h = extent
    ensure(0 < len(png) <= MAX_PNG, "encoded PNG over budget")
    # Pillow also exposes 16-bit RGBA as mode "RGBA" after downconversion.
    # Check the on-wire IHDR before that interpretation or any allocation.
    ensure(png[:16] == b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR" and
           png[24:28] == bytes((8, 6, 0, 0)), "expected native RGBA8 PNG header")
    with Image.open(BytesIO(png), formats=("PNG",)) as image:
        ensure(image.size == (w, h) and image.mode == "RGBA" and image.n_frames == 1,
               "expected one native RGBA8 PNG of actual extent")
        image.verify()
    with Image.open(BytesIO(png), formats=("PNG",)) as image:
        pixels = image.tobytes()
    ensure(len(pixels) == 4*w*h, "RGBA8 payload size")
    inside, nominal, outer = masks
    tint, clear = srgb(TINT), srgb(CLEAR)
    ensure(all(not outer[x] and not outer[(h-1)*w+x] for x in range(w)) and
           all(not outer[y*w] and not outer[(y+1)*w-1] for y in range(h)), "frame touches border")
    xmin, ymin, xmax, ymax = w, h, -1, -1
    colors = {bytes(tint): True, bytes(clear): False}
    total = 0
    extra = missing = 0
    for i in range(w*h):
        pixel = pixels[4*i:4*i+4]
        tinted = colors.get(pixel)
        if tinted is None:
            ensure(pixel[3] == 255, "nonopaque PNG")
            near_tint = all(abs(a-b) <= 2 for a, b in zip(pixel[:3], tint))
            near_clear = all(abs(a-b) <= 2 for a, b in zip(pixel[:3], clear))
            ensure(near_tint != near_clear, f"unexpected color at ({i%w},{i//w}): {tuple(pixel)}")
            colors[pixel] = tinted = near_tint
        if (inside[i] and not tinted) or (not outer[i] and tinted):
            raise ValueError(f"source silhouette disagrees at ({i%w},{i//w})")
        extra += int(tinted and not nominal[i])
        missing += int(not tinted and nominal[i])
        if tinted:
            total += 1
            x, y = i%w, i//w
            xmin, xmax = min(xmin,x), max(xmax,x)
            ymin, ymax = min(ymin,y), max(ymax,y)
    strong = set()
    for gy in range(24):
        for gx in range(32):
            x, y = int((gx+0.5)*w/32), int((gy+0.5)*h/24)
            if inside[y*w+x]:
                strong.add((gx,gy))
    ensure(len(strong) >= 4 and len({x for x,y in strong}) >= 2 and
           len({y for x,y in strong}) >= 2, "insufficient separated interior controls")
    ensure(total >= math.ceil(w*h/768), "insufficient visible area")
    return dict(extent=list(extent), predicted_pixels=sum(nominal), observed_tint_pixels=total,
                extra_edge_pixels=extra, missing_edge_pixels=missing,
                observed_background_pixels=w*h-total, tint_bounds_inclusive=[xmin,ymin,xmax,ymax],
                certain_interior_pixels=sum(inside), certain_exterior_pixels=w*h-sum(outer),
                uncertain_edge_pixels=sum(outer)-sum(inside), interior_grid_controls=len(strong),
                edge_margin_pixels=PIXEL_MARGIN, tint_rgba=tint, clear_rgba=clear,
                png_bytes=len(png), png_sha256=sha256(png).hexdigest())


def self_test():
    extent = (128,96)
    points = [(24.,16.),(104.,16.),(104.,80.),(24.,80.)]
    masks = coverage(points, [(0,1,2),(3,2,0),(0,0,0)], extent)
    # Construct the known rectangle from pixel coordinates, independently of coverage.
    im = Image.new("RGBA", extent, srgb(CLEAR))
    im.paste(srgb(TINT), (24,16,104,80))
    def encoded():
        out = BytesIO()
        im.save(out, format="PNG")
        return out.getvalue()
    sample = encoded()
    result = check_image(sample, extent, masks)
    ensure(result["predicted_pixels"] == result["observed_tint_pixels"] == 80*64, "rectangle area")
    ensure(result["extra_edge_pixels"] == result["missing_edge_pixels"] == 0, "rectangle mask")
    try:
        check_image(sample[:24] + b"\x10" + sample[25:], extent, masks)
    except ValueError as error:
        ensure("RGBA8 PNG header" in str(error), "wrong wire depth rejection")
    else:
        raise AssertionError("16-bit wire depth accepted")
    for xy,color in [((54,26),CLEAR), ((0,0),TINT)]:
        old = im.getpixel(xy)
        im.putpixel(xy, srgb(color))
        try:
            check_image(encoded(), extent, masks)
        except ValueError as error:
            ensure("silhouette disagrees" in str(error), "wrong negative test rejection")
        else:
            raise AssertionError("altered pixel accepted")
        im.putpixel(xy, old)
    m = [[2.,0,0,4],[0,-1.,0,0],[0,0,1.,2]]
    q, = project([(0.25,-0.5,0)], m, extent, (4,0,5), (4,0,2))
    focal = extent[1]/(2*math.tan(math.radians(32.5)))
    ensure(math.isclose(q[0], 64+focal/6) and math.isclose(q[1], 48-focal/6), "projection")
    return {"synthetic": "PASS", "rectangle_pixels": result["predicted_pixels"],
            "rejected_mutations": ["covered interior removed","background border recolored",
                                   "16-bit wire depth"]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("cache","metadata","png"):
        parser.add_argument("--"+option)
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        return self_test()
    ensure(all((args.cache,args.metadata,args.png)), "supply cache, metadata and PNG paths")
    m = json.loads(read_bounded(args.metadata, 32*1024))
    ensure(m["cache_generation"] == GENERATION and m["frame_nodes"] == [0,0] and
           all(type(v) is int for v in m["frame_nodes"]) and type(m["selected_skin_ordinal"]) is int
           and m["selected_skin_ordinal"] == 0, "unexpected generation, selected mesh or frames")
    for name,color in (("tint",TINT),("clear",CLEAR)):
        ensure(all(abs(x-y) <= 1e-6 for x,y in zip(require_vector(m[name],4),color)),
               "wrong diagnostic "+name)
    extent = tuple(m["extent"])
    check_extent(extent)
    local,model,faces = load_mesh(args.cache, GENERATION, [0,0], 0)
    ensure((len(local),len(faces)) == (464,488), "unexpected original geometry counts")
    ensure(m["schema"] == 1 and m["mode"] == "character_capture" and m["backend"] == "Vulkan"
           and m["plan_mesh_slot"] == m["frame_node"] == 0 and m["skin_count"] == 2
           and m["renderer_node"] == 3 and m["root_bone_node"] == 9
           and m["vertices"] == len(local) and m["triangle_indices"] == len(faces)*3
           and m["pose_policy"] == "SerializedDefaultsBeforeRuntime"
           and m["frame_policy"] == "CallerSelectedDiagnosticNodeFrame",
           "unexpected draw selection, policy or dimensions")
    ensure(m["validation_after_drop"] == dict(enabled=True, errors=0, warnings=0,
                                                character_cleanup_losses=0),
           "validation not enabled or teardown failure")
    stats = m["character_stats"]
    ensure(stats["mesh_count"] == 1 and 1 <= m["draw_attempts"] <= 3
           and 1 <= stats["submitted_frames"] <= m["draw_attempts"]
           and all(stats[k] == stats["submitted_frames"] for k in
                   ("submitted_draws", "completed_draws", "completed_frames"))
           and stats["index_payload_bytes"] == len(faces)*12
           and stats["position_payload_bytes"] == len(local)*12, "invalid GPU counters")
    points = project(local,model,extent,m["eye"],m["target"])
    masks = coverage(points,faces,extent)
    # Read observed pixels only after the independent source projection and masks are frozen.
    result = check_image(read_bounded(args.png,MAX_PNG), extent, masks)
    for field, measured in (("sha256", "png_sha256"), ("bytes", "png_bytes"),
                            ("tint_pixels", "observed_tint_pixels"),
                            ("background_pixels", "observed_background_pixels"),
                            ("tint_bbox_inclusive", "tint_bounds_inclusive")):
        ensure(m["png"][field] == result[measured], "PNG receipt differs: " + field)
    result.update(cache_generation=GENERATION,frame_nodes=[0,0],selected_skin_ordinal=0,
                  vertices=len(local),triangles=len(faces),eye=m["eye"],target=m["target"])
    return result


if __name__ == "__main__":
    try:
        print(json.dumps(main(), sort_keys=True))
    except (ValueError, KeyError, TypeError, OSError, ArithmeticError, SyntaxError) as exc:
        sys.exit("B2B2D PNG oracle failed: " + str(exc))
