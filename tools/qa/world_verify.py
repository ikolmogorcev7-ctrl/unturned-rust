"""Verify an unobstructed synthetic world_fixture marker on varied backgrounds.

Use Python -B with tools/qa on PYTHONPATH. Angles are radians, vectors are
native-world XYZ. The silhouette requires a unique opaque tint and full visibility.
Example for an arbitrary placement with a fixed camera:
python -B world_verify.py --png moved.png --eye 3 2.4 14 --target 0 1 10 --feet 0 0 8.5 --yaw 0
"""
import argparse
from hashlib import sha256
from io import BytesIO
import json
import math
from struct import unpack_from
import sys

from PIL import Image, ImageChops, ImageDraw

import b2b2d_png_oracle as oracle
from world_fixture import NATIVE_POINTS, NATIVE_TRIANGLES, SOURCE_TRANSLATION


def _unit(v):
    length = math.hypot(*v)
    oracle.ensure(0 < length < math.inf, "degenerate camera direction or up axis")
    return tuple(x / length for x in v)


def _dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def project(extent, eye, target, feet, yaw, local=NATIVE_POINTS):
    """Scalar right-handed look-at and perspective. Model = T(feet) * Ry(-yaw)."""
    oracle.check_extent(extent)
    w, h = extent
    eye, target, feet = (oracle.require_vector(v, 3) for v in (eye, target, feet))
    oracle.ensure(type(yaw) in (float, int) and math.isfinite(yaw), "invalid yaw")
    forward = _unit(tuple(t - e for t, e in zip(target, eye)))
    fx, fy, fz = forward
    rx, _, rz = right = _unit((-fz, 0.0, fx))  # forward cross world up
    up = (-rz * fy, rz * fx - rx * fz, rx * fy)
    focal = h / (2 * math.tan(math.radians(32.5)))
    c, s = math.cos(yaw), math.sin(yaw)
    result = []
    for x, y, z in local:
        delta = (feet[0] + c*x - s*z - eye[0], feet[1] + y - eye[1],
                 feet[2] + s*x + c*z - eye[2])
        depth = _dot(delta, forward)
        oracle.ensure(0.05 < depth < 300.0, "marker outside camera depth range")
        px = w / 2 + focal * _dot(delta, right) / depth
        py = h / 2 - focal * _dot(delta, up) / depth
        oracle.ensure(0 < px < w and 0 < py < h, "marker outside camera frame")
        result.append((px, py))
    return result


def _measure(png, extent, masks):
    """Only the marker tint is reserved. Other scene pixels may be arbitrary."""
    w, h = extent
    oracle.ensure(png[24:28] == bytes((8, 6, 0, 0)), "expected RGBA8 PNG")
    with Image.open(BytesIO(png), formats=("PNG",)) as image:
        oracle.ensure(image.mode == "RGBA" and image.size == extent and image.n_frames == 1,
                      "expected one RGBA8 frame")
        image.verify()
    tint = oracle.srgb(oracle.TINT)
    with Image.open(BytesIO(png), formats=("PNG",)) as image:
        observed = Image.new("L", extent, 1)
        for channel, required, tolerance in zip(image.split(), tint, (2, 2, 2, 0)):
            table = [int(abs(v - required) <= tolerance) for v in range(256)]
            observed = ImageChops.darker(observed, channel.point(table))
    inside, nominal, outer = (Image.frombytes("L", extent, bytes(mask)) for mask in masks)
    oracle.ensure(outer.getbbox() is not None, "empty outer mask")
    left, top, right, bottom = outer.getbbox()
    oracle.ensure(left > 0 and top > 0 and right < w and bottom < h, "marker touches border")
    for a, b, label in ((inside, observed, "missing interior"), (observed, outer, "extra tint")):
        errors = ImageChops.subtract(a, b).histogram()[1]
        oracle.ensure(errors == 0, f"silhouette disagrees: {errors} {label} pixels")
    # At z=8.5 the 32x24 diagnostic grid has only three inner samples.
    controls = {(i, j) for j in range(48) for i in range(64)
                if inside.getpixel((int((i + 0.5) * w / 64), int((j + 0.5) * h / 48)))}
    oracle.ensure(len(controls) >= 4 and len({x for x, y in controls}) >= 2 and
                  len({y for x, y in controls}) >= 2, "insufficient inner controls")
    count = observed.histogram()[1]
    oracle.ensure(count >= math.ceil(w*h/768), "insufficient visible marker area")
    x, y, x1, y1 = observed.getbbox()
    return dict(extent=list(extent), predicted_pixels=sum(masks[1]), observed_tint_pixels=count,
                tint_bounds_inclusive=[x, y, x1 - 1, y1 - 1], tint_rgba=tint,
                certain_interior_pixels=sum(masks[0]), certain_exterior_pixels=w*h-sum(masks[2]),
                uncertain_edge_pixels=sum(masks[2])-sum(masks[0]),
                extra_edge_pixels=ImageChops.subtract(observed, nominal).histogram()[1],
                missing_edge_pixels=ImageChops.subtract(nominal, observed).histogram()[1],
                edge_margin_pixels=oracle.PIXEL_MARGIN, interior_grid_controls=len(controls),
                png_bytes=len(png), png_sha256=sha256(png).hexdigest())


