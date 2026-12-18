//! Sample complete board paths and round lengths. Times in the source tables
//! are tenths of a second. Only changes visible to the music system are emitted.
use super::rules::{Board, INTRO, Mix, Parts};
use fastrand::Rng;

const ROUTES: &str = include_str!("../rules/routes.txt");
const SHOPS: &str = include_str!("../rules/shops.txt");
const PANELS: &str = include_str!("../rules/panels.txt");
// Onset of the tempo bridge (first sustained late anchor less its lead-in).
// A change during a carousel takes effect directly on returning to the board.
const UPGRADE_DS: [u32; 9] = [13931, 12100, 15451, 12710, 14428, 12521, 8809, 11071, 13081];

#[derive(Clone, Copy, Debug)]
pub struct Event {
    pub ds: u32,
    pub round: u8,
    pub parts: Parts,
    pub late: bool,
    pub board: Board,
    pub visit: bool,
    pub gold: u16,
    pub level: u8,
    pub rolls: u16,
}

pub fn carousel(round: u8) -> bool {
    round > 14 && round % 10 == 4
}

pub struct Plan {
    pub events: Vec<Event>,
    pub end: u32,
    pub route: usize,
}

fn index(rng: &mut Rng, len: usize) -> usize {
    // Use the same random stream on wasm32 and 64-bit native hosts.
    rng.u64(0..len as u64) as usize
}

struct Round {
    id: u8,
    start: u32,
    len: u32,
    before: Board,
    edits: Vec<(u32, Edit)>,
}

#[derive(Clone, Copy, Debug)]
enum Edit {
    Board(Board),
    Move(Board),
    Restore,
    Shop(Board),
    Watch(Option<Board>),
    Guest(Board),
    Roll,
    Late,
}

fn parse_route(line: &'static str) -> Vec<Round> {
    let mut rounds: Vec<Round> = vec![];
    let mut home = Board::default();
    for word in line.split_ascii_whitespace() {
        let (time, k) = word.split_once(':').unwrap();
        let ds: u32 = time.parse().unwrap();
        if k == "!" || k.contains('-') {
            if let Some(prev) = rounds.last_mut() {
                prev.len = ds - prev.start;
            }
            if k == "!" {
                break;
            }
            let s = k.as_bytes();
            let id = (s[0] - b'0') * 10 + (s[2] - b'0');
            rounds.push(Round {
                id,
                start: ds,
                len: 0,
                before: home,
                edits: vec![],
            });
        } else {
            let round = rounds.last_mut().unwrap();
            let edit = if let Some(other) = k.strip_prefix('@') {
                Edit::Watch((!other.is_empty()).then(|| Board::parse(other)))
            } else {
                home = Board::parse(k);
                Edit::Board(home)
            };
            round.edits.push((ds - round.start, edit));
        }
    }
    // A brief bench-and-return is not two new purchases. Identify the
    // pair before changing round lengths or splicing a shop observation.
    for r in &mut rounds {
        let mut before = r.before;
        for i in 0..r.edits.len() {
            let (t, Edit::Board(b)) = r.edits[i] else {
                continue;
            };
            if let Some(&(u, Edit::Board(back))) = r.edits.get(i + 1)
                && u - t < 10
                && back == before
            {
                r.edits[i].1 = Edit::Move(b);
                r.edits[i + 1].1 = Edit::Move(back);
            } else {
                before = b;
            }
        }
    }
    rounds
}

const SHOP_ROUNDS: [u8; 5] = [41, 42, 43, 45, 46];

#[derive(Clone)]
struct Shop {
    rolls: Vec<u32>,
    boards: [Board; 5],
    // The shop counts omit dormant traits. Only replace them when the
    // complete lock-in panel is visible. No fabricated single-trait edits.
    panels: [Option<(u32, Board)>; 5],
    observed: Vec<(u8, u32, Edit)>,
}

impl Shop {
    fn has_opening(&self) -> bool {
        self.observed.first().is_some_and(|x| x.0 < 41)
    }

    fn last_round(&self) -> Option<u8> {
        self.observed.last().map(|x| x.0).filter(|&r| r >= 47)
    }

