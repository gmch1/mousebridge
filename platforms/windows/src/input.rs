// SPDX-License-Identifier: GPL-3.0-or-later
use crate::config::{scroll, Action, Config};
use std::{
    cell::RefCell,
    mem::size_of,
    ptr::null_mut,
    sync::atomic::{AtomicU32, Ordering},
};
use windows_sys::Win32::{
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Input::{KeyboardAndMouse::*, *},
        WindowsAndMessaging::*,
    },
};
const MARK: usize = 0x4D425249;
static FAILURES: AtomicU32 = AtomicU32::new(0);
pub fn failures() -> u32 {
    FAILURES.load(Ordering::Relaxed)
}
#[derive(Default)]
struct Mapping {
    config: Config,
    actions: [Action; 3],
    held: [bool; 3],
    paused: bool,
    system_lines: i32,
}
thread_local! {
    static MAP: RefCell<Mapping> = RefCell::new(Mapping::default());
}
pub fn configure(c: &Config, paused: bool) {
    let mut config = c.clone();
    let actions = config.normalize().unwrap_or_default();
    let mut lines = 1u32;
    unsafe {
        SystemParametersInfoW(
            SPI_GETWHEELSCROLLLINES,
            0,
            (&mut lines as *mut u32).cast(),
            0,
        );
    }
    MAP.with_borrow_mut(|m| {
        m.config = config;
        m.actions = actions;
        m.paused = paused;
        m.system_lines = if (1..100).contains(&lines) {
            lines as i32
        } else {
            1
        };
    });
}
fn keyboard(key: u16, up: bool) -> INPUT {
    let extended = matches!(key, 0x21..=0x2e | 0x5b | 0x5c);
    let flags =
        if up { KEYEVENTF_KEYUP } else { 0 } | if extended { KEYEVENTF_EXTENDEDKEY } else { 0 };
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                dwFlags: flags,
                dwExtraInfo: MARK,
                ..Default::default()
            },
        },
    }
}
fn inject(events: &[INPUT]) -> usize {
    let sent =
        unsafe { SendInput(events.len() as _, events.as_ptr(), size_of::<INPUT>() as _) } as usize;
    if sent != events.len() {
        FAILURES.fetch_add(1, Ordering::Relaxed);
    }
    sent
}
fn shortcut(mods: &[u16], key: u16) {
    let down = |k: u16| unsafe { GetAsyncKeyState(k as i32) < 0 };
    let keys: Vec<_> = mods
        .iter()
        .copied()
        .filter(|k| !(down(*k) || (*k == 91 && down(92))))
        .chain([key])
        .collect();
    let events: Vec<_> = keys
        .iter()
        .map(|k| keyboard(*k, false))
        .chain(keys.iter().rev().map(|k| keyboard(*k, true)))
        .collect();
    let sent = inject(&events);
    let left = sent.min(events.len().saturating_sub(sent));
    if left > 0 {
        inject(&events[events.len() - left..]);
    }
}
impl Mapping {
    fn handle(&mut self, kind: u32, data: u32) -> bool {
        if matches!(kind, WM_MOUSEWHEEL | WM_MOUSEHWHEEL) {
            if self.paused {
                return false;
            }
            let mut source = INPUT_MESSAGE_SOURCE::default();
            if unsafe { GetCurrentInputMessageSource(&mut source) } != 0
                && matches!(source.deviceType, IMDT_TOUCH | IMDT_PEN | IMDT_TOUCHPAD)
            {
                return false;
            }
            let input = (data as i32) >> 16;
            let (reverse, lines, flags) = if kind == WM_MOUSEWHEEL {
                (
                    self.config.reverse_vertical_scroll,
                    self.config.scroll_lines,
                    MOUSEEVENTF_WHEEL,
                )
            } else {
                (self.config.reverse_horizontal_scroll, 0, MOUSEEVENTF_HWHEEL)
            };
            let delta = scroll(input, reverse, lines, self.system_lines);
            if delta == input {
                return false;
            }
            return inject(&[INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        mouseData: delta as u32,
                        dwFlags: flags,
                        dwExtraInfo: MARK,
                        ..Default::default()
                    },
                },
            }]) == 1;
        }
        let index = match kind {
            WM_MBUTTONDOWN | WM_MBUTTONUP => 0,
            WM_XBUTTONDOWN | WM_XBUTTONUP => match data >> 16 {
                1 => 1,
                2 => 2,
                _ => return false,
            },
            _ => return false,
        };
        if matches!(kind, WM_MBUTTONUP | WM_XBUTTONUP) {
            return std::mem::take(&mut self.held[index]);
        }
        if self.held[index] {
            return true;
        }
        if self.paused {
            return false;
        }
        match &self.actions[index] {
            Action::Pass => return false,
            Action::Block => {}
            Action::Keys(mods, key) => shortcut(mods, *key),
        }
        self.held[index] = true;
        true
    }
}
unsafe extern "system" fn callback(code: i32, msg: WPARAM, data: LPARAM) -> LRESULT {
    if code == 0 && data != 0 {
        let m = &*(data as *const MSLLHOOKSTRUCT);
        if m.flags & 3 == 0
            && m.dwExtraInfo != MARK
            && (m.dwExtraInfo & 0xffffff00) != 0xff515700
            && MAP.with(|cell| {
                cell.try_borrow_mut()
                    .is_ok_and(|mut state| state.handle(msg as u32, m.mouseData))
            })
        {
            return 1;
        }
    }
    CallNextHookEx(null_mut(), code, msg, data)
}
pub struct Hook(HHOOK);
impl Hook {
    pub fn install() -> Self {
        Self(unsafe {
            SetWindowsHookExW(
                WH_MOUSE_LL,
                Some(callback),
                GetModuleHandleW(std::ptr::null()),
                0,
            )
        })
    }
    pub fn running(&self) -> bool {
        !self.0.is_null()
    }
}
impl Drop for Hook {
    fn drop(&mut self) {
        if self.running() {
            unsafe {
                UnhookWindowsHookEx(self.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suppressed_button_stays_paired_across_pause() {
        let mut map = Mapping::default();
        map.actions[1] = Action::Block;
        assert!(!map.handle(WM_MBUTTONDOWN, 0));
        assert!(map.handle(WM_XBUTTONDOWN, 1 << 16));
        assert!(!map.handle(WM_XBUTTONUP, 2 << 16));
        map.paused = true;
        assert!(map.handle(WM_XBUTTONUP, 1 << 16));
        assert!(!map.handle(WM_XBUTTONDOWN, 1 << 16));
        assert!(!map.handle(WM_XBUTTONUP, 1 << 16));
    }

    #[test]
    fn extended_key_release_preserves_marker() {
        let event = keyboard(37, true);
        let key = unsafe { event.Anonymous.ki };
        assert_eq!(key.dwFlags, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY);
        assert_eq!(key.dwExtraInfo, MARK);
    }
}
