use igmp_protocol::{Choice, Settings};

#[derive(PartialEq)]
struct Entry {
    id: &'static str,
    weight: u32,
    gain: f32,
    alternate: Option<(&'static str, f32)>,
}
struct Layer {
    id: &'static str,
    weight: u32,
    gain: f32,
    pitch: f32,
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
            let count = choices[at..]
                .iter()
                .take_while(|c| title(c) == Some(last))
                .count();
            choices[at..].rotate_left(count);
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

// These are separate saved fields in API 1. Keep the numeric preferences
// stable, without repacking their product into a single legacy byte.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rules {
    version: u8,
    location: u8,
    interval: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Special {
    Creative,
    Discs,
    End,
    Dragon,
    Credits,
    Underwater,
    DeepDark,
    NetherWastes,
    Crimson,
    SoulSand,
    Basalt,
}

impl Special {
    pub fn label(self) -> igmp_protocol::Text {
        let (en, zh) = match self {
            Self::Creative => ("Creative", "创造模式"),
            Self::Discs => ("Music discs", "音乐唱片"),
            Self::End => ("The End", "末地"),
            Self::Dragon => ("Ender dragon", "末影龙"),
            Self::Credits => ("End poem", "终末之诗"),
            Self::Underwater => ("Underwater", "水下"),
            Self::DeepDark => ("Deep dark", "深暗之域"),
            Self::NetherWastes => ("Nether wastes", "下界荒地"),
            Self::Crimson => ("Crimson forest", "绯红森林"),
            Self::SoulSand => ("Soul sand valley", "灵魂沙峡谷"),
            Self::Basalt => ("Basalt deltas", "玄武岩三角洲"),
        };
        igmp_protocol::Text::new(en, zh)
    }
}

impl Rules {
    pub fn special(self) -> Option<Special> {
        match self.location {
            13 => Some(Special::Creative),
            14 => Some(Special::Discs),
            15 => Some(Special::End),
            16 => Some(Special::Dragon),
            17 => Some(Special::Credits),
            18 => Some(Special::Underwater),
            19 => Some(Special::DeepDark),
            20 => Some(Special::NetherWastes),
            21 => Some(Special::Crimson),
            22 => Some(Special::SoulSand),
            23 => Some(Special::Basalt),
            _ => None,
        }
    }
    pub fn auto(self) -> bool {
        matches!(self.location, 0 | 13 | 14)
    }
    pub fn group(self) -> u8 {
        // 1.21.6 and 1.21.7–10 differ only in their playable discs.
        if self.version == 12 { 4 } else { self.version }
    }
    pub fn scene(self) -> u8 {
        match self.location {
            1..=12 => self.location - 1,
            15..=23 => 1, // no overworld clock, weather or creatures
            _ => 0,
        }
    }
    pub fn same_edition(self, other: Self) -> bool {
        self.version == other.version
    }

    pub fn same_pool(self, previous_group: u8, sound: u8) -> bool {
        previous_group == self.group() || pool(previous_group, sound) == pool(self.group(), sound)
    }

    pub fn menu(self) -> bool {
        self.location == 2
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
        match self.special() {
            Some(Special::Dragon | Special::Credits) => return (0, 0),
            // Replacing a disc is a manual action in the game. Leave a short
            // pause between discs in this opt-in listening mode.
            Some(Special::Discs) => return (100, 100),
            Some(Special::End) => {
                return match self.interval {
                    2 => (100, 100),
                    1 => (6000, 12000),
                    _ => (6000, 24000),
                };
            }
            _ => {}
        }
        match (self.menu(), self.interval) {
            (_, 2) => (100, 100),
            (true, _) => (20, 600),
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
        Self {
            version: get("version", 12),
            location: get("scene", 23),
            interval: get("interval", 2),
        }
    }

    fn special_pool(self, kind: Special) -> &'static [Entry] {
        SPECIAL[self.version as usize * SCORES + kind as usize]
    }
    fn music_pool(self, destination: u8) -> &'static [Entry] {
        if destination < 12
            && let Some(kind) = self.special()
        {
            self.special_pool(kind)
        } else {
            pool(self.group(), destination)
        }
    }

    /// Weighted order without replacement. Ignoring unavailable objects keeps
    /// the relative selection probabilities of all playable objects.
    pub fn choices(self, destination: u8, rng: &mut fastrand::Rng) -> Vec<Choice> {
        let mut pool: Vec<_> = self.music_pool(destination).iter().collect();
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
            if let Some((id, gain)) = e.alternate {
                ordered.push(Choice::new(id, gain));
            }
        }
        ordered
    }

