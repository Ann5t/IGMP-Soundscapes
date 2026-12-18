//! Time constants for the pre-mixed rain bed. No per-tick weather polling.
//! With radius ten and full particles, floor(0.225 * 21² * level²)
//! yields its first zero at tick 90 as level falls by 0.01 per tick.
pub const DECAY_TICKS: u64 = 90;
pub const ATTACK_MS: u32 = 850;
/// RMS remaining after the final event, sampled every 200 ms across the eight
/// 26.4 rain recordings. Half-speed playback doubles the time axis.
pub const RELEASE: [f32; 12] = [
    1., 0.9873, 0.9298, 0.8636, 0.7893, 0.7141, 0.6301, 0.5285, 0.4027, 0.2211, 0.0464, 0.,
];
pub fn duration_ms(kind: u8, switching: bool) -> u32 {
    if switching {
        ATTACK_MS
    } else if kind == super::ABOVE {
        4400
    } else {
        2200
    }
}
pub fn gain(t: f32) -> f32 {
    let p = t.clamp(0., 1.) * (RELEASE.len() - 1) as f32;
    let i = (p as usize).min(RELEASE.len() - 2);
    RELEASE[i] + (RELEASE[i + 1] - RELEASE[i]) * (p - i as f32)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_full_particle_cutoff() {
        let attempts = |tick: u64| (0.225 * 441. * (1. - tick as f64 * 0.01).powi(2)) as u32;
        assert_eq!(attempts(DECAY_TICKS - 1), 1);
        assert_eq!(attempts(DECAY_TICKS), 0);
    }
    #[test]
    fn smooth_bounded_endings() {
        assert_eq!(
            duration_ms(super::super::ABOVE, false),
            2 * duration_ms(super::super::RAIN, false)
        );
        assert_eq!(gain(0.), 1.);
        assert_eq!(gain(1.), 0.);
        let mut previous = 1.;
        for i in 1..=4400 {
            let x = gain(i as f32 / 4400.);
            assert!((0.0..=previous).contains(&x) && previous - x < 0.001);
            previous = x;
        }
    }
}
