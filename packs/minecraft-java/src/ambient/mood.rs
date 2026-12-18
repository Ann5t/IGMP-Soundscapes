//! Integrate a site's representative light between events. Five units per
//! dark tick keeps both the sky and block light formulas exact.
const FULL: i64 = 6000 * 5 * 64;
#[derive(Default)]
pub(super) struct Mood {
    tick: u64,
    level: i64,
    rate: i64,
}
pub(super) fn rate(sky: u8, block: u8) -> i64 {
    if sky > 0 {
        -2 * i64::from(sky)
    } else {
        5 * (1 - i64::from(block))
    }
}
impl Mood {
    pub fn advance(&mut self, ms: u64, rate: i64) -> (bool, Option<u64>) {
        let tick = ms / 50;
        let delta = tick.saturating_sub(self.tick) as i64;
        self.tick = tick;
        self.level = (self.level.saturating_add(delta.saturating_mul(self.rate))).max(0);
        self.rate = rate;
        // A late wake never replays missed sounds in a burst or in daylight.
        let full = self.level >= FULL;
        if full {
            self.level = 0;
        }
        if self.rate <= 0 {
            return (false, None);
        }
        let remaining = ((FULL - self.level) as u64).div_ceil(self.rate as u64);
        (full, Some((tick + remaining).saturating_mul(50)))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn light_drains_progress_between_dark_sites() {
        let mut m = Mood::default();
        m.advance(0, rate(0, 0) * 64);
        assert_eq!(m.advance(150000, rate(15, 0) * 64), (false, None));
        // 20 sky ticks remove 120 dark ticks.
        assert_eq!(m.advance(151000, rate(0, 0) * 64), (false, Some(307000)));
        m.advance(151000, rate(0, 1) * 64);
        assert_eq!(m.advance(161000, rate(0, 0) * 64).1, Some(317000));
        m.advance(161000, rate(0, 8) * 64);
        assert_eq!(m.advance(162000, rate(0, 0) * 64).1, Some(325000));
        assert!(m.advance(325000, rate(0, 0) * 64).0);
        assert!(!m.advance(325000, rate(0, 0) * 64).0);
    }
}
