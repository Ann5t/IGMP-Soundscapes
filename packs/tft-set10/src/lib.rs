//! A match evolves only at board events. No output device or audio buffers here.
pub mod rules;
pub mod sim;

use igmp_protocol::{
    Action, Batch, Bus, Choice, Display, Event, Input, Mode, Plan, Soundscape, Text,
};

#[derive(Default)]
pub struct Stage {
    match_plan: Option<sim::Plan>,
    seed: u64,
    began: u64,
    cursor: usize,
    origin: u64,
    late: bool,
    parts: [u8; 3],
    retry: bool,
}

fn en(key: u8) -> &'static str {
    match key {
        b'A' => "8-bit",
        b'B' => "Punk",
        b'C' => "Country",
        b'D' => "Disco",
        b'H' => "Heartsteel",
        b'I' => "ILLBEATS",
        b'J' => "Jazz",
        b'M' => "Maestro",
        b'P' => "Pentakill",
        b'T' => "True Damage",
        b'U' => "Hyperpop",
        b'0' => "Intro",
        k => rules::name(k),
    }
}

fn caption(parts: [u8; 3], name: fn(u8) -> &'static str) -> String {
    let labels = parts
        .into_iter()
        .filter(|&key| key != 0)
        .map(name)
        .collect::<Vec<_>>();
    labels.join(" / ")
}

fn beat(frame: u64, origin: u64, rate: u32, bpm: u64) -> u64 {
    let unit = u64::from(rate) * 60;
    origin + ((frame - origin) * bpm).div_ceil(unit) * unit / bpm
}

impl Stage {
    fn begin(&mut self, input: &Input) {
        let prior = self.match_plan.as_ref().map(|m| m.route);
        self.match_plan = Some(sim::simulate(self.seed, prior));
        self.seed = self.seed.wrapping_add(1);
        self.began = input.now_ms;
        self.origin = input.frame;
        self.cursor = 0;
        self.late = false;
    }
}

impl Soundscape for Stage {
    fn handle(&mut self, input: Input) -> Plan {
        let mut out = Plan::default();
        if matches!(input.event, Event::Checkpoint) {
            return out;
        }
        if matches!(input.event, Event::Unavailable { .. }) {
            self.retry = true;
            out.wake_ms = Some(2000);
            return out;
        }
        let retry = std::mem::take(&mut self.retry);
        if let Event::Open { seed, .. } = &input.event {
            self.seed = *seed;
        }
        if matches!(input.event, Event::Open { .. } | Event::Next)
            || self
                .match_plan
                .as_ref()
                .is_none_or(|p| input.now_ms - self.began >= u64::from(p.end) * 100)
        {
            self.begin(&input);
        }
        let plan = self.match_plan.as_ref().unwrap();
        let elapsed = input.now_ms - self.began;
        let first = self.cursor == 0;
        let start = self.cursor;
        while plan
            .events
            .get(self.cursor)
            .is_some_and(|e| u64::from(e.ds) * 100 <= elapsed)
        {
            self.cursor += 1;
        }
        let due = plan.events.get(self.cursor).map_or(plan.end, |e| e.ds);
        out.wake_ms = Some((u64::from(due) * 100).saturating_sub(elapsed).max(1));
        if start == self.cursor && !first && !retry {
            return out;
        }
        // A trace can have multiple board observations at the same timestamp.
        let event = self.cursor.checked_sub(1).map(|i| &plan.events[i]);
        let late = event.is_some_and(|e| e.late);
        let parts = event.map_or([0, b'0', 0], |e| e.parts);
        let round = event.map_or(11, |e| e.round);
        let scout = event.is_some_and(|e| e.visit);
        let reset = first || late != self.late;
        if reset {
            self.origin = input.frame
        }
        let at = beat(
            input.frame,
            self.origin,
            input.rate,
            if late { 180 } else { 140 },
        );
        let mut changes = Vec::new();
        let mut cancel = Vec::new();
        for (role, (&prev, key)) in self.parts.iter().zip(parts).enumerate() {
            if !retry && !reset && key == prev {
                continue;
            }
            let lane = format!("stem-{role}");
            cancel.push(Action::Cancel { lane: lane.clone() });
            let fade_frames = if !late && role == 0 {
                input.rate / 2
            } else {
                input.rate
            };
            if key == 0 {
                changes.push(Action::Stop {
                    lane,
                    fade_frames,
                    curve: vec![],
                });
            } else {
                let phase = if late { "late" } else { "early" };
                let stem = format!("{phase}-{}-{role}", key as char);
                let mut choices = vec![];
                if key != b'0' {
                    choices.push(Choice::new(format!("local-{stem}"), 0.32));
                }
                choices.push(Choice::new(format!("demo-{stem}"), 0.32));
                changes.push(Action::Play {
                    lane,
                    choices,
                    mode: Mode::Loop,
                    bus: Bus::Music,
                    offset_frames: at - self.origin,
                    fade_frames,
                    speed: 1.0,
                    balance: [1.; 2],
                    motion: vec![],
                    bed: None,
                });
            }
        }
        if !changes.is_empty() {
            out.batches.push(Batch {
                at_frame: input.frame,
                actions: cancel,
            });
            out.batches.push(Batch {
                at_frame: at,
                actions: changes,
            });
        }
        self.late = late;
        self.parts = parts;
        let phase = format!("S10 {}-{}", round / 10, round % 10);
        out.display = Some(Display {
            title: Text::new(caption(parts, en), caption(parts, rules::name)),
            detail: if scout {
                Text::new(format!("{phase} · Scout"), format!("{phase} · 观战"))
            } else {
                Text::new(&phase, &phase)
            },
            background: "stage".into(),
        });
        out
    }
}

igmp_protocol::export_soundscape!(Stage);

#[test]
fn the_title_contains_only_active_stems() {
    assert_eq!(caption([0, b'0', 0], en), "Intro");
    assert_eq!(caption([b'D', 0, b'H'], rules::name), "迪斯科 / 心之钢");
    assert_eq!(caption(*b"JJJ", en), "Jazz / Jazz / Jazz");
}

#[test]
fn frame_clock_is_relative_to_the_phase_not_rounded_blocks() {
    assert_eq!(beat(2400, 0, 24000, 180), 8000);
    assert_eq!(beat(9601, 9600, 24000, 140), 9600 + 10285);
    assert_eq!(beat(71999, 0, 24000, 140), 72000);
}
