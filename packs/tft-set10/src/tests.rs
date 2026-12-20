use super::*;
use crate::score::Section;
use igmp_protocol::Settings;

fn input(frame: u64, rate: u32, event: Event) -> Input {
    Input {
        now_ms: frame * 1000 / u64::from(rate),
        frame,
        rate,
        event,
    }
}
fn opening(seed: u64) -> Event {
    Event::Open {
        seed,
        settings: Settings::new(),
        state: None,
    }
}
fn board(ds: u32, round: u8, parts: Parts, late: bool) -> sim::Event {
    sim::Event {
        ds,
        round,
        parts,
        late,
        board: rules::Board::default(),
        visit: false,
        wave: u8::from(sim::carousel(round)),
        gold: 0,
        level: 1,
        rolls: 0,
    }
}
fn changes(marks: &[Mark]) -> Vec<Swap> {
    marks
        .iter()
        .filter_map(|m| {
            if let Cue::Change(s) = m.cue {
                Some(s)
            } else {
                None
            }
        })
        .collect()
}

#[test]
fn optional_opening_hands_off_at_the_same_position_once_per_match() {
    for rate in [24000, 48000] {
        let mut stage = Stage::default();
        let start = 487;
        let cut = start + 54 * u64::from(rate);
        let first = stage.handle(input(start, rate, opening(383)));
        let check = |plan: &Plan, at, pos, expected: &str| {
            let batch = plan.batches.iter().find(|b| b.at_frame == at).unwrap();
            let mut count = 0;
            for action in &batch.actions {
                if let Action::Play {
                    lane,
                    offset_frames,
                    choices,
                    ..
                } = action
                {
                    let side = ["l", "r"][count];
                    assert_eq!(*lane, format!("stem-1-{side}"));
                    assert_eq!(*offset_frames, pos);
                    assert_eq!(choices[0].asset, format!("local-{expected}-wav"));
                    assert_eq!(choices[1].asset, format!("local-{expected}-{side}"));
                    assert_eq!(choices[choices.len() - 5].asset, "local-early-0-1-wav");
                    assert_eq!(choices.last().unwrap().asset, "demo-early-0-1");
                    count += 1;
                }
            }
            assert_eq!(count, 2);
        };
        check(&first, start, 0, "opening");
        let end = stage.handle(input(cut, rate, Event::Wake));
        check(&end, cut, cut - start, "early-0-1");
        assert_eq!(end.batches.len(), 1);
        assert!(
            stage
                .handle(input(cut, rate, Event::Wake))
                .batches
                .is_empty()
        );
        for offset in [0, 32, 55] {
            let frame = start + (60 + offset) * u64::from(rate);
            if offset == 0 {
                check(
                    &stage.handle(input(frame, rate, Event::Next)),
                    frame,
                    0,
                    "opening",
                );
            } else {
                let rejected =
                    stage.handle(input(frame, rate, Event::Unavailable { lanes: vec![] }));
                let wake = frame + rejected.wake_ms.unwrap() * u64::from(rate) / 1000;
                let retry = stage.handle(input(wake, rate, Event::Wake));
                let at = retry.batches.last().unwrap().at_frame;
                check(
                    &retry,
                    at,
                    at - stage.start,
                    if offset < 54 { "opening" } else { "early-0-1" },
                );
            }
        }
    }
}

#[test]
fn every_observed_opening_gives_the_piano_time_to_rejoin() {
    let corpus = sim::Corpus::default();
    for seed in 0..512 {
        let p = corpus.simulate(seed, None);
        assert!(
            p.events
                .iter()
                .take_while(|e| e.ds < 550)
                .all(|e| e.parts == INTRO)
        );
        assert_eq!(
            score::compile(&p.events, p.end, 24000)
                .iter()
                .filter(|m| matches!(m.cue, Cue::ResumePiano))
                .count(),
            1
        );
    }
}

#[test]
fn all_short_cues_use_one_stereo_batch_with_a_nonblocking_fallback() {
    for (name, fallback) in [
        ("bridge-in", Bridge::Enter.asset()),
        ("bridge-back", Bridge::Return.asset()),
        ("bridge-tempo", Bridge::Tempo.asset()),
        ("elimination", "no-cue"),
    ] {
        let mut p = Plan::default();
        shot(&mut p, 1103, name, fallback);
        assert_eq!(p.batches.len(), 1);
        assert_eq!(p.batches[0].at_frame, 1103);
        assert_eq!(p.batches[0].actions.len(), 2);
        for (side, action) in p.batches[0].actions.iter().enumerate() {
            let Action::Play {
                lane,
                balance,
                mode,
                choices,
                offset_frames,
                ..
            } = action
            else {
                panic!()
            };
            assert_eq!(lane, "bridge");
            assert_eq!(*mode, Mode::Shot);
            assert_eq!(*offset_frames, 0);
            assert_eq!((balance[side], balance[1 - side]), (1., 0.));
            let ears = ["l", "r"];
            assert_eq!(choices[0].asset, format!("local-{name}-wav"));
            assert_eq!(choices[1].asset, format!("local-{name}-{}", ears[side]));
            assert_eq!(choices[2].asset, format!("local-{name}-{}", ears[1 - side]));
            assert_eq!(choices[3].asset, format!("local-{name}"));
            assert_eq!(choices[4].asset, fallback);
        }
    }
}

