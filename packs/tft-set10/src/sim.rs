//! Sample complete board paths and round lengths. Times in the source tables
//! are tenths of a second. Only changes visible to the music system are emitted.
use super::rules::{Board, INTRO, Mix, Parts};
use fastrand::Rng;

const ROUTES: &str = include_str!("../rules/routes.txt");
const PLAYERS: &str = include_str!("../rules/players.txt");
const TIMING: &str = include_str!("../rules/timing.txt");
const PANELS: &str = include_str!("../rules/panels.txt");
#[cfg(test)]
const SHOPS: &str = include_str!("../rules/shops.txt");

#[derive(Clone, Copy, Debug)]
pub struct Event {
    pub ds: u32,
    pub round: u8,
    pub parts: Parts,
    pub late: bool,
    pub board: Board,
    pub visit: bool,
    /// One-based release wave on the shared carousel, otherwise zero.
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
    pub end: u32,
    /// A result sound was identified this many tenths after lethal damage.
    /// Unknown and winning finishes never imply a loss.
    pub elimination_delay: Option<u32>,
    pub route: usize,
    pub free_rolls: u16,
}

impl Plan {
    pub fn playback_end(&self) -> u32 {
        // Let the accompaniment recover under the result cue before opening
        // a new match. Keep this tail out of the simulated round durations.
        self.end + self.elimination_delay.map_or(0, |delay| delay + 60)
    }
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
    Watch(Option<Board>),
    Guest(Board),
    Roll(u16),
    Experience,
    Knockout,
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
    boards: [Board; 5],
    observed: Vec<(u8, u32, Edit)>,
}

impl Shop {
    fn has_opening(&self) -> bool {
        self.observed.first().is_some_and(|x| x.0 < 41)
    }

    fn last_round(&self) -> u8 {
        self.observed.last().unwrap().0
    }

    fn before_draft(&self, id: u8) -> Option<Board> {
        if self.last_round() <= id {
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
        self.observed.retain(|x| x.0 <= keep);
        self.observed
            .extend(next.observed.iter().copied().filter(|x| x.0 > keep));
    }
}

fn parse_shop(observations: &str) -> Shop {
    let mut shop = Shop {
        boards: [Board::default(); 5],
        observed: vec![],
    };
    // One numbered block per shop. Offsets start at each round.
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
                    shop.boards[i] = board;
                }
                Edit::Board(board)
            };
            shop.observed.push((id, ds, edit));
        }
    }
    shop
}

/// Game time is relative to each round. The first loss and the duration
/// of that fight form one observation, even when other rounds are resampled.
#[derive(Clone, Copy, Debug)]
struct Knockout {
    round: u8,
    offset: u32,
    duration: u32,
}

#[derive(Clone, Copy, Debug)]
struct Funds {
    level: u8,
    xp: u16,
    gold: u16,
}

struct Player {
    waves: &'static [u8],
    // Consecutive complete rounds from 4-1. The last, possibly truncated
    // fight is always taken from finish, never used to fill another lobby.
    late_lengths: Vec<u32>,
    first_out: Option<Knockout>,
    finish: (u8, u32),
    elimination_delay: Option<u32>,
    funds: Funds,
    actions: Vec<(u32, Edit)>,
}

impl Player {
    fn wave(&self, round: u8) -> u8 {
        self.waves[usize::from(round / 10 - 2)] - b'0'
    }

    fn late_length(&self, round: u8) -> u32 {
        self.late_lengths[usize::from((round / 10 - 4) * 7 + round % 10 - 1)]
    }
}

