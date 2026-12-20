//! Advance at playback and environment events, never by polling the tick clock.
use crate::explorer::{Conditions, Explorer};
use crate::music::Rules;
use serde::{Deserialize, Serialize};

const DAY: u64 = 24000;
// IDs match tools/catalog.py. Scene 1 is the menu, never a destination.
// Approximate geographic neighbours, not Minecraft terrain generation.
pub(crate) const EDGES: [&[u8]; 12] = [
    &[2, 4, 6, 8],
    &[],
    &[0, 3, 4, 6, 7],
    &[2, 7],
    &[0, 2, 5, 10],
    &[4, 2],
    &[0, 2, 7],
    &[2, 3, 6],
    &[0, 9],
    &[8],
    &[4, 11],
    &[10],
];
#[derive(Serialize, Deserialize, Debug, PartialEq)]
struct State {
    time_ms: u64,
    scene: u8,
    rain: bool,
    thunder: bool,
    rain_in: u64,
    // Residual audible precipitation, in game ticks. Older saves start clear.
    #[serde(default)]
    rain_decay: u64,
    thunder_in: u64,
    move_in: u64,
    seed: u64,
    #[serde(default)]
    site: Option<u64>,
    #[serde(default)]
    elapsed: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    player: Option<Explorer>,
}
impl State {
    fn fresh(seed: u64) -> Self {
        let mut rng = fastrand::Rng::with_seed(seed);
        Self {
            time_ms: 0,
            scene: [0, 2, 4, 5, 6, 7, 8, 9, 10][rng.u64(0..9) as usize],
            rain: false,
            thunder: false,
            rain_decay: 0,
            rain_in: rng.u64(12000..=180000),
            thunder_in: rng.u64(12000..=180000),
            move_in: rng.u64(4800..=14400),
            seed: rng.get_seed(),
            site: Some(seed),
            elapsed: 0,
            player: None,
        }
    }
    fn valid(&self) -> bool {
        self.time_ms < DAY * 50
            && self.scene != 1
            && (self.scene as usize) < EDGES.len()
            && self.rain_decay <= crate::ambient::rain::DECAY_TICKS
            && (1..=180000).contains(&self.rain_in)
            && (1..=180000).contains(&self.thunder_in)
            && (1..=14400).contains(&self.move_in)
    }
    fn advance(&mut self, ms: u64, roam: bool) {
        self.elapsed = self.elapsed.saturating_add(ms);
        self.site.get_or_insert(self.seed);
        let mut ticks = (self.time_ms % 50 + ms) / 50;
        self.time_ms = (self.time_ms + ms) % (DAY * 50);
        let mut rng = fastrand::Rng::with_seed(self.seed);
        while ticks > 0 {
            let mut step = ticks.min(self.rain_in).min(self.thunder_in);
            if roam {
                step = step.min(self.move_in);
            }
            self.rain_decay = self.rain_decay.saturating_sub(step);
            self.rain_in -= step;
            self.thunder_in -= step;
            if roam {
                self.move_in -= step;
            }
            ticks -= step;
            if self.rain_in == 0 {
                self.rain = !self.rain;
                self.rain_decay = if self.rain {
                    0
                } else {
                    crate::ambient::rain::DECAY_TICKS
                };
                self.rain_in = if self.rain {
                    rng.u64(12000..=24000)
                } else {
                    rng.u64(12000..=180000)
                };
            }
            if self.thunder_in == 0 {
                self.thunder = !self.thunder;
                self.thunder_in = if self.thunder {
                    rng.u64(3600..=15600)
                } else {
                    rng.u64(12000..=180000)
                };
            }
            if self.move_in == 0 {
                self.site = Some(rng.u64(..));
                let edges = EDGES[self.scene as usize];
                self.scene = edges[rng.u64(0..edges.len() as u64) as usize];
                self.move_in = rng.u64(4800..=14400);
            }
        }
        self.seed = rng.get_seed();
    }
    fn follow(&mut self, mut ms: u64) {
        let Some(mut p) = self.player.take() else {
            return;
        };
        // Split at decisions, not at every game tick. Advance the weather
        // and daylight before asking where to go next.
        while ms > 0 {
            let span = ms.min(u64::from(p.left));
            self.advance(span, false);
            p.left -= span as u32;
            ms -= span;
            if p.left == 0 {
                p.next(Conditions {
                    tick: self.time_ms / 50,
                    rain: self.rain,
                    storm: self.rain && self.thunder,
                });
                self.scene = p.scene;
                self.site = Some(p.site());
            }
        }
        self.player = Some(p);
    }
    fn snapshot(&self, scene: u8) -> i32 {
        let period = match self.time_ms / 50 {
            0..12000 => 0,
            12000..13000 => 1,
            13000..23000 => 2,
            _ => 3,
        };
        let weather = if !self.rain {
            0
        } else if self.thunder {
            2
        } else {
            1
        };
        1000 + 100 * i32::from(scene) + 10 * period + weather
    }
}

