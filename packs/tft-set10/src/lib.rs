//! A match advances only on board, presentation and music events.
//! The API 1 host owns the device, pause clock and sample rendering.
pub mod rules;
mod score;
pub mod sim;
pub use score::Bridge;

use igmp_protocol::{
    Action, Batch, Bus, Choice, Display, Event, Input, Mode, Plan, Soundscape, Text,
};
use rules::{INTRO, Parts};
use score::{Clock, Cue, Mark, Swap};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Carousel {
    Waiting,
    NextUp,
    Picking,
    Picked,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Planning,
    Augment,
    Combat,
    Result(u8),
}

#[derive(Default)]
pub struct Stage {
    corpus: Option<sim::Corpus>,
    upcoming: Option<sim::Match>,
    drafts: Vec<sim::Draft>,
    phase: Phase,
    fading: bool,
    previous: Option<usize>,
    seed: u64,
    start: u64,
    end: u64,
    marks: Vec<Mark>,
    cursor: usize,
    retry: bool,
    clock: Clock,
    level: f32,
    low_pass: bool,
    carousel: Option<Carousel>,
    pickup: Option<Bridge>,
    eliminated_at: Option<u64>,
    slots: [bool; 3],
    target: Parts,
    visible: Parts,
    status: (u8, bool),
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

fn lanes(role: usize, slot: bool) -> [String; 2] {
    let bank = if slot { "-b" } else { "" };
    ["l", "r"].map(|side| format!("stem-{role}{bank}-{side}"))
}

fn stop(lane: String, fade_frames: u32, curve: &[f32]) -> Action {
    Action::Stop {
        lane,
        fade_frames,
        curve: curve.to_vec(),
    }
}

// Both lanes first read their own channel of the same native-rate WAV.
// Keep paired and mono PCM imports usable when a WAV is missing or bad.
fn choices(name: &str, side: usize, gain: f32, fallback: Choice, opening: bool) -> Vec<Choice> {
    let ears = ["l", "r"];
    let order = [ears[side], ears[1 - side]];
    let local = |id: &str| order.map(|ch| Choice::new(format!("local-{id}-{ch}"), gain));
    let wave = |id: &str| Choice::new(format!("local-{id}-wav"), gain);
    let mut files = Vec::with_capacity(if opening { 8 } else { 5 });
    if opening {
        files.push(wave("opening"));
        files.extend(local("opening"));
    }
    files.push(wave(name));
    files.extend(local(name));
    files.push(Choice::new(format!("local-{name}"), gain));
    files.push(fallback);
    files
}

fn play(
    lane: String,
    choices: Vec<Choice>,
    mode: Mode,
    side: usize,
    offset_frames: u64,
    fade_frames: u32,
) -> Action {
    Action::Play {
        lane,
        choices,
        mode,
        bus: Bus::Music,
        offset_frames,
        fade_frames,
        speed: 1.0,
        balance: if side == 0 { [1., 0.] } else { [0., 1.] },
        motion: vec![],
        bed: None,
    }
}

fn push(plan: &mut Plan, at: u64, cmd: Action) {
    let batches = &mut plan.batches;
    match batches.binary_search_by_key(&at, |b| b.at_frame) {
        Ok(i) => batches[i].actions.push(cmd),
        Err(i) => batches.insert(
            i,
            Batch {
                at_frame: at,
                actions: vec![cmd],
            },
        ),
    }
}

fn shot(plan: &mut Plan, at: u64, name: &str, fallback: &str) {
    // Shots can share a lane. One cancel/stop covers both ears on Next.
    for side in 0..2 {
        let files = choices(name, side, 0.20, Choice::new(fallback, 0.32), false);
        push(
            plan,
            at,
            play("bridge".into(), files, Mode::Shot, side, 0, 0),
        );
    }
}

fn clear(plan: &mut Plan, at: u64, fade: u32, curve: &[f32], cancel_at: Option<u64>) {
    let lanes = (0..3)
        .flat_map(|r| {
            [false, true]
                .into_iter()
                .flat_map(move |slot| lanes(r, slot))
        })
        .chain(std::iter::once("bridge".to_owned()));
    for key in lanes {
        if let Some(now) = cancel_at {
            push(plan, now, Action::Cancel { lane: key.clone() });
        }
        push(plan, at, stop(key, fade, curve));
    }
}

impl Stage {
    fn begin(&mut self, input: &Input) {
        let corpus = self.corpus.get_or_insert_with(sim::Corpus::default);
        let game = corpus.open(self.seed, self.previous);
        self.previous = Some(game.route);
        self.seed = self.seed.wrapping_add(1);
        self.start = input.frame;
        self.end = u64::MAX;
        let (events, boundary) = game.opening();
        self.marks = score::compile(events, boundary, input.rate);
        self.upcoming = Some(game);
        self.drafts.clear();
        self.fading = false;
        self.phase = Phase::Planning;
        self.eliminated_at = None;
        self.cursor = 0;
        self.clock = Clock::default();
        self.pickup = None;
        self.level = 1.;
        self.carousel = None;
        self.slots = [false; 3];
        self.target = INTRO;
        self.visible = INTRO;
        self.status = (11, false);
    }

