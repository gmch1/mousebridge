# SPDX-License-Identifier: GPL-3.0-or-later
"""Check actual windows, close-to-tray and second launch on a Windows CI desktop."""
import ctypes
from ctypes import wintypes
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import zipfile


user = ctypes.windll.user32
user.FindWindowW.restype = wintypes.HWND
user.IsWindowVisible.argtypes = [wintypes.HWND]
user.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
user.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]


def wait_visible(process, visible):
    for _ in range(150):
        if process.poll() is not None:
            raise RuntimeError(f"Unexpected exit {process.returncode:#x}")
        window = user.FindWindowW(None, "MouseBridge settings")
        owner = wintypes.DWORD()
        if window:
            user.GetWindowThreadProcessId(window, ctypes.byref(owner))
            if owner.value == process.pid and bool(user.IsWindowVisible(window)) == visible:
                return window
        time.sleep(.1)
    raise TimeoutError(f"Expected settings visible={visible}")


def check(app, env):
    process = subprocess.Popen([app], env=env)
    try:
        window = wait_visible(process, True)
        assert user.PostMessageW(window, 0x0010, 0, 0)  # WM_CLOSE
        wait_visible(process, False)
        subprocess.run([app], env=env, timeout=20, check=True)
        wait_visible(process, True)
        print(f"PASS {app.parent.name}: settings visible, close to tray, second launch restores window")
    finally:
        if process.poll() is None:
            process.terminate()
        process.wait(timeout=10)


def unpack(archive, folder):
    folder.mkdir()
    with zipfile.ZipFile(archive) as bundle:
        exe = bundle.read(archive.stem + "/MouseBridge.exe")
    app = folder / "MouseBridge.exe"
    app.write_bytes(exe)
    return app


def exercise(root, portable, previous):
    # Only child processes use this hostfxr installation with no shared runtimes.
    isolated = root / "isolated"
    shutil.copytree(Path(os.environ["DOTNET_ROOT"]) / "host" / "fxr", isolated / "host" / "fxr")
    env = dict(os.environ, DOTNET_ROOT=str(isolated), DOTNET_ROOT_X64=str(isolated),
               DOTNET_MULTILEVEL_LOOKUP="0", DOTNET_DISABLE_GUI_ERRORS="1")
    if previous:
        assert hashlib.sha256(previous.read_bytes()).hexdigest() == "a1b346f4ca3474b2573e45c13121b5b0c5e951f0ac83ffda81a150474264611b"
        old = unpack(previous, root / "public 0.1.1")
        check(old, os.environ)
        result = subprocess.run([old], env=env, capture_output=True, timeout=15)
        print(f"0.1.1 with no shared runtime: {result.returncode:#x}", result.stderr.decode(errors="replace"))
        assert result.returncode == 0x80008096 and b"Microsoft.NETCore.App" in result.stderr
    app = unpack(portable, root / "Portable 免安装")
    subprocess.run([app, "--self-test"], env=env, check=True, timeout=60)
    check(app, env)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temp:
        exercise(Path(temp), Path(sys.argv[1]), Path(sys.argv[2]) if len(sys.argv) > 2 else None)
