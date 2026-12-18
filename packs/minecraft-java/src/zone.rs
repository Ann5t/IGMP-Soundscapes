//! Fixed listening sites outside the roaming overworld. Schedule the first
//! successful game tick directly. The music draw uses a separate RNG.
use crate::{
    ambient::{CAVE, trials},
    music::{Rules, Special},
};
use igmp_protocol::{Action, Bus, Mode};

const LOOP: &str = "biome-loop";
const SHOT: &str = "biome-shot";
const DARK_TICKS: u64 = 6000;
const RETRIES_MS: [u64; 3] = [2_000, 8_000, 30_000];

#[derive(Default)]
pub(super) struct Zone {
    site: Option<Special>,
    epoch: bool,
    loop_due: Option<u64>,
    attempts: usize,
    sounding: bool,
    extra: Option<u64>,
    mood: Option<u64>,
}

fn due(now: u64, underwater: bool) -> u64 {
    let chance = if underwater { 0.01 } else { 0.0111 };
    now.saturating_add(trials(chance) * 50)
}
fn underwater_kind(draw: u8) -> usize {
    // The game compares one uniform draw with .0001, .001, then .01.
    // Conditional on a successful tick the relative weights are 1, 9, 90.
    match draw {
        0 => 3,
        1..=9 => 2,
        _ => 1,
    }
}
fn effect(rules: Rules, index: usize, looping: bool, rate: u32) -> Action {
    let (choice, speed) = rules.sound_layer(index);
    Action::Play {
        lane: if looping { LOOP } else { SHOT }.into(),
        choices: vec![choice],
        mode: if looping { Mode::Loop } else { Mode::Shot },
        bus: Bus::Effects,
        offset_frames: 0,
        fade_frames: if looping { rate * 2 } else { 0 },
        speed,
        balance: [1.; 2],
        motion: vec![],
        bed: None,
    }
}

impl Zone {
    /// An unavailable one-shot is skipped. A missing loop has a finite retry
    /// window. It never cancels the music or wakes an offline phone forever.
    pub fn unavailable(&mut self, now: u64, lanes: &[String]) -> bool {
        if lanes.len() != 1 {
            return false;
        }
        match lanes[0].as_str() {
            SHOT => true,
            LOOP => {
                self.sounding = false;
                self.extra = None;
                self.mood = None;
                self.loop_due = RETRIES_MS
                    .get(self.attempts)
                    .map(|ms| now.saturating_add(*ms));
                self.attempts = self.attempts.saturating_add(1);
                true
            }
            _ => false,
        }
    }
    pub fn step(
        &mut self,
        rules: Rules,
        enabled: bool,
        now: u64,
        rate: u32,
        actions: &mut Vec<Action>,
    ) -> Option<u64> {
        let site = rules
            .special()
            .filter(|s| enabled && (*s == Special::DeepDark || rules.layer_start().is_some()));
        let epoch = rules.modern_effects();
        if self.site != site || (site.is_some() && self.epoch != epoch) {
            if self.site == Some(Special::DeepDark) {
                actions.push(Action::Stop {
                    lane: format!("source-{CAVE}"),
                    fade_frames: rate / 8,
                    curve: vec![],
                });
            }
            if self.sounding {
                // Underwater loses two fade units per tick. The other loops
                // gain or lose one unit. A full fade is forty units.
                actions.push(Action::Stop {
                    lane: LOOP.into(),
                    fade_frames: if self.site == Some(Special::Underwater) {
                        rate
                    } else {
                        2 * rate
                    },
                    curve: vec![],
                });
                actions.push(Action::Stop {
                    lane: SHOT.into(),
                    fade_frames: rate / 4,
                    curve: vec![],
                });
            }
            *self = Self {
                site,
                epoch,
                ..Self::default()
            };
            match site {
                None => {}
                Some(Special::DeepDark) => self.mood = Some(now + 50 * DARK_TICKS),
                Some(_) => self.loop_due = Some(now + 500),
            }
        }
        let kind = self.site?;
        let water = kind == Special::Underwater;
        // After the finite retry window, let a new song (including Next)
        // probe the local cache once. A late download or manual retry can
        // restore ambience without switching sites or adding a polling timer.
        if !self.sounding
            && self.loop_due.is_none()
            && self.attempts != 0
            && actions
                .iter()
                .any(|a| matches!(a, Action::Play { lane, .. } if lane == "music"))
        {
            self.loop_due = Some(now + 500);
        }
        // Keep optional layers out of a song/stop transaction. A transient
        // miss must not roll back a change of score, artwork or preferences.
        if actions.is_empty() {
            if self.loop_due.is_some_and(|at| at <= now) {
                self.loop_due = None;
                self.sounding = true;
                self.extra = Some(due(now, water));
                if !water {
                    self.mood = Some(now + 50 * DARK_TICKS);
                }
                actions.push(effect(rules, rules.layer_start()?, true, rate));
            } else if self.mood.is_some_and(|at| at <= now) {
                // These fixed underground sites represent an unlit pocket.
                self.mood = Some(now + 50 * DARK_TICKS);
                if kind == Special::DeepDark {
                    actions.push(crate::shot(rules, CAVE, [0.72; 2], vec![]));
                } else {
                    actions.push(effect(rules, rules.layer_start()? + 2, false, rate));
                }
            } else if self.extra.is_some_and(|at| at <= now) {
                self.extra = Some(due(now, water));
                let index = if water {
                    underwater_kind(fastrand::u8(..100))
                } else {
                    rules.layer_start()? + 1
                };
                actions.push(effect(rules, index, false, rate));
            }
        }
        [self.loop_due, self.extra, self.mood]
            .into_iter()
            .flatten()
            .min()
            .map(|at| at.saturating_sub(now).max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conditional_weights_follow_one_water_draw() {
        let mut counts = [0; 4];
        for i in 0..100 {
            counts[underwater_kind(i)] += 1;
        }
        assert_eq!(counts, [0, 90, 9, 1]);
    }
}