    fn before_draft(&self, id: u8) -> Option<Board> {
        if id == 44 {
            return self.panels[2].map(|(_, b)| b);
        }
        if id > 44 && self.last_round().is_none_or(|end| end <= id) {
            return None;
        }
        self.observed.iter().rev().find_map(|&(r, _, e)| match e {
            Edit::Board(b) if r < id => Some(b),
            _ => None,
        })
    }

    fn follow(&mut self, next: &Shop, i: usize) {
        let keep = SHOP_ROUNDS[i];
        self.boards[i + 1..].copy_from_slice(&next.boards[i + 1..]);
        self.panels[i + 1..].copy_from_slice(&next.panels[i + 1..]);
        self.observed.retain(|x| x.0 <= keep);
        self.observed
            .extend(next.observed.iter().copied().filter(|x| x.0 > keep));
    }
}

fn parse_shop(row: &str, observations: &str) -> Shop {
    let mut seq = row.split_ascii_whitespace();
    let times = seq.next().unwrap();
    let rolls = if times == "-" {
        Vec::new()
    } else {
        times
            .split(',')
            .map(|s| s.parse::<u32>().unwrap() * 10)
            .collect()
    };
    let mut shop = Shop {
        rolls,
        boards: std::array::from_fn(|_| Board::parse(seq.next().unwrap())),
        panels: [None; 5],
        observed: vec![],
    };
    // One numbered block per shop. The other tables use the same
    // tenths-of-a-second clock, but these offsets start at each round.
    for line in observations.lines().skip(1) {
        let mut words = line.split_ascii_whitespace();
        let Some(round) = words.next() else { continue };
        let id = round.parse().unwrap();
        for word in words {
            let (delay, key) = word.split_once(':').unwrap();
            let ds = delay.parse().unwrap();
            let edit = if let Some(view) = key.strip_prefix('@') {
                Edit::Watch((!view.is_empty()).then(|| Board::parse(view)))
            } else if let Some(row) = key.strip_prefix('&') {
                Edit::Guest(Board::parse(row))
            } else {
                let board = Board::parse(key);
                if let Some(i) = SHOP_ROUNDS.iter().position(|&r| r == id) {
                    shop.panels[i] = Some((ds, board));
                    continue;
                }
                Edit::Board(board)
            };
            shop.observed.push((id, ds, edit));
        }
    }
    shop
}

struct Scenario {
    openings: Vec<usize>,
    shop: Option<usize>,
}

/// Each full route and each compatible shop observation contributes one
/// scenario. A shop with several possible openings still has only one vote.
/// This is an empirical sample, not a population-frequency estimate.
pub struct Corpus {
    routes: Vec<Vec<Round>>,
    shops: Vec<Shop>,
    scenarios: Vec<Scenario>,
    drafts: Vec<Vec<(Board, u8)>>,
    join: usize,
}

impl Default for Corpus {
    fn default() -> Self {
        let routes: Vec<_> = ROUTES.lines().map(parse_route).collect();
        let shops: Vec<_> = SHOPS
            .lines()
            .zip(PANELS.split('>').skip(1))
            .map(|(s, p)| parse_shop(s, p))
            .collect();
        let pos = |id| routes[0].iter().position(|r| r.id == id).unwrap();
        let pivot = pos(41);
        let mut scenarios: Vec<_> = (0..routes.len())
            .map(|i| Scenario {
                openings: vec![i],
                shop: None,
            })
            .collect();
        let focus: Vec<_> = routes.iter().map(|r| r[pivot].before.focus()).collect();
        for (i, shop) in shops.iter().enumerate() {
            let want = shop.boards[0].focus();
            let mut openings: Vec<_> = (0..routes.len()).filter(|&j| focus[j] == want).collect();
            // Alongside a main-trait-compatible opening, keep the actual
            // early game. A recorded pivot need not keep its original focus.
            if shop.has_opening() {
                openings.push(routes.len() + i);
            }
            if !openings.is_empty() {
                scenarios.push(Scenario {
                    openings,
                    shop: Some(i),
                });
            }
        }
        // A carousel can feature any participant. Index whole boards by
        // round once; do not reach into a later turn or a spectator view.
        let longest = routes.iter().max_by_key(|r| r.len()).unwrap();
        let drafts = longest
            .iter()
            .enumerate()
            .map(|(j, round)| {
                let id = round.id;
                if !carousel(id) {
                    return Vec::new();
                }
                let full = routes.iter().filter_map(|r| r.get(j)).map(|r| r.before);
                let visual = shops.iter().filter_map(|s| s.before_draft(id));
                full.chain(visual)
                    .map(|b| (b, Mix::default().update(b, id / 10)[1]))
                    .collect()
            })
            .collect();
        Self {
            drafts,
            join: pos(47),
            routes,
            shops,
            scenarios,
        }
    }
}

