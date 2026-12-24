// SPDX-License-Identifier: GPL-3.0-or-later
use crate::language::tr;
use crate::{config::log, protocol::*, win::*};
use anyhow::{bail, ensure, Result};
use std::{
    io,
    mem::size_of,
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Devices::{DeviceAndDriverInstallation::*, HumanInterfaceDevice::*},
    Foundation::*,
    Storage::FileSystem::*,
    System::IO::*,
};

static LOGGED_UNAVAILABLE: AtomicBool = AtomicBool::new(false);

#[derive(Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Status {
    pub connected: bool,
    pub values: Vec<i32>,
    pub current: Option<i32>,
    pub fallback: bool,
    pub input: u16,
    pub output: u16,
    pub requested: Option<i32>,
    pub error: Option<String>,
}
impl Status {
    pub fn label(&self) -> String {
        if let Some(error) = &self.error {
            return format!("M750 L: {error}");
        }
        let Some(actual) = self.current else {
            return tr("M750 L not connected", "M750 L 未连接").into();
        };
        if let Some(desired) = self.requested.filter(|v| *v != actual) {
            return if crate::language::chinese() {
                format!("目标值 {desired} DPI，设备返回 {actual} DPI")
            } else {
                format!("Requested {desired} DPI, device returned {actual} DPI")
            };
        }
        let source = if self.fallback {
            tr(" (fallback range)", "（备用范围）")
        } else {
            ""
        };
        format!(
            "M750 L {}  |  {actual} DPI{source}",
            tr("connected", "已连接")
        )
    }
}
struct Device {
    file: Handle,
    caps: HIDP_CAPS,
}
fn open(path: *const u16, access: u32) -> Result<Handle> {
    Handle::new(unsafe {
        CreateFileW(
            path,
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            null_mut(),
        )
    })
}
fn devices() -> Result<Vec<Device>> {
    let mut result = vec![];
    unsafe {
        let mut guid = std::mem::zeroed();
        HidD_GetHidGuid(&mut guid);
        let mut n = 0;
        ensure!(
            CM_Get_Device_Interface_List_SizeW(&mut n, &guid, null(), 0) == CR_SUCCESS,
            tr("Cannot enumerate HID devices", "无法枚举 HID 设备")
        );
        let mut buf = vec![0; n as usize];
        ensure!(
            CM_Get_Device_Interface_ListW(&guid, null(), buf.as_mut_ptr(), n, 0) == CR_SUCCESS,
            tr("HID devices changed", "HID 设备列表已变化")
        );
        // Each entry in the original MULTI_SZ is NUL-terminated.
        for path in buf.split(|x| *x == 0).take_while(|p| !p.is_empty()) {
            let Ok(info) = open(path.as_ptr(), 0) else {
                continue;
            };
            let mut attr = HIDD_ATTRIBUTES {
                Size: size_of::<HIDD_ATTRIBUTES>() as _,
                ..Default::default()
            };
            if !HidD_GetAttributes(info.0, &mut attr)
                || attr.VendorID != 0x046d
                || attr.ProductID != 0xb02c
            {
                continue;
            }
            let Ok(file) = open(path.as_ptr(), GENERIC_READ | GENERIC_WRITE) else {
                if !LOGGED_UNAVAILABLE.swap(true, Ordering::Relaxed) {
                    log("M750 L interface unavailable for read/write");
                }
                continue;
            };
            let mut data = 0;
            if !HidD_GetPreparsedData(file.0, &mut data) {
                continue;
            }
            let mut caps = HIDP_CAPS::default();
            let ok = HidP_GetCaps(data, &mut caps) == HIDP_STATUS_SUCCESS;
            HidD_FreePreparsedData(data);
            if ok && caps.InputReportByteLength >= 7 && caps.OutputReportByteLength >= 20 {
                result.push(Device { file, caps })
            }
        }
    }
    if !result.is_empty() {
        LOGGED_UNAVAILABLE.store(false, Ordering::Relaxed);
    }
    Ok(result)
}
pub fn accessible() -> usize {
    devices().map_or(0, |d| d.len())
}
impl Device {
    // The worker has at most one in-flight operation. Drain canceled I/O before
    // releasing the stack OVERLAPPED and the buffer owned by the caller.
    fn io(&self, buf: &mut [u8], write: bool, deadline: Instant) -> Result<usize> {
        let h = self.file.0;
        let mut ov = OVERLAPPED::default();
        let mut count = 0;
        unsafe {
            let started = if write {
                WriteFile(h, buf.as_ptr(), buf.len() as _, null_mut(), &mut ov)
            } else {
                ReadFile(h, buf.as_mut_ptr(), buf.len() as _, null_mut(), &mut ov)
            };
            if started == 0 && GetLastError() != ERROR_IO_PENDING {
                return Err(io::Error::last_os_error().into());
            }
            let ms = deadline
                .saturating_duration_since(Instant::now())
                .as_millis() as u32;
            if GetOverlappedResultEx(h, &ov, &mut count, ms, 0) == 0 {
                let e = io::Error::last_os_error();
                CancelIoEx(h, &ov);
                GetOverlappedResult(h, &ov, &mut count, 1);
                return Err(e.into());
            }
        }
        ensure!(
            count > 0 && (!write || count as usize == buf.len()),
            tr("Incomplete HID transfer", "HID 数据传输不完整")
        );
        Ok(count as usize)
    }
    fn query(&self, feature: u8, func: u8, args: &[u8]) -> Result<Vec<u8>> {
        let deadline = Instant::now() + Duration::from_millis(1800);
        let mut buf = request(
            feature,
            func,
            args,
            self.caps.OutputReportByteLength as usize,
        );
        self.io(&mut buf, true, deadline)?;
        buf.resize(self.caps.InputReportByteLength as usize, 0);
        while Instant::now() < deadline {
            let n = self.io(&mut buf, false, deadline)?;
            if let Some(reply) = response(&buf[..n], feature, func)? {
                return Ok(reply.to_vec());
            }
        }
        bail!(tr("HID++ timeout", "HID++ 请求超时"))
    }
    fn read(&self, f: u8) -> Result<i32> {
        dpi(&self.query(f, 2, &[0])?)
    }
    fn apply(&self, f: u8, new: i32) -> Result<i32> {
        self.query(f, 3, &[0, (new >> 8) as u8, new as u8])?;
        self.read(f)
    }
    fn run(&self, target: &mut i32, rx: &Receiver<Option<i32>>, tx: &Sender<Status>) -> Result<()> {
        let feature = self.query(0, 0, &[0x22, 1, 0])?[0];
        ensure!(
            feature != 0,
            tr("No adjustable DPI feature", "设备不支持 DPI 调节")
        );
        let mut values = pages(|page| self.query(feature, 1, &[0, 0, page])).unwrap_or_default();
        let fallback = values.is_empty();
        if fallback {
            values = (400..=4000).step_by(100).collect()
        }
        let original = self.read(feature)?;
        let mut status = Status {
            connected: true,
            current: Some(original),
            values,
            fallback,
            input: self.caps.InputReportByteLength,
            output: self.caps.OutputReportByteLength,
            ..Default::default()
        };
        // One owner serializes discovery, changes and restoration. Restore
        // even after a failed readback if the interface is still responsive.
        let mut changed = false;
        let result = (|| -> Result<()> {
            loop {
                while let Ok(request) = rx.try_recv() {
                    let Some(latest) = request else { return Ok(()) };
                    *target = latest;
                }
                let desired = nearest(&status.values, *target);
                if status.current != Some(desired) {
                    changed = true;
                    status.current = Some(self.apply(feature, desired)?);
                }
                status.requested = Some(desired);
                let _ = tx.send(status.clone());
                loop {
                    match rx.recv_timeout(Duration::from_secs(15)) {
                        Ok(Some(v)) => {
                            *target = v;
                            break;
                        }
                        Err(RecvTimeoutError::Timeout) => {
                            let actual = self.read(feature)?;
                            if status.current != Some(actual) {
                                status.current = Some(actual);
                                status.requested = None;
                                let _ = tx.send(status.clone());
                            }
                        }
                        _ => return Ok(()),
                    }
                }
            }
        })();
        if changed {
            let ok = self.apply(feature, original).ok() == Some(original);
            log(&format!("Restore original DPI verified={ok}"));
        }
        result
    }
}
pub struct Worker {
    pub status: Receiver<Status>,
    send: Sender<Option<i32>>,
    done: Receiver<()>,
}
impl Worker {
    pub fn start(mut target: i32) -> Self {
        let (send, rx) = mpsc::channel();
        let (tx, status) = mpsc::channel();
        let (end, done) = mpsc::channel();
        thread::spawn(move || {
            let mut last_disconnected: Option<Option<String>> = None;
            'outer: loop {
                let mut error = None;
                let mut ran_device = false;
                match devices() {
                    Ok(list) => {
                        for dev in list {
                            ran_device = true;
                            match dev.run(&mut target, &rx, &tx) {
                                Ok(()) => break 'outer,
                                Err(e) => error = Some(e.to_string()),
                            }
                        }
                    }
                    Err(e) => error = Some(e.to_string()),
                }
                if ran_device || last_disconnected.as_ref() != Some(&error) {
                    last_disconnected = Some(error.clone());
                    let _ = tx.send(Status {
                        error,
                        ..Default::default()
                    });
                }
                match rx.recv_timeout(Duration::from_secs(5)) {
                    Ok(Some(v)) => target = v,
                    Err(RecvTimeoutError::Timeout) => {}
                    _ => break,
                }
            }
            let _ = end.send(());
        });
        Self { status, send, done }
    }
    pub fn set(&self, dpi: i32) {
        let _ = self.send.send(Some(dpi));
    }
    pub fn stop(&self) {
        let _ = self.send.send(None);
        let _ = self.done.recv_timeout(Duration::from_secs(4));
    }
}
