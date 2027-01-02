"""Articulated parcel courier for the native character preview. No disk I/O.

Use fixture_bytes()[16:48].hex() as the argument to clips(). Native forward
is -Z. Each boot has a root-space translation controller. This keeps its sole
level through a transition while the knee linkage folds above it. The travel
speed is an authored 1.2 units/s at 60 ticks/s, not a gameplay speed claim.
"""
import hashlib
from math import acos, atan2, cos, degrees, hypot, sin, tau
from struct import pack

ROOT, PELVIS, CHEST, HELMET = range(4)
# sign, shoulder, elbow, hip, knee, boot
SIDES = ((1, 4, 5, 6, 7, 8), (-1, 9, 10, 11, 12, 13))
# Parent and rest pivot in native millimetres relative to root.
NODES = [(None, 0, 0, 0), (ROOT, 0, 875, 0), (PELVIS, 0, 995, 0), (CHEST, 0, 1510, 0)]
for sign, shoulder, elbow, hip, knee, boot in SIDES:
    NODES.extend(((CHEST, sign*351, 1370, 0), (shoulder, sign*351, 1070, 0),
                  (PELVIS, sign*132, 875, 0), (hip, sign*132, 500, 0),
                  (ROOT, sign*132, 125, 0)))


def geometry():
    """Native rest points, outward-facing triangles, joint index per point."""
    points, faces, joints = [], [], []

    def shell(node, x, z, *rings):
        # Each successive octagonal section gives (height, half width, half depth).
        first = len(points)
        for y, a, b in rings:
            for dx, dz in ((-.62, -1), (.62, -1), (1, -.62), (1, .62),
                           (.62, 1), (-.62, 1), (-1, .62), (-1, -.62)):
                points.append(((x + a*dx)/1000, y/1000, (z + b*dz)/1000))
                joints.append(node)
        last = len(points) - 8
        for i in range(1, 7):
            faces.extend(((first, first+i, first+i+1), (last, last+i+1, last+i)))
        for ring in range(first, last, 8):
            for i in range(8):
                a, b = ring+i, ring+(i+1) % 8
                faces.extend(((a, a+8, b+8), (a, b+8, b)))

    shell(PELVIS, 0, 0, (817, 167, 80), (900, 225, 133), (974, 193, 109))
    shell(CHEST, 0, 0, (950, 147, 99), (1080, 151, 110), (1110, 191, 133),
          (1350, 265, 172), (1448, 205, 132))
    shell(CHEST, 0, 0, (1420, 88, 88), (1542, 88, 88))
    # Chamfered cargo pod and raised lid behind the shoulders.
    shell(CHEST, 0, 217, (1065, 139, 77), (1100, 192, 113), (1400, 192, 113))
    shell(CHEST, 0, 217, (1380, 207, 123), (1422, 207, 123), (1450, 155, 88))
    shell(HELMET, 0, -13, (1505, 108, 117), (1572, 185, 163),
          (1767, 192, 183), (1854, 150, 128), (1883, 83, 91))
    shell(HELMET, 0, -149, (1640, 144, 78), (1735, 204, 100), (1757, 170, 81))
    shell(HELMET, -176, 65, (1710, 13, 13), (1935, 13, 13))
    shell(HELMET, -176, 65, (1912, 27, 27), (1950, 27, 27))
    for side, shoulder, elbow, hip, knee, boot in SIDES:
        shell(HELMET, side*193, 5, (1590, 32, 63), (1734, 32, 63))
        shell(CHEST, side*274, 0, (1325, 62, 63), (1415, 62, 63))
        arm = side*351
        shell(shoulder, arm, 0, (1062, 50, 50), (1330, 78, 75))
        shell(shoulder, arm, 0, (1266, 96, 95), (1400, 113, 125), (1450, 82, 82))
        shell(elbow, arm, 0, (833, 64, 75), (983, 91, 93), (1043, 55, 55), (1114, 55, 55))
        shell(elbow, arm, -12, (703, 55, 65), (738, 82, 99), (859, 55, 58))
        leg = side*132
        shell(hip, leg, 0, (470, 59, 58), (562, 65, 64), (788, 101, 109), (908, 87, 87))
        shell(knee, leg, 0, (100, 54, 54), (202, 62, 62), (375, 96, 88),
              (423, 93, 91), (484, 60, 59), (535, 60, 59))
        shell(knee, leg, -43, (447, 71, 72), (522, 71, 72))
        shell(boot, leg, -53, (0, 97, 166), (59, 108, 177), (92, 99, 148))
        shell(boot, leg, 0, (63, 94, 103), (166, 87, 88))
    return points, faces, joints


def _string(s):
    return pack("<I", len(s)) + s


_NAME = b"courier-fixture.assets"
_DOMAIN = b"unturned.position-only-character-cache/v1\0" + pack("<I", 1)


def _identity(pid, cls):
    return _string(_NAME) + pack("<qiQ", pid, cls, 64) + bytes([pid]) * 32


