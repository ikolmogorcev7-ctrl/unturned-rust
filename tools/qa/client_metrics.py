"""Validate one scripted Vulkan window report and extract post-warmup metrics."""
import argparse
import json
import math
from pathlib import Path
import sys


WARMUP = 30
EXACT = 65_536  # crates/client/src/profiling.rs
GPU_SCOPE = "render_commands_excluding_acquire_present_and_capture"
U32, U64 = 2**32 - 1, 2**64 - 1


def require(ok, field, reason):
    if not ok:
        raise ValueError(f"{field}: {reason}")


def record(value, field):
    require(isinstance(value, dict), field, "expected object")
    return value


def uint(value, field, low=0, high=U64):
    require(type(value) is int and low <= value <= high, field,
            f"expected integer in [{low}, {high}]")
    return value


def positive(value, field):
    # Comparing before conversion also handles integers too large for a float.
    require(type(value) in (float, int) and 0 < value <= sys.float_info.max,
            field, "expected positive finite number")
    return value


def flag(value, field):
    require(type(value) is bool, field, "expected boolean")
    return value


def check_run(report):
    require(report.get("mode") == "vulkan", "mode", "expected vulkan")
    require(report.get("camera_interpolation_enabled") is False,
            "camera_interpolation_enabled", "expected scripted input")
    flag(report.get("validation_enabled"), "validation_enabled")
    for field in ("input_overflows", "validation_errors", "validation_warnings",
                  "cleanup_device_losses"):
        uint(report.get(field), field, high=0)
    for field in ("gpu_timing_requested", "gpu_timing_active"):
        require(report.get(field) is True, field, "GPU timing required")
    require(report.get("gpu_timestamp_scope") == GPU_SCOPE, "gpu_timestamp_scope",
            "expected render commands only")

    require("capture" in report and report["capture"] is None, "capture",
            "expected null, image capture affects the final frame")
    if "mesh" in report:
        mesh = record(report["mesh"], "mesh")
        require(mesh.get("captured_slot") is None, "mesh.captured_slot", "unexpected capture slot")
    world = report.get("character_world")
    if world is not None:
        record(world, "character_world")
        if "live" in world:
            flag(world["live"], "character_world.live")
        # character_capture/world.rs omits png in the live path.
        require(world.get("png") is None and ("png" in world or world.get("live") is True),
                "character_world.png", "expected null or a live run without png")
        for field in ("validation_errors", "validation_warnings", "character_cleanup_losses"):
            if field in world:
                uint(world[field], f"character_world.{field}", high=0)


