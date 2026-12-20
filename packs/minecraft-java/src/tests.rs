use super::*;
fn send(g: &mut Landscape, ms: u64, event: Event) -> Plan {
    g.handle(Input {
        now_ms: ms,
        frame: ms * 24,
        rate: 24000,
        event,
    })
}
#[test]
fn silence_keeps_world_and_weather_alive() {
    let mut g = Landscape::default();
    let mut settings = Settings::new();
    settings.insert("scene".into(), "1".into());
    let state = r#"{"time_ms":0,"scene":0,"rain":true,"thunder":false,"rain_in":1,"thunder_in":22000,"move_in":4800,"seed":3}"#;
    let p = send(
        &mut g,
        0,
        Event::Open {
            seed: 42,
            state: Some(state.into()),
            settings,
        },
    );
    assert_eq!(p.wake_ms, Some(50));
    assert!(
        p.batches[0]
            .actions
            .iter()
            .any(|a| matches!(a, Action::Play { bed: Some(_), .. }))
    );
    let p = send(
        &mut g,
        50,
        Event::Ended {
            lane: "music".into(),
        },
    );
    assert!(p.batches.is_empty());
    assert!(p.wake_ms.unwrap() <= 4500);
    let p = send(&mut g, 4550, Event::Wake);
    assert!(p.batches.iter().flat_map(|b| &b.actions).any(
        |a| matches!(a,Action::Stop{curve,fade_frames:52800|105600,..} if curve==&rain::RELEASE)
    ));
    assert!(g.next.unwrap() >= 600050);
}

#[test]
fn menu_sleeps_without_polling() {
    let mut g = Landscape::default();
    let settings = Settings::from([("scene".to_owned(), "2".to_owned())]);
    let p = send(
        &mut g,
        0,
        Event::Open {
            seed: 32,
            state: None,
            settings,
        },
    );
    assert!(p.wake_ms.is_none());
    assert!(send(&mut g, 22000, Event::Checkpoint).state.is_some());
    assert!(
        send(
            &mut g,
            23000,
            Event::Ended {
                lane: "music".into()
            }
        )
        .wake_ms
        .is_some()
    );
}

const WET: &str = r#"{"time_ms":0,"scene":0,"rain":true,"thunder":false,"rain_in":22000,"thunder_in":24000,"move_in":4800,"seed":3}"#;

fn options(group: u8, scene: u8, interval: u8, nature: bool) -> Settings {
    Settings::from([
        ("version".into(), group.to_string()),
        ("scene".into(), scene.to_string()),
        ("interval".into(), interval.to_string()),
        ("nature".into(), if nature { "on" } else { "off" }.into()),
    ])
}

fn open(g: &mut Landscape, settings: Settings) -> Plan {
    send(
        g,
        0,
        Event::Open {
            seed: 42,
            state: Some(WET.into()),
            settings,
        },
    )
}

fn finish(g: &mut Landscape, ms: u64) -> Plan {
    send(
        g,
        ms,
        Event::Ended {
            lane: "music".into(),
        },
    )
}

fn music(plan: &Plan) -> Option<&[Choice]> {
    plan.batches
        .iter()
        .flat_map(|b| &b.actions)
        .find_map(|a| match a {
            Action::Play {
                mode: Mode::Track,
                choices,
                ..
            } => Some(choices.as_slice()),
            _ => None,
        })
}

#[test]
fn shorter_interval_caps_the_current_gap_without_restarting_it() {
    let mut g = Landscape::default();
    let standard = options(0, 1, 0, false);
    open(&mut g, standard.clone());
    finish(&mut g, 1000);
    assert!(g.next.unwrap() >= 601000);
    let fast = options(0, 1, 2, false);
    let changed = send(
        &mut g,
        2000,
        Event::Change {
            settings: fast.clone(),
        },
    );
    assert_eq!(changed.wake_ms, Some(5000));
    assert!(changed.batches.is_empty() && changed.prepare.is_empty());
    for (now, settings) in [(3000, fast), (4000, standard)] {
        let p = send(&mut g, now, Event::Change { settings });
        assert_eq!(p.wake_ms, Some(7000 - now));
        assert!(p.batches.is_empty());
    }
    assert!(music(&send(&mut g, 6999, Event::Wake)).is_none());
    assert!(music(&send(&mut g, 7000, Event::Wake)).is_some());
    assert!(music(&send(&mut g, 7001, Event::Wake)).is_none());
}

#[test]
fn pending_gap_obeys_each_scene_and_frequency_limit() {
    for version in 0..12 {
        for scene in 0..5 {
            for interval in 0..3 {
                let mut g = Landscape::default();
                open(&mut g, options(version, 1, 0, false));
                finish(&mut g, 158000);
                let original = g.next.unwrap();
                let settings = options(version, scene, interval, false);
                let p = send(&mut g, 158011, Event::Change { settings });
                let cap = match (scene, interval) {
                    (_, 2) => 5000,
                    (2, _) => 30000,
                    (_, 1) => 600000,
                    _ => 1200000,
                };
                let expected = original.min(158011 + cap);
                if scene == 2 {
                    assert_eq!(p.wake_ms, Some(250));
                    let menu = send(&mut g, 158261, Event::Wake);
                    assert_eq!(menu.wake_ms, Some(expected - 158261));
                }
                assert_eq!(g.next, Some(expected), "{version} {scene} {interval}");
                assert!(
                    p.wake_ms
                        .is_some_and(|ms| ms > 0 && ms <= expected - 158011)
                );
                assert!(music(&p).is_none());
            }
        }
    }
}