#[test]
fn only_a_confirmed_loss_ducks_the_mix_and_keeps_the_clock_running() {
    let corpus = sim::Corpus::default();
    let mut found = [false; 2];
    for seed in 0..128 {
        let game = corpus.simulate(seed, None);
        let mut s = Stage::default();
        let start = 487;
        visit(&mut s, start, opening(seed));
        while s.upcoming.is_some() {
            s.advance(48000);
        }
        let mark = s.marks.iter().find(|m| matches!(m.cue, Cue::Eliminated));
        let end = start + u64::from(game.end) * 4800;
        let Some(delay) = game.elimination_delay else {
            assert!(mark.is_none());
            assert_eq!(s.end, end + 8 * 48000);
            found[0] = true;
            continue;
        };
        let at = end + u64::from(delay) * 4800;
        assert_eq!(start + mark.unwrap().at, at);
        assert_eq!(s.end, at + 8 * 48000);
        while s.start + s.marks[s.cursor].at < at {
            let frame = s.start + s.marks[s.cursor].at;
            visit(&mut s, frame, Event::Wake);
        }
        let mix = visit(&mut s, at, Event::Wake);
        assert_eq!(mix.batches.len(), 1);
        let mut shots = 0;
        let mut loops = 0;
        for a in &mix.batches[0].actions {
            let Action::Play {
                mode,
                offset_frames,
                choices,
                balance,
                motion,
                ..
            } = a
            else {
                panic!()
            };
            if *mode == Mode::Shot {
                assert!(choices[0].asset.starts_with("local-elimination-"));
                shots += 1;
            } else {
                assert_eq!(*offset_frames, s.clock.position(at - start, 48000));
                assert_eq!(motion.len(), 121);
                assert_eq!(motion[30], balance.map(|v| v * 0.10));
                assert_eq!(motion.last().unwrap(), balance);
                loops += 1;
            }
        }
        assert_eq!(shots, 2);
        assert!(loops >= 2);
        visit(&mut s, at + 2400, Event::Unavailable { lanes: vec![] });
        let retry = visit(&mut s, at + 100800, Event::Wake);
        assert!(
            retry
                .batches
                .iter()
                .flat_map(|b| &b.actions)
                .all(|a| !matches!(
                    a,
                    Action::Play {
                        mode: Mode::Shot,
                        ..
                    }
                ))
        );
        let next = visit(&mut s, at + 110400, Event::Next);
        assert!(s.eliminated_at.is_none());
        assert!(
            next.batches[0]
                .actions
                .iter()
                .any(|a| matches!(a, Action::Cancel { lane } if lane == "bridge"))
        );
        found[1] = true;
    }
    assert_eq!(found, [true; 2]);
}

#[test]
fn integer_sample_clock_is_idempotent_over_hours() {
    for rate in [24000, 48000] {
        for (section, bpm) in [
            (Section::Early, 140),
            (Section::Late, 180),
            (Section::Draft, 180),
        ] {
            let clock = Clock {
                start: 791,
                section,
            };
            let unit = 24_000u64 * 60;
            let stride = u64::from(rate) / 24_000;
            for beat in 1..=8 * 60 * bpm {
                let expected = clock.start + (beat * unit).div_ceil(bpm) * stride;
                assert_eq!(clock.beat(expected - 1, rate), expected);
                assert_eq!(clock.beat(expected, rate), expected);
                assert!(clock.beat(expected + 1, rate) > expected);
            }
        }
    }
}

#[test]
fn only_changes_that_reach_the_start_of_a_fade_are_audible() {
    let rows = [
        board(0, 11, INTRO, false),
        board(100, 21, *b"JDD", false),
        board(150, 21, *b"JAA", false),
        board(154, 21, *b"JDD", false),
        board(200, 22, *b"JBB", false),
        board(211, 22, *b"JDD", false),
    ];
    let swaps = changes(&score::compile(&rows, 300, 48000));
    let keys = |role| {
        swaps
            .iter()
            .filter(|s| s.role == role)
            .map(|s| s.key)
            .collect::<Vec<_>>()
    };
    assert_eq!(keys(0), b"J");
    assert_eq!(keys(1), b"DBD");
    assert_eq!(keys(2), b"DBD");
    for role in [1, 2] {
        let seq: Vec<_> = swaps.iter().filter(|s| s.role == role).collect();
        assert!(seq.windows(2).all(|w| w[0].slot != w[1].slot));
    }
}

