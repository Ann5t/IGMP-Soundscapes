//! Listener-relative simulation. +x is right, +y up, +z forward. No player input.
use crate::ambient::{Frame, Place, WATER, trials};
use fastrand::Rng;

pub const FIRE: u8 = 17;
pub const LAVA: u8 = 18;
pub const POP: u8 = 19;
pub const SHEEP: u8 = 20;
pub const PIG: u8 = 21;
pub const CHICKEN: u8 = 22;
pub const COW: u8 = 23;
pub const RABBIT: u8 = 24;
pub const BAT: u8 = 25;
pub const IMPACT: u8 = 26;
pub const SAND: u8 = 27;
pub const GRASS: u8 = 28;
pub const LAST: u8 = GRASS;
pub fn supports(group: u8, kind: u8) -> bool {
    match kind {
        SAND => matches!(group, 0..=5 | 9),
        GRASS => matches!(group, 0..=4 | 9),
        _ => kind <= IMPACT,
    }
}
pub const COUNT: usize = (LAST - WATER + 1) as usize;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Point {
    x: f32,
    y: f32,
    z: f32,
}
impl Point {
    fn sample(rng: &mut Rng, near: bool) -> Self {
        let angle = rng.f32() * std::f32::consts::TAU;
        let radius = if near {
            2. + rng.f32() * 6.
        } else {
            4. + rng.f32() * 11.
        };
        Self {
            x: (angle.cos() * radius).round(),
            y: rng.i32(-2..=1) as f32,
            z: (angle.sin() * radius).round(),
        }
    }
    pub(crate) fn cave() -> [f32; 2] {
        // Listener centred horizontally, eyes at a standing player's height.
        let offset = || fastrand::i32(-8..=8) as f32;
        let (x, y, z) = (offset(), offset() - 0.12, offset());
        let scale = 1. + 2. / x.hypot(y).hypot(z);
        Self {
            x: x * scale,
            y: y * scale,
            z: z * scale,
        }
        .gains()
    }
    pub(crate) fn lightning(frame: &mut Frame) {
        // One strike shared by thunder and the much shorter range impact.
        let offset = || fastrand::i32(-72..72) as f32 + 0.5;
        Self {
            x: offset(),
            y: -1.62,
            z: offset(),
        }
        .strike(frame);
    }
    fn strike(self, frame: &mut Frame) {
        for (kind, range) in [(crate::ambient::THUNDER, 160000.), (IMPACT, 32.)] {
            let gains = self.at_range(range);
            if gains != [0.; 2] {
                let slot = (kind - WATER) as usize;
                frame.shots |= 1 << slot;
                frame.gains[slot] = gains;
            }
        }
    }
    fn gains(self) -> [f32; 2] {
        self.at_range(16.)
    }
    fn at_range(self, range: f32) -> [f32; 2] {
        // A hard pan makes 1 - pan ill-conditioned in single precision.
        // Use the same bounded sqrt expression on native and wasm targets.
        let [x, y, z] = [self.x, self.y, self.z].map(f64::from);
        let distance = (x * x + y * y + z * z).sqrt();
        let level = (1. - distance / f64::from(range)).max(0.);
        let pan = x / distance.max(1.);
        [
            (level * ((1. - pan) * 0.5).sqrt()) as f32,
            (level * ((1. + pan) * 0.5).sqrt()) as f32,
        ]
    }
    // ClientLevel samples two triangular kernels 667 times per tick.
    // Fold the block's own conditional trigger into the probability of any hit.
    fn chance(self, conditional: f64) -> f64 {
        let mut miss_log = 0.;
        for radius in [16_f64, 32.] {
            let p = [self.x, self.y, self.z]
                .iter()
                .map(|x| (radius - f64::from(x.abs())).max(0.) / radius.powi(2))
                .product::<f64>();
            miss_log += 667. * (-p * conditional).ln_1p();
        }
        -miss_log.exp_m1()
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Motion(Point, f32, f32);
impl Motion {
    pub fn keyframes(self, remaining: f32) -> Vec<[f32; 2]> {
        let count = (remaining / crate::ambient::travel::STEP)
            .ceil()
            .clamp(0., 161.) as usize;
        (0..=count)
            .map(|i| {
                let mut p = self.0;
                p.z -= (i as f32 * crate::ambient::travel::STEP).min(remaining);
                p.at_range(self.2).map(|v| v * self.1)
            })
            .collect()
    }
    #[cfg(test)]
    // Interpolate gain between tick positions, outside the device callback.
    pub fn render(self, mono: &[f32], remaining: f32) -> Vec<f32> {
        let mut out = Vec::with_capacity(mono.len() * 2);
        let tick = crate::ambient::RATE as usize / 20;
        let mut previous = self.0.at_range(self.2);
        for (i, chunk) in mono.chunks(tick).enumerate() {
            let mut p = self.0;
            p.z -= ((i + 1) as f32 * crate::ambient::travel::STEP).min(remaining);
            let next = p.at_range(self.2);
            for (j, &sample) in chunk.iter().enumerate() {
                let t = j as f32 / tick as f32;
                for c in 0..2 {
                    out.push(sample * self.1 * (previous[c] + (next[c] - previous[c]) * t));
                }
            }
            previous = next;
        }
        out
    }
}
#[derive(Debug)]
struct Source {
    kind: u8,
    base: Point,
    due: u64,
    resting: bool,
}
impl Source {
    fn delay(&self, first: bool) -> u64 {
        let ticks = match self.kind {
            WATER => trials(self.base.chance(1. / 64.)),
            SAND => trials(self.base.chance(1. / 2100.)),
            GRASS => trials(self.base.chance(1. / 200.)),
            FIRE => trials(self.base.chance(0.1)),
            LAVA => trials(self.base.chance(0.005)),
            POP => trials(self.base.chance(0.01)),
            _ => {
                let cooldown = if first {
                    0
                } else if self.kind == BAT {
                    80
                } else {
                    120
                };
                // Equivalent to nextInt(1000) < ambientSoundTime++, without tick wakes.
                let mut age = 0;
                while fastrand::u32(..1000) >= age {
                    age += 1;
                }
                cooldown + age as u64 + 1
            }
        };
        ticks * 50
    }
    fn position(&self, now: u64) -> Point {
        let mut p = self.base;
        if (SHEEP..=BAT).contains(&self.kind) && !self.resting {
            let t = (now % 3_600_000) as f32 / 1000.;
            p.x += 1.2 * (0.16 * t + p.z).sin();
            p.z += 0.9 * (0.11 * t + self.base.x).cos();
            if self.kind == BAT {
                p.y += 1.5 * (1.4 * t).sin();
            }
        }
        p
    }
}

// Supported subset of the historic biome creature lists. Missing species
// keep their weight as silence. Presence is a separate site-level decision.
fn species(scene: u8, group: u8, rng: &mut Rng) -> Option<u8> {
    let weights: [u8; 6] = match scene {
        0 => [12, 10, 10, 8, 0, 6],
        2 => [12, 10, 10, 8, 0, 5],
        3 => return Some(BAT),
        4 => [2, 0, 0, 0, 2, 1],
        5 => [2, 1, 0, 0, 2, 0],
        6 => [12, 10, 10, 8, 0, 10],
        7 => [12, 10, 20, 8, 0, 41],
        8 if matches!(group, 6 | 7 | 8 | 10 | 11) => return Some(RABBIT),
        9 if matches!(group, 6 | 7 | 8 | 10 | 11) => return None,
        10 if group == 11 => [12, 10, 10, 8, 4, 16],
        8 => [0, 0, 0, 0, 12, 1],
        9 => [12, 10, 10, 8, 0, 6],
        10 => [0, 0, 0, 0, 8, 5],
        11 => [0, 0, 0, 0, 4, 5],
        _ => return None,
    };
    let mut roll = rng.u8(..weights.iter().sum::<u8>());
    for (kind, weight) in (SHEEP..=RABBIT).zip(weights) {
        if roll < weight {
            return Some(kind);
        }
        roll -= weight;
    }
    None
}

#[derive(Default)]
pub(crate) struct Neighbourhood {
    sources: Vec<Source>,
    pub dark: bool,
}
impl Neighbourhood {
    pub fn generate(p: Place, flow: bool, dark: bool) -> Self {
        let mut result = Self::default();
        if p.scene == 1 {
            return result;
        }
        let mut rng = Rng::with_seed(p.site ^ (u64::from(p.scene) << 48) ^ 0x9c43de77);
        let mut add = |kind, base, resting| {
            let mut source = Source {
                kind,
                base,
                resting,
                due: 0,
            };
            source.due = p.elapsed.saturating_add(source.delay(true));
            result.sources.push(source);
        };
        if flow {
            add(WATER, Point::sample(&mut rng, true), false);
        }
        // Occasional simulated campsites. Never infer a fire from rain or a forest alone.
        let camp = matches!(p.scene, 0 | 2 | 4 | 10) && rng.u8(..10) == 0;
        let lit = camp && rng.u8(..4) != 0;
        let waterlogged = camp && rng.u8(..10) == 0;
        if p.camp {
            add(
                FIRE,
                Point {
                    x: 3.,
                    y: -1.,
                    z: 2.,
                },
                false,
            );
        } else if lit && !waterlogged {
            add(FIRE, Point::sample(&mut rng, true), false);
        }
        let lava = matches!(p.scene, 3 | 8 | 9)
            && !flow
            && rng.u8(..if p.scene == 3 { 4 } else { 20 }) == 0;
        let exposed = lava && rng.u8(..4) != 0;
        if exposed {
            let vent = Point::sample(&mut rng, true);
            add(LAVA, vent, false);
            add(POP, vent, false);
        }
        result.dark = dark && !exposed;
        if !exposed
            && rng.u8(..100) < if p.scene == 3 { 38 } else { 46 }
            && let Some(kind) = species(p.scene, p.group, &mut rng)
        {
            let resting = kind == BAT && rng.bool();
            let mut pos = Point::sample(&mut rng, false);
            if kind == BAT {
                pos.y = if resting { 4. } else { 2. };
            }
            add(kind, pos, resting);
        }
        // Representative open sand patch and dry vegetation. Only sample
        // terrain once per site. No world scan or per-tick audio polling.
        if !exposed && matches!(p.scene, 8 | 9) && supports(p.group, SAND) {
            let open = rng.u8(..4) != 0;
            let columns = (0..4).filter(|_| rng.u8(..4) != 0).count();
            if open && columns >= 3 {
                add(SAND, Point::sample(&mut rng, true), false);
            }
            if columns > 0 && supports(p.group, GRASS) && rng.bool() {
                add(GRASS, Point::sample(&mut rng, true), false);
            }
        }
        result
    }
    // Unobstructed air approximation, one light level lost per axis step.
    pub(crate) fn light(&self, offset: i32, sample: [i32; 3]) -> u8 {
        self.sources
            .iter()
            .filter(|s| matches!(s.kind, FIRE | LAVA))
            .map(|s| {
                let distance = (s.base.x as i32 - sample[0]).abs()
                    + (s.base.y as i32 - sample[1]).abs()
                    + (s.base.z as i32 + offset - sample[2]).abs();
                (15 - distance).max(0) as u8
            })
            .max()
            .unwrap_or(0)
    }
    pub fn poll(&mut self, p: Place, frame: &mut Frame, offset: f32) {
        for source in &mut self.sources {
            if source.due <= p.elapsed {
                let mut position = source.position(p.elapsed);
                position.z += offset;
                let fire = if source.kind == FIRE {
                    0.5 + fastrand::f32()
                } else {
                    1.
                };
                let range = if source.kind == SAND {
                    64.
                } else {
                    16. * fire.max(1.)
                };
                let gains = position.at_range(range);
                if gains != [0., 0.] && (!source.resting || fastrand::u8(..4) == 0) {
                    let slot = (source.kind - WATER) as usize;
                    let bit = 1 << slot;
                    let volume = if source.kind == WATER {
                        0.75 + 0.25 * fastrand::f32()
                    } else {
                        fire.min(1.)
                    };
                    let gains = gains.map(|v| v * volume);
                    // Both neighbourhoods can trigger the same sound. Keep the louder one.
                    let power = |[l, r]: [f32; 2]| l * l + r * r;
                    if frame.shots & bit == 0 || power(gains) > power(frame.gains[slot]) {
                        frame.shots |= bit;
                        frame.gains[slot] = gains;
                        frame.motion[slot] =
                            (frame.remaining > 0.).then_some(Motion(position, volume, range));
                    }
                }
                source.due = p.elapsed.saturating_add(source.delay(false));
            }
            frame.wait = frame.wait.min(source.due.saturating_sub(p.elapsed).max(1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn place(site: u64, scene: u8) -> Place {
        Place {
            group: 0,
            scene,
            site,
            rain: false,
            storm: false,
            camp: false,
            sheltered: false,
            elapsed: 0,
            until: 100000,
        }
    }
    #[test]
    fn direction_distance_and_sampling() {
        let a = Point {
            x: 3.,
            y: 0.,
            z: 4.,
        };
        let b = Point { x: -3., ..a };
        let far = Point { x: 12., ..a };
        assert_eq!(a.gains()[1], b.gains()[0]);
        assert!(a.gains()[1] > a.gains()[0]);
        assert!(a.chance(0.1) > far.chance(0.1));
        assert!(a.gains()[1] > far.gains()[1]);
        assert_eq!(Point { x: 16., ..a }.gains(), [0., 0.]);
        assert!((a.chance(0.1) - 0.011).abs() < 0.002);
    }
    #[test]
    fn same_site_same_sources() {
        let mut present = [false; 9];
        for seed in 0..512 {
            for scene in 0..12 {
                let p = place(seed, scene);
                let a = Neighbourhood::generate(p, false, scene == 3);
                let b = Neighbourhood::generate(p, false, scene == 3);
                assert_eq!(a.sources.len(), b.sources.len());
                assert!(a.sources.len() <= 3);
                for (x, y) in a.sources.iter().zip(&b.sources) {
                    assert_eq!((x.kind, x.base, x.resting), (y.kind, y.base, y.resting));
                    if x.kind <= BAT {
                        present[(x.kind - FIRE) as usize] = true;
                    } else {
                        assert!(matches!(scene, 8 | 9));
                    }
                    if x.kind == LAVA {
                        assert_eq!(a.sources[1].base, x.base);
                        assert!(!a.dark);
                    }
                    if x.kind == BAT {
                        assert_eq!(scene, 3);
                    }
                    if scene == 1 {
                        panic!("menu source");
                    }
                }
            }
        }
        assert!(present.into_iter().all(|found| found));
    }
    #[test]
    fn light_falls_by_axis_distance_and_motion_tracks_range() {
        let base = Point {
            x: 0.,
            y: 0.,
            z: 0.,
        };
        let n = Neighbourhood {
            sources: vec![Source {
                kind: LAVA,
                base,
                due: 0,
                resting: false,
            }],
            dark: false,
        };
        assert_eq!(n.light(0, [0; 3]), 15);
        assert_eq!(n.light(2, [2, 1, -1]), 9);
        assert_eq!(n.light(20, [0; 3]), 0);
        let mono = vec![1.; crate::ambient::RATE as usize * 2];
        let away = Motion(Point { z: -13., ..base }, 1., 16.).render(&mono, 6.);
        assert!(away[0] > 0. && away[away.len() - 1] == 0.);
        let toward = Motion(Point { z: 13., ..base }, 1., 16.).render(&mono, 3.);
        assert!(toward[0] < toward[toward.len() - 1]);
        assert_eq!(toward[toward.len() - 1], toward[toward.len() / 2]);
        assert!(
            toward
                .iter()
                .step_by(2)
                .zip(toward.iter().step_by(2).skip(1))
                .all(|(a, b)| (b - a).abs() < 0.001)
        );
    }
    #[test]
    fn same_strike_has_two_ranges() {
        let mut frame = Frame {
            motion: [None; crate::ambient::COUNT],
            remaining: 0.,
            rain: 0,
            shots: 0,
            gains: [[1.; 2]; crate::ambient::COUNT],
            wait: 50,
        };
        Point {
            x: 32.,
            y: 0.,
            z: 0.,
        }
        .strike(&mut frame);
        assert_eq!(frame.shots, 2);
        Point {
            x: -8.,
            y: 0.,
            z: 0.,
        }
        .strike(&mut frame);
        let idx = (IMPACT - WATER) as usize;
        assert_eq!(frame.shots, 2 | (1 << idx));
        assert_eq!(frame.gains[idx], [0.75, 0.]);
        assert!(frame.gains[1][0] > 0.99);
        assert_eq!(frame.gains[1][1], 0.);
    }
    #[test]
    fn desert_versions_match_assets() {
        for group in 0..12 {
            let mut found = [false; 2];
            for seed in 0..256 {
                let mut p = place(seed, 8);
                p.group = group;
                for s in Neighbourhood::generate(p, false, false).sources {
                    if s.kind >= SAND {
                        found[(s.kind - SAND) as usize] = true;
                        assert_eq!(s.position(500), s.base);
                    }
                }
            }
            assert_eq!(found, [supports(group, SAND), supports(group, GRASS)]);
        }
    }
    #[test]
    fn biome_changes() {
        let mut rng = Rng::with_seed(915);
        for group in [6, 7, 8, 10, 11] {
            assert_eq!(species(9, group, &mut rng), None);
            assert_eq!(species(8, group, &mut rng), Some(RABBIT));
        }
        assert!((0..100).any(|_| species(10, 11, &mut rng) == Some(SHEEP)));
        assert!((0..100).all(|_| matches!(species(10, 8, &mut rng), Some(RABBIT) | None)));
    }
    #[test]
    fn fixture_sites() {
        for (scene, want) in [(2, FIRE), (3, LAVA), (0, COW), (3, BAT)] {
            let site = (0..5000)
                .find(|seed| {
                    let mut rng = Rng::with_seed(*seed);
                    let _ = rng.u8(..4);
                    let flow = if scene == 3 {
                        rng.u8(1..=3) == 3
                    } else {
                        rng.u8(..8) == 3
                    };
                    Neighbourhood::generate(place(*seed, scene), flow, false)
                        .sources
                        .iter()
                        .any(|s| s.kind == want)
                })
                .unwrap();
            println!("scene={scene} kind={want} site={site}");
        }
    }
}
