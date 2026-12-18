//! Produce our original loop stems once at publication time.
use igmp_stage::rules::ROLES;
use std::io::{self, Write};
const BLOCK: usize = 2400;
type Audio = [f32; BLOCK];
// Original generated notes. No sample or melody from an existing game.
fn tone(out: &mut Audio, key: u8, role: usize, late: bool, frame: u64) {
    if key == 0 {
        return;
    }
    let tempo = if late { 180 } else { 140 };
    let mut noise = frame as u32 | 1;
    let color = (key % 7) as f32 / 7.;
    for (i, v) in out.iter_mut().enumerate() {
        let ticks = (frame + i as u64) * tempo;
        let beat = (ticks / 1440000) as usize;
        let phase = (ticks % 1440000) as f32 / 1440000.;
        let base = [
            130.8128, 174.614, 110., 146.832, 164.814, 110., 174.614, 195.998,
        ][beat / 4 % 8];
        let hz = match role {
            0 => [523.25, 659.25, 587.33, 880., 783.99, 659.25, 440., 392.]
                [(beat + key as usize) % 8],
            _ => base,
        };
        let tau = std::f32::consts::TAU;
        let t = phase * 60. / tempo as f32;
        let a = hz * t * tau;
        let gate = (phase * 40.).min(1.) * ((1. - phase) * 25.).min(1.);
        *v = gate
            * match role {
                0 => (a.sin() + color * 0.3 * (2. * a).sin()) * (1. - phase).powi(3) * 0.46,
                1 => {
                    let third = if matches!(beat / 4 % 8, 2..=5) {
                        1.189207
                    } else {
                        1.259921
                    };
                    let bell = [2., 3., third * 2., 1.5, 4., third * 2., 3., 2.]
                        [(beat + key as usize) % 8];
                    let swell = (phase * 6.).min(1.) * (1. - 0.65 * phase);
                    let pad = (a.sin() + 0.55 * (a * 1.5).sin() + 0.35 * (a * third).sin()) * swell;
                    (pad + 0.55 * (a * bell).sin() * (1. - phase).powi(3)) * 0.30
                }
                _ => {
                    noise = noise.wrapping_mul(1664525).wrapping_add(1013904223);
                    let hiss = (noise as i32 as f32 / 2147483648.) * (1. - phase).powi(12);
                    if beat.is_multiple_of(2) {
                        0.72 * ((72. - t * 55.) * t * tau).sin() * (1. - phase).powi(6)
                            + hiss * 0.13
                    } else {
                        hiss * (0.35 + 0.42 * color)
                    }
                }
            };
    }
}

fn main() -> io::Result<()> {
    let dir = std::path::PathBuf::from(std::env::args_os().nth(1).expect("output"));
    std::fs::create_dir_all(&dir)?;
    for (phase, late, bpm) in [("early", false, 140), ("late", true, 180)] {
        for (role, keys) in ROLES.iter().enumerate() {
            for key in keys.iter().copied().chain((role == 1).then_some(b'0')) {
                let mut output = io::BufWriter::new(std::fs::File::create(
                    dir.join(format!("demo-{phase}-{}-{role}.pcm", key as char)),
                )?);
                let frames = (32usize * 1440000).div_ceil(bpm);
                for start in (0..frames).step_by(BLOCK) {
                    let mut block = [0.; BLOCK];
                    tone(&mut block, key, role, late, start as u64);
                    for sample in block.into_iter().take(frames - start) {
                        output.write_all(&((sample * 32767.) as i16).to_le_bytes())?;
                    }
                }
                output.flush()?;
            }
        }
    }
    Ok(())
}
