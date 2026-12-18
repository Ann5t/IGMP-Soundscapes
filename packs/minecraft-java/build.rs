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

fn main() {
    println!("cargo::rerun-if-changed=rules/pools.tsv");
    println!("cargo::rerun-if-changed=rules/levels.tsv");
    println!("cargo::rerun-if-changed=rules/special.tsv");
    println!("cargo::rerun-if-changed=rules/layers.tsv");
    println!("cargo::rerun-if-changed=rules/titles.tsv");
    // A song can have different object hashes across game versions.
    // Preserve sorted IDs for the guest's binary search.
    let titles: BTreeMap<_, _> = include_str!("rules/titles.tsv")
        .lines()
        .map(|row| row.split_once(' ').expect("track id and title"))
        .collect();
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
        let gain = playback_gain(id, s, c.next().unwrap().parse().unwrap());
        assert!(g < 12 && s < 29 && weight > 0 && gain.is_finite() && gain >= 0.0);
        if s < 12 {
            assert!(
                titles.get(id).is_some_and(|name| !name.is_empty()),
                "missing title for {id}"
            );
        }
        unique[g].insert(id, (s < 12, size));
        write!(
            pools.get_mut(g * 29 + usize::from(s)).unwrap(),
            "Entry{{id:{id:?},weight:{weight},gain:{gain:?}}},"
        )
        .unwrap();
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
        let gain = playback_gain(id, 0, fields[5].parse().unwrap());
        assert!(size > 0 && weight > 0 && gain.is_finite() && gain > 0.);
        write!(
            &mut extra[g * SCORES + s],
            "Entry{{id:{id:?},weight:{weight},gain:{gain:?}}},"
        )
        .unwrap();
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
        list.sort_by_key(|&(_, key)| key);
        let music = list.partition_point(|e| !e.1.0);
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