fn parse_player(row: &str, timing: &'static str, route: Option<&[Round]>) -> Player {
    let mut times = timing.split_ascii_whitespace();
    let waves = times.next().unwrap().as_bytes();
    let late_lengths = match route {
        Some(full) => full[..full.len() - 1]
            .iter()
            .filter(|r| r.id >= 41)
            .map(|r| r.len)
            .collect(),
        None => times.map(|s| s.parse().unwrap()).collect(),
    };
    let mut words = row.split_ascii_whitespace();
    let triple = |s: &str| {
        let mut it = s.split(':').map(|v| v.parse::<u32>().unwrap());
        let values: [_; 3] = std::array::from_fn(|_| it.next().unwrap());
        assert!(it.next().is_none());
        values
    };
    let first = words.next().unwrap();
    let first_out = (first != "-").then(|| {
        let [round, offset, duration] = triple(first);
        Knockout {
            round: round.try_into().unwrap(),
            offset,
            duration,
        }
    });
    let (id, finish) = words.next().unwrap().split_once(':').unwrap();
    let (time, delay) = finish.split_once('+').map_or((finish, None), |(t, d)| {
        (t, Some(d.parse::<u32>().unwrap()))
    });
    let [level, xp, gold] = triple(words.next().unwrap());
    let funds = Funds {
        level: level.try_into().unwrap(),
        xp: xp.try_into().unwrap(),
        gold: gold.try_into().unwrap(),
    };
    let actions = words
        .map(|word| {
            let (ds, cost) = word.split_once(':').unwrap_or((word, "2"));
            let edit = match cost {
                "xp" => Edit::Experience,
                amount => Edit::Roll(amount.parse().unwrap()),
            };
            (ds.parse().unwrap(), edit)
        })
        .collect();
    Player {
        waves,
        late_lengths,
        first_out,
        finish: (id.parse().unwrap(), time.parse().unwrap()),
        elimination_delay: delay,
        funds,
        actions,
    }
}

struct Strategy<'a> {
    opening: usize,
    shop: Option<Shop>,
    // The order of operations in 4-1 belongs to the opening shop.
    // After a pivot the last donor owns the rest of the lobby clock.
    player: &'a Player,
    lobby: &'a Player,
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
    players: Vec<Player>,
    longest: usize,
}

