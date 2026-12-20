//! Measure the simulation or audit an ordered transcript without audio.
use igmp_stage::{
    rules::{Board, Mix, Parts, ROLES, grade},
    sim::{Corpus, carousel},
};
use std::{
    collections::HashSet,
    io::{self, BufRead},
};

fn label(parts: Parts) -> String {
    parts
        .map(|k| if k == 0 { '-' } else { k as char })
        .into_iter()
        .collect()
}

fn parse_board(s: &str) -> Option<Board> {
    let mut bytes = s.as_bytes();
    let mut seen = [false; 26];
    while let Some((&key, rest)) = bytes.split_first() {
        if !ROLES.iter().any(|r| r.contains(&key)) || seen[(key - b'A') as usize] {
            return None;
        }
        seen[(key - b'A') as usize] = true;
        bytes = match rest {
            [b'1', b'0', rest @ ..] | [b'1'..=b'9', rest @ ..] => rest,
            _ => return None,
        };
    }
    (!s.is_empty()).then(|| Board::parse(s))
}

// Input is grouped, time-ordered and has no reference labels. First column
// is the ordinary assignment. Other columns are possibilities, never hits.
fn boards() -> Result<(), String> {
    let mut mix = Mix::default();
    let mut last = None;
    for (idx, row) in io::stdin().lock().lines().enumerate() {
        let row = row.map_err(|err| err.to_string())?;
        let fields: Vec<_> = row.split_whitespace().collect();
        let invalid = || {
            format!(
                "row {}: expected game ds round board round|edit early|late",
                idx + 1
            )
        };
        let [game, ds, round, board, kind, bank] = fields.as_slice() else {
            return Err(invalid());
        };
        let game = game.parse::<u32>().map_err(|_| invalid())?;
        let ds = ds.parse::<u32>().map_err(|_| invalid())?;
        let round = round.parse::<u8>().map_err(|_| invalid())?;
        let board = parse_board(board).ok_or_else(invalid)?;
        if !matches!(*kind, "round" | "edit")
            || !matches!(*bank, "early" | "late")
            || !(11..=77).contains(&round)
            || !(1..=7).contains(&(round % 10))
            || carousel(round)
            || (round < 21 && round > 14)
        {
            return Err(invalid());
        }
        if let Some((g, t, r)) = last {
            if game < g || (game == g && (ds < t || round < r)) {
                return Err(format!("row {}: out of order", idx + 1));
            }
            if game != g {
                mix = Mix::default();
            }
        }
        last = Some((game, ds, round));
        let parts = mix.update(board, round / 10);
        let show = |p| label(board.audible(p, *bank == "late"));
        let mut options = vec![show(parts)];
        if round > 21 && *kind == "round" {
            for k in mix.pairs() {
                options.push(show(mix.alternative(k, false)));
                let brief = show(mix.alternative(k, true));
                if grade(k, board.count(k)) > 0 && !options.contains(&brief) {
                    options.push(brief);
                }
            }
        }
        println!("{}", options.join(" "));
    }
    Ok(())
}

fn active(board: Board) -> u32 {
    (b'A'..=b'Z')
        .filter(|&k| grade(k, board.count(k)) > 0)
        .fold(0, |mask, k| mask | (1 << (k - b'A')))
}

