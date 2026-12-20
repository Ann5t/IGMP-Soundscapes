//! Music-facing projection of one eight-seat match. Times are tenths of
//! a second. Changing a voice or scouting a rival never consumes a shop roll.
mod lobby;
mod market;
use crate::rules::{Board, INTRO, Mix, Parts};
use fastrand::Rng;
pub use lobby::Draft;
use lobby::Lobby;
use market::Seat;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub ds: u32,
    pub round: u8,
    pub parts: Parts,
    pub late: bool,
    pub board: Board,
    pub visit: bool,
    pub wave: u8,
    pub gold: u16,
    pub level: u8,
    pub rolls: u16,
}

pub fn carousel(round: u8) -> bool {
    round > 14 && round % 10 == 4
}

pub struct Plan {
    pub events: Vec<Event>,
    pub drafts: Vec<Draft>,
    pub end: u32,
    pub route: usize,
    pub place: u8,
    pub free_rolls: u16,
    pub elimination_delay: Option<u32>,
    pub standings: [u8; 8],
}
impl Plan {
    pub fn playback_end(&self) -> u32 {
        self.end + self.elimination_delay.unwrap_or(0) + 80
    }
}

// Only the opening pace is borrowed intact. Late fights, eliminations,
// end round and pick order never use recorded outcomes or filtered seeds.
pub struct Corpus {
    openings: Vec<[u32; 4]>,
}
impl Default for Corpus {
    fn default() -> Self {
        let openings = include_str!("../rules/routes.txt")
            .lines()
            .map(|row| {
                let mut starts = row.split_ascii_whitespace().filter_map(|word| {
                    let (time, key) = word.split_once(':')?;
                    key.contains('-').then(|| time.parse::<u32>().unwrap())
                });
                let mut last = starts.next().unwrap();
                std::array::from_fn(|_| {
                    let next = starts.next().unwrap();
                    let gap = next - last;
                    last = next;
                    gap
                })
            })
            .collect();
        Self { openings }
    }
}

struct Listener {
    rng: Rng,
    mix: Mix,
    late: bool,
    events: Vec<Event>,
}
impl Listener {
    fn emit(&mut self, seat: &Seat, ds: u32, round: u8, view: Board, visit: bool, wave: u8) {
        let mut parts = if visit || wave != 0 {
            Mix::default().update(view, round / 10)
        } else {
            self.mix.update(view, round / 10)
        };
        if ds < 550 {
            parts = INTRO;
        }
        self.events.push(Event {
            ds,
            round,
            parts: view.audible(parts, self.late || wave > 0),
            late: self.late,
            board: view,
            visit,
            wave,
            gold: seat.gold,
            level: seat.level,
            rolls: seat.rolls,
        });
    }
    fn preparation(&mut self, seat: &Seat, round: u8, start: u32, watch: Option<Board>) {
        let old = self.mix.board;
        self.emit(seat, start, round, old, false, 0);
        if round > 21 {
            let (parts, restore) = self.mix.at_round(&mut self.rng);
            self.events.last_mut().unwrap().parts = old.audible(parts, self.late);
            if let Some(dt) = restore {
                self.emit(seat, start + dt, round, old, false, 0);
            }
        }
        // A short glance leaves the sound unchanged. A sustained visit uses
        // the actual other seat and cannot overwrite the listener's board.
        if let Some(other) = watch {
            let glance = self.rng.u32(4..=65);
            if glance > 10 {
                let at = start + self.rng.u32(20..=50);
                self.emit(seat, at + 10, round, other, true, 0);
                self.emit(seat, at + glance, round, old, false, 0);
            }
        }
        if seat.board != old {
            let offset = if round < 21 {
                self.rng.u32(28..=97)
            } else if watch.is_some() {
                self.rng.u32(120..=249)
            } else {
                self.rng.u32(25..=178)
            };
            self.emit(seat, start + offset, round, seat.board, false, 0);
        }
    }
}

