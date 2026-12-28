"""Paired release measurements. Keep the two executables and every raw result."""
import argparse
import json
import subprocess
import sys
from pathlib import Path

import perf_compare
import profile_build as source
import profile_regions
import profile_window
from profile_build import check, fingerprint, put, strict

LABELS = ("base", "candidate")


def order(round_number):
    return LABELS if round_number % 2 else LABELS[::-1]


def run(command, folder):
    report = folder / "report.json"
    with report.open("xb") as out, (folder / "stderr.txt").open("xb") as err:
        result = subprocess.run(command, cwd=folder, stdout=out, stderr=err, timeout=300)
    check(result.returncode == 0, f"process exited with {result.returncode} in {folder}")
    return strict(report.read_bytes())


def observation(suite, scenario, root, inputs, hashes, cfg, executable):
    root.mkdir(exist_ok=False)
    if suite == "client":
        slot = root / "state.json"
        args = profile_window.command(executable, cfg, inputs, hashes, slot)
        report = run(args, root)
        rules = strict(inputs["rules"].read_bytes())
        data, gpu, actual = profile_window.validate(report, slot, cfg, hashes, rules)
        put(root / "driver.json", data.pop("driver"))
    else:
        args = profile_regions.command(executable, inputs, scenario,
                                       cfg["workers"], cfg["crossings"])
        report = run(args, root)
        data = profile_regions.validate(report, hashes, scenario, cfg["workers"], cfg["crossings"])
        gpu, actual = {}, {}
    return data, gpu, actual


def pair(suite, scenario, paths, out, rounds, workers):
    check(not out.resolve().is_relative_to(source.ROOT), "write measurements outside the checkout")
    check(type(rounds) is int and 5 <= rounds <= 31 and type(workers) is int and 1 <= workers <= 64,
          "invalid repeat or worker count")
    check(suite in source.ARTIFACTS, "unknown suite")
    check(scenario in (profile_window.SCENARIOS if suite == "client" else ("walk", "seam")),
          "scenario does not match suite")
    archived = {key: source.inspect(suite, paths[key]) for key in LABELS}
    build = archived["base"][0]["build"]
    check(archived["candidate"][0]["build"] == build, "build profiles or toolchains differ")
    device = source.platform_info()
    out.mkdir(parents=True, exist_ok=False)
    if suite == "host":
        inputs = out / "input"
        inputs.mkdir()
        hashes = profile_regions.write_fixture(inputs, scenario)
        cfg = dict(workers=workers, crossings=1024)
    else:
        inputs = profile_window.files(scenario)
        hashes = profile_window.inputs(inputs)
        cfg = profile_window.settings(scenario, workers, 1024)

    series = {}
    for key in LABELS:
        info = archived[key][0]
        put(out / (key + "-build.json"), info)
        series[key] = dict(schema=1, suite=suite, scenario=scenario, revision=info["revision"],
                           binary_sha256=info["binary_sha256"], inputs_sha256=fingerprint(hashes),
                           runs=[])
    put(out / "inputs.json", hashes)
    schedule = [order(i) for i in range(rounds + 1)]
    put(out / "order.json", dict(prime=schedule[0], measured=schedule[1:]))
    reference = None
    for i, labels in enumerate(schedule):
        for label in labels:
            # Prime each binary once in its own process. Every subsequent
            # launch has its own in-process warmup before measuring ticks.
            folder = out / f"{i:02}-{label}"
            data, graphics, actual = observation(
                suite, scenario, folder, inputs, hashes, cfg, archived[label][1])
            current = dict(hardware=dict(platform=device, gpu=graphics),
                           settings=dict(build=build, requested=cfg, observed=actual),
                           state_sha256=data["state_sha256"], samples=data["samples"])
            if reference is None:
                reference = current
                put(out / "reference.json", reference)
            check(fingerprint(reference) == fingerprint(current),
                  f"device, settings, tick counts or final state changed in {folder}")
            if i:
                series[label]["runs"].append(dict(round=i, **data))

    check(source.platform_info() == device, "machine parameters changed")
    if suite == "client":
        latest = profile_window.inputs(inputs)
    else:
        latest = {name: source.file_hash(inputs / name) for name in hashes}
    check(latest == hashes, "inputs changed during measurement")
    for label in LABELS:
        check(source.inspect(suite, paths[label]) == archived[label], "changed executable or receipt")
        series[label].update(device_sha256=fingerprint(reference["hardware"]),
                             settings_sha256=fingerprint(reference["settings"]))
        put(out / (label + ".json"), series[label])
    result = perf_compare.compare(series["base"], series["candidate"])
    put(out / "comparison.json", result)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    action = parser.add_subparsers(dest="action", required=True)
    for name in ("build", "pair"):
        cmd = action.add_parser(name)
        cmd.add_argument("--suite", choices=source.ARTIFACTS, required=True)
        cmd.add_argument("--out", type=Path, required=True)
    cmd.add_argument("--scenario", required=True)
    cmd.add_argument("--rounds", default=5, type=int)
    cmd.add_argument("--workers", default=2, type=int)
    for key in LABELS:
        cmd.add_argument("--" + key, type=Path, required=True)
    args = parser.parse_args()
    try:
        out = args.out.resolve()
        if args.action == "build":
            result = source.build(args.suite, out)
        else:
            result = pair(args.suite, args.scenario,
                          {key: getattr(args, key).resolve(strict=True) for key in LABELS},
                          out, args.rounds, args.workers)
        print(json.dumps(result, sort_keys=True, allow_nan=False))
        return 1 if result.get("regressions") else 0
    except (ValueError, KeyError, TypeError, IndexError, OverflowError, OSError,
            subprocess.SubprocessError) as err:
        print(f"measurement aborted: {err}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
