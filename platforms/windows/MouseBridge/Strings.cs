// SPDX-License-Identifier: GPL-3.0-or-later

namespace MouseBridge.Windows;

internal static class Strings
{
    public const string AutomaticUpdates = "Check GitHub for Windows updates daily";
    public const string CheckUpdates = "Check for updates…";
    public const string Checking = "Checking for updates…";
    public const string Downloading = "Downloading update…";
    public const string UpToDate = "MouseBridge for Windows is up to date.";
    public const string NoFeed = "No Windows update feed is published yet.";
    public const string UpdateFailed = "MouseBridge update failed";
    public const string InstallUpdate = "MouseBridge {0} is available for Windows. You have {1}.\n\nDownload, install and restart now? Save settings first. Unsaved edits will be lost.";
    public const string StartupFailed = "MouseBridge could not start. 无法启动 MouseBridge。";
    public const string NoResponse = "MouseBridge is already running but did not respond. Close it in Task Manager and try again.\n已有 MouseBridge 进程未响应，请在任务管理器中结束该进程后重试。";
    public const string ProductName = "MouseBridge";
    public const string OpenSettings = "Open settings";
    public const string PauseMappings = "Pause mappings";
    public const string ResumeMappings = "Resume mappings";
    public const string Diagnostics = "Diagnostics";
    public const string Exit = "Exit";
    public const string SaveApply = "Save and apply";
    public const string MiddleButton = "Middle button";
    public const string BackButton = "Back button";
    public const string ForwardButton = "Forward button";
    public const string ReverseVertical = "Reverse vertical mouse scroll";
    public const string ReverseHorizontal = "Reverse horizontal mouse scroll";
    public const string ScrollLines = "Discrete scroll amount";
    public const string Dpi = "Hardware DPI";
    public const string FollowDevice = "Keep device amount";
    public const string Saved = "Configuration saved and applied.";
    public const string InvalidShortcut = "One or more shortcuts are invalid.";
    public const string About = "About MouseBridge";
    public const string PassThroughHelp = "Leave empty to pass through. Examples: ctrl+r, ctrl+shift+z, alt+left, meta+w, none";
    public const string DeviceConnecting = "M750 L HID++: looking for device";
    public const string DeviceDisconnected = "M750 L HID++: not connected";
    public const string DeviceConnected = "M750 L HID++: connected";
    public const string HookRunning = "Mouse mapping: running";
    public const string HookStopped = "Mouse mapping: unavailable";
    public const string PreviewWarning = "Windows preview: compile-tested; physical M750 L hardware is not yet verified.";
}