    fn advance(&mut self, rate: u32) {
        let Some(next) = self.upcoming.as_mut() else {
            return;
        };
        if !next.advance() {
            return;
        }
        let game = self.upcoming.take().unwrap().finish();
        let frame = |ds| u64::from(ds) * u64::from(rate) / 10;
        self.end = self.start + frame(game.playback_end());
        self.drafts = game.drafts;
        // Only the distant end of the score changed. Preserve the opening
        // cursor, beat phase and any queued audio from the first two stages.
        self.marks = score::compile(&game.events, game.end, rate);
        self.marks.retain(|m| m.at < frame(game.end));
        self.marks.push(Mark {
            at: frame(game.end),
            cue: Cue::Result(game.place),
        });
        if let Some(delay) = game.elimination_delay {
            self.marks.push(Mark {
                at: frame(game.end + delay),
                cue: Cue::Eliminated,
            });
        }
        self.marks.push(Mark {
            at: self.end - self.start - u64::from(rate) * 4,
            cue: Cue::Release,
        });
    }

    fn round(&mut self, round: u8, visit: bool) {
        if self.status.0 != round {
            self.phase = if matches!(round, 21 | 32 | 42) {
                Phase::Augment
            } else {
                Phase::Planning
            };
        }
        self.status = (round, visit);
    }

    fn display(&self) -> Display {
        let (round, visit) = self.status;
        let phase = format!("S10 {}-{}", round / 10, round % 10);
        let detail = if let Phase::Result(place) = self.phase {
            if place == 1 {
                Text::new(
                    format!("{phase} · Victory · #1"),
                    format!("{phase} · 第 1 名 · 胜利"),
                )
            } else {
                Text::new(
                    format!("{phase} · Match over · #{place}"),
                    format!("{phase} · 第 {place} 名 · 本局结束"),
                )
            }
        } else if sim::carousel(round) {
            let (en, zh) = match self.carousel {
                Some(Carousel::Waiting) => ("Waiting", "等待"),
                Some(Carousel::NextUp) => ("Up next", "即将轮到你"),
                Some(Carousel::Picking) => ("Pick", "轮到你"),
                Some(Carousel::Picked) => ("Picked", "已选完"),
                None => ("Returning", "回场"),
            };
            let order = self
                .drafts
                .iter()
                .find(|d| d.round == round)
                .filter(|_| self.carousel.is_some())
                .map(|d| format!(" {}/{}", d.wave(), d.groups()))
                .unwrap_or_default();
            Text::new(
                format!("{phase} · Carousel{order} · {en}"),
                format!("{phase} · 选秀{order} · {zh}"),
            )
        } else if visit {
            Text::new(format!("{phase} · Scout"), format!("{phase} · 观战"))
        } else {
            let (en, zh) = match (round, self.phase) {
                (11, _) => ("Portal vote", "传送门投票"),
                (12..=14, _) => ("Monsters", "野怪回合"),
                (_, Phase::Augment) => ("Augment", "选择强化符文"),
                (r, Phase::Combat) if r % 10 == 7 => ("Monsters", "迎战野怪"),
                (_, Phase::Combat) => ("Combat", "战斗中"),
                _ => ("Planning", "备战中"),
            };
            Text::new(format!("{phase} · {en}"), format!("{phase} · {zh}"))
        };
        Display {
            title: Text::new(
                caption(self.visible, en),
                caption(self.visible, rules::name),
            ),
            detail,
            background: "stage".into(),
        }
    }

