// SPDX-License-Identifier: GPL-3.0-or-later
use crate::language::tr;
use crate::{
    config::{dir, log},
    update::{due, Update, LIMIT, PUBLIC_KEY},
    win::*,
};
use anyhow::{bail, ensure, Context, Result};
use std::{
    ffi::c_void,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::Command,
    ptr::{null, null_mut},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::*, Networking::WinHttp::*, Storage::FileSystem::ReplaceFileW, System::Threading::*,
};

const HOST: &str = "github.com";
const PORT: u16 = 443;
const DOWNLOADS: &str = "/gmch1/mousebridge-releases/releases/download";

struct Internet(*mut c_void);
impl Internet {
    fn new(h: *mut c_void) -> Result<Self> {
        if h.is_null() {
            Err(io::Error::last_os_error().into())
        } else {
            Ok(Self(h))
        }
    }
}
impl Drop for Internet {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn fetch(path: &str, limit: usize) -> Result<Vec<u8>> {
    unsafe {
        let session = Internet::new(WinHttpOpen(
            wide("MouseBridge").as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        check(WinHttpSetTimeouts(session.0, 10000, 10000, 20000, 30000))?;
        let conn = Internet::new(WinHttpConnect(session.0, wide(HOST).as_ptr(), PORT, 0))?;
        let request = Internet::new(WinHttpOpenRequest(
            conn.0,
            wide("GET").as_ptr(),
            wide(format!("{DOWNLOADS}/{path}")).as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        check(WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0))?;
        check(WinHttpReceiveResponse(request.0, null_mut()))?;
        let mut code = 0u32;
        let mut n = 4;
        check(WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut code as *mut u32).cast(),
            &mut n,
            null_mut(),
        ))?;
        ensure!(
            code == 200,
            "{} HTTP {code}",
            tr("GitHub returned", "GitHub 返回")
        );
        let mut out = Vec::new();
        let mut buf = [0u8; 32768];
        let start = Instant::now();
        loop {
            ensure!(
                start.elapsed().as_secs() < 180,
                tr("Download timed out", "下载超时")
            );
            check(WinHttpReadData(
                request.0,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                &mut n,
            ))?;
            if n == 0 {
                break;
            }
            ensure!(
                out.len() + n as usize <= limit,
                tr("Oversized download", "下载文件过大")
            );
            out.extend_from_slice(&buf[..n as usize]);
        }
        Ok(out)
    }
}
fn last_check() -> PathBuf {
    dir().join("last-update-check")
}
pub fn scheduled() -> bool {
    due(
        SystemTime::now(),
        fs::metadata(last_check()).and_then(|m| m.modified()).ok(),
    )
}
pub fn check_feed() -> Result<Option<Update>> {
    fs::create_dir_all(dir())?;
    fs::write(last_check(), b"checked")?;
    let item = Update::parse(&fetch("windows-appcast/windows.json", 16384)?, PUBLIC_KEY)?;
    Ok(item.newer()?.then_some(item))
}
pub fn download(item: &Update) -> Result<Vec<u8>> {
    let data = fetch(
        &format!("windows-v{}/{}.zip", item.version, item.name()),
        LIMIT,
    )?;
    item.verify(&data)?;
    Ok(data)
}

fn root() -> Result<PathBuf> {
    Ok(std::env::current_exe()?
        .parent()
        .context(tr("No installation directory", "找不到安装目录"))?
        .to_owned())
}
fn valid(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}
fn path(base: &Path, id: &str, suffix: &str) -> PathBuf {
    base.join(format!("MouseBridge-update-{id}.exe{suffix}"))
}
fn ready(id: &str) -> String {
    format!(r"Local\MouseBridge.Ready.{id}")
}
fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut f = File::options().create_new(true).write(true).open(path)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}
fn cleanup(base: &Path, id: &str) {
    for suffix in [".zip", ".json", ".new.exe", ""] {
        let _ = fs::remove_file(path(base, id, suffix));
    }
}
pub fn notify_ready(id: &str) -> Result<()> {
    ensure!(valid(id), tr("Invalid update identifier", "更新标识无效"));
    Handle::event(&ready(id))?.set();
    let base = root()?;
    let id = id.to_owned();
    thread::spawn(move || {
        for _ in 0..20 {
            thread::sleep(Duration::from_millis(500));
            cleanup(&base, &id);
            if !path(&base, &id, "").exists() {
                break;
            }
        }
    });
    Ok(())
}
pub fn stage(item: &Update, bytes: &[u8]) -> Result<()> {
    let base = root()?;
    let app = base.join("MouseBridge.exe");
    ensure!(
        std::env::current_exe()? == app,
        tr(
            "Keep the executable named MouseBridge.exe",
            "请保留程序文件名 MouseBridge.exe"
        )
    );
    let id = format!(
        "{:032x}",
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    );
    let helper = path(&base, &id, "");
    let result = (|| {
        write(&helper, &fs::read(app)?)?;
        write(&path(&base, &id, ".json"), &serde_json::to_vec(item)?)?;
        write(&path(&base, &id, ".zip"), bytes)?;
        Command::new(&helper)
            .args(["--apply-update", &id, &std::process::id().to_string()])
            .spawn()?;
        Ok(())
    })();
    if result.is_err() {
        cleanup(&base, &id)
    }
    result
}
fn read_small(p: PathBuf, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = vec![];
    File::open(p)?.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= limit,
        tr("File too large", "文件过大")
    );
    Ok(bytes)
}
fn replace(target: &Path, source: &Path, backup: Option<&Path>) -> Result<()> {
    let backup = backup.map(wide);
    unsafe {
        check(ReplaceFileW(
            wide(target).as_ptr(),
            wide(source).as_ptr(),
            backup.as_ref().map_or(null(), |b| b.as_ptr()),
            0,
            null_mut(),
            null_mut(),
        ))
    }
}
fn swap(base: &Path, app: &Path, id: &str) -> Result<()> {
    let item = Update::parse(&read_small(path(base, id, ".json"), 16384)?, PUBLIC_KEY)?;
    ensure!(
        item.newer()?,
        tr("Refusing downgrade", "更新版本必须高于当前版本")
    );
    let exe = item.extract(&read_small(path(base, id, ".zip"), LIMIT as u64)?)?;
    let new = path(base, id, ".new.exe");
    let backup = path(base, id, ".bak");
    write(&new, &exe)?;
    let mut test = Command::new(&new)
        .args(["--self-test", &item.version])
        .spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = test.try_wait()? {
            ensure!(
                status.success(),
                tr("New program failed self-test", "新版程序未通过自检")
            );
            break;
        }
        if start.elapsed().as_secs() >= 30 {
            test.kill()?;
            test.wait()?;
            bail!(tr("Self-test timed out", "自检超时"))
        }
        thread::sleep(Duration::from_millis(100))
    }
    let event = Handle::event(&ready(id))?;
    replace(app, &new, Some(&backup))?;
    let launch = (|| -> Result<()> {
        let mut child = Command::new(app).args(["--updated", id]).spawn()?;
        for _ in 0..150 {
            if event.wait(100) {
                return Ok(());
            }
            ensure!(
                child.try_wait()?.is_none(),
                tr(
                    "New program exited before startup",
                    "新版程序在启动完成前退出"
                )
            );
        }
        child.kill()?;
        child.wait()?;
        bail!(tr(
            "Updated program did not initialize",
            "新版程序未能完成初始化"
        ))
    })();
    if let Err(e) = launch {
        replace(app, &backup, None)?;
        return Err(e);
    }
    let _ = fs::remove_file(backup);
    Ok(())
}
pub fn apply(id: &str, pid: u32) -> Result<()> {
    let base = root()?;
    ensure!(
        valid(id) && std::env::current_exe()? == path(&base, id, "") && pid != 0,
        tr("Invalid updater invocation", "更新程序启动参数无效")
    );
    match Handle::new(unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) }) {
        Ok(parent) => ensure!(
            parent.wait(15000),
            tr("MouseBridge is still running", "MouseBridge 仍在运行")
        ),
        Err(e)
            if e.downcast_ref::<io::Error>().and_then(|v| v.raw_os_error())
                == Some(ERROR_INVALID_PARAMETER as i32) => {}
        Err(e) => return Err(e),
    }
    let app = base.join("MouseBridge.exe");
    if let Err(e) = swap(&base, &app, id) {
        log(&format!("Update failed: {e}"));
        let _ = Command::new(app).args(["--updated", id]).spawn();
        return Err(e);
    }
    Ok(())
}
