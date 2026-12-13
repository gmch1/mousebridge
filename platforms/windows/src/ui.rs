// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{
    config::{self, dir, log, Config},
    hid, input, install, protocol,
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
    UI::{Controls::*, Shell::*, WindowsAndMessaging::*},
};

const TBM_GETPOS: u32 = WM_USER;
const TRAY: u32 = WM_APP + 1;
const PAUSE: i32 = 201;
const DIAGNOSTICS: i32 = 202;
const CHECK: i32 = 203;
const EXIT: i32 = 204;
const OPEN: i32 = 205;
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
#[derive(Default, Serialize, Deserialize)]
struct Snapshot {
    pid: u32,
    hook: bool,
    enabled: bool,
    failures: u32,
    device: hid::Status,
}
pub fn diagnose() -> String {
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
        d.message
    )
}
enum Reply {
    Checked(bool, Result<Option<Update>>),
    Downloaded(Update, Result<Vec<u8>>),
}
struct App {
    updated: Option<String>,
    config: Config,
    mtime: Option<SystemTime>,
    paused: bool,
    hook: input::Hook,
    device: hid::Worker,
    status: hid::Status,
    request: Handle,
    ack: Handle,
    taskbar: u32,
    tray: NOTIFYICONDATAW,
    registered: bool,
    tx: Sender<Reply>,
    rx: Receiver<Reply>,
    busy: bool,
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
    fn new(request: Handle, ack: Handle, updated: Option<String>) -> Self {
        let config = Config::load(&dir().join("config.json")).unwrap_or_else(|e| {
            log(&format!("Cannot load config: {e}"));
            message(
                null_mut(),
                &format!(
                    "Could not read config.json. Using defaults until you save or fix it.\n{e}"
                ),
                MB_ICONWARNING,
            );
            Config::default()
        });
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
            updated,
            config,
            mtime: modified(),
            paused: false,
            hook,
            device,
            status: hid::Status::default(),
            request,
            ack,
            taskbar: unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) },
            tray,
            registered: false,
            tx,
            rx,
            busy: false,
            check_at: now + Duration::from_secs(15),
            poll_at: now,
            status_at: now,
        }
    }
    fn register(&mut self) {
        self.registered = unsafe { Shell_NotifyIconW(NIM_ADD, &self.tray) != 0 };
    }
    fn init(&mut self, w: HWND) -> Result<()> {
        unsafe {
            self.tray.hWnd = w;
            self.tray.hIcon = LoadIconW(GetModuleHandleW(null()), 1usize as _);
            ensure!(!self.tray.hIcon.is_null(), "Missing application icon");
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
            ensure!(SetTimer(w, 1, 200, None) != 0, "Cannot start window timer");
        }
        self.fill(w);
        text(
            w,
            103,
            &format!("Windows {VERSION} preview. Close to keep running. Use Exit to stop."),
        );
        self.snapshot();
        show(w);
        if let Some(id) = &self.updated {
            install::notify_ready(id)?;
        }
        log(&format!(
            "Settings visible. Tray registered={}",
            self.registered
        ));
        Ok(())
    }
    fn snapshot(&self) {
        let status = Snapshot {
            pid: std::process::id(),
            hook: self.hook.running(),
            enabled: !self.paused,
            failures: input::failures(),
            device: self.status.clone(),
        };
        let _ = config::atomic(&dir().join("runtime-status.json"), &status);
    }
    fn dpi(&self, percent: i32) -> i32 {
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
                "Default".into()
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
                "Mouse mapping unavailable"
            } else if self.paused {
                "Mappings paused"
            } else {
                "Mouse mapping active"
            },
        );
        text(w, PAUSE, if self.paused { "Resume" } else { "Pause" });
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
        self.labels(w);
        self.mapping_label(w);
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
        c.save(&dir().join("config.json"))?;
        self.mtime = modified();
        self.apply(w, c);
        text(w, 103, "Settings saved and applied.");
        Ok(())
    }
    fn check(&mut self, w: HWND, manual: bool) {
        if self.busy {
            return;
        }
        self.busy = true;
        text(w, CHECK, "Checking...");
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(Reply::Checked(manual, install::check_feed()));
        });
    }
    fn reply(&mut self, w: HWND, reply: Reply) -> Result<bool> {
        self.busy = false;
        text(w, CHECK, "Check for updates...");
        match reply {
            Reply::Checked(manual, result) => {
                if !manual && !self.config.automatic_updates {
                    return Ok(false);
                }
                let Some(update) = result? else {
                    if manual {
                        message(w, "MouseBridge is up to date.", MB_ICONINFORMATION);
                    }
                    return Ok(false);
                };
                let prompt = format!(
                    "MouseBridge {} is available. Download, install and restart now?\nUnsaved edits will be lost.",
                    update.version
                );
                if message(w, &prompt, MB_YESNO | MB_DEFBUTTON2 | MB_ICONINFORMATION) == IDYES {
                    self.busy = true;
                    text(w, CHECK, "Downloading...");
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
        while let Ok(s) = self.device.status.try_recv() {
            let selected = self.dpi(slider(w, 131));
            let changed = self.status.values != s.values;
            self.status = s;
            text(w, 101, &self.status.message);
            if changed {
                position(w, 131, self.percent(selected));
                self.labels(w);
            }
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
                        message(w, &e.to_string(), MB_ICONERROR);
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
                        text(w, 103, "Configuration reloaded.");
                    }
                    Err(e) => {
                        log(&format!("Invalid config: {e}"));
                        text(
                            w,
                            103,
                            "Could not load config.json. Keeping previous settings.",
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
        if !self.busy && now >= self.check_at {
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
            EndDialog(w, 0);
        }
    }
    fn menu(&self, w: HWND) {
        unsafe {
            let menu = CreatePopupMenu();
            let mut pt = POINT::default();
            for (id, label) in [
                (OPEN, "Open settings"),
                (
                    PAUSE,
                    if self.paused {
                        "Resume mappings"
                    } else {
                        "Pause mappings"
                    },
                ),
                (DIAGNOSTICS, "Diagnostics"),
                (CHECK, "Check for updates..."),
                (EXIT, "Exit"),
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
            PostMessageW(w, WM_COMMAND, id as usize, 0);
        }
    }
    fn event(&mut self, w: HWND, msg: u32, wp: usize, lp: isize) -> isize {
        match msg {
            WM_INITDIALOG => {
                if let Err(e) = self.init(w) {
                    message(w, &e.to_string(), MB_ICONERROR);
                    self.quit(w)
                }
            }
            WM_TIMER => self.tick(w),
            WM_HSCROLL => self.labels(w),
            WM_SETTINGCHANGE => input::configure(&self.config, self.paused),
            WM_CLOSE => unsafe {
                ShowWindow(w, SW_HIDE);
            },
            WM_COMMAND => match (wp & 65535) as i32 {
                IDOK => {
                    if let Err(e) = self.save(w) {
                        text(w, 103, &format!("Cannot save: {e}"));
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
                    message(w, &diagnose(), MB_ICONINFORMATION);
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
pub fn run(updated: Option<&str>) -> Result<()> {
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
        unsafe {
            ResetEvent(ack.0);
        }
        request.set();
        ensure!(
            ack.wait(5000),
            "MouseBridge is already running but did not respond."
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
    STATE.replace(Some(App::new(request, ack, updated.map(str::to_owned))));
    let result = unsafe {
        DialogBoxParamW(
            GetModuleHandleW(null()),
            100usize as _,
            null_mut(),
            Some(dialog),
            0,
        )
    };
    let error = std::io::Error::last_os_error();
    if let Some(app) = STATE.take() {
        drop(app.hook);
        app.device.stop();
    }
    let _ = fs::remove_file(dir().join("runtime-status.json"));
    if result == -1 {
        return Err(error.into());
    }
    Ok(())
}