    fn stem(&self, role: usize, key: u8, at: u64, rate: u32, fade: u32) -> [Action; 2] {
        let name = format!("{}-{}-{role}", self.clock.section.bank(), key as char);
        let position = self.clock.position(at - self.start, rate);
        let envelope = if let Some(end) = self.eliminated_at {
            Some(score::elimination_gain(at.saturating_sub(end), rate))
        } else {
            self.pickup
                .map(|bridge| bridge.pickup(at.saturating_sub(self.start + self.clock.start), rate))
        };
        let opening = key == b'0' && at - self.start < score::opening_end(rate);
        let [left, right] = lanes(role, self.slots[role]);
        [(left, 0), (right, 1)].map(|(lane, side)| {
            let mut files = choices(
                &name,
                side,
                0.20 * self.level,
                Choice::new(format!("demo-{name}"), 0.32 * self.level),
                opening,
            );
            if self.low_pass && matches!(self.carousel, Some(Carousel::Waiting | Carousel::NextUp))
            {
                // The source LPF control is unitless. This cutoff is fitted
                // to the spectrum before and after release, not a Wwise Hz value.
                for file in &mut files {
                    file.low_pass_hz = Some(3000);
                }
            }
            let mut action = play(lane, files, Mode::Loop, side, position, fade);
            if let Action::Play { motion, .. } = &mut action {
                // Nonempty motion replaces the static balance in API 1.
                if let Some(samples) = &envelope {
                    *motion = samples
                        .iter()
                        .map(|v| {
                            let mut pair = *v;
                            pair[1 - side] = 0.;
                            pair
                        })
                        .collect();
                }
            }
            action
        })
    }

    fn ensemble(&self, plan: &mut Plan, at: u64, rate: u32, fade: u32) {
        for (role, &key) in self.target.iter().enumerate() {
            if key != 0 {
                for action in self.stem(role, key, at, rate, fade) {
                    push(plan, at, action);
                }
            }
        }
    }

    fn change(&mut self, s: Swap, plan: &mut Plan, input: &Input, retry: bool) {
        let from = self.slots[s.role];
        let old = self.target[s.role];
        self.target[s.role] = s.key;
        self.slots[s.role] = s.slot;
        if retry {
            return;
        }
        // Different physical lanes allow the incoming stem to be audible
        // before the outgoing stem releases. Both share the same phase.
        if s.key != 0 {
            let at = (self.start + s.start).max(input.frame);
            debug_assert_eq!(self.clock, s.clock);
            for action in self.stem(s.role, s.key, at, input.rate, s.fade) {
                push(plan, at, action);
            }
        }
        if old != 0 {
            for lane in lanes(s.role, from) {
                push(
                    plan,
                    (self.start + s.sync).max(input.frame),
                    stop(lane, s.fade, &[]),
                );
            }
        }
    }

