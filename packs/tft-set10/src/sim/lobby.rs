//! One listening seat and seven peers. Only the camera has a privileged
//! position. All participants shop, take damage, scout and draft alike.
use super::market::{Pool, Seat, Strength};
use crate::rules::Board;
use fastrand::Rng;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Draft {
    pub round: u8,
    pub hp: u8,
    pub alive: u8,
    pub pick: u8,
}
impl Draft {
    pub fn wave(self) -> u8 {
        self.pick.div_ceil(2)
    }
    pub fn groups(self) -> u8 {
        self.alive.div_ceil(2)
    }
}

pub(super) struct Lobby {
    pub seats: [Seat; 8],
    pub pool: Pool,
    pub alive: u8,
    pub places: [u8; 8],
    pub rng: Rng,
    last: [usize; 8],
    host: usize,
}

pub(super) struct Fight {
    pub longest: u32,
    pub home: u32,
    pub first_exit: Option<u32>,
}

pub(super) fn damage(stage: u8, survivors: i16) -> i16 {
    // 13.23: stage base plus two per surviving unit up to three, then one.
    [0, 0, 0, 3, 5, 7, 9, 15, 150][usize::from(stage.min(8))] + survivors + survivors.min(3)
}

fn duel(a: Strength, b: Strength, stage: u8, rng: &mut Rng) -> (bool, i16, u32) {
    // Coarse strength, not individual casts. Matchup variance grows with
    // board size. Close and tank-heavy fights tend to take longer.
    let spread = 14 + 5 * i16::from(stage);
    let diff = a.total() - b.total() + rng.i16(-spread..=spread) + rng.i16(-spread..=spread);
    let a_wins = diff > 0 || diff == 0 && rng.bool();
    let winner = if a_wins { a } else { b };
    let left = (1 + diff.abs() / (6 + i16::from(stage)) + rng.i16(0..=1))
        .min(i16::from(winner.fielded.max(1)));
    let tanks = (a.frontline + b.frontline - a.damage - b.damage).clamp(-80, 80);
    let duration = (290 + tanks / 2 - 14 * left + rng.i16(-60..=60)).clamp(110, 395);
    (a_wins, damage(stage, left), duration as u32)
}

impl Lobby {
    pub fn new(seed: u64) -> Self {
        let mut rng = Rng::with_seed(seed);
        let seats = std::array::from_fn(|_| Seat::new(rng.u64(..)));
        Self {
            seats,
            pool: Pool::default(),
            alive: 8,
            places: [0; 8],
            last: [8; 8],
            host: 8,
            rng,
        }
    }
    fn order(&mut self) -> [usize; 8] {
        let mut order = [8; 8];
        for (n, i) in self
            .seats
            .iter()
            .enumerate()
            .filter_map(|(i, p)| (p.hp > 0).then_some(i))
            .enumerate()
        {
            // Fixed-width random draws are reproducible in Wasm and native code.
            let j = self.rng.u8(0..=n as u8) as usize;
            order[n] = order[j];
            order[j] = i;
        }
        order
    }

    pub fn prepare(&mut self, round: u8) -> Option<Board> {
        let seats = self.order();
        let n = usize::from(self.alive);
        let mut watching = None;
        for (k, &i) in seats[..n].iter().enumerate() {
            if round >= 21 {
                let j = seats[(k + 1 + usize::from(self.rng.u8(0..self.alive - 1))) % n];
                let rival = self.seats[j].board;
                if self.seats[i].scout(rival) && i == 0 {
                    watching = Some(rival);
                }
            }
            self.seats[i].prepare(round, &mut self.pool);
        }
        watching
    }

    pub fn loot(&mut self, round: u8) {
        for seat in &mut self.seats {
            if seat.hp <= 0 {
                continue;
            }
            let kind = usize::from(seat.rng.bool());
            seat.loot(kind);
            seat.gold += seat.rng.u16(2..=6);
            if round < 21
                && let Some(card) = self.pool.take(&mut seat.rng, 0, false)
            {
                seat.pickup(card, &mut self.pool);
            }
        }
    }

