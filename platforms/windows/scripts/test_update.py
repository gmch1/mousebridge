# SPDX-License-Identifier: GPL-3.0-or-later
"""Exercise the Windows preview in a disposable GitHub-hosted Windows session."""
import base64
import ctypes
from ctypes import wintypes
from functools import partial
import hashlib
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import zipfile

from sign_update import Ed25519PrivateKey, manifest
from test_startup import expected_entry, isolated_login_entry, login_checked, login_entry, read_text, toggle_login, wait_visible


def run(*args):
    return subprocess.run(args, capture_output=True, text=True, check=True, timeout=60).stdout


def approve_test_update(process):
    # Only accept the expected Yes/No dialog owned by this isolated old build.
    user = ctypes.windll.user32
    user.FindWindowW.restype = user.GetDlgItem.restype = wintypes.HWND
    user.GetDlgItem.argtypes = (wintypes.HWND, ctypes.c_int)
    user.GetWindowThreadProcessId.argtypes = (wintypes.HWND, ctypes.POINTER(wintypes.DWORD))
    user.PostMessageW.argtypes = (wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM)
    for _ in range(180):
        if process.poll() is not None:
            raise RuntimeError("Tray exited before update confirmation")
        dialog = user.FindWindowW("#32770", "MouseBridge")
        pid = wintypes.DWORD()
        if dialog:
            user.GetWindowThreadProcessId(dialog, ctypes.byref(pid))
            if pid.value == process.pid and user.GetDlgItem(dialog, 6) and user.GetDlgItem(dialog, 7):
                labels = []
                @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
                def collect(child, _):
                    labels.append(read_text(child))
                    return True
                user.EnumChildWindows(wintypes.HWND(dialog), collect, 0)
                body = " ".join(labels)
                assert "发现新版本" in body, body
                print("PASS Chinese update confirmation")
                if user.PostMessageW(dialog, 0x0111, 6, 0):  # WM_COMMAND, IDYES
                    return
        time.sleep(.25)
    raise TimeoutError("No Windows update confirmation appeared")


def exercise(folder, archive, version, url):
    # Only the isolated older build trusts the test key and loopback server.
    key = Ed25519PrivateKey.generate()
    public = base64.b64encode(key.public_key().public_bytes_raw()).decode()
    feed = folder / "web" / "windows-appcast"
    feed.mkdir()
    (feed / "windows.json").write_text(manifest(archive, version, key), encoding="ascii")
    package = folder / "web" / f"windows-v{version}"
    package.mkdir()
    shutil.copyfile(archive, package / archive.name)
    source = Path(__file__).resolve().parents[1]
    project = folder / "old"
    shutil.copytree(source, project, ignore=shutil.ignore_patterns("target", "out", "__pycache__"))
    update = project / "src/update.rs"
    text = update.read_text(encoding="utf-8")
    start = text.index('const PUBLIC_KEY: &str = "') + len('const PUBLIC_KEY: &str = "')
    update.write_text(text[:start] + public + text[text.index('"', start):], encoding="utf-8")
    install = project / "src/install.rs"
    network = install.read_text(encoding="utf-8")
    network = network.replace('"github.com"', '"127.0.0.1"').replace('u16 = 443;', 'u16 = ' + url.split(':')[-1] + ';')
    network = network.replace('/gmch1/mousebridge-releases/releases/download', '').replace("WINHTTP_FLAG_SECURE,", "0,")
    install.write_text(network, encoding="utf-8")
    cargo = project / "Cargo.toml"
    cargo.write_text(cargo.read_text().replace(f'version = "{version}"', 'version = "0.0.1"', 1))
    subprocess.run(["cargo", "build", "--offline", "--target-dir", str(source / "target/ci-test")],
                   cwd=project, check=True, timeout=240)
    install = folder / "Test installation"
    install.mkdir()
    app = install / "MouseBridge.exe"
    shutil.copyfile(source / "target/ci-test/debug/MouseBridge.exe", app)
    run(app, "config", "set", "back", "ctrl+shift+r")
    run(app, "config", "set", "language", "zh-CN")
    before = json.loads(run(app, "config", "get"))
    assert before["automaticUpdates"] is True and before["backAction"] == "ctrl+shift+r"
    data = Path(os.environ["LOCALAPPDATA"]) / "MouseBridge"
    status = data / "runtime-status.json"
    (data / "last-update-check").unlink(missing_ok=True)
    status.unlink(missing_ok=True)
    try:
        old = subprocess.Popen([app])
        toggle_login(wait_visible(old, True, True), True, app)
        approve_test_update(old)
        assert old.wait(timeout=30) == 0
        with zipfile.ZipFile(archive) as bundle:
            expected = bundle.read(next(f for f in bundle.namelist() if f.endswith("MouseBridge.exe")))
        for _ in range(200):
            if status.exists() and not list(install.glob("MouseBridge-update-*")):
                break
            time.sleep(.25)
        assert status.exists() and not list(install.glob("MouseBridge-update-*")), "Restart or cleanup failed"
        assert hashlib.sha256(app.read_bytes()).digest() == hashlib.sha256(expected).digest()
        assert json.loads(run(app, "config", "get")) == before
        assert login_entry() == expected_entry(app)
        window = ctypes.windll.user32.FindWindowW(None, "MouseBridge 设置")
        assert window and login_checked(window)
        toggle_login(window, False, app)
        print("PASS start at sign-in registration retained after upgrade")
        diagnostics = run(app, "diagnose")
        print(diagnostics)
        assert f"version={version}-preview" in diagnostics and "mouse-backend=running" in diagnostics
        print("PASS automatic check, confirmation, signed download, tray restart, cleanup and preserved configuration")
    except Exception:
        log = data / "MouseBridge.log"
        if log.exists():
            print(log.read_text(encoding="utf-8")[-3000:])
        raise
    finally:
        subprocess.run(["pwsh", "-NoProfile", "-Command",
                        "Get-Process MouseBridge* | Where-Object { $_.Path -like ($env:TEST_APP_DIR + '\\*') } | Stop-Process -Force"],
                       env={**os.environ, "TEST_APP_DIR": str(install)}, check=True, timeout=20)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temp:
        web = Path(temp).resolve() / "web"
        web.mkdir()
        with ThreadingHTTPServer(("127.0.0.1", 0), partial(SimpleHTTPRequestHandler, directory=web)) as server:
            threading.Thread(target=server.serve_forever, daemon=True).start()
            try:
                with isolated_login_entry(Path(temp).resolve() / "Test installation" / "MouseBridge.exe"):
                    exercise(Path(temp).resolve(), Path(sys.argv[1]), sys.argv[2], f"http://127.0.0.1:{server.server_port}")
            finally:
                server.shutdown()