#[test]
fn next_beat_accounts_for_attack_and_release_without_losing_phase() {
    for rate in [24000, 48000] {
        let r = u64::from(rate);
        let events = [board(0, 11, INTRO, false), board(100, 21, *b"JDD", false)];
        let swaps = changes(&score::compile(&events, 120, rate));
        let role = |k| swaps.iter().find(|s| s.role == k).unwrap();
        let lead = role(0);
        assert_eq!(lead.start, lead.sync);
        assert_eq!(lead.fade, rate / 2);
        assert_eq!(lead.sync, (25 * 60 * r).div_ceil(140));
        for s in [role(1), role(2)] {
            assert_eq!(s.fade, rate);
            assert_eq!(s.sync, (26 * 60 * r).div_ceil(140));
            assert_eq!(s.start + r / 2, s.sync);
            assert_eq!(s.clock.position(s.start, rate) + r / 2, s.sync);
        }
        let late = changes(&score::compile(
            &[
                board(0, 11, INTRO, false),
                board(100, 42, *b"KKK", true),
                board(150, 43, *b"PPP", true),
            ],
            220,
            rate,
        ));
        assert_eq!(late.len(), 3);
        assert!(
            late.iter()
                .all(|s| s.sync == late[0].sync && s.start + r / 2 == s.sync && s.fade == rate)
        );
    }
}

#[test]
fn carousel_has_a_marker_and_return_resets_the_downbeat_even_for_equal_parts() {
    for rate in [24000, 48000] {
        let r = u64::from(rate);
        let events = [
            board(0, 11, INTRO, false),
            board(100, 21, *b"JDD", false),
            board(3520, 24, *b"JDD", false),
            board(3870, 25, *b"JDD", false),
            board(8050, 34, *b"UPP", false),
            board(8400, 35, *b"JDD", true),
        ];
        let marks = score::compile(&events, 9000, rate);
        let transitions: Vec<_> = marks
            .iter()
            .filter_map(|m| match m.cue {
                Cue::Cross { clock, bridge, .. } => Some((m.at, clock, bridge)),
                _ => None,
            })
            .collect();
        assert_eq!(transitions.len(), 4);
        for (j, (cut, clock, bridge)) in transitions.iter().copied().enumerate() {
            assert_eq!(clock.start - cut, bridge.samples() * r / 24000);
            if j % 2 == 0 {
                assert_eq!(bridge, Bridge::Enter);
                assert_eq!(clock.position(clock.start, rate), 398 * r / 3);
                assert_eq!(clock.section, Section::Draft);
            } else {
                assert_eq!(bridge, Bridge::Return);
                assert_eq!(clock.position(clock.start, rate), 0);
                assert_eq!(
                    clock.section,
                    if j == 1 {
                        Section::Early
                    } else {
                        Section::Late
                    }
                );
                assert_eq!(transitions[j - 1].1.beat(cut, rate), cut);
            }
        }
    }
}

fn visit(stage: &mut Stage, frame: u64, event: Event) -> Plan {
    stage.handle(input(frame, 48000, event))
}

#[test]
fn unavailable_batch_rejoins_at_one_offset_with_no_premature_stop() {
    let mut s = Stage::default();
    visit(&mut s, 0, opening(3));
    s.upcoming = None;
    s.marks = score::compile(
        &[board(0, 11, INTRO, false), board(100, 21, *b"JDD", false)],
        400,
        48000,
    );
    let mut frame = 480000;
    let sent = loop {
        let p = visit(&mut s, frame, Event::Wake);
        if !p.batches.is_empty() {
            break p;
        }
        frame += 48 * p.wake_ms.unwrap();
    };
    assert!(sent.batches.iter().any(|b| b.at_frame >= frame));
    let reject = visit(
        &mut s,
        frame,
        Event::Unavailable {
            lanes: vec!["stem-0-b-l".into()],
        },
    );
    assert!(reject.batches.is_empty() && reject.display.is_none());
    frame += 48 * reject.wake_ms.unwrap();
    let retry = visit(&mut s, frame, Event::Wake);
    let mut resumed = 0;
    let sync = Clock::default().beat(frame, 48000);
    for b in retry.batches {
        for a in b.actions {
            match a {
                Action::Cancel { .. } => assert_eq!(b.at_frame, frame),
                Action::Stop { .. } => assert_eq!(b.at_frame, sync),
                Action::Play {
                    offset_frames,
                    choices,
                    ..
                } => {
                    assert_eq!((b.at_frame, offset_frames), (sync, sync));
                    assert!(choices[0].asset.starts_with("local-"));
                    assert!(choices.last().unwrap().asset.starts_with("demo-"));
                    resumed += 1;
                }
            }
        }
    }
    assert_eq!(resumed, 6);
    assert_eq!(retry.display.unwrap().title.en, "Jazz / Disco / Disco");
}

#[test]
fn next_match_cancels_every_queued_lane_including_the_bridge() {
    let mut s = Stage::default();
    visit(&mut s, 0, opening(3));
    let previous = s.previous;
    let cut = s
        .marks
        .iter()
        .find(|m| matches!(m.cue, Cue::Cross { .. }))
        .unwrap()
        .at;
    let mut frame = 0;
    while frame < cut - 48 {
        let p = visit(&mut s, frame, Event::Wake);
        frame += 48 * p.wake_ms.unwrap();
    }
    let bridge = visit(&mut s, frame, Event::Wake);
    assert!(bridge.batches.len() >= 2);
    let pending = bridge.batches.last().unwrap().at_frame;
    assert!(pending > frame + 4800);
    let before = s.cursor;
    assert_eq!(visit(&mut s, frame, Event::Checkpoint), Plan::default());
    assert_eq!(before, s.cursor);
    frame += 4800;
    let next = visit(&mut s, frame, Event::Next);
    assert_ne!(s.previous, previous);
    assert_eq!(next.batches.len(), 1);
    assert_eq!(next.batches[0].at_frame, frame);
    let mut cancelled = vec![];
    let mut played = vec![];
    for a in &next.batches[0].actions {
        match a {
            Action::Cancel { lane } => cancelled.push(lane.clone()),
            Action::Play {
                offset_frames,
                choices,
                ..
            } => {
                assert_eq!(*offset_frames, 0);
                played.push(choices.last().unwrap().asset.as_str());
            }
            _ => {}
        }
    }
    assert!(cancelled.contains(&"bridge".into()));
    assert_eq!(cancelled.len(), 13);
    assert_eq!(played, ["demo-early-0-1"; 2]);
    assert_eq!(next.display.unwrap().title.zh, "序曲");
}