    pub fn sound_layer(self, index: usize) -> (Choice, f32) {
        let list = self.layers(index);
        let mut cursor = fastrand::u32(..list.iter().map(|l| l.weight).sum::<u32>());
        for l in list {
            if cursor < l.weight {
                return (Choice::new(l.id, l.gain), l.pitch);
            }
            cursor -= l.weight;
        }
        unreachable!("validated non-empty layer")
    }
    pub fn modern_effects(self) -> bool {
        !matches!(self.version, 7 | 8 | 11)
    }
    fn layers(self, index: usize) -> &'static [Layer] {
        let epoch = usize::from(self.modern_effects());
        LAYERS[epoch * 16 + index]
    }
    pub fn layer_start(self) -> Option<usize> {
        match self.special() {
            Some(Special::Underwater) => Some(0),
            Some(Special::NetherWastes) => Some(4),
            Some(Special::Crimson) => Some(7),
            Some(Special::SoulSand) => Some(10),
            Some(Special::Basalt) => Some(13),
            _ => None,
        }
    }
    pub fn prepare(self, nature: bool) -> Vec<String> {
        let (list, music) = QUEUES[self.group() as usize];
        if let Some(kind) = self.special() {
            let mut assets = Vec::new();
            if nature {
                if let Some(start) = self.layer_start() {
                    let count = if start == 0 { 4 } else { 3 };
                    for index in start..start + count {
                        for item in self.layers(index) {
                            if !assets.iter().any(|k| k == item.id) {
                                assets.push(item.id.to_owned());
                            }
                        }
                    }
                } else if kind == Special::DeepDark {
                    assets.extend(
                        pool(self.group(), crate::ambient::CAVE)
                            .iter()
                            .map(|e| e.id.to_owned()),
                    );
                } else if matches!(kind, Special::Creative | Special::Discs) {
                    assets.extend(list[..music].iter().map(|s| s.to_string()));
                }
            }
            assets.extend(
                self.special_pool(kind)
                    .iter()
                    .map(|entry| entry.id.to_owned()),
            );
            return assets;
        }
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
        for entry in POOLS.iter().chain(SPECIAL).flat_map(|p| p.iter()) {
            if let Some(old) = seen.insert(tag(entry.id), entry.id) {
                assert_eq!(old, entry.id);
            }
        }
    }

    #[test]
    fn every_edition_draws_once_and_prefetches_only_the_preferred_recording() {
        use std::collections::{BTreeMap, BTreeSet};
        let variants: BTreeMap<_, _> = include_str!("../rules/recordings.tsv")
            .lines()
            .map(|row| {
                let mut r = row.split_ascii_whitespace();
                let best = r.next().unwrap();
                let spare = r.next().unwrap();
                assert!(
                    r.next().unwrap().parse::<u32>().unwrap() > r.next().unwrap().parse().unwrap()
                );
                (best, spare)
            })
            .collect();
        let backup: BTreeSet<_> = variants.values().copied().collect();
        let mut seen = BTreeSet::new();
        for version in 0..=12 {
            for location in 1..=23 {
                let r = Rules {
                    version,
                    location,
                    ..Rules::default()
                };
                let queue = r.prepare(true);
                assert!(!queue.iter().any(|id| backup.contains(id.as_str())));
                let options = r.choices(r.scene(), &mut fastrand::Rng::with_seed(29));
                let mut files = options.iter();
                let mut selected = BTreeSet::new();
                while let Some(best) = files.next() {
                    let name = title(best).unwrap();
                    assert!(selected.insert(name));
                    assert!(queue.contains(&best.asset));
                    if let Some(&id) = variants.get(best.asset.as_str()) {
                        let alt = files.next().unwrap();
                        assert_eq!(alt.asset, id);
                        assert_eq!(title(alt), Some(name));
                        assert!(!queue.contains(&alt.asset));
                        seen.insert(id);
                    }
                }
                assert_eq!(selected.len(), r.music_pool(r.scene()).len());
            }
        }
        assert_eq!(seen, backup);
    }

    #[test]
    fn preferred_source_can_be_older_or_newer_and_skips_as_one_song() {
        for group in [0, 7] {
            let r = Rules {
                version: group,
                ..Rules::default()
            };
            let options = r.choices(0, &mut fastrand::Rng::with_seed(7));
            for (name, primary, spare) in [
                ("Featherfall", "c497c8c1", "0c62057c"),
                ("Sweden", "be9b1492", "14ae57a6"),
            ] {
                let mut last = LastTrack {
                    title: Some(name),
                    preview: 1,
                };
                let skipped = last.select(options.clone(), 1, true);
                let end = skipped.len() - 2;
                assert!(skipped[end - 2].asset.starts_with(primary));
                assert!(skipped[end - 1].asset.starts_with(spare));
                assert_ne!(title(&skipped[0]), Some(name));
            }
        }
    }
    #[test]
    fn split_chicken() {
        for (group, gain) in [(3, 0.8), (9, 1.)] {
            let r = Rules {
                version: group,
                ..Rules::default()
            };
            assert!(r.auto());
            assert!(pool(group, 22).iter().all(|e| e.gain == gain));
            assert_eq!(r.gap(180000, 0.5), 600100);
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
        for i in 0..13 {
            let r = Rules {
                version: i,
                location: 1,
                interval: 0,
            };
            assert_eq!(r.gap(180000, 0.), 600000);
            assert_eq!(
                r.gap(180000, 0.5),
                if matches!(i, 3 | 4 | 9 | 12) {
                    600100
                } else {
                    900000
                }
            );
            assert_eq!(Rules { interval: 1, ..r }.gap(200, 0.9), 600000);
            assert_eq!(Rules { interval: 2, ..r }.gap(0, 0.), 5000);
            assert_eq!(Rules { location: 2, ..r }.gap(0, 0.), 1000);
            assert_eq!(Rules { location: 2, ..r }.gap(0, 0.99999), 30000);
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
        for group in 0..13 {
            for scene in 0u8..24 {
                for rate in 0..3 {
                    let r = Rules::from_settings(&Settings::from([
                        ("version".into(), group.to_string()),
                        ("scene".into(), scene.to_string()),
                        ("interval".into(), rate.to_string()),
                    ]));
                    assert_eq!(r.group(), if group == 12 { 4 } else { group });
                    assert_eq!(r.auto(), matches!(scene, 0 | 13 | 14));
                    assert_eq!(r.special().is_some(), scene >= 13);
                    if scene <= 12 {
                        assert_eq!(r.scene(), scene.saturating_sub(1));
                    }
                    let songs = r.music_pool(r.scene());
                    assert!(!songs.is_empty());
                    let queued = r.prepare(false);
                    assert!(
                        songs
                            .iter()
                            .all(|entry| queued.iter().any(|id| id == entry.id))
                    );
                    codes.insert(r);
                }
            }
        }
        assert_eq!(codes.len(), 13 * 24 * 3);
    }
}