#[test]
fn interval_change_keeps_playing_music_and_rain_and_does_not_rescan_assets() {
    let mut g = Landscape::default();
    let initial = open(&mut g, options(0, 1, 0, true));
    assert!(music(&initial).is_some());
    assert!(initial.prepare.iter().any(|id| id == "preview-12"));
    let rain = g.rain;
    assert_ne!(rain, 0);
    let p = send(
        &mut g,
        20,
        Event::Change {
            settings: options(0, 1, 2, true),
        },
    );
    assert!(p.batches.is_empty());
    assert!(p.prepare.is_empty());
    assert_eq!(g.rain, rain);
    assert_eq!(g.next, None);
    finish(&mut g, 1100);
    assert_eq!(g.next, Some(6100));
    let mut prior = 1100;
    while prior < 6100 {
        let p = send(&mut g, prior, Event::Wake);
        assert!(music(&p).is_none());
        prior += p.wake_ms.unwrap();
    }
    assert_eq!(prior, 6100);
    assert!(music(&send(&mut g, prior, Event::Wake)).is_some());
    assert_eq!(g.rain, rain);
}

#[test]
fn menu_has_no_effect_downloads_and_returning_restores_weather() {
    let mut g = Landscape::default();
    let menu = options(0, 2, 0, true);
    let p = open(&mut g, menu.clone());
    assert_eq!(p.prepare.len(), g.rules.prepare(false).len() + 2);
    let p = send(
        &mut g,
        15000,
        Event::Change {
            settings: options(0, 1, 0, true),
        },
    );
    assert!(p.prepare.iter().any(|id| id == "preview-12"));
    assert_ne!(g.rain, 0);
    let p = send(
        &mut g,
        15200,
        Event::Change {
            settings: menu.clone(),
        },
    );
    assert!(p.prepare.is_empty() && !stopped(&p, "rain"));
    let p = send(&mut g, 15450, Event::Wake);
    assert!(p.batches.iter().flat_map(|b| &b.actions).any(|a|
        matches!(a, Action::Stop { lane, curve, .. } if lane == "rain" && curve == &rain::RELEASE)));
    // Loading the world stopped the menu track at 15 s. Re-entering
    // during this gap keeps the alarm but need not poll for weather.
    assert_eq!(p.wake_ms, Some(29550));
    let p = send(&mut g, 16000, Event::Change { settings: menu });
    assert!(p.batches.is_empty() && p.prepare.is_empty());
    assert_eq!(p.wake_ms, Some(29000));
    let p = send(&mut g, 45000, Event::Wake);
    check_pool(&p, 0, 1);
    assert!(p.wake_ms.is_none());
}

#[test]
fn a_missing_effect_must_not_postpone_music() {
    let mut g = Landscape::default();
    open(&mut g, options(0, 1, 2, true));
    finish(&mut g, 1000);
    let p = send(
        &mut g,
        5890,
        Event::Unavailable {
            lanes: vec!["source-20".into()],
        },
    );
    assert_eq!(p.wake_ms, Some(110));
    assert!(music(&send(&mut g, 6000, Event::Wake)).is_some());
}

#[test]
fn failed_track_keeps_an_earlier_weather_alarm_and_retries_once_due() {
    let mut g = Landscape::default();
    let state = WET.replace("\"rain_in\":22000", "\"rain_in\":1");
    send(
        &mut g,
        0,
        Event::Open {
            seed: 42,
            settings: options(0, 1, 0, false),
            state: Some(state),
        },
    );
    assert!(music(&send(&mut g, 20, Event::Next)).is_some());
    let retry = send(
        &mut g,
        20,
        Event::Unavailable {
            lanes: vec!["music".into()],
        },
    );
    assert_eq!(retry.wake_ms, Some(30));
    let weather = send(&mut g, 50, Event::Wake);
    assert!(weather.display.is_some());
    assert!(music(&weather).is_none());
    assert_eq!(weather.wake_ms, Some(1970));
    assert!(music(&send(&mut g, 2020, Event::Wake)).is_some());
}

#[test]
fn weather_noise_does_not_change_the_next_song_or_gap() {
    let run = |nature| {
        let mut g = Landscape::default();
        open(&mut g, options(0, 1, 0, nature));
        finish(&mut g, 1100);
        let due = g.next.unwrap();
        let p = send(&mut g, due, Event::Wake);
        (due, music(&p).unwrap().to_vec())
    };
    let quiet = run(false);
    let wet = run(true);
    assert_eq!(quiet.0, wet.0);
    assert_eq!(quiet.1, wet.1);
}

fn change(g: &mut Landscape, now: u64, settings: Settings) -> Plan {
    send(g, now, Event::Change { settings })
}

fn stopped(plan: &Plan, voice: &str) -> bool {
    plan.batches.iter().flat_map(|b| &b.actions).any(|a|
        matches!(a, Action::Stop { lane, fade_frames, .. } if lane == voice && *fade_frames > 0))
}

fn primary_assets(choices: &[Choice]) -> Vec<String> {
    let alternates: std::collections::BTreeSet<_> = include_str!("../rules/recordings.tsv")
        .lines()
        .map(|r| r.split_whitespace().nth(1).unwrap())
        .collect();
    choices
        .iter()
        .filter(|c| !alternates.contains(c.asset.as_str()))
        .map(|c| c.asset.clone())
        .collect()
}

fn check_pool(plan: &Plan, group: u8, scene: u8) {
    let track = music(plan).expect("expected a track");
    let options = Rules::from_settings(&options(group, 0, 0, false));
    let mut rng = fastrand::Rng::with_seed(66);
    let mut expected = options.choices(scene, &mut rng);
    let mut actual = track[..track.len() - 2].to_vec();
    actual.sort_by(|a, b| a.asset.cmp(&b.asset));
    expected.sort_by(|a, b| a.asset.cmp(&b.asset));
    assert_eq!(actual, expected);
}

mod listening;
mod player;
mod skips;
mod transitions;
