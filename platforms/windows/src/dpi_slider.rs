// SPDX-License-Identifier: GPL-3.0-or-later
use crate::protocol;

pub struct DpiSlider<'a>(pub &'a [i32]);

impl DpiSlider<'_> {
    // The slider is a lossy view. Preserve the exact target until the
    // user moves away from its displayed position.
    pub fn target(&self, configured: i32, percent: i32) -> i32 {
        if percent == self.percent(configured) {
            configured
        } else {
            self.dpi(percent)
        }
    }

    fn dpi(&self, percent: i32) -> i32 {
        let percent = percent.clamp(0, 100);
        let values = self.0;
        if values.is_empty() {
            return 400 + ((percent * 36 + 50) / 100) * 100;
        }
        values[((values.len() - 1) * (percent as usize) + 50) / 100]
    }
    pub fn percent(&self, dpi: i32) -> i32 {
        let values = self.0;
        if values.is_empty() {
            return ((dpi - 400) * 100 + 1800) / 3600;
        }
        let selected = protocol::nearest(values, dpi);
        let n = values.len().saturating_sub(1).max(1);
        ((100 * values.iter().position(|d| *d == selected).unwrap_or(0) + n / 2) / n) as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untouched_target_survives_connection_changes_and_save() {
        let offline = DpiSlider(&[]);
        let online = DpiSlider(&[1000, 1250, 1500]);
        assert_eq!(offline.dpi(24), 1300);
        let target = offline.target(1250, 24);
        assert_eq!(target, 1250);
        assert_eq!(online.percent(target), 50);
        assert_eq!(online.target(1234, 50), 1234);
        assert_eq!(online.target(1234, 100), 1500);
        assert_eq!(offline.target(1250, 0), 400);
    }
}
