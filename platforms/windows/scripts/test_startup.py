# SPDX-License-Identifier: GPL-3.0-or-later
"""Check actual windows, close-to-tray and second launch on a Windows CI desktop."""
import ctypes
from ctypes import wintypes
import os
from pathlib import Path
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
        assert user.PostMessageW(window, 0x0111, 204, 0)  # Exit
        assert process.wait(timeout=10) == 0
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


def exercise(root, archive):
    app = unpack(archive, root / "Portable 免安装")
    isolated = root / "empty"
    isolated.mkdir()
    env = dict(os.environ, DOTNET_ROOT=str(isolated), DOTNET_ROOT_X64=str(isolated),
               LOCALAPPDATA=str(root / "profile"))
    subprocess.run([app, "--self-test"], env=env, check=True, timeout=60)
    check(app, env)
    assert not (root / "profile/MouseBridge/runtime-status.json").exists()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temp:
        exercise(Path(temp), Path(sys.argv[1]))
