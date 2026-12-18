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
    let mut out = String::from("static POOLS: &[&[Entry]]=&[");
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
