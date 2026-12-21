"""Check one catalog run from the client's report and captured stderr."""
import argparse
import json
from pathlib import Path


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def verify(report, log, frames, pages, budget_mib=None, health_recovery=False):
    require(frames > 30 and report["presented_frames"] == frames, "incomplete run")
    require(report["validation_enabled"] is True, "validation disabled")
    for field in ("input_overflows", "validation_errors", "validation_warnings",
                  "cleanup_device_losses"):
        require(report[field] == 0, field)
    timing = report["presentation"]
    require(timing["count"] == frames - 30 and not timing["dropped"],
            "missing frame samples")
    requested = report["gpu_timing_requested"]
    active = report["gpu_timing_active"]
    require(requested is True or requested is False, "invalid GPU timing request")
    require(active is requested, "requested GPU timer unavailable" if requested
            else "unexpected GPU timer")
    gpu = report["gpu_render"]
    expected = frames - 30 if active else 0
    require(gpu["count"] == report["gpu_measured_frames"] == expected
            and gpu["dropped"] == 0, "incomplete or unexpected GPU samples")
    memory = report["gpu_after_shutdown"]
    for usage in [memory["total"], *(heap["usage"] for heap in memory["heaps"])]:
        require(usage["current_bytes"] == usage["current_count"] == 0,
                "live Vulkan allocation after shutdown")
    peak = memory["total"]["peak_bytes"]
    limit = memory["total_limit"]
    require(peak > 0 and (limit is None or peak <= limit), "Vulkan budget exceeded")
    if budget_mib is not None:
        require(limit == budget_mib * 2**20, "wrong Vulkan limit")
    lines = [line for line in log.splitlines() if line.startswith("item_pages ")]
    require(len(lines) == 1, "expected one page summary")
    values = {}
    for pair in lines[0].split()[1:]:
        key, value = pair.split("=")
        require(key not in values and value.isdecimal(), "bad page counter")
        values[key] = int(value)
    require(0 < pages == values["definitions"] == values["unique"], "incomplete coverage")
    require(values["failures"] == 0, "permanent page failure")
    require(values["peak_bytes"] <= 64 * 2**20 and values["scratch_peak"] <= 10 * 2**20,
            "page budget exceeded")
    require(values["reads"] >= values["uploads"] >= pages and values["live"] <= pages,
            "inconsistent page counters")
    if health_recovery:
        blocked = log.rfind("Health grayscale deferred for memory pressure")
        resumed = log.rfind("Health grayscale restored after memory pressure")
        require(0 <= blocked < resumed, "missing health recovery")
    return dict(pages=pages, uploads=values["uploads"], evictions=values["evictions"],
                pressure=values["pressure"], frames=frames, p99_ms=timing["p99_ms"],
                peak_vulkan_bytes=peak, memory=report["process_memory"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path)
    parser.add_argument("stderr", type=Path)
    parser.add_argument("--frames", type=int, required=True)
    parser.add_argument("--pages", type=int, required=True)
    parser.add_argument("--budget-mib", type=int)
    parser.add_argument("--health-recovery", action="store_true")
    args = parser.parse_args()
    print(json.dumps(verify(json.loads(args.report.read_bytes()),
                            args.stderr.read_text(encoding="utf-8-sig"), args.frames,
                            args.pages, args.budget_mib, args.health_recovery)))
