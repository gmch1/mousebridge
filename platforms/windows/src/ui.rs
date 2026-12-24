// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{
    config::{self, dir, log, Config},
    hid, input, install,
    language::{chinese, tr, Language},
    protocol, startup,
    update::{Update, VERSION},
    win::*,
};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    fs,
    mem::size_of,
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant, SystemTime},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::*},
    UI::{Controls::*, Input::KeyboardAndMouse::EnableWindow, Shell::*, WindowsAndMessaging::*},
};

const TBM_GETPOS: u32 = WM_USER;
const TRAY: u32 = WM_APP + 1;
const PAUSE: i32 = 201;
const DIAGNOSTICS: i32 = 202;
const CHECK: i32 = 203;
const EXIT: i32 = 204;
const OPEN: i32 = 205;
const LANGUAGE: i32 = 149;
const START_AT_LOGIN: i32 = 123;

pub enum Launch<'a> {
    Manual,
    SignIn,
    Updated(&'a str),
}

fn check_label() -> &'static str {
    tr("Check for updates...", "检查更新…")
}
fn diagnostics_label() -> &'static str {
    tr("Diagnostics", "诊断信息")
}
fn exit_label() -> &'static str {
    tr("Exit", "退出")
}
fn selected_language(w: HWND) -> Language {
    let i = unsafe { SendDlgItemMessageW(w, LANGUAGE, CB_GETCURSEL, 0, 0) };
    Language::OPTIONS
        .get(i as usize)
        .copied()
        .unwrap_or_default()
}

