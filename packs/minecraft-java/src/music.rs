use igmp_protocol::{Choice, Settings};

#[derive(PartialEq)]
struct Entry {
    id: &'static str,
    weight: u32,
    gain: f32,
}
include!(concat!(env!("OUT_DIR"), "/tables.rs"));
fn pool(group: u8, scene: u8) -> &'static [Entry] {
    POOLS[group as usize * 29 + scene as usize]
}

/// API 1 reports failed batches, but not which fallback actually played.
#[derive(Clone, Copy, Default)]
pub(super) struct LastTrack {
    title: Option<&'static str>,
    preview: u8,
}

fn title(choice: &Choice) -> Option<&'static str> {
    TITLES
        .binary_search_by(|(id, _)| id.cmp(&choice.asset.as_str()))
        .ok()
        .map(|i| TITLES[i].1)
}

impl LastTrack {
    pub fn select(&mut self, mut choices: Vec<Choice>, preview: u8, skip: bool) -> Vec<Choice> {
        // Preserve the weighted order of the alternatives. A partially
        // downloaded pool may still need the last song as its only option.
        if skip
            && let Some(last) = self.title
            && let Some(at) = choices.iter().position(|c| title(c) == Some(last))
        {
            choices[at..].rotate_left(1);
        }
        self.title = choices.first().and_then(title);
        // The two local previews use slots 1 and 2.
        self.preview = if skip && preview == self.preview {
            3 - preview
        } else {
            preview
        };
        choices.push(Choice::new("personal", 1.));
        choices.push(Choice::new(format!("preview-{}", self.preview), 1.));
        choices
    }
}

#[derive(Clone, Copy, Default)]
pub struct Rules(pub u8);
impl Rules {
    // Keep the original fixed-scene preference codes for upgrades.
    pub fn auto(self) -> bool {
        (108..135).contains(&self.0) || (self.0 >= 135 && (self.0 - 135) % 15 < 3)
    }
    pub fn group(self) -> u8 {
        match self.0 {
            0..108 => self.0 / 12,
            108..135 => (self.0 - 108) / 3,
            _ => 9 + (self.0 - 135) / 15,
        }
    }
    pub fn scene(self) -> u8 {
        if self.auto() {
            0
        } else if self.0 >= 135 {
            ((self.0 - 135) % 15) / 3 - 1
        } else {
            self.0 / 3 % 4
        }
    }
    pub fn same_pool(self, previous_group: u8, sound: u8) -> bool {
        previous_group == self.group() || pool(previous_group, sound) == pool(self.group(), sound)
    }

    pub fn menu(self) -> bool {
        self.scene() == 1
    }

    fn samples_while_playing(self) -> bool {
        matches!(self.group(), 3 | 4 | 9)
    }

    /// Loading a world stops the menu track. Its existing countdown has
    /// already been capped in the menu, before the world limit applies.
    pub fn leaving_menu_ms(self, played_ms: u64, rng: &mut fastrand::Rng) -> u64 {
        debug_assert!(self.menu());
        if self.samples_while_playing() {
            self.gap(played_ms, rng.f64())
        } else {
            self.max_gap_ms()
        }
    }

    fn gap_ticks(self) -> (u64, u64) {
        match (self.scene(), self.0 % 3) {
            (_, 2) => (100, 100),
            (1, _) => (20, 600),
            (_, 1) => (12000, 12000),
            _ => (12000, 24000),
        }
    }
    pub fn max_gap_ms(self) -> u64 {
        self.gap_ticks().1 * 50
    }
    pub fn gap(self, played_ms: u64, uniform: f64) -> u64 {
        let (lo, hi) = self.gap_ticks();
        if lo == hi {
            return lo * 50;
        }
        let draws = if self.samples_while_playing() {
            1 + played_ms / 50
        } else {
            1
        };
        // P(min >= lo+k) = (1-k/width)^draws. Sample once at end.
        let offset = -(-uniform).ln_1p() / draws as f64;
        let ticks = lo + ((hi - lo + 1) as f64 * -(-offset).exp_m1()).floor() as u64;
        50 * ticks.min(hi)
    }
}
impl Rules {
    pub fn from_settings(settings: &Settings) -> Self {
        let get = |key: &str, max: u8| {
            settings
                .get(key)
                .and_then(|s| s.parse::<u8>().ok())
                .filter(|v| *v <= max)
                .unwrap_or(0)
        };
        let group = get("version", 11);
        let scene = get("scene", 4);
        let rate = get("interval", 2);
        Self(if group >= 9 {
            135 + (group - 9) * 15 + scene * 3 + rate
        } else if scene == 0 {
            108 + group * 3 + rate
        } else {
            group * 12 + (scene - 1) * 3 + rate
        })
    }