#[test]
fn a_visit_during_a_bridge_updates_the_incoming_ensemble_and_status() {
    let mut scout = board(107, 41, *b"JCC", true);
    scout.visit = true;
    let notes = [
        board(0, 41, INTRO, false),
        board(100, 41, *b"JDD", true),
        scout,
        board(130, 41, *b"JDD", true),
    ];
    let marks = score::compile(&notes, 200, 24000);
    let next = marks
        .iter()
        .find_map(|m| match m.cue {
            Cue::Cross { parts, clock, .. } => Some((parts, clock.start)),
            _ => None,
        })
        .unwrap();
    assert_eq!(next.0, *b"JCC");
    assert!(
        marks
            .iter()
            .any(|m| m.at == next.1 && matches!(m.cue,Cue::Arrive(p,41,true) if p==*b"JCC"))
    );
    assert!(changes(&marks).iter().all(|s| s.start > 130 * 2400));
    assert!(
        marks
            .iter()
            .any(|m| matches!(m.cue, Cue::Round(41, false)) && m.at == 130 * 2400)
    );
}

#[test]
fn no_polling_and_no_lane_starts_in_the_past_even_at_an_odd_open_frame() {
    for seed in 0..72 {
        for rate in [24000, 48000] {
            let mut stage = Stage::default();
            let mut frame = 487;
            let mut plan = stage.handle(input(frame, rate, opening(seed)));
            let end =
                frame + u64::from(sim::simulate(seed, None).playback_end()) * u64::from(rate) / 10;
            let mut times = Vec::new();
            while frame < end {
                assert!(
                    plan.batches
                        .windows(2)
                        .all(|w| w[0].at_frame < w[1].at_frame)
                );
                for b in &plan.batches {
                    assert!(b.at_frame >= frame && b.at_frame < end);
                    assert!(!b.actions.is_empty());
                }
                let wait = plan.wake_ms.unwrap();
                assert!((1..=86400000).contains(&wait));
                // Wake only for an actual cue or the match boundary. New
                // scouting paths can contain many more changes than a quiet
                // game, so check latency and rate rather than a fixed count.
                let due = stage
                    .marks
                    .get(stage.cursor)
                    .map_or(end, |m| stage.start + m.at);
                frame += wait * u64::from(rate) / 1000;
                assert!(frame <= due && due - frame < u64::from(rate) / 1000);
                times.push(frame);
                assert!(times.len() <= stage.marks.len() + 1);
                let n = times.len();
                if n > 20 {
                    assert!(frame - times[n - 21] >= u64::from(rate));
                }
                let cursor = stage.cursor;
                plan = stage.handle(input(frame, rate, Event::Wake));
                assert!(frame == end || stage.cursor > cursor);
            }
            assert_eq!(frame, end);
            assert_eq!(plan.display.unwrap().title.en, "Intro");
        }
    }
}

#[test]
fn level_changes_reuse_the_same_phase_and_wait_for_an_in_progress_swap() {
    let mut stage = Stage::default();
    visit(&mut stage, 0, opening(2));
    stage.upcoming = None;
    let events = [
        board(0, 11, INTRO, false),
        board(500, 22, *b"JDD", false),
        board(810, 22, *b"JBB", false), // crossfade spans the nominal 32 s change
        board(1120, 23, *b"JBB", false),
    ];
    stage.marks = score::compile(&events, 1300, 48000);
    let levels: Vec<_> = stage
        .marks
        .iter()
        .filter_map(|m| match m.cue {
            Cue::Level(x) => Some((m.at, x)),
            _ => None,
        })
        .collect();
    let last_swap = changes(&stage.marks)
        .into_iter()
        .map(|s| s.sync + u64::from(s.fade))
        .max()
        .unwrap();
    assert_eq!(levels, [(last_swap, 0.76736), (117 * 48000, 1.)]);
    for (at, gain) in levels {
        let mut frame = stage.marks[stage.cursor].at;
        while frame < at {
            visit(&mut stage, frame, Event::Wake);
            frame = stage.marks[stage.cursor].at;
        }
        let plan = visit(&mut stage, frame, Event::Wake);
        assert!(plan.display.is_none());
        assert_eq!(plan.batches.len(), 1);
        let batch = &plan.batches[0];
        assert_eq!(batch.at_frame, at);
        assert_eq!(batch.actions.len(), 6);
        for action in &batch.actions {
            let Action::Play {
                choices,
                offset_frames,
                fade_frames,
                ..
            } = action
            else {
                panic!()
            };
            assert_eq!(*offset_frames, at);
            assert_eq!(*fade_frames, 48000);
            assert_eq!(choices.last().unwrap().gain, 0.32 * gain);
        }
    }
}

