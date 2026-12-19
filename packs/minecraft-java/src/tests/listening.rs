use super::*;

fn clock(plan: &Plan) -> u64 {
    let value: serde_json::Value = serde_json::from_str(plan.state.as_ref().unwrap()).unwrap();
    value["time_ms"].as_u64().unwrap()
}

#[test]
fn stored_neighbourhood_and_time_are_preserved_until_an_explicit_launch_choice() {
    let mut g = Landscape::default();
    let original = open(&mut g, options(0, 1, 0, false));
    for (key, expected) in [
        ("dawn", 23500),
        ("dusk", 12500),
        ("noon", 6000),
        ("night", 18000),
    ] {
        let mut selected = options(0, 1, 0, false);
        selected.insert("start".into(), key.into());
        let before = open(&mut g, selected.clone());
        assert_eq!(clock(&before), expected * 50);
        selected.insert("start".into(), "fresh".into());
        send(&mut g, 2_000, Event::Change { settings: selected });
        assert_eq!(
            clock(&send(&mut g, 4_000, Event::Checkpoint)),
            expected * 50 + 4000
        );
    }
    let mut fresh = options(0, 1, 0, false);
    fresh.insert("start".into(), "fresh".into());
    let a = open(&mut g, fresh.clone());
    let b = send(
        &mut g,
        0,
        Event::Open {
            settings: fresh,
            seed: 999,
            state: original.state.clone(),
        },
    );
    assert_ne!(clock(&a), clock(&b));
    assert_ne!(a.state, original.state);
    assert_eq!(open(&mut g, options(0, 1, 0, false)).state, original.state);
}

#[test]
fn local_clock_is_a_single_opening_hint_with_a_compatible_fallback() {
    let mut g = Landscape::default();
    let mut selected = options(0, 1, 0, false);
    let base = open(&mut g, selected.clone());
    selected.insert("start".into(), "local-time-1".into());
    assert_eq!(open(&mut g, selected.clone()).state, base.state);
    for bad in ["1440", "-1", "unknown"] {
        selected.insert("@local-minute".into(), bad.into());
        assert_eq!(open(&mut g, selected.clone()).state, base.state);
    }
    for (minute, tick) in [
        (0, 18000),
        (360, 0),
        (720, 6000),
        (1080, 12000),
        (1439, 17983),
    ] {
        selected.insert("@local-minute".into(), minute.to_string());
        let start = open(&mut g, selected.clone());
        assert_eq!(clock(&start), tick * 50);
        assert_eq!(
            clock(&send(&mut g, 30_000, Event::Checkpoint)),
            (tick * 50 + 30_000) % 1_200_000
        );
        assert!(!start.state.unwrap().contains("minute"));
    }
}

#[test]
fn the_opening_wait_is_optional_and_never_suppresses_weather_or_manual_skip() {
    let mut g = Landscape::default();
    for place in 0..=17 {
        let mut settings = options(0, place, 0, false);
        let initial = open(&mut g, settings.clone());
        assert!(music(&initial).is_some());
        settings.insert("opening".into(), "original".into());
        let delayed = open(&mut g, settings.clone());
        if place >= 16 {
            assert!(music(&delayed).is_some());
        } else {
            assert!(music(&delayed).is_none());
            assert_eq!(delayed.wake_ms, Some(5000));
            assert!(music(&send(&mut g, 4999, Event::Wake)).is_none());
            assert!(music(&send(&mut g, 5000, Event::Wake)).is_some());
            open(&mut g, settings);
            assert!(music(&send(&mut g, 60, Event::Next)).is_some());
            assert!(music(&send(&mut g, 5000, Event::Wake)).is_none());
        }
    }
    let mut settings = options(0, 1, 0, true);
    settings.insert("opening".into(), "original".into());
    let wet = open(&mut g, settings);
    assert!(music(&wet).is_none());
    assert!(
        wet.batches
            .iter()
            .flat_map(|b| &b.actions)
            .any(|a| matches!(a,Action::Play{lane,..} if lane=="rain"))
    );
}

