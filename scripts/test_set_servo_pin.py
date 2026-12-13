# Copyright 2026 Mark Alan Boykin
# SPDX-License-Identifier: MPL-2.0

"""Run with python -m unittest discover -s scripts."""

import argparse
import tomllib
import unittest

from set_servo_pin import spec_for


class ServoPinTest(unittest.TestCase):
    def test_round_trip_keeps_producer_and_windows_demo_options(self):
        for original in (
            '"0.8.0"',
            '{ version = "0.8.0", optional = true }',
            '{ version = "0.8.0", features = ["no-wgl"] }',
        ):
            with self.subTest(original=original):
                value = original
                for branch, rev, version in (
                    ("release/v0.9", None, None),
                    (None, "1" * 40, None),
                    (None, None, "0.9.0"),
                ):
                    args = argparse.Namespace(branch=branch, rev=rev, version=version)
                    value = spec_for(args, value)
                    parsed = tomllib.loads(f"servo = {value}")["servo"]
                    if branch or rev:
                        self.assertNotIn("version", parsed)
                        self.assertEqual(parsed.get("branch"), branch)
                        self.assertEqual(parsed.get("rev"), rev)
                self.assertEqual(value, original.replace("0.8.0", "0.9.0"))


if __name__ == "__main__":
    unittest.main()
