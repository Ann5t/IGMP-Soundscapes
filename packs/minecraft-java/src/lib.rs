//! World simulation, track selection and all game-specific sound decisions.
pub mod ambient;
mod explorer;
pub mod local;
mod music;
mod world;
mod zone;

use ambient::{ABOVE, Planner, RAIN, THUNDER, WATER, rain};
use igmp_protocol::*;
use local::{BAT, COW, FIRE, IMPACT, LAVA, POP, RABBIT, SHEEP};
use music::{Rules, Special};
use world::World;

#[derive(Default)]
pub struct Landscape {
    world: Option<World>,
    rules: Rules,
    planner: Planner,
    steps: explorer::sounds::Footsteps,
    following: bool,
    activity: Option<(&'static str, &'static str)>,
    zone: zone::Zone,
    rain: u8,
    nature: bool,
    music_rng: fastrand::Rng,
    track: music::LastTrack,
    menu: Option<PendingMenu>,
    began: u64,
    next: Option<u64>,
    wake_at: Option<u64>,
    saved_at: u64,
    shown: Option<(i32, u8)>,
    before: Mix,
    retry: bool,
    retry_skip: bool,
}

/// Only these output decisions need to be restored if a batch is rejected.
/// Do not rewind the world clock or replay one-shots.
#[derive(Clone, Copy, Default)]
struct Mix {
    rules: Rules,
    nature: bool,
    menu_music: bool,
    track: music::LastTrack,
    music_seed: u64,
    skipped: bool,
    rain: u8,
}

struct PendingMenu {
    at: u64,
    rules: Rules,
    gap_end: Option<u64>,
}

impl Landscape {
    fn selection(&mut self, event: &Event, now: u64) -> Option<(Rules, bool)> {
        match event {
            Event::Open { settings, .. } | Event::Change { settings } => {
                let rules = Rules::from_settings(settings);
                if !rules.menu() || self.rules.menu() || matches!(event, Event::Open { .. }) {
                    self.menu = None;
                    let nature = (rules.scene() != 1
                        || rules.layer_start().is_some()
                        || rules.special() == Some(Special::DeepDark))
                        && settings.get("nature").is_none_or(|v| v != "off");
                    return Some((rules, nature));
                }
                // Earlier clients cycle through Menu on the way to Forest.
                // Hold the current mix briefly so a second tap can pass through
                // without redrawing the next song or restarting the rain.
                let pending = self.menu.get_or_insert_with(|| {
                    let mut rng =
                        fastrand::Rng::with_seed(self.music_rng.get_seed().rotate_left(17) ^ now);
                    let delay = if self.next.is_some() {
                        250
                    } else {
                        (rng.u64(0..=10) * 50).max(250)
                    };
                    PendingMenu {
                        at: now.saturating_add(delay),
                        rules,
                        gap_end: self.next,
                    }
                });
                pending.rules = rules;
                // The limit is measured from the tap, not the end of the grace period.
                if let Some(end) = &mut pending.gap_end {
                    *end = (*end).min(now.saturating_add(rules.max_gap_ms()));
                    pending.at = pending.at.min(*end);
                }
            }
            Event::Checkpoint => return None,
            _ => {}
        }
        if let Some(p) = &self.menu
            && (p.at <= now || matches!(event, Event::Next))
        {
            let rules = p.rules;
            self.next = Some(p.gap_end.unwrap_or(now));
            self.menu = None;
            return Some((rules, false));
        }
        None
    }
}

fn display(code: i32, destination: u8) -> Display {
    let scene = ((code - 1000) / 100) as usize;
    let period = (code / 10 % 10) as usize;
    let weather = match scene {
        3 => 5,
        8 | 9 if code % 10 != 0 => 4,
        10 | 11 if code % 10 != 0 => 3,
        _ => (code % 10) as usize,
    };
    let bg = match weather {
        1 => "rain",
        2 => "storm",
        _ => ["noon", "lake", "night", "dawn"][period],
    };
    let names_en = [
        "Plains",
        "Menu",
        "Forest",
        "Lush caves",
        "Meadow",
        "Cherry grove",
        "Swamp",
        "Jungle",
        "Desert",
        "Badlands",
        "Grove",
        "Snowy slopes",
    ];
    let names_zh = [
        "平原",
        "菜单",
        "森林",
        "繁茂洞穴",
        "草甸",
        "樱花林",
        "沼泽",
        "丛林",
        "沙漠",
        "恶地",
        "雪林",
        "积雪山坡",
    ];
    let (en, zh) = (names_en[scene], names_zh[scene]);
    let to = usize::from(destination);
    let detail = if scene != to {
        Text::new(
            format!("{en} to {}", names_en[to]),
            format!("{zh} · 前往{}", names_zh[to]),
        )
    } else if scene == 1 {
        Text::new(en, zh)
    } else {
        Text::new(
            [
                en,
                ["Day", "Dusk", "Night", "Dawn"][period],
                ["Clear", "Rain", "Storm", "Snow", "Overcast", "Underground"][weather],
            ]
            .join(" · "),
            [
                zh,
                ["白天", "日落", "夜晚", "日出"][period],
                ["晴", "雨", "雷暴", "雪", "阴", "地下"][weather],
            ]
            .join(" · "),
        )
    };
    Display {
        title: Text::default(),
        detail,
        background: bg.into(),
    }
}