fn stats(count: u64) {
    let c = Corpus::default();
    let mut paths = HashSet::new();
    let mut durations = Vec::new();
    let mut rolls = Vec::new();
    let (mut levels, mut funds, mut free, mut first_player_out) = (0u64, 0u64, 0u64, 0u64);
    let mut confirmed_endings = 0;
    let mut knockouts = std::collections::BTreeMap::<u8, u64>::new();
    let mut active_count = 0;
    let mut changes = 0;
    let mut visits = 0;
    let mut views = 0;
    let mut openings = HashSet::new();
    let mut boards = HashSet::new();
    let mut endings = HashSet::new();
    let mut continuations = 0;
    let mut comparisons = 0;
    let mut home_matches = 0;
    let mut drafts = 0;
    let mut placements = [0u64; 8];
    let mut waves = [0u64; 4];
    let mut pvp: [Vec<u32>; 7] = Default::default();
    let mut augments = Vec::new();
    let mut draft_lengths = [0u64; 4];
    let mut checkpoints = 0u64;
    let mut mid_rounds = 0u64;
    let mut mid_pairs = 0u64;
    for seed in 0..count {
        let plan = c.simulate(seed, None);
        for d in &plan.drafts {
            draft_lengths[usize::from(d.groups() - 1)] += 1;
        }
        let mut start = None;
        for event in &plan.events {
            if let Some((round, at)) = start {
                if event.round == round {
                    continue;
                }
                if matches!(round, 21 | 32 | 42) {
                    augments.push(event.ds - at);
                } else if round >= 21 && !carousel(round) && round % 10 != 7 {
                    pvp[usize::from(round / 10 - 2)].push(event.ds - at);
                }
            }
            start = Some((event.round, event.ds));
        }
        confirmed_endings += u64::from(plan.elimination_delay.is_some());
        free += u64::from(plan.free_rolls);
        placements[usize::from(plan.place) - 1] += 1;
        waves[usize::from(plan.drafts[0].wave()) - 1] += 1;
        if let Some(checkpoint) = plan.events.iter().find(|e| e.round == 41) {
            levels += u64::from(checkpoint.level);
            funds += u64::from(checkpoint.gold);
            checkpoints += 1;
        }
        if let Some(exit) = plan.events.iter().find(|e| e.late) {
            *knockouts.entry(exit.round).or_default() += 1;
        } else {
            first_player_out += 1;
        }
        openings.insert(plan.route);
        let mut path = Vec::new();
        let mut guest = None;
        let mut last_draft = None;
        let mut home_chord = 0;
        let mut mid = [None; 5];
        for e in &plan.events {
            if e.visit {
                visits += u64::from(guest.is_none());
                views += u64::from(guest != Some(e.board));
                guest = Some(e.board);
                continue;
            }
            guest = None;
            if carousel(e.round) {
                if last_draft.is_some_and(|(r, _)| r == e.round) {
                    continue;
                }
                if let Some((_, chord)) = last_draft {
                    continuations += u64::from(chord == e.parts[1]);
                    comparisons += 1;
                }
                home_matches += u64::from(home_chord == e.parts[1]);
                drafts += 1;
                last_draft = Some((e.round, e.parts[1]));
                continue;
            }
            home_chord = e.parts[1];
            if path.last() != Some(&e.board) {
                path.push(e.board);
            }
            if let Some(j) = [41, 42, 43, 45, 46].iter().position(|r| *r == e.round) {
                mid[j] = Some(active(e.board));
            }
            boards.insert(e.board);
        }
        let mid: Vec<_> = mid.into_iter().flatten().collect();
        mid_rounds += mid.len() as u64;
        mid_pairs += mid.len().saturating_sub(1) as u64;
        active_count += mid.iter().map(|b| u64::from(b.count_ones())).sum::<u64>();
        changes += mid.windows(2).filter(|w| w[0] != w[1]).count() as u64;
        endings.insert(*path.last().unwrap());
        paths.insert(path);
        durations.push(plan.end);
        rolls.push(u32::from(plan.events.last().unwrap().rolls));
    }
    let percentiles = |mut x: Vec<u32>| {
        x.sort_unstable();
        [10, 50, 90].map(|p| x[p * (x.len() - 1) / 100])
    };
    println!(
        "first_out_by_round={knockouts:?} own_first_out={first_player_out} confirmed_endings={confirmed_endings} mean_level_41={:.3} mean_gold_41={:.3} mean_free_rolls={:.4}",
        levels as f64 / checkpoints.max(1) as f64,
        funds as f64 / checkpoints.max(1) as f64,
        free as f64 / count as f64
    );
    let mean_rolls = rolls.iter().map(|&a| u64::from(a)).sum::<u64>() as f64 / count as f64;
    println!(
        "seeds={count} paths={} boards={} end_boards={} openings={} visits={visits} guest_panels={views} duration_ds={:?} rolls={:?} mean_rolls={mean_rolls:.4}",
        paths.len(),
        boards.len(),
        endings.len(),
        openings.len(),
        percentiles(durations),
        percentiles(rolls)
    );
    println!(
        "mean_active={:.5} changed={changes}/{} carousel_continued={continuations}/{comparisons} carousel_home={home_matches}/{drafts}",
        active_count as f64 / mid_rounds.max(1) as f64,
        mid_pairs
    );
    println!("placements={placements:?} first_carousel_waves={waves:?}");
    println!(
        "draft_lengths_17_23_29_35s={draft_lengths:?} augment_ds={:?}",
        percentiles(augments)
    );
    for (idx, rounds) in pvp.into_iter().enumerate().filter(|(_, r)| !r.is_empty()) {
        println!(
            "stage={} complete_pvp={} duration_ds={:?}",
            idx + 2,
            rounds.len(),
            percentiles(rounds)
        );
    }
}