    fn apply(&mut self, mark: Mark, plan: &mut Plan, input: &Input, retry: bool) {
        match mark.cue {
            Cue::Planning => self.phase = Phase::Planning,
            Cue::Combat => self.phase = Phase::Combat,
            Cue::Result(place) => {
                self.phase = Phase::Result(place);
                // Let the winning band come forward at its current beat.
                // A victory never borrows the elimination stinger.
                if place == 1 && self.level != 1. {
                    self.level = 1.;
                    if !retry {
                        self.ensemble(
                            plan,
                            (self.start + mark.at).max(input.frame),
                            input.rate,
                            input.rate,
                        );
                    }
                }
            }
            Cue::Release => {
                // Preserve the result shot on its own lane. The accompaniment
                // resolves over 3.25 s, leaving 750 ms before the next piano.
                self.fading = true;
                let at = (self.start + mark.at).max(input.frame);
                let until = self.end.saturating_sub(u64::from(input.rate) * 3 / 4);
                let fade = until.saturating_sub(at) as u32;
                for role in 0..3 {
                    for slot in [true, false] {
                        for lane in lanes(role, slot) {
                            push(plan, at, stop(lane, fade, &[1., 0.85, 0.48, 0.15, 0.]));
                        }
                    }
                }
            }
            Cue::Eliminated => {
                let onset = self.start + mark.at;
                self.eliminated_at = Some(onset);
                if !retry {
                    let at = onset.max(input.frame);
                    self.ensemble(plan, at, input.rate, input.rate / 10);
                    shot(plan, at, "elimination", "no-cue");
                }
            }
            Cue::ResumePiano => {
                // Same lanes, gain and source position. The prepared pair and
                // piano are identical here. Do not loop the opening or restart
                // the piano from zero. Retries already restore the current mix.
                if !retry && self.target == INTRO && self.clock == Clock::default() {
                    let at = (self.start + mark.at).max(input.frame);
                    self.ensemble(plan, at, input.rate, input.rate / 50);
                }
            }
            Cue::Round(round, visit) => self.round(round, visit),
            Cue::Picked => self.carousel = Some(Carousel::Picked),
            Cue::NextUp => {
                self.carousel = Some(Carousel::NextUp);
                if !retry {
                    let at = (self.start + mark.at).max(input.frame);
                    shot(plan, at, "bridge-tempo", "demo-bridge-tempo");
                }
            }
            Cue::Pick => {
                self.carousel = Some(Carousel::Picking);
                self.level = 1.;
                if !retry {
                    // Keep the same marker, band and sample position. Only
                    // the waiting filter and the -2 dB attenuation go away.
                    let at = (self.start + mark.at).max(input.frame);
                    self.ensemble(plan, at, input.rate, input.rate / 2);
                }
            }
            Cue::Level(level) => {
                self.level = level;
                if !retry {
                    let at = (self.start + mark.at).max(input.frame);
                    self.ensemble(plan, at, input.rate, input.rate);
                }
            }
            Cue::Show(role, key) => self.visible[role] = key,
            Cue::Arrive(keys, round, visit) => {
                self.visible = keys;
                self.round(round, visit);
            }
            Cue::Change(s) => self.change(s, plan, input, retry),
            Cue::Cross {
                bridge,
                clock,
                parts,
            } => {
                self.clock = clock;
                self.pickup = Some(bridge);
                self.carousel = (bridge == Bridge::Enter).then_some(Carousel::Waiting);
                if bridge == Bridge::Enter {
                    self.level = 0.794_328_2; // Phase_Draft_Wait: -2 dB
                } else if bridge == Bridge::Return {
                    self.level = 1.;
                }
                self.slots = [false; 3];
                self.target = parts;
                if retry {
                    return;
                }
                let at = (self.start + mark.at).max(input.frame);
                let (fade, curve) = bridge.release(input.rate);
                clear(plan, at, fade, curve, None);
                let demo = bridge.asset();
                shot(plan, at, demo.trim_start_matches("demo-"), demo);
                self.ensemble(
                    plan,
                    (self.start + clock.start).max(at),
                    input.rate,
                    input.rate / 50,
                );
            }
        }
    }
}

impl Soundscape for Stage {
    fn handle(&mut self, input: Input) -> Plan {
        let mut out = Plan::default();
        match input.event {
            Event::Checkpoint => return out,
            Event::Unavailable { .. } => {
                // The host rejected the entire plan, including any stops.
                // On retry reconstruct all slots at the current playhead.
                self.retry = true;
                out.wake_ms = Some(2050);
                return out;
            }
            Event::Open {
                seed, ref settings, ..
            } => {
                self.seed = seed;
                self.low_pass = settings.get("@low-pass-1").is_some_and(|s| s == "1");
            }
            _ => {}
        }
        let mut retry = std::mem::take(&mut self.retry);
        let initial = self.previous.is_none();
        let begin = initial
            || input.frame >= self.end
            || matches!(input.event, Event::Next | Event::Open { .. });
        let before = (self.status, self.visible, self.carousel, self.phase);
        if begin {
            let natural = !initial && input.frame >= self.end && matches!(input.event, Event::Wake);
            // Several Next presses can arrive while the device is paused.
            // Their opening samples are identical. Advance the match seed,
            // but never stack another copy of a still-unheard intro.
            let reuse_intro = !initial
                && !retry
                && input.frame == self.start
                && matches!(input.event, Event::Next);
            self.begin(&input);
            if !initial && !reuse_intro {
                clear(
                    &mut out,
                    input.frame,
                    input.rate / 8,
                    &[],
                    Some(input.frame),
                );
            }
            if !reuse_intro {
                let fade = if natural {
                    input.rate * 3 / 4
                } else {
                    input.rate / 8
                };
                self.ensemble(&mut out, input.frame, input.rate, fade);
            }
            retry = false;
        } else if self.upcoming.is_some() {
            self.advance(input.rate);
        }
        let rate = u64::from(input.rate);
        // The wake unit is a millisecond. Deliver sub-ms deadlines in
        // advance; Batch::at_frame still carries their exact sample.
        while let Some(&mark) = self.marks.get(self.cursor)
            && self.start + mark.at < input.frame + rate / 1000
        {
            self.cursor += 1;
            self.apply(mark, &mut out, &input, retry);
        }
        if retry && !self.fading {
            // Cancellation is immediate, but a working voice must keep
            // playing until the replacement can actually start.
            let sync = self.start + self.clock.beat(input.frame - self.start, input.rate);
            let next = self
                .marks
                .get(self.cursor)
                .map_or(self.end, |m| self.start + m.at);
            let at = if sync < next { sync } else { input.frame };
            clear(&mut out, at, input.rate / 8, &[], Some(input.frame));
            self.ensemble(&mut out, at, input.rate, input.rate / 8);
        }
        if begin || retry || before != (self.status, self.visible, self.carousel, self.phase) {
            out.display = Some(self.display());
        }
        let due = self
            .marks
            .get(self.cursor)
            .map_or(self.end, |m| self.start + m.at);
        // A very late wake can skip several opening cues. Catch up one
        // stage per call instead of running the entire lobby at once.
        out.wake_ms = Some(if due == u64::MAX {
            1
        } else {
            (due.saturating_sub(input.frame) * 1000 / rate).max(1)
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

#[cfg(test)]
mod tests;
