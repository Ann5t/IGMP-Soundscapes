//! Schedule short bursts on the host sample clock. Decoding a whole forest
//! walk in one batch can starve the phone, so issue at most four clips per call.
use super::{Explorer, Task::*};
use fastrand::Rng;
use igmp_protocol::{Action, Batch, Bus, Choice, Input, Mode, Plan, Trim};

#[derive(Clone, Copy)]
struct Sound([&'static [(&'static str, f32)]; 3]);
include!(concat!(env!("OUT_DIR"), "/actions.rs"));
const SOUNDS: [Sound; 17] = [
    GRASS, SAND, SNOW, MUD, WOOD, CHERRY, STONE, LOG, BLOSSOM, ROCK, LEAVES, PICKUP, TOOL, EAT,
    BURP, OPEN, CLOSE,
];
const LANE: &str = "player";
const LIMIT: usize = 4;

fn bank(group: u8) -> usize {
    match group {
        7 | 8 | 11 => 0,
        6 | 10 => 1,
        _ => 2,
    }
}
pub(crate) fn resources(group: u8) -> impl Iterator<Item = String> {
    SOUNDS
        .into_iter()
        .flat_map(move |item| item.0[bank(group)].iter().map(|(id, _)| (*id).to_owned()))
}

fn ground(scene: u8) -> Sound {
    match scene {
        3 | 9 => STONE,
        6 => MUD,
        8 => SAND,
        10 | 11 => SNOW,
        _ => GRASS,
    }
}

#[derive(Clone, Copy)]
struct Clip {
    tick: u32,
    sound: Sound,
    gain: f32,
    pitch: f32,
}

impl Explorer {
    fn clips(&self, mut push: impl FnMut(Clip)) {
        let mut hit = |tick, sound, gain, pitch| {
            push(Clip {
                tick,
                sound,
                gain,
                pitch,
            })
        };
        let cherry = self.scene == 5;
        let wood = if cherry { CHERRY } else { WOOD };
        let log = if cherry { BLOSSOM } else { LOG };
        match self.task {
            Walk | Return => {
                // 24 blocks at 0.6 step units/block. The midpoint is also
                // the ambient mixer's switch between the two surfaces.
                for i in 0..14 {
                    let t = if self.sprint {
                        3 + (i % 7) * 6 + (i / 7) * 80
                    } else {
                        4 + i * 11
                    };
                    hit(
                        t,
                        ground(if t < 80 { self.from } else { self.scene }),
                        0.15,
                        1.,
                    );
                }
            }
            Gather | Mine | Coal => {
                let woodcut = self.task == Gather;
                let ticks = self.span / 50 - 8;
                for i in (0..ticks).step_by(4) {
                    hit(i, if woodcut { wood } else { STONE }, 0.25, 0.5);
                }
                hit(ticks, if woodcut { log } else { ROCK }, 1., 0.8);
                if (woodcut && self.axe == 1) || (!woodcut && self.pick == 1) {
                    hit(ticks + 1, TOOL, 0.8, 0.9);
                }
                hit(ticks + 5, PICKUP, 0.2, 2.);
            }
            Forage => {
                for i in [0, 16, 35] {
                    hit(i, LEAVES, 0.7, 0.8);
                }
                hit(47, PICKUP, 0.2, 2.);
            }
            Eat => {
                for i in (8..=32).step_by(4) {
                    hit(i, EAT, 0.55, 1.);
                }
                hit(33, BURP, 0.35, 0.95);
            }
            Build => {
                for i in [2, 14, 28, 50, 66, 84, 108, 119, 139, 153] {
                    hit(i, log, 0.9, 0.8);
                }
            }
            Improve => {
                for i in [6, 27, 55, 88] {
                    hit(i, if self.cobble >= 4 { ROCK } else { log }, 0.8, 0.8);
                }
            }
            Bench | Light => hit(4, LOG, 0.9, 0.8),
            Enter | Leave => {
                hit(1, OPEN, 0.75, 0.95);
                hit(11, WOOD, 0.15, 1.);
                hit(21, WOOD, 0.15, 1.);
                hit(29, CLOSE, 0.7, 0.95);
            }
            // No invented crafting chime or sound for looking around.
            Axe | Pick | Upgrade | Rest | Look | Explore => {}
        }
    }
}

#[derive(Default)]
pub(crate) struct Footsteps {
    token: Option<(u64, usize)>,
    sent: usize,
    next: u32,
}

impl Footsteps {
    pub fn queue(
        &mut self,
        player: Option<&Explorer>,
        group: u8,
        input: &Input,
        plan: &mut Plan,
        immediate: &mut Vec<Action>,
    ) -> Option<u64> {
        let index = bank(group);
        let token = player.map(|p| (p.token(), index));
        if self.token != token {
            if let Some((_, old)) = self.token
                && (player.is_none() || old != index)
            {
                immediate.push(Action::Cancel { lane: LANE.into() });
                immediate.push(Action::Stop {
                    lane: LANE.into(),
                    fade_frames: input.rate / 12,
                    curve: vec![],
                });
            }
            self.token = token;
            self.sent = 0;
            self.next = 0;
        }
        let p = player?;
        let elapsed = p.span - p.left;
        if self.next == u32::MAX {
            return None;
        }
        if elapsed < self.next {
            return Some(u64::from(self.next - elapsed));
        }
        let mut cursor = 0;
        let mut count = 0;
        self.next = u32::MAX;
        p.clips(|clip| {
            cursor += 1;
            let at = clip.tick * 50;
            if cursor <= self.sent || at >= p.span || at < elapsed {
                return;
            }
            let ms = at - elapsed;
            if count == LIMIT {
                self.next = self.next.min(at.saturating_sub(200).max(elapsed + 1));
                return;
            }
            let mut rng = Rng::with_seed(p.seed ^ (cursor as u64).rotate_left(27));
            let variants = clip.sound.0[index];
            let (id, scale) = variants[rng.u8(0..variants.len() as u8) as usize];
            let mut choice = Choice::new(id, 0.23 * clip.gain * scale);
            choice.trim = Some(Trim {
                ceiling: 0.065,
                attack_ms: 2,
                release_ms: 12,
            });
            let pitch = match p.task {
                Eat | Enter | Leave => clip.pitch * (0.94 + 0.12 * rng.f32()),
                _ if clip.pitch > 1. => clip.pitch + (rng.f32() - rng.f32()) * 0.7,
                _ => clip.pitch,
            };
            let action = Action::Play {
                lane: LANE.into(),
                choices: vec![choice, Choice::new("quiet-action", 1.)],
                mode: Mode::Shot,
                bus: Bus::Effects,
                offset_frames: 0,
                fade_frames: 0,
                speed: pitch,
                balance: [1.; 2],
                motion: vec![],
                bed: None,
            };
            if ms == 0 {
                immediate.push(action);
            } else {
                plan.batches.push(Batch {
                    at_frame: input.frame + u64::from(ms) * u64::from(input.rate) / 1000,
                    actions: vec![action],
                });
            }
            count += 1;
            self.sent = cursor;
        });
        (self.next != u32::MAX).then(|| u64::from(self.next - elapsed))
    }
}
