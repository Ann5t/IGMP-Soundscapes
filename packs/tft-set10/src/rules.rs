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

/// Effective panel counts, including the headliner's displayed bonus exactly once.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Hash)]
pub struct Board([u8; 26]);

impl Board {
    pub fn parse(row: &str) -> Self {
        let mut counts = Self::default();
        let mut bytes = row.as_bytes().iter().copied().peekable();
        while let Some(key) = bytes.next() {
            if key.is_ascii_uppercase() {
                let mut count = 0u8;
                while let Some(n) = bytes.next_if(u8::is_ascii_digit) {
                    count = count.saturating_mul(10).saturating_add(n - b'0');
                }
                counts.0[(key - b'A') as usize] = count;
            }
        }
        counts
    }

    pub fn count(self, k: u8) -> u8 {
        self.0[(k - b'A') as usize]
    }

    fn tier(self, k: u8) -> u8 {
        grade(k, self.count(k))
    }

    pub fn focus(self) -> u8 {
        (b'A'..=b'Z')
            .filter(|&k| self.count(k) > 0)
            .max_by_key(|&k| self.count(k))
            .unwrap_or_default()
    }

    /// The audible lead and the band used to resolve the backing are
    /// distinct. In the early bank only, the two observed low-tier hip-hop
    /// leads are absent even in loud parts of their respective stems.
    /// Do not promote a different lead or suppress the backing on that basis.
    pub fn audible(self, mut parts: Parts, late_bank: bool) -> Parts {
        let lead = parts[0];
        if !late_bank && matches!(lead, b'H' | b'T') && self.tier(lead) < 2 {
            parts[0] = 0;
        }
        parts
    }

    /// Shop snapshots only list active traits. Don't erase dormant voices
    /// merely because the snapshot stopped reporting them.
    pub(crate) fn with_dormant(mut self, prior: Self) -> Self {
        if self.focus() == prior.focus() {
            for k in b'A'..=b'Z' {
                if self.count(k) == 0 && prior.count(k) > 0 && prior.tier(k) == 0 {
                    self.0[(k - b'A') as usize] = prior.count(k);
                }
            }
        }
        self
    }
}

pub const INTRO: Parts = [0, b'0', 0];

/// Keep normal board edits separate from a round's temporary alternative.
/// A scout or carousel never competes for the home board's tie-breaks.
#[derive(Clone, Copy, Debug)]
pub struct Mix {
    pub board: Board,
    pub parts: Parts,
}

impl Default for Mix {
    fn default() -> Self {
        Self {
            board: Board::default(),
            parts: INTRO,
        }
    }
}

impl Mix {
    pub fn update(&mut self, board: Board, stage: u8) -> Parts {
        let parts = self.assign(board, stage);
        *self = Self { board, parts };
        parts
    }

    fn assign(&self, b: Board, stage: u8) -> Parts {
        let eligible = |k| b.count(k) > 0 && (stage >= 2 || b.tier(k) > 0);
        let mut out = INTRO;
        // Fixed order only breaks remaining ties. The specialist group is
        // better constrained than the ordering *within* the group.
        if stage >= 2 {
            out[0] = b"MUJPKTH"
                .iter()
                .rev()
                .copied()
                .filter(|&k| eligible(k))
                .max_by_key(|&k| (b"MUJ".contains(&k), b.tier(k)))
                .unwrap_or_default();
        }
        let chords = ROLES[1].iter().rev().copied().filter(|&k| eligible(k));
        let lead = out[0];
        let rank = |k| {
            let tier = b.tier(k);
            (
                tier,
                tier > 0 && k == lead,
                b.count(k),
                k == self.parts[1],
                !ROLES[0].contains(&k),
                k == b'T',
            )
        };
        let special = b"IS".iter().copied().find(|&k| eligible(k));
        let Some(c) = chords.clone().max_by_key(|&k| rank(k)) else {
            if stage >= 2 {
                out[2] = special.unwrap_or_default();
            }
            return out;
        };
        out[1] = c;
        if stage == 1 && b.tier(c) < 2 {
            return out;
        }
        let companion = chords
            .filter(|&k| k != c && (b.tier(k) > 0 || !ROLES[0].contains(&k)))
            .max_by_key(|&k| {
                // A newly arriving dormant pair can displace an equally
                // ranked filler. Keep the incumbent on subsequent rounds.
                let dormant = b.tier(k) == 0;
                (
                    b.tier(k),
                    b.count(k),
                    dormant && self.board.count(k) == 0,
                    dormant && self.parts[2] == k,
                    rank(k),
                )
            });
        out[2] = special
            .or_else(|| {
                companion.filter(|&other| {
                    ROLES[0].contains(&c)
                        && matches!(b.tier(c), 1 | 2)
                        && (b.tier(c) == 1 || b.tier(other) > 0)
                })
            })
            .unwrap_or(c);
        out
    }

