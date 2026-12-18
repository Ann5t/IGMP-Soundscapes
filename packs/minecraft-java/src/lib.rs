//! World simulation, track selection and all game-specific sound decisions.
pub mod ambient;
pub mod local;
mod music;
mod world;

use ambient::{ABOVE, Planner, RAIN, THUNDER, WATER, rain};
use igmp_protocol::*;
use local::{BAT, COW, FIRE, IMPACT, LAVA, POP, RABBIT, SHEEP};
use music::Rules;
use world::World;

#[derive(Default)]
pub struct Landscape {
    world: Option<World>,
    rules: Rules,
    planner: Planner,
    rain: u8,
    nature: bool,
    music_rng: fastrand::Rng,
    began: u64,
    next: Option<u64>,
    wake_at: Option<u64>,
    saved_at: u64,
    shown: Option<i32>,
}

fn display(code: i32) -> Display {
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
    let en = [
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
    ][scene];
    let zh = [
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
    ][scene];
    let detail = if scene == 1 {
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
        if let Event::Open { seed, state, .. } = &input.event {
            *self = Self::default();
            // Keep the track lottery and its gap independent of local sound activity.
            self.music_rng = fastrand::Rng::with_seed(*seed);
            fastrand::seed(self.music_rng.u64(..));
            self.world = Some(World::restore(state.as_deref(), *seed));
        }
        if let Event::Unavailable { lanes } = &input.event {
            if lanes.iter().any(|v| v == "music") {
                self.next = Some(now.saturating_add(2000));
            }
            if lanes.iter().any(|v| v == "rain") {
                self.rain = 0;
            }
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
        let world = self.world.as_mut().expect("open first");
        if let Event::Open { settings, .. } | Event::Change { settings } = &input.event {
            let rules = Rules::from_settings(settings);
            let nature = rules.scene() != 1 && settings.get("nature").is_none_or(|v| v != "off");
            let prepare = matches!(input.event, Event::Open { .. })
                || self.rules.group() != rules.group()
                || self.nature != nature;
            // Clamp the existing countdown. Do not re-roll it on a setting
            // change, delay a sooner start, or interrupt a playing track.
            if let Some(next) = &mut self.next {
                *next = (*next).min(now.saturating_add(rules.max_gap_ms()));
            }
            if self.nature && !nature {
                self.planner = Planner::default();
                for kind in WATER..=local::LAST {
                    actions.push(Action::Stop {
                        lane: format!("source-{kind}"),
                        fade_frames: input.rate / 8,
                        curve: vec![],
                    });
                }
            }
            self.rules = rules;
            self.nature = nature;
            world.apply(now, rules);
            if prepare {
                plan.prepare = rules.prepare(nature);
                let n = if nature { local::LAST } else { 0 };
                let backups = [1, 2]
                    .into_iter()
                    .chain(RAIN..=n)
                    .map(|k| format!("preview-{k}"));
                plan.prepare.splice(..0, backups);
            }
        }
        let place = world.environment(now, self.rules);
        let checkpoint = matches!(input.event, Event::Checkpoint);
        let snapshot = world.snapshot(self.rules);
        if checkpoint || self.shown != Some(snapshot) || now.saturating_sub(self.saved_at) >= 60000
        {
            plan.state = Some(world.checkpoint());
            self.saved_at = now;
        }
        if checkpoint {
            return plan;
        }
        if self.shown != Some(snapshot) {
            plan.display = Some(display(snapshot));
            self.shown = Some(snapshot);
        }
        if matches!(&input.event,Event::Ended{lane} if lane=="music") {
            let gap = self
                .rules
                .gap(now.saturating_sub(self.began), self.music_rng.f64());
            self.next = Some(now.saturating_add(gap));
        }
        if matches!(input.event, Event::Open { .. } | Event::Next)
            || self.next.is_some_and(|t| t <= now)
        {
            self.next = None;
            self.began = now;
            let mut choices = self.rules.choices(place.scene, &mut self.music_rng);
            choices.push(Choice::new("personal", 1.));
            choices.push(Choice::new(
                format!("preview-{}", self.music_rng.u8(1..=2)),
                1.,
            ));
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
        let mut wait = self.next.map(|t| t - now);
        let mut rain = 0;
        if place.scene != 1 {
            let mut due = place.until;
            if self.nature {
                let frame = self.planner.poll(place);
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
        if self.rain != rain {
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
        self.wake_at = wait.map(|ms| now.saturating_add(ms));
        plan.wake_ms = wait;
        if !actions.is_empty() {
            plan.batches.push(Batch {
                at_frame: input.frame,
                actions,
            });
        }
        plan
    }
}
igmp_protocol::export_soundscape!(Landscape);

#[cfg(test)]
mod tests;