fn shot(rules: Rules, kind: u8, balance: [f32; 2], motion: Vec<[f32; 2]>) -> Action {
    let mut choices = rules.choices(kind, &mut fastrand::Rng::new());
    let volume = match kind {
        THUNDER => 10000.,
        IMPACT => 2.,
        BAT => 0.1,
        COW => 0.4,
        LAVA | POP => 0.2 + fastrand::f32() * 0.2,
        _ => 1.,
    };
    for c in &mut choices {
        c.gain = (volume * c.gain).clamp(0., 1.) * 0.23;
        c.trim = Some(Trim {
            ceiling: match kind {
                THUNDER | IMPACT | ambient::CAVE => 0.085,
                FIRE | WATER => 0.06,
                _ => 0.08,
            },
            attack_ms: 3,
            release_ms: 15,
        });
    }
    choices.push(Choice::new(format!("preview-{kind}"), 1.));
    let speed = match kind {
        FIRE => 0.6 + fastrand::f32() * 0.7,
        LAVA | POP => 0.9 + fastrand::f32() * 0.15,
        BAT => 0.95 * (1. + (fastrand::f32() - fastrand::f32()) * 0.2),
        IMPACT => 0.5 + fastrand::f32() * 0.2,
        SHEEP..=RABBIT => 1. + (fastrand::f32() - fastrand::f32()) * 0.2,
        WATER => fastrand::f32() + 0.5,
        THUNDER => 0.8 + fastrand::f32() * 0.2,
        _ => 1.,
    };
    Action::Play {
        lane: format!("source-{kind}"),
        choices,
        mode: Mode::Shot,
        bus: Bus::Effects,
        offset_frames: 0,
        fade_frames: 0,
        speed,
        balance,
        motion,
        bed: None,
    }
}

fn rain_action(rules: Rules, kind: u8, rate: u32) -> Action {
    let mut choices = rules.choices(kind, &mut fastrand::Rng::new());
    let above = kind == ABOVE;
    for c in &mut choices {
        c.gain *= if above { 0.045 } else { 0.085 };
    }
    choices.push(Choice::new(format!("preview-{kind}"), 1.));
    let mut starts = Vec::new();
    let mut counter = 0;
    for tick in 0..240 {
        if fastrand::u8(..3) < counter {
            starts.push(tick * rate / 20);
            counter = 0;
        } else {
            counter += 1;
        }
    }
    Action::Play {
        lane: "rain".into(),
        choices,
        mode: Mode::Loop,
        bus: Bus::Effects,
        offset_frames: 0,
        fade_frames: rain::ATTACK_MS * rate / 1000,
        speed: if above { 0.5 } else { 1. },
        balance: [1.; 2],
        motion: vec![],
        bed: Some(Bed {
            length: rate * 12,
            starts,
            join: rate / 10,
            target_rms: if above { 0.004 } else { 0.007 },
            ceiling: if above { 0.035 } else { 0.045 },
        }),
    }
}

