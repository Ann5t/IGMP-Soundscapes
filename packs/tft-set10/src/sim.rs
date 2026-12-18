use super::rules::{Parts, select};
const ROUTES: &str = include_str!("../rules/routes.txt");
const SHOPS: &str = include_str!("../rules/shops.txt");
const UPGRADE: [u32; 9] = [1395, 1210, 1546, 1273, 1442, 1253, 882, 1108, 1270];
#[derive(Clone, Debug)]
pub struct Event {
    pub ds: u32,
    pub round: u8,
    pub parts: Parts,
    pub late: bool,
    pub board: &'static str,
    pub visit: bool,
    pub gold: u16,
    pub level: u8,
    pub rolls: u16,
}
pub struct Plan {
    pub events: Vec<Event>,
    pub end: u32,
    pub route: usize,
}
fn main_trait(s: &str) -> u8 {
    s.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .max_by_key(|v| v[1])
        .map_or(0, |v| v[0])
}
fn round_id(s: &str) -> u8 {
    let v = s.as_bytes();
    (v[0] - 48) * 10 + v[2] - 48
}
pub fn simulate(seed: u64, prior: Option<usize>) -> Plan {
    let mut rng = fastrand::Rng::with_seed(seed);
    let mut route = rng.u64(0..9) as usize;
    if Some(route) == prior {
        route = (route + rng.u64(1..9) as usize) % 9
    }
    let mut timeline: Vec<(u32, &str)> = ROUTES
        .lines()
        .nth(route)
        .unwrap()
        .split_whitespace()
        .map(|s| {
            let (t, k) = s.split_once(':').unwrap();
            (t.parse().unwrap(), k)
        })
        .collect();
    // Resample round lengths at matching stages while preserving the order of edits.
    let mut anchors: Vec<_> = timeline
        .iter()
        .filter(|(_, k)| k.contains('-') || *k == "!")
        .copied()
        .collect();
    let original = anchors.clone();
    for j in 0..anchors.len() - 1 {
        let donor = ROUTES.lines().nth(rng.u64(0..9) as usize).unwrap();
        let stamp = |round: &str| {
            donor
                .split_whitespace()
                .filter_map(|s| s.split_once(':'))
                .find(|(_, r)| *r == round)
                .and_then(|(t, _)| t.parse::<u32>().ok())
        };
        let (t, k) = original[j];
        let (end, next) = original[j + 1];
        let len = if next == "!" {
            end - t
        } else {
            stamp(k).zip(stamp(next)).map_or(end - t, |(a, b)| b - a)
        };
        anchors[j + 1].0 = anchors[j].0 + len;
    }
    let retime = |t: u32| {
        let j = original
            .partition_point(|(a, _)| *a <= t)
            .saturating_sub(1)
            .min(original.len() - 2);
        anchors[j].0
            + (t - original[j].0) * (anchors[j + 1].0 - anchors[j].0)
                / (original[j + 1].0 - original[j].0)
    };
    for (t, _) in &mut timeline {
        *t = retime(*t)
    }
    timeline.push((retime(UPGRADE[route] * 10), "late"));
    let pivot = anchors.iter().find(|(_, k)| *k == "4-1").unwrap().0;
    let focus = timeline
        .iter()
        .rev()
        .find(|(t, k)| *t < pivot && k.as_bytes()[0].is_ascii_uppercase())
        .map_or(0, |(_, k)| main_trait(k));
    let pool: Vec<_> = SHOPS
        .lines()
        .filter(|line| main_trait(line.split_whitespace().nth(1).unwrap()) == focus)
        .collect();
    let shop = if pool.is_empty() {
        SHOPS.lines().nth(rng.u64(0..16) as usize).unwrap()
    } else {
        pool[rng.u64(0..pool.len() as u64) as usize]
    };
    let mut segment = shop.split_whitespace();
    for sec in segment
        .next()
        .unwrap()
        .split(',')
        .filter_map(|x| x.parse::<u32>().ok())
    {
        timeline.push((pivot + sec * 10, "roll"))
    }
    // Only splice compatible stage-four board snapshots. Preserve full rows, not independent counts.
    if !pool.is_empty() && rng.bool() {
        let stop = anchors.iter().find(|(_, k)| *k == "4-7").unwrap().0;
        let restore = timeline
            .iter()
            .rev()
            .find(|(t, k)| *t < stop && k.as_bytes()[0].is_ascii_uppercase())
            .unwrap()
            .1;
        timeline.retain(|(t, k)| *t < pivot || *t >= stop || !k.as_bytes()[0].is_ascii_uppercase());
        for (key, b) in ["4-1", "4-2", "4-3", "4-5", "4-6"].into_iter().zip(segment) {
            let t = anchors.iter().find(|(_, k)| *k == key).unwrap().0;
            timeline.push((t + if key == "4-1" { 205 } else { 65 }, b));
        }
        timeline.push((stop + 20, restore));
    }
    timeline.sort_by_key(|x| x.0);
    let mut home = "";
    let mut visit = None;
    let mut round = 11;
    let mut late = false;
    let mut gold = 0u16;
    let mut level = 1u8;
    let mut rolls = 0;
    let mut events = vec![];
    let mut parts = [0, b'0', 0];
    let mut saved = parts;
    // Delay the observer mix by one second. A return before that
    // cancels the request. Only three visits were observed.
    let mut pending = None;
    let mut cancel = vec![];
    for (i, &(ds, k)) in timeline.iter().enumerate() {
        if k.starts_with('@') && k != "@" {
            pending = Some((i, ds));
        } else if k == "@"
            && let Some((j, t)) = pending.take()
            && ds - t < 10
        {
            cancel.extend([j, i]);
        }
    }
    for i in cancel {
        timeline[i].1 = "ignore";
    }
    for (ds, k) in &mut timeline {
        if k.starts_with('@') {
            *ds += 10;
        }
    }
    timeline.sort_by_key(|p| p.0);
    for (ds, k) in timeline {
        if k == "ignore" {
            continue;
        }
        if k == "!" {
            break;
        }
        let boundary = k.contains('-');
        if boundary {
            round = round_id(k);
            gold += u16::from((round / 10).min(5)) + 1 + (gold / 10).min(5) + rng.u16(0..=2);
            let aim = match round {
                11..=14 => round % 10,
                21..=24 => 4,
                25..=31 => 5,
                32..=39 => 6,
                41..=49 => 7,
                51..=59 => 8,
                _ => 9,
            };
            if level < aim && (round < 25 || gold >= 12) {
                if round >= 25 {
                    gold -= 12
                }
                level += 1;
            }
        } else if k == "roll" {
            if gold >= 2 {
                gold -= 2;
                rolls += 1;
            }
            continue;
        } else if k == "late" {
            late = true
        } else if k == "@" {
            visit = None;
            parts = saved;
        } else if let Some(other) = k.strip_prefix('@') {
            saved = parts;
            visit = Some(other);
        } else {
            if home != k {
                gold = gold.saturating_sub(rng.u16(1..=u16::from(level.min(5))))
            }
            home = k;
        }
        let draft = round > 14 && round % 10 == 4;
        let board = if draft {
            ["J1D4", "E2K1", "B2", "T3", "H3P3"][rng.u64(0..5) as usize]
        } else {
            visit.unwrap_or(home)
        };
        if k != "@" && k != "late" {
            // 8 of 39 eligible starts differed from the base harmony (s10_validate.py).
            let variation = boundary && !draft && round > 21 && rng.u64(0..39) < 8;
            parts = select(board, round / 10, parts, variation);
        }
        events.push(Event {
            ds,
            round,
            parts,
            board,
            late,
            visit: visit.is_some(),
            gold,
            level,
            rolls,
        });
    }
    Plan {
        events,
        end: anchors.last().unwrap().0,
        route,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duration_and_sources() {
        let mut seen = [false; 9];
        for seed in 0..1000 {
            let p = simulate(seed, None);
            seen[p.route] = true;
            assert!((13000..30000).contains(&p.end));
            assert!(p.events.windows(2).all(|w| w[0].ds <= w[1].ds));
            assert!(p.events.last().unwrap().late);
            for e in p.events {
                for (r, k) in e.parts.into_iter().enumerate() {
                    assert!(k == 0 || k == b'0' || super::super::rules::ROLES[r].contains(&k));
                }
            }
        }
        assert!(seen.into_iter().all(|x| x))
    }
}