#[test]
fn every_fixed_scene_has_its_own_pool_and_never_roams() {
    let mut g = Landscape::default();
    for scene in 1..=12 {
        let settings = options(0, scene, 0, false);
        let begin = open(&mut g, settings);
        check_pool(&begin, 0, scene - 1);
        let later = send(&mut g, 2_400_500, Event::Next);
        check_pool(&later, 0, scene - 1);
    }
}

#[test]
fn the_opening_score_comes_before_the_rest_of_the_offline_set() {
    for version in 0..=12 {
        for scene in 0..=23 {
            for nature in [false, true] {
                let mut g = Landscape::default();
                let p = open(&mut g, options(version, scene, 0, nature));
                let first = &music(&p).unwrap()[0].asset;
                assert_eq!(
                    p.prepare.first(),
                    Some(first),
                    "version {version}, scene {scene}, nature {nature}"
                );
                assert_eq!(p.prepare.iter().filter(|id| *id == first).count(), 1);
            }
        }
    }
}

#[test]
fn only_the_selected_score_enters_the_prefetch_queue() {
    let mut g = Landscape::default();
    let world = open(&mut g, options(0, 1, 0, true));
    assert_eq!(world.prepare.len(), 169);
    let mut old = world.prepare;
    for (scene, label) in [
        (13, "创造模式"),
        (14, "音乐唱片"),
        (15, "末地"),
        (16, "末影龙"),
        (17, "终末之诗"),
    ] {
        let p = send(
            &mut g,
            u64::from(scene) * 1000,
            Event::Change {
                settings: options(0, scene, 0, true),
            },
        );
        let track = music(&p).unwrap();
        assert!(p.display.as_ref().unwrap().detail.zh.starts_with(label));
        assert_eq!(p.prepare[0], track[0].asset);
        let primary = primary_assets(&track[..track.len() - 2]);
        assert!(primary.iter().all(|id| p.prepare.contains(id)));
        if scene != 13 {
            assert!(!old.contains(&track[0].asset));
        }
        if scene >= 15 {
            assert_eq!(p.prepare.len(), 3);
            assert_eq!(p.display.unwrap().background, "night");
        }
        old = p.prepare;
    }
    let restart = send(
        &mut g,
        18000,
        Event::Change {
            settings: options(0, 1, 0, true),
        },
    );
    check_pool(&restart, 0, 0);
    assert_eq!(restart.prepare.len(), 169);
}

#[test]
fn jukebox_eligibility_follows_the_client_registry_not_just_the_shared_index() {
    let mut g = Landscape::default();
    let cases = [
        (11, 16),
        (8, 16),
        (7, 19),
        (6, 19),
        (10, 19),
        (5, 19),
        (12, 20),
        (4, 21),
        (9, 21),
        (3, 21),
        (2, 22),
        (1, 22),
        (0, 23),
    ];
    for (version, tracks) in cases {
        let p = open(&mut g, options(version, 14, 0, false));
        let track = music(&p).unwrap();
        assert_eq!(primary_assets(&track[..track.len() - 2]).len(), tracks);
        assert_eq!(p.prepare.len(), tracks + 2);
    }
    let a = open(&mut g, options(12, 14, 0, false));
    let b = send(
        &mut g,
        1000,
        Event::Change {
            settings: options(4, 14, 0, false),
        },
    );
    let difference = b
        .prepare
        .iter()
        .filter(|id| !a.prepare.contains(id))
        .collect::<Vec<_>>();
    assert_eq!(difference.len(), 1);
    let names = include_str!("../../rules/titles.tsv");
    assert!(names.contains(&format!("{} Lava Chicken", difference[0])));
}

