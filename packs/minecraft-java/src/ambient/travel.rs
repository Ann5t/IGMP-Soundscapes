//! One straight, listener-relative path. No terrain, per-frame thread or audio callback.
use super::{Frame, Neighbourhood, Place, mood};
const MS: u64 = 8000;
const LENGTH: i32 = 24;
pub(crate) const STEP: f32 = LENGTH as f32 * 50. / MS as f32;
/// An endpoint owns its sound sources. A manual biome choice can change
/// scene without changing the world's site seed.
struct Site {
    seed: u64,
    scene: u8,
    group: Option<u8>,
    camp: bool,
    sheltered: bool,
    local: Neighbourhood,
}

impl Site {
    fn matches(&self, p: Place) -> bool {
        self.seed == p.site && self.scene == p.scene
    }

    fn prepare(&mut self, p: Place, enabled: bool) -> bool {
        let group = enabled.then_some(p.group);
        if self.group == group && self.camp == p.camp && self.sheltered == p.sheltered {
            return false;
        }
        let rebuild = self.group != group || self.camp != p.camp;
        self.camp = p.camp;
        self.sheltered = p.sheltered;
        if !rebuild {
            return true;
        }
        self.group = group;
        self.local = if enabled {
            let p = Place {
                site: self.seed,
                scene: self.scene,
                ..p
            };
            let mut rng = fastrand::Rng::with_seed(p.site);
            let _ = rng.u8(..4);
            let flow = match p.scene {
                1 | 8 | 9 => false,
                3 | 6 | 7 => rng.u8(1..=3) == 3,
                _ => rng.u8(..8) == 3,
            };
            Neighbourhood::generate(p, flow, p.scene == 3 && rng.u8(..4) != 0)
        } else {
            Neighbourhood::default()
        };
        true
    }
}

struct Crossing {
    old: Site,
    start: u64,
}
#[derive(Default)]
pub(super) struct Travel {
    destination: Option<Site>,
    crossing: Option<Crossing>,
    cached: Option<(i32, i64)>,
}
fn sky(site: u64, scene: u8, local: &Neighbourhood) -> u8 {
    if scene == 3 {
        if local.dark || local.light(0, [0; 3]) > 0 {
            0
        } else {
            5
        }
    } else if fastrand::Rng::with_seed(site).u8(..4) == 0 {
        7
    } else {
        15
    }
}
impl Travel {
    /// Use the nearer endpoint for discrete biome rules. Both neighbourhoods
    /// contribute light and positioned one-shots throughout the crossing.
    pub fn locate(&mut self, mut p: Place, enabled: bool) -> Place {
        if !self.destination.as_ref().is_some_and(|d| d.matches(p)) {
            let origin = self
                .crossing
                .take()
                .filter(|c| p.elapsed.saturating_sub(c.start) < MS / 2)
                .map(|c| c.old)
                .or_else(|| self.destination.take());
            self.cached = None;
            if origin.as_ref().is_some_and(|s| s.matches(p)) {
                self.destination = origin;
            } else {
                self.crossing = origin.map(|old| Crossing {
                    old,
                    start: p.elapsed,
                });
                self.destination = Some(Site {
                    seed: p.site,
                    scene: p.scene,
                    group: None,
                    camp: p.camp,
                    sheltered: p.sheltered,
                    local: Neighbourhood::default(),
                });
            }
        }
        if self.destination.as_mut().unwrap().prepare(p, enabled) {
            self.cached = None;
        }
        if let Some(c) = &mut self.crossing {
            let age = p.elapsed.saturating_sub(c.start);
            if age >= MS {
                self.crossing = None;
            } else {
                if c.old.prepare(
                    Place {
                        camp: c.old.camp,
                        sheltered: c.old.sheltered,
                        ..p
                    },
                    enabled,
                ) {
                    self.cached = None;
                }
                if age < MS / 2 {
                    if c.old.scene != p.scene {
                        p.until = p.until.min(MS / 2 - age);
                    }
                    p.site = c.old.seed;
                    p.scene = c.old.scene;
                    p.camp = c.old.camp;
                    p.sheltered = c.old.sheltered;
                }
            }
        }
        p
    }

    pub fn poll(&mut self, p: Place, frame: &mut Frame) -> i64 {
        let destination = self.destination.as_mut().expect("locate before polling");
        let new = &mut destination.local;
        let elapsed = self
            .crossing
            .as_ref()
            .map_or(MS, |c| p.elapsed.saturating_sub(c.start));
        let distance = elapsed.min(MS) as f32 * LENGTH as f32 / MS as f32;
        if let Some(c) = &mut self.crossing {
            frame.remaining = LENGTH as f32 - distance;
            c.old.local.poll(p, frame, -distance);
        }
        new.poll(p, frame, LENGTH as f32 - distance);
        let step = (elapsed.min(MS) / 500) as i32;
        let sky_new = if destination.sheltered {
            0
        } else {
            sky(destination.seed, destination.scene, new)
        };
        let sky_old = self.crossing.as_ref().map_or(sky_new, |c| {
            if c.old.sheltered {
                0
            } else {
                sky(c.old.seed, c.old.scene, &c.old.local)
            }
        });
        // Positive skylight overrides local block lights at every probe.
        // Equal visible endpoints therefore need neither probes nor an
        // intermediate wake. The biome midpoint above still takes effect.
        if sky_new > 0 && sky_new == sky_old {
            return 64 * mood::rate(sky_new, 0);
        }
        if self.crossing.is_some() {
            frame.wait = frame.wait.min(500 - elapsed % 500);
        }
        if let Some((at, value)) = self.cached
            && at == step
        {
            return value;
        }
        let z = step * LENGTH / 16;
        let mut rng = fastrand::Rng::with_seed(0xa817);
        let mut sum = 0;
        // Reuse the same 64 eye-relative probes so lighting doesn't flicker at rest.
        for _ in 0..64 {
            let sample = [rng.i32(-8..=8), rng.i32(-7..=9), rng.i32(-8..=8)];
            let mut block = new.light(LENGTH - z, sample);
            let mut sky_light = sky_new;
            if let Some(c) = &self.crossing {
                block = block.max(c.old.local.light(-z, sample));
                let along = (z + sample[2] * z.min(LENGTH - z) / 12).clamp(0, LENGTH);
                sky_light = ((i32::from(sky_old) * (LENGTH - along) + i32::from(sky_new) * along)
                    / LENGTH) as u8;
            }
            sum += mood::rate(sky_light, block);
        }
        self.cached = Some((step, sum));
        sum
    }
}
