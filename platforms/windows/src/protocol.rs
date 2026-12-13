// SPDX-License-Identifier: GPL-3.0-or-later
// Adjustable DPI range encoding follows Solaar. See THIRD_PARTY_NOTICES.md.
use crate::language::tr;
use anyhow::{bail, ensure, Result};
pub const SOFTWARE: u8 = 10;
pub fn request(feature: u8, function: u8, params: &[u8], size: usize) -> Vec<u8> {
    let mut frame = vec![0; size];
    frame[..4].copy_from_slice(&[0x11, 0xff, feature, function << 4 | SOFTWARE]);
    frame[4..4 + params.len()].copy_from_slice(params);
    frame
}
pub fn response(frame: &[u8], feature: u8, function: u8) -> Result<Option<&[u8]>> {
    if frame.len() < 7 || !matches!(frame[0], 0x10 | 0x11) || frame[1] != 0xff {
        return Ok(None);
    }
    let code = function << 4 | SOFTWARE;
    if frame[2..5] == [0xff, feature, code] {
        bail!("HID++ {} {:02x}", tr("error", "错误"), frame[5]);
    }
    if frame[2..4] != [feature, code] {
        return Ok(None);
    }
    let length = if frame[0] == 0x10 { 7 } else { 20 };
    ensure!(
        frame.len() >= length,
        tr("Incomplete HID++ reply", "HID++ 响应不完整")
    );
    Ok(Some(&frame[4..length]))
}
pub fn decode(bytes: &[u8]) -> Vec<i32> {
    let mut values = vec![];
    let mut entries = bytes
        .chunks_exact(2)
        .map(|b| i32::from(u16::from_be_bytes([b[0], b[1]])));
    while let Some(v) = entries.next() {
        if v == 0 {
            break;
        }
        if v & 0xe000 == 0xe000 {
            let step = v & 0x1fff;
            let (Some(&start), Some(end)) = (values.last(), entries.next()) else {
                break;
            };
            if step == 0 || end <= start || end > 10000 {
                break;
            }
            values.extend(((start + step)..=end).step_by(step as usize))
        } else {
            values.push(v)
        }
    }
    values.retain(|v| (400..=4000).contains(v));
    values.sort_unstable();
    values.dedup();
    values
}
pub fn pages(mut get: impl FnMut(u8) -> Result<Vec<u8>>) -> Result<Vec<i32>> {
    let mut bytes = vec![];
    for page in 0..16 {
        let p = get(page)?;
        ensure!(
            p.len() >= 3 && p[0] == 0,
            tr("Invalid DPI page", "DPI 档位数据无效")
        );
        for pair in p[1..].chunks_exact(2) {
            if pair == [0, 0] {
                return Ok(decode(&bytes));
            }
            bytes.extend_from_slice(pair);
        }
    }
    bail!(tr("Unterminated DPI list", "DPI 档位列表不完整"))
}
pub fn dpi(reply: &[u8]) -> Result<i32> {
    ensure!(
        reply.len() >= 3 && reply[0] == 0,
        tr("Invalid DPI reply", "DPI 响应无效")
    );
    let mut current = u16::from_be_bytes([reply[1], reply[2]]);
    if current == 0 && reply.len() >= 5 {
        current = u16::from_be_bytes([reply[3], reply[4]]);
    }
    ensure!(
        (400..=4000).contains(&current),
        tr("Invalid device DPI", "设备返回的 DPI 值无效")
    );
    Ok(i32::from(current))
}
pub fn nearest(values: &[i32], desired: i32) -> i32 {
    values
        .iter()
        .copied()
        .min_by_key(|v| ((v - desired).abs(), *v))
        .unwrap_or(desired)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_vectors() {
        let data: serde_json::Value = serde_json::from_str(include_str!(
            "../../../shared/hidpp-test-vectors/adjustable-dpi.json"
        ))
        .unwrap();
        for v in data["vectors"].as_array().unwrap() {
            let bytes: Vec<u8> = serde_json::from_value(v["bytes"].clone()).unwrap();
            assert_eq!(serde_json::json!(decode(&bytes)), v["expected"])
        }
    }
    #[test]
    fn paged() {
        let list = pages(|i| {
            Ok(if i == 0 {
                vec![0, 1, 144, 0xe0, 100, 0x22]
            } else {
                vec![0, 15, 160, 0, 0]
            })
        })
        .unwrap();
        assert_eq!(list.len(), 37);
        assert_eq!(nearest(&list, 1050), 1000);
        assert!(pages(|_| Ok(vec![0, 1, 144])).is_err());
    }
    #[test]
    fn replies() {
        let mut f = request(7, 2, &[0, 3, 232], 20);
        assert_eq!(dpi(response(&f, 7, 2).unwrap().unwrap()).unwrap(), 1000);
        assert!(response(&f, 7, 3).unwrap().is_none());
        f[1] = 1;
        assert!(response(&f, 7, 2).unwrap().is_none());
        assert!(response(&[0x11, 255, 255, 7, 0x2a, 2, 0], 7, 2).is_err());
        assert_eq!(dpi(&[0, 0, 0, 3, 32]).unwrap(), 800);
    }
}