pub struct World {
    state: State,
    running_since: Option<u64>,
    roam: bool,
    follow: bool,
}
impl World {
    /// Apply a launch choice once. The game clock never polls the host.
    pub fn start(state: Option<&str>, seed: u64, settings: &igmp_protocol::Settings) -> Self {
        let mut world = Self::restore(state, seed);
        let tick = match settings.get("start").map(String::as_str) {
            Some("fresh") => {
                world = Self::restore(None, seed);
                fastrand::Rng::with_seed(seed.rotate_left(31)).u64(..DAY)
            }
            Some("dawn") => 23500,
            Some("noon") => 6000,
            Some("dusk") => 12500,
            Some("night") => 18000,
            Some("local-time-1") => {
                let Some(minute) = settings
                    .get("@local-minute")
                    .and_then(|v| v.parse::<u64>().ok())
                    .filter(|v| *v < 1440)
                else {
                    return world;
                };
                // 06:00 is tick zero. No time zone, date or location is needed.
                ((minute + 1080) % 1440) * DAY / 1440
            }
            _ => return world,
        };
        world.state.time_ms = tick * 50;
        world
    }

    pub fn restore(state: Option<&str>, seed: u64) -> Self {
        Self {
            state: state
                .and_then(|s| serde_json::from_str(s).ok())
                .filter(State::valid)
                .unwrap_or_else(|| State::fresh(seed)),
            running_since: None,
            roam: true,
            follow: false,
        }
    }
    pub fn checkpoint(&self) -> String {
        serde_json::to_string(&self.state).expect("only scalar world state")
    }
    pub fn apply(&mut self, now: u64, rules: Rules) {
        self.advance_to(now);
        self.roam = rules.auto();
        self.follow = false;
        if rules.scene() != 1 {
            self.running_since = Some(now);
        }
    }
    pub fn follow(&mut self, enabled: bool) {
        self.follow = enabled && self.roam;
        if self.follow {
            let s = &mut self.state;
            let site = s.site.unwrap_or(s.seed);
            if let Some(p) = s.player.as_mut().filter(|p| p.valid()) {
                if p.scene != s.scene || p.site() != site {
                    // Quiet roaming may have moved the listener before
                    // autonomous play resumes. Keep the existing supplies.
                    p.rejoin(s.scene);
                    s.site = Some(p.site());
                }
            } else {
                s.player = Some(Explorer::new(s.scene, site));
                s.site = Some(site);
            }
        }
    }
    pub fn player(&self) -> Option<&Explorer> {
        self.state.player.as_ref().filter(|_| self.follow)
    }
    fn advance_to(&mut self, now: u64) {
        if let Some(start) = self.running_since.take() {
            let delta = now.saturating_sub(start);
            if self.follow {
                self.state.follow(delta);
            } else {
                self.state.advance(delta, self.roam);
            }
        }
    }
    pub fn environment(&mut self, now: u64, rules: Rules) -> crate::ambient::Place {
        let running = self.running_since.is_some();
        self.advance_to(now);
        if running {
            self.running_since = Some(now);
        }
        let s = &self.state;
        // The displayed light changes at these four edges even when ambient
        // audio is disabled. Schedule one wake-up, not a per-tick UI poll.
        let tick = s.time_ms / 50;
        let next = match tick {
            0..12000 => 12000,
            12000..13000 => 13000,
            13000..23000 => 23000,
            _ => DAY,
        };
        let mut ticks = s.rain_in.min(s.thunder_in).min(next - tick);
        if s.rain_decay > 0 {
            ticks = ticks.min(s.rain_decay);
        }
        if self.roam && !self.follow {
            ticks = ticks.min(s.move_in);
        }
        let player = self.player();
        let until = ticks * 50 - s.time_ms % 50;
        crate::ambient::Place {
            group: rules.group(),
            scene: self.scene(rules),
            site: s.site.unwrap_or(s.seed),
            rain: s.rain || s.rain_decay > 0,
            storm: s.rain && s.thunder,
            elapsed: s.elapsed,
            camp: player.is_some_and(Explorer::at_camp),
            sheltered: player.is_some_and(Explorer::sheltered),
            until: player.map_or(until, |p| until.min(u64::from(p.left))),
        }
    }
    pub fn snapshot(&self, scene: u8) -> i32 {
        self.state.snapshot(scene)
    }
    pub fn scene(&self, rules: Rules) -> u8 {
        if rules.auto() {
            self.state.scene
        } else {
            rules.scene()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lighting_edges_without_ambient_audio() {
        for (tick, period) in [(12000, 1), (13000, 2), (23000, 3), (24000, 0)] {
            let mut state = State::fresh(9);
            state.time_ms = tick * 50 - 17;
            let mut world = World {
                state,

                running_since: Some(0),
                roam: false,
                follow: false,
            };
            let rules = Rules::from_settings(&std::collections::BTreeMap::from([(
                "scene".into(),
                "1".into(),
            )]));
            assert_eq!(world.environment(0, rules).until, 17);
            assert!(world.environment(17, rules).until > 0);
            assert_eq!(world.snapshot(world.scene(rules)) / 10 % 10, period);
        }
    }
    #[test]
    fn batching_matches_each_tick() {
        let mut a = State::fresh(18);
        let mut b = State::fresh(18);
        a.advance(86_400_021, true);
        for _ in 0..1728000 {
            b.advance(50, true);
        }
        b.advance(21, true);
        assert_eq!(a, b);
    }
    #[test]
    fn natural_rain_stops_at_the_last_eligible_tick() {
        let mut state = State::fresh(42);
        state.rain = true;
        state.rain_in = 1977;
        state.time_ms = 188995;
        state.scene = 4;
        state.move_in = 6636;
        let mut world = World {
            state,

            running_since: Some(0),
            roam: true,
            follow: false,
        };
        let rules = Rules::default();
        assert!(world.environment(98804, rules).rain);
        let clearing = world.environment(98805, rules);
        assert!(!world.state.rain && clearing.rain && !clearing.storm);
        assert_eq!(clearing.until, 4500);
        assert!(world.environment(103304, rules).rain);
        assert!(!world.environment(103305, rules).rain);
        assert_eq!(world.state.scene, 4);
    }
    #[test]
    fn boundaries_and_visibility() {
        let mut w = State::fresh(2);
        w.thunder = true;
        w.thunder_in = 20000;
        w.rain_in = 12000;
        w.advance(599999, false);
        assert_eq!(w.snapshot(0), 1000);
        w.advance(1, false);
        assert_eq!(w.snapshot(0), 1012);
        w.advance(50000, false);
        assert_eq!(w.snapshot(0), 1022);
        w.advance(550000, false);
        assert_eq!(w.time_ms, 0);
    }
    #[test]
    fn resume_from_snapshot() {
        let mut w = World::restore(None, 3);
        w.apply(0, Rules::default());
        w.apply(2031, Rules::default());
        let s = w.checkpoint();
        assert_eq!(w.state, World::restore(Some(&s), 1).state);
    }
    #[test]
    fn fixed_location() {
        let mut w = State::fresh(4);
        let origin = w.scene;
        w.advance(86_400_000, false);
        assert_eq!(origin, w.scene);
        assert!(w.valid());
    }
}
