import unittest
from version import version


class Release(unittest.TestCase):
    def test_bumps(self):
        for messages, expected in [
            ("docs: update", ""),
            ("fix(settings): persist choices", "1.2.4"),
            ("perf: reduce allocation", "1.2.4"),
            ("feat(cli): inspect\nfix: help", "1.3.0"),
            ("feat!: replace", "2.0.0"),
            ("fix(api)!: change", "2.0.0"),
            ("feat: change\n\nBREAKING CHANGE: new protocol", "2.0.0"),
        ]:
            self.assertEqual(version("v1.2.3", messages), expected)
        self.assertEqual(version("", "feat: init"), "0.1.0")
