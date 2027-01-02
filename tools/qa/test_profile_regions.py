"""Validate workload identities and isolated counters without launching the host."""
import copy
import hashlib
import json
from pathlib import Path
import tempfile
import unittest

import profile_regions as qa


def synthetic(route):
    n = 1024
    falling = 1024 if route == "seam" else 0
    ticks = n if falling else n * 28
    warmup = 96 if falling else 30
    inputs = qa.fixtures(route)
    hashes = {k: hashlib.sha256(v).hexdigest() for k, v in inputs.items()}
    outer = ([30,35] * (n + 96))[:n + (96 if falling else 3)]
    opened = [32,33] + outer
    byte_count = sum(len(inputs[f"{x}-32.json"]) for x in opened)

    def summary(count, delta):
        return dict(count=count, dropped=0, approximate_percentiles=False,
                    mean_ms=delta, p50_ms=delta, p95_ms=delta, p99_ms=delta, max_ms=delta)
    report = dict(schema=1, route=route, workers=4, warmup=warmup, ticks=ticks + warmup,
                  reads=n, evictions=n, resident=3, falling=falling,
                  active_steps=ticks * falling, advanced_steps=ticks * falling, load_ms=9.0,
                  simulation_tick=summary(ticks, 0.1), region_transition=summary(n, 0.03),
                  worker_io=dict(requests=len(outer), failures=0, attempted_files=len(opened),
                                 read_files=len(opened), read_bytes=byte_count),
                  process_memory=dict(working_set_bytes=2048, peak_working_set_bytes=4096),
                  state_sha256="b" * 64, rules_sha256=hashes["rules.json"],
                  regions_sha256=hashes["index.json"])
    return report, hashes


class RegionProfile(unittest.TestCase):
    def test_exact_profiles_and_transition_counters(self):
        for route in ("seam", "walk"):
            with self.subTest(route=route), tempfile.TemporaryDirectory() as tmp:
                report, hashes = synthetic(route)
                root=Path(tmp)
                self.assertEqual(qa.write_fixture(root, route), hashes)
                with self.assertRaises(FileExistsError):
                    qa.write_fixture(root, route)
                for entry in json.loads((root / "index.json").read_bytes())["regions"]:
                    x = entry["key"]["x"]
                    cell = (root / f"{x}-32.json").read_bytes()
                    self.assertEqual(list(hashlib.sha256(cell).digest()), entry["sha256"])
                    self.assertEqual(len(json.loads(cell)["colliders"]), 256)
                result = qa.validate(report, hashes, route, 4, 1024)
                self.assertEqual(result["samples"], dict(ticks=1024 if route == "seam" else 28672, regions=1024))
                self.assertEqual(result["metrics"]["region_p99_ms"], 0.03)
                self.assertEqual(result["metrics"]["peak_working_set_bytes"], 4096)

    def test_wrong_work_and_changed_inputs_rejected(self):
        for route in ("seam", "walk"):
            valid, hashes=synthetic(route)
            for key, value in (("schema", True), ("route", ""), ("ticks",1024),
                ("warmup",0),("workers",1),("reads",1023),("evictions",1023),
                ("resident",2),("falling",-1),("active_steps",None), ("advanced_steps", valid["active_steps"] - 1),
                ("regions_sha256","0"*64),("rules_sha256",None),("state_sha256","short"),
                ("load_ms",float("inf")),("process_memory",{}),("worker_io",{})):
                with self.subTest(route=route,field=key),self.assertRaises(ValueError):
                    qa.validate({**valid, key:value}, hashes, route, 4, 1024)

    def test_unseen_extra_work_does_not_count_as_the_same_workload(self):
        for route in ("seam", "walk"):
            valid, hashes = synthetic(route)
            for key in valid["worker_io"]:
                with self.subTest(route=route, field=key), self.assertRaises(ValueError):
                    other = copy.deepcopy(valid)
                    other["worker_io"][key] += 1
                    qa.validate(other, hashes, route, 4, 1024)
            work = valid["worker_io"]
            for key in ("requests", "attempted_files", "read_files"):
                work[key] += 1
            with self.assertRaises(ValueError):
                qa.validate(valid, hashes, route, 4, 1024)

    def test_a_walk_transition_must_fit_the_step_containing_it(self):
        valid, hashes = synthetic("walk")
        region = valid["region_transition"]
        for key in ("mean_ms", "p50_ms", "p95_ms", "p99_ms", "max_ms"):
            region[key] = 0.2
        # The maximum, a quantile and the cumulative time are independent bounds.
        for change, reason in (({}, "max_ms"),
                               (dict(max_ms=0.3, mean_ms=0.1001), "p50_ms"),
                               (dict(p50_ms=0.0001, p95_ms=0.0001, p99_ms=0.5,
                                     max_ms=0.5, mean_ms=0.006), "sum")):
            case = copy.deepcopy(valid)
            case["simulation_tick"].update(change)
            with self.subTest(reason=reason), self.assertRaisesRegex(ValueError, reason):
                qa.validate(case, hashes, "walk", 4, 1024)

    def test_walk_transition_tail_can_exceed_the_tick_p99(self):
        valid, hashes = synthetic("walk")
        # 64 rare transitions of 0.2 within 0.3 ticks. Other ticks take 0.1.
        valid["simulation_tick"].update(max_ms=0.3, mean_ms=0.1 + 64 * 0.2 / 28672)
        valid["region_transition"].update(p95_ms=0.2, p99_ms=0.2, max_ms=0.2,
                                          mean_ms=0.03 + 64 * 0.17 / 1024)
        metrics = qa.validate(valid, hashes, "walk", 4, 1024)["metrics"]
        self.assertGreater(metrics["region_p99_ms"], metrics["tick_p99_ms"])

    def test_exact_ranks_bound_the_mean_and_the_short_probe(self):
        data, _ = synthetic("seam")
        summary = data["simulation_tick"]
        for invalid in (0.01, 0.11):
            with self.assertRaises(ValueError):
                qa.check_summary(dict(summary, mean_ms=invalid), 1024, "simulation_tick")
        # A long tail can raise the average above the 99th percentile.
        qa.check_summary(dict(summary, mean_ms=0.11, max_ms=10.34), 1024, "t")
        with self.assertRaises(ValueError):
            qa.check_summary(dict(summary, count=8, max_ms=0.15), 8, "t")

    def test_unreliable_measurements_rejected(self):
        valid, hashes=synthetic("seam")
        for field in ("simulation_tick", "region_transition"):
            for key,value in (("count", True), ("count",1023), ("dropped",1),
                    ("approximate_percentiles",True), ("p50_ms",0),("p95_ms",1.0),
                    ("mean_ms",float("nan")), ("p99_ms",-1), ("max_ms",None)):
                report=copy.deepcopy(valid)
                report[field][key]=value
                with self.subTest(field=field,key=key),self.assertRaises(ValueError):
                    qa.validate(report, hashes, "seam", 4, 1024)
        valid["region_transition"]=dict.fromkeys(("mean_ms","p50_ms","p95_ms","p99_ms","max_ms"),0.2) | dict(count=1024,dropped=0,approximate_percentiles=False)
        with self.assertRaises(ValueError):
            qa.validate(valid, hashes, "seam", 4, 1024)
