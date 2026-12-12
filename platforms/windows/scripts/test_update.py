# SPDX-License-Identifier: GPL-3.0-or-later
"""Exercise the installed updater and tray process on a disposable Windows runner."""
import base64
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import uuid
import zipfile

from sign_update import Ed25519PrivateKey, manifest


def run(*args):
    return subprocess.run(args, capture_output=True, text=True, check=True, timeout=60).stdout


def exercise(folder, archive, version):
    key = Ed25519PrivateKey.generate()
    public = base64.b64encode(key.public_key().public_bytes_raw()).decode()
    source = Path(__file__).resolve().parents[1] / "MouseBridge"
    project = folder / "old"
    shutil.copytree(source, project, ignore=shutil.ignore_patterns("obj", "bin"))
    update = project / "WindowsUpdate.cs"
    text = update.read_text(encoding="utf-8")
    start = text.index('const string PublicKey = "') + len('const string PublicKey = "')
    update.write_text(text[:start] + public + text[text.index('"', start):], encoding="utf-8")
    install = folder / "Test installation"
    subprocess.run(["dotnet", "publish", project / "MouseBridge.csproj", "-c", "Release",
                    "-r", "win-x64", "--self-contained", "false", "-p:PublishSingleFile=true",
                    "-p:Version=0.0.1", "-o", install], check=True, timeout=180)
    app = install / "MouseBridge.exe"
    run(app, "config", "set", "automatic-updates", "false")
    run(app, "config", "set", "back", "ctrl+shift+r")
    before = json.loads(run(app, "config", "get"))
    assert before["automaticUpdates"] is False and before["backAction"] == "ctrl+shift+r"
    uid = uuid.uuid4().hex
    helper = install / f"MouseBridge-update-{uid}.exe"
    shutil.copyfile(app, helper)
    shutil.copyfile(archive, str(helper) + ".zip")
    Path(str(helper) + ".json").write_text(manifest(archive, version, key), encoding="ascii")
    parent = subprocess.Popen([app, "help"], stdout=subprocess.DEVNULL)
    parent.wait(timeout=10)
    status = Path(os.environ["LOCALAPPDATA"]) / "MouseBridge" / "runtime-status.json"
    try:
        # Do not pipe the GUI's inherited handles into the test process.
        subprocess.run([helper, "--apply-update", uid, str(parent.pid)], check=True, timeout=55)
        with zipfile.ZipFile(archive) as package:
            expected = package.read(next(f for f in package.namelist() if f.endswith("MouseBridge.exe")))
        assert hashlib.sha256(app.read_bytes()).digest() == hashlib.sha256(expected).digest()
        for _ in range(60):
            if status.exists() and not helper.exists():
                break
            time.sleep(.25)
        assert status.exists() and not helper.exists(), "Restart or updater cleanup failed"
        assert json.loads(run(app, "config", "get")) == before
        diagnostics = run(app, "diagnose")
        print(diagnostics)
        assert f"version={version}-preview" in diagnostics
        print("PASS signed upgrade, tray restart, cleanup and preserved configuration")
    finally:
        # Only terminate processes launched from this disposable directory.
        subprocess.run(["pwsh", "-NoProfile", "-Command",
                        "Get-Process MouseBridge* | Where-Object { $_.Path -like ($env:TEST_APP_DIR + '\\*') } | Stop-Process -Force"],
                       env={**os.environ, "TEST_APP_DIR": str(install)}, check=True, timeout=20)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temp:
        exercise(Path(temp), Path(sys.argv[1]), sys.argv[2])