impl Soundscape for Landscape {
    fn handle(&mut self, input: Input) -> Plan {
        let mut plan = Plan::default();
        let mut actions = vec![];
        let now = input.now_ms;
        if let Event::Open {
            seed,
            state,
            settings,
        } = &input.event
        {
            *self = Self::default();
            // Keep the track lottery and its gap independent of local sound activity.
            self.music_rng = fastrand::Rng::with_seed(*seed);
            fastrand::seed(self.music_rng.u64(..));
            self.world = Some(World::start(state.as_deref(), *seed, settings));
            if settings.get("opening").is_some_and(|v| v == "original") {
                // The initial 100 ticks are capped by the current cue.
                let delay = Rules::from_settings(settings).max_gap_ms().min(5000);
                self.next = Some(now.saturating_add(delay));
            }
        }
        if let Event::Unavailable { lanes } = &input.event
            && !self.zone.unavailable(now, lanes)
        {
            if lanes.iter().any(|v| v == "music") {
                // Reuse the draw for a rejected cue. Keep the world running
                // and consult the current pool if the listener has moved.
                self.music_rng = fastrand::Rng::with_seed(self.before.music_seed);
                self.retry_skip = self.before.skipped;
                self.next = Some(now.saturating_add(2000));
            }
            self.rain = self.before.rain;
            self.track = self.before.track;
            self.shown = None;
            self.retry = true;
            // A failed batch replaces the whole alarm. Respect any earlier
            // song or weather transition while retrying the missing voices.
            let due = self
                .wake_at
                .filter(|&at| at > now)
                .into_iter()
                .chain(self.next)
                .min()
                .unwrap_or(u64::MAX);
            plan.wake_ms = Some(due.saturating_sub(now).clamp(1, 2000));
            return plan;
        }
        if matches!(input.event, Event::Checkpoint) {
            let world = self.world.as_mut().expect("open first");
            world.environment(now, self.rules);
            plan.state = Some(world.checkpoint());
            self.saved_at = now;
            return plan;
        }
        if !std::mem::take(&mut self.retry) {
            self.before = Mix {
                rules: self.rules,
                nature: self.nature,
                menu_music: self.rules.menu() && self.next.is_none(),
                track: self.track,
                music_seed: self.music_rng.get_seed(),
                skipped: false,
                rain: self.rain,
            };
        }
        let selection = self.selection(&input.event, now);
        let world = self.world.as_mut().expect("open first");
        let was_following = self.following;
        let mut switch_score = false;
        if let Some((rules, nature)) = selection {
            // Ordinary moves keep the current track. Special scores require
            // an explicit choice and never come up while roaming.
            switch_score = rules.special() != self.rules.special()
                || (rules.special().is_some() && !rules.same_edition(self.rules));
            if switch_score && !matches!(input.event, Event::Open { .. }) {
                self.next = Some(now);
                self.shown = None;
            }
            if self.rules.menu() && !rules.menu() && self.next.is_none() {
                let gap = self
                    .rules
                    .leaving_menu_ms(now.saturating_sub(self.began), &mut self.music_rng);
                self.next = Some(now.saturating_add(gap));
            }
            // A change during a gap can shorten it but never postpone it.
            if let Some(next) = &mut self.next {
                *next = (*next).min(now.saturating_add(rules.max_gap_ms()));
            }
            self.rules = rules;
            self.nature = nature;
            world.apply(now, rules);
            self.following = rules.auto()
                && rules.special().is_none()
                && match &input.event {
                    Event::Open { settings, .. } | Event::Change { settings } => {
                        settings.get("player").is_none_or(|s| s != "off")
                    }
                    _ => false,
                };
            world.follow(self.following);
        }
        if self.before.menu_music && !self.rules.menu() && !switch_score {
            actions.push(Action::Stop {
                lane: "music".into(),
                fade_frames: input.rate / 10,
                curve: vec![],
            });
        }
        if self.before.nature
            && self.before.rules.scene() != 1
            && (!self.nature || self.rules.scene() == 1)
        {
            for kind in WATER..=local::LAST {
                actions.push(Action::Stop {
                    lane: format!("source-{kind}"),
                    fade_frames: input.rate / 8,
                    curve: vec![],
                });
            }
        }
        if matches!(input.event, Event::Open { .. })
            || !self.before.rules.same_edition(self.rules)
            || self.before.rules.special() != self.rules.special()
            || self.before.nature != self.nature
            || was_following != self.following && self.nature
        {
            plan.prepare = self.rules.prepare(self.nature);
            if self.following && self.nature {
                // Prioritize the first song, then these small action clips.
                plan.prepare
                    .splice(..0, explorer::sounds::resources(self.rules.group()));
            }
            let n = if self.nature && self.rules.scene() != 1 {
                local::LAST
            } else {
                0
            };
            if self.nature && self.rules.special() == Some(Special::DeepDark) {
                plan.prepare.push(format!("preview-{}", ambient::CAVE));
            }
            let backups = [1, 2]
                .into_iter()
                .chain(RAIN..=n)
                .map(|k| format!("preview-{k}"));
            plan.prepare.splice(..0, backups);
        }
        let target = world.environment(now, self.rules);
        let (place, environment) = self.planner.advance(target, self.nature);
        let snapshot = (world.snapshot(place.scene), target.scene);
        if self.shown != Some(snapshot) || now.saturating_sub(self.saved_at) >= 60000 {
            plan.state = Some(world.checkpoint());
            self.saved_at = now;
        }
        let activity = world.player().map(|p| p.label());
        if self.shown != Some(snapshot) || self.activity != activity {
            let mut screen = display(snapshot.0, snapshot.1);
            self.activity = activity;
            if let Some((en, zh)) = activity
                && place.scene == target.scene
            {
                screen.detail.en.push_str(&format!(" · {en}"));
                screen.detail.zh.push_str(&format!(" · {zh}"));
            }
            if let Some(kind) = self.rules.special() {
                let label = kind.label();
                if matches!(kind, Special::Creative | Special::Discs) {
                    screen.detail = Text::new(
                        format!("{} · {}", label.en, screen.detail.en),
                        format!("{} · {}", label.zh, screen.detail.zh),
                    );
                } else {
                    screen.background = "night".into();
                    screen.detail = label;
                }
            }
            plan.display = Some(screen);
            self.shown = Some(snapshot);
        }
        if self.next.is_none() && matches!(&input.event, Event::Ended { lane } if lane == "music") {
            let gap = self
                .rules
                .gap(now.saturating_sub(self.began), self.music_rng.f64());
            self.next = Some(now.saturating_add(gap));
        }
        if (matches!(input.event, Event::Open { .. }) && self.next.is_none())
            || matches!(input.event, Event::Next)
            || self.next.is_some_and(|t| t <= now)
        {
            self.next = None;
            self.began = now;
            self.before.music_seed = self.music_rng.get_seed();
            self.before.skipped =
                std::mem::take(&mut self.retry_skip) || matches!(input.event, Event::Next);
            let choices = self.track.select(
                self.rules.choices(place.scene, &mut self.music_rng),
                self.music_rng.u8(1..=2),
                self.before.skipped,
            );
            // A cold start can be playing a short preview, just like a
            // score change. Move the chosen song within this set only.
            if !plan.prepare.is_empty()
                && let Some(first) = choices.first()
                && let Some(at) = plan.prepare.iter().position(|id| *id == first.asset)
            {
                plan.prepare[..=at].rotate_right(1);
            }
            actions.push(Action::Play {
                lane: "music".into(),
                choices,
                mode: Mode::Track,
                bus: Bus::Music,
                offset_frames: 0,
                fade_frames: input.rate / 10,
                speed: 1.,
                balance: [1.; 2],
                motion: vec![],
                bed: None,
            });
        }
        let mut wait = self
            .next
            .into_iter()
            .chain(self.menu.as_ref().map(|m| m.at))
            .min()
            .map(|t| t - now);
        let mut rain = 0;
        if place.scene != 1 {
            let mut due = place.until;
            if let Some(frame) = environment {
                rain = frame.rain;
                due = frame.wait;
                for (i, &gain) in frame.gains.iter().enumerate() {
                    if frame.shots & (1 << i) != 0 {
                        let motion =
                            frame.motion[i].map_or_else(Vec::new, |m| m.keyframes(frame.remaining));
                        actions.push(shot(self.rules, WATER + i as u8, gain, motion));
                    }
                }
            }
            wait = Some(due.max(1).min(wait.unwrap_or(u64::MAX)));
        }
        if self.rain != rain
            || (rain != 0 && !self.rules.same_pool(self.before.rules.group(), rain))
        {
            if self.rain != 0 {
                actions.push(Action::Stop {
                    lane: "rain".into(),
                    fade_frames: rain::duration_ms(self.rain, rain != 0) * input.rate / 1000,
                    curve: if rain == 0 {
                        rain::RELEASE.to_vec()
                    } else {
                        vec![]
                    },
                });
            }
            if matches!(rain, RAIN | ABOVE) {
                actions.push(rain_action(self.rules, rain, input.rate));
            }
            self.rain = rain;
        }
        if let Some(due) = self
            .zone
            .step(self.rules, self.nature, now, input.rate, &mut actions)
        {
            wait = Some(wait.map_or(due, |ms| ms.min(due)));
        }
        if let Some(due) = self.steps.queue(
            world.player().filter(|_| self.nature),
            self.rules.group(),
            &input,
            &mut plan,
            &mut actions,
        ) {
            wait = Some(wait.map_or(due, |ms| ms.min(due)));
        }
        self.wake_at = wait.map(|ms| now.saturating_add(ms));
        plan.wake_ms = wait;
        if !actions.is_empty() {
            plan.batches.insert(
                0,
                Batch {
                    at_frame: input.frame,
                    actions,
                },
            );
        }
        plan
    }
}
igmp_protocol::export_soundscape!(Landscape);

#[cfg(test)]
mod tests;
