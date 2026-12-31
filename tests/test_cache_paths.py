"""Check that Python tools and MSBuild resolve the same output root without writing to it."""
import os
from pathlib import Path
import subprocess
import unittest
from unittest.mock import patch

from cache_paths import ROOT, cache_dir


@unittest.skipUnless(os.name == "nt", "Windows build paths")
class CachePaths(unittest.TestCase):
    def test_paths_match_msbuild(self):
        for target, override, expected in [
            ("", "", Path(r"Z:\SysoraBuildCache") if Path("Z:/").exists() else ROOT / ".sysora-cache"),
            ("custom target", "", ROOT / "custom target/sysora-cache"),
            (str(ROOT / "target"), str(ROOT / ".sysora-cache"), ROOT / ".sysora-cache"),
            ("", "cache with spaces", ROOT / "cache with spaces"),
        ]:
            with self.subTest(target=target, override=override), patch.dict(os.environ):
                for key, value in {"CARGO_TARGET_DIR": target, "SYSORA_CACHE_DIR": override}.items():
                    if value:
                        os.environ[key] = value
                    else:
                        os.environ.pop(key, None)
                self.assertEqual(cache_dir(), expected)
                output = subprocess.check_output(
                    ["pwsh", "-NoProfile", "-File", "scripts/cache-dir.ps1"],
                    cwd=ROOT, text=True, encoding="utf-8"
                )
                self.assertEqual(Path(output.strip()), expected)
