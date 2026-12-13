// SPDX-License-Identifier: GPL-3.0-or-later
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum Language {
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "zh-CN")]
    Chinese,
    #[serde(rename = "en")]
    English,
}

// The UI and the background HID and update workers share the active language.
static CHINESE: AtomicBool = AtomicBool::new(false);

impl Language {
    pub const OPTIONS: [Self; 3] = [Self::System, Self::Chinese, Self::English];

    fn uses_chinese(self, lang_id: u16) -> bool {
        match self {
            // LANGID stores the primary language in the low ten bits.
            Self::System => lang_id & 0x03ff == 0x04,
            Self::Chinese => true,
            Self::English => false,
        }
    }

    pub fn activate(self) {
        #[cfg(windows)]
        let id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        #[cfg(not(windows))]
        let id = 0;
        CHINESE.store(self.uses_chinese(id), Ordering::Relaxed);
    }
}

pub fn chinese() -> bool {
    CHINESE.load(Ordering::Relaxed)
}

pub fn tr(en: &'static str, zh: &'static str) -> &'static str {
    if chinese() {
        zh
    } else {
        en
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_display_language_and_overrides() {
        for id in [0x0804, 0x0404, 0x0c04, 0x1004, 0x1404] {
            assert!(Language::System.uses_chinese(id));
            assert!(!Language::English.uses_chinese(id));
        }
        for id in [0, 0x0409, 0x0411, 0x040c] {
            assert!(!Language::System.uses_chinese(id));
            assert!(Language::Chinese.uses_chinese(id));
        }
    }
    #[test]
    fn persist_language_and_default_when_absent() {
        let mut cfg: crate::Config = serde_json::from_str("{}").unwrap();
        assert_eq!(cfg.language, Language::System);
        for name in ["zh-CN", "en", "system"] {
            cfg.set("language", name).unwrap();
            assert_eq!(serde_json::to_value(&cfg).unwrap()["language"], name);
        }
        assert!(cfg.set("language", "unsupported").is_err());
    }
}
