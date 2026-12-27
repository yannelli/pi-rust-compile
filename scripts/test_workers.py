import hashlib
from pathlib import Path
import tempfile
import unittest

from workers import TARGETS, package


class Workers(unittest.TestCase):
    def test_pins_all_distributed_bytes(self):
        with tempfile.TemporaryDirectory() as root:
            base = Path(root)
            manifest = base / "builds.mjs"
            dist = base / "dist"
            dist.mkdir()
            for target in TARGETS:
                directory = base / target
                directory.mkdir()
                name = "pi-rust-compile.exe" if "windows" in target else "pi-rust-compile"
                (directory / name).write_text(target)
            package("1.2.3", base, dist, manifest)
            source = manifest.read_text()
            self.assertIn('version = "1.2.3"', source)
            self.assertEqual(len(list(dist.iterdir())), 5)
            for worker in dist.iterdir():
                platform = TARGETS[worker.read_text()]
                self.assertIn(platform, worker.name)
                digest = hashlib.sha256(worker.read_bytes()).hexdigest()
                self.assertIn(f'"{platform}": "{digest}"', source)
