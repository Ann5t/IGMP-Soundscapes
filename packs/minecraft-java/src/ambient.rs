//! Weather, changing light, travel and listener-relative sources.
use crate::local::{self, Neighbourhood};
pub use crate::local::{COUNT, LAST};
mod mood;
pub mod rain;
pub(crate) mod travel;
pub const RATE: u32 = 24000;
pub const RAIN: u8 = 12;
pub const ABOVE: u8 = 13;
pub const WATER: u8 = 14;
pub const THUNDER: u8 = 15;
pub const CAVE: u8 = 16;

#[derive(Clone, Copy)]
pub struct Place {
    pub group: u8,
    pub scene: u8,
    pub site: u64,
    pub rain: bool,
    pub storm: bool,
    pub camp: bool,
    pub sheltered: bool,
    pub elapsed: u64,
    pub until: u64,
}
#[derive(Default)]
pub struct Planner {
    due: [Option<u64>; 2],
    mood: mood::Mood,
    travel: travel::Travel,
}
pub struct Frame {
    pub(crate) motion: [Option<local::Motion>; COUNT],
    pub(crate) remaining: f32,
    pub rain: u8,
    pub shots: u16,
    pub gains: [[f32; 2]; COUNT],
    pub wait: u64,
}
// Number of independent trials until first success (inclusive).
pub(crate) fn trials(probability: f64) -> u64 {
    ((-fastrand::f64()).ln_1p() / (-probability).ln_1p()).floor() as u64 + 1
}
impl Planner {
    pub(crate) fn advance(&mut self, target: Place, enabled: bool) -> (Place, Option<Frame>) {
        if target.scene == 1 {
            *self = Self::default();
            return (target, None);
        }
        let p = self.travel.locate(target, enabled);
        if !enabled {
            self.mood = mood::Mood::default();
            self.due = [None; 2];
            return (p, None);
        }
        let wet = matches!(p.scene, 0 | 2 | 4..=7);
        let roof = p.sheltered || fastrand::Rng::with_seed(p.site).u8(..4) == 0;
        let rain = if p.rain && wet {
            if roof { ABOVE } else { RAIN }
        } else {
            0
        };
        let mut frame = Frame {
            motion: [None; COUNT],
            remaining: 0.,
            rain,
            shots: 0,
            gains: [[1.; 2]; COUNT],
            wait: p.until,
        };
        let light = self.travel.poll(p, &mut frame);
        if p.storm && wet && p.rain {
            if self.due[0].is_some_and(|d| d <= p.elapsed) {
                local::Point::lightning(&mut frame);
                self.due[0] = None;
            }
            // 9x9 chunk approximation. Both client sounds request no delay.
            self.due[0].get_or_insert_with(|| {
                p.elapsed
                    .saturating_add(trials(1. - 0.99999_f64.powi(81)) * 50)
            });
        } else {
            self.due[0] = None;
        }
        let (play, next) = self.mood.advance(p.elapsed, light);
        self.due[1] = next;
        if play {
            let slot = (CAVE - WATER) as usize;
            frame.shots |= 1 << slot;
            frame.gains[slot] = local::Point::cave();
        }
        for deadline in self.due.into_iter().flatten() {
            frame.wait = frame.wait.min(deadline.saturating_sub(p.elapsed).max(1));
        }
        (p, Some(frame))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strike_on_a_dry_boundary_does_not_follow_the_listener_into_shelter() {
        for scene in [3, 8, 9, 10, 11] {
            let mut planner = Planner::default();
            let mut place = Place {
                group: 0,
                scene: 2,
                site: 12,
                rain: true,
                storm: true,
                camp: false,
                sheltered: false,
                elapsed: 0,
                until: 60000,
            };
            planner.advance(place, true);
            place.scene = scene;
            place.elapsed = 100;
            planner.advance(place, true);
            let thunder = 1 << (THUNDER - WATER);
            for (ms, audible) in [(4099, true), (4100, false)] {
                place.elapsed = ms;
                planner.due[0] = Some(ms);
                let frame = planner.advance(place, true).1.unwrap();
                assert_eq!(frame.rain != 0, audible);
                assert_eq!(frame.shots & thunder != 0, audible);
                assert_eq!(planner.due[0].is_some(), audible);
            }
        }
    }
}
