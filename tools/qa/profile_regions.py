"""Two deterministic host workloads. Wall time is diagnostic in CI."""
import argparse
from functools import lru_cache
import hashlib
import json
import math
from pathlib import Path
import re
import subprocess
import tempfile

from session_stress import profile


def check(ok, field):
    if not ok:
        raise ValueError(f"invalid host measurement: {field}")


def encoded(value):
    return json.dumps(value, separators=(",", ":"), sort_keys=True, allow_nan=False).encode()


def fixtures(route):
    # A two-cell seam with one file leaving and another entering the guard
    # band at every transition. The middle two cells remain in the cache.
    check(route in ("walk", "seam"), "route")
    falling = 1024 if route == "seam" else 0
    rules = profile(falling)
    for i, item in enumerate(rules["spawns"]):
        item["position"] = [96 + i % 64, 768, 56 + i // 64]
    x = 127.96 if falling else 127
    rules["geometry"] = dict(
        spawn=[x, 0, 64], terrain=dict(origin=[-256, 0], spacing=64,
            dimensions=[13, 3], heights=[0] * 39),
        box_colliders=[], triangle_colliders=[], ladders=[])
    files = {"rules.json": encoded(rules)}
    index = []
    for cell in (30, 32, 33, 35):
        key = dict(x=cell, y=32)
        boxes = []
        for i in range(256):
            left = (cell - 32) * 128 + (i % 16) * 8 + 1
            near = 4 + (i // 16) * 3
            bounds = dict(min=[left, 0, near], max=[left + 2, 3, near + 1])
            boxes.append(dict(id=i + 1, mask=31, bounds=bounds))
        data = encoded(dict(schema=1, key=key, colliders=boxes))
        files[f"{cell}-32.json"] = data
        index.append(dict(key=key, sha256=list(hashlib.sha256(data).digest())))
    files["index.json"] = encoded(dict(schema=1, regions=index))
    return files


def write_fixture(root, route):
    content = fixtures(route)
    for name, data in content.items():
        with (root / name).open("xb") as out:
            out.write(data)
    return {key: hashlib.sha256(data).hexdigest() for key, data in content.items()}


def duration(value, name):
    check(type(value) in (float, int) and 0 < value <= 1e10 and math.isfinite(value), name)
    return value


def check_summary(times, expected, field):
    check(type(times) is dict and type(times.get("count")) is int and
          times["count"] == expected and type(times.get("dropped")) is int and
          times["dropped"] == 0 and times.get("approximate_percentiles") is False, field)
    values = [duration(times.get(k), field + "." + k) for k in ("p50_ms","p95_ms","p99_ms","max_ms")]
    mean = duration(times.get("mean_ms"), field + ".mean_ms")
    check(values == sorted(values), field)
    # Exact nearest ranks. Equal ranks must have the same value in a short probe.
    ranks = [(expected * p + 99) // 100 for p in (50, 95, 99, 100)]
    check(all(ranks[i] < ranks[i + 1] or values[i] == values[i + 1]
              for i in range(3)), field + ".ranks")
    low = math.fsum((ranks[i + 1] - ranks[i]) * values[i] for i in range(3)) + values[-1]
    high = math.fsum((ranks[i] - (ranks[i - 1] if i else 0)) * value
                     for i, value in enumerate(values))
    check(low * (1 - 1e-10) <= mean * expected <= high * (1 + 1e-10), field + ".mean_ms")
    return mean, values[2]


@lru_cache(maxsize=2)
def cell_sizes(route):
    content = fixtures(route)
    return tuple(len(content[f"{x}-32.json"]) for x in (30, 32, 33, 35))


def worker_totals(route, crossings):
    # Walk has one warmup transition and one unused proposal at exit.
    # Seam changes center on every tick except the first and never looks
    # across another seam. Each request after startup loads one outer file.
    requests = crossings + (3 if route == "walk" else 96)
    left, middle_a, middle_b, right = cell_sizes(route)
    size = middle_a + middle_b + ((requests + 1) // 2) * left + (requests // 2) * right
    return dict(requests=requests, failures=0, attempted_files=requests + 2,
                read_files=requests + 2, read_bytes=size)


def validate(report, hashes, route, workers, crossings):
    check(type(report) is dict, "root")
    count = crossings * (28 if route == "walk" else 1)
    falling = 1024 if route == "seam" else 0
    warm = 96 if falling else 30
    check(route in ("walk", "seam") and report.get("route") == route, "route")
    for field, expected in {
        "schema": 1, "workers": workers, "ticks": count + warm, "warmup": warm,
        "reads": crossings, "evictions": crossings, "resident": 3, "falling": falling,
        "active_steps": falling * count, "advanced_steps": falling * count,
    }.items():
        check(type(report.get(field)) is int and report[field] == expected, field)
    # Include startup, warmup and the final lookahead in the work check.
    work = report.get("worker_io")
    check(type(work) is dict and all(type(work.get(k)) is int for k in (
        "requests", "failures", "attempted_files", "read_files", "read_bytes")), "worker_io")
    check(work == worker_totals(route, crossings), "region worker totals")
    check(report.get("rules_sha256") == hashes["rules.json"] and
          report.get("regions_sha256") == hashes["index.json"], "inputs")
    state = report.get("state_sha256")
    check(isinstance(state, str) and re.fullmatch("[0-9a-f]{64}", state), "state")
    memory = report.get("process_memory")
    check(type(memory) is dict and type(memory.get("working_set_bytes")) is int and
          type(memory.get("peak_working_set_bytes")) is int and
          0 < memory["working_set_bytes"] <= memory["peak_working_set_bytes"], "process_memory")
    metrics = dict(load_ms=duration(report.get("load_ms"), "load_ms"),
                   peak_working_set_bytes=memory["peak_working_set_bytes"])
    for field, label, expected in (("simulation_tick", "tick", count),
                                   ("region_transition", "region", crossings)):
        times = report.get(field)
        mean, p99 = check_summary(times, expected, field)
        metrics[label + "_mean_ms"] = mean
        metrics[label + "_p99_ms"] = p99
    # Each preparation is nested in a distinct tick. With m transitions
    # among n ticks, transition rank k cannot exceed tick rank n - m + k.
    tick, region = report["simulation_tick"], report["region_transition"]
    check(region["max_ms"] <= tick["max_ms"], "region.max_ms")
    check(region["mean_ms"] * crossings <= tick["mean_ms"] * count * (1 + 1e-10),
          "region.sum")
    for p in (50, 95, 99):
        rank = count - crossings + (crossings * p + 99) // 100
        upper = next(q for q in (50, 95, 99, 100) if (count * q + 99) // 100 >= rank)
        key = "max_ms" if upper == 100 else f"p{upper}_ms"
        check(region[f"p{p}_ms"] <= tick[key], f"region.p{p}_ms")
    return dict(metrics=metrics, samples=dict(ticks=count, regions=crossings), state_sha256=state)


def command(executable, root, route, workers, crossings):
    return [str(executable), "--rules", str(root / "rules.json"), "--regions",
            str(root / "index.json"), "--route", route, "--workers", str(workers),
            "--crossings", str(crossings), "--falling", "1024" if route == "seam" else "0"]


def smoke(exe):
    # Short probes attest to counters and state only. The comparison tool
    # rejects these counts for a wall-time baseline.
    for route in ("seam", "walk"):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp)
            digests = write_fixture(path, route)
            states = []
            for workers in (1, 4):
                result = subprocess.run(command(exe, path, route, workers, 8),
                                        check=True, stdout=subprocess.PIPE, timeout=120)
                parsed = json.loads(result.stdout)
                run = validate(parsed, digests, route, workers, 8)
                states.append(run["state_sha256"])
            check(states[0] == states[1], "thread count changed state")
            print(json.dumps(dict(route=route, state=states[0], **run["samples"],
                                   active_steps=parsed["active_steps"], advanced_steps=parsed["advanced_steps"])))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    smoke(parser.parse_args().executable.resolve(strict=True))