fn draw<T: Copy>(rng: &mut Rng, choices: impl Iterator<Item = T> + Clone) -> Option<T> {
    let n = choices.clone().count();
    if n == 0 {
        None
    } else {
        choices.into_iter().nth(index(rng, n))
    }
}

impl Corpus {
    fn strategy(&self, rng: &mut Rng, prior: Option<usize>) -> (usize, Shop, bool) {
        let available = |&j: &usize| Some(j) != prior;
        let option = draw(
            rng,
            self.scenarios
                .iter()
                .filter(|s| s.openings.iter().any(available)),
        )
        .unwrap();
        let opening = draw(rng, option.openings.iter().copied().filter(available)).unwrap();
        let mut idx = option.shop.unwrap_or_else(|| index(rng, self.shops.len()));
        let mut shop = self.shops[idx].clone();
        if option.shop.is_none() {
            return (opening, shop, false);
        }
        if opening < self.routes.len() {
            shop.observed.retain(|x| x.0 >= 41);
        }
        // Rejoin only at a common lock-in. Match dormant counts too when
        // both observations include them. Keep the donor's subsequent visits.
        for i in 0..shop.boards.len() - 1 {
            let options = (0..self.shops.len()).filter(|&j| {
                let s = &self.shops[j];
                s.boards[i] == shop.boards[i]
                    && match (s.panels[i], shop.panels[i]) {
                        (Some((_, a)), Some((_, b))) => a == b,
                        _ => true,
                    }
            });
            let next = draw(rng, options).unwrap();
            if next != idx {
                shop.follow(&self.shops[next], i);
                idx = next;
            }
        }
        (opening, shop, true)
    }

    /// Pick a whole board, never three independently sampled voices.
    /// In 36 aligned carousels we could compare 25 adjacent pairs. Their
    /// chords sometimes stayed with another participant across rounds.
    fn draft(&self, rng: &mut Rng, round: usize, home: Board, prior: Option<u8>) -> Board {
        let own = Mix::default().update(home, 2)[1];
        // Conditional counts from the same nine games. Matching the home
        // chord is observable; the identity of its player is not.
        let requested = match prior {
            None => (rng.u64(0..12) < 2).then_some(own),
            Some(k) if k == own => (rng.u64(0..10) < 6).then_some(own),
            Some(k) => match rng.u64(0..15) {
                0..4 => Some(own),
                4..9 => Some(k),
                _ => None,
            },
        };
        if requested == Some(own) {
            return home;
        }
        let pool = self.drafts[round]
            .iter()
            .copied()
            .filter(|&(_, k)| k != own);
        // Some chords have no viable board at this stage.
        let mut pick = |target: Option<u8>| {
            draw(
                rng,
                pool.clone().filter(|&(_, k)| {
                    if let Some(want) = target {
                        k == want
                    } else {
                        Some(k) != prior
                    }
                }),
            )
        };
        requested
            .and_then(|k| pick(Some(k)))
            .or_else(|| pick(None))
            .or_else(|| draw(rng, pool))
            .map_or(home, |(b, _)| b)
    }