def verify_bytes(png, eye, target, feet, yaw, local=NATIVE_POINTS, triangles=NATIVE_TRIANGLES):
    oracle.ensure(33 <= len(png) <= oracle.MAX_PNG and
                  png[:16] == b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR", "invalid PNG header or size")
    extent = unpack_from(">2I", png, 16)
    points = project(extent, eye, target, feet, yaw, local)
    masks = oracle.coverage(points, triangles, extent)
    bbox = Image.frombytes("L", extent, bytes(masks[1])).getbbox()
    oracle.ensure(bbox is not None, "empty nominal mask")
    left, top, right, bottom = bbox
    predicted = [left, top, right - 1, bottom - 1]
    result = _measure(png, extent, masks)
    observed = result["tint_bounds_inclusive"]
    errors = [abs(a - b) for a, b in zip(predicted, observed)]
    oracle.ensure(max(errors) <= oracle.PIXEL_MARGIN, "marker bounding box mismatch")
    result.update(predicted_bounds_inclusive=predicted, bbox_max_error_pixels=max(errors),
                  eye=eye, target=target, feet=feet, yaw_radians=yaw,
                  vertices=len(points), triangles=len(triangles))
    return result


def verify(path, eye, target, feet, yaw):
    return verify_bytes(oracle.read_bounded(path, oracle.MAX_PNG), eye, target, feet, yaw)


def self_test():
    extent = (512, 384)
    start, feet = (0., 0., 10.), (0., 0., 8.5)
    eye, target = (3., 2.4, 14.), (0., 1., 10.)
    focal = 192 / math.tan(math.radians(32.5))
    distance = math.sqrt(26.96)

    def render(position, quarter=0, extra=False):
        # Independent oblique camera expansion and Pillow polygon rasterization.
        # No project(), coverage(), or predicted mask used for reference pixels.
        image = Image.new("RGBA", extent, (37, 71, 151, 255))
        draw = ImageDraw.Draw(image)
        draw.rectangle((0, 191, 511, 383), fill=(155, 145, 110, 255))
        u, v, w = position
        points = []
        for x, y, z in NATIVE_POINTS:
            if quarter:
                x, z = -quarter*z, quarter*x
            a, b, c = u + x, v + y - 1, w + z - 10
            depth = distance - (3*a + 1.4*b + 4*c) / distance
            if depth <= 0.05 or depth >= 300:
                continue
            points.append((256 + focal * (0.8*a - 0.6*c) / depth,
                           192 - focal * (-0.84*a + 5*b - 1.12*c) / (distance*depth)))
        if any(0 <= px < 512 and 0 <= py < 384 for px, py in points):
            oracle.ensure(len(points) == len(NATIVE_POINTS), "partial fixture clipping")
            for face in NATIVE_TRIANGLES:
                draw.polygon([points[i] for i in face], fill=oracle.srgb(oracle.TINT))
        if extra:
            image.putpixel((0, 0), oracle.srgb(oracle.TINT))
        output = BytesIO()
        image.save(output, format="PNG")
        return output.getvalue()

    initial = render(start)
    before = verify_bytes(initial, eye, target, start, 0)
    good = verify_bytes(render(feet), eye, target, feet, 0)
    verify_bytes(render(feet, 1), eye, target, feet, math.pi / 2)
    x, y, z = SOURCE_TRANSLATION
    residual = tuple(p + d for p, d in zip(feet, (x, y, -z)))
    failures = {}
    for name, png, yaw in (("stuck_at_start", initial, 0),
                           ("twice_motion", render((0, 0, 7)), 0),
                           ("extra_tint_pixel", render(feet, extra=True), 0),
                           ("twice_feet", render(tuple(2*p for p in feet)), 0),
                           ("retained_source_origin", render(residual), 0),
                           ("wrong_yaw_sign", render(feet, -1), math.pi / 2)):
        try:
            verify_bytes(png, eye, target, feet, yaw)
        except ValueError as error:
            expected = "1 extra tint" if name == "extra_tint_pixel" else "missing interior"
            oracle.ensure(expected in str(error), "unexpected failure: " + str(error))
            failures[name] = str(error)
        else:
            raise AssertionError("accepted " + name)
    return dict(synthetic="PASS", rejected=failures, start_bounds=before["tint_bounds_inclusive"],
                moved_bounds=good["tint_bounds_inclusive"],
                predicted_bounds=good["predicted_bounds_inclusive"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--png")
    for flag in ("eye", "target", "feet"):
        parser.add_argument("--" + flag, type=float, nargs=3, metavar=("X", "Y", "Z"))
    parser.add_argument("--yaw", type=float, help="player yaw in radians")
    args = parser.parse_args()
    inputs = (args.png, args.eye, args.target, args.feet, args.yaw)
    if args.self_test:
        if any(v is not None for v in inputs):
            parser.error("--self-test cannot be combined with capture verification")
        return self_test()
    if any(v is None for v in inputs):
        parser.error("supply --png, --eye, --target, --feet, --yaw")
    return verify(args.png, args.eye, args.target, args.feet, args.yaw)


if __name__ == "__main__":
    try:
        print(json.dumps(main(), sort_keys=True))
    except (ValueError, TypeError, OSError, ArithmeticError, SyntaxError) as error:
        sys.exit("Synthetic marker verification failed: " + str(error))
