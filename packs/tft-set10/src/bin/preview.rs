//! Original audition material, synthesized entirely on the build machine.
//! Independent parts share harmony, bar positions and the exact loop period.
use igmp_stage::{Bridge, rules::ROLES};
use std::{
    f32::consts::TAU,
    io::{self, Write},
    path::Path,
};

const RATE: usize = 48_000;
// Bass, third, fifth, upper colour. The last early bar leads into the first.
// 28 @ 140 and 32 @ 180 both span an integral number of PCM samples.
const CHORDS: [[u8; 4]; 8] = [
    [40, 43, 47, 54],
    [36, 40, 43, 47],
    [43, 47, 50, 57],
    [38, 42, 45, 52],
    [45, 48, 52, 55],
    [36, 40, 43, 50],
    [35, 38, 42, 45],
    [38, 42, 45, 47],
];

fn samples(beats: usize, bpm: usize) -> usize {
    (beats * RATE * 60 + bpm / 2) / bpm
}

fn noise(seed: &mut u32) -> f32 {
    *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
    (*seed as i32 as f32) / 2147483648.0
}

struct Loop {
    audio: Vec<f32>,
    bpm: usize,
    seed: u32,
}
impl Loop {
    fn position(&self, step: usize) -> usize {
        samples(step, self.bpm * 4)
    }
    // Add a softly gated partial. Release tails wrap into the start of the
    // loop, rather than ending all instruments at a hard cut.
    fn note(&mut self, step: usize, len: usize, pitch: u8, gain: f32, bright: f32) {
        let start = self.position(step);
        let frames = self.position(step + len) - start;
        let inc = TAU * 440. * 2f32.powf((pitch as f32 - 69.) / 12.) / RATE as f32;
        let n = self.audio.len();
        for i in 0..frames {
            let x = i as f32 / frames as f32;
            let attack = (i as f32 / ((0.038 - 0.033 * bright) * RATE as f32)).min(1.);
            let env = attack * (1. - x) * (1. - x * bright);
            let phase = i as f32 * inc;
            let tone = phase.sin()
                + bright * (1. - x) * (0.38 * (2. * phase).sin() + 0.2 * (3. * phase).sin());
            self.audio[(start + i) % n] += tone * env * gain;
        }
    }

    fn melody(&mut self, bar: usize, key: u8) {
        let (steps, line, bright): (&[_], &[_], _) = match key {
            b'J' => (&[0, 3, 6, 10, 13], &[1, 3, 2, 1, 0], 0.36),
            b'U' => (&[0, 2, 5, 7, 8, 11, 14], &[3, 2, 1, 3, 0, 1, 2], 0.96),
            b'M' => (&[0, 5, 9, 14], &[0, 2, 3, 1], 0.44),
            b'H' => (&[0, 6, 8, 11], &[1, 0, 2, 3], 0.66),
            b'T' => (&[2, 5, 8, 14], &[2, 1, 0, 1], 0.80),
            b'P' => (&[0, 3, 4, 8, 10, 12], &[0, 2, 3, 2, 1, 0], 0.90),
            _ => (&[0, 4, 7, 11, 12], &[2, 3, 1, 0, 1], 0.52),
        };
        for (i, &step) in steps.iter().enumerate() {
            let note = line[(i + bar / 2) % line.len()];
            let length = steps.get(i + 1).copied().unwrap_or(17) - step;
            let down = if key == b'H' || CHORDS[bar][note] >= 54 {
                12
            } else {
                0
            };
            let pitch = CHORDS[bar][note] + 24 - down;
            let gain = if i == 0 { 0.6 } else { 0.45 };
            self.note(bar * 16 + step, length + 2, pitch, gain, bright);
            self.note(
                bar * 16 + step + 3,
                length + 1,
                pitch,
                gain * 0.17,
                bright * 0.5,
            );
        }
    }

