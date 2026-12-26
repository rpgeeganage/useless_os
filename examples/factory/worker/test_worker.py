import unittest

from worker import inspect_log


class LogTest(unittest.TestCase):
    def test_observed_failures(self):
        actual = inspect_log("FAIL: test_total\nERROR: test_parse\nRan 3 tests in 0.1s\n")
        self.assertEqual(actual, {"tests_run": 3, "failures": ["test_total", "test_parse"]})

    def test_missing_summary(self):
        self.assertIsNone(inspect_log("build started")["tests_run"])
