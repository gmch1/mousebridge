// SPDX-License-Identifier: GPL-3.0-or-later
use crate::language::{tr, Language};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Config {
    pub schema_version: i32,
    pub language: Language,
    pub middle_action: String,
    pub back_action: String,
    pub forward_action: String,
    pub reverse_vertical_scroll: bool,
    pub reverse_horizontal_scroll: bool,
    pub scroll_lines: i32,
    pub dpi: i32,
    pub automatic_updates: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: 1,
            language: Language::System,
            middle_action: String::new(),
            back_action: "ctrl+r".into(),
            forward_action: "ctrl+w".into(),
            reverse_vertical_scroll: false,
            reverse_horizontal_scroll: false,
            scroll_lines: 0,
            dpi: 1000,
            automatic_updates: true,
        }
    }
}

#[derive(Default, Clone, Debug, PartialEq)]
pub enum Action {
    #[default]
    Pass,
    Block,
    Keys(Vec<u16>, u16),
}
impl Action {
    pub fn parse(raw: &str) -> Result<(String, Self)> {
        ensure!(raw.len() <= 128, tr("Shortcut too long", "快捷键过长"));
        let s = raw.trim().to_ascii_lowercase();
        if s.is_empty() {
            return Ok((s, Self::Pass));
        }
        if s == "none" {
            return Ok((s, Self::Block));
        }
        let mut parts = s.split('+');
        let last = parts.next_back().unwrap();
        let key = match last {
            "left" => 37,
            "up" => 38,
            "right" => 39,
            "down" => 40,
            "enter" => 13,
            "tab" => 9,
            "space" => 32,
            "delete" => 46,
            "backspace" => 8,
            "escape" => 27,
            "home" => 36,
            "end" => 35,
            "pageup" => 33,
            "pagedown" => 34,
            "insert" => 45,
            "-" => 189,
            "=" => 187,
            "[" => 219,
            "]" => 221,
            ";" => 186,
            "'" => 222,
            "," => 188,
            "." => 190,
            "/" => 191,
            "\\" => 220,
            _ if last.len() == 1 && last.as_bytes()[0].is_ascii_alphanumeric() => {
                last.as_bytes()[0].to_ascii_uppercase() as u16
            }
            _ if last.starts_with('f') => {
                let n: u16 = last[1..]
                    .parse()
                    .context(tr("Invalid function key", "功能键无效"))?;
                ensure!(
                    (1..=24).contains(&n) && last == format!("f{n}"),
                    tr("Expected f1 to f24", "功能键应为 F1 至 F24")
                );
                111 + n
            }
            _ => bail!(tr("Invalid shortcut key", "快捷键无效，请检查按键名称。")),
        };
        let mut mods = vec![];
        let mut names = vec![];
        for part in parts {
            let (name, vk) = match part {
                "ctrl" | "control" => ("ctrl", 17),
                "shift" => ("shift", 16),
                "alt" | "opt" | "option" => ("alt", 18),
                "meta" | "win" | "cmd" | "command" => ("meta", 91),
                _ => bail!(tr(
                    "Unknown modifier",
                    "无法识别修饰键，请使用 ctrl、shift、alt 或 meta。"
                )),
            };
            ensure!(
                !mods.contains(&vk),
                tr("Duplicate modifier", "修饰键重复。")
            );
            mods.push(vk);
            names.push(name);
        }
        names.push(last);
        Ok((names.join("+"), Self::Keys(mods, key)))
    }
}

impl Config {
    pub fn normalize(&mut self) -> Result<[Action; 3]> {
        ensure!(
            self.schema_version == 1,
            tr(
                "Expected configuration schema 1",
                "需要版本号为 1 的配置文件。"
            )
        );
        self.dpi = self.dpi.clamp(400, 4000);
        self.scroll_lines = self.scroll_lines.clamp(0, 20);
        let mut actions = std::array::from_fn(|_| Action::Pass);
        for (index, s) in [
            &mut self.middle_action,
            &mut self.back_action,
            &mut self.forward_action,
        ]
        .into_iter()
        .enumerate()
        {
            (*s, actions[index]) = Action::parse(s)?;
        }
        Ok(actions)
    }
    pub fn read(path: &Path) -> Result<Self> {
        let mut c: Self = serde_json::from_reader(File::open(path)?)?;
        c.normalize()?;
        Ok(c)
    }
    pub fn load(path: &Path) -> Result<Self> {
        if path.try_exists()? {
            return Self::read(path);
        }
        let mut config = Self::default();
        config.save(path)?;
        Ok(config)
    }
    pub fn save(&mut self, path: &Path) -> Result<()> {
        self.normalize()?;
        atomic(path, self)
    }
    pub fn set(&mut self, k: &str, v: &str) -> Result<()> {
        match k {
            "language" => {
                self.language = match v {
                    "system" => Language::System,
                    "en" => Language::English,
                    "zh-CN" => Language::Chinese,
                    _ => bail!(tr(
                        "Expected system, zh-CN or en",
                        "语言应为 system、zh-CN 或 en"
                    )),
                }
            }
            "middle" => self.middle_action = v.into(),
            "back" => self.back_action = v.into(),
            "forward" => self.forward_action = v.into(),
            "reverse-vertical" => self.reverse_vertical_scroll = v.to_ascii_lowercase().parse()?,
            "reverse-horizontal" => {
                self.reverse_horizontal_scroll = v.to_ascii_lowercase().parse()?
            }
            "automatic-updates" => self.automatic_updates = v.to_ascii_lowercase().parse()?,
            "scroll-lines" => {
                self.scroll_lines = v.parse()?;
                ensure!(
                    (0..=20).contains(&self.scroll_lines),
                    tr("Expected 0-20", "请输入 0 到 20 之间的数值。")
                );
            }
            "dpi" => {
                self.dpi = v.parse()?;
                ensure!(
                    (400..=4000).contains(&self.dpi),
                    tr("Expected 400-4000", "请输入 400 到 4000 之间的数值。")
                );
            }
            _ => bail!(tr("Unknown configuration key", "无法识别配置项。")),
        }
        self.normalize()?;
        Ok(())
    }
}
pub fn dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("MouseBridge")
}
const MAX_LOG_BYTES: u64 = 1024 * 1024;