    pub fn simulate(&self, seed: u64, prior: Option<usize>) -> Plan {
        let mut rng = Rng::with_seed(seed);
        let (route, shop, splice) = self.strategy(&mut rng, prior);
        // A visual-only opening has no sound reference. Borrow the clock and
        // tempo anchor of a full game without borrowing its board edits.
        let clock_route = if route < self.routes.len() {
            route
        } else {
            index(&mut rng, self.routes.len())
        };
        let front = &self.routes[clock_route];
        // When a shop path pivots to a different act, follow a compatible
        // endgame. Never forcibly restore the pre-shop board at 4-7.
        let last = shop.boards[4].focus();
        let suffix = if let Some(through) = shop.last_round().filter(|_| splice) {
            // A visual continuation establishes a lower bound, not the
            // elimination time. Borrow only timing and keep the last board
            // until the match ends or another observation supersedes it.
            if front.last().unwrap().id >= through {
                front
            } else {
                draw(
                    &mut rng,
                    self.routes
                        .iter()
                        .filter(|r| r.last().unwrap().id >= through),
                )
                .unwrap()
            }
        } else if splice && front[self.join].before.focus() != last {
            draw(
                &mut rng,
                self.routes
                    .iter()
                    .filter(|r| r[self.join].before.focus() == last),
            )
            .unwrap_or(front)
        } else {
            front
        };
        let mut state = Game::new(rng.u64(..), rng.u64(..));
        // A reroll line saves for its 4-1 shop rather than spending the
        // same gold twice on both an immediate level and a roll-down.
        state.budget.reserve = (shop.rolls.len() as u16) * 2;
        let mut start = 0;
        let mut edits = Vec::new();
        let mut previous_draft = None;
        for (j, round) in front[..self.join]
            .iter()
            .chain(&suffix[self.join..])
            .enumerate()
        {
            let donor = &self.routes[index(&mut rng, self.routes.len())];
            // An elimination partway through the final round is not a
            // sample of a full round's duration.
            let len = if j + 1 < suffix.len() && j + 1 < donor.len() {
                donor[j].len
            } else {
                round.len
            };
            let draft = carousel(round.id).then(|| {
                // Isolate the selection stream from round lengths and shop draws.
                let mut selection = Rng::with_seed(rng.u64(..));
                let b = self.draft(&mut selection, j, state.home.board, previous_draft);
                previous_draft = Some(Mix::default().update(b, round.id / 10)[1]);
                b
            });
            let late_anchor = UPGRADE_DS[clock_route];
            let clock = front.get(j);
            let switch = clock
                .filter(|r| (r.start..r.start + r.len).contains(&late_anchor))
                .map(|r| (late_anchor - r.start) * len / r.len);
            if switch == Some(0) {
                state.late = true;
            }
            edits.clear();
            if let Some(t) = state.boundary(start, round.id, draft) {
                edits.push((t, Edit::Restore));
            }
            if let Some(t) = switch.filter(|&t| t > 0) {
                edits.push((t, Edit::Late));
            }
            append_edits(&mut edits, round, len, splice, &shop);
            edits.sort_by_key(|e| e.0);
            for &(dt, edit) in &edits {
                if dt < len {
                    state.edit(start + dt, edit);
                }
            }
            start += len;
        }
        Plan {
            events: state.events,
            end: start,
            route,
        }
    }
}

// Retime the first camera change with the round, then keep the measured
// gaps. A short glance leaves the audible view alone. An edit by the
// opponent we are still watching does not restart the arrival timer.
fn views(
    edits: &mut Vec<(u32, Edit)>,
    raw: impl Iterator<Item = (u32, Edit)>,
    len: u32,
    original: u32,
) {
    let mut origin = None;
    let mut pending = None;
    let mut audible = false;
    for (time, edit) in raw {
        if !matches!(edit, Edit::Watch(_) | Edit::Guest(_)) {
            continue;
        }
        let (from, start) = *origin.get_or_insert((time, time * len / original));
        let at = (start + (time - from)).min(len - 1);
        if let Some((due, other)) = pending
            && due < at
        {
            edits.push((due, Edit::Watch(Some(other))));
            audible = true;
            pending = None;
        }
        match edit {
            Edit::Watch(Some(b)) => pending = Some((at + 10, b)),
            Edit::Guest(b) => {
                if let Some((_, board)) = &mut pending {
                    *board = b;
                } else if audible {
                    edits.push((at, Edit::Guest(b)));
                }
            }
            Edit::Watch(None) => {
                if audible {
                    edits.push((at, Edit::Watch(None)));
                }
                pending = None;
                origin = None;
                audible = false;
            }
            _ => unreachable!(),
        }
    }
}

