"""Synthetic report pairs only. No timing, game data or device required."""
from copy import deepcopy
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from perf_compare import compare


def series(suite="client", rounds=5):
    timings = dict(tick_mean_ms=100, tick_p99_ms=200, load_ms=300, peak_working_set_bytes=400)
    if suite == "client":
        timings.update(gpu_mean_ms=500, gpu_p99_ms=600, frame_p99_ms=700, device_local_peak_bytes=800)
        counts = dict(ticks=1000, frames=1000, gpu=1000)
    else:
        timings.update(region_mean_ms=500, region_p99_ms=600)
        counts = dict(ticks=2000, regions=1000)
    runs = [dict(round=i, state_sha256="f"*64, samples=counts.copy(), metrics=timings.copy())
            for i in range(1, rounds + 1)]
    return dict(schema=1, suite=suite, scenario="stationary", revision="a"*64, binary_sha256="b"*64,
                device_sha256="c"*64, settings_sha256="d"*64, inputs_sha256="e"*64, runs=runs)


def column(values, name="load_ms", suite="client"):
    data = series(suite, len(values))
    for run, value in zip(data["runs"], values, strict=True):
        run["metrics"][name] = value
    return data


class Comparison(unittest.TestCase):
    def test_control_and_build_metadata(self):
        for suite in ("client", "host"):
            a = series(suite)
            b = deepcopy(a)
            self.assertEqual(compare(a, b)["regressions"], [])
            b.update(revision="1"*64, binary_sha256="2"*64)
            report = compare(a, b)
            self.assertEqual(report["regressions"], [])
            for key in ("schema", "suite", "scenario", "device_sha256", "settings_sha256", "inputs_sha256"):
                self.assertEqual(report[key], a[key])
            for key in ("samples", "state_sha256"):
                self.assertEqual(report[key], a["runs"][0][key])
            for label, data in (("base", a), ("candidate", b)):
                self.assertEqual(report[label], {k: data[k] for k in ("revision", "binary_sha256")})
            self.assertEqual(report["rounds"], 5)
            self.assertEqual(report["required_pairs"], 4)
            self.assertEqual(report["metrics"].keys(), a["runs"][0]["metrics"].keys())
            for name, result in report["metrics"].items():
                self.assertEqual(result["base_median"], a["runs"][0]["metrics"][name])
                self.assertEqual(result["candidate_median"], result["base_median"])
                self.assertEqual(result["paired_change_pct"], [0]*5)

    def test_every_metric_independently_and_multiple_regressions(self):
        for suite in ("client", "host"):
            a = series(suite)
            names = list(a["runs"][0]["metrics"])
            for fields in [[name] for name in names] + [names]:
                with self.subTest(suite=suite, fields=fields):
                    b = deepcopy(a)
                    for run in b["runs"]:
                        for key in fields:
                            run["metrics"][key] *= 2
                    result = compare(a, b)
                    self.assertCountEqual(result["regressions"], fields)
                    for key in fields:
                        self.assertEqual(result["metrics"][key]["reason"], "regression")
                        self.assertEqual(result["metrics"][key]["change_pct"], 100)

    def test_single_spike_and_a_speedup(self):
        a = column([100]*5)
        b = column([100, 1000000, 100, 50, 100])
        report = compare(a, b)
        self.assertEqual(report["regressions"], [])
        self.assertEqual(report["metrics"]["load_ms"], dict(
            base_median=100, candidate_median=100, change_pct=0, regressed_pairs=1,
            paired_change_pct=[0, 999900, 0, -50, 0], reason="median_within_limit"))

    def test_threshold_uses_decimal_values_and_exact_bytes(self):
        for old, new, key in ((0.1, 0.11, "tick_mean_ms"), (0.7, 0.77, "load_ms"),
                              (10**18, 11 * 10**17, "peak_working_set_bytes")):
            metric = compare(column([old]*5, key), column([new]*5, key))["metrics"][key]
            self.assertEqual(metric["change_pct"], 10)
            self.assertEqual(metric["regressed_pairs"], 0)
            self.assertEqual(metric["reason"], "median_within_limit")
        key = "device_local_peak_bytes"
        above = compare(column([10**18]*6, key), column([11 * 10**17 + 1]*6, key))
        self.assertEqual(above["regressions"], [key])

    def test_even_medians_half_step_and_strict_boundary(self):
        a = column([98, 99, 100, 101, 102, 103])
        for high, expected in ((110.6, []), (110.62, ["load_ms"])):
            # Middle pair 110.5 and 110.6 gives 110.55 = 1.10 * 100.5.
            # Only the fourth pair is below the strict increase.
            b = column([109, 110, 110.5, high, 113, 114])
            report = compare(a, b)
            metric = report["metrics"]["load_ms"]
            self.assertEqual(metric["base_median"], 100.5)
            self.assertEqual(metric["candidate_median"], 110.56 if expected else 110.55)
            self.assertEqual(metric["regressed_pairs"], 5)
            self.assertEqual(report["regressions"], expected)
            if not expected:
                self.assertEqual(metric["change_pct"], 10)

    def test_pair_count_ceiling_and_exactly_ten_percent_pairs(self):
        for n, needed in ((5, 4), (6, 5), (10, 8), (31, 25)):
            for hits in (needed - 1, needed):
                with self.subTest(n=n, hits=hits):
                    a = column([100]*n)
                    b = column([111]*hits + [110]*(n-hits))
                    result = compare(a, b)
                    self.assertEqual(result["required_pairs"], needed)
                    metric = result["metrics"]["load_ms"]
                    self.assertEqual(metric["change_pct"], 11)
                    self.assertEqual(metric["regressed_pairs"], hits)
                    self.assertEqual(metric["reason"], "regression" if hits == needed else "too_few_pairs")
                    self.assertEqual(result["regressions"], ["load_ms"] if hits == needed else [])

    def test_pair_order_and_median_are_independent(self):
        a = column([10, 20, 30, 40, 50])
        b = column([33, 23, 32, 46, 60])
        original = deepcopy(b)
        metric = compare(a, b)["metrics"]["load_ms"]
        self.assertEqual(b, original)
        self.assertEqual(metric["regressed_pairs"], 4)
        self.assertEqual(metric["paired_change_pct"], [230, 15, 100/15, 15, 20])
        self.assertEqual(metric["change_pct"], 10)
        self.assertEqual(metric["reason"], "median_within_limit")
        # Same candidate distribution, different matching by round.
        base = column([100, 110, 120, 130, 140])
        self.assertEqual(compare(base, column([120, 130, 140, 150, 160]))["regressions"], ["load_ms"])
        result = compare(base, column([160, 150, 140, 130, 120]))
        self.assertEqual(result["metrics"]["load_ms"]["regressed_pairs"], 3)
        self.assertEqual(result["metrics"]["load_ms"]["reason"], "too_few_pairs")



