"""Author a sprint for the QA courier and check its serialized leg curves.

At full weight the courier moves straight down -Z at 7 m/s on level ground.
The checks cover the sampled cycle, excluding fades, turns, terrain, collisions,
device output and the Rust implementation. No game resources are used.
"""
import argparse
from hashlib import sha256
import json
from math import acos, atan2, cos, degrees, hypot, isfinite, radians, sin, tau
from pathlib import Path
from struct import pack, unpack

import preview_fixture
import walker_fixture as rig

DURATION, HALF, STANCE = 36, 18, 5
TRAVEL = 7 / 60  # metres per tick
REACH = TRAVEL * STANCE / 2
SEGMENT = .375  # equal lengths of the courier's thigh and shin

# Tick, ankle (z, lift, pitch in degrees), corresponding slopes per tick.
# Both planted endpoints cancel the root's velocity. Recovery lifts the heel,
# folds the leg under the hip, then reaches forward before contact.
_CYCLE = (
    (0, (-REACH, 0., 0.), (TRAVEL, 0., 0.)),
    (STANCE, (REACH, 0., 0.), (TRAVEL, 0., 0.)),
    (8, (.48, .19, -31.), (.018, .078, -10.)),
    (13, (.46, .39, -57.), (-.023, .009, 0.)),
    (18, (.24, .38, -40.), (-.061, -.018, 6.)),
    (24, (-.19, .27, -16.), (-.065, -.011, 3.)),
    (30, (-.455, .21, 7.), (-.016, -.008, 1.)),
    (33, (-.47, .14, 8.), (.01, -.037, -1.)),
    (DURATION, (-REACH, 0., 0.), (TRAVEL, 0., 0.)),
)


def _ankle(t):
    for (a, v, s), (b, w, r) in zip(_CYCLE, _CYCLE[1:]):
        if t <= b:
            dt = b-a
            u = (t-a)/dt
            k = 1-u
            return tuple((1+2*u)*k*k*x + u*k*k*dt*p + (1+2*k)*u*u*y - k*u*u*dt*q
                         for x, p, y, q in zip(v, s, w, r))
    raise ValueError("ankle phase outside loop")


def _bounce(t):
    # Ballistic pelvis arc in flight, matching velocity at the ends of stance.
    t %= HALF
    g = 9.81 / 60**2
    if t < STANCE:
        return -.128 - g/2 * (HALF-STANCE) * t * (STANCE-t) / STANCE
    return -.128 + g/2 * (t-STANCE) * (HALF-t)


def _pose(t):
    bob = _bounce(t)
    stride = cos(tau*(t+6)/DURATION)
    lean = -11 + 2*sin(tau*t/HALF)
    values = {(rig.PELVIS, "ty"): bob, (rig.CHEST, "rx"): lean, (rig.CHEST, "ry"): -11*stride,
              (rig.HELMET, "rx"): -lean-3, (rig.HELMET, "ry"): 9*stride}
    for side, shoulder, elbow, hip, knee, boot in rig.SIDES:
        z, h, pitch = _ankle((t if side > 0 else t+HALF) % DURATION)
        drop = 2*SEGMENT + bob - h
        bend = acos(hypot(drop, z) / (2*SEGMENT))
        values[hip, "rx"] = degrees(atan2(-z, drop) + bend)
        values[knee, "rx"] = -2*degrees(bend)
        values[boot, "ty"] = h
        values[boot, "tz"] = z
        values[boot, "rx"] = pitch
        values[shoulder, "rx"] = -12 - 38*side*stride
        values[elbow, "rx"] = 78 - 15*side*stride
    return values


def run_clip(generation):
    channels = {key: [] for key in _pose(0)}
    step = .00001
    for tick in range(DURATION+1):
        t = tick % DURATION
        before, pose, after = (_pose((t+dt) % DURATION) for dt in (-step, 0, step))
        for key, value in pose.items():
            slope = (after[key]-before[key])/(2*step)
            # Do not let numerical differences across toe-off introduce slip.
            for side, *_, boot in rig.SIDES:
                if key[0] == boot and (t if side > 0 else t+HALF) % DURATION <= STANCE:
                    slope = TRAVEL if key[1] == "tz" else 0.
            channels[key].append([tick, round(value, 9), round(slope, 9), round(slope, 9)])
    tracks = [dict(node=node, channel=channel, keys=keys)
              for (node, channel), keys in channels.items()]
    return dict(schema=1, generation=generation, duration_ticks=DURATION,
                playback="loop", tracks=tracks)


def _f32(x):
    return unpack("<f", pack("<f", x))[0]