#[test]
fn phase_ramps_do_not_collide_with_an_edit_a_bridge_or_the_next_match() {
    let corpus = sim::Corpus::default();
    for seed in 0..512 {
        let p = corpus.simulate(seed, None);
        let marks = score::compile(&p.events, p.end, 24000);
        let mut busy = 0;
        let mut level_end = 0;
        for m in marks {
            match m.cue {
                Cue::Level(gain) => {
                    assert!((0.7..=1.).contains(&gain));
                    assert!(m.at >= busy.max(level_end));
                    level_end = m.at + 24000;
                }
                Cue::Change(s) => {
                    assert!(m.at >= level_end);
                    busy = busy.max(s.sync + u64::from(s.fade));
                }
                Cue::Cross { clock, .. } => {
                    assert!(m.at >= level_end);
                    busy = busy.max(clock.start + 480);
                }
                _ => {}
            }
        }
        assert!(level_end <= u64::from(p.end) * 2400);
    }
}

#[test]
fn both_render_rates_share_every_source_sample_boundary() {
    let corpus = sim::Corpus::default();
    for seed in 0..128 {
        let p = corpus.simulate(seed, None);
        let low = score::compile(&p.events, p.end, 24000);
        let high = score::compile(&p.events, p.end, 48000);
        assert_eq!(low.len(), high.len());
        for (a, b) in low.iter().zip(high.iter()) {
            assert_eq!(2 * a.at, b.at, "seed {seed}, {:?} vs {:?}", a.cue, b.cue);
            match (a.cue, b.cue) {
                (Cue::Change(x), Cue::Change(y)) => {
                    assert_eq!(2 * x.start, y.start);
                    assert_eq!(2 * x.sync, y.sync);
                    assert_eq!(
                        2 * x.clock.position(x.start, 24000),
                        y.clock.position(y.start, 48000)
                    );
                }
                (Cue::Cross { clock: x, .. }, Cue::Cross { clock: y, .. }) => {
                    assert_eq!(2 * x.start, y.start)
                }
                (x, y) => assert_eq!(std::mem::discriminant(&x), std::mem::discriminant(&y)),
            }
        }
    }
}
#[test]
fn repeated_next_at_the_paused_frame_keeps_only_one_intro() {
    let mut stage = Stage::default();
    visit(&mut stage, 0, opening(7));
    let first = visit(&mut stage, 9801, Event::Next);
    assert_eq!(first.batches.len(), 1);
    let seed = stage.seed;
    for _ in 0..50 {
        let next = visit(&mut stage, 9801, Event::Next);
        assert!(next.batches.is_empty());
        assert_eq!(next.display.unwrap().title.en, "Intro");
    }
    assert_eq!(stage.seed, seed + 50);
    assert_eq!(stage.start, 9801);
    assert_eq!(stage.target, INTRO);
}

#[test]
fn carousel_carries_its_parts_into_the_first_downbeat_then_hands_off_on_beats() {
    for rate in [24000, 48000] {
        let r = u64::from(rate);
        for late in [false, true] {
            let rows = [
                board(0, 23, INTRO, false),
                board(100, 24, *b"JAA", false),
                board(450, 25, *b"KDD", late),
            ];
            let marks = score::compile(&rows, 550, rate);
            let (parts, clock) = marks
                .iter()
                .find_map(|m| match m.cue {
                    Cue::Cross {
                        bridge: Bridge::Return,
                        parts,
                        clock,
                    } => Some((parts, clock)),
                    _ => None,
                })
                .unwrap();
            assert_eq!(parts, *b"JAA");
            assert!(marks.iter().any(|m| m.at == clock.start
                && matches!(m.cue, Cue::Arrive(keys, 25, false) if keys == *b"JAA")));
            let switches = changes(&marks);
            assert_eq!(switches.len(), 3);
            for s in switches {
                assert_eq!(s.key, b"KDD"[s.role]);
                assert_eq!(s.clock, clock);
                assert!(s.start >= clock.start);
                let beats = if late {
                    3
                } else if s.role == 0 {
                    1
                } else {
                    2
                };
                let frames = if late {
                    beats * r / 3
                } else {
                    (beats * 72_000u64).div_ceil(7) * (r / 24_000)
                };
                assert_eq!(s.sync - clock.start, frames);
            }
        }
    }
}