fn format_utc_timestamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    format!(
        "{year:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

pub fn log(text: &str) {
    let base = dir();
    let path = base.join("MouseBridge.log");
    if fs::metadata(&path).is_ok_and(|m| m.len() >= MAX_LOG_BYTES) {
        let backup = base.join("MouseBridge.log.1");
        let _ = fs::remove_file(&backup);
        let _ = fs::rename(&path, &backup);
    }
    let open = || File::options().append(true).create(true).open(&path);
    let file = open().or_else(|_| {
        let _ = fs::create_dir_all(&base);
        open()
    });
    if let Ok(mut f) = file {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let _ = writeln!(
            f,
            "{} {}",
            format_utc_timestamp(secs),
            text.replace(['\r', '\n'], " ")
        );
    }
}

fn write_atomic(path: &Path, item: &impl Serialize, sync: bool) -> Result<()> {
    fs::create_dir_all(path.parent().context(tr("Invalid path", "路径无效"))?)?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let result = (|| {
        let mut f = File::create(&tmp)?;
        serde_json::to_writer_pretty(&mut f, item)?;
        writeln!(f)?;
        if sync {
            f.sync_all()?;
        }
        drop(f);
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

pub fn atomic(path: &Path, item: &impl Serialize) -> Result<()> {
    write_atomic(path, item, true)
}

pub fn atomic_nosync(path: &Path, item: &impl Serialize) -> Result<()> {
    write_atomic(path, item, false)
}
pub fn scroll(delta: i32, reverse: bool, lines: i32, system: i32) -> i32 {
    let raw = if reverse { -delta } else { delta };
    if delta == 0 || delta % 120 != 0 || lines == 0 {
        return raw;
    }
    let n = (delta.abs() * lines.clamp(1, 20)) as f64 / system.max(1) as f64;
    raw.signum() * (n.round_ties_even() as i32).clamp(1, 32767)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compatibility() {
        let mut c: Config = serde_json::from_str(
            r#"{"schemaVersion":1,"forwardAction":" CMD+w ","dpi":7000,"scrollLines":-10}"#,
        )
        .unwrap();
        c.normalize().unwrap();
        assert_eq!(c.forward_action, "meta+w");
        assert!(c.automatic_updates);
        assert_eq!((c.dpi, c.scroll_lines), (4000, 0));
        for invalid in [r#"{"backAction":null}"#, r#"{"unknown":1}"#] {
            assert!(serde_json::from_str::<Config>(invalid).is_err())
        }
        assert!(c.set("dpi", "200").is_err());
        assert!(c.set("automatic-updates", "FALSE").is_ok());
    }
    #[test]
    fn shortcuts() {
        for s in [
            "ctrl++r",
            "ctrl+control+a",
            "ctrl+f25",
            "shift+",
            "x+y",
            "f01",
        ] {
            assert!(Action::parse(s).is_err(), "{s}")
        }
        for s in [
            "",
            "none",
            "alt+left",
            "ctrl+r",
            "meta+w",
            "ctrl+shift+z",
            "f24",
        ] {
            assert_eq!(Action::parse(s).unwrap().0, s)
        }
    }
    #[test]
    fn wheel() {
        for (delta, rev, lines, system, out) in [
            (30, true, 0, 3, -30),
            (120, false, 4, 3, 160),
            (-120, true, 4, 1, 480),
            (240, true, 4, 3, -320),
            (15, false, 20, 3, 15),
        ] {
            assert_eq!(scroll(delta, rev, lines, system), out)
        }
    }
    #[test]
    fn utc_timestamps_format_cleanly() {
        assert_eq!(format_utc_timestamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc_timestamp(1_709_164_800), "2024-02-29T00:00:00Z");
    }
    #[test]
    fn round_trip() -> Result<()> {
        let path =
            std::env::temp_dir().join(format!("mousebridge-test-{}.json", std::process::id()));
        let mut c = Config::default();
        c.save(&path)?;
        c.back_action = "none".into();
        c.save(&path)?;
        assert_eq!(Config::read(&path)?, c);
        fs::remove_file(path)?;
        Ok(())
    }
}
