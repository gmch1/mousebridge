// SPDX-License-Identifier: GPL-3.0-or-later
#![cfg_attr(windows, windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]
mod config;
mod dpi_slider;
#[cfg(windows)]
mod hid;
#[cfg(windows)]
mod input;
#[cfg(windows)]
mod install;
mod language;
mod protocol;
#[cfg(windows)]
mod startup;
#[cfg(windows)]
mod ui;
mod update;
#[cfg(windows)]
mod win;
use anyhow::{ensure, Result};
use config::{Action, Config};
use update::VERSION;

fn self_test() -> Result<()> {
    let c = Config::default();
    ensure!(
        serde_json::from_slice::<Config>(&serde_json::to_vec(&c)?)? == c,
        "Config round trip"
    );
    ensure!(
        Action::parse("cmd+w")?.0 == "meta+w" && Action::parse("ctrl++x").is_err(),
        "Shortcut parsing"
    );
    ensure!(
        config::scroll(240, true, 4, 3) == -320 && config::scroll(30, false, 20, 3) == 30,
        "Scroll transform"
    );
    ensure!(
        protocol::decode(&[1, 144, 224, 100, 15, 160, 0, 0]).len() == 37,
        "DPI range"
    );
    ensure!(
        protocol::response(&protocol::request(7, 3, &[0, 3, 232], 20), 7, 3)?.is_some(),
        "HID++ response"
    );
    ensure!(
        update::Update::parse(b"{}", update::PUBLIC_KEY).is_err(),
        "Invalid feed accepted"
    );
    println!(
        "PASS MouseBridge {VERSION} configuration, shortcuts, scrolling, HID++ and update checks"
    );
    Ok(())
}
const HELP: &str = "MouseBridge config path|get
MouseBridge config set middle|back|forward <shortcut|none>
MouseBridge config set reverse-vertical|reverse-horizontal|automatic-updates <true|false>
MouseBridge config set scroll-lines <0-20>
MouseBridge config set language system|zh-CN|en
MouseBridge config set dpi <400-4000>
MouseBridge diagnose
MouseBridge --self-test
MouseBridge --version";
fn run(args: &[&str]) -> Result<i32> {
    let path = config::dir().join("config.json");
    match args {
        #[cfg(windows)]
        [] => ui::run(ui::Launch::Manual)?,
        #[cfg(windows)]
        ["--startup"] => ui::run(ui::Launch::SignIn)?,
        #[cfg(windows)]
        ["--updated", id] => ui::run(ui::Launch::Updated(id))?,
        #[cfg(windows)]
        ["--apply-update", id, pid] => install::apply(id, pid.parse()?)?,
        #[cfg(windows)]
        ["diagnose"] => println!("{}", ui::diagnose(false)),
        ["config", "path"] => println!("{}", path.display()),
        ["config", "get"] => println!("{}", serde_json::to_string_pretty(&Config::load(&path)?)?),
        ["config", "set", key, value] => {
            let mut c = Config::load(&path)?;
            if let Err(e) = c.set(key, value) {
                eprintln!("{e}");
                return Ok(2);
            }
            c.save(&path)?;
            println!("ok");
        }
        ["--self-test"] => self_test()?,
        ["--self-test", version] => {
            ensure!(*version == VERSION, "Version mismatch");
            self_test()?;
        }
        ["--version"] => println!("{VERSION}-preview"),
        ["--help" | "help" | "-h"] => println!("{HELP}"),
        _ => {
            eprintln!("{HELP}");
            return Ok(2);
        }
    }
    Ok(0)
}
fn main() {
    let owned: Vec<_> = std::env::args_os()
        .skip(1)
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    let args: Vec<_> = owned.iter().map(String::as_str).collect();
    #[cfg(windows)]
    let gui = matches!(
        args.first(),
        None | Some(&"--startup" | &"--updated" | &"--apply-update")
    );
    #[cfg(windows)]
    if !gui {
        unsafe {
            use windows_sys::Win32::System::Console::*;
            if GetStdHandle(STD_OUTPUT_HANDLE).is_null() {
                AttachConsole(ATTACH_PARENT_PROCESS);
            }
        }
    }
    #[cfg(windows)]
    {
        // Use the saved preference for startup errors and the detached updater too.
        Config::read(&config::dir().join("config.json"))
            .map(|c| c.language)
            .unwrap_or_default()
            .activate();
    }
    let code = run(&args).unwrap_or_else(|e| {
        #[cfg(windows)]
        if gui {
            config::log(&format!("Startup failed: {e:#}"));
            ui::message(
                std::ptr::null_mut(),
                &format!(
                    "{}\n{e:#}\n\n{}",
                    if matches!(args.first(), Some(&"--apply-update")) {
                        language::tr("Could not install the update.", "无法安装更新。")
                    } else {
                        language::tr("MouseBridge could not start.", "无法启动 MouseBridge。")
                    },
                    config::dir().join("MouseBridge.log").display()
                ),
                windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR,
            );
        }
        eprintln!("MouseBridge: {e:#}");
        1
    });
    std::process::exit(code);
}
