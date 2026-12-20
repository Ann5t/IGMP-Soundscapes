//! Compact, independent seats. Only musical origins and broad front / back
//! roles are needed. One entry per shop unit, including a single flex slot.
use crate::rules::{Board, grade};
use fastrand::Rng;

// Tier boundaries and shared bag sizes from the original 13.23 patch.
// Each row is ordered by champion within its tier. X flexes between K and T.
const START: [usize; 6] = [0, 13, 26, 39, 51, 59];
const COPIES: [u8; 5] = [22, 20, 17, 10, 9];
const ORIGINS: &[u8; 59] = b"EAKBHTKDPCDBT\
HJAPDFKCPBTKB\
ETUFJPKACHCEH\
KXDAHPECDPFF\
IMHJTSPU";
const FRONT: &[u8; 59] = b"0000111011111\
0011110101000\
1100011101101\
011000110111\
10101010";
const XP: [u16; 9] = [2, 2, 6, 10, 20, 36, 48, 80, 84];
// Cumulative ordinary shop odds by level. The final tier is implicit.
const ODDS: [[u8; 4]; 10] = [
    [100, 100, 100, 100],
    [100, 100, 100, 100],
    [75, 100, 100, 100],
    [55, 85, 100, 100],
    [45, 78, 98, 100],
    [30, 70, 95, 100],
    [19, 54, 89, 99],
    [18, 43, 79, 97],
    [10, 30, 55, 90],
    [5, 15, 35, 75],
];
const HEADLINER: [[u8; 4]; 10] = [
    [100, 100, 100, 100],
    [100, 100, 100, 100],
    [100, 100, 100, 100],
    [80, 100, 100, 100],
    [30, 100, 100, 100],
    [0, 75, 100, 100],
    [0, 40, 100, 100],
    [0, 0, 70, 100],
    [0, 0, 0, 90],
    [0, 0, 0, 30],
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Card {
    pub id: usize,
    pub count: u8,
    cost: u8,
    headliner: bool,
    bonus: bool,
}
impl Card {
    fn band(self, focus: u8) -> u8 {
        match ORIGINS[self.id] {
            b'X' if focus == b'T' => b'T',
            b'X' => b'K',
            b => b,
        }
    }
    fn front(self) -> bool {
        FRONT[self.id] == b'1'
    }
    fn stars(self) -> u8 {
        1 + u8::from(self.count >= 3) + u8::from(self.count == 9)
    }
    pub fn slots(self) -> u8 {
        if self.count == 9 {
            1
        } else {
            self.count / 3 + self.count % 3
        }
    }
}

pub(super) struct Pool([u8; 59]);
impl Default for Pool {
    fn default() -> Self {
        let mut pool = Self([0; 59]);
        for (i, n) in COPIES.into_iter().enumerate() {
            pool.0[START[i]..START[i + 1]].fill(n);
        }
        pool
    }
}
impl Pool {
    pub fn take(&mut self, rng: &mut Rng, tier: usize, headline: bool) -> Option<Card> {
        let count = if headline { 3 } else { 1 };
        let range = START[tier]..START[tier + 1];
        let copies = |id: usize| {
            let n = self.0[id];
            if headline && n * 2 < COPIES[tier] {
                0
            } else {
                u16::from(n)
            }
        };
        let total = range.clone().map(copies).sum::<u16>();
        if total == 0 {
            return None;
        }
        let mut ticket = rng.u16(0..total);
        for id in range {
            let available = copies(id);
            if ticket < available {
                self.0[id] -= count;
                // Non-musical class bonuses don't increase an origin count.
                let bonus = headline && !b"IMS".contains(&ORIGINS[id]) && rng.bool();
                return Some(Card {
                    id,
                    count,
                    cost: tier as u8 + 1,
                    headliner: headline,
                    bonus,
                });
            }
            ticket -= available;
        }
        unreachable!()
    }
    pub fn release(&mut self, card: Card) {
        self.0[card.id] += card.count;
    }
    #[cfg(test)]
    pub fn stock(&self) -> &[u8; 59] {
        &self.0
    }
}

#[test]
fn two_seats_can_hold_the_same_two_star_four_cost() {
    let mut pool = Pool::default();
    let mut players = [Seat::new(7), Seat::new(8)];
    // Isolate one four-cost. A headliner reserves three copies, never the
    // entire champion. Two other two-stars would no longer fit after this.
    pool.0[40..51].fill(0);
    for player in &mut players {
        let c = pool.take(&mut player.rng, 3, true).unwrap();
        assert_eq!(c.id, 39);
        player.pickup(c, &mut pool);
        assert_eq!(player.hand[0].stars(), 2);
    }
    assert_eq!(pool.0[39], 4);
    assert!(pool.take(&mut players[0].rng, 3, true).is_none());
    for player in &mut players {
        player.sell(0, &mut pool);
    }
    assert_eq!(pool.0[39], 10);
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Strength {
    pub frontline: i16,
    pub damage: i16,
    pub fielded: u8,
}
impl Strength {
    pub fn total(self) -> i16 {
        self.frontline + self.damage + self.frontline.min(self.damage) / 2
    }
}

pub(super) struct Seat {
    pub hp: i16,
    pub gold: u16,
    pub level: u8,
    pub streak: i8,
    pub rolls: u16,
    pub free_rolls: u16,
    pub board: Board,
    pub power: Strength,
    pub hand: Vec<Card>,
    pub focus: u8,
    pub gear: [u8; 2],
    pub rng: Rng,
    xp: u16,
    // Each seat has its own level target, saving bias and preferred reroll tier.
    saving: u16,
    reroll: u8,
    shops: u16,
    scout: u8,
    contested: u8,
    trade_sector: bool,
}

impl Seat {
    pub fn new(seed: u64) -> Self {
        let mut rng = Rng::with_seed(seed);
        Self {
            hp: 100,
            gold: 0,
            level: 1,
            streak: 0,
            xp: 0,
            rolls: 0,
            free_rolls: 0,
            board: Board::default(),
            power: Strength::default(),
            hand: Vec::with_capacity(16),
            focus: 0,
            gear: [0; 2],
            saving: rng.u16(22..=50),
            reroll: rng.u8(1..=5),
            shops: 0,
            scout: rng.u8(12..=40),
            contested: 0,
            trade_sector: false,
            rng,
        }
    }
    pub fn scout(&mut self, rival: Board) -> bool {
        if self.focus == 0 || self.rng.u8(0..100) >= self.scout {
            return false;
        }
        self.contested = if rival.count(self.focus) >= 3 {
            self.contested.saturating_add(1).min(3)
        } else {
            self.contested.saturating_sub(1)
        };
        true
    }
    pub fn loot(&mut self, kind: usize) {
        self.gear[kind] += 1;
    }
    pub fn draft_value(&self, choice: (Option<Card>, bool)) -> i16 {
        let (card, defense) = choice;
        let want = self.power.frontline < self.power.damage;
        let component = if want == defense { 9 } else { 0 };
        component
            + card.map_or(0, |c| {
                let pair = self
                    .hand
                    .iter()
                    .any(|held| held.id == c.id && held.count % 3 == 2);
                self.worth(c) + i16::from(pair) * 10
            })
    }
    fn earn_xp(&mut self, amount: u16) {
        self.xp += amount;
        while let Some(&cost) = XP.get(usize::from(self.level - 1)) {
            if self.xp < cost {
                break;
            }
            self.level += 1;
            self.xp -= cost;
        }
    }
    fn head(&self) -> Option<usize> {
        self.hand.iter().position(|x| x.headliner)
    }
    fn worth(&self, c: Card) -> i16 {
        let origin = c.band(self.focus);
        let loyalty = if origin == self.focus {
            7 - i16::from(self.contested) * 2
        } else {
            0
        };
        i16::from(c.cost) * 4
            + i16::from(c.stars() - 1) * 9
            + loyalty
            + i16::from(c.headliner) * 4
            + i16::from(c.bonus) * 2
            + i16::from(self.gear[usize::from(c.front())].min(5))
    }
    fn sell(&mut self, i: usize, pool: &mut Pool) {
        let c = self.hand.swap_remove(i);
        let penalty = u16::from(c.stars() > 1 && c.cost > 1);
        self.gold += u16::from(c.cost * c.count) - penalty;
        pool.release(c);
    }
    fn merge(&mut self, card: Card) {
        if let Some(x) = self.hand.iter_mut().find(|x| x.id == card.id) {
            x.count += card.count;
            x.headliner |= card.headliner;
            x.bonus |= card.bonus;
        } else {
            self.hand.push(card);
        }
    }
    fn trim(&mut self, pool: &mut Pool) {
        // Units held in pairs or awaiting a third copy occupy bench slots.
        while self.hand.iter().map(|c| c.slots()).sum::<u8>()
            > 9 + (self.hand.len() as u8).min(self.level)
        {
            let weakest = self
                .hand
                .iter()
                .enumerate()
                .filter(|(_, c)| !c.headliner)
                .min_by_key(|(_, c)| self.worth(**c))
                .map(|(i, _)| i)
                .unwrap();
            self.sell(weakest, pool);
        }
    }
    pub fn pickup(&mut self, c: Card, pool: &mut Pool) {
        if self.hand.iter().any(|x| x.id == c.id && x.count == 9) {
            pool.release(c);
            self.gold += u16::from(c.cost);
        } else {
            self.merge(c);
            self.trim(pool);
        }
    }
    fn buy(&mut self, c: Card, pool: &mut Pool, weakest: i16) -> bool {
        let price = u16::from(c.cost * c.count);
        let copies = self
            .hand
            .iter()
            .find(|x| x.id == c.id)
            .map_or(0, |x| x.count);
        if self.gold < price || copies + c.count > 9 {
            return false;
        }
        let full = self.hand.len() >= usize::from(self.level);
        let value = self.worth(c);
        if c.headliner
            && let Some(old) = self.head()
        {
            // Swap only if the new shop offers a meaningful improvement.
            if self.hand[old].id == c.id || value < self.worth(self.hand[old]) + 5 {
                return false;
            }
            self.sell(old, pool);
        } else if !c.headliner && full {
            let key = c.band(self.focus);
            let chase = key == self.focus || c.cost == self.reroll;
            if copies > 0 {
                if copies >= 3 && !chase {
                    return false;
                }
            } else if value <= weakest + 1 && !(chase && self.hand.len() < self.level as usize + 2)
            {
                return false;
            }
        }
        self.gold -= price;
        self.merge(c);
        self.trim(pool);
        true
    }
    fn shop(&mut self, pool: &mut Pool) {
        self.shops += 1;
        let special = self.head().is_none() || self.shops.is_multiple_of(4);
        let mut offers = [None; 5];
        for (i, slot) in offers.iter_mut().enumerate() {
            let head = special && i == 4;
            let odds = if head { HEADLINER } else { ODDS };
            let roll = self.rng.u8(0..100);
            let tier = odds[self.level as usize - 1].partition_point(|&n| n <= roll);
            *slot = pool.take(&mut self.rng, tier, head);
        }
        let threshold = self
            .hand
            .iter()
            .take(self.level as usize)
            .map(|c| self.worth(*c))
            .min()
            .unwrap_or(0);
        for c in offers.into_iter().rev().flatten() {
            if !self.buy(c, pool, threshold) {
                pool.release(c);
            }
        }
    }
    pub fn field(&mut self) {
        // Sort at most one board and one bench. Re-evaluate after a headliner
        // swap or a scout so contested teams can pivot without a scripted route.
        let mut best = [0i16; 26];
        let mut focus = self.focus;
        let mut top = 0;
        for &c in &self.hand {
            let k = c.band(self.focus);
            let index = usize::from(k - b'A');
            best[index] += i16::from(c.stars()) * 2
                + i16::from(c.cost)
                + i16::from(c.bonus) * 4
                + i16::from(c.headliner) * 3;
            let score = best[index]
                + if k == self.focus {
                    3 - i16::from(self.contested) * 3
                } else {
                    0
                };
            if score > top {
                focus = k;
                top = score;
            }
        }
        if self.focus != focus {
            self.contested = 0;
        }
        self.focus = focus;
        let mut scored = [0; 20];
        for (i, c) in self.hand.iter().enumerate() {
            scored[i] = self.worth(*c);
        }
        // Stable order on equal values prevents unnecessary music changes.
        for i in 1..self.hand.len() {
            let mut j = i;
            while j > 0 && scored[j] > scored[j - 1] {
                self.hand.swap(j, j - 1);
                scored.swap(j, j - 1);
                j -= 1;
            }
        }
        let n = self.hand.len().min(self.level as usize);
        if n >= 3 {
            for front in [true, false] {
                if !self.hand[..n].iter().any(|c| c.front() == front)
                    && let Some(pos) = self.hand.iter().position(|c| c.front() == front)
                {
                    self.hand.swap(n - 1, pos);
                }
            }
        }
        let mut board = Board::default();
        let mut power = Strength {
            fielded: n as u8,
            ..Default::default()
        };
        let mut synergy = 0;
        for c in &self.hand[..n] {
            let k = c.band(self.focus);
            let before = grade(k, board.count(k));
            board.field(k, c.bonus);
            synergy += i16::from(grade(k, board.count(k)) - before);
            let value = 6
                + i16::from(c.cost) * 2
                + [0, 0, 7, 22][c.stars() as usize]
                + i16::from(c.headliner) * 2;
            if c.front() {
                power.frontline += value;
            } else {
                power.damage += value;
            }
        }
        for (v, items) in [
            (&mut power.damage, self.gear[0]),
            (&mut power.frontline, self.gear[1]),
        ] {
            *v += i16::from(items) * 3 + synergy * 3;
        }
        self.power = power;
        self.board = board;
    }

    pub fn prepare(&mut self, round: u8, pool: &mut Pool) {
        if round == 11 {
            return;
        }
        if round < 21 {
            self.gold += u16::from(round % 10);
        } else {
            let streak = match self.streak.unsigned_abs() {
                0 | 1 => 0,
                2 | 3 => 1,
                4 => 2,
                _ => 3,
            };
            self.gold += 5 + (self.gold / 10).min(5) + streak;
        }
        if round > 12 {
            self.earn_xp(2);
        }
        // Model only the effects that change the next shopping decision.
        // An offered refresh augment appeals to reroll players. A weak board
        // prefers immediate components to long-term economy.
        if matches!(round, 21 | 32 | 42) {
            if !self.trade_sector && self.reroll <= 3 && self.rng.u8(0..6) == 0 {
                self.trade_sector = true;
            } else if self.streak <= -2 || self.hp < 45 || self.rng.bool() {
                self.loot(usize::from(self.power.frontline < self.power.damage));
            } else {
                self.gold += 8;
            }
        }
        let aim = match round {
            ..=14 => 1,
            21..=24 => 4,
            25..=31 => 5,
            32..=39 => 6,
            41..=49 => 7,
            51..=59 => 8,
            _ => 9,
        };
        let fast = self.reroll >= 4;
        let level = if fast && round >= 35 { aim + 1 } else { aim };
        let danger = self.hp < 32;
        let save = if danger {
            0
        } else if round < 31 {
            10
        } else {
            self.saving
        };
        while self.level < level
            && self.gold >= 4
            && (self.gold >= save + 4
                || self.gold >= u16::from(4 * (level - self.level)) + 14 && fast)
        {
            self.gold -= 4;
            self.earn_xp(4);
        }
        self.shop(pool);
        if self.trade_sector {
            self.free_rolls += 1;
            self.shop(pool);
        }
        let rolldown = danger
            || round >= 31
                && (self.streak <= -3
                    || self.contested >= 2
                    || (self.level >= self.reroll + 4 && !fast)
                    || matches!(round, 41 | 42 | 51 | 61));
        let budget = if danger {
            10
        } else if rolldown {
            6
        } else {
            0
        };
        for i in 0..budget {
            if self.gold < save + 4 {
                break;
            }
            let punk = i == 0 && self.board.count(b'B') >= 2;
            self.gold -= if punk { 1 } else { 2 };
            self.rolls += 1;
            self.shop(pool);
        }
        self.field();
    }
}

#[test]
fn nine_ordinary_copies_merge_but_the_last_copy_is_still_contested() {
    let mut pool = Pool::default();
    pool.0[40..51].fill(0);
    let mut first = Seat::new(19);
    let mut other = Seat::new(20);
    first.gold = 60;
    first.focus = ORIGINS[39];
    for held in 1..=9 {
        let offer = pool.take(&mut first.rng, 3, false).unwrap();
        assert!(first.buy(offer, &mut pool, 0));
        assert_eq!(first.hand.len(), 1);
        let card = first.hand[0];
        assert_eq!(card.count, held);
        assert_eq!(card.stars(), [1, 1, 2, 2, 2, 2, 2, 2, 3][held as usize - 1]);
        assert_eq!(card.slots(), [1, 2, 1, 2, 3, 2, 3, 4, 1][held as usize - 1]);
        assert_eq!(pool.0[39], 10 - held);
    }
    assert_eq!(first.gold, 24);
    let last = pool.take(&mut other.rng, 3, false).unwrap();
    assert!(!first.buy(last, &mut pool, 0));
    other.pickup(last, &mut pool);
    assert!(pool.take(&mut first.rng, 3, false).is_none());
    first.sell(0, &mut pool);
    assert_eq!(pool.0[39], 9);
    other.sell(0, &mut pool);
    assert_eq!(pool.0[39], 10);
}
