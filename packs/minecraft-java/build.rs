//! Compile the release tables once. A guest must not parse thousands of rows on Open.
use std::{collections::BTreeMap, fmt::Write, fs, path::PathBuf};
// Scalar RMS / true sample maximum measured offline from verified files.
// Preserve dynamics within tracks, reduce level jumps and leave mixing headroom.
static LEVELS: std::sync::LazyLock<BTreeMap<&'static str, (f32, f32)>> =
    std::sync::LazyLock::new(|| {
        include_str!("rules/levels.tsv")
            .lines()
            .map(|line| {
                let mut fields = line.split_ascii_whitespace();
                (
                    fields.next().unwrap(),
                    (
                        fields.next().unwrap().parse().unwrap(),
                        fields.next().unwrap().parse().unwrap(),
                    ),
                )
            })
            .collect()
    });
fn playback_gain(id: &str, scene: u8, base: f32) -> f32 {
    let Some(&(rms, peak)) = LEVELS.get(id) else {
        return base;
    };
    if scene >= 12 {
        return base;
    }
    let adjust = (0.039 / (base * rms).max(0.00001)).sqrt().clamp(0.55, 1.18);
    (base * adjust).min(0.76 / peak.max(0.001)).min(1.)
}

// A verified pair is one draw. Only the primary enters the download queue.
// The other encoding remains usable from a previous install or local game.
type Recordings<'a> = BTreeMap<&'a str, (&'a str, &'a str)>;

fn entry<'a>(
    dest: &mut String,
    pairs: &Recordings<'a>,
    id: &'a str,
    scene: u8,
    weight: u32,
    base: f32,
) -> &'a str {
    let (id, alternate) = if scene < 12
        && let Some(&(primary, spare)) = pairs.get(id)
    {
        (primary, Some((spare, playback_gain(spare, scene, base))))
    } else {
        (id, None)
    };
    let gain = playback_gain(id, scene, base);
    assert!(weight > 0 && gain.is_finite() && gain >= 0.);
    write!(
        dest,
        "Entry{{id:{id:?},weight:{weight},gain:{gain:?},alternate:{alternate:?}}},"
    )
    .unwrap();
    id
}

fn player_table() {
    println!("cargo::rerun-if-changed=rules/actions.tsv");
    let mut banks = BTreeMap::<&str, [Vec<(&str, f32)>; 3]>::new();
    for line in include_str!("rules/actions.tsv").lines() {
        let fields: Vec<_> = line.split_ascii_whitespace().collect();
        let [bank, key, digest, size, gain] = fields.as_slice() else {
            panic!("invalid action")
        };
        let bank: usize = bank.parse().unwrap();
        assert!(key.bytes().all(|c| c.is_ascii_uppercase()));
        assert_eq!(digest.len(), 40);
        assert!(digest.bytes().all(|c| c.is_ascii_hexdigit()) && size.parse::<u64>().unwrap() > 0);
        let gain: f32 = gain.parse().unwrap();
        assert!(gain > 0. && gain <= 1.);
        banks.entry(key).or_default()[bank].push((digest, gain));
    }
    let mut out = String::new();
    for (key, variants) in banks {
        writeln!(out, "const {key}:Sound=Sound([").unwrap();
        for pool in variants {
            assert!(!pool.is_empty() && pool.len() < 16);
            writeln!(out, "&{pool:?},").unwrap();
        }
        out.push_str("]);\n");
    }
    fs::write(
        PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("actions.rs"),
        out,
    )
    .unwrap();
}