#[test]
fn quiet_sites_and_dimensional_effects_are_bound_to_the_selected_scene() {
    let mut g = Landscape::default();
    for scene in 18..=23 {
        let plain = open(&mut g, options(0, scene, 0, false));
        assert_eq!(plain.wake_ms, None);
        let end = finish(&mut g, 5000);
        assert!((600000..=1200000).contains(&end.wake_ms.unwrap()));
        let initial = open(&mut g, options(0, scene, 0, true));
        assert!(initial.prepare.len() > plain.prepare.len());
        assert!(!initial.prepare.iter().any(|v| v == "preview-12"));
        assert!(initial.prepare[0].len() == 40);
        if scene == 19 {
            assert_eq!(initial.wake_ms, Some(300000));
            let cave = send(&mut g, 300000, Event::Wake);
            assert!(
                cave.batches[0]
                    .actions
                    .iter()
                    .any(|a| matches!(a, Action::Play{lane,..} if lane=="source-16"))
            );
            let off = send(
                &mut g,
                300020,
                Event::Change {
                    settings: options(0, scene, 0, false),
                },
            );
            assert!(stopped(&off, "source-16"));
        } else {
            assert_eq!(initial.wake_ms, Some(500));
            let start = send(&mut g, 500, Event::Wake);
            assert!(
                matches!(&start.batches[0].actions[..], [Action::Play{lane,mode:Mode::Loop,fade_frames:48000,choices,..}] if lane=="biome-loop" && initial.prepare.contains(&choices[0].asset))
            );
            let off = send(
                &mut g,
                520,
                Event::Change {
                    settings: options(0, scene, 0, false),
                },
            );
            assert!(
                off.batches[0]
                    .actions
                    .iter()
                    .any(|a| matches!(a, Action::Stop { lane, fade_frames,.. }
              if lane=="biome-loop" && *fade_frames==if scene==18{24000}else{48000}))
            );
            assert!(stopped(&off, "biome-shot"));
            assert!(music(&off).is_none());
            assert!(off.wake_ms.is_none());
        }
    }
}

#[test]
fn missing_dimensional_audio_retries_only_the_loop_and_then_sleeps() {
    let mut g = Landscape::default();
    open(&mut g, options(0, 20, 0, true));
    let mut now = 500;
    for delay in [Some(2000), Some(8000), Some(30000), None] {
        let wake = send(&mut g, now, Event::Wake);
        assert!(music(&wake).is_none());
        assert!(
            matches!(&wake.batches[0].actions[..],[Action::Play{lane,..}] if lane=="biome-loop")
        );
        let refused = send(
            &mut g,
            now,
            Event::Unavailable {
                lanes: vec!["biome-loop".into()],
            },
        );
        assert!(refused.batches.is_empty());
        assert_eq!(refused.wake_ms, delay);
        now += delay.unwrap_or(0);
    }
    let next = send(&mut g, now + 1, Event::Next);
    assert!(music(&next).is_some());
    assert_eq!(next.wake_ms, Some(500));
    let once = send(&mut g, now + 501, Event::Wake);
    assert!(
        matches!(&once.batches[0].actions[..], [Action::Play{lane,..}] if lane == "biome-loop")
    );
    let missing = send(
        &mut g,
        now + 501,
        Event::Unavailable {
            lanes: vec!["biome-loop".into()],
        },
    );
    assert!(missing.wake_ms.is_none());
    send(&mut g, now + 550, Event::Next);
    let restored = send(&mut g, now + 1050, Event::Wake);
    assert!(
        matches!(&restored.batches[0].actions[..], [Action::Play{lane,..}] if lane == "biome-loop")
    );
    assert!(restored.wake_ms.is_some());
    let playing = send(&mut g, now + 1051, Event::Next);
    assert!(music(&playing).is_some());
    assert_eq!(
        playing.wake_ms,
        restored.wake_ms.map(|wait| (wait - 1).max(1))
    );
}

#[test]
fn special_intervals_follow_their_event_and_return_to_default_cleanly() {
    let mut g = Landscape::default();
    let initial = open(&mut g, options(0, 15, 0, true));
    let end = finish(&mut g, 5000);
    assert!((300000..=1200000).contains(&end.wake_ms.unwrap()));
    let paused = send(&mut g, 10000, Event::Checkpoint);
    assert_eq!(paused.state, initial.state);
    for scene in [16, 17] {
        open(&mut g, options(0, scene, 0, true));
        let looped = finish(&mut g, 5000);
        assert!(music(&looped).is_some());
        assert_eq!(looped.wake_ms, None);
    }
    open(&mut g, options(0, 14, 0, false));
    let after = finish(&mut g, 5000);
    assert_eq!(after.wake_ms, Some(5000));
}