    // The opening can play almost by itself for two minutes. Let a
    // quiet piano figure develop over eight passes of the same changes.
    fn intro(&mut self, bar: usize, cycle: usize) {
        let chord = CHORDS[bar % cycle];
        let pass = bar / cycle;
        let start = bar * 16;
        let notes: &[usize] = match pass {
            0 | 7 => &[0, 8],
            1 | 5 => &[0, 6, 12],
            2 | 4 => &[2, 5, 8, 14],
            3 => &[0, 3, 6, 10, 12],
            _ => &[0, 4, 10],
        };
        for (i, &pitch) in chord.iter().enumerate() {
            self.note(start + i, 20 - i, pitch + 12, 0.18, 0.05);
        }
        self.note(start, 17, chord[0], 0.38, 0.24);
        for (i, &step) in notes.iter().enumerate() {
            let pitch = chord[(bar + i + pass % 3) % 4] + 24;
            let gain = if i == 0 { 0.46 } else { 0.30 };
            self.note(start + step, 11, pitch, gain, 0.56);
            self.note(start + step, 3, pitch + 12, gain * 0.18, 0.97);
            self.note(start + step + 3, 10, pitch, gain * 0.17, 0.16);
        }
    }

    fn harmony(&mut self, bar: usize, key: u8) {
        let chord = CHORDS[bar];
        let start = bar * 16;
        let (pulses, bright): (&[usize], f32) = match key {
            b'A' => (&[0, 2, 4, 6, 8, 10, 12, 14], 0.98),
            b'B' => (&[0, 3, 6, 8, 10, 12, 14], 0.85),
            b'C' => (&[0, 4, 8, 12], 0.61),
            b'D' => (&[2, 6, 10, 14], 0.63),
            b'E' => (&[0, 7, 12], 0.43),
            b'F' => (&[0, 2, 6, 8, 10, 14], 0.93),
            b'H' => (&[0, 6, 10], 0.47),
            b'K' => (&[0, 4, 7, 12], 0.54),
            b'P' => (&[0, 3, 4, 6, 8, 11, 12], 0.84),
            _ => (&[0, 5, 8, 11, 14], 0.7),
        };
        for &p in &chord {
            self.note(start, 19, p + 12, 0.22, bright * 0.35);
        }
        for i in 0..2 {
            self.note(start + i * 8, 9, chord[0], 0.37, 0.4);
        }
        for (i, &beat) in pulses.iter().enumerate() {
            let pitch = chord[(i + bar) % 4] + 12;
            self.note(start + beat, 5, pitch, 0.36, bright);
            if key == b'D' || key == b'B' {
                self.note(start + beat, 3, chord[2] + 12, 0.29, bright);
            }
        }
    }

    fn drums(&mut self, bar: usize, key: u8) {
        // Sixteenth-note patterns. Kits differ in onset, decay and colour.
        let (kick, snare, hat): (u16, u16, u16) = match key {
            b'A' => (0x1141, 0x1010, 0x5555),
            b'B' => (0x4545, 0x1010, 0x7777),
            b'C' => (0x0101, 0x1010, 0x4444),
            b'D' => (0x1111, 0x1010, 0x4545),
            b'E' => (0x0841, 0x0100, 0x5555),
            b'F' => (0x1111, 0x1010, 0xcccc),
            b'H' => (0x0421, 0x0100, 0x5575),
            b'I' => (0x2525, 0x4080, 0xaaaa),
            b'K' => (0x0141, 0x1010, 0x4455),
            b'P' => (0x5555, 0x1010, 0x5555),
            b'S' => (0x1311, 0x1210, 0xeeee),
            _ => (0x0485, 0x1010, 0x5d55),
        };
        let n = self.audio.len();
        for step in 0..16 {
            let start = self.position(bar * 16 + step);
            let flag = 1 << step;
            let mut last = 0.;
            let hit = snare & flag != 0 || (bar % 4 == 3 && step == 15);
            for i in 0..RATE / 4 {
                let x = i as f32 / (RATE / 4) as f32;
                let t = x * 0.25;
                let v = noise(&mut self.seed);
                let mut sound = 0.;
                if kick & flag != 0 {
                    sound += 0.81
                        * (TAU * (51. * t + 2.4 * (1. - (-50. * t).exp()))).sin()
                        * (1. - x).powi(4);
                }
                if hit {
                    sound += (v * 0.45 + 0.27 * (TAU * 177. * t).sin()) * (1. - x).powi(5);
                }
                if hat & flag != 0 {
                    sound += (v - last) * 0.13 * (1. - x).powi(if step % 4 == 2 { 9 } else { 22 });
                }
                last = v;
                self.audio[(start + i) % n] += sound * (i as f32 / 16.).min(1.);
            }
        }
    }
}

