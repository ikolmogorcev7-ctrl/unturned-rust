"""Compare ordered, paired runs on one device. Exit 0/1/2 for OK/regression/invalid."""
import argparse
from decimal import Decimal, InvalidOperation
from fractions import Fraction
import json
import math
from pathlib import Path
import re
from statistics import median
import sys


DIGEST = re.compile(r"[0-9a-f]{64}")
BUILD = ("revision", "binary_sha256")
FINGERPRINTS = ("device_sha256", "settings_sha256", "inputs_sha256")
CONTEXT = ("schema", "suite", "scenario", *FINGERPRINTS)
SAMPLES = {"client": ("ticks", "gpu", "frames"), "host": ("ticks", "regions")}
METRICS = {
    "client": ("tick_mean_ms", "tick_p99_ms", "gpu_mean_ms", "gpu_p99_ms", "frame_p99_ms",
               "load_ms", "peak_working_set_bytes", "device_local_peak_bytes"),
    "host": ("tick_mean_ms", "tick_p99_ms", "region_mean_ms", "region_p99_ms",
             "load_ms", "peak_working_set_bytes"),
}


def fields(obj, names, path, *, exact=True):
    if not isinstance(obj, dict):
        raise ValueError(f"{path}: expected an object")
    missing = set(names).difference(obj)
    if missing:
        raise ValueError(f"{path}: missing {', '.join(sorted(missing))}")
    if exact and len(obj) != len(names):
        raise ValueError(f"{path}: unexpected fields, expected {', '.join(names)}")


def digest(value, path):
    if not isinstance(value, str) or not DIGEST.fullmatch(value):
        raise ValueError(f"{path}: expected 64 lowercase hex digits")


def measurement(value, name, path):
    if type(value) is int and value > 0:
        return Fraction(value)
    if name.endswith("_bytes"):
        raise ValueError(f"{path}.{name}: expected a positive integer")
    if type(value) not in (float, Decimal) or not 0 < float(value) < math.inf:
        raise ValueError(f"{path}.{name}: expected a finite positive time")
    # Use the decimal spelling for API floats and the original token for JSON.
    # No binary rounding in the even median or in the strict 10% comparison.
    return Fraction(str(value))


def validate(series, label):
    fields(series, (*CONTEXT, *BUILD, "runs"), label, exact=False)
    if type(series["schema"]) is not int or series["schema"] != 1:
        raise ValueError(f"{label}.schema: expected 1")
    suite = series["suite"]
    if not isinstance(suite, str) or suite not in METRICS:
        raise ValueError(f"{label}.suite: expected client or host")
    if not isinstance(series["scenario"], str) or not series["scenario"].strip():
        raise ValueError(f"{label}.scenario: expected a nonempty string")
    for name in (*BUILD, *FINGERPRINTS):
        digest(series[name], f"{label}.{name}")

    runs = series["runs"]
    if not isinstance(runs, list) or not 5 <= len(runs) <= 31:
        raise ValueError(f"{label}.runs: expected 5 to 31 rounds")
    columns = {name: [] for name in METRICS[suite]}
    for index, run in enumerate(runs):
        path = f"{label}.runs[{index}]"
        fields(run, ("round", "state_sha256", "samples", "metrics"), path)
        if type(run["round"]) is not int or run["round"] != index + 1:
            raise ValueError(f"{path}.round: expected {index + 1}")
        digest(run["state_sha256"], f"{path}.state_sha256")
        counts = run["samples"]
        fields(counts, SAMPLES[suite], f"{path}.samples")
        for name, count in counts.items():
            if type(count) is not int or count < 1000:
                raise ValueError(f"{path}.samples.{name}: expected an integer >= 1000")
        if suite == "client" and not counts["ticks"] == counts["gpu"] == counts["frames"]:
            raise ValueError(f"{path}.samples: unequal client counters")
        for key in ("state_sha256", "samples"):
            if run[key] != runs[0][key]:
                raise ValueError(f"{path}.{key}: differs from first round")
        fields(run["metrics"], columns, f"{path}.metrics")
        for name, values in columns.items():
            values.append(measurement(run["metrics"][name], name, f"{path}.metrics"))
    return columns


def number(value):
    """Round only for the report. Preserve integer medians including large byte counts."""
    if value.denominator == 1:
        return value.numerator
    try:
        return float(value)
    except OverflowError as error:
        raise ValueError("result outside JSON numeric range") from error


def change_pct(before, after):
    return 100 * (after - before) / before


def metric(before, after, required):
    # Median uses sorted copies. Paired changes must still follow round order.
    old, new = median(before), median(after)
    change = change_pct(old, new)
    changes = [change_pct(a, b) for a, b in zip(before, after, strict=True)]
    count = sum(delta > 10 for delta in changes)
    if change <= 10:
        reason = "median_within_limit"
    elif count < required:
        reason = "too_few_pairs"
    else:
        reason = "regression"
    return dict(base_median=number(old), candidate_median=number(new), change_pct=number(change),
                paired_change_pct=[number(delta) for delta in changes],
                regressed_pairs=count, reason=reason)


def compare(base, candidate):
    """Return all per-metric decisions. Reject mismatched workloads with ValueError."""
    before = validate(base, "base")
    after = validate(candidate, "candidate")
    for name in CONTEXT:
        if base[name] != candidate[name]:
            raise ValueError(f"different {name}")
    rounds = len(base["runs"])
    if rounds != len(candidate["runs"]):
        raise ValueError("different number of rounds")
    first = base["runs"][0]
    for name in ("samples", "state_sha256"):
        if first[name] != candidate["runs"][0][name]:
            raise ValueError(f"different {name}")

    required = (4 * rounds + 4) // 5
    results = {name: metric(before[name], after[name], required) for name in before}
    return dict(
        **{key: base[key] for key in CONTEXT},
        base={key: base[key] for key in BUILD}, candidate={key: candidate[key] for key in BUILD},
        rounds=rounds, required_pairs=required, samples=first["samples"].copy(),
        state_sha256=first["state_sha256"], metrics=results,
        regressions=[k for k, v in results.items() if v["reason"] == "regression"],
    )


def unique_object(pairs):
    obj = {}
    for key, value in pairs:
        if key in obj:
            raise ValueError(f"duplicate JSON key {key!r}")
        obj[key] = value
    return obj


def invalid_constant(token):
    raise ValueError(f"invalid JSON number {token}")


def read(path):
    try:
        return json.loads(path.read_bytes(), object_pairs_hook=unique_object,
                          parse_constant=invalid_constant, parse_float=Decimal)
    except InvalidOperation as error:
        raise ValueError(f"{path}: decimal exponent out of range") from error
    except (ValueError, RecursionError) as error:
        raise ValueError(f"{path}: {error}") from error


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base", type=Path)
    parser.add_argument("candidate", type=Path)
    args = parser.parse_args()
    try:
        result = compare(read(args.base), read(args.candidate))
        print(json.dumps(result, allow_nan=False))
    except (OSError, ValueError) as error:
        parser.exit(2, f"comparison failed: {error}\n")
    return int(bool(result["regressions"]))


if __name__ == "__main__":
    sys.exit(main())
