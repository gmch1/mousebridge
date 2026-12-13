# SPDX-License-Identifier: GPL-3.0-or-later
"""Capture only the CI test app's settings window, even on a headless desktop."""
import ctypes as ct
from ctypes import wintypes as win
from pathlib import Path
import struct
import zlib


def capture(hwnd, language):
    user, gdi = ct.windll.user32, ct.windll.gdi32
    user.GetWindowRect.argtypes = [win.HWND, ct.POINTER(win.RECT)]
    user.PrintWindow.argtypes = [win.HWND, win.HDC, win.UINT]
    gdi.CreateCompatibleDC.argtypes = [win.HDC]
    gdi.CreateCompatibleDC.restype = win.HDC
    gdi.CreateDIBSection.argtypes = [win.HDC, ct.c_void_p, win.UINT, ct.POINTER(ct.c_void_p), win.HANDLE, win.DWORD]
    gdi.CreateDIBSection.restype = win.HBITMAP
    gdi.SelectObject.argtypes = [win.HDC, win.HANDLE]
    gdi.SelectObject.restype = win.HANDLE
    gdi.DeleteObject.argtypes = [win.HANDLE]
    gdi.DeleteDC.argtypes = [win.HDC]
    rect = win.RECT()
    if not user.GetWindowRect(hwnd, ct.byref(rect)):
        return
    w, h = rect.right - rect.left, rect.bottom - rect.top
    if not (0 < w < 8192 and 0 < h < 8192):
        return
    info = struct.pack("<IiiHH6I", 40, w, -h, 1, 32, 0, 0, 0, 0, 0, 0)
    pixels = ct.c_void_p()
    dc = gdi.CreateCompatibleDC(None)
    bmp = gdi.CreateDIBSection(dc, info, 0, ct.byref(pixels), None, 0)
    old = gdi.SelectObject(dc, bmp)
    try:
        if not pixels or not user.PrintWindow(hwnd, dc, 2):
            return
        raw = ct.string_at(pixels, w * h * 4)
    finally:
        gdi.SelectObject(dc, old)
        gdi.DeleteObject(bmp)
        gdi.DeleteDC(dc)

    def chunk(key, data):
        return struct.pack(">I", len(data)) + key + data + struct.pack(">I", zlib.crc32(key + data))

    rgb = bytearray(w * h * 3)
    rgb[0::3], rgb[1::3], rgb[2::3] = raw[2::4], raw[1::4], raw[0::4]
    rows = b"".join(b"\0" + rgb[i:i+w*3] for i in range(0, len(rgb), w*3))
    header = struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)
    Path(f"out/settings-{language}.png").write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) +
                                          chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))