class Validation(unittest.TestCase):
    def test_required_metadata_and_hashes(self):
        for key in series():
            a = series()
            del a[key]
            with self.subTest(missing=key), self.assertRaisesRegex(ValueError, key):
                compare(a, series())
        for key in ("revision", "binary_sha256", "settings_sha256", "device_sha256", "inputs_sha256"):
            for value in ("A"*64, "0"*63, "0"*65, "g"*64, "a"*63 + "\n", None, True, 1):
                with self.subTest(key=key, value=value), self.assertRaisesRegex(ValueError, key):
                    compare(series(), dict(series(), **{key: value}))
        for key, bad in (("schema", [True, 1.0, 0, 2]), ("suite", ["server", None, []]),
                         ("scenario", ["", "  ", 7, None]), ("runs", [None, {}, []])):
            for value in bad:
                with self.subTest(key=key, value=value), self.assertRaisesRegex(ValueError, key):
                    compare(dict(series(), **{key: value}), series())

    def test_incompatible_context_and_different_round_counts(self):
        for key in ("device_sha256", "settings_sha256", "inputs_sha256", "scenario"):
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, key):
                compare(series(), dict(series(), **{key: "9"*64}))
        with self.assertRaisesRegex(ValueError, "suite"):
            compare(series(), series("host"))
        with self.assertRaisesRegex(ValueError, "number of rounds"):
            compare(series(), series(rounds=6))

    def test_full_state_and_counts_constant_across_both_series(self):
        for suite in ("client", "host"):
            for key, value in (("state_sha256", "8"*64), ("state_sha256", "0"*63),
                               ("samples", dict.fromkeys(series(suite)["runs"][0]["samples"], 1500))):
                for indices in ([2], range(5)):
                    a, b = series(suite), series(suite)
                    for i in indices:
                        b["runs"][i][key] = value
                    with self.subTest(key=key, indices=indices), self.assertRaisesRegex(ValueError, key):
                        compare(a, b)
                # Matching each pair alone cannot authorize different workloads between rounds.
                a["runs"][2][key] = value
                with self.assertRaisesRegex(ValueError, key):
                    compare(a, deepcopy(a))

    def test_rounds_have_no_gap_duplicate_or_reordering(self):
        for n in (4, 32):
            with self.assertRaisesRegex(ValueError, "runs"):
                compare(series(rounds=n), series(rounds=n))
        for order in ([True, 2, 3, 4, 5], [1, 2, 3.0, 4, 5], [1, 2, 2, 4, 5],
                      [1, 3, 2, 4, 5], [1, 2, 3, 4, 6], [0, 1, 2, 3, 4]):
            b = series()
            for run, index in zip(b["runs"], order, strict=True):
                run["round"] = index
            with self.subTest(order=order), self.assertRaisesRegex(ValueError, "round"):
                compare(series(), b)

    def test_fields_exact_at_each_run_level(self):
        for suite in ("client", "host"):
            for key in (None, "samples", "metrics"):
                for action in ("add", "remove", "malformed"):
                    b = series(suite)
                    run = b["runs"][-1]
                    fields = run if key is None else run[key]
                    if action == "add":
                        fields["extra"] = 1
                    elif action == "remove":
                        fields.pop(next(iter(fields)))
                    elif key is None:
                        b["runs"][-1] = None
                    else:
                        run[key] = []
                    with self.subTest(key=key, action=action), self.assertRaises(ValueError):
                        compare(series(suite), b)

    def test_sample_range_and_equal_client_counts(self):
        for suite in ("client", "host"):
            for key in series(suite)["runs"][0]["samples"]:
                for bad in (True, 1000.0, "1000", 999, -1):
                    a = series(suite)
                    for run in a["runs"]:
                        run["samples"][key] = bad
                    with self.subTest(key=key, bad=bad), self.assertRaisesRegex(ValueError, key):
                        compare(a, deepcopy(a))
        a = series()
        for run in a["runs"]:
            run["samples"]["gpu"] = 1001
        with self.assertRaisesRegex(ValueError, "samples"):
            compare(a, deepcopy(a))

    def test_invalid_times_and_bytes(self):
        for key in ("load_ms", "device_local_peak_bytes", "peak_working_set_bytes"):
            bad = [None, False, True, 0, -0.0, -1, "12", [], float("nan"), float("inf"), -float("inf")]
            if key.endswith("_bytes"):
                bad += [0.5, 1.0]
            for value in bad:
                with self.subTest(key=key, value=value), self.assertRaisesRegex(ValueError, key):
                    compare(series(), column([1, 1, 1, 1, value], key))


