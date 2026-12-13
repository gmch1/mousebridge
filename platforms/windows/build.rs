// SPDX-License-Identifier: GPL-3.0-or-later
#[cfg(not(windows))]
fn main() {}
#[cfg(windows)]
fn main() {
    use std::{fs, path::PathBuf};
    let root = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    for file in ["resources.rc", "app.manifest"] {
        println!("cargo:rerun-if-changed={file}");
    }
    let version = env!("CARGO_PKG_VERSION").to_owned() + ".0";
    let rc = fs::read_to_string("resources.rc")
        .unwrap()
        .replace("@VERSION@", &version)
        .replace("@NUMERIC@", &version.replace('.', ","));
    fs::copy("app.manifest", root.join("app.manifest")).unwrap();
    fs::write(root.join("mouse.ico"), icon()).unwrap();
    let resource = root.join("mousebridge.rc");
    fs::write(&resource, rc).unwrap();
    embed_resource::compile(
        &resource,
        embed_resource::ParamsMacrosAndIncludeDirs(&[] as &[&str], &[root.to_str().unwrap()]),
    )
    .manifest_required()
    .unwrap();
    println!("cargo:rustc-link-arg-bins=/MANIFEST:NO");
}

// A 32-bit ICO, bottom-up BGRA followed by the 1-bit transparency mask.
#[cfg(windows)]
fn icon() -> Vec<u8> {
    let mut ico = vec![0, 0, 1, 0, 1, 0, 32, 32, 0, 0, 1, 0, 32, 0];
    for v in [4264u32, 22, 40, 32, 64, 0x200001, 0, 4096, 0, 0, 0, 0] {
        ico.extend(v.to_le_bytes());
    }
    let mut mask = [0u8; 128];
    for y in 0i32..32 {
        for x in 0i32..32 {
            let dx = 2 * x - 31;
            let dy = 31 - 2 * y;
            let pixel = if dx * dx + dy * dy > 975 {
                mask[(y * 4 + x / 8) as usize] |= 128 >> (x % 8);
                [0, 0, 0, 0]
            } else if dx * dx + (dy.abs() - 8).max(0).pow(2) <= 256
                && !(dx.abs() <= 3 && (-16..=0).contains(&dy))
            {
                [255, 255, 255, 255]
            } else {
                [190, 98, 0, 255]
            };
            ico.extend(pixel);
        }
    }
    ico.extend(mask);
    ico
}
