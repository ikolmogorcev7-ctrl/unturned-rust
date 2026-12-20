"""Exercise the same failure checks used for the on-device stress report."""
import unittest

from verify_catalog import verify


SUMMARY = ("item_pages definitions=2 reads=5 unique=2 uploads=4 pressure=1 live=1 "
           "peak_bytes=256 evictions=3 failures=0 scratch_peak=512 retries=0")
HELD = "Health grayscale deferred for memory pressure"
RESTORED = "Health grayscale restored after memory pressure"


class CatalogReport(unittest.TestCase):
    def setUp(self):
        self.usage = dict(current_bytes=0, current_count=0, peak_bytes=2**20)
        self.heap = self.usage.copy()
        self.report = dict(
            presented_frames=90, validation_enabled=True, validation_errors=0,
            validation_warnings=0, input_overflows=0, cleanup_device_losses=0,
            presentation=dict(count=60, dropped=0, p99_ms=2.1),
            gpu_timing_requested=True, gpu_measured_frames=58,
            gpu_render=dict(count=58, dropped=0), process_memory={},
            gpu_after_shutdown=dict(total=self.usage, total_limit=2**20,
                                    heaps=[dict(usage=self.heap)]))

    def test_recovery_must_follow_last_failure(self):
        log = "\n".join((HELD, RESTORED, SUMMARY))
        result = verify(self.report, log, 90, 2, 1, True)
        self.assertEqual(result["pages"], 2)
        for incomplete in (SUMMARY, log + "\n" + HELD, log.replace(RESTORED, "")):
            with self.assertRaises(ValueError):
                verify(self.report, incomplete, 90, 2, 1, True)

    def test_no_partial_or_ambiguous_results(self):
        for log in ("", SUMMARY + "\n" + SUMMARY, SUMMARY + " reads=7",
                    SUMMARY.replace("unique=2", "unique=1"),
                    SUMMARY.replace("failures=0", "failures=1"),
                    SUMMARY.replace("scratch_peak=512", "scratch_peak=10485761")):
            with self.assertRaises(ValueError):
                verify(self.report, log, 90, 2)

    def test_shutdown_and_sampling(self):
        for row, key, value in ((self.report, "validation_enabled", False),
                                (self.report, "input_overflows", 1),
                                (self.report["gpu_render"], "dropped", 1),
                                (self.report["presentation"], "count", 59),
                                (self.heap, "current_bytes", 1),
                                (self.usage, "current_count", 1),
                                (self.usage, "peak_bytes", 2**20 + 1)):
            original = row[key]
            row[key] = value
            with self.assertRaises(ValueError):
                verify(self.report, SUMMARY, 90, 2)
            row[key] = original


if __name__ == "__main__":
    unittest.main()