def check_mean(row, name, count):
    # The exact order statistic at rank k occupies one sample. Bound each
    # intervening block by its endpoints and the first block below by zero.
    k50, k95, k99 = ((count * p + 99) // 100 for p in (50, 95, 99))
    maximum = row["max_ms"]
    # Work in units of the maximum so even count * max_ms cannot overflow.
    p50, p95, p99 = (row[key] / maximum for key in ("p50_ms", "p95_ms", "p99_ms"))
    lower = (k95 - k50) * p50 + (k99 - k95) * p95 + (count - k99) * p99 + 1
    upper = k50 * p50 + (k95 - k50) * p95 + (k99 - k95) * p99 + (count - k99)
    total = row["mean_ms"] / maximum * count
    # The producer accumulates positive f64 values in sample order.
    tolerance = count * sys.float_info.epsilon
    require(lower * (1 - tolerance) <= total <= upper * (1 + tolerance),
            f"{name}.mean_ms", "outside bounds implied by exact percentiles")


def summary(value, name, count, *, full=False):
    row = record(value, name)
    uint(row.get("count"), f"{name}.count", count, count)
    if full and row.keys() == {"count"}:
        return
    uint(row.get("dropped"), f"{name}.dropped", high=0)
    approx = flag(row.get("approximate_percentiles"), f"{name}.approximate_percentiles")
    require(not approx or (full and count > EXACT), f"{name}.approximate_percentiles",
            "expected exact percentiles")
    ranks = ("p50_ms", "p95_ms", "p99_ms", "max_ms")
    # Only the full row can serve as a counter alone. Check any timing
    # summary it supplies, but never substitute it for post-warmup samples.
    if full and not any(key in row for key in ("mean_ms", *ranks)):
        return
    mean = positive(row.get("mean_ms"), f"{name}.mean_ms")
    last = 0
    for field in ranks:
        current = positive(row.get(field), f"{name}.{field}")
        require(current >= last, f"{name}.{field}", "decreasing percentiles or maximum")
        last = current
    if not approx:
        check_mean(row, name, count)
    else:
        require(mean <= last * (1 + count * sys.float_info.epsilon),
                f"{name}.mean_ms", "mean exceeds maximum")
    return mean, row["p99_ms"]


def cpu_timings(cpu, ticks, count):
    full = cpu.get("simulation_tick")
    after = cpu.get("simulation_tick_after_warmup")
    timings = summary(full, "cpu.simulation_tick", ticks, full=True)
    measured = summary(after, "cpu.simulation_tick_after_warmup", count)
    if timings is not None:
        # The same elapsed value contributes to both accumulators after
        # warmup. Normalize by the full maximum before multiplying by counts.
        maximum = full["max_ms"]
        require(after["max_ms"] <= maximum, "cpu.simulation_tick_after_warmup.max_ms",
                "exceeds cpu.simulation_tick.max_ms")
        total = ticks * (full["mean_ms"] / maximum)
        tail = count * (after["mean_ms"] / maximum)
        tolerance = (ticks * total + count * tail) * sys.float_info.epsilon
        # A peak absent from the tail must occur in the warmup at least once.
        minimum = 1 if after["max_ms"] < maximum else 0
        require(minimum - tolerance <= total - tail <= WARMUP + tolerance,
                "cpu.simulation_tick.mean_ms",
                "difference from cpu.simulation_tick_after_warmup is impossible for warmup")
    return measured


def usage(value, path, released):
    data = record(value, path)
    uint(data.get("errors"), f"{path}.errors", high=0)
    for suffix, limit in (("bytes", U64), ("count", U32)):
        current, peak = f"current_{suffix}", f"peak_{suffix}"
        uint(data.get(current), f"{path}.{current}", high=0 if released else limit)
        uint(data.get(peak), f"{path}.{peak}", data[current], limit)
    for phase in ("current", "peak"):
        size, count = data[f"{phase}_bytes"], data[f"{phase}_count"]
        require(count <= size and bool(count) == bool(size), f"{path}.{phase}_count",
                "inconsistent allocation count and bytes")
    return data


def aggregate(data, parts, path):
    # Current charges are simultaneous. Peaks can occur at different times:
    # their sum is an upper bound only, never the reported metric.
    for suffix in ("bytes", "count"):
        current, peak = f"current_{suffix}", f"peak_{suffix}"
        require(data[current] == sum(part[current] for part in parts),
                f"{path}.{current}", "does not match constituent charges")
        maxima = [part[peak] for part in parts]
        require(max(maxima) <= data[peak] <= sum(maxima), f"{path}.{peak}",
                "outside constituent peak bounds")


def driver(heap, index, path):
    require("driver" in heap, f"{path}.driver", "missing budget observation or null")
    observed = heap["driver"]
    samples = peak = None
    if observed is not None:
        record(observed, f"{path}.driver")
        samples = uint(observed.get("samples"), f"{path}.driver.samples", 1)
        peak = uint(observed.get("peak_observed_usage_bytes"),
                    f"{path}.driver.peak_observed_usage_bytes")
        if "usage_bytes" in observed:
            uint(observed["usage_bytes"], f"{path}.driver.usage_bytes", high=peak)
    return dict(heap=index, samples=samples, peak_observed_usage_bytes=peak)


def ledger(report, name, *, released):
    snapshot = record(report.get(name), name)
    uint(snapshot.get("effect_fallbacks"), f"{name}.effect_fallbacks", high=0)
    total = usage(snapshot.get("total"), f"{name}.total", released)
    local = usage(snapshot.get("device_local"), f"{name}.device_local", released)
    limit = uint(snapshot.get("max_count"), f"{name}.max_count", 1, U32)
    require(total["peak_count"] <= limit, f"{name}.total.peak_count", f"above {name}.max_count")
    require("total_limit" in snapshot, f"{name}.total_limit", "missing limit or null")
    if snapshot["total_limit"] is not None:
        uint(snapshot["total_limit"], f"{name}.total_limit", total["peak_bytes"])

    heaps = snapshot.get("heaps")
    require(isinstance(heaps, list) and 1 <= len(heaps) <= 16,
            f"{name}.heaps", "expected 1..16 Vulkan heaps")
    local_parts, other_parts, observations = [], [], []
    for index, heap in enumerate(heaps):
        path = f"{name}.heaps[{index}]"
        record(heap, path)
        size = uint(heap.get("size"), f"{path}.size", 1)
        part = usage(heap.get("usage"), f"{path}.usage", released)
        require(part["peak_bytes"] <= size, f"{path}.usage.peak_bytes", "above heap size")
        observation = driver(heap, index, path)
        if flag(heap.get("device_local"), f"{path}.device_local"):
            local_parts.append(part)
            observations.append(observation)
        else:
            other_parts.append(part)
    require(local_parts, f"{name}.heaps", "no device-local heap")
    aggregate(local, local_parts, f"{name}.device_local")
    aggregate(total, [local, *other_parts], f"{name}.total")
    return snapshot, observations


def memory(report):
    process = record(report.get("process_memory"), "process_memory")
    working = uint(process.get("working_set_bytes"), "process_memory.working_set_bytes", 1)
    ram = uint(process.get("peak_working_set_bytes"), "process_memory.peak_working_set_bytes", working)
    # The optional Windows commit counters are not resident memory.
    private, peak = process.get("private_commit_bytes"), process.get("peak_private_commit_bytes")
    if private is not None or peak is not None:
        uint(private, "process_memory.private_commit_bytes")
        uint(peak, "process_memory.peak_private_commit_bytes", private)
    before, observations = ledger(report, "gpu_allocations", released=False)
    after, _ = ledger(report, "gpu_after_shutdown", released=True)
    for key in ("max_count", "total_limit"):
        require(before[key] == after[key], f"gpu_after_shutdown.{key}", "changed device limits")
    require(len(before["heaps"]) == len(after["heaps"]), "gpu_after_shutdown.heaps",
            "changed heap count")
    pairs = [(key, before[key], after[key]) for key in ("total", "device_local")]
    for index, (first, last) in enumerate(zip(before["heaps"], after["heaps"])):
        for key in ("size", "device_local"):
            require(first[key] == last[key], f"gpu_after_shutdown.heaps[{index}].{key}",
                    "changed heap identity")
        pairs.append((f"heaps[{index}].usage", first["usage"], last["usage"]))
    for path, first, last in pairs:
        for key in ("peak_bytes", "peak_count"):
            require(last[key] >= first[key], f"gpu_after_shutdown.{path}.{key}",
                    "cumulative peak decreased")
    device = uint(before["device_local"]["peak_bytes"], "gpu_allocations.device_local.peak_bytes", 1)
    return ram, device, observations


def extract(report):
    """Return one comparable run. Reject incomplete or ambiguous measurements."""
    check_run(record(report, "report"))
    ticks = uint(report.get("ticks"), "ticks", WARMUP + 1000, WARMUP + EXACT)
    frames = uint(report.get("presented_frames"), "presented_frames")
    require(frames == ticks, "presented_frames", "must equal ticks from a zero start")
    count = ticks - WARMUP
    for field in ("measured_frames", "gpu_measured_frames"):
        uint(report.get(field), field, count, count)
    cpu = record(report.get("cpu"), "cpu")
    tick_mean, tick_p99 = cpu_timings(cpu, ticks, count)
    gpu_mean, gpu_p99 = summary(report.get("gpu_render"), "gpu_render", count)
    _, frame_p99 = summary(report.get("presentation"), "presentation", count)
    for field, expected in (("p99_frame_ms", frame_p99), ("average_gpu_ms", gpu_mean),
                            ("p99_gpu_ms", gpu_p99)):
        require(positive(report.get(field), field) == expected, field, "mismatched summary")
    load = positive(report.get("scene_load_ms"), "scene_load_ms")
    ram, device, observations = memory(report)
    return dict(
        metrics=dict(tick_mean_ms=tick_mean, tick_p99_ms=tick_p99,
                     gpu_mean_ms=gpu_mean, gpu_p99_ms=gpu_p99, frame_p99_ms=frame_p99,
                     load_ms=load, peak_working_set_bytes=ram, device_local_peak_bytes=device),
        samples=dict(ticks=count, gpu=count, frames=count),
        driver=observations,
    )


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, key, "duplicate JSON key")
        result[key] = value
    return result


def finite_number(token):
    number = float(token)
    require(math.isfinite(number), token, "non-finite JSON number")
    return number


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path)
    args = parser.parse_args()
    try:
        data = json.loads(args.report.read_bytes(), object_pairs_hook=unique_object,
                          parse_constant=finite_number, parse_float=finite_number)
        print(json.dumps(extract(data), allow_nan=False))
    except (OSError, ValueError, RecursionError) as error:
        parser.exit(2, f"{parser.prog}: {error}\n")


if __name__ == "__main__":
    main()
