use super::*;

#[test]
fn menu_replaces_world_music_once_and_only_after_the_choice_settles() {
    for version in 0..12 {
        let mut g = Landscape::default();
        open(&mut g, options(version, 1, 0, false));
        let selecting = change(&mut g, 3000, options(version, 2, 0, false));
        assert!(selecting.batches.is_empty());
        let delay = selecting.wake_ms.expect("menu alarm");
        assert!((250..=500).contains(&delay) && delay.is_multiple_of(50));
        let checkpoint = send(&mut g, 3020, Event::Checkpoint);
        assert!(checkpoint.batches.is_empty() && checkpoint.wake_ms.is_none());
        let same = change(&mut g, 3110, options(version, 2, 1, false));
        assert_eq!(same.wake_ms, Some(delay - 110));
        let switch = send(&mut g, 3000 + delay, Event::Wake);
        check_pool(&switch, version, 1);
        assert_eq!(switch.display.unwrap().detail.zh, "菜单");
        assert!(switch.wake_ms.is_none());
        assert!(
            change(&mut g, 4000, options(version, 2, 0, false))
                .batches
                .is_empty()
        );
        assert!(send(&mut g, 4100, Event::Wake).batches.is_empty());
    }
}

#[test]
fn cycling_past_menu_keeps_music_rain_and_the_next_random_draw() {
    let run = |pass_menu| {
        let mut g = Landscape::default();
        open(&mut g, options(0, 1, 0, true));
        let initial = g.rain;
        if pass_menu {
            let p = change(&mut g, 20, options(0, 2, 0, true));
            assert!(p.batches.is_empty() && p.prepare.is_empty());
        }
        let forest = change(&mut g, 180, options(0, 3, 0, true));
        assert!(
            music(&forest).is_none() && !stopped(&forest, "music") && forest.prepare.is_empty()
        );
        assert_eq!(g.rain, initial);
        let p = send(&mut g, 600, Event::Wake);
        assert!(music(&p).is_none() && !stopped(&p, "rain"));
        assert_eq!(g.began, 0);
        finish(&mut g, 9000);
        g.next
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn next_during_pending_menu_plays_once_even_if_old_track_ends() {
    let mut g = Landscape::default();
    open(&mut g, options(0, 1, 0, false));
    change(&mut g, 10, options(0, 2, 0, false));
    finish(&mut g, 20);
    check_pool(&send(&mut g, 40, Event::Next), 0, 1);
    let later = send(&mut g, 550, Event::Wake);
    assert!(later.batches.is_empty() && later.wake_ms.is_none());
}

#[test]
fn loading_world_stops_menu_audio_and_preserves_the_version_specific_wait() {
    for version in 0..12 {
        for interval in [0, 2] {
            let mut g = Landscape::default();
            open(&mut g, options(version, 2, interval, false));
            let world = change(&mut g, 180000, options(version, 1, interval, false));
            assert!(stopped(&world, "music"));
            let gap = world.wake_ms.expect("world music deadline");
            match (version, interval) {
                (_, 2) => assert_eq!(gap, 5000),
                (3 | 4 | 9, _) => assert!((1000..=30000).contains(&gap)),
                _ => assert_eq!(gap, 30000),
            }
            assert!(music(&send(&mut g, 180000 + gap - 1, Event::Wake)).is_none());
            check_pool(&send(&mut g, 180000 + gap, Event::Wake), version, 0);
        }
    }
}

#[test]
fn manual_crossing_uses_the_listeners_biome_for_weather_and_music() {
    for nature in [false, true] {
        let mut g = Landscape::default();
        let initial = open(&mut g, options(0, 3, 0, nature));
        assert!(initial.display.unwrap().detail.zh.starts_with("森林"));
        let cave = change(&mut g, 500, options(0, 4, 0, nature));
        assert!(!stopped(&cave, "rain"));
        let moving = cave.display.as_ref().unwrap();
        assert_eq!(moving.detail.zh, "森林 · 前往繁茂洞穴");
        assert_eq!(moving.detail.en, "Forest to Lush caves");
        assert_eq!(moving.background, "rain");
        assert!(cave.wake_ms.is_some_and(|n| n > 0 && n <= 4000));
        if !nature {
            assert_eq!(cave.wake_ms, Some(4000));
        }
        assert!(music(&cave).is_none());
        let before = send(&mut g, 4499, Event::Next);
        check_pool(&before, 0, 2);
        assert_eq!(g.rain != 0, nature);
        assert_eq!(before.wake_ms, Some(1));
        let edge = send(&mut g, 4500, Event::Wake);
        assert!(edge.display.unwrap().detail.zh.starts_with("繁茂洞穴"));
        assert_eq!(g.rain, 0);
        assert!(
            edge.batches
                .iter()
                .flat_map(|b| &b.actions)
                .all(|a| !matches!(
                    a,
                    Action::Play {
                        mode: Mode::Track,
                        ..
                    }
                ))
        );
        assert_eq!(edge.batches.iter().flat_map(|b| &b.actions).any(|a|
            matches!(a, Action::Stop { lane, curve, .. } if lane == "rain" && curve == &rain::RELEASE)),nature);
        check_pool(&send(&mut g, 4501, Event::Next), 0, 3);
        assert!(!stopped(&send(&mut g, 8500, Event::Wake), "rain"));
    }
}

#[test]
fn turning_back_before_the_boundary_never_plays_the_abandoned_biome() {
    let mut g = Landscape::default();
    open(&mut g, options(0, 3, 0, true));
    let rain = g.rain;
    for (ms, scene) in [(200, 4), (500, 1), (900, 4), (1100, 3)] {
        let p = change(&mut g, ms, options(0, scene, 0, true));
        let shown = p.display.as_ref().unwrap();
        assert!(shown.detail.zh.starts_with("森林"));
        assert_eq!(shown.detail.zh.contains("前往"), scene != 3);
        assert!(!stopped(&p, "rain") && music(&p).is_none());
        assert_eq!(g.rain, rain);
    }
    for ms in [4200, 4900, 5100, 9100] {
        let p = send(&mut g, ms, Event::Wake);
        assert!(p.display.is_none() && !stopped(&p, "rain"));
        assert_eq!(g.rain, rain);
    }
    check_pool(&send(&mut g, 9101, Event::Next), 0, 2);
}

#[test]
fn muting_effects_or_switching_version_does_not_restart_a_crossing() {
    let mut g = Landscape::default();
    open(&mut g, options(0, 3, 0, true));
    change(&mut g, 500, options(0, 4, 0, true));
    let muted = change(&mut g, 1000, options(0, 4, 0, false));
    assert!(stopped(&muted, "rain"));
    assert_eq!(muted.wake_ms, Some(3500));
    let version = change(&mut g, 1400, options(4, 4, 0, false));
    assert_eq!(version.wake_ms, Some(3100));
    assert!(!version.prepare.is_empty());
    let resume = change(&mut g, 4499, options(4, 4, 0, true));
    assert_eq!(resume.wake_ms, Some(1));
    assert_ne!(g.rain, 0);
    let at_edge = send(&mut g, 4500, Event::Wake);
    assert!(stopped(&at_edge, "rain"));
    check_pool(&send(&mut g, 4510, Event::Next), 4, 3);
}

#[test]
fn crossing_has_only_one_extra_wake_with_effects_off() {
    let mut g = Landscape::default();
    open(&mut g, options(0, 1, 0, false));
    let p = change(&mut g, 50, options(0, 3, 0, false));
    assert_eq!(p.wake_ms, Some(4000));
    let edge = send(&mut g, 4050, Event::Wake);
    assert!(edge.display.unwrap().detail.zh.starts_with("森林"));
    assert!(edge.wake_ms.unwrap() > 500000);
    assert!(edge.batches.is_empty());
}

#[test]
fn menu_tapped_in_a_gap_can_be_cancelled_without_disturbing_the_countdown() {
    let mut g = Landscape::default();
    open(&mut g, options(0, 1, 0, true));
    finish(&mut g, 3000);
    let old = g.next;
    let p = change(&mut g, 3110, options(0, 2, 0, true));
    assert!(!stopped(&p, "rain") && p.prepare.is_empty());
    change(&mut g, 3300, options(0, 3, 0, true));
    assert_eq!(g.next, old);
    assert!(music(&send(&mut g, 3450, Event::Wake)).is_none());
    assert_ne!(g.rain, 0);
}

#[test]
fn an_imminent_song_wins_over_the_menu_grace_period() {
    let mut g = Landscape::default();
    open(&mut g, options(0, 1, 2, false));
    finish(&mut g, 3000);
    let p = change(&mut g, 7980, options(0, 2, 2, false));
    assert_eq!(p.wake_ms, Some(20));
    check_pool(&send(&mut g, 8000, Event::Wake), 0, 1);
    assert!(send(&mut g, 8300, Event::Wake).wake_ms.is_none());
}

#[test]
fn missing_menu_audio_does_not_leave_rain_or_stale_details_after_recovery() {
    let mut g = Landscape::default();
    open(&mut g, options(0, 1, 0, true));
    change(&mut g, 20, options(0, 2, 0, true));
    let attempt = send(&mut g, 600, Event::Wake);
    check_pool(&attempt, 0, 1);
    assert!(stopped(&attempt, "rain"));
    // The player rejects the whole batch, including stops and UI changes.
    let error = send(
        &mut g,
        600,
        Event::Unavailable {
            lanes: vec!["music".into()],
        },
    );
    assert_eq!(error.wake_ms, Some(2000));
    let retry = send(&mut g, 2600, Event::Wake);
    assert!(stopped(&retry, "rain") && stopped(&retry, "source-20"));
    check_pool(&retry, 0, 1);
    assert_eq!(music(&retry), music(&attempt));
    assert_eq!(retry.display.unwrap().detail.zh, "菜单");
    assert_eq!(retry.prepare, attempt.prepare);
    let after = send(&mut g, 2700, Event::Wake);
    assert!(after.batches.is_empty() && after.display.is_none() && after.prepare.is_empty());
}

#[test]
fn rain_changes_recordings_only_when_the_selected_version_needs_it() {
    let mut g = Landscape::default();
    open(&mut g, options(0, 1, 0, true));
    let kind = g.rain;
    assert_ne!(kind, 0);
    for (at, group, replace) in [
        (30, 1, false),
        (60, 7, true),
        (90, 11, false),
        (120, 0, true),
    ] {
        let p = change(&mut g, at, options(group, 1, 0, true));
        assert_eq!(g.rain, kind);
        assert_eq!(stopped(&p, "rain"), replace);
        assert!(music(&p).is_none());
        let rain = p
            .batches
            .iter()
            .flat_map(|b| &b.actions)
            .find_map(|a| match a {
                Action::Play {
                    lane,
                    choices,
                    fade_frames,
                    ..
                } if lane == "rain" => Some((choices, fade_frames)),
                _ => None,
            });
        assert_eq!(rain.is_some(), replace);
        if let Some((choices, fade)) = rain {
            assert_eq!(*fade, rain::ATTACK_MS * 24);
            let pool = g.rules.choices(kind, &mut fastrand::Rng::with_seed(1));
            assert_eq!(choices.len(), pool.len() + 1);
            assert!(
                choices[..pool.len()]
                    .iter()
                    .all(|c| pool.iter().any(|e| c.asset == e.asset))
            );
        }
    }
}

#[test]
fn automatic_roaming_crosses_the_same_boundary_even_with_effects_off() {
    for nature in [false, true] {
        let mut observed = std::collections::BTreeSet::new();
        for seed in 0..32 {
            let mut g = Landscape::default();
            let state = serde_json::json!({
                "time_ms": 0, "scene": 2, "rain": true, "thunder": true, "site": 2,
                "rain_in": 22000, "thunder_in": 12000, "move_in": 1, "seed": seed
            });
            let initial = send(
                &mut g,
                0,
                Event::Open {
                    seed: 56,
                    state: Some(state.to_string()),
                    settings: {
                        let mut settings = options(0, 0, 0, nature);
                        settings.insert("player".into(), "off".into());
                        settings
                    },
                },
            );
            assert_eq!(initial.wake_ms, Some(50));
            let moving = send(&mut g, 50, Event::Wake);
            let destination = g.world.as_ref().unwrap().scene(g.rules);
            observed.insert(destination);
            let detail = moving.display.as_ref().unwrap();
            assert!(detail.detail.zh.starts_with("森林 · 前往"));
            assert_eq!(detail.background, "storm");
            assert!(music(&moving).is_none() && !stopped(&moving, "rain"));
            let before = send(&mut g, 4049, Event::Next);
            check_pool(&before, 0, 2);
            assert_eq!(before.wake_ms, Some(1));
            assert_eq!(g.rain != 0, nature);
            let edge = send(&mut g, 4050, Event::Wake);
            assert!(music(&edge).is_none() && !stopped(&edge, "music"));
            let arrived = edge.display.unwrap();
            assert!(!arrived.detail.zh.contains("前往"));
            assert_eq!(arrived.background == "storm", destination != 3);
            assert_eq!(g.rain != 0, nature && destination != 3);
            check_pool(&send(&mut g, 4051, Event::Next), 0, destination);
        }
        assert_eq!(observed, [0, 3, 4, 6, 7].into_iter().collect());
    }
}