pub fn message(window: HWND, text: &str, flags: u32) -> i32 {
    unsafe {
        MessageBoxW(
            window,
            wide(text).as_ptr(),
            wide("MouseBridge").as_ptr(),
            flags,
        )
    }
}
fn text(window: HWND, id: i32, s: &str) {
    unsafe {
        SetDlgItemTextW(window, id, wide(s).as_ptr());
    }
}
fn edit(window: HWND, id: i32) -> String {
    let mut buf = [0u16; 130];
    let len = unsafe { GetDlgItemTextW(window, id, buf.as_mut_ptr(), 130) };
    String::from_utf16_lossy(&buf[..len as usize])
}
fn slider(window: HWND, id: i32) -> i32 {
    unsafe { SendDlgItemMessageW(window, id, TBM_GETPOS, 0, 0) as i32 }
}
fn position(window: HWND, id: i32, value: i32) {
    unsafe {
        SendDlgItemMessageW(window, id, TBM_SETPOS, 1, value as isize);
    }
}
fn show(window: HWND) {
    unsafe {
        ShowWindow(
            window,
            if IsIconic(window) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            },
        );
        SetForegroundWindow(window);
    }
}
#[derive(Default, PartialEq, Eq, Serialize, Deserialize)]
struct Snapshot {
    pid: u32,
    hook: bool,
    enabled: bool,
    failures: u32,
    device: hid::Status,
}
pub fn diagnose(gui: bool) -> String {
    let status: Snapshot = fs::read(dir().join("runtime-status.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Snapshot>(&bytes).ok())
        .filter(|s| {
            Handle::new(unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, s.pid) })
                .is_ok_and(|h| !h.wait(0))
        })
        .unwrap_or_default();
    let d = status.device;
    let range = match (d.values.first(), d.values.last()) {
        (Some(a), Some(b)) => format!("{a}-{b} ({})", d.values.len()),
        _ => "unavailable".into(),
    };
    let backend = if status.hook {
        "running"
    } else {
        "not-running"
    };
    let source = match (d.connected, d.fallback) {
        (false, _) => "unavailable",
        (_, true) => "compatibility-fallback",
        _ => "device",
    };
    let current = d
        .current
        .map_or_else(|| "unavailable".into(), |v| v.to_string());
    let config = dir().join("config.json");
    let log = dir().join("MouseBridge.log");
    if gui {
        let running = if status.hook {
            tr("Running", "运行中")
        } else {
            tr("Not running", "未运行")
        };
        let enabled = if status.enabled {
            tr("Enabled", "已启用")
        } else {
            tr("Paused", "已暂停")
        };
        let unavailable = tr("Unavailable", "不可用");
        let source = match (d.connected, d.fallback) {
            (false, _) => unavailable,
            (_, true) => tr("Fallback range", "备用范围"),
            _ => tr("Device", "设备报告"),
        };
        let range = if d.values.is_empty() {
            unavailable
        } else {
            &range
        };
        let current = if d.current.is_none() {
            unavailable
        } else {
            &current
        };
        let connection = if d.connected {
            tr("Connected", "已连接")
        } else {
            tr("Disconnected", "未连接")
        };
        return [
            format!(
                "MouseBridge {VERSION}-preview  ·  Windows {}",
                std::env::consts::ARCH
            ),
            format!("{}  {running}", tr("Mouse hook", "鼠标钩子")),
            format!("{}  {enabled}", tr("Button mapping", "按键映射")),
            format!(
                "{}  {}",
                tr("Input failures", "输入失败次数"),
                status.failures
            ),
            format!(
                "{}  {}",
                tr("Accessible M750 L interfaces", "可访问的 M750 L 接口数"),
                hid::accessible()
            ),
            format!("HID++  {connection}  ({}/{})", d.input, d.output),
            format!("{}  {source}", tr("DPI source", "DPI 来源")),
            format!("{}  {range}", tr("DPI range", "DPI 范围")),
            format!("{}  {current}", tr("Current DPI", "当前 DPI")),
            d.label(),
            format!(
                "\n{}  {}",
                tr("Configuration", "配置文件"),
                config.display()
            ),
            format!("{}  {}", tr("Log", "日志文件"), log.display()),
            tr(
                "\nWindows may block shortcuts to elevated applications.",
                "\nWindows 可能阻止向以管理员身份运行的应用发送快捷键。",
            )
            .into(),
        ]
        .join("\n");
    }
    format!(
        "version={VERSION}-preview\nos=Windows\narchitecture={}\n\
         config={}\nlog={}\nmouse-backend={backend}\nmappings-enabled={}\n\
         sendinput-failures={}\nm750-accessible-interfaces={}\nhidpp-connected={}\n\
         hidpp-report-lengths={}/{}\ndpi-source={source}\ndpi-range={range}\n\
         dpi-current={current}\n{}\n\nWindows may block shortcuts to elevated applications.",
        std::env::consts::ARCH,
        config.display(),
        log.display(),
        status.enabled,
        status.failures,
        hid::accessible(),
        d.connected,
        d.input,
        d.output,
        d.label()
    )
}
#[derive(Clone, Copy, PartialEq)]
enum Activity {
    Idle,
    Checking,
    Downloading,
}
impl Activity {
    fn label(self) -> &'static str {
        match self {
            Self::Idle => check_label(),
            Self::Checking => tr("Checking...", "正在检查…"),
            Self::Downloading => tr("Downloading...", "正在下载…"),
        }
    }
}
enum Reply {
    Checked(bool, Result<Option<Update>>),
    Downloaded(Update, Result<Vec<u8>>),
}
struct App {
    login_enabled: Option<bool>,
    config: Config,
    mtime: Option<SystemTime>,
    paused: bool,
    hook: input::Hook,
    device: hid::Worker,
    status: hid::Status,
    last_snapshot: Option<Snapshot>,
    request: Handle,
    ack: Handle,
    taskbar: u32,
    tray: NOTIFYICONDATAW,
    registered: bool,
    tx: Sender<Reply>,
    rx: Receiver<Reply>,
    activity: Activity,
    check_at: Instant,
    poll_at: Instant,
    status_at: Instant,
}
thread_local! {
    static STATE: RefCell<Option<App>> = const { RefCell::new(None) };
}
fn modified() -> Option<SystemTime> {
    fs::metadata(dir().join("config.json"))
        .and_then(|m| m.modified())
        .ok()
}
impl App {
    fn new(request: Handle, ack: Handle, launch: &Launch) -> Self {
        let config = Config::load(&dir().join("config.json")).unwrap_or_else(|e| {
            log(&format!("Cannot load config: {e}"));
            if matches!(launch, Launch::SignIn) {
                return Config::default();
            }
            message(
                null_mut(),
                &format!(
                    "{}\n{e}",
                    tr(
                        "Could not read config.json. Using defaults until you save or fix it.",
                        "无法读取 config.json。暂时使用默认设置，请修复配置文件或重新保存设置。"
                    )
                ),
                MB_ICONWARNING,
            );
            Config::default()
        });
        config.language.activate();
        input::configure(&config, false);
        let hook = input::Hook::install();
        if !hook.running() {
            log(&format!(
                "Mouse hook failed: {}",
                std::io::Error::last_os_error()
            ))
        }
        let device = hid::Worker::start(config.dpi);
        let (tx, rx) = mpsc::channel();
        let mut tray = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as _,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: TRAY,
            ..Default::default()
        };
        let name = wide("MouseBridge");
        tray.szTip[..name.len()].copy_from_slice(&name);
        let now = Instant::now();
        Self {
            login_enabled: None,
            config,
            mtime: modified(),
            paused: false,
            hook,
            device,
            status: hid::Status::default(),
            last_snapshot: None,
            request,
            ack,
            taskbar: unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) },
            tray,
            registered: false,
            tx,
            rx,
            activity: Activity::Idle,
            check_at: now + Duration::from_secs(15),
            poll_at: now,
            status_at: now,
        }
    }
    fn register(&mut self) {
        self.registered = unsafe { Shell_NotifyIconW(NIM_ADD, &self.tray) != 0 };
    }
    fn localize(&self, w: HWND, language: Language) {
        language.activate();
        unsafe {
            SetWindowTextW(
                w,
                wide(tr("MouseBridge settings", "MouseBridge 设置")).as_ptr(),
            );
            SendDlgItemMessageW(w, LANGUAGE, CB_RESETCONTENT, 0, 0);
            for label in [tr("System default", "跟随系统"), "简体中文", "English"] {
                SendDlgItemMessageW(w, LANGUAGE, CB_ADDSTRING, 0, wide(label).as_ptr() as isize);
            }
            let index = Language::OPTIONS
                .iter()
                .position(|&l| l == language)
                .unwrap_or(0);
            SendDlgItemMessageW(w, LANGUAGE, CB_SETCURSEL, index, 0);
        }
        for (id, label) in [
            (140, tr("Mouse buttons", "鼠标按键")),
            (141, tr("Middle button", "中键")),
            (142, tr("Back", "后退键")),
            (143, tr("Forward", "前进键")),
            (
                144,
                tr(
                    "Try ctrl+r or alt+left. Leave blank for default, or type none to disable.",
                    "可填 ctrl+r 或 alt+left。留空保留原功能，输入 none 禁用。",
                ),
            ),
            (145, tr("Scrolling and sensitivity", "滚动与灵敏度")),
            (120, tr("Reverse vertical scroll", "反转垂直滚动")),
            (121, tr("Reverse horizontal scroll", "反转水平滚动")),
            (146, tr("Lines per notch", "每格滚动行数")),
            (147, tr("Hardware DPI", "硬件 DPI")),
            (
                122,
                tr("Check GitHub for updates daily", "每天在 GitHub 检查更新"),
            ),
            (148, tr("Language", "界面语言")),
            (
                START_AT_LOGIN,
                tr(
                    "Start automatically at sign-in (tray only)",
                    "登录时自动启动（仅驻留托盘）",
                ),
            ),
            (CHECK, self.activity.label()),
            (DIAGNOSTICS, diagnostics_label()),
            (EXIT, exit_label()),
            (IDOK, tr("Save and apply", "保存并应用")),
        ] {
            text(w, id, label);
        }
        text(w, 101, &self.status.label());
        self.labels(w);
        self.mapping_label(w);
    }
    fn refresh_login(&mut self, w: HWND) {
        // Preserve edits that have not been saved yet, e.g. when switching windows.
        let checked = unsafe { IsDlgButtonChecked(w, START_AT_LOGIN) == BST_CHECKED };
        if self.login_enabled.is_some_and(|old| old != checked) {
            return;
        }
        let state = startup::enabled();
        self.login_enabled = state.as_ref().ok().copied();
        unsafe {
            CheckDlgButton(
                w,
                START_AT_LOGIN,
                u32::from(self.login_enabled == Some(true)),
            );
            EnableWindow(GetDlgItem(w, START_AT_LOGIN), i32::from(state.is_ok()));
        }
        if let Err(e) = state {
            text(
                w,
                103,
                &format!("{} {e}", tr("Startup unavailable:", "自启动不可用：")),
            );
        }
    }

    fn init(&mut self, w: HWND, launch: &Launch) -> Result<()> {
        unsafe {
            self.tray.hWnd = w;
            self.tray.hIcon = LoadIconW(GetModuleHandleW(null()), 1usize as _);
            ensure!(
                !self.tray.hIcon.is_null(),
                tr("Missing application icon", "找不到应用图标")
            );
            for size in [ICON_BIG, ICON_SMALL] {
                SendMessageW(w, WM_SETICON, size as usize, self.tray.hIcon as isize);
            }
            self.register();
            for (id, max) in [(130, 20), (131, 100)] {
                SendDlgItemMessageW(w, id, TBM_SETRANGE, 1, max << 16);
            }
            for id in 110..=112 {
                SendDlgItemMessageW(w, id, EM_SETLIMITTEXT, 128, 0);
            }
            ensure!(
                SetTimer(w, 1, 200, None) != 0,
                tr("Cannot start window timer", "无法启动窗口计时器")
            );
        }
        self.fill(w);
        text(
            w,
            103,
            &if chinese() {
                format!("Windows {VERSION} 预览版。关闭窗口后仍在托盘运行，点击“退出”可停止。")
            } else {
                format!("Windows {VERSION} preview. Close to keep running. Use Exit to stop.")
            },
        );
        self.refresh_login(w);
        self.snapshot();
        if !matches!(launch, Launch::SignIn) {
            show(w);
        }
        if let Launch::Updated(id) = launch {
            install::notify_ready(id)?;
        }
        log(&format!(
            "Settings visible={}. Tray registered={}",
            unsafe { IsWindowVisible(w) != 0 },
            self.registered
        ));
        Ok(())
    }
    fn snapshot(&mut self) {
        let status = Snapshot {
            pid: std::process::id(),
            hook: self.hook.running(),
            enabled: !self.paused,
            failures: input::failures(),
            device: self.status.clone(),
        };
        if self.last_snapshot.as_ref() == Some(&status) {
            return;
        }
        if config::atomic_nosync(&dir().join("runtime-status.json"), &status).is_ok() {
            self.last_snapshot = Some(status);
        }
    }
    fn dpi(&self, percent: i32) -> i32 {
        let percent = percent.clamp(0, 100);
        let values = &self.status.values;
        if values.is_empty() {
            return 400 + ((percent * 36 + 50) / 100) * 100;
        }
        values[((values.len() - 1) * (percent as usize) + 50) / 100]
    }
    fn percent(&self, dpi: i32) -> i32 {
        let values = &self.status.values;
        if values.is_empty() {
            return ((dpi - 400) * 100 + 1800) / 3600;
        }
        let selected = protocol::nearest(values, dpi);
        let n = values.len().saturating_sub(1).max(1);
        ((100 * values.iter().position(|d| *d == selected).unwrap_or(0) + n / 2) / n) as i32
    }
    fn labels(&self, w: HWND) {
        let lines = slider(w, 130);
        let pct = slider(w, 131);
        text(
            w,
            132,
            &if lines == 0 {
                tr("Default", "系统默认").into()
            } else {
                lines.to_string()
            },
        );
        text(w, 133, &format!("{} DPI  ({pct}%)", self.dpi(pct)));
    }
    fn mapping_label(&self, w: HWND) {
        text(
            w,
            102,
            if !self.hook.running() {
                tr("Mouse mapping unavailable", "鼠标映射不可用")
            } else if self.paused {
                tr("Mappings paused", "鼠标映射已暂停")
            } else {
                tr("Mouse mapping active", "鼠标映射已启用")
            },
        );
        text(
            w,
            PAUSE,
            if self.paused {
                tr("Resume", "恢复")
            } else {
                tr("Pause", "暂停")
            },
        );
    }
    fn fill(&self, w: HWND) {
        let c = &self.config;
        for (id, value) in [
            (110, &c.middle_action),
            (111, &c.back_action),
            (112, &c.forward_action),
        ] {
            text(w, id, value)
        }
        for (id, v) in [
            (120, c.reverse_vertical_scroll),
            (121, c.reverse_horizontal_scroll),
            (122, c.automatic_updates),
        ] {
            unsafe {
                CheckDlgButton(w, id, v as u32);
            }
        }
        position(w, 130, c.scroll_lines);
        position(w, 131, self.percent(c.dpi));
        self.localize(w, c.language);
    }
    fn apply(&mut self, w: HWND, c: Config) {
        if self.config.dpi != c.dpi {
            self.device.set(c.dpi)
        }
        if c.automatic_updates && !self.config.automatic_updates {
            self.check_at = Instant::now()
        }
        input::configure(&c, self.paused);
        self.config = c;
        self.fill(w)
    }
    fn save(&mut self, w: HWND) -> Result<()> {
        let checked = |id| unsafe { IsDlgButtonChecked(w, id) == BST_CHECKED };
        let mut c = Config {
            language: selected_language(w),
            middle_action: edit(w, 110),
            back_action: edit(w, 111),
            forward_action: edit(w, 112),
            reverse_vertical_scroll: checked(120),
            reverse_horizontal_scroll: checked(121),
            automatic_updates: checked(122),
            scroll_lines: slider(w, 130),
            dpi: self.dpi(slider(w, 131)),
            ..Default::default()
        };
        let login = checked(START_AT_LOGIN);
        c.save(&dir().join("config.json"))?;
        self.mtime = modified();
        self.apply(w, c);
        if self.login_enabled.is_some_and(|old| old != login) {
            if let Err(e) = startup::set(login) {
                self.login_enabled = None;
                self.refresh_login(w);
                text(
                    w,
                    103,
                    &format!(
                        "{} {e}",
                        tr(
                            "Other settings saved. Startup failed:",
                            "其他设置已保存，自启动设置失败："
                        )
                    ),
                );
                return Ok(());
            }
            self.login_enabled = Some(login);
        }
        text(
            w,
            103,
            tr("Settings saved and applied.", "设置已保存并应用。"),
        );
        Ok(())
    }
    fn check(&mut self, w: HWND, manual: bool) {
        if self.activity != Activity::Idle {
            return;
        }
        self.activity = Activity::Checking;
        text(w, CHECK, self.activity.label());
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(Reply::Checked(manual, install::check_feed()));
        });
    }
    fn reply(&mut self, w: HWND, reply: Reply) -> Result<bool> {
        self.activity = Activity::Idle;
        text(w, CHECK, self.activity.label());
        match reply {
            Reply::Checked(manual, result) => {
                if !manual && !self.config.automatic_updates {
                    return Ok(false);
                }
                let Some(update) = result? else {
                    if manual {
                        message(
                            w,
                            tr("MouseBridge is up to date.", "MouseBridge 已是最新版本。"),
                            MB_ICONINFORMATION,
                        );
                    }
                    return Ok(false);
                };
                let prompt = if chinese() {
                    format!(
                        "发现新版本 MouseBridge {}。现在下载安装并重启吗？\n未保存的修改将丢失。",
                        update.version
                    )
                } else {
                    format!("MouseBridge {} is available. Download, install and restart now?\nUnsaved edits will be lost.",update.version)
                };
                if message(w, &prompt, MB_YESNO | MB_DEFBUTTON2 | MB_ICONINFORMATION) == IDYES {
                    self.activity = Activity::Downloading;
                    text(w, CHECK, self.activity.label());
                    let tx = self.tx.clone();
                    thread::spawn(move || {
                        let bytes = install::download(&update);
                        let _ = tx.send(Reply::Downloaded(update, bytes));
                    });
                }
            }
            Reply::Downloaded(item, data) => {
                install::stage(&item, &data?)?;
                return Ok(true);
            }
        }
        Ok(false)
    }
    fn tick(&mut self, w: HWND) {
        if self.request.wait(0) {
            show(w);
            self.ack.set();
        }
        let mut status_updated = false;
        while let Ok(s) = self.device.status.try_recv() {
            let selected = self.dpi(slider(w, 131));
            let changed = self.status.values != s.values;
            if self.status != s {
                status_updated = true;
            }
            self.status = s;
            text(w, 101, &self.status.label());
            if changed {
                position(w, 131, self.percent(selected));
                self.labels(w);
            }
        }
        if status_updated {
            self.snapshot();
        }
        if let Ok(reply) = self.rx.try_recv() {
            let silent = matches!(reply, Reply::Checked(false, _));
            match self.reply(w, reply) {
                Ok(true) => {
                    self.quit(w);
                    return;
                }
                Err(e) => {
                    log(&format!("Update failed: {e}"));
                    if !silent {
                        message(
                            w,
                            &format!("{}\n{e}", tr("Update failed.", "更新失败。")),
                            MB_ICONERROR,
                        );
                    }
                }
                _ => {}
            }
        }
        let now = Instant::now();
        if now >= self.poll_at {
            self.poll_at = now + Duration::from_millis(500);
            let m = modified();
            if self.mtime != m {
                self.mtime = m;
                match Config::read(&dir().join("config.json")) {
                    Ok(c) => {
                        self.apply(w, c);
                        text(w, 103, tr("Configuration reloaded.", "配置已重新加载。"));
                    }
                    Err(e) => {
                        log(&format!("Invalid config: {e}"));
                        text(
                            w,
                            103,
                            tr(
                                "Could not load config.json. Keeping previous settings.",
                                "无法加载 config.json，已保留原有设置。",
                            ),
                        );
                    }
                }
            }
        }
        if now >= self.status_at {
            self.status_at = now + Duration::from_secs(3);
            self.snapshot();
            if !self.registered {
                self.register()
            }
        }
        if self.activity == Activity::Idle && now >= self.check_at {
            self.check_at = now + Duration::from_secs(900);
            if self.config.automatic_updates && install::scheduled() {
                self.check(w, false);
            }
        }
    }
    fn quit(&mut self, w: HWND) {
        unsafe {
            KillTimer(w, 1);
            Shell_NotifyIconW(NIM_DELETE, &self.tray);
            PostQuitMessage(0);
        }
    }
    fn menu(&self, w: HWND) {
        unsafe {
            let menu = CreatePopupMenu();
            let mut pt = POINT::default();
            for (id, label) in [
                (OPEN, tr("Open settings", "打开设置")),
                (
                    PAUSE,
                    if self.paused {
                        tr("Resume mappings", "恢复映射")
                    } else {
                        tr("Pause mappings", "暂停映射")
                    },
                ),
                (DIAGNOSTICS, diagnostics_label()),
                (CHECK, self.activity.label()),
                (EXIT, exit_label()),
            ] {
                AppendMenuW(menu, MF_STRING, id as usize, wide(label).as_ptr());
            }
            GetCursorPos(&mut pt);
            SetForegroundWindow(w);
            let id = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                w,
                null(),
            );
            DestroyMenu(menu);
            if id != 0 {
                PostMessageW(w, WM_COMMAND, id as usize, 0);
            }
        }
    }
    fn event(&mut self, w: HWND, msg: u32, wp: usize, lp: isize) -> isize {
        match msg {
            WM_ACTIVATE if (wp & 0xffff) != 0 => self.refresh_login(w),
            WM_TIMER => self.tick(w),
            WM_HSCROLL => self.labels(w),
            WM_SETTINGCHANGE => input::configure(&self.config, self.paused),
            WM_CLOSE => unsafe {
                ShowWindow(w, SW_HIDE);
            },
            WM_COMMAND => match (wp & 65535) as i32 {
                LANGUAGE if (wp >> 16) as u32 == CBN_SELCHANGE => {
                    self.localize(w, selected_language(w));
                    text(
                        w,
                        103,
                        tr(
                            "Save and apply to remember this language.",
                            "点击“保存并应用”记住所选语言。",
                        ),
                    );
                }
                IDOK => {
                    if let Err(e) = self.save(w) {
                        text(w, 103, &format!("{} {e}", tr("Cannot save:", "无法保存：")));
                    }
                }
                IDCANCEL => unsafe {
                    ShowWindow(w, SW_HIDE);
                },
                OPEN => show(w),
                EXIT => self.quit(w),
                CHECK => self.check(w, true),
                PAUSE => {
                    self.paused = !self.paused;
                    input::configure(&self.config, self.paused);
                    self.mapping_label(w);
                    self.snapshot();
                }
                DIAGNOSTICS => {
                    message(w, &diagnose(true), MB_ICONINFORMATION);
                }
                _ => return 0,
            },
            TRAY => match lp as u32 {
                WM_LBUTTONUP => show(w),
                WM_RBUTTONUP => self.menu(w),
                _ => return 0,
            },
            _ if msg != 0 && msg == self.taskbar => self.register(),
            _ => return 0,
        }
        1
    }
}
unsafe extern "system" fn dialog(w: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    // Win32 sends synchronous nested messages while controls are populated.
    STATE.with(|cell| {
        cell.try_borrow_mut()
            .ok()
            .and_then(|mut app| app.as_mut().map(|a| a.event(w, msg, wp, lp)))
            .unwrap_or(0)
    })
}
pub fn run(launch: Launch) -> Result<()> {
    let request = Handle::event(r"Local\MouseBridge.Windows.ShowSettings")?;
    let ack = Handle::event(r"Local\MouseBridge.Windows.ShowSettings.Shown")?;
    let mutex = unsafe {
        CreateMutexW(
            null(),
            0,
            wide(r"Local\MouseBridge.Windows.Singleton").as_ptr(),
        )
    };
    let exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    let _guard = Handle::new(mutex)?;
    if exists {
        if matches!(launch, Launch::SignIn) {
            return Ok(());
        }
        unsafe {
            ResetEvent(ack.0);
        }
        request.set();
        ensure!(
            ack.wait(5000),
            tr(
                "MouseBridge is already running but did not respond.",
                "MouseBridge 已经在运行，但没有响应。"
            )
        );
        return Ok(());
    }
    log(&format!("Launch {VERSION} pid={}", std::process::id()));
    let controls = INITCOMMONCONTROLSEX {
        dwSize: size_of::<INITCOMMONCONTROLSEX>() as _,
        dwICC: ICC_BAR_CLASSES,
    };
    unsafe {
        check(InitCommonControlsEx(&controls))?;
    }
    // The template has no WS_VISIBLE. Unlike a modal DialogBox, a modeless
    // dialog stays hidden until a manual launch or a tray action requests it.
    let window = unsafe {
        CreateDialogParamW(
            GetModuleHandleW(null()),
            100usize as _,
            null_mut(),
            Some(dialog),
            0,
        )
    };
    if window.is_null() {
        return Err(std::io::Error::last_os_error().into());
    }
    let mut app = App::new(request, ack, &launch);
    let initialized = app.init(window, &launch);
    STATE.replace(Some(app));
    let result = initialized.and_then(|()| message_loop(window));
    unsafe {
        DestroyWindow(window);
    }
    if let Some(app) = STATE.take() {
        drop(app.hook);
        app.device.stop();
    }
    let _ = fs::remove_file(dir().join("runtime-status.json"));
    result
}

fn message_loop(window: HWND) -> Result<()> {
    let mut msg = MSG::default();
    loop {
        unsafe {
            match GetMessageW(&mut msg, null_mut(), 0, 0) {
                -1 => return Err(std::io::Error::last_os_error().into()),
                0 => return Ok(()),
                _ => {}
            }
            if IsDialogMessageW(window, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