fn append_edits(edits: &mut Vec<(u32, Edit)>, round: &Round, len: u32, splice: bool, shop: &Shop) {
    if round.id == 41 {
        edits.extend(shop.rolls.iter().map(|&ds| (ds, Edit::Roll)));
    }
    if splice {
        let start = shop.observed.partition_point(|x| x.0 < round.id);
        let observed = shop.observed[start..]
            .iter()
            .take_while(|x| x.0 == round.id)
            .map(|&(_, t, e)| (t, e));
        views(edits, observed.clone(), len, len);
        if let Some(i) = SHOP_ROUNDS.iter().position(|&r| r == round.id) {
            // Active-only snapshots were taken at lock-in. An earlier
            // reliable panel can narrow that upper bound.
            let (ds, e) = match shop.panels[i] {
                Some((dt, b)) => (dt, Edit::Board(b)),
                None => (
                    if round.id == 42 { 520 } else { 300 },
                    Edit::Shop(shop.boards[i]),
                ),
            };
            edits.push((ds.min(len - 1), e));
            return;
        }
        if (round.id < 41 && shop.has_opening()) || (round.id >= 47 && shop.last_round().is_some())
        {
            for (ds, e) in observed {
                if matches!(e, Edit::Board(_)) {
                    edits.push((ds.min(len - 1), e));
                }
            }
            return;
        }
    }
    views(edits, round.edits.iter().copied(), len, round.len);
    let mut previous: Option<(u32, u32)> = None;
    for &(time, e) in &round.edits {
        if matches!(e, Edit::Board(_) | Edit::Move(_)) {
            let at = match previous {
                Some((t, prior)) if time - t < 10 => (prior + time - t).min(len - 1),
                _ => time * len / round.len,
            };
            previous = Some((time, at));
            edits.push((at, e));
        }
    }
}

// The economy is a diagnostic approximation: no combat, item or unit AI.
// Spend XP in four-point purchases and keep the unspent fraction across levels.
struct Budget {
    level: u8,
    xp: u16,
    reserve: u16,
    gold: u16,
    rolls: u16,
    rng: Rng,
}
impl Budget {
    fn round(&mut self, round: u8) {
        const XP: [u16; 9] = [2, 2, 6, 10, 20, 36, 48, 80, 84];
        if round == 11 || carousel(round) {
            return;
        }
        self.gold += if round < 21 {
            round as u16 % 10
        } else {
            5 + (self.gold / 10).min(5) + self.rng.u16(0..=2)
        };
        if round > 12 {
            self.xp += 2;
        }
        let aim = match round {
            11..=14 => 1,
            21..=24 => 4,
            25..=31 => 5,
            32..=39 => 6,
            41..=49 => 7,
            51..=59 => 8,
            _ => 9,
        };
        let reserve = if (32..=41).contains(&round) {
            self.reserve
        } else {
            0
        };
        while let Some(&cost) = XP.get(usize::from(self.level - 1)) {
            if self.xp >= cost {
                self.xp -= cost;
                self.level += 1;
            } else if self.level < aim && self.gold >= 4 + reserve {
                self.xp += 4;
                self.gold -= 4;
            } else {
                break;
            }
        }
    }
}

