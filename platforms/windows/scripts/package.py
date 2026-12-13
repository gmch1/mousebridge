# SPDX-License-Identifier: GPL-3.0-or-later
"""Package the native binary once, plus an identical copy for the former portable feed."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import zipfile

ROOT = Path(__file__).resolve().parents[3]
APP = ROOT / "platforms/windows"


def licenses():
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", "x86_64-pc-windows-msvc"], cwd=APP))
    items = []
    for package in sorted(metadata["packages"], key=lambda p: p["id"]):
        if not package["source"]:
            continue
        folder = Path(package["manifest_path"]).parent
        name = f'{package["name"]} {package["version"]} ({package["license"]})'
        items.append(name + "\n" + (package["repository"] or "https://crates.io/crates/" + package["name"]))
        for file in sorted(folder.glob("LICENSE*")) + sorted(folder.glob("COPYING*")):
            if file.is_file():
                items.append(file.read_text(encoding="utf-8", errors="replace"))
    return "\n\n".join(items)


def build():
    version = sys.argv[1]
    exe = APP / "target/release/MouseBridge.exe"
    commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=APP, text=True).strip()
    notices = licenses()
    out = APP / "out/package"
    out.mkdir(exist_ok=True, parents=True)
    for flavor in ("", "-portable"):
        name = f"MouseBridge-v{version}{flavor}-win-x64"
        asset = out / (name + ".zip")
        with zipfile.ZipFile(asset, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as package:
            package.write(exe, name + "/MouseBridge.exe")
            package.write(APP / "README.md", name + "/README.md")
            package.writestr(name + "/BUILD-INFO.txt",
                             f"MouseBridge for Windows {version}-preview\nSource commit: {commit}\nRust win-x64\n")
            package.writestr(name + "/Legal/Rust-dependencies.txt", notices)
            for path in ("LICENSE", "COPYRIGHT", "THIRD_PARTY_NOTICES.md", "SOURCE.md", "LICENSES/GPL-2.0.txt"):
                package.write(ROOT / path, name + "/Legal/" + path)
        digest = hashlib.sha256(asset.read_bytes()).hexdigest()
        asset.with_suffix(".zip.sha256").write_text(f"{digest}  {asset.name}\n", encoding="ascii")
        print(f"{asset.name}: EXE {exe.stat().st_size} bytes, ZIP {asset.stat().st_size} bytes")
        if asset.stat().st_size > 5 * 1024 * 1024:
            raise ValueError("Windows ZIP exceeds the 5 MiB size budget")


if __name__ == "__main__":
    build()
