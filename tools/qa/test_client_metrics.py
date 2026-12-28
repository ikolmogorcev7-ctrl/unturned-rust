"""Synthetic window reports only. No device, process sampler or game files."""
from copy import deepcopy
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import client_metrics


def summary(count, mean):
    return dict(count=count, dropped=0, approximate_percentiles=count > 65_536,
                mean_ms=mean, p50_ms=mean, p95_ms=mean + 1, p99_ms=mean + 2, max_ms=mean + 3)


def usage(current, peak, count, peak_count):
    return dict(current_bytes=current, peak_bytes=peak, current_count=count,
                peak_count=peak_count, errors=0)


def ledger():
    # The two local maxima 280 and 160 are not simultaneous. The larger
    # non-local heap sits between them to expose incorrect driver reindexing.
    return dict(
        max_count=32, total_limit=2100, effect_fallbacks=0,
        total=usage(920, 1810, 7, 11), device_local=usage(170, 340, 3, 5),
        heaps=[
            dict(size=500, device_local=True, usage=usage(110, 280, 2, 4),
                 driver=dict(usage_bytes=270, peak_observed_usage_bytes=390, samples=8)),
            dict(size=2000, device_local=False, usage=usage(750, 1600, 4, 7),
                 driver=dict(usage_bytes=1700, peak_observed_usage_bytes=1950, samples=8)),
            dict(size=400, device_local=True, usage=usage(60, 160, 1, 3),
                 driver=dict(usage_bytes=120, peak_observed_usage_bytes=155, samples=8)),
        ],
    )


def cpu_rows(n):
    # First 30 ticks at 2 ms, then n at 1 ms. The full p99 reaches the
    # warmup when its nearest-rank index is greater than n.
    ticks = n + 30
    full = summary(ticks, (n + 60) / ticks)
    full.update(p50_ms=1, p95_ms=1, p99_ms=2 if (99 * ticks + 99) // 100 > n else 1,
                max_ms=2)
    post = summary(n, 1)
    post.update(p95_ms=1, p99_ms=1, max_ms=1)
    return dict(simulation_tick=full, simulation_tick_after_warmup=post)


def report(n=1000):
    before = ledger()
    after = deepcopy(before)
    for row in [after["total"], after["device_local"], *(h["usage"] for h in after["heaps"])]:
        row.update(current_bytes=0, current_count=0)
    return dict(
        mode="vulkan", camera_interpolation_enabled=False, ticks=n + 30,
        presented_frames=n + 30, measured_frames=n, gpu_measured_frames=n,
        validation_enabled=True, validation_errors=0, validation_warnings=0,
        cleanup_device_losses=0, input_overflows=0, capture=None,
        gpu_timing_requested=True, gpu_timing_active=True,
        gpu_timestamp_scope="render_commands_excluding_acquire_present_and_capture",
        cpu=cpu_rows(n),
        presentation=summary(n, 4), gpu_render=summary(n, 2.5),
        p99_frame_ms=6, p99_gpu_ms=4.5, average_gpu_ms=2.5, scene_load_ms=123.25,
        process_memory=dict(working_set_bytes=4500, peak_working_set_bytes=5100,
                            private_commit_bytes=6200, peak_private_commit_bytes=6900),
        gpu_allocations=before, gpu_after_shutdown=after,
    )


