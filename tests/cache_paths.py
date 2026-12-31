"""Test output paths. Match Directory.Build.props without requiring .NET for UI tests."""
import os
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def cache_dir() -> Path:
    override = os.environ.get("SYSORA_CACHE_DIR")
    if override:
        return (ROOT / override).resolve()
    target = os.environ.get("CARGO_TARGET_DIR")
    default = Path(r"Z:\SysoraBuildCache")
    if target and Path(target) != default / "target":
        return (ROOT / target / "sysora-cache").resolve()
    return default if Path("Z:/").is_dir() else ROOT / ".sysora-cache"
