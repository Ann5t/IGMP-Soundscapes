use super::*;

fn requested(plan: &Plan) -> (&str, &str) {
    let choices = music(plan).unwrap();
    let id = &choices[0].asset;
    let title = include_str!("../../rules/titles.tsv")
        .lines()
        .filter_map(|row| row.split_once(' '))
        .find_map(|(asset, title)| (asset == id).then_some(title))
        .expect("known track");
    assert_eq!(choices[choices.len() - 2].asset, "personal");
    (title, &choices.last().unwrap().asset)
}

#[test]
fn next_changes_both_the_requested_song_and_the_offline_preview() {
    for version in 0..12 {
        for scene in 0..12 {
            let mut g = Landscape::default();
            // All 12 music tables, including biomes reached only while roaming.
            let mut state: serde_json::Value = serde_json::from_str(WET).unwrap();
            state["scene"] = if scene == 1 { 0 } else { scene }.into();
            let mut previous = send(
                &mut g,
                0,
                Event::Open {
                    seed: 168,
                    state: Some(state.to_string()),
                    settings: options(version, if scene == 1 { 2 } else { 0 }, 0, false),
                },
            );
            for step in 1..=8 {
                let next = send(&mut g, step * 250, Event::Next);
                let (song, preview) = requested(&previous);
                let (other, fallback) = requested(&next);
                assert_ne!(song, other, "group {version} scene {scene}");
                assert_ne!(preview, fallback);
                check_pool(&next, version, scene);
                assert!(next.prepare.is_empty());
                previous = next;
            }
        }
    }
}

#[test]
fn next_recognises_another_recording_of_the_same_song() {
    let mut g = Landscape::default();
    let mut last = open(&mut g, options(0, 3, 0, false));
    for i in 1..=80 {
        let group = if i % 2 == 1 { 11 } else { 0 };
        change(&mut g, i * 1000, options(group, 3, 0, false));
        let next = send(&mut g, i * 1000 + 100, Event::Next);
        assert_ne!(requested(&last).0, requested(&next).0);
        check_pool(&next, group, 2);
        last = next;
    }
}

#[test]
fn natural_ends_keep_the_original_weighted_draws_including_repeats() {
    let mut g = Landscape::default();
    let mut plan = open(&mut g, options(0, 2, 2, false));
    let mut rng = fastrand::Rng::with_seed(42);
    let _ = rng.u64(..);
    let mut last = None;
    let mut repeated = false;
    for i in 0..80 {
        let expected = g.rules.choices(1, &mut rng);
        let actual = music(&plan).unwrap();
        assert_eq!(&actual[..expected.len()], expected);
        assert_eq!(
            actual.last().unwrap().asset,
            format!("preview-{}", rng.u8(1..=2))
        );
        repeated |= last.as_ref() == Some(&expected[0]);
        last = Some(expected[0].clone());
        finish(&mut g, i * 10000 + 5000);
        let _ = rng.f64();
        plan = send(&mut g, (i + 1) * 10000, Event::Wake);
    }
    assert!(repeated);
}

#[test]
fn a_rejected_skip_retries_the_same_choices_without_advancing_the_music_lottery() {
    let mut control = Landscape::default();
    let mut g = Landscape::default();
    for world in [&mut g, &mut control] {
        open(world, options(0, 2, 0, false));
    }
    let first = send(&mut control, 10, Event::Next);
    let mut attempt = send(&mut g, 10, Event::Next);
    for now in [10, 2010] {
        assert_eq!(music(&attempt), music(&first));
        send(
            &mut g,
            now,
            Event::Unavailable {
                lanes: vec!["music".into()],
            },
        );
        attempt = send(&mut g, now + 2000, Event::Wake);
    }
    assert_eq!(music(&attempt), music(&first));
    let next = send(&mut g, 5010, Event::Next);
    assert_eq!(music(&next), music(&send(&mut control, 5010, Event::Next)));
}

#[test]
fn failed_skip_does_not_mark_the_rejected_song_as_played() {
    let mut g = Landscape::default();
    let initial = open(&mut g, options(0, 2, 0, false));
    let declined = send(&mut g, 10, Event::Next);
    assert_ne!(requested(&initial).0, requested(&declined).0);
    send(
        &mut g,
        10,
        Event::Unavailable {
            lanes: vec!["music".into()],
        },
    );
    let retry = send(&mut g, 20, Event::Next);
    let choices = music(&retry).unwrap();
    assert_ne!(requested(&initial).0, requested(&retry).0);
    assert_ne!(requested(&initial).1, requested(&retry).1);
    assert_eq!(
        choices[choices.len() - 3].asset,
        music(&initial).unwrap()[0].asset
    );
    assert!(send(&mut g, 2010, Event::Wake).batches.is_empty());
}

#[test]
fn skip_preserves_alternative_order_and_keeps_a_single_track_playable() {
    let mut recent = music::LastTrack::default();
    let options = Rules::default().choices(0, &mut fastrand::Rng::with_seed(13));
    let prior = options[0].clone();
    let accepted = recent.select(vec![prior.clone()], 1, false);
    assert_eq!(accepted[0], prior);
    let only = recent.select(vec![prior.clone()], 2, true);
    assert_eq!(only[0], prior);
    let other = recent.select(options.clone(), 2, true);
    let n = if primary_assets(&options[1..2]).is_empty() {
        2
    } else {
        1
    };
    assert_eq!(&other[..options.len() - n], &options[n..]);
    assert_eq!(&other[options.len() - n..options.len()], &options[..n]);
}