class WindowReport(unittest.TestCase):
    def invalid(self, source, field):
        with self.assertRaises(ValueError) as error:
            client_metrics.extract(source)
        self.assertIn(field, str(error.exception))

    def test_exact_metrics_and_original_heap_indices(self):
        data = report()
        original = deepcopy(data)
        self.assertEqual(client_metrics.extract(data), {
            "samples": {"ticks": 1000, "frames": 1000, "gpu": 1000},
            "metrics": {"tick_mean_ms": 1, "tick_p99_ms": 1,
                        "gpu_mean_ms": 2.5, "gpu_p99_ms": 4.5,
                        "frame_p99_ms": 6, "load_ms": 123.25,
                        "peak_working_set_bytes": 5100, "device_local_peak_bytes": 340},
            "driver": [{"heap": 0, "samples": 8, "peak_observed_usage_bytes": 390},
                       {"heap": 2, "samples": 8, "peak_observed_usage_bytes": 155}],
        })
        self.assertEqual(data, original)

    def test_no_driver_and_later_peak_do_not_change_the_metric(self):
        data = report()
        data["validation_enabled"] = False
        for key in ("gpu_allocations", "gpu_after_shutdown"):
            data[key]["total_limit"] = None
            for heap in data[key]["heaps"]:
                heap["driver"] = None
        data["gpu_after_shutdown"]["device_local"]["peak_bytes"] = 350
        result = client_metrics.extract(data)
        self.assertEqual(result["driver"], [
            dict(heap=i, samples=None, peak_observed_usage_bytes=None) for i in (0, 2)])
        self.assertEqual(result["metrics"]["device_local_peak_bytes"], 340)

    def test_warmup_and_exact_limit(self):
        for count in (1000, 65_506, 65_507, 65_536):
            data = report(count)
            self.assertEqual(client_metrics.extract(data)["samples"],
                             dict(ticks=count, gpu=count, frames=count))
        for count in (999, 65_537):
            self.invalid(report(count), "ticks")
        for field in ("ticks", "presented_frames", "measured_frames", "gpu_measured_frames"):
            for value in (True, 1000.0, 1001, 1031):
                with self.subTest(field=field, value=value):
                    self.invalid(dict(report(), **{field: value}), field)
        for key, value in (("count", 1000), ("dropped", 1), ("approximate_percentiles", True)):
            data = report()
            data["cpu"]["simulation_tick"][key] = value
            self.invalid(data, "cpu.simulation_tick." + key)

    def test_three_rows_have_exact_complete_ordered_samples(self):
        for name in ("simulation_tick_after_warmup", "gpu_render", "presentation"):
            for key, value in (("count", 65_566), ("count", 65_536.0), ("dropped", 1),
                               ("dropped", False), ("approximate_percentiles", True),
                               ("approximate_percentiles", 0), ("mean_ms", 100),
                               ("p50_ms", 0), ("p95_ms", 0.1), ("p99_ms", 0.5),
                               ("max_ms", 0.9), ("max_ms", float("inf"))):
                with self.subTest(row=name, field=key, value=value):
                    data = report(65_536)
                    row = data["cpu"] if name == "simulation_tick_after_warmup" else data
                    row[name][key] = value
                    self.invalid(data, name + "." + key)

    def test_flags_aliases_and_invalid_numbers(self):
        for key, value in (("mode", "headless"), ("camera_interpolation_enabled", True),
                           ("camera_interpolation_enabled", 0), ("validation_enabled", 1),
                           ("gpu_timing_requested", False), ("gpu_timing_active", 1),
                           ("gpu_timestamp_scope", "present"), ("input_overflows", 1),
                           ("validation_errors", 1), ("validation_warnings", 1),
                           ("cleanup_device_losses", 1), ("p99_frame_ms", 7),
                           ("p99_gpu_ms", 4), ("average_gpu_ms", 3)):
            with self.subTest(field=key, value=value):
                self.invalid(dict(report(), **{key: value}), key)
        for value in (False, None, 0, -1, "1", [], float("nan"), float("inf"), 10**400):
            self.invalid(dict(report(), scene_load_ms=value), "scene_load_ms")
        self.invalid([], "report")

    def test_mean_respects_exact_ranks_and_allows_rare_slow_frames(self):
        def series(n, mean, maximum):
            data = report(n)
            data["cpu"]["simulation_tick"] = {"count": n + 30}
            data["cpu"]["simulation_tick_after_warmup"].update(
                p50_ms=1, p95_ms=1, p99_ms=1, max_ms=maximum, mean_ms=mean)
            return data

        # Exact boundary ranks: all but the last 10 samples at or below 1.
        for n in (1000, 1001):
            rank50, rank99 = (n + 1) // 2, n - 10
            minimum = (n - rank50 + 1) / n
            maximum = (rank99 + 2 * (n - rank99)) / n
            for mean, peak in ((0.1, 1), (minimum - 1e-6, 1), (1.5, 2), (maximum + 1e-6, 2)):
                self.invalid(series(n, mean, peak), "simulation_tick_after_warmup.mean_ms")
            for mean, peak in ((minimum, 1), (maximum, 2), (1 + 1e-15, 1),
                               ((n - 1 + 1000) / n, 1000)):
                client_metrics.extract(series(n, mean, peak))

    def test_unequal_percentiles_and_nonintegral_ranks(self):
        # For n=1001 the ranks are 501, 951, 991 and 1001.
        for divisor in (1, 1e-305):
            data = report(1001)
            row = data["presentation"]
            row.update(p50_ms=1 / divisor, p95_ms=3 / divisor, p99_ms=7 / divisor,
                       max_ms=9 / divisor)
            data["p99_frame_ms"] = row["p99_ms"]
            for total in (450 + 40 * 3 + 10 * 7 + 9, 501 + 450 * 3 + 40 * 7 + 10 * 9):
                row["mean_ms"] = (total / 1001) / divisor
                client_metrics.extract(data)
            for total in (648, 2222):
                row["mean_ms"] = (total / 1001) / divisor
                self.invalid(data, "presentation.mean_ms")

    def test_counters_independent_of_full_cpu_timings_and_private_commit(self):
        data = report(65_536)
        full = data["cpu"]["simulation_tick"]
        self.assertEqual(full["count"], 65_566)
        self.assertTrue(full["approximate_percentiles"])
        data["process_memory"].update(private_commit_bytes=None, peak_private_commit_bytes=None)
        result = client_metrics.extract(data)
        self.assertEqual(result["metrics"]["tick_mean_ms"], 1)
        self.assertEqual(result["metrics"]["peak_working_set_bytes"], 5100)
        full["mean_ms"] = True
        self.invalid(data, "cpu.simulation_tick.mean_ms")
        data = report()
        data["process_memory"]["peak_private_commit_bytes"] = False
        self.invalid(data, "process_memory.peak_private_commit_bytes")

    def test_cpu_measurements_use_the_same_elapsed_values(self):
        data = report()
        full = data["cpu"]["simulation_tick"]
        after = data["cpu"]["simulation_tick_after_warmup"]
        self.assertEqual((full["mean_ms"], full["max_ms"], full["p99_ms"]), (1060 / 1030, 2, 2))
        self.assertEqual((after["mean_ms"], after["max_ms"]), (1, 1))
        # The whole prefix must fit within 30 * max_ms. Each row on its
        # own has plausible ranks, including the original bad test pair.
        for total in (999, 1061):
            full["mean_ms"] = total / 1030
            self.invalid(data, "cpu.simulation_tick.mean_ms")
        full["mean_ms"] = 1060 / 1030
        after["max_ms"] = 3
        self.invalid(data, "cpu.simulation_tick_after_warmup.max_ms")
        data["cpu"] = dict(simulation_tick=summary(1030, 9.5),
                           simulation_tick_after_warmup=summary(1000, 1.5))
        self.invalid(data, "cpu.simulation_tick.mean_ms")

    def test_warmup_must_contain_the_peak_if_absent_afterwards(self):
        for n in (1000, 65_536):
            with self.subTest(n=n):
                data = report(n)
                full = data["cpu"]["simulation_tick"]
                full["mean_ms"] = (n + 1) / (n + 30)
                self.invalid(data, "cpu.simulation_tick.mean_ms")

                # A single 2 ms tick and 29 zero ticks during warmup.
                full.update(p99_ms=1, mean_ms=(n + 2) / (n + 30))
                client_metrics.extract(data)
                full["mean_ms"] *= 1 - 1e-14
                client_metrics.extract(data)
                full["mean_ms"] *= 1 - 1e-6
                self.invalid(data, "cpu.simulation_tick.mean_ms")

    def test_cpu_totals_allow_roundoff_at_both_limits(self):
        for n in (1000, 65_536):
            data = report(n)
            full = data["cpu"]["simulation_tick"]
            full["mean_ms"] *= 1 + 1e-14
            client_metrics.extract(data)
            # Zero-duration warmup. The same maximum occurs after warmup.
            full.update(mean_ms=n / (n + 30) * (1 - 1e-14), max_ms=1, p99_ms=1)
            client_metrics.extract(data)
            full["mean_ms"] *= 1 - 1e-6
            self.invalid(data, "cpu.simulation_tick.mean_ms")

    def test_counter_only_full_row_or_complete_timings(self):
        data = report()
        data["cpu"]["simulation_tick"] = {"count": 1030}
        self.assertEqual(client_metrics.extract(data)["samples"]["ticks"], 1000)
        data["cpu"]["simulation_tick"]["count"] -= 1
        self.invalid(data, "cpu.simulation_tick.count")
        for missing in ("max_ms", "mean_ms"):
            data = report()
            del data["cpu"]["simulation_tick"][missing]
            self.invalid(data, "cpu.simulation_tick." + missing)

    def test_incomplete_legacy_reports(self):
        for field in ("scene_load_ms", "cpu.simulation_tick_after_warmup",
                      "cpu.simulation_tick_after_warmup.p95_ms", "gpu_render.mean_ms",
                      "gpu_allocations.device_local", "gpu_after_shutdown.device_local",
                      "process_memory.peak_working_set_bytes", "capture",
                      "camera_interpolation_enabled", "validation_warnings"):
            data = report()
            parts = field.split(".")
            parent = data
            for key in parts[:-1]:
                parent = parent[key]
            del parent[parts[-1]]
            self.invalid(data, field)

    def test_capture_is_rejected_by_either_path(self):
        for world in (None, {"png": None}, {"live": True}, {"live": True, "png": None}):
            client_metrics.extract(dict(report(), character_world=world))
            self.invalid(dict(report(), character_world=world, capture="image.png"), "capture")
        for world in ({"png": "image.png"}, {"live": True, "png": {}},
                      {"png": False}, {}, {"live": False}):
            self.invalid(dict(report(), character_world=world), "character_world.png")
        self.invalid(dict(report(), character_world={"live": 1}), "character_world.live")
        self.invalid(dict(report(), character_world=[]), "character_world")
        self.invalid(dict(report(), capture=""), "capture")
        for slot in (0, 1, False, ""):
            self.invalid(dict(report(), mesh={"captured_slot": slot}), "mesh.captured_slot")
        for mesh in ({}, {"captured_slot": None}):
            client_metrics.extract(dict(report(), mesh=mesh))

    def test_rejected_charges_and_release_are_checked_at_all_levels(self):
        for name in ("gpu_allocations", "gpu_after_shutdown"):
            for key in ("total", "device_local", "heap"):
                for bad in ("errors", "current_bytes", "current_count"):
                    with self.subTest(snapshot=name, group=key, field=bad):
                        data = report()
                        memory = data[name]
                        row = memory["heaps"][2]["usage"] if key == "heap" else memory[key]
                        row[bad] += 1
                        self.invalid(data, name)
            data = report()
            data[name]["effect_fallbacks"] = 1
            self.invalid(data, name + ".effect_fallbacks")

    def test_memory_types_and_peak_bounds(self):
        for key, value in (("working_set_bytes", 5200), ("peak_working_set_bytes", 4500.0),
                           ("peak_working_set_bytes", True), ("peak_working_set_bytes", 2**64)):
            data = report()
            data["process_memory"][key] = value
            self.invalid(data, "process_memory")
        for group, key, value in (("total", "peak_bytes", 1599), ("total", "peak_bytes", 1941),
                                  ("total", "peak_count", 13), ("device_local", "peak_bytes", 279),
                                  ("device_local", "peak_bytes", 441), ("device_local", "peak_count", 8),
                                  ("device_local", "peak_count", 3), ("device_local", "current_bytes", 920)):
            with self.subTest(group=group, field=key, value=value):
                data = report()
                data["gpu_allocations"][group][key] = value
                self.invalid(data, "gpu_allocations." + group)
        for key, value in (("total_limit", 1809), ("max_count", 10), ("heaps", [])):
            data = report()
            data["gpu_allocations"][key] = value
            self.invalid(data, "gpu_allocations." + key)

    def test_current_totals_cannot_mix_physical_heaps(self):
        data = report()
        # The overall allocation ledger still balances. Replacing local
        # bytes with the largest heap's charges must fail independently.
        heap = data["gpu_allocations"]["heaps"][1]
        heap["usage"]["current_bytes"] = 200
        data["gpu_allocations"]["total"]["current_bytes"] = 370
        data["gpu_allocations"]["device_local"]["current_bytes"] = 200
        self.invalid(data, "gpu_allocations.device_local.current_bytes")
        data = report()
        data["gpu_allocations"]["device_local"]["peak_bytes"] = 1810
        self.invalid(data, "gpu_allocations.device_local.peak_bytes")

    def test_heap_identity_and_driver_are_independent_of_reservations(self):
        for key, value in (("device_local", 1), ("size", 279), ("driver", {}),
                           ("driver", dict(samples=0, peak_observed_usage_bytes=20))):
            data = report()
            data["gpu_allocations"]["heaps"][0][key] = value
            self.invalid(data, "gpu_allocations.heaps[0]")
        data = report()
        data["gpu_after_shutdown"]["heaps"].reverse()
        self.invalid(data, "gpu_after_shutdown.heaps")
        data = report()
        data["gpu_after_shutdown"]["device_local"]["peak_bytes"] -= 1
        self.invalid(data, "gpu_after_shutdown.device_local.peak_bytes")

    def test_cli_json_only_and_errors(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "report.json"
            command = [sys.executable, "-B"]
            if not __debug__:
                command.append("-O")
            command += [client_metrics.__file__, str(path)]
            raw = json.dumps(report())
            path.write_text(raw, encoding="utf-8")
            result = subprocess.run(command, capture_output=True)
            self.assertEqual((result.returncode, result.stderr), (0, b""))
            self.assertEqual(json.loads(result.stdout), client_metrics.extract(report()))
            for bad in ('{"nested":{"x":1,"x":1},' + raw[1:],
                        '{"ticks":1030,' + raw[1:], '{"other":NaN,' + raw[1:],
                        '{"other":Infinity,' + raw[1:], '{"other":-Infinity,' + raw[1:],
                        '{"other":1e999,' + raw[1:], "{", "[]", "{}", "null"):
                path.write_text(bad, encoding="utf-8")
                result = subprocess.run(command, capture_output=True)
                self.assertEqual((result.returncode, result.stdout), (2, b""))
                self.assertTrue(result.stderr)
                self.assertNotIn(b"Traceback", result.stderr)


if __name__ == "__main__":
    unittest.main()