// Drive the public API using a silent clock. Count wakes, never a render
// loop's callback blocks. The final transition opens another match and is
// counted as one wake of the match that just ended.
fn schedule(n: u64) {
    use igmp_protocol::{Event, Input, Settings, Soundscape};
    let mut counts = Vec::new();
    let mut changes = Vec::new();
    let mut seconds = 0.;
    let mut burst = 0;
    let mut total = 0u64;
    let mut times = Vec::new();
    let rate = 48000;
    for seed in 0..n {
        let end = u64::from(igmp_stage::sim::simulate(seed, None).playback_end()) * 100;
        let mut stage = igmp_stage::Stage::default();
        let mut title = None;
        let mut changed = 0u64;
        let mut t = 0;
        times.clear();
        let mut first = 0;
        while t < end {
            let event = if t == 0 {
                Event::Open {
                    seed,
                    settings: Settings::new(),
                    state: None,
                }
            } else {
                Event::Wake
            };
            let plan = stage.handle(Input {
                now_ms: t,
                frame: t * 48,
                rate,
                event,
            });
            // Track visible lineup changes, not the number of PCM files
            // opened for both ears, gain ramps, retries or a bridge.
            if let Some(display) = plan.display {
                if title.as_ref().is_some_and(|old| old != &display.title.en) {
                    changed += 1;
                }
                title = Some(display.title.en);
            }
            let wait = plan.wake_ms.unwrap();
            assert!(wait > 0);
            t += wait;
            times.push(t);
            while times[first] + 1000 <= t {
                first += 1;
            }
            burst = burst.max(times.len() - first);
        }
        assert_eq!(t, end);
        total += times.len() as u64;
        seconds += end as f64 / 1000.;
        counts.push(times.len());
        changes.push(changed);
    }
    changes.sort_unstable();
    let mixes = [10, 50, 90].map(|p| changes[p * (changes.len() - 1) / 100]);
    println!(
        "title_changes_p10_p50_p90={mixes:?} title_changes_per_minute={:.2}",
        changes.iter().sum::<u64>() as f64 * 60. / seconds
    );
    counts.sort_unstable();
    let distribution = [50, 90, 100].map(|p| counts[p * (counts.len() - 1) / 100]);
    println!(
        "seeds={n} wakes_p50_p90_max={distribution:?} wakes_per_minute={:.2} busiest_second={burst}",
        total as f64 * 60. / seconds
    );
}

fn main() -> Result<(), String> {
    match std::env::args().nth(1).as_deref() {
        Some("boards") => return boards(),
        Some("schedule") => schedule(
            std::env::args()
                .nth(2)
                .as_deref()
                .unwrap_or("1000")
                .parse::<u64>()
                .ok()
                .filter(|&n| n > 0)
                .ok_or("expected a non-zero seed count")?,
        ),
        Some(n) => stats(
            n.parse::<u64>()
                .ok()
                .filter(|&v| v > 0)
                .ok_or("expected a non-zero seed count")?,
        ),
        None => stats(10_000),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_malformed_or_repeated_trait_counts() {
        for row in ["", "A0", "Z1", "C2C3", "B1D", "H11", "B03", "H3!"] {
            assert!(parse_board(row).is_none(), "{row}");
        }
        assert_eq!(parse_board("H10P1"), Some(Board::parse("H10P1")));
        assert_eq!(active(Board::parse("A1C3E1H3")).count_ones(), 2);
    }
}
