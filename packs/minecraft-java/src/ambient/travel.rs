//! One straight, listener-relative path. No terrain, per-frame thread or audio callback.
use super::{Frame, Neighbourhood, Place, mood};
const MS: u64 = 8000;
const LENGTH: i32 = 24;
pub(crate) const STEP: f32 = LENGTH as f32 * 50. / MS as f32;
struct Crossing {
    old: Neighbourhood,
    sky: u8,
    start: u64,
}
#[derive(Default)]
pub(super) struct Travel {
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
    pub fn begin(&mut self, key: Option<(u64, u8, u8)>, p: Place, old: Neighbourhood) {
        self.cached = None;
        self.crossing = key.and_then(|(site, scene, group)| {
            if site == p.site || group != p.group || scene == 1 || p.scene == 1 {
                return None;
            }
            Some(Crossing {
                sky: sky(site, scene, &old),
                old,
                start: p.elapsed,
            })
        });
    }
    pub fn poll(&mut self, p: Place, new: &mut Neighbourhood, frame: &mut Frame) -> i64 {
        let elapsed = self
            .crossing
            .as_ref()
            .map_or(MS, |c| p.elapsed.saturating_sub(c.start));
        if elapsed >= MS {
            self.crossing = None;
        }
        let distance = elapsed.min(MS) as f32 * LENGTH as f32 / MS as f32;
        if let Some(c) = &mut self.crossing {
            frame.remaining = LENGTH as f32 - distance;
            c.old.poll(p, frame, -distance);
            // Re-evaluate light twice a second only while crossing.
            frame.wait = frame.wait.min(500 - elapsed % 500);
        }
        new.poll(p, frame, LENGTH as f32 - distance);
        let step = (elapsed.min(MS) / 500) as i32;
        if let Some((at, value)) = self.cached
            && at == step
        {
            return value;
        }
        let z = step * LENGTH / 16;
        let sky_new = sky(p.site, p.scene, new);
        let mut rng = fastrand::Rng::with_seed(0xa817);
        let mut sum = 0;
        // Reuse the same 64 eye-relative probes so lighting doesn't flicker at rest.
        for _ in 0..64 {
            let sample = [rng.i32(-8..=8), rng.i32(-7..=9), rng.i32(-8..=8)];
            let mut block = new.light(LENGTH - z, sample);
            let mut sky_light = sky_new;
            if let Some(c) = &self.crossing {
                block = block.max(c.old.light(-z, sample));
                let along = (z + sample[2] * z.min(LENGTH - z) / 12).clamp(0, LENGTH);
                sky_light = ((i32::from(c.sky) * (LENGTH - along) + i32::from(sky_new) * along)
                    / LENGTH) as u8;
            }
            sum += mood::rate(sky_light, block);
        }
        self.cached = Some((step, sum));
        sum
    }
}