struct Game {
    home: Mix,
    normal: Parts,
    round: u8,
    visit: Option<Mix>,
    draft: Option<Board>,
    late: bool,
    music: Rng,
    budget: Budget,
    events: Vec<Event>,
}
impl Game {
    fn new(music: u64, budget: u64) -> Self {
        Self {
            home: Mix::default(),
            normal: INTRO,
            round: 11,
            visit: None,
            draft: None,
            late: false,
            music: Rng::with_seed(music),
            budget: Budget {
                level: 1,
                xp: 0,
                reserve: 0,
                gold: 0,
                rolls: 0,
                rng: Rng::with_seed(budget),
            },
            events: Vec::with_capacity(64),
        }
    }
    fn boundary(&mut self, ds: u32, round: u8, draft: Option<Board>) -> Option<u32> {
        let mut restore = None;
        self.budget.round(round);
        self.round = round;
        self.visit = None;
        self.draft = draft;
        if draft.is_none() {
            self.normal = self.home.update(self.home.board, round / 10);
            if round > 21 {
                (self.normal, restore) = self.home.at_round(&mut self.music);
            }
        }
        self.emit(ds);
        restore
    }
    fn edit(&mut self, ds: u32, e: Edit) {
        match e {
            Edit::Late => self.late = true,
            Edit::Roll => {
                if self.budget.gold >= 2 {
                    self.budget.gold -= 2;
                    self.budget.rolls += 1;
                }
                // Buying a refresh alone is not an audible board edit.
                return;
            }
            Edit::Restore => {
                // A real edit may already have resolved the conflict.
                if self.normal == self.home.parts {
                    return;
                }
                self.normal = self.home.parts;
                if self.visit.is_some() || self.draft.is_some() {
                    return;
                }
            }
            Edit::Board(row) | Edit::Shop(row) | Edit::Move(row) => {
                let board = if matches!(e, Edit::Shop(_)) {
                    row.with_dormant(self.home.board)
                } else {
                    row
                };
                if self.home.board == board {
                    return;
                }
                if !matches!(e, Edit::Move(_)) {
                    let cost = self.budget.rng.u16(1..=u16::from(self.budget.level.min(5)));
                    self.budget.gold = self.budget.gold.saturating_sub(cost);
                }
                self.normal = self.home.update(board, self.round / 10);
                if self.visit.is_some() || self.draft.is_some() {
                    return;
                }
            }
            Edit::Watch(view) => {
                self.visit = view.map(|b| {
                    let mut mix = Mix::default();
                    mix.update(b, self.round / 10);
                    mix
                });
            }
            Edit::Guest(board) => {
                let Some(view) = &mut self.visit else { return };
                if view.board == board {
                    return;
                }
                view.update(board, self.round / 10);
            }
        }
        self.emit(ds);
    }
    fn emit(&mut self, ds: u32) {
        let (board, parts) = if let Some(b) = self.draft {
            (b, Mix::default().update(b, self.round / 10))
        } else if let Some(view) = self.visit {
            (view.board, view.parts)
        } else {
            (self.home.board, self.normal)
        };
        self.events.push(Event {
            ds,
            round: self.round,
            late: self.late,
            board,
            parts: board.audible(parts, self.late || self.draft.is_some()),
            visit: self.visit.is_some(),
            gold: self.budget.gold,
            level: self.budget.level,
            rolls: self.budget.rolls,
        });
    }
}