    /// Round-only hypothesis. Keep complete backing pairs together. An
    /// inactive pair can fill empty space but cannot steal an active slot.
    pub fn pairs(&self) -> impl Iterator<Item = u8> + '_ {
        let c = self.parts[1];
        b"ABCDEF".iter().copied().filter(move |&k| {
            k != c
                && b"ABCDEF".contains(&c)
                && self.board.count(k) > 0
                && (self.board.tier(k) > 0) == (self.board.tier(c) > 0)
        })
    }

    /// A sustained alternative can replace the backing pair. In the
    /// short response the dedicated percussionist can keep playing.
    pub fn alternative(&self, chord: u8, brief: bool) -> Parts {
        let [lead, _, drums] = self.parts;
        let keep_drum = brief && matches!(drums, b'I' | b'S');
        [lead, chord, if keep_drum { drums } else { chord }]
    }

    /// Return the selected voices and, for a brief excursion, its duration
    /// in tenths of a second. Frequencies describe observations, not a
    /// recovered random generator or the identity of the next winner.
    pub(crate) fn at_round(&self, rng: &mut fastrand::Rng) -> (Parts, Option<u32>) {
        let ordinary = (self.parts, None);
        let n = self.pairs().count() as u64;
        if n == 0 {
            return ordinary;
        }
        let brief = if self.board.tier(self.parts[1]) == 0 {
            // Just three dormant examples. Draw all eligible pairs evenly.
            if rng.u64(0..=n) == n {
                return ordinary;
            }
            false
        } else {
            // 250 ms windows at 24 active contests. Counting only stable
            // sections would miss the three brief excursions entirely.
            match rng.u64(0..24) {
                0..6 => false,
                6..9 => true,
                _ => return ordinary,
            }
        };
        let chord = self.pairs().nth(rng.u64(0..n) as usize).unwrap();
        let next = self.alternative(chord, brief);
        let duration = brief.then_some(if next[2] == chord { 10 } else { 18 });
        (next, duration)
    }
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
            assert_eq!(Mix::default().update(Board::parse(board), 2)[0], k);
        }
    }
    #[test]
    fn gate() {
        assert_eq!(Mix::default().update(Board::parse("D3"), 1), [0, b'D', 0]);
        assert_eq!(
            Mix::default().update(Board::parse("D4"), 1),
            [0, b'D', b'D']
        );
        assert_eq!(Mix::default().update(Board::parse("C1H1P1"), 2), *b"PCC");
    }

    #[test]
    fn an_arriving_fill_is_retained_until_the_main_act_advances() {
        let mut m = Mix::default();
        for (row, expected) in [
            ("B1H1T3", *b"TTB"),
            ("B1D1T3", *b"TTD"),
            ("B1D1T3", *b"TTD"),
            ("D1T4", *b"TTT"),
        ] {
            assert_eq!(m.update(Board::parse(row), 2), expected);
        }
        assert_eq!(m.update(Board::parse("I1M1"), 4), *b"M0I");
        assert_eq!(m.update(Board::parse("J1S1"), 4), *b"J0S");
    }

    #[test]
    fn low_tier_lead_gate_is_local_to_the_early_bank_and_does_not_mute_other_bands() {
        for (row, early, late) in [
            ("C1H3", [0, b'H', b'C'], *b"HHC"),
            ("H4", [0, b'H', b'H'], *b"HHH"),
            ("H5", *b"HHH", *b"HHH"),
            ("B1H1T3", [0, b'T', b'B'], *b"TTB"),
            ("D1T4", *b"TTT", *b"TTT"),
            ("A5P1T2", [0, b'A', b'A'], *b"TAA"),
            ("A2H1K1", *b"KAA", *b"KAA"),
            ("C1H1P1", *b"PCC", *b"PCC"),
        ] {
            let board = Board::parse(row);
            let parts = Mix::default().update(board, 3);
            assert_eq!(board.audible(parts, false), early, "{row}");
            assert_eq!(board.audible(parts, true), late, "{row}");
        }
    }

    #[test]
    fn rollback_in_same_tier_restores_the_base_pair() {
        let mut m = Mix::default();
        m.update(Board::parse("C6E2"), 4);
        assert_eq!(m.pairs().collect::<Vec<_>>(), b"E");
        for row in ["C5E2", "C6E2", "C6E1", "C6E2"] {
            assert_eq!(m.update(Board::parse(row), 4), [0, b'C', b'C']);
        }
        assert_eq!(m.update(Board::parse("A1D2K2"), 2), *b"KDD");
        assert_eq!(m.pairs().collect::<Vec<_>>(), b"A");
        m.update(Board::parse("A1D2F1"), 2);
        assert_eq!(m.pairs().collect::<Vec<_>>(), b"AF");
        m.update(Board::parse("C6E1I1"), 6);
        assert_eq!(m.pairs().count(), 0);
    }

    #[test]
    fn active_contests_can_keep_a_specialist_for_only_the_short_change() {
        let mut m = Mix::default();
        assert_eq!(m.update(Board::parse("B1C6E2I1"), 5), [0, b'C', b'I']);
        let mut seen = [false; 3];
        for seed in 0..512 {
            let choice = m.at_round(&mut fastrand::Rng::with_seed(seed));
            match choice {
                ([0, b'C', b'I'], None) => seen[0] = true,
                ([0, b'E', b'I'], Some(_)) => seen[1] = true,
                ([0, b'E', b'E'], None) => seen[2] = true,
                _ => panic!("unexpected result {choice:?}"),
            }
        }
        assert!(seen.iter().all(|&x| x));
        assert_eq!(m.parts, [0, b'C', b'I']);
    }

    #[test]
    fn read_effective_counts_including_ten_without_moving_the_next_key() {
        let b = Board::parse("H10K3");
        assert_eq!((b.tier(b'H'), b.count(b'K')), (4, 3));
        let b = Board::parse("D5").with_dormant(Board::parse("D4J1E2"));
        assert_eq!(b, Board::parse("D5J1"));
    }
}
