//! Partial order hypotheses. They are deliberately independent of recordings.
pub type Parts = [u8; 3];
pub const ROLES: [&[u8]; 3] = [b"HJKMPTU", b"ABCDEFHKPT", b"ABCDEFHIKPST"];
pub fn grade(k: u8, n: u8) -> u8 {
    let cuts: &[u8] = match k {
        b'J' => &[2, 3, 4],
        b'U' => &[1, 2, 3, 4],
        b'M' | b'I' | b'S' => &[1],
        b'K' | b'P' | b'H' => &[3, 5, 7, 10],
        b'C' => &[3, 5, 7],
        b'T' => &[2, 4, 6, 9],
        b'F' => &[2, 3, 4, 5],
        b'D' => &[3, 4, 5, 6],
        _ => &[2, 4, 6],
    };
    cuts.iter().filter(|&&x| n >= x).count() as u8
}
pub fn select(board: &str, stage: u8, previous: Parts, variation: bool) -> Parts {
    let mut counts = [0u8; 26];
    for v in board.as_bytes().as_chunks::<2>().0 {
        if v[0].is_ascii_uppercase() && v[1].is_ascii_digit() {
            counts[(v[0] - b'A') as usize] = v[1] - b'0';
        }
    }
    let n = |k: u8| counts[(k - b'A') as usize];
    let g = |k| grade(k, n(k));
    let eligible = |k| n(k) > 0 && (stage >= 2 || g(k) > 0);
    let mut out = [0, b'0', 0];
    // Specialist melodies first; observed same-tier ties only partially order these keys.
    let lead = b"MUJPKTH"
        .iter()
        .copied()
        .filter(|&k| eligible(k))
        .max_by_key(|&k| {
            (
                b"MUJ".contains(&k),
                g(k),
                std::cmp::Reverse(b"MUJPKTH".iter().position(|&x| x == k)),
            )
        });
    if stage >= 2 {
        out[0] = lead.unwrap_or_default();
    }
    let mut chords = ROLES[1]
        .iter()
        .copied()
        .filter(|&k| eligible(k))
        .collect::<Vec<_>>();
    // At equal active tiers, let the melody owner take harmony. With
    // no active origin, prefer a non-lead part to fill the gap.
    chords.sort_by_key(|&k| {
        std::cmp::Reverse((
            g(k),
            g(k) > 0 && out[0] == k,
            n(k),
            previous[1] == k,
            !ROLES[0].contains(&k),
            k == b'T',
        ))
    });
    let Some(&base) = chords.first() else {
        return out;
    };
    let alt = chords
        .iter()
        .copied()
        .find(|&k| k != base && g(k) == g(base).min(1));
    let c = if variation { alt.unwrap_or(base) } else { base };
    out[1] = c;
    if stage == 1 && g(c) < 2 {
        return out;
    }
    let special = b"IS".iter().copied().find(|&k| eligible(k));
    let companion = chords
        .iter()
        .copied()
        .find(|&k| k != c && (g(k) > 0 || !ROLES[0].contains(&k)));
    out[2] = if variation && c != base {
        c
    } else if let Some(k) = special {
        k
    } else if let Some(k) = companion.filter(|other| {
        g(c) > 0 && g(c) < 3 && ROLES[0].contains(&c) && (g(c) == 1 || g(*other) > 0)
    }) {
        k
    } else {
        c
    };
    out
}
pub fn name(k: u8) -> &'static str {
    match k {
        b'A' => "8比特",
        b'B' => "朋克",
        b'C' => "乡村",
        b'D' => "迪斯科",
        b'E' => "EMO",
        b'F' => "EDM",
        b'H' => "心之钢",
        b'I' => "大触",
        b'J' => "爵士",
        b'K' => "K/DA",
        b'M' => "戏命师",
        b'P' => "五杀",
        b'S' => "DJ",
        b'T' => "真实伤害",
        b'U' => "高能流行",
        b'0' => "序曲",
        _ => "–",
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn observed_leads() {
        for (board, k) in [
            ("K1H1", b'K'),
            ("J1K1", b'J'),
            ("J1P1", b'J'),
            ("P1T1", b'P'),
            ("P1T2", b'T'),
            ("H6P3", b'H'),
            ("M1T6", b'M'),
            ("U1J1", b'U'),
            ("H1P1", b'P'),
        ] {
            assert_eq!(select(board, 2, [0; 3], false)[0], k);
        }
    }
    #[test]
    fn gate() {
        assert_eq!(select("D3", 1, [0; 3], false), [0, b'D', 0]);
        assert_eq!(select("D4", 1, [0; 3], false), [0, b'D', b'D']);
        assert_eq!(select("C1H1P1", 2, [0; 3], false), *b"PCC");
    }
}