class CommandLine(unittest.TestCase):
    def invoke(self, before, after, code):
        with tempfile.TemporaryDirectory() as temp:
            left, right = Path(temp) / "base.json", Path(temp) / "candidate.json"
            left.write_text(json.dumps(before), encoding="utf-8")
            right.write_text(after, encoding="utf-8")
            cmd = [sys.executable, "-B"]
            if sys.flags.optimize:
                cmd.append("-O")
            cmd += [str(Path(__file__).with_name("perf_compare.py")), str(left), str(right)]
            result = subprocess.run(cmd, capture_output=True, timeout=10)
        self.assertEqual(result.returncode, code, result.stderr)
        if code == 2:
            self.assertFalse(result.stdout)
            self.assertTrue(result.stderr.strip())
            self.assertNotIn(b"Traceback", result.stderr)
            return result.stderr
        self.assertFalse(result.stderr)
        return json.loads(result.stdout)

    def test_cli_returns_report_for_ok_and_regression(self):
        base = column([0.1]*6)
        for new, code in ((0.11, 0), (0.111, 1)):
            candidate = column([new]*6)
            self.assertEqual(self.invoke(base, json.dumps(candidate), code), compare(base, candidate))

    def test_duplicate_keys_at_root_and_nested(self):
        valid = json.dumps(series())
        for key in ("schema", "ticks", "round", "load_ms"):
            bad = valid.replace(f'"{key}":', f'"{key}": 1, "{key}":', 1)
            self.assertIn(b"duplicate JSON key", self.invoke(series(), bad, 2))

    def test_bad_json_and_invalid_numbers(self):
        self.invoke(series(), "{", 2)
        for bad in ("NaN", "Infinity", "-Infinity", "1e999", "1e99999999999999999999"):
            with self.subTest(token=bad):
                raw = json.dumps(series()).replace('"load_ms": 300', f'"load_ms": {bad}', 1)
                self.invoke(series(), raw, 2)

    def test_cli_mismatch_and_host_even_medians(self):
        self.assertIn(b"suite", self.invoke(series(), json.dumps(series("host")), 2))
        a = column([99, 99, 100, 101, 101, 101], "peak_working_set_bytes", "host")
        b = column([110, 110, 111, 112, 112, 112], "peak_working_set_bytes", "host")
        report = self.invoke(a, json.dumps(b), 1)
        self.assertEqual(report["regressions"], ["peak_working_set_bytes"])
        self.assertEqual(report["metrics"]["peak_working_set_bytes"]["base_median"], 100.5)
        self.assertEqual(report["metrics"]["peak_working_set_bytes"]["candidate_median"], 111.5)
        b["runs"][-1]["state_sha256"] = "9"*64
        self.assertIn(b"state_sha256", self.invoke(a, json.dumps(b), 2))


if __name__ == "__main__":
    unittest.main()
