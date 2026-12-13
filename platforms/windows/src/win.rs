// SPDX-License-Identifier: GPL-3.0-or-later
use anyhow::Result;
use std::{ffi::OsStr, io, os::windows::ffi::OsStrExt};
use windows_sys::Win32::{Foundation::*, System::Threading::*};
pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}
pub fn check(ok: i32) -> Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error().into())
    } else {
        Ok(())
    }
}
pub struct Handle(pub HANDLE);
impl Handle {
    pub fn new(h: HANDLE) -> Result<Self> {
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error().into());
        }
        Ok(Self(h))
    }
    pub fn event(name: &str) -> Result<Self> {
        Self::new(unsafe { CreateEventW(std::ptr::null(), 0, 0, wide(name).as_ptr()) })
    }
    pub fn wait(&self, ms: u32) -> bool {
        unsafe { WaitForSingleObject(self.0, ms) == WAIT_OBJECT_0 }
    }
    pub fn set(&self) {
        unsafe {
            SetEvent(self.0);
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
