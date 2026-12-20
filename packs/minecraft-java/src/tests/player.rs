//! Cross-check autonomous play against the same audio, clock, pause and
//! world-resume path the host uses.
use super::*;

fn actions(plan: &Plan) -> impl Iterator<Item = (u64, &Action)> {
    plan.batches.iter().flat_map(|b| {
        b.actions.iter().filter_map(move |a| {
            matches!(a,Action::Play{lane,..} if lane=="player").then_some((b.at_frame, a))
        })
    })
}

type Timeline = Vec<(u64, String)>;

fn run(settings: Settings, rate: u32, limit: u64) -> (Timeline, Timeline, String) {
    let mut g = Landscape::default();
    let mut ms = 0;
    let mut clips = Vec::new();
    let mut scenes = Vec::new();
    let mut ready = Vec::new();
    let mut last = None;
    let mut wakes = 0;
    while ms < limit {
        let event = if ms == 0 {
            Event::Open {
                seed: 383,
                state: None,
                settings: settings.clone(),
            }
        } else {
            Event::Wake
        };
        let plan = g.handle(Input {
            now_ms: ms,
            frame: ms * u64::from(rate) / 1000,
            rate,
            event,
        });
        if ms == 0 {
            ready = plan.prepare.clone();
        }
        if let Some(view) = &plan.display {
            scenes.push((ms, view.detail.zh.clone()));
        }
        assert!(actions(&plan).count() <= 4);
        assert!(
            plan.batches
                .windows(2)
                .all(|p| p[0].at_frame < p[1].at_frame)
        );
        for (frame, a) in actions(&plan) {
            let Action::Play {
                choices,
                speed,
                mode,
                bus,
                ..
            } = a
            else {
                unreachable!()
            };
            assert_eq!((*bus, *mode), (Bus::Effects, Mode::Shot));
            assert!((0.25..=4.).contains(speed));
            assert_eq!(choices.len(), 2);
            assert!(ready.contains(&choices[0].asset));
            assert_eq!(choices[1].asset, "quiet-action");
            let at = frame * 1000 / u64::from(rate);
            assert!((ms..=ms + 8200).contains(&at));
            assert!(last.is_none_or(|t| at > t));
            last = Some(at);
            clips.push((at, choices[0].asset.clone()));
        }
        assert!(plan.wake_ms.unwrap() > 0);
        ms += plan.wake_ms.unwrap();
        wakes += 1;
        assert!(wakes <= limit / 200 + 64);
    }
    let checkpoint = g.handle(Input {
        now_ms: limit,
        frame: limit * u64::from(rate) / 1000,
        rate,
        event: Event::Checkpoint,
    });
    (clips, scenes, checkpoint.state.unwrap())
}

#[test]
fn versions_use_only_their_own_effects_and_keep_the_same_player() {
    let (a, labels, baseline) = run(Settings::new(), 24000, 1_300_000);
    assert!(a.len() > 90);
    for goal in [
        "采木",
        "工作台",
        "木斧",
        "采石",
        "采煤",
        "篝火",
        "进屋",
        "休整",
        "出门",
    ] {
        assert!(labels.iter().any(|(_, t)| t.contains(goal)), "{goal}");
    }
    let (b, shown, state) = run(Settings::new(), 48000, 1_300_000);
    assert_eq!(
        (a.clone(), labels.clone(), baseline.clone()),
        (b, shown, state)
    );
    for group in 0..=12 {
        let (clips, _, state) = run(options(group, 0, 0, true), 24000, 1_300_000);
        assert_eq!(state, baseline);
        assert_eq!(clips.len(), a.len());
        if group == 11 {
            assert_ne!(clips, a);
        }
    }
    let (quiet, shown, state) = run(options(0, 0, 0, false), 48000, 1_300_000);
    assert!(quiet.is_empty());
    assert_eq!(state, baseline);
    assert_eq!(shown, labels);
}

#[test]
fn mid_action_checkpoint_keeps_only_remaining_hits_and_completion() {
    let mut g = Landscape::default();
    let mut now = 0;
    let mut plan = send(
        &mut g,
        0,
        Event::Open {
            seed: 383,
            settings: Settings::new(),
            state: None,
        },
    );
    while actions(&plan).count() == 0 {
        now += plan.wake_ms.unwrap();
        assert!(now < 60000);
        plan = send(&mut g, now, Event::Wake);
    }
    let saved = send(&mut g, now + 350, Event::Checkpoint);
    assert!(saved.batches.is_empty());
    let mut restored = Landscape::default();
    let resumed = send(
        &mut restored,
        0,
        Event::Open {
            seed: 99,
            settings: Settings::new(),
            state: saved.state,
        },
    );
    let remaining: Vec<_> = actions(&plan)
        .filter(|(at, _)| *at >= (now + 350) * 24)
        .map(|(at, a)| (at - (now + 350) * 24, a))
        .collect();
    assert!(!remaining.is_empty());
    assert_eq!(
        remaining,
        actions(&resumed).take(remaining.len()).collect::<Vec<_>>()
    );
    let state = send(&mut restored, 153_777, Event::Checkpoint).state;
    assert_eq!(
        state,
        send(&mut g, now + 350 + 153_777, Event::Checkpoint).state
    );
    assert!(state.unwrap().len() < 2048);
}

#[test]
fn another_song_does_not_repeat_steps_and_disabling_cancels_the_queue() {
    for key in ["player", "scene", "nature", "version"] {
        let mut g = Landscape::default();
        let first = send(
            &mut g,
            0,
            Event::Open {
                seed: 383,
                settings: Settings::new(),
                state: None,
            },
        );
        let mut ms = 0;
        let mut plan = first;
        while actions(&plan).count() == 0 {
            ms += plan.wake_ms.unwrap();
            assert!(ms < 60000);
            plan = send(&mut g, ms, Event::Wake);
        }
        assert!(actions(&plan).count() > 1);
        assert!(actions(&send(&mut g, ms + 1, Event::Next)).next().is_none());
        let value = match key {
            "scene" => "3",
            "version" => "11",
            _ => "off",
        };
        let changed = change(&mut g, ms + 2, Settings::from([(key.into(), value.into())]));
        assert!(stopped(&changed, "player"));
        assert!(
            changed.batches[0]
                .actions
                .iter()
                .any(|a| matches!(a,Action::Cancel{lane} if lane=="player"))
        );
        if key != "version" {
            assert!(actions(&changed).next().is_none());
        }
        if key == "player" {
            assert!(music(&changed).is_none());
        }
    }
}

#[test]
fn fixed_locations_menu_and_special_scores_do_not_send_player_sounds() {
    for scene in 1..=23 {
        let mut g = Landscape::default();
        let plan = open(&mut g, options(0, scene, 0, true));
        assert!(g.world.as_ref().unwrap().player().is_none());
        assert!(actions(&plan).next().is_none());
        assert!(!explorer::sounds::resources(0).any(|id| plan.prepare.contains(&id)));
    }
    let mut settings = Settings::new();
    settings.insert("player".into(), "off".into());
    let (audio, _, state) = run(settings, 24000, 3600000);
    assert!(audio.is_empty());
    assert!(!state.contains("player"));
}