// Retain a small match across the already scheduled opening cues. No tick
// loop and no full eight-player roll-down in one interpreter call.
pub(crate) struct Match {
    lobby: Lobby,
    timing: Rng,
    listener: Listener,
    pub route: usize,
    start: u32,
    end: Option<u32>,
    drafts: Vec<Draft>,
    stage: u8,
}
impl Corpus {
    pub fn simulate(&self, seed: u64, previous: Option<usize>) -> Plan {
        let mut game = self.open(seed, previous);
        while !game.advance() {}
        game.finish()
    }
    pub(crate) fn open(&self, seed: u64, previous: Option<usize>) -> Match {
        let mut lobby = Lobby::new(seed);
        let mut timing = Rng::with_seed(seed ^ 0xa192_73d3);
        let mut route = timing.u64(0..self.openings.len() as u64) as usize;
        if previous == Some(route) {
            route = (route + 1) % self.openings.len();
        }
        let mut listener = Listener {
            rng: Rng::with_seed(seed ^ 0x1b2f_2628),
            mix: Mix::default(),
            late: false,
            events: Vec::with_capacity(96),
        };
        let mut start = 0;
        // 1-1 is the portal vote. Start combat only after the opening PvE waves.
        for (i, &len) in self.openings[route].iter().enumerate() {
            let round = 11 + i as u8;
            lobby.prepare(round);
            listener.preparation(&lobby.seats[0], round, start, None);
            if i != 0 {
                lobby.loot(round);
            }
            start += len;
        }
        let mut game = Match {
            lobby,
            timing,
            listener,
            route,
            start,
            end: None,
            drafts: Vec::with_capacity(5),
            stage: 1,
        };
        game.advance();
        game
    }
}

impl Match {
    pub fn opening(&self) -> (&[Event], u32) {
        (&self.listener.events, self.start)
    }
    pub fn advance(&mut self) -> bool {
        self.stage += 1;
        let stage = self.stage;
        let (lobby, timing, listener, drafts) = (
            &mut self.lobby,
            &mut self.timing,
            &mut self.listener,
            &mut self.drafts,
        );
        let (mut start, mut end) = (self.start, self.end);
        // Finish the entire lobby, but stop the listening perspective exactly
        // when seat zero exits. Stage 8's sudden death bounds even a very long game.
        for turn in 1..=7 {
            let round = stage * 10 + turn;
            if carousel(round) {
                let (draft, band) = lobby.draft(round);
                if end.is_none() {
                    drafts.push(draft);
                    listener.emit(&lobby.seats[0], start, round, band, false, draft.wave());
                }
                start += 110 + 60 * u32::from(draft.groups());
                continue;
            }
            let scout = lobby.prepare(round);
            if end.is_none() {
                listener.preparation(&lobby.seats[0], round, start, scout);
            }
            if turn == 7 {
                lobby.loot(round);
                start += if stage == 2 {
                    timing.u32(440..=600)
                } else {
                    timing.u32(340..=420)
                };
                continue;
            }
            let prep = if matches!(round, 21 | 32 | 42) {
                520
            } else {
                320
            };
            let fight = lobby.fight(stage);
            let resolve = start + prep;
            if end.is_none() {
                let won = lobby.places[0] == 1;
                let finish = if won { fight.longest } else { fight.home };
                if !listener.late
                    && let Some(dt) = fight.first_exit
                    && (lobby.places[0] == 0 || dt + 20 < finish)
                {
                    listener.late = true;
                    listener.emit(
                        &lobby.seats[0],
                        resolve + dt,
                        round,
                        lobby.seats[0].board,
                        false,
                        0,
                    );
                }
                if lobby.places[0] != 0 {
                    end = Some(resolve + finish);
                }
            }
            if lobby.alive == 1 {
                break;
            }
            start = resolve + fight.longest + timing.u32(48..=92);
        }
        self.start = start;
        self.end = end;
        lobby.alive == 1
    }
    pub fn finish(self) -> Plan {
        let Self {
            lobby,
            mut timing,
            listener,
            drafts,
            route,
            end,
            ..
        } = self;
        let place = lobby.places[0];
        let delay = (place != 1).then(|| timing.u32(10..=22));
        Plan {
            events: listener.events,
            drafts,
            route,
            place,
            end: end.expect("listener has a placement"),
            standings: lobby.places,
            free_rolls: lobby.seats[0].free_rolls,
            elimination_delay: delay,
        }
    }
}
pub fn simulate(seed: u64, prior: Option<usize>) -> Plan {
    Corpus::default().simulate(seed, prior)
}

#[cfg(test)]
mod tests;