#[test]
fn carousel_warnings_land_on_the_draft_beat_only_for_waiting_pairs() {
    for rate in [24_000, 48_000] {
        let r = u64::from(rate);
        for wave in 1..=4 {
            for start in 200..260 {
                let mut draft = board(start, 44, *b"JAA", false);
                draft.wave = wave;
                let mut loss = draft;
                loss.late = true;
                loss.ds += 129;
                let rows = [
                    board(0, 43, INTRO, false),
                    draft,
                    loss,
                    board(start + 350, 45, *b"KDD", true),
                ];
                let marks = score::compile(&rows, start + 600, rate);
                let (enter, clock) = marks
                    .iter()
                    .find_map(|m| match m.cue {
                        Cue::Cross {
                            clock,
                            bridge: Bridge::Enter,
                            ..
                        } => Some((m.at, clock)),
                        _ => None,
                    })
                    .unwrap();
                let cues = |cue: fn(Cue) -> bool| {
                    marks
                        .iter()
                        .filter(move |m| cue(m.cue))
                        .map(|m| m.at)
                        .collect::<Vec<_>>()
                };
                let shots = cues(|c| matches!(c, Cue::NextUp));
                let picks = cues(|c| matches!(c, Cue::Pick));
                assert_eq!(
                    picks,
                    [u64::from(start) * r / 10 + u64::from(wave) * 6 * r + r / 8]
                );
                assert_eq!(shots.len(), usize::from(wave > 1));
                if let Some(&at) = shots.first() {
                    assert_eq!(clock.beat(at, rate), at);
                    let base = enter
                        + Bridge::Enter.samples() * r / 24000
                        + (6 * u64::from(wave - 1) + 1) * r;
                    assert!(at == base || at == base + r / 3);
                    assert!((3 * r..=7 * r / 2).contains(&(picks[0] - at)));
                }
                assert!(
                    cues(|c| matches!(
                        c,
                        Cue::Cross {
                            bridge: Bridge::Tempo,
                            ..
                        }
                    ))
                    .is_empty()
                );
            }
        }
    }
}

#[test]
fn waiting_and_release_preserve_the_band_on_new_and_legacy_hosts() {
    for rate in [24_000, 48_000] {
        for filter in [false, true] {
            let mut stage = Stage::default();
            let mut open = opening(383);
            if let Event::Open { settings, .. } = &mut open
                && filter
            {
                settings.insert("@low-pass-1".into(), "1".into());
            }
            let start = 487;
            stage.handle(input(start, rate, open));
            let mut draft = board(100, 24, *b"JAA", false);
            draft.wave = 3;
            let rows = [
                board(0, 23, INTRO, false),
                draft,
                board(450, 25, *b"KDD", false),
            ];
            stage.upcoming = None;
            stage.marks = score::compile(&rows, 700, rate);
            let mut clock = Clock::default();
            let mut phases = Vec::new();
            while let Some(&mark) = stage.marks.get(stage.cursor) {
                let frame = start + mark.at;
                let plan = stage.handle(input(frame, rate, Event::Wake));
                let label = plan.display.as_ref().map(|d| d.detail.zh.as_str());
                let plays = plan
                    .batches
                    .iter()
                    .flat_map(|b| {
                        b.actions.iter().filter_map(|a| match a {
                            Action::Play {
                                choices,
                                mode,
                                offset_frames,
                                ..
                            } => Some((b.at_frame, choices, mode, *offset_frames)),
                            _ => None,
                        })
                    })
                    .collect::<Vec<_>>();
                match mark.cue {
                    Cue::Round(24, _) => {
                        clock = stage.clock;
                        phases.push("wait");
                        assert_eq!(label, Some("S10 2-4 · 选秀 · 等待"));
                        assert_eq!(plays.len(), 8);
                        for (_, files, mode, _) in &plays {
                            let looped = **mode == Mode::Loop;
                            let hz = (looped && filter).then_some(3000);
                            assert!(files.iter().all(|f| f.low_pass_hz == hz));
                            if looped {
                                assert!((files[0].gain - 0.158_865_65).abs() < 1e-6);
                            }
                        }
                    }
                    Cue::NextUp => {
                        phases.push("warn");
                        assert_eq!(label, Some("S10 2-4 · 选秀 · 即将轮到你"));
                        assert_eq!(stage.clock, clock);
                        assert_eq!(plays.len(), 2);
                        assert!(
                            plays
                                .iter()
                                .all(|(_, files, mode, offset)| **mode == Mode::Shot
                                    && *offset == 0
                                    && files[0].asset == "local-bridge-tempo-wav"
                                    && files.iter().all(|f| f.low_pass_hz.is_none()))
                        );
                        stage.handle(input(frame, rate, Event::Unavailable { lanes: vec![] }));
                        let restored =
                            stage.handle(input(frame + 2 * u64::from(rate), rate, Event::Wake));
                        let mut count = 0;
                        for a in restored.batches.iter().flat_map(|b| &b.actions) {
                            if let Action::Play { mode, choices, .. } = a {
                                assert_eq!(*mode, Mode::Loop);
                                assert_eq!(choices[0].low_pass_hz, filter.then_some(3000));
                                count += 1;
                            }
                        }
                        assert_eq!(count, 6);
                    }
                    Cue::Pick => {
                        phases.push("pick");
                        assert_eq!(label, Some("S10 2-4 · 选秀 · 轮到你"));
                        assert_eq!(stage.target, *b"JAA");
                        assert_eq!(stage.clock, clock);
                        assert_eq!(plays.len(), 6);
                        for (at, files, mode, offset) in plays {
                            assert_eq!(*mode, Mode::Loop);
                            assert_eq!(offset, clock.position(at - start, rate));
                            assert_eq!(files[0].gain, 0.20);
                            assert!(files.iter().all(|f| f.low_pass_hz.is_none()));
                        }
                    }
                    Cue::Cross {
                        bridge: Bridge::Return,
                        ..
                    } => {
                        phases.push("return");
                        assert_eq!(label, Some("S10 2-4 · 选秀 · 回场"));
                        assert!(stage.carousel.is_none());
                        assert!(
                            plays.iter().all(|(_, files, _, _)| files
                                .iter()
                                .all(|f| f.low_pass_hz.is_none()))
                        );
                    }
                    _ => {}
                }
            }
            assert_eq!(phases, ["wait", "warn", "pick", "return"]);
            assert_eq!(stage.display().detail.zh, "S10 2-5 · 备战中");
        }
    }
}