    /// Weighted order without replacement. Ignoring unavailable objects keeps
    /// the relative selection probabilities of all playable objects.
    pub fn choices(self, destination: u8, rng: &mut fastrand::Rng) -> Vec<Choice> {
        let mut pool: Vec<_> = pool(self.group(), destination).iter().collect();
        let mut ordered = Vec::with_capacity(pool.len() + 2);
        while !pool.is_empty() {
            let total: u32 = pool.iter().map(|e| e.weight).sum();
            if total == 0 {
                break;
            }
            let mut draw = rng.u32(..total);
            let Some(i) = pool.iter().position(|e| {
                if draw < e.weight {
                    true
                } else {
                    draw -= e.weight;
                    false
                }
            }) else {
                break;
            };
            let e = pool.swap_remove(i);
            ordered.push(Choice::new(e.id, e.gain));
        }
        ordered
    }

    pub fn prepare(self, nature: bool) -> Vec<String> {
        let (list, music) = QUEUES[self.group() as usize];
        list[if nature { 0 } else { music }..]
            .iter()
            .map(|s| s.to_string())
            .collect()
    }
}
#[cfg(test)]
fn tag(id: &str) -> i64 {
    i64::from_str_radix(&id[..12], 16).expect("validated catalog")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tags_are_unambiguous() {
        let mut seen = std::collections::BTreeMap::new();
        for entry in POOLS.iter().flat_map(|p| p.iter()) {
            if let Some(old) = seen.insert(tag(entry.id), entry.id) {
                assert_eq!(old, entry.id);
            }
        }
    }
    #[test]
    fn automatic_ranges() {
        for i in 0..27 {
            let auto = Rules(108 + i);
            assert!(auto.auto());
            assert_eq!(auto.group(), i / 3);
            assert_eq!(
                auto.gap(120000, 0.7),
                Rules(i / 3 * 12 + i % 3).gap(120000, 0.7)
            );
        }
    }
    #[test]
    fn extended_codes() {
        for g in 9..12 {
            for scene in 0..5 {
                for rate in 0..3 {
                    let r = Rules(135 + (g - 9) * 15 + scene * 3 + rate);
                    assert_eq!(r.group(), g);
                    assert_eq!(r.auto(), scene == 0);
                    assert_eq!(r.scene(), scene.saturating_sub(1));
                }
            }
        }
    }
    #[test]
    fn split_chicken() {
        for (r, group, gain) in [(117, 3, 0.8), (135, 9, 1.)] {
            assert!(Rules(r).auto());
            assert_eq!(Rules(r).group(), group);
            assert!(pool(group, 22).iter().all(|e| e.gain == gain));
            assert_eq!(Rules(r).gap(180000, 0.5), 600100);
        }
        for code in 138..150 {
            let r = Rules(code);
            assert_eq!(r.group(), 9);
            assert!(!r.auto());
            assert_eq!(r.scene(), (code - 138) / 3);
        }
    }
    #[test]
    fn known_music_has_headroom() {
        for e in pool(0, 0) {
            let gain = e.gain;
            assert!(gain > 0. && gain <= 1.);
            let row = include_str!("../rules/levels.tsv")
                .lines()
                .find(|l| l.starts_with(e.id))
                .unwrap();
            assert!(
                gain * row
                    .split_ascii_whitespace()
                    .nth(2)
                    .unwrap()
                    .parse::<f32>()
                    .unwrap()
                    <= 0.76001
            );
        }
    }
    #[test]
    fn intervals() {
        for i in 0..9 {
            let r = Rules(i * 12);
            assert_eq!(r.gap(180000, 0.), 600000);
            assert_eq!(
                r.gap(180000, 0.5),
                if matches!(i, 3 | 4) { 600100 } else { 900000 }
            );
            assert_eq!(Rules(i * 12 + 1).gap(200, 0.9), 600000);
            assert_eq!(Rules(i * 12 + 2).gap(0, 0.), 5000);
            assert_eq!(Rules(i * 12 + 3).gap(0, 0.), 1000);
            assert_eq!(Rules(i * 12 + 3).gap(0, 0.99999), 30000);
        }
    }
    #[test]
    fn pools() {
        for i in 0..12 {
            for s in 0..=crate::ambient::LAST {
                assert_eq!(!pool(i, s).is_empty(), crate::local::supports(i, s));
            }
        }
    }
    #[test]
    fn manifest_options_reach_all_versions_and_intervals() {
        let mut codes = std::collections::BTreeSet::new();
        for group in 0..12 {
            for scene in 0u8..5 {
                for rate in 0..3 {
                    let r = Rules::from_settings(&Settings::from([
                        ("version".into(), group.to_string()),
                        ("scene".into(), scene.to_string()),
                        ("interval".into(), rate.to_string()),
                    ]));
                    assert_eq!(r.group(), group);
                    assert_eq!(r.auto(), scene == 0);
                    assert_eq!(r.scene(), scene.saturating_sub(1));
                    codes.insert(r.0);
                }
            }
        }
        assert_eq!(codes.len(), 180);
    }
}
