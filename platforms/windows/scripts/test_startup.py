# SPDX-License-Identifier: GPL-3.0-or-later
"""Check actual windows, close-to-tray and second launch on a Windows CI desktop."""
import ctypes
from ctypes import wintypes
import os
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import zipfile
from window_preview import capture


user = ctypes.windll.user32
user.FindWindowW.restype = wintypes.HWND
user.IsWindowVisible.argtypes = [wintypes.HWND]
user.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
user.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]


user.GetDlgItem.argtypes = [wintypes.HWND, ctypes.c_int]
user.GetDlgItem.restype = wintypes.HWND
user.SendMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]


def title(zh):
    return "MouseBridge 设置" if zh else "MouseBridge settings"


def system_chinese():
    return ct_lang() & 0x3ff == 4


ct_lang = ctypes.windll.kernel32.GetUserDefaultUILanguage
ct_lang.restype = wintypes.WORD


def read_text(hwnd):
    buf = ctypes.create_unicode_buffer(1024)
    user.SendMessageW(hwnd, 0x000D, len(buf), ctypes.addressof(buf))
    return buf.value


def settings_test(window, app, env):
    def read(control):
        return read_text(user.GetDlgItem(window, control))

    def wait_for(control, expected):
        for _ in range(50):
            if expected in read(control):
                return
            time.sleep(.1)
        raise AssertionError(f"Control {control} expected {expected}, got {read(control)}")

    def cli(*args):
        return subprocess.check_output([app, *args], env=env, encoding="utf-8", timeout=10)

    def set_back(value):
        buf = ctypes.create_unicode_buffer(value)
        assert user.SendMessageW(user.GetDlgItem(window, 111), 0x000C, 0, ctypes.addressof(buf))

    def select(index):
        combo = user.GetDlgItem(window, 149)
        assert user.SendMessageW(combo, 0x014E, index, 0) == index  # CB_SETCURSEL
        user.SendMessageW(window, 0x0111, 149 | (1 << 16), combo)  # CBN_SELCHANGE

    config = Path(env["LOCALAPPDATA"]) / "MouseBridge" / "config.json"
    assert json.loads(cli("config", "get"))["language"] == "system"
    for index, lang, zh in [(2, "en", False), (1, "zh-CN", True)]:
        select(index)
        assert read_text(window) == title(zh)
        assert read(140) == ("鼠标按键" if zh else "Mouse buttons")
        assert read(203) == ("检查更新…" if zh else "Check for updates...")
        assert read(1) == ("保存并应用" if zh else "Save and apply")
        set_back("ctrl++r")
        user.SendMessageW(window, 0x0111, 1, 0)
        wait_for(103, "无法保存" if zh else "Cannot save")
        set_back("ctrl+shift+z")
        user.SendMessageW(window, 0x0111, 1, 0)
        wait_for(103, "设置已保存" if zh else "Settings saved")
        saved = json.loads(cli("config", "get"))
        assert saved["backAction"] == "ctrl+shift+z" and saved["language"] == lang
        if os.environ.get("GITHUB_ACTIONS"):
            capture(window, lang)
        cli("config", "set", "back", "alt+left")
        wait_for(111, "alt+left")
        valid = config.read_bytes()
        config.write_bytes(b"{invalid")
        wait_for(103, "保留原有设置" if zh else "Keeping previous settings")
        assert read(111) == "alt+left"
        config.write_bytes(valid)
        wait_for(103, "已重新加载" if zh else "reloaded")
        for expected in (["已暂停", "已启用"] if zh else ["paused", "active"]):
            user.SendMessageW(window, 0x0111, 201, 0)
            wait_for(102, expected)
        print(f"PASS {lang}: labels, error, save, CLI, hot reload, invalid edit and pause/resume")
    select(0)
    assert read_text(window) == title(system_chinese())
    select(1)
    log = config.with_name("MouseBridge.log").read_text(encoding="utf-8")
    print(log)
    print("PASS edits, save, CLI, config hot reload, invalid file fallback and pause/resume")


def wait_visible(process, visible, zh):
    for _ in range(150):
        if process.poll() is not None:
            raise RuntimeError(f"Unexpected exit {process.returncode:#x}")
        window = user.FindWindowW(None, title(zh))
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
        window = wait_visible(process, True, system_chinese())
        settings_test(window, app, env)
        assert user.PostMessageW(window, 0x0010, 0, 0)  # WM_CLOSE
        wait_visible(process, False, True)
        subprocess.run([app], env=env, timeout=20, check=True)
        wait_visible(process, True, True)
        assert user.PostMessageW(window, 0x0111, 204, 0)  # Exit
        assert process.wait(timeout=10) == 0
        process = subprocess.Popen([app], env=env)
        window = wait_visible(process, True, True)
        assert user.PostMessageW(window, 0x0111, 204, 0)
        assert process.wait(timeout=10) == 0
        print("PASS Chinese preference survives full restart")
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
