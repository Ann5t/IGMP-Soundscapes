//! Compile a sparse musical timeline once per match. Time is always relative
//! to this match's first sample, never the callback block or wall clock.
use crate::{
    rules::{INTRO, Parts},
    sim::{Event, carousel},
};

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) enum Section {
    #[default]
    Early,
    Late,
    Draft,
}

impl Section {
    fn of(event: &Event) -> Self {
        if carousel(event.round) {
            Self::Draft
        } else if event.late {
            Self::Late
        } else {
            Self::Early
        }
    }
    pub fn bank(self) -> &'static str {
        match self {
            Self::Early => "early",
            Self::Late | Self::Draft => "late",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bridge {
    Enter,
    Return,
    Tempo,
}

impl Bridge {
    pub const ALL: [Self; 3] = [Self::Enter, Self::Return, Self::Tempo];
    pub fn asset(self) -> &'static str {
        match self {
            Self::Enter => "demo-bridge-in",
            Self::Return => "demo-bridge-back",
            Self::Tempo => "demo-bridge-tempo",
        }
    }
    pub fn samples(self) -> u64 {
        // Reference clock ticks, independent of the files' native rates.
        match self {
            Self::Enter => 34711,
            Self::Return => 48000,
            Self::Tempo => 32902,
        }
    }

    /// Outgoing gain sampled on the old bank. The tempo bridge is
    /// immediate, but the early instruments still ring for about a second.
    pub(crate) fn release(self, rate: u32) -> (u32, &'static [f32]) {
        match self {
            Self::Enter => (rate * 9 / 10, &[1., 0.73, 0.39, 0.15, 0.]),
            Self::Return => (rate / 100, &[]),
            Self::Tempo => (rate, &[1., 0.86, 0.50, 0.14, 0.]),
        }
    }

    /// API 1 samples the stereo envelope every 50 ms. Preserve the centre
    /// image. A replacement during the pickup continues at the current gain.
    pub(crate) fn pickup(self, elapsed: u64, rate: u32) -> Vec<[f32; 2]> {
        let (steps, initial) = match self {
            Self::Tempo => (20, 0.5),
            Self::Enter => (24, 0.5),
            Self::Return => (30, 0.65),
        };
        let stride = u64::from(rate) / 20;
        if elapsed >= steps * stride {
            return Vec::new();
        }
        let frames = (steps * stride) as f32;
        (0..=steps - elapsed / stride)
            .map(|i| {
                let x = ((elapsed + stride * i) as f32 / frames).min(1.);
                [initial + (1. - initial) * x; 2]
            })
            .collect()
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) struct Clock {
    pub section: Section,
    pub start: u64,
}

impl Clock {
    pub fn position(self, frame: u64, rate: u32) -> u64 {
        let marker = if self.section == Section::Draft {
            398 * u64::from(rate) / 3
        } else {
            0
        };
        marker + frame.saturating_sub(self.start)
    }

    /// Keep the historical 24,000 ticks/second beat grid at all source rates.
    /// Rounding on the output grid instead can shift every subsequent
    /// section by half a reference tick per bridge on a 48 kHz host.
    pub fn beat(self, frame: u64, rate: u32) -> u64 {
        if frame <= self.start {
            return self.start;
        }
        let stride = u64::from(rate) / 24_000;
        let samples = (frame - self.start).div_ceil(stride);
        let unit = 24_000 * 60;
        let bpm = if self.section == Section::Early {
            140
        } else {
            180
        };
        let beat = (samples - 1) * bpm / unit + 1;
        self.start + (beat * unit).div_ceil(bpm) * stride
    }

    fn handoff(self, at: u64, to: Section, rate: u32) -> (u64, Bridge, Clock) {
        let r = u64::from(rate);
        let (cut, bridge) = match (self.section, to) {
            (_, Section::Draft) => (self.beat(at + r / 5, rate), Bridge::Enter),
            // The observed round label changes *during* the two-second
            // return. The next downbeat lands just after the new label.
            (Section::Draft, _) => (
                self.beat(at.saturating_sub(9 * r / 5), rate),
                Bridge::Return,
            ),
            // A loss on the board is immediate in the bank. The bridge
            // follows the first non-positive HP reading by about 0.2 s.
            _ => (at + r / 5, Bridge::Tempo),
        };
        let start = cut + bridge.samples() * r / 24000;
        (cut, bridge, Clock { section: to, start })
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Swap {
    pub role: usize,
    pub key: u8,
    pub slot: bool,
    pub clock: Clock,
    pub start: u64,
    pub sync: u64,
    pub fade: u32,
}
impl Swap {
    fn new(role: usize, key: u8, slot: bool, clock: Clock, at: u64, rate: u32) -> Self {
        let short = role == 0 && clock.section == Section::Early;
        let lead = if short || key == 0 {
            0
        } else {
            u64::from(rate) / 2
        };
        let fade = if short { rate / 2 } else { rate };
        // 300 ms of lookahead and an estimated 200 ms between visible
        // input and the music request. Allow the incoming fade to start
        // BEFORE the sync point. Releasing the old voice waits for it.
        let sync = clock.beat(at + u64::from(rate) / 2 + lead, rate);
        Self {
            role,
            key,
            slot,
            clock,
            start: sync - lead,
            sync,
            fade,
        }
    }
}

// The optional opening has already reached the normal piano mix
// by this point. Its final second is a copy of the underlying early loop.
pub(crate) fn opening_end(rate: u32) -> u64 {
    54 * u64::from(rate)
}

/// Approximate the median backing level around a confirmed player loss.
/// Control points are 500 ms apart. The API interpolates motion at 50 ms.
/// Both a new voice and a retry enter at the current point in the envelope.
pub(crate) fn elimination_gain(elapsed: u64, rate: u32) -> Vec<[f32; 2]> {
    const LEVELS: [f32; 13] = [
        0.65, 0.35, 0.15, 0.10, 0.10, 0.10, 0.14, 0.20, 0.34, 0.52, 0.75, 0.94, 1.,
    ];
    let stride = u64::from(rate) / 20;
    let last = (LEVELS.len() - 1) as u64 * 10;
    (0..=last.saturating_sub(elapsed / stride))
        .map(|j| {
            let frame = elapsed + j * stride;
            let step = 10 * stride;
            let i = (frame / step) as usize;
            if i >= LEVELS.len() - 1 {
                return [1.; 2];
            }
            let t = (frame % step) as f32 / step as f32;
            [LEVELS[i] + (LEVELS[i + 1] - LEVELS[i]) * t; 2]
        })
        .collect()
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Cue {
    ResumePiano,
    Result(u8),
    Release,
    Eliminated,
    NextUp,
    Pick,
    Picked,
    Combat,
    Planning,
    Round(u8, bool),
    Level(f32),
    Change(Swap),
    Cross {
        bridge: Bridge,
        clock: Clock,
        parts: Parts,
    },
    Show(usize, u8),
    Arrive(Parts, u8, bool),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Mark {
    pub at: u64,
    pub cue: Cue,
}

/// Each role has at most one not-yet-audible request. Folding it away
/// before handing anything to the host avoids a redundant fade on A→B→A.
struct Phrase {
    clock: Clock,
    base: Parts,
    lanes: [Vec<Swap>; 3],
}

impl Phrase {
    fn new(clock: Clock, base: Parts) -> Self {
        Self {
            clock,
            base,
            lanes: Default::default(),
        }
    }
    fn edit(&mut self, at: u64, parts: Parts, rate: u32) {
        for (role, lane) in self.lanes.iter_mut().enumerate() {
            let key = parts[role];
            if lane.last().is_some_and(|s| s.key == key) {
                continue;
            }
            if lane.last().is_some_and(|s| s.start > at) {
                lane.pop();
            }
            if lane.last().map_or(self.base[role], |s| s.key) == key {
                continue;
            }
            let next = Swap::new(
                role,
                key,
                lane.len().is_multiple_of(2),
                self.clock,
                at,
                rate,
            );
            lane.push(next);
        }
    }
    fn finish(self, until: u64, marks: &mut Vec<Mark>) {
        for s in self.lanes.into_iter().flatten().filter(|s| s.sync < until) {
            marks.push(Mark {
                at: s.start,
                cue: Cue::Change(s),
            });
            marks.push(Mark {
                at: s.sync,
                cue: Cue::Show(s.role, s.key),
            });
        }
    }
}

/// Measured change in the *mixed signal*, including other buses, between
/// planning and combat. The track's published -2 dB preparation setting is
/// not a measurement of the final output and must not be applied a second time.
fn combat(round: u8) -> Option<(u64, f32)> {
    match round {
        11..=14 => None,
        21 | 32 | 42 => Some((52, 0.94406)), // augment, -0.5 dB
        r if r % 10 == 7 => Some((21, 0.84140)), // PvE, -1.5 dB
        _ => Some((32, 0.76736)),            // PvP, -2.3 dB
    }
}

/// API 1 has no in-place gain command. Replace each loop at exactly its
/// existing phase with complementary one-second ramps. Never do this during
/// a stem edit or transition. Only the level of a stable ensemble changes.
fn dynamics(marks: &mut Vec<Mark>, events: &[Event], end: u64, rate: u32) {
    let r = u64::from(rate);
    let mut busy = marks
        .iter()
        .filter_map(|m| match m.cue {
            Cue::Change(s) => Some((m.at, s.sync + u64::from(s.fade))),
            Cue::Cross { clock, .. } => Some((m.at, clock.start + r / 50)),
            _ => None,
        })
        .peekable();
    let mut additions = Vec::new();
    let mut gain = 1.;
    let mut rows = events
        .iter()
        .enumerate()
        .filter(|(i, e)| *i == 0 || e.round != events[*i - 1].round)
        .peekable();
    while let Some((_, e)) = rows.next() {
        if carousel(e.round) {
            gain = 1.;
            continue;
        }
        let Some((combat_at, level)) = combat(e.round) else {
            continue;
        };
        let start = u64::from(e.ds) * r / 10;
        let limit = rows.peek().map_or(end, |(_, x)| u64::from(x.ds) * r / 10);
        // Show gameplay from its own clock, even if a gain ramp must wait
        // for a stem swap. Augment rounds allow extra time before planning.
        if combat_at == 52 && start + 20 * r < limit {
            additions.push(Mark {
                at: start + 20 * r,
                cue: Cue::Planning,
            });
        }
        if start + combat_at * r < limit {
            additions.push(Mark {
                at: start + combat_at * r,
                cue: Cue::Combat,
            });
        }
        for (second, target) in [(5, 1.), (combat_at, level)] {
            if gain == target {
                continue;
            }
            let desired = start + second * r;
            if desired + r > limit {
                continue;
            }
            let mut at = desired;
            while let Some(&(from, until)) = busy.peek() {
                if from >= at + r {
                    break;
                }
                at = at.max(until);
                // Do not consume an interval that also affects the next
                // round (e.g. a bridge across the end of a short round).
                if at + r > limit || at > desired + 5 * r {
                    break;
                }
                busy.next();
            }
            if at + r <= limit && at <= desired + 5 * r {
                additions.push(Mark {
                    at,
                    cue: Cue::Level(target),
                });
                gain = target;
            }
        }
    }
    marks.extend(additions);
    marks.sort_by_key(|m| m.at);
}

/// One release every six seconds, starting with the lowest health pair.
/// The first pair skips NextUp. The other warnings share the tempo asset,
/// but they are one-shots on the existing draft grid, never bank changes.
fn carousel_marks(
    marks: &mut Vec<Mark>,
    event: &Event,
    at: u64,
    cut: u64,
    clock: Clock,
    rate: u32,
) {
    let r = u64::from(rate);
    let wave = u64::from(event.wave);
    debug_assert!((1..=4).contains(&wave));
    marks.push(Mark {
        at: cut,
        cue: Cue::Round(event.round, false),
    });
    if wave > 1 {
        // Event delay 2.6 s plus the observed label-to-trigger offset.
        let request = at + (wave - 1) * 6 * r + 275 * r / 100;
        marks.push(Mark {
            at: clock.beat(request, rate),
            cue: Cue::NextUp,
        });
    }
    marks.push(Mark {
        at: at + wave * 6 * r + r / 8,
        cue: Cue::Pick,
    });
    marks.push(Mark {
        at: at + wave * 6 * r + 3 * r,
        cue: Cue::Picked,
    });
}

pub(crate) fn compile(events: &[Event], end: u32, rate: u32) -> Vec<Mark> {
    let mut marks = Vec::with_capacity(events.len() * 2);
    let mut phrase = Phrase::new(Clock::default(), INTRO);
    let mut status = (11, false);
    let frame = |ds| u64::from(ds) * u64::from(rate) / 10;
    let mut remaining = events.iter().peekable();
    while let Some(mut e) = remaining.next() {
        let at = frame(e.ds);
        let section = Section::of(e);
        if section != phrase.clock.section {
            let (cut, bridge, clock) = phrase.clock.handoff(at, section, rate);
            if bridge == Bridge::Enter {
                carousel_marks(&mut marks, e, at, cut, clock, rate);
            }
            let carried = (bridge == Bridge::Return).then_some(phrase.base);
            phrase.finish(cut, &mut marks);
            // Coalesce board changes inside the bridge. The incoming
            // downbeat should play and display the latest available view.
            while let Some(next) = remaining
                .next_if(|next| frame(next.ds) <= clock.start && Section::of(next) == section)
            {
                e = next;
            }
            // On the way in, the first beat already uses the selection.
            // On the way out, the selected band plays the start of the
            // destination bank before the home switches take effect.
            let parts = carried.unwrap_or(e.parts);
            marks.push(Mark {
                at: cut,
                cue: Cue::Cross {
                    bridge,
                    clock,
                    parts,
                },
            });
            marks.push(Mark {
                at: clock.start,
                cue: Cue::Arrive(parts, e.round, e.visit),
            });
            phrase = Phrase::new(clock, parts);
            if carried.is_some() {
                // The label changes *before* the new downbeat. Include
                // half a draft beat of extra settling time inferred from
                // the observed handoffs. A later edit supersedes the label.
                let request = (at + u64::from(rate) / 6).max(frame(e.ds));
                phrase.edit(request, e.parts, rate);
            }
        } else {
            if status != (e.round, e.visit) {
                marks.push(Mark {
                    at,
                    cue: Cue::Round(e.round, e.visit),
                });
            }
            phrase.edit(at.max(phrase.clock.start), e.parts, rate);
        }
        status = (e.round, e.visit);
    }
    phrase.finish(frame(end), &mut marks);
    let at = opening_end(rate);
    if at < frame(end) && events.first().is_some_and(|e| e.round == 11) {
        marks.push(Mark {
            at,
            cue: Cue::ResumePiano,
        });
    }
    marks.sort_by_key(|m| m.at);
    dynamics(&mut marks, events, frame(end), rate);
    marks
}