    pub fn draft(&mut self, round: u8) -> (Draft, Board) {
        let mut seats = self.order();
        let n = usize::from(self.alive);
        let picking = &mut seats[..n];
        // A stable sort preserves the shuffled tie order. Select the musical
        // host from live boards before anyone can redraft or sell.
        picking.sort_by_key(|&i| self.seats[i].hp);
        let pick = picking
            .iter()
            .position(|&i| i == 0)
            .map_or(0, |index| 1 + index as u8);
        let draft = Draft {
            round,
            hp: self.seats[0].hp.max(0) as u8,
            alive: self.alive,
            pick,
        };
        if !picking.contains(&self.host) || self.rng.bool() {
            self.host = picking[self.rng.u8(0..self.alive) as usize];
        }
        let board = self.seats[self.host].board;
        // Contested contents: the first pair has more options. Equipment
        // is reduced to offensive and defensive components, not item recipes.
        let tier = usize::from((round / 10 - 1).min(4));
        let mut items = std::array::from_fn::<_, 9, _>(|_| {
            let cost = if self.rng.u8(0..3) == 0 {
                tier.saturating_sub(1)
            } else {
                tier
            };
            (self.pool.take(&mut self.rng, cost, false), self.rng.bool())
        });
        let mut remaining = items.len();
        for &i in picking.iter() {
            let p = &mut self.seats[i];
            let j = (0..remaining)
                .max_by_key(|&j| p.draft_value(items[j]))
                .unwrap();
            p.loot(usize::from(items[j].1));
            if let Some(c) = items[j].0 {
                p.pickup(c, &mut self.pool);
            }
            remaining -= 1;
            items[j] = items[remaining];
        }
        for &(card, _) in &items[..remaining] {
            if let Some(c) = card {
                self.pool.release(c);
            }
        }
        (draft, board)
    }

    pub fn fight(&mut self, stage: u8) -> Fight {
        let mut seats = self.order();
        let n = usize::from(self.alive);
        let mut times = [0u32; 8];
        let mut delta = [0i16; 8];
        for k in (0..n).step_by(2) {
            let a = seats[k];
            let ghost = k + 1 == n;
            let b = if ghost {
                seats[usize::from(self.rng.u8(0..k as u8))]
            } else {
                if self.last[a] == seats[k + 1] && k + 2 < n {
                    seats.swap(k + 1, k + 2);
                }
                seats[k + 1]
            };
            let (win, hurt, ds) = duel(
                self.seats[a].power,
                self.seats[b].power,
                stage,
                &mut self.rng,
            );
            times[a] = ds;
            self.last[a] = b;
            if !win {
                delta[a] = hurt;
            }
            // Odd player fights a copy. Its owner cannot take a second loss.
            if !ghost {
                times[b] = ds;
                self.last[b] = a;
                if win {
                    delta[b] = hurt;
                }
            }
        }
        let mut first_exit = None;
        for &i in &seats[..n] {
            let p = &mut self.seats[i];
            if delta[i] > 0 {
                p.hp -= delta[i];
                p.streak = p.streak.min(0) - 1;
            } else {
                p.streak = p.streak.max(0) + 1;
                p.gold += 1;
            }
        }
        // Simultaneous exits: more overkill ranks lower, then lower
        // pre-fight HP. Exact ties already have a shuffled order.
        seats[..n].sort_by_key(|&i| (self.seats[i].hp, delta[i]));
        for &i in &seats[..n] {
            let p = &mut self.seats[i];
            if p.hp > 0 {
                break;
            }
            self.places[i] = self.alive;
            self.alive -= 1;
            first_exit = Some(times[i].min(first_exit.unwrap_or(u32::MAX)));
            for c in p.hand.drain(..) {
                self.pool.release(c);
            }
        }
        if self.alive == 1 {
            self.places[seats[n - 1]] = 1;
        }
        Fight {
            home: times[0],
            longest: *times.iter().max().unwrap(),
            first_exit,
        }
    }
}