def fixture_bytes():
    """Assemble one mesh with unit joint weights and inverse rest translations."""
    data = bytearray(b"\x01" * 4)
    for tag in (1, 2, 3):
        data += bytes([tag]) * 32
    data += pack("<I", 1) + _string(b"fixtures/" + _NAME)
    data += pack("<Q", 65536) + b"\x04" * 32
    data += pack("<I", len(NODES))
    for i, (parent, x, y, z) in enumerate(NODES):
        _, px, py, pz = NODES[parent if parent is not None else ROOT]
        data += _identity(10+i, 4) + _identity(40+i, 1)
        data += pack("<I3f4f3f", 0xffffffff if parent is None else parent,
                     (x-px)/1000, (y-py)/1000, (pz-z)/1000, 0, 0, 0, 1, 1, 1, 1)
    data += pack("<I", 1) + _identity(70, 137) + _identity(71, 43)
    data += pack("<3I", ROOT, ROOT, len(NODES))
    data += b"".join(pack("<I", i) for i in range(len(NODES)))
    data += pack("<I", len(NODES))
    for _, x, y, z in NODES:
        data += pack("<16f", 1, 0, 0, -x/1000, 0, 1, 0, -y/1000,
                     0, 0, 1, z/1000, 0, 0, 0, 1)
    points, triangles, joints = geometry()
    n, count = len(points), 3 * len(triangles)
    data += pack("<I", n)
    for x, y, z in points:
        data += pack("<3f", x, y, -z)
    data += pack("<BI", 2, 2*n) + pack("<2f", 1, 0) * n
    data += pack("<I", 2*n)
    for joint in joints:
        data += pack("<2I", joint, ROOT)
    data += pack("<2I", count, count)
    for a, b, c in triangles:
        data += pack("<3I", a, c, b)
    data += pack("<I", 1) + pack("<5Ii3I", 0, 0, count, 0, count, 0, 0, 0, n)
    digest = hashlib.sha256(_DOMAIN + data).digest()
    return pack("<8sII32s", b"UPOSCHR1", 1, len(data), digest) + bytes(data)


def _step(t):
    """Flat stance and a cubic swing. Match fore/aft speed at both contacts."""
    t %= 40
    if t <= 20:
        return 0., -.2 + .02*t
    u = (t-20)/20
    h = 2 * min(u, 1-u)
    return .12*h*h*(3-2*h), .2 + .4*u*(1-6*u+4*u*u)


def soles(tick, weight=1.0):
    """Centres of the two flat sole polygons (+X first), in local native units."""
    return tuple((side*.132, weight*h, -.053+weight*z)
                 for side in (1, -1) for h, z in [_step(tick if side > 0 else tick+20)])


def _pose(tick, moving):
    phase = tau * tick / (40 if moving else 120)
    bob = -.042 + .012*sin(phase)**2 if moving else -.042
    twist = (9 if moving else 3)*cos(phase)
    values = {(PELVIS, "ty"): bob, (CHEST, "ry"): twist, (HELMET, "ry"): -.8*twist}
    if not moving:
        values[CHEST, "ty"] = .007*sin(phase)
    for side, shoulder, elbow, hip, knee, boot in SIDES:
        h, z = (0., 0.)
        if moving:
            h, z = _step(tick if side > 0 else tick+20)
            values[boot, "ty"] = h
            values[boot, "tz"] = z
        # Equal 375 mm thigh and shin. Positive hip Rx sends the knee toward -Z.
        drop = .75 + bob - h
        bend = acos(hypot(drop, z) / .75)
        values[hip, "rx"] = degrees(atan2(-z, drop) + bend)
        values[knee, "rx"] = -2 * degrees(bend)
        values[shoulder, "rx"] = -7 - side * (28 if moving else 2)*cos(phase)
        values[elbow, "rx"] = 16 - side*6*cos(phase) if moving else 11
    return values


def clips(generation: str) -> tuple[dict, dict]:
    """Return idle (120 ticks) and walk (40 ticks) as native looping clips."""
    def clip(moving):
        duration, step = (40, 2) if moving else (120, 10)
        channels = {key: [] for key in _pose(0, moving)}
        for tick in range(0, duration+1, step):
            t = tick % duration
            before, pose, after = (_pose((t+dt) % duration, moving) for dt in (-.001, 0, .001))
            for key, value in pose.items():
                tangent = (after[key]-before[key])/.002
                # Exact flat contact. Avoid differentiating across cubic joins.
                if key[0] in (8, 13):
                    u = ((t if key[0] == 8 else t+20) % 40 - 20)/20
                    if key[1] == "ty":
                        tangent = .144*u*(1-2*u) if 0 < u < .5 else (
                            -.144*(1-u)*(2*u-1) if u > .5 else 0.)
                    else:
                        tangent = .02 if u <= 0 else .02*(1-12*u+12*u*u)
                slope = round(tangent, 8)
                channels[key].append([tick, round(value, 8), slope, slope])
        tracks = [dict(node=node, channel=channel, keys=keys)
                  for (node, channel), keys in channels.items()]
        return dict(schema=1, generation=generation, duration_ticks=duration,
                    playback="loop", tracks=tracks)
    return clip(False), clip(True)