#[test]
fn changing_tempo_during_a_carousel_does_not_interrupt_the_carousel() {
    let rows = [
        board(0, 43, INTRO, false),
        board(200, 44, *b"KBB", false),
        board(329, 44, *b"KBB", true),
        board(551, 45, *b"KBB", true),
    ];
    let marks = score::compile(&rows, 650, 48000);
    let crosses: Vec<_> = marks
        .iter()
        .filter_map(|m| match m.cue {
            Cue::Cross { bridge, clock, .. } => Some((bridge, clock.section)),
            _ => None,
        })
        .collect();
    assert_eq!(
        crosses,
        [
            (Bridge::Enter, Section::Draft),
            (Bridge::Return, Section::Late)
        ]
    );
    assert!(changes(&marks).is_empty());
}

#[test]
fn knockout_respects_the_observed_input_delay_and_does_not_wait_for_a_bar() {
    for rate in [24_000, 48_000] {
        let rows = [
            board(0, 43, INTRO, false),
            board(554, 43, *b"PBB", true),
            board(631, 44, *b"UDD", true),
            board(982, 45, *b"PBB", true),
        ];
        let marks = score::compile(&rows, 1070, rate);
        let (at, arrival) = marks
            .iter()
            .find_map(|m| match m.cue {
                Cue::Cross {
                    bridge: Bridge::Tempo,
                    clock,
                    ..
                } => Some((m.at, clock.start)),
                _ => None,
            })
            .unwrap();
        assert_eq!(at, 556 * u64::from(rate) / 10);
        assert_eq!(
            arrival - at,
            Bridge::Tempo.samples() * u64::from(rate) / 24_000
        );
        assert!(marks.iter().any(|m| m.at > arrival
            && matches!(
                m.cue,
                Cue::Cross {
                    bridge: Bridge::Enter,
                    ..
                }
            )));
    }
}

#[test]
fn bridge_envelopes_are_monotone_rate_independent_and_centered() {
    for bridge in Bridge::ALL {
        let (n, curve) = bridge.release(24000);
        assert_eq!(bridge.release(48000), (2 * n, curve));
        assert!(curve.windows(2).all(|p| p[0] >= p[1]));
        if let Some(first) = curve.first() {
            assert_eq!((*first, *curve.last().unwrap()), (1., 0.));
        }
        for offset in [0, 1733, 12_000, 24_000, 36_000] {
            let samples = bridge.pickup(offset, 24000);
            assert_eq!(samples, bridge.pickup(offset * 2, 48000));
            assert!(samples.windows(2).all(|p| p[0][0] <= p[1][0]));
            assert!(
                samples
                    .iter()
                    .all(|v| v[0] == v[1] && (0.5..=1.).contains(&v[0]))
            );
            if let Some(last) = samples.last() {
                assert_eq!(*last, [1., 1.]);
            }
        }
        assert!(bridge.pickup(36_000, 24_000).is_empty());
    }
}

#[test]
fn stereo_stems_share_a_playhead_and_keep_their_pan_during_pickups() {
    let mut s = Stage::default();
    visit(&mut s, 0, opening(1));
    for bridge in Bridge::ALL {
        s.pickup = Some(bridge);
        for at in [0, 5042, 48000 * 2] {
            let pair = s.stem(1, b'D', at, 48000, 24000);
            let mut sum = Vec::new();
            for (side, action) in pair.iter().enumerate() {
                let Action::Play {
                    lane,
                    choices,
                    balance,
                    motion,
                    offset_frames,
                    fade_frames,
                    mode,
                    ..
                } = action
                else {
                    panic!()
                };
                let order = if side == 0 { ["l", "r"] } else { ["r", "l"] };
                assert!(lane.ends_with(order[0]));
                assert_eq!(choices[0].asset, "local-early-D-1-wav");
                assert_eq!(choices[1].asset, format!("local-early-D-1-{}", order[0]));
                assert_eq!(choices[2].asset, format!("local-early-D-1-{}", order[1]));
                assert_eq!(choices[3].asset, "local-early-D-1");
                assert_eq!(choices[4].asset, "demo-early-D-1");
                assert_eq!((*offset_frames, *fade_frames), (at, 24000));
                assert_eq!(*mode, Mode::Loop);
                assert_eq!(balance[side], 1.);
                assert_eq!(balance[1 - side], 0.);
                assert!(motion.iter().all(|v| v[1 - side] == 0.));
                let gains: Vec<_> = motion.iter().map(|v| v[side]).collect();
                if side == 0 {
                    sum = gains;
                } else {
                    assert_eq!(gains, sum);
                }
            }
            assert_eq!(sum.is_empty(), at >= 96000);
        }
    }
}