fn render(late: bool, role: usize, key: u8) -> Vec<f32> {
    let (cycle, bpm) = if late { (8, 180) } else { (7, 140) };
    let bars = if !late && key == b'0' {
        8 * cycle
    } else {
        cycle
    };
    let mut track = Loop {
        audio: vec![0.; samples(bars * 4, bpm)],
        bpm,
        seed: key as u32 + 1,
    };
    for bar in 0..bars {
        match role {
            0 => track.melody(bar, key),
            1 if key == b'0' => track.intro(bar, cycle),
            1 => track.harmony(bar, key),
            _ => track.drums(bar, key),
        }
    }
    track.audio
}

// Three short original links between tempo grids. The pitch sweep and
// transient decay have no dependency on a user's optional stems.
fn link(bridge: Bridge) -> Vec<f32> {
    let mut seed = 1;
    let n = bridge.samples() as usize * RATE / 24_000;
    let (root, slope) = match bridge {
        Bridge::Enter => (164.81, 82.4),
        Bridge::Return => (246.94, -82.4),
        Bridge::Tempo => (110., 110.),
    };
    (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let x = i as f32 / n as f32;
            let a = TAU * t * (root + 0.5 * x * slope);
            let hit = (1. - (x * 4.).fract()).powi(4);
            let env = (t * 65.).min(1.) * ((1. - x) * 12.).min(1.);
            env * (0.24 * (a.sin() + 0.4 * (1.5 * a).sin()) * (1. - x)
                + 0.16 * (TAU * t * 82.4069).sin() * (0.25 + hit)
                + noise(&mut seed) * 0.11 * (hit + x * x))
        })
        .collect()
}

fn write_pcm(path: &Path, audio: &[f32], rms: f32) -> io::Result<()> {
    let energy = audio.iter().map(|a| f64::from(*a).powi(2)).sum::<f64>();
    let peak = audio.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    let gain = (rms / (energy / audio.len() as f64).sqrt() as f32).min(0.60 / peak);
    let mut file = io::BufWriter::new(std::fs::File::create(path)?);
    for value in audio {
        file.write_all(&((value * gain * 32767.) as i16).to_le_bytes())?;
    }
    file.flush()
}

fn main() -> io::Result<()> {
    let dir = std::path::PathBuf::from(std::env::args_os().nth(1).expect("output"));
    std::fs::create_dir_all(&dir)?;
    for (name, late) in [("early", false), ("late", true)] {
        for (role, keys) in ROLES.iter().enumerate() {
            for key in keys.iter().copied().chain((role == 1).then_some(b'0')) {
                let path = dir.join(format!("demo-{name}-{}-{role}.pcm", key as char));
                write_pcm(&path, &render(late, role, key), [0.118, 0.148, 0.109][role])?;
            }
        }
    }
    for bridge in Bridge::ALL {
        write_pcm(
            &dir.join(format!("{}.pcm", bridge.asset())),
            &link(bridge),
            0.133,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn all_original_parts_have_distinct_signals_and_an_integral_loop() {
        let mut signals = HashSet::new();
        for (late, beats, bpm) in [(false, 28, 140), (true, 32, 180)] {
            for (role, keys) in ROLES.iter().enumerate() {
                for key in keys.iter().copied().chain((role == 1).then_some(b'0')) {
                    let audio = render(late, role, key);
                    let repeats = if !late && key == b'0' { 8 } else { 1 };
                    assert_eq!(audio.len() * bpm, repeats * beats * RATE * 60);
                    assert!(audio.iter().all(|v| v.is_finite()));
                    let sample: Vec<_> = audio
                        .iter()
                        .step_by(227)
                        .map(|x| (x * 4096.) as i32)
                        .collect();
                    assert!(sample.iter().any(|v| v.abs() > 128));
                    assert!(signals.insert(sample), "{late} {role} {key}");
                    if repeats > 1 {
                        let mut sections = HashSet::new();
                        for part in audio.chunks_exact(audio.len() / repeats) {
                            let id: Vec<_> =
                                part.iter().step_by(503).map(|x| x.to_bits()).collect();
                            assert!(sections.insert(id));
                        }
                    }
                }
            }
        }
        assert_eq!(signals.len(), 60);
        for bridge in Bridge::ALL {
            let clip = link(bridge);
            assert_eq!(clip.len() as u64, bridge.samples() * RATE as u64 / 24_000);
            assert_eq!(clip[0], 0.);
            assert!(clip.last().unwrap().abs() < 0.001);
            assert!(clip.iter().any(|x| x.abs() > 0.1));
        }
    }
}
