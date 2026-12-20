use super::{
    lobby::{Lobby, damage},
    market::Pool,
    *,
};

fn inventory(l: &Lobby) {
    let mut stock = *l.pool.stock();
    for p in &l.seats {
        let mut seen = [false; 59];
        if p.hp <= 0 {
            assert!(p.hand.is_empty());
        }
        assert!((1..=10).contains(&p.level));
        let bench =
            p.hand.iter().map(|c| c.slots()).sum::<u8>() - (p.hand.len() as u8).min(p.level);
        assert!(bench <= 9);
        for c in &p.hand {
            assert!((1..=9).contains(&c.count));
            assert!(!std::mem::replace(&mut seen[c.id], true));
            stock[c.id] += c.count;
        }
    }
    assert_eq!(&stock, Pool::default().stock());
    assert_eq!(
        l.seats.iter().filter(|p| p.hp > 0).count(),
        usize::from(l.alive)
    );
}

#[test]
fn all_shop_copies_are_conserved_through_merges_carousels_sales_and_exits() {
    for seed in 0..48 {
        let mut l = Lobby::new(seed);
        for r in 11..=87 {
            if l.alive == 1 {
                break;
            }
            if r % 10 == 0 || r % 10 > 7 || (15..21).contains(&r) {
                continue;
            }
            if carousel(r) {
                let (d, band) = l.draft(r);
                assert!(l.seats.iter().any(|p| p.hp > 0 && p.board == band));
                let hp = l.seats[0].hp;
                if hp > 0 {
                    let earlier = l.seats.iter().filter(|p| p.hp > 0 && p.hp < hp).count();
                    let same_or_earlier = l.seats.iter().filter(|p| p.hp > 0 && p.hp <= hp).count();
                    assert!((earlier + 1..=same_or_earlier).contains(&usize::from(d.pick)));
                }
            } else {
                l.prepare(r);
                inventory(&l);
                if r % 10 == 7 || r < 21 {
                    if r != 11 {
                        l.loot(r);
                    }
                } else {
                    let before = l.seats.each_ref().map(|p| p.hp);
                    l.fight(r / 10);
                    for (old, p) in before.into_iter().zip(&l.seats) {
                        assert!(p.hp <= old);
                        if old <= 0 {
                            assert_eq!(p.hp, old);
                        }
                    }
                }
            }
            inventory(&l);
        }
        l.places.sort_unstable();
        assert_eq!(l.places, [1, 2, 3, 4, 5, 6, 7, 8]);
    }
}

#[test]
fn low_hp_goes_first_and_an_odd_lobby_has_no_double_loss() {
    let mut l = Lobby::new(8);
    l.seats[7].hp = 0;
    l.alive = 7;
    for (i, p) in l.seats[..7].iter_mut().enumerate() {
        p.hp = 70 + i as i16;
    }
    let (d, _) = l.draft(44);
    assert_eq!((d.pick, d.wave(), d.groups()), (1, 1, 4));
    l.seats[0].hp = 98;
    assert_eq!(l.draft(54).0.wave(), 4);
    l.fight(5);
    assert!(l.seats[..7].iter().all(|p| p.streak.abs() == 1));
    assert_eq!(l.seats[7].streak, 0);
    assert_eq!(damage(2, 1), 2);
    assert_eq!(damage(4, 3), 11);
    assert_eq!(damage(5, 5), 15);
}

#[test]
fn independent_seats_reach_every_rank_and_wave_without_sampling_recorded_results() {
    let c = Corpus::default();
    let mut places = [0; 8];
    let mut waves = [0; 4];
    let mut duration = Vec::new();
    for seed in 0..512 {
        let p = c.simulate(seed, None);
        assert_eq!(p.standings[0], p.place);
        assert_eq!(p.elimination_delay.is_some(), p.place != 1);
        places[p.place as usize - 1] += 1;
        waves[p.drafts[0].wave() as usize - 1] += 1;
        duration.push(p.end);
        let mut prior = 0;
        let mut last_late = false;
        for e in &p.events {
            assert!(e.ds >= prior && e.ds < p.end, "seed={seed} {prior} {e:?}");
            assert!(!last_late || e.late);
            prior = e.ds;
            last_late = e.late;
        }
        for d in &p.drafts {
            let begin = p.events.iter().find(|e| e.round == d.round).unwrap();
            let next = p.events.iter().find(|e| e.round > d.round).unwrap();
            assert_eq!(begin.wave, d.wave());
            assert_eq!(next.ds - begin.ds, 110 + 60 * u32::from(d.groups()));
            assert!((1..=d.groups()).contains(&d.wave()));
        }
    }
    duration.sort_unstable();
    assert!((16_000..=22_000).contains(&duration[256]));
    assert!(places.iter().all(|&v| (30..100).contains(&v)), "{places:?}");
    assert!(waves.iter().all(|&v| (80..185).contains(&v)), "{waves:?}");
}

#[test]
fn opening_clock_and_camera_do_not_choose_a_winner() {
    let c = Corpus::default();
    for seed in 0..40 {
        let a = c.simulate(seed, None);
        let b = c.simulate(seed, Some(a.route));
        let same = c.simulate(seed, None);
        assert_ne!(a.route, b.route);
        assert_eq!(a.events, same.events);
        assert_eq!(a.standings, b.standings);
        assert_eq!(a.drafts, b.drafts);
        assert_eq!(a.end, same.end);
        let mut home = Board::default();
        for pair in a.events.windows(2) {
            if !pair[0].visit && !carousel(pair[0].round) {
                home = pair[0].board;
            }
            if pair[0].visit {
                assert!(!pair[1].visit);
                assert_eq!(pair[1].board, home);
            }
        }
    }
}
