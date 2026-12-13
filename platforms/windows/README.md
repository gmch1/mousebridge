# MouseBridge for Windows

**0.2.2-preview** is a single native Rust executable for Windows 10 22H2 and
Windows 11 x64. It uses Win32 controls, the Windows notification area, HID
and WinHTTP. There is no .NET, WebView or separate language runtime to install.
No administrator privileges are requested.

## Run

1. Exit any running copy of MouseBridge, if already running.
2. Extract the application ZIP into a writable folder and run `MouseBridge.exe`.
   The settings window opens on launch. Keep the filename for automatic updates.
3. Closing the window keeps the program running. Click the blue mouse icon
   in the notification area or launch the program again to restore settings.
   Right-click the icon for the menu. **Exit** stops mapping and attempts
   to restore the DPI recorded when the mouse connected.

Windows may place the icon in the hidden icons area. If the program cannot
start, check the error dialog and `%LOCALAPPDATA%\MouseBridge\MouseBridge.log`.
The preview executable has no Authenticode signature.

## Start at sign-in / 登录时自动启动

Check **Start automatically at sign-in (tray only)** and click **Save and apply**.
The option starts off. It registers this copy for the current Windows user
without administrator privileges. On sign-in the mouse mappings start in the
tray. Open settings by clicking the tray icon or launching MouseBridge again.
Uncheck the option and save before moving or deleting the executable.
An in-place update keeps the registration. Windows startup settings or
system policies can still disable the entry.

勾选 **登录时自动启动（仅驻留托盘）**，点击 **保存并应用**。此选项默认关闭，
仅对当前用户生效。登录时程序会在托盘运行，手动启动仍会显示设置窗口。
原地升级会保留启动项。移动或删除程序前，请先取消勾选并保存。
如果 Windows 禁用了该启动项，请在系统的“启动应用”设置中检查。

## Language / 界面语言

By default the app uses Simplified Chinese for Chinese Windows display
languages and English for all others. Choose **Language** to preview either
language or return to **System default**. Click **Save and apply** to remember
your choice. CLI commands, JSON fields and diagnostic keys stay unchanged.

默认跟随 Windows 显示语言。中文系统使用简体中文，其他系统使用英文。
在“界面语言”中选择“跟随系统”、“简体中文”或“English”即可预览，点击“保存并应用”后
下次启动仍会使用该设置。

## Mouse settings

- Map the middle, back and forward buttons to shortcuts such as `ctrl+r`,
  `ctrl+shift+z`, `alt+left`, or `meta+w`. An empty field passes the button
  through. Use `none` to disable it. The Windows key is `meta`.
- Reverse vertical and horizontal scrolling independently. A line count of
  zero preserves the device amount. Values 1–20 scale discrete vertical
  notches using the Windows wheel setting. Fractional deltas keep their size.
- Adjust Logitech Signature Plus M750 L Bluetooth DPI. MouseBridge looks
  for VID 046D and PID B02C, probes HID++ Adjustable DPI 0x2201 and reads
  the current value before writing. If the device list is unavailable,
  the compatibility range is 400–4000 in steps of 100. The result is read
  back and shown in settings. The other mouse features work without HID++.
- **Pause** temporarily disables remapping. Windows may block synthetic
  shortcuts sent to elevated applications. See **Diagnostics** for failures.

M750 L Bluetooth input, DPI and reconnect behavior still require physical
testing on Windows. Bolt and other models are unverified. Windows has no
trackpad gesture bindings.

## Configuration and CLI

The sign-in checkbox reads the Windows startup entry directly. Other settings use the schema 1 file at `%LOCALAPPDATA%\MouseBridge\config.json`. Changes are saved atomically. Invalid external edits leave the
last accepted settings active. The CLI returns 0 on success, 2 for invalid
arguments and 1 for runtime errors.

```powershell
MouseBridge.exe config path
MouseBridge.exe config get
MouseBridge.exe config set middle|back|forward <shortcut|none>
MouseBridge.exe config set reverse-vertical|reverse-horizontal|automatic-updates <true|false>
MouseBridge.exe config set scroll-lines <0-20>
MouseBridge.exe config set language system|zh-CN|en
MouseBridge.exe config set dpi <400-4000>
MouseBridge.exe diagnose
MouseBridge.exe --self-test
MouseBridge.exe --version
```

## Updates

Daily GitHub checks are on by default. Disable them in settings or check
manually from the tray. Only update checks and downloads use the network.
There is no telemetry, account or log upload.

Save edits before accepting an update. The client validates a signed
Ed25519 manifest, an increasing version and the ZIP's SHA-256. A temporary
helper waits for exit, checks the package again, extracts just the executable,
runs a versioned self-test and replaces the app. It keeps a backup until
the new settings window signals readiness. A failed restart restores the
previous executable. The existing local settings directory stays in place.

## Build and test

Use stable Rust with the x86_64-pc-windows-msvc toolchain, Visual Studio
C++ Build Tools and Windows SDK. Run these from `platforms/windows`.

```powershell
cargo test --locked
cargo build --locked --release
.\target\release\MouseBridge.exe --self-test
python scripts/package.py 0.2.2
```

The Windows workflow checks the PE version, runs native tests, opens the
settings window from a Unicode path, tests reopening and normal exit,
then upgrades a temporary copy using an isolated signing key and local feed.
The ZIP size budget is 5 MiB. The Python tools run only during testing and
packaging. On Linux, `cargo test --locked` exercises configuration, protocol
vectors and signed package validation. Cross-check Windows code with
`cargo check --locked --target x86_64-pc-windows-msvc`. Building the actual
dialog and executable requires the Windows toolchain.

## Release

1. Update the numeric version in Cargo.toml and Cargo.lock. After CI passes,
   push the matching `windows-vX.Y.Z` tag.
2. The tag workflow generates one application ZIP, a SHA-256 file, the corresponding
   source archive and a signed manifest using the existing project signing key.
3. Publish the versioned ZIP and source in `gmch1/mousebridge-releases`.
   Verify the download before publishing `windows.json` to the `windows-appcast` prerelease.
4. Keep the Windows feed separate from the macOS appcast. Verify that the
   previous Windows version can download and open the new build.

GPL-3.0-or-later. See the root LICENSE and the Legal directory in the ZIP.
