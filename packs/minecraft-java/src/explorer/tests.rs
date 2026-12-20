use super::*;
const DAY: Conditions = Conditions {
    tick: 3000,
    rain: false,
    storm: false,
};

#[test]
fn every_goal_is_reachable_by_adjacent_moves() {
    for a in (0..12).filter(|&n| valid_site(n)) {
        for b in (0..12).filter(|&n| valid_site(n)) {
            let mut p = a;
            for _ in 0..12 {
                if p == b {
                    break;
                }
                let n = step(p, b);
                assert!(EDGES[p as usize].contains(&n));
                p = n;
            }
            assert_eq!(p, b);
        }
    }
}

#[test]
fn from_empty_hands_to_shelter_iron_free_tools_and_camp() {
    for seed in 0..48 {
        let mut p = Explorer::new(if seed % 12 == 1 { 2 } else { (seed % 12) as u8 }, seed);
        let mut gathered = false;
        let mut mined = false;
        for _ in 0..160 {
            let prev = p.scene;
            p.next(DAY);
            assert!(p.valid(), "{p:?}");
            if p.scene != prev {
                assert!(EDGES[prev as usize].contains(&p.scene));
            }
            if p.task == Gather {
                gathered = true;
                assert!(forest(p.scene));
            }
            if p.task == Mine {
                mined = true;
                assert!(p.pick > 0 && p.bench && p.scene == 3);
            }
            if p.camp {
                break;
            }
        }
        assert!(
            gathered && mined && p.bench && p.house && p.stone && p.camp,
            "{p:?}"
        );
        let campsite = p.site();
        // A storm interrupts a trip. A roof belongs only to the visited home.
        for _ in 0..30 {
            if p.scene != p.home {
                break;
            }
            p.next(DAY);
        }
        assert_ne!(p.scene, p.home);
        let storm = Conditions {
            rain: true,
            storm: true,
            ..DAY
        };
        for _ in 0..30 {
            p.next(storm);
            if p.sheltered() {
                break;
            }
        }
        assert!(p.sheltered() && p.at_camp());
        assert_eq!(p.site(), campsite);
        for _ in 0..5 {
            p.next(DAY);
            if !p.sheltered() {
                break;
            }
        }
        assert!(!p.sheltered());
    }
}
#[test]
fn food_wear_and_resources_are_real_prerequisites() {
    let mut p = Explorer::new(2, 12);
    p.exert(800);
    assert_eq!(p.saturation, 5);
    p.exert(1);
    assert_eq!(p.saturation, 4);
    p.hunger = 15;
    p.apples = 0;
    p.next(DAY);
    assert_eq!(p.task, Forage);
    for _ in 0..5 {
        if p.task == Eat {
            break;
        }
        p.next(DAY);
    }
    assert_eq!(p.task, Eat);
    assert_eq!(p.apples, 1);
    p.next(DAY);
    assert_eq!((p.hunger, p.apples), (19, 0));
    p.scene = 3;
    p.pick = 1;
    p.task = Mine;
    p.next(DAY);
    assert_eq!((p.pick, p.cobble), (0, 1));
    assert!(!matches!(p.task, Mine | Coal));
}