#[test]
fn results_survive_retries_and_breathe_before_the_next_opening() {
    for rate in [24000, 48000] {
        let r = u64::from(rate);
        let mut seen = [false; 2];
        for seed in 0..64 {
            let game = sim::simulate(seed, None);
            let won = game.place == 1;
            if seen[won as usize] {
                continue;
            }
            let mut stage = Stage::default();
            let start = 529;
            let last = start + r * u64::from(game.playback_end()) / 10;
            let mut at = start;
            let mut result = false;
            let mut draft = 0;
            let mut stages = [false; 3];
            let mut previous = String::new();
            while at <= last - 4 * r {
                let event = if at == start {
                    opening(seed)
                } else {
                    Event::Wake
                };
                let plan = stage.handle(input(at, rate, event));
                if let Some(display) = &plan.display {
                    let s = &display.detail.zh;
                    if at == start {
                        assert!(s.contains("传送门投票"));
                    }
                    if s.contains("即将轮到你") {
                        assert!(previous.contains("等待"));
                    }
                    if s.contains("轮到你") && !s.contains("即将") {
                        let d = game.drafts[draft];
                        assert!(s.contains(&format!("选秀 {}/{}", d.wave(), d.groups())));
                        assert_eq!(previous.contains("即将"), d.wave() > 1);
                        draft += 1;
                    }
                    previous = s.clone();
                    for (i, key) in ["强化符文", "备战中", "战斗中"].iter().enumerate() {
                        stages[i] |= s.contains(key);
                    }
                    if s.contains("名") {
                        assert_eq!(at, start + u64::from(game.end) * r / 10);
                        assert!(s.contains(&format!("第 {} 名", game.place)));
                        assert_eq!(s.contains("胜利"), won);
                        result = true;
                    }
                }
                if stage.fading {
                    assert_eq!(at, last - 4 * r);
                    let stops = &plan.batches[0].actions;
                    assert_eq!(stops.len(), 12);
                    for action in stops {
                        let Action::Stop {
                            lane,
                            fade_frames,
                            curve,
                        } = action
                        else {
                            panic!()
                        };
                        assert_ne!(lane, "bridge");
                        assert_eq!(at + u64::from(*fade_frames), last - 3 * r / 4);
                        assert_eq!((curve[0], *curve.last().unwrap()), (1., 0.));
                        assert!(curve.windows(2).all(|w| w[0] >= w[1]));
                    }
                }
                at += plan.wake_ms.unwrap() * r / 1000;
            }
            assert!(stage.fading && result && stages.into_iter().all(|v| v));
            assert_eq!(draft, game.drafts.len());
            assert_eq!(at, last);
            stage.handle(input(
                last - 3 * r,
                rate,
                Event::Unavailable { lanes: vec![] },
            ));
            let resumed = stage.handle(input(last - r, rate, Event::Wake));
            assert!(resumed.batches.is_empty());
            let next = stage.handle(input(last, rate, Event::Wake));
            assert!(next.display.unwrap().detail.zh.contains("传送门投票"));
            assert!(!stage.fading);
            let mut count = 0;
            for a in &next.batches[0].actions {
                if let Action::Play {
                    fade_frames,
                    mode,
                    offset_frames,
                    ..
                } = a
                {
                    assert_eq!(
                        (*fade_frames, *offset_frames, *mode),
                        (rate * 3 / 4, 0, Mode::Loop)
                    );
                    count += 1;
                }
            }
            assert_eq!(count, 2);
            seen[won as usize] = true;
        }
        assert!(seen[0] && seen[1]);
    }
}

#[test]
fn entire_match_schedules_both_ears_in_the_same_batch() {
    for seed in 0..64 {
        let mut s = Stage::default();
        let mut frame = 0;
        loop {
            let event = if frame == 0 {
                opening(seed)
            } else {
                Event::Wake
            };
            let next = visit(&mut s, frame, event);
            for batch in next.batches {
                let mut left = vec![];
                let mut right = vec![];
                for a in batch.actions {
                    let (lane, shape) = match a {
                        Action::Play {
                            lane,
                            offset_frames,
                            fade_frames,
                            ..
                        } => (lane, (1, offset_frames, fade_frames)),
                        Action::Stop {
                            lane, fade_frames, ..
                        } => (lane, (2, 0, fade_frames)),
                        Action::Cancel { lane } => (lane, (3, 0, 0)),
                    };
                    if lane == "bridge" {
                        continue;
                    }
                    let (base, side) = lane.rsplit_once('-').unwrap();
                    let out = match side {
                        "l" => &mut left,
                        "r" => &mut right,
                        _ => panic!(),
                    };
                    out.push((base.to_string(), shape));
                }
                assert_eq!(left, right);
            }
            frame += next.wake_ms.unwrap() * 48;
            if frame >= s.end {
                break;
            }
        }
    }
}