pub fn simulate(seed: u64, prior: Option<usize>) -> Plan {
    Corpus::default().simulate(seed, prior)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::{ROLES, grade};

    #[test]
    fn round_tables_are_aligned_and_complete() {
        let c = Corpus::default();
        assert_eq!(c.routes.len(), UPGRADE_DS.len());
        assert_eq!(c.shops.len(), 16);
        assert_eq!(c.scenarios.len(), c.routes.len() + c.shops.len());
        let longest = c.routes.iter().max_by_key(|r| r.len()).unwrap();
        for (route, &up) in c.routes.iter().zip(UPGRADE_DS.iter()) {
            assert!(route.len() > c.join);
            for (r, t) in route.iter().zip(longest.iter()) {
                assert_eq!(r.id, t.id);
                assert!(r.len > 0 && r.edits.iter().all(|(ds, _)| *ds < r.len));
            }
            let switch = route
                .iter()
                .position(|r| (r.start..r.start + r.len).contains(&up))
                .unwrap();
            assert!(c.routes.iter().all(|suffix| suffix.len() > switch));
        }
    }

    #[test]
    fn observations_are_ordered_and_preserve_the_independent_active_counts() {
        let c = Corpus::default();
        let blocks: Vec<_> = PANELS.split('>').skip(1).collect();
        assert_eq!(blocks.len(), SHOPS.lines().count());
        let mut counts = [0; 6];
        for (i, (row, s)) in blocks.iter().zip(&c.shops).enumerate() {
            let mut lines = row.lines();
            assert_eq!(lines.next().unwrap().parse::<usize>().unwrap(), i + 1);
            let mut prev = 0;
            for line in lines {
                let mut words = line.split_ascii_whitespace();
                let r = words.next().unwrap().parse::<u8>().unwrap();
                assert!(prev < r && !carousel(r) && c.routes.iter().flatten().any(|t| t.id == r));
                prev = r;
                let mut watching = false;
                let mut ds = 0;
                let mut boards = 0;
                for token in words {
                    let (t, b) = token.split_once(':').unwrap();
                    let t = t.parse::<u32>().unwrap();
                    assert!(t >= ds && t > 0 && t < 900);
                    ds = t;
                    let panel = if b == "@" {
                        assert!(watching);
                        watching = false;
                        counts[4] += 1;
                        continue;
                    } else if let Some(k) = b.strip_prefix('@') {
                        watching = true;
                        counts[3] += 1;
                        k
                    } else if let Some(k) = b.strip_prefix('&') {
                        assert!(watching);
                        counts[5] += 1;
                        k
                    } else {
                        boards += 1;
                        counts[if r < 41 {
                            0
                        } else if r < 47 {
                            1
                        } else {
                            2
                        }] += 1;
                        b
                    };
                    let x = Board::parse(panel);
                    let normalized = (b'A'..=b'Z')
                        .filter(|&k| x.count(k) > 0)
                        .map(|k| {
                            assert!(ROLES.iter().any(|role| role.contains(&k)) && x.count(k) <= 10);
                            format!("{}{}", k as char, x.count(k))
                        })
                        .collect::<String>();
                    assert!(!panel.is_empty());
                    assert_eq!(panel, normalized);
                }
                assert!(!watching && boards <= 1);
            }
            for (&p, expected) in s.panels.iter().zip(s.boards) {
                let Some((_, b)) = p else {
                    assert!(!s.has_opening());
                    continue;
                };
                for k in b'A'..=b'Z' {
                    let n = b.count(k);
                    assert_eq!(if grade(k, n) > 0 { n } else { 0 }, expected.count(k));
                }
            }
        }
        assert_eq!(counts, [137, 75, 50, 434, 225, 2]);
    }

    #[test]
    fn a_camera_hop_waits_again_but_a_guest_edit_keeps_the_original_deadline() {
        let a = Board::parse("C3E2");
        let b = Board::parse("J1D5");
        let c = Board::parse("B4T2");
        let mut edits = vec![];
        views(
            &mut edits,
            [
                (10, Edit::Watch(Some(a))),
                (13, Edit::Guest(b)),
                (25, Edit::Guest(a)),
                (42, Edit::Watch(Some(b))),
                (49, Edit::Watch(Some(c))),
                (81, Edit::Watch(None)),
                (91, Edit::Watch(Some(b))),
                (99, Edit::Watch(None)),
            ]
            .into_iter(),
            100,
            100,
        );
        assert_eq!(
            edits.iter().map(|x| x.0).collect::<Vec<_>>(),
            [20, 25, 59, 81]
        );
        let mut g = Game::new(13, 29);
        g.boundary(0, 36, None);
        g.edit(5, Edit::Board(Board::parse("K5")));
        let gold = g.budget.gold;
        for (&(t, e), expected) in edits.iter().zip([b, a, c, Board::parse("K5")]) {
            g.edit(t, e);
            assert_eq!(g.events.last().unwrap().board, expected);
            assert_eq!(g.budget.gold, gold);
        }
        assert!(g.visit.is_none());
        assert_eq!(g.normal, *b"KKK");
    }

    #[test]
    fn measured_endings_survive_retiming_and_never_restore_a_clock_donors_board() {
        let c = Corpus::default();
        let mut endings = std::collections::HashSet::new();
        for seed in 0..1024 {
            let mut rng = Rng::with_seed(seed);
            let (_, shop, splice) = c.strategy(&mut rng, None);
            let Some(through) = shop.last_round().filter(|_| splice) else {
                continue;
            };
            let final_board = shop
                .observed
                .iter()
                .rev()
                .find_map(|&(_, _, e)| match e {
                    Edit::Board(b) => Some(b),
                    _ => None,
                })
                .unwrap();
            let plan = c.simulate(seed, None);
            let last = plan
                .events
                .iter()
                .rev()
                .find(|x| !x.visit && !carousel(x.round))
                .unwrap();
            assert!(last.round >= through);
            assert_eq!(last.board, final_board);
            endings.insert(final_board);
        }
        assert_eq!(endings.len(), 13);
    }

    #[test]
    fn same_seed_and_prior_freeze_both_simulation_and_voice_draws() {
        let c = Corpus::default();
        let mut seen = vec![false; c.routes.len() + c.shops.len()];
        for seed in 0..1024 {
            let p = c.simulate(seed, None);
            seen[p.route] = true;
            assert_ne!(p.route, c.simulate(seed, Some(p.route)).route);
            assert!((13000..30000).contains(&p.end));
            assert!(
                p.events
                    .windows(2)
                    .all(|w| w[0].ds <= w[1].ds && (!w[0].late || w[1].late))
            );
            assert!(p.events.last().unwrap().late);
            let again = c.simulate(seed, None);
            assert_eq!(p.events.len(), again.events.len());
            for (e, other) in p.events.iter().zip(&again.events) {
                assert_eq!(
                    (e.ds, e.round, e.board, e.parts),
                    (other.ds, other.round, other.board, other.parts)
                );
                assert!(e.ds < p.end);
                for (role, k) in e.parts.into_iter().enumerate() {
                    if k != 0 && k != b'0' {
                        assert!(ROLES[role].contains(&k) && e.board.count(k) > 0);
                        assert!(e.round >= 21 || grade(k, e.board.count(k)) > 0);
                    } else if k == b'0' {
                        assert_eq!(role, 1);
                    }
                }
            }
        }
        assert!(
            c.scenarios
                .iter()
                .flat_map(|s| &s.openings)
                .all(|&id| seen[id])
        );
    }

    #[test]
    fn transient_observer_does_not_contaminate_home_or_shop() {
        let mut g = Game::new(1, 2);
        g.boundary(0, 27, None);
        g.edit(10, Edit::Board(Board::parse("D4J1")));
        g.edit(20, Edit::Watch(Some(Board::parse("B3E1T1"))));
        assert_eq!(g.events.last().unwrap().parts[1..], *b"BB");
        g.edit(30, Edit::Board(Board::parse("D4U1")));
        g.edit(40, Edit::Watch(None));
        assert_eq!(g.events.last().unwrap().parts, *b"UDD");
        g.boundary(50, 34, Some(Board::parse("B3")));
        g.boundary(80, 35, None);
        assert_eq!(g.events.last().unwrap().parts, *b"UDD");
        let before = g.events.len();
        g.edit(100, Edit::Roll);
        assert_eq!(g.events.len(), before);
    }
    #[test]
    fn reinstating_the_same_unit_is_free_and_a_stale_restore_cannot_undo_an_edit() {
        let r = parse_route("0:3-6 100:C5E2 300:3-7 424:C5E1 428:C5E2 600:!");
        let mut g = Game::new(4, 9);
        g.boundary(0, 36, None);
        g.edit(100, r[0].edits[0].1);
        g.boundary(300, 37, None);
        let gold = g.budget.gold;
        for &(ds, edit) in &r[1].edits {
            assert!(matches!(edit, Edit::Move(_)));
            g.edit(300 + ds, edit);
        }
        assert_eq!(gold, g.budget.gold);
        assert_eq!(g.normal, [0, b'C', b'C']);
        g.edit(450, Edit::Board(Board::parse("D4J1")));
        let n = g.events.len();
        g.edit(455, Edit::Restore);
        assert_eq!(n, g.events.len());
        assert_eq!(g.normal, *b"JDD");
    }

    #[test]
    fn draft_samples_an_intact_board_without_overwriting_home() {
        let c = Corpus::default();
        let mut kinds = [false; 3];
        let j = c.routes[0].iter().position(|r| r.id == 34).unwrap();
        let own = Board::parse("T5");
        for seed in 0..128 {
            let b = c.draft(&mut Rng::with_seed(seed), j, own, Some(b'C'));
            assert!(
                own == b
                    || c.routes.iter().any(|r| r[j].before == b)
                    || c.shops.iter().any(|s| s.before_draft(34) == Some(b))
            );
            let k = Mix::default().update(b, 3)[1];
            kinds[match k {
                b'T' => 0,
                b'C' => 1,
                _ => 2,
            }] = true;
        }
        assert_eq!(kinds, [true; 3]);
    }

    #[test]
    fn the_dwell_applies_only_to_visiting_and_short_edits_keep_their_duration() {
        let r = parse_route("0:2-7 20:C5E1 24:C5E2 90:@D4J1 96:@ 150:@B3E1T1 183:@ 300:!");
        let mut edits = vec![];
        append_edits(
            &mut edits,
            &r[0],
            450,
            false,
            &parse_shop("- D5 D5 D5 D5 D5", "-"),
        );
        // The caller also merges the tempo marker before sorting.
        edits.sort_by_key(|e| e.0);
        assert_eq!(
            edits.iter().map(|x| x.0).collect::<Vec<_>>(),
            [30, 34, 235, 258]
        );
    }
}