def _sample(keys, t):
    # Independent cubic Bezier evaluation of unit spans after f32 decoding.
    i = int(t)
    u = t-i
    v = 1-u
    _, a, _, da = keys[i]
    _, b, db, _ = keys[i+1]
    return _f32(v**3*a + v*v*u*(3*a+da) + v*u*u*(3*b-db) + u**3*b)


def check(clip):
    """Measure linkage, ground clearance and planted motion at 960 Hz."""
    if clip["duration_ticks"] != DURATION or clip["playback"] != "loop":
        raise ValueError("expected a 36-tick loop")
    curves = {}
    for track in clip["tracks"]:
        keys = [tuple(map(_f32, k)) for k in track["keys"]]
        if [k[0] for k in keys] != list(range(DURATION+1)) or keys[0][1:] != keys[-1][1:]:
            raise ValueError("run loop time, value or tangent mismatch")
        if not all(isfinite(x) for k in keys for x in k):
            raise ValueError("nonfinite key")
        curves[track["node"], track["channel"]] = keys
    points, _, joints = rig.geometry()
    soles = {boot: [z for (_, y, z), node in zip(points, joints) if node == boot and y == 0]
             for *_, boot in rig.SIDES}
    for _, _, _, hip, knee, boot in rig.SIDES:
        levels = [rig.NODES[j][2] for j in (hip, knee, boot)]
        if any((a-b)/1000 != SEGMENT for a, b in zip(levels, levels[1:])):
            raise ValueError("expected equal thigh and shin lengths")
    if not all(len(sole) == 8 for sole in soles.values()):
        raise ValueError("expected two octagonal soles")
    slip = gap = 0.
    flight = 0
    for sample in range(DURATION*16):
        t = sample/16
        pose = {k: _sample(keys, t) for k, keys in curves.items()}
        airborne = True
        for side, _, _, hip, knee, boot in rig.SIDES:
            phase = (t if side > 0 else t+HALF) % DURATION
            z, h = pose[boot, "tz"], pose[boot, "ty"]
            a = radians(pose[hip, "rx"])
            b = a + radians(pose[knee, "rx"])
            # Forward kinematics from the rig pivots, independent of the ankle
            # controller. The lower leg should end at the translated boot.
            drop = (rig.NODES[hip][2] - rig.NODES[boot][2])/1000 + pose[rig.PELVIS, "ty"] - h
            gap = max(gap, hypot(drop - SEGMENT*(cos(a)+cos(b)),
                                 z + SEGMENT*(sin(a)+sin(b))))
            pivot = rig.NODES[boot][2]/1000
            pitch = radians(pose[boot, "rx"])
            for p in soles[boot]:
                y = h + pivot*(1-cos(pitch)) - p*sin(pitch)
                if phase <= STANCE:
                    airborne = False
                    world_z = z - TRAVEL*phase + p*cos(pitch) - pivot*sin(pitch)
                    slip = max(slip, hypot(y, world_z - (p-REACH)))
                elif y <= 0:
                    raise ValueError(f"boot {boot} touches early at {t}")
        flight += airborne
    if slip > 1e-6 or gap > .0002 or not flight:
        raise ValueError(f"run check failed: slip={slip}, ankle gap={gap}, flight={flight}")
    return dict(max_slip_m=slip, max_ankle_gap_m=gap, flight_samples=flight,
                samples=DURATION*16)


def generate(output):
    keys = preview_fixture.generate("walker", 0, output)
    previous = keys.pop("preview_sha256")
    run = json.dumps(run_clip(keys["generation"]), allow_nan=False).encode()
    if len(run) > 65536:
        raise ValueError("run clip exceeds the client byte budget")
    check(json.loads(run))
    keys["run_sha256"] = sha256(run).hexdigest()
    preview = json.dumps(dict(schema=1, root=0, skin_ordinal=0, **keys)).encode()
    if output is not None:
        with (output / "run.json").open("xb") as stream:
            stream.write(run)
        # preview_fixture exclusively created this directory and the descriptor.
        # Reject changes to its file before extending it with the sprint key.
        with (output / "preview.json").open("r+b") as stream:
            if sha256(stream.read(4097)).hexdigest() != previous:
                raise ValueError("preview changed during generation")
            stream.seek(0)
            stream.write(preview)
            stream.truncate()
    keys["preview_sha256"] = sha256(preview).hexdigest()
    return keys


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", nargs="?", type=Path, help="New output directory")
    args = parser.parse_args()
    try:
        print(json.dumps(generate(args.output)))
    except (OSError, ValueError) as error:
        parser.error(str(error))
