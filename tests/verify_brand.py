"""Check Sysora branding from the repo root, optionally against a local release directory."""
import json
import sys
import tomllib
import uuid
from pathlib import Path

from PIL import Image
from cache_paths import cache_dir

root = Path(__file__).resolve().parents[1]
tauri = root / "src-tauri"
icons = tauri / "icons"
config = json.loads((tauri / "tauri.conf.json").read_text("utf-8"))
pkg = json.loads((root / "package.json").read_text("utf-8"))
lock = json.loads((root / "package-lock.json").read_text("utf-8"))
manifest = tomllib.loads((tauri / "Cargo.toml").read_text("utf-8"))
crates = tomllib.loads((tauri / "Cargo.lock").read_text("utf-8"))["package"]
version = pkg["version"]
assert pkg["name"] == lock["name"] == lock["packages"][""]["name"] == "sysora"
assert manifest["package"]["name"] == "sysora" and manifest["lib"]["name"] == "sysora_lib"
assert [item["name"] for item in manifest["bin"]] == ["Sysora"]
assert manifest["package"]["version"] == lock["version"] == version
assert [item["version"] for item in crates if item["name"] == "sysora"] == [version]
assert config["mainBinaryName"] == config["productName"] == config["bundle"]["publisher"] == "Sysora"
assert config["identifier"] == "com.sysora.app"
upgrade = uuid.uuid5(uuid.NAMESPACE_DNS, "SysPulse.exe.app.x64")
assert config["bundle"]["windows"]["wix"]["upgradeCode"] == str(upgrade)
assert config["bundle"]["createUpdaterArtifacts"] is True
assert config["plugins"]["updater"]["endpoints"] == [
    "https://github.com/lookfeeb/Sysora/releases/latest/download/latest.json"
]
workflow = (root / ".github/workflows/build.yml").read_text("utf-8")
for arch in ("x64", "arm64"):
    assert 'artifacts/Sysora-v$' + '{VERSION}-' + arch + '/*-setup.exe.sig' in workflow
assert "github.com/${GITHUB_REPOSITORY}/releases/download/" in workflow

sizes = (16, 20, 24, 32, 48, 64, 128, 256)
ico = Image.open(icons / "icon.ico").ico
assert ico.sizes() == {(n, n) for n in sizes}
layers = set()
for n in (*sizes, 512, 1024):
    path = icons / f"{n}x{n}.png"
    img = Image.open(path)
    assert img.size == (n, n) and img.mode == "RGBA"
    assert img.getpixel((0, 0))[3] == 0 and img.getpixel((n // 2, n // 2))[3] < 16
    if n in sizes:
        assert ico.getimage((n, n)).tobytes() == img.tobytes()
        layers.add(path.read_bytes())
assert (root / "public/app-icon.png").read_bytes() in layers
print("Brand, versions, updater identity, workflow paths and icon layers OK")


def check_pe(path):
    import pefile

    with pefile.PE(str(path), fast_load=True) as pe:
        pe.parse_data_directories([pefile.DIRECTORY_ENTRY["IMAGE_DIRECTORY_ENTRY_RESOURCE"]])
        entries = pe.DIRECTORY_ENTRY_RESOURCE.entries
        assert any(e.id == pefile.RESOURCE_TYPE["RT_GROUP_ICON"] for e in entries)
        group = next(e for e in entries if e.id == pefile.RESOURCE_TYPE["RT_ICON"])
        data = [i.directory.entries[0].data.struct for i in group.directory.entries]
        assert layers == {pe.get_data(item.OffsetToData, item.Size) for item in data}, path
    print(path.name, "8 embedded layers OK")


if len(sys.argv) > 1:
    release = Path(sys.argv[1])
    check_pe(release / "Sysora.exe")
    check_pe(release / "sysora-hw/Sysora.HwHelper.dll")
    check_pe(cache_dir() / "hw-helper/win-x64/publish/Sysora.HwHelper.exe")
    check_pe(release / f"bundle/nsis/Sysora_{version}_x64-setup.exe")
    assert (release / "resources/icon.ico").read_bytes() == (icons / "icon.ico").read_bytes()
    nsis = (release / "nsis/x64/installer.nsi").read_text("utf-8-sig")
    wix = (release / "wix/x64/main.wxs").read_text("utf-8-sig")
    assert r"Uninstall\SysPulse" in nsis and r"Software\SysPulse\SysPulse" in wix
    assert str(upgrade) in wix
    assert '!define BUNDLEID "com.sysora.app"' in nsis
    assert 'Key="System.AppUserModel.ID" Value="com.sysora.app"' in wix
    for contents in (nsis, wix):
        assert "Sysora.HwHelper.dll" in contents and "sysora-hw" in contents
        assert "export_bindings.exe" not in contents
    print("Installer inputs and upgrade paths OK")
