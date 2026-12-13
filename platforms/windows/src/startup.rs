// SPDX-License-Identifier: GPL-3.0-or-later
//! The current user's Run entry is the only source of truth. Never register
//! from startup, configuration reload, or the update helper.
use crate::{language::tr, win::wide};
use anyhow::{ensure, Result};
use std::{io, mem::size_of_val, os::windows::ffi::OsStrExt, path::Path, ptr::null_mut};
use windows_sys::{
    core::w,
    Win32::{Foundation::*, System::Registry::*},
};

const RUN: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: *const u16 = w!("MouseBridge");
const MAX_COMMAND: usize = 260;

fn command(exe: &Path) -> Vec<u16> {
    let mut value = vec![b'"' as u16];
    value.extend(exe.as_os_str().encode_wide());
    value.extend(wide("\" --startup"));
    value
}

fn check_registry(result: WIN32_ERROR) -> Result<()> {
    if result != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(result as i32).into());
    }
    Ok(())
}

pub fn enabled() -> Result<bool> {
    let mut data = [0u16; MAX_COMMAND + 1];
    let mut bytes = size_of_val(&data) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            RRF_RT_REG_SZ,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(false);
    }
    check_registry(status)?;
    ensure!(
        data[..bytes as usize / 2] == command(&std::env::current_exe()?),
        tr(
            "Another MouseBridge startup entry exists. Remove it before switching folders.",
            "已有其他 MouseBridge 启动项，请先移除旧启动项再更换目录。"
        )
    );
    Ok(true)
}

pub fn set(enable: bool) -> Result<()> {
    // Re-read before changing the entry, including before removing it.
    if enabled()? == enable {
        return Ok(());
    }
    if enable {
        let value = command(&std::env::current_exe()?);
        ensure!(
            value.len() - 1 <= MAX_COMMAND,
            tr(
                "The path is too long for Windows startup. Move the app to a shorter path.",
                "程序路径过长，请将应用移到路径较短的目录再开启自启动。"
            )
        );
        check_registry(unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                REG_SZ,
                value.as_ptr().cast(),
                size_of_val(value.as_slice()) as u32,
            )
        })?;
    } else {
        check_registry(unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME) })?;
    }
    ensure!(
        enabled()? == enable,
        tr(
            "Could not verify the startup entry.",
            "无法确认启动项是否已生效。"
        )
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_the_full_path_and_preserve_unicode() {
        assert_eq!(
            command(Path::new(r"C:\Apps 免安装\MouseBridge.exe")),
            wide("\"C:\\Apps 免安装\\MouseBridge.exe\" --startup")
        );
    }
}