impl Default for Corpus {
    fn default() -> Self {
        let routes: Vec<_> = ROUTES.lines().map(parse_route).collect();
        let shops: Vec<_> = PANELS.split('>').skip(1).map(parse_shop).collect();
        let players: Vec<_> = PLAYERS
            .lines()
            .zip(TIMING.lines())
            .enumerate()
            .map(|(i, (row, times))| parse_player(row, times, routes.get(i).map(Vec::as_slice)))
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
        let longest = (0..routes.len()).max_by_key(|&i| routes[i].len()).unwrap();
        let drafts = routes[longest]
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
            players,
            longest,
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
    fn strategy(&self, rng: &mut Rng, prior: Option<usize>) -> Strategy<'_> {
        let available = |&j: &usize| Some(j) != prior;
        let option = draw(
            rng,
            self.scenarios
                .iter()
                .filter(|s| s.openings.iter().any(available)),
        )
        .unwrap();
        let opening = draw(rng, option.openings.iter().copied().filter(available)).unwrap();
        let Some(mut idx) = option.shop else {
            let player = &self.players[opening];
            return Strategy {
                opening,
                shop: None,
                player,
                lobby: player,
            };
        };
        let player = &self.players[self.routes.len() + idx];
        let mut shop = self.shops[idx].clone();
        if opening < self.routes.len() {
            shop.observed.retain(|x| x.0 >= 41);
        }
        // An equal lock-in includes dormant counts. Keep the donor's
        // subsequent visits, last fight and the first elimination together.
        for i in 0..shop.boards.len() - 1 {
            let options =
                (0..self.shops.len()).filter(|&j| self.shops[j].boards[i] == shop.boards[i]);
            let next = draw(rng, options).unwrap();
            if next != idx {
                shop.follow(&self.shops[next], i);
                idx = next;
            }
        }
        Strategy {
            opening,
            shop: Some(shop),
            player,
            lobby: &self.players[self.routes.len() + idx],
        }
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
        let Strategy {
            opening: route,
            shop,
            player,
            lobby,
        } = self.strategy(&mut rng, prior);
        let mut state = Game::new(rng.u64(..), rng.u64(..));
        state.budget.checkpoint = Some(player.funds);
        let mut start = 0;
        let mut edits = Vec::new();
        let mut previous_draft = None;
        let (last, last_len) = lobby.finish;
        let longest = &self.routes[self.longest];
        let path = self.routes.get(route).unwrap_or(longest);
        for (j, template) in longest.iter().enumerate() {
            let round = path.get(j).unwrap_or(template);
            let out = lobby.first_out.filter(|x| x.round == round.id);
            // Keep the seeded board draws stable even after switching to
            // one continuous late-game timeline.
            let donor = &self.routes[index(&mut rng, self.routes.len())];
            // A truncated final fight cannot stand in for a complete round.
            // Keep the observed position of the first elimination relative
            // to combat, not a fraction of a resampled preparation phase.
            let len = if round.id == last {
                last_len
            } else if round.id >= 41 {
                lobby.late_length(round.id)
            } else if let Some(x) = out {
                x.duration
            } else if j + 1 < donor.len() {
                donor[j].len
            } else {
                template.len
            };
            let draft = carousel(round.id).then(|| {
                let mut selection = Rng::with_seed(rng.u64(..));
                let b = self.draft(&mut selection, j, state.home.board, previous_draft);
                previous_draft = Some(Mix::default().update(b, round.id / 10)[1]);
                let source = if round.id < 41 {
                    &self.players[route]
                } else {
                    lobby
                };
                (b, source.wave(round.id))
            });
            edits.clear();
            if let Some(t) = state.boundary(start, round.id, draft) {
                edits.push((t, Edit::Restore));
            }
            if let Some(x) = out {
                edits.push((x.offset, Edit::Knockout));
            }
            if round.id == 41 {
                edits.extend_from_slice(&player.actions);
            }
            append_edits(&mut edits, round, len, shop.as_ref());
            edits.sort_by_key(|e| e.0);
            for &(dt, edit) in &edits {
                if dt < len {
                    state.edit(start + dt, edit);
                }
            }
            start += len;
            if round.id == last {
                break;
            }
        }
        Plan {
            events: state.events,
            end: start,
            elimination_delay: lobby.elimination_delay,
            route,
            free_rolls: state.budget.free_rolls,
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

fn append_edits(edits: &mut Vec<(u32, Edit)>, round: &Round, len: u32, shop: Option<&Shop>) {
    if let Some(shop) = shop.filter(|s| round.id >= 41 || s.has_opening()) {
        let start = shop.observed.partition_point(|x| x.0 < round.id);
        let observed = shop.observed[start..]
            .iter()
            .take_while(|x| x.0 == round.id)
            .map(|&(_, t, e)| (t, e));
        views(edits, observed.clone(), len, len);
        for (ds, e) in observed {
            if matches!(e, Edit::Board(_)) {
                edits.push((ds.min(len - 1), e));
            }
        }
        return;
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
    checkpoint: Option<Funds>,
    free_rolls: u16,
    gold: u16,
    rolls: u16,
    rng: Rng,
}
impl Budget {
    const XP: [u16; 9] = [2, 2, 6, 10, 20, 36, 48, 80, 84];

    fn level_up(&mut self, target: u8) {
        while let Some(&cost) = Self::XP.get(usize::from(self.level - 1)) {
            if self.xp >= cost {
                self.xp -= cost;
                self.level += 1;
            } else if self.level < target && self.gold >= 4 {
                self.xp += 4;
                self.gold -= 4;
            } else {
                break;
            }
        }
    }

    fn round(&mut self, round: u8) {
        if round == 41
            && let Some(f) = self.checkpoint.take()
        {
            self.level = f.level;
            self.xp = f.xp;
            self.gold = f.gold;
            return;
        }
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
        self.level_up(self.checkpoint.map_or(aim, |f| aim.min(f.level)));
    }
}

struct Game {
    home: Mix,
    normal: Parts,
    round: u8,
    visit: Option<Mix>,
    draft: Option<(Board, u8)>,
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
                checkpoint: None,
                free_rolls: 0,
                gold: 0,
                rolls: 0,
                rng: Rng::with_seed(budget),
            },
            events: Vec::with_capacity(64),
        }
    }
    fn boundary(&mut self, ds: u32, round: u8, draft: Option<(Board, u8)>) -> Option<u32> {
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
            Edit::Knockout => self.late = true,
            Edit::Roll(fee) => {
                if fee == 0 {
                    self.budget.free_rolls += 1;
                } else if self.budget.gold >= fee {
                    self.budget.gold -= fee;
                    self.budget.rolls += 1;
                }
                // Buying a refresh alone is not an audible board edit.
                return;
            }
            Edit::Experience => {
                if self.budget.gold >= 4 {
                    self.budget.gold -= 4;
                    self.budget.xp += 4;
                    self.budget.level_up(self.budget.level);
                }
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
            Edit::Board(board) | Edit::Move(board) => {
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
                if self.draft.is_some() {
                    return;
                }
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
        let (board, parts) = if let Some((b, _)) = self.draft {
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
            wave: self.draft.map_or(0, |(_, wave)| wave),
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
        assert_eq!(c.routes.len(), 9);
        assert_eq!(c.shops.len(), 16);
        assert_eq!(c.players.len(), c.routes.len() + c.shops.len());
        assert_eq!(c.scenarios.len(), c.players.len());
        let longest = &c.routes[c.longest];
        for (route, player) in c.routes.iter().zip(&c.players) {
            let last = route.last().unwrap();
            assert_eq!(player.finish, (last.id, last.len));
            for (r, t) in route.iter().zip(longest) {
                assert_eq!(r.id, t.id);
                assert!(r.len > 0 && r.edits.iter().all(|(ds, _)| *ds < r.len));
            }
            let x = player.first_out.unwrap();
            assert_eq!(
                x.duration,
                route.iter().find(|r| r.id == x.round).unwrap().len
            );
        }
        let mut paid = 0;
        let mut free = 0;
        for p in &c.players {
            if let Some(x) = p.first_out {
                assert!(x.round < p.finish.0 && x.offset < x.duration);
                assert!(longest.iter().any(|r| r.id == x.round));
                assert!(carousel(x.round) || x.offset > 320);
            }
            assert!(longest.iter().any(|r| r.id == p.finish.0));
            assert!(p.actions.windows(2).all(|a| a[0].0 < a[1].0));
            let mut spent = 0;
            for &(at, e) in &p.actions {
                assert!((1..=200).contains(&at));
                match e {
                    Edit::Roll(0) => free += 1,
                    Edit::Roll(c @ 1..=2) => {
                        paid += 1;
                        spent += c;
                    }
                    Edit::Experience => spent += 4,
                    _ => panic!("unexpected shop action"),
                }
            }
            assert!(spent <= p.funds.gold);
            assert!(p.funds.xp < Budget::XP[usize::from(p.funds.level - 1)]);
        }
        assert_eq!((paid, free), (81, 7));
    }

    #[test]
    fn late_rounds_and_release_waves_stay_with_their_lobby() {
        let c = Corpus::default();
        assert_eq!(TIMING.lines().count(), c.players.len());
        let mut fifth = [0; 4];
        let mut observed = 0;
        for (i, p) in c.players.iter().enumerate() {
            let rounds = c.routes[c.longest].iter().take_while(|r| r.id < p.finish.0);
            assert_eq!(
                p.late_lengths.len(),
                rounds.clone().filter(|r| r.id >= 41).count()
            );
            assert_eq!(
                p.waves.len(),
                rounds.clone().filter(|r| carousel(r.id)).count()
            );
            if let Some(out) = p.first_out.filter(|out| out.round >= 41) {
                assert_eq!(p.late_length(out.round), out.duration);
            }
            let mut remaining = 4;
            for round in rounds.filter(|r| carousel(r.id)) {
                let wave = p.wave(round.id);
                if round.id < 41
                    && i >= c.routes.len()
                    && !c.shops[i - c.routes.len()].has_opening()
                {
                    assert_eq!(wave, 0);
                    continue;
                }
                observed += 1;
                if round.id >= 41 {
                    let len = p.late_length(round.id);
                    let groups = (len + 30 - 110) / 60;
                    assert!(len.abs_diff(110 + 60 * groups) <= 3);
                    assert!((1..=remaining).contains(&groups));
                    remaining = groups;
                    if round.id == 54 {
                        fifth[groups as usize - 1] += 1;
                    }
                }
                assert!((1..=remaining).contains(&u32::from(wave)));
            }
        }
        assert_eq!(observed, 41 + 66);
        assert_eq!(fifth[3], 3);
        let mut covered = std::collections::HashSet::new();
        for seed in 0..1024 {
            let strategy = c.strategy(&mut Rng::with_seed(seed), None);
            let lobby = strategy.lobby;
            let p = c.simulate(seed, None);
            let mut starts = Vec::new();
            for e in p.events {
                if carousel(e.round) {
                    let owner = if e.round < 41 {
                        &c.players[p.route]
                    } else {
                        lobby
                    };
                    assert_eq!(e.wave, owner.wave(e.round));
                    assert!(e.wave > 0 && !e.visit);
                } else {
                    assert_eq!(e.wave, 0);
                }
                if e.round >= 41 && starts.last().is_none_or(|&(id, _)| id != e.round) {
                    starts.push((e.round, e.ds));
                }
            }
            for pair in starts.windows(2) {
                assert_eq!(pair[1].1 - pair[0].1, lobby.late_length(pair[0].0));
            }
            covered.insert(&lobby.late_lengths);
        }
        assert_eq!(covered.len(), c.players.len());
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
            assert_eq!(s.last_round(), c.players[c.routes.len() + i].finish.0);
            let independent = SHOPS
                .lines()
                .nth(i)
                .unwrap()
                .split_ascii_whitespace()
                .map(Board::parse);
            assert_eq!(independent.clone().count(), SHOP_ROUNDS.len());
            for (b, expected) in s.boards.iter().zip(independent) {
                for k in b'A'..=b'Z' {
                    let n = b.count(k);
                    assert_eq!(if grade(k, n) > 0 { n } else { 0 }, expected.count(k));
                }
            }
        }
        assert_eq!(counts, [137, 80, 53, 434, 225, 2]);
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
            let Some(shop) = c.strategy(&mut rng, None).shop else {
                continue;
            };
            let through = shop.last_round();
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
            assert_eq!(last.round, through);
            assert_eq!(last.board, final_board);
            endings.insert(final_board);
        }
        assert_eq!(endings.len(), 16);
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
        g.boundary(50, 34, Some((Board::parse("B3"), 2)));
        g.boundary(80, 35, None);
        assert_eq!(g.events.last().unwrap().parts, *b"UDD");
        let before = g.events.len();
        g.edit(100, Edit::Roll(2));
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
        append_edits(&mut edits, &r[0], 450, None);
        // The caller also merges the tempo marker before sorting.
        edits.sort_by_key(|e| e.0);
        assert_eq!(
            edits.iter().map(|x| x.0).collect::<Vec<_>>(),
            [30, 34, 235, 258]
        );
    }
    #[test]
    fn the_lobby_drives_the_first_loss_and_the_shop_keeps_its_own_budget() {
        let c = Corpus::default();
        let mut seen = [false; 3];
        for seed in 0..512 {
            let strategy = c.strategy(&mut Rng::with_seed(seed), None);
            let p = c.simulate(seed, None);
            let first = p.events.iter().find(|x| x.late);
            let turn = |id| p.events.iter().find(|e| e.round == id).unwrap();
            if let Some(x) = strategy.lobby.first_out {
                assert_eq!(first.unwrap().ds, turn(x.round).ds + x.offset);
                assert_eq!(first.unwrap().round, x.round);
                seen[usize::from(carousel(x.round))] = true;
            } else {
                assert!(first.is_none());
                seen[2] = true;
            }
            let (last, len) = strategy.lobby.finish;
            assert_eq!(p.end, turn(last).ds + len);
            assert_eq!(p.elimination_delay, strategy.lobby.elimination_delay);
            let funds = strategy.player.funds;
            assert_eq!((turn(41).level, turn(41).gold), (funds.level, funds.gold));
            let mut rolls = [0; 2];
            for &(_, action) in &strategy.player.actions {
                if let Edit::Roll(cost) = action {
                    rolls[usize::from(cost == 0)] += 1;
                }
            }
            assert_eq!([turn(42).rolls, p.free_rolls], rolls);
        }
        assert!(seen.into_iter().all(|x| x));
    }

    #[test]
    fn free_and_discounted_refreshes_and_experience_are_silent() {
        let mut g = Game::new(1, 2);
        g.budget.checkpoint = Some(Funds {
            level: 6,
            xp: 34,
            gold: 5,
        });
        g.boundary(0, 41, None);
        for e in [
            Edit::Experience,
            Edit::Roll(0),
            Edit::Roll(2),
            Edit::Roll(1),
        ] {
            g.edit(10, e);
        }
        assert_eq!(g.events.len(), 1);
        let b = g.budget;
        assert_eq!(
            (b.level, b.xp, b.gold, b.rolls, b.free_rolls),
            (7, 2, 0, 1, 1)
        );
    }
}