fn main() {
    player_table();
    println!("cargo::rerun-if-changed=rules/pools.tsv");
    println!("cargo::rerun-if-changed=rules/levels.tsv");
    println!("cargo::rerun-if-changed=rules/special.tsv");
    println!("cargo::rerun-if-changed=rules/layers.tsv");
    println!("cargo::rerun-if-changed=rules/titles.tsv");
    println!("cargo::rerun-if-changed=rules/recordings.tsv");
    // A song can have different object hashes across game versions.
    // Preserve sorted IDs for the guest's binary search.
    let titles: BTreeMap<_, _> = include_str!("rules/titles.tsv")
        .lines()
        .map(|row| row.split_once(' ').expect("track id and title"))
        .collect();
    let mut pairs = Recordings::new();
    for row in include_str!("rules/recordings.tsv").lines() {
        let mut fields = row.split_ascii_whitespace();
        let primary = fields.next().unwrap();
        let spare = fields.next().unwrap();
        let high: u32 = fields.next().unwrap().parse().unwrap();
        let low: u32 = fields.next().unwrap().parse().unwrap();
        assert!(high > low && low > 0 && fields.next().is_none());
        assert_eq!(titles[primary], titles[spare]);
        for id in [primary, spare] {
            assert!(LEVELS.contains_key(id));
            assert!(pairs.insert(id, (primary, spare)).is_none());
        }
    }
    let mut sizes = BTreeMap::new();
    let mut pools = vec![String::new(); 12 * 29];
    let mut unique = vec![BTreeMap::new(); 12];
    for line in include_str!("rules/pools.tsv").lines() {
        let mut c = line.split_ascii_whitespace();
        let g: usize = c.next().unwrap().parse().unwrap();
        let s: u8 = c.next().unwrap().parse().unwrap();
        let id = c.next().unwrap();
        assert!(id.len() == 40 && id.bytes().all(|b| b.is_ascii_hexdigit()));
        let size: u64 = c.next().unwrap().parse().unwrap();
        let weight: u32 = c.next().unwrap().parse().unwrap();
        let base = c.next().unwrap().parse().unwrap();
        assert!(g < 12 && s < 29 && size > 0);
        if s < 12 {
            assert!(
                titles.get(id).is_some_and(|name| !name.is_empty()),
                "missing title for {id}"
            );
        }
        sizes.insert(id, size);
        let chosen = entry(
            &mut pools[g * 29 + usize::from(s)],
            &pairs,
            id,
            s,
            weight,
            base,
        );
        unique[g].insert(chosen, s < 12);
    }
    // Creative mode includes the ordinary game event as well as its six
    // exclusive songs. Keep the special queues out of default prefetch.
    const SCORES: usize = 11;
    let mut extra = vec![String::new(); 13 * SCORES];
    for group in 0..13 {
        let ordinary = if group == 12 { 4 } else { group };
        extra[group * SCORES].push_str(&pools[ordinary * 29]);
    }
    for row in include_str!("rules/special.tsv").lines() {
        let fields: Vec<_> = row.split_ascii_whitespace().collect();
        assert_eq!(fields.len(), 6);
        let g: usize = fields[0].parse().unwrap();
        let s: usize = fields[1].parse().unwrap();
        let id = fields[2];
        assert!(
            g < 13 && s < SCORES && id.len() == 40 && id.bytes().all(|b| b.is_ascii_hexdigit())
        );
        assert!(titles.contains_key(id) && LEVELS.contains_key(id));
        let size: u64 = fields[3].parse().unwrap();
        let weight: u32 = fields[4].parse().unwrap();
        let base: f32 = fields[5].parse().unwrap();
        assert!(size > 0 && base > 0.);
        sizes.insert(id, size);
        entry(&mut extra[g * SCORES + s], &pairs, id, 0, weight, base);
    }
    let mut layers = vec![String::new(); 2 * 16];
    for row in include_str!("rules/layers.tsv").lines() {
        let fields: Vec<_> = row.split_ascii_whitespace().collect();
        assert_eq!(fields.len(), 7);
        let epoch: usize = fields[0].parse().unwrap();
        let kind: usize = fields[1].parse().unwrap();
        let id = fields[2];
        assert!(
            epoch < 2 && kind < 16 && id.len() == 40 && id.bytes().all(|b| b.is_ascii_hexdigit())
        );
        let weight: u32 = fields[4].parse().unwrap();
        let volume: f32 = fields[5].parse().unwrap();
        let pitch: f32 = fields[6].parse().unwrap();
        assert!(weight > 0 && (0.25..=4.).contains(&pitch) && (0.0..=1.).contains(&volume));
        let looping = matches!(kind, 0 | 4 | 7 | 10 | 13);
        let ceiling = if looping { 0.055 } else { 0.085 };
        let (_, peak) = LEVELS[id];
        // Same bus as rain, with a precomputed peak cap so long sounds stream.
        let gain = (0.23 * volume).min(ceiling / peak.max(0.001));
        write!(
            &mut layers[epoch * 16 + kind],
            "Layer{{id:{id:?},weight:{weight},gain:{gain:?},pitch:{pitch:?}}},"
        )
        .unwrap();
    }
    let mut out = format!("const SCORES:usize={SCORES};\nstatic LAYERS:&[&[Layer]]=&[");
    for layer in layers {
        assert!(!layer.is_empty());
        writeln!(out, "&[{layer}],").unwrap();
    }
    out.push_str("];\nstatic SPECIAL: &[&[Entry]]=&[");
    for songs in extra {
        assert!(!songs.is_empty());
        writeln!(out, "&[{songs}],").unwrap();
    }
    out.push_str("];\nstatic POOLS: &[&[Entry]]=&[");
    for p in pools {
        writeln!(out, "&[{p}],").unwrap();
    }
    out.push_str("];\nstatic QUEUES:&[(&[&str],usize)]=&[");
    for group in unique {
        let mut list: Vec<_> = group.into_iter().collect();
        list.sort_by_key(|&(id, song)| (song, sizes[id]));
        let music = list.partition_point(|e| !e.1);
        let ids = list.into_iter().map(|e| e.0).collect::<Vec<_>>();
        writeln!(out, "(&{ids:?},{music}),").unwrap();
    }
    out.push_str("];\nstatic TITLES: &[(&str,&str)]=&[");
    for (id, title) in titles {
        writeln!(out, "({id:?},{title:?}),").unwrap();
    }
    out.push_str("];\n");
    fs::write(
        PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("tables.rs"),
        out,
    )
    .unwrap();
}
