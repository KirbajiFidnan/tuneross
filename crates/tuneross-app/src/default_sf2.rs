//! Built-in starter SoundFont (.sf2) with 12 distinct harmonically-shaped instruments
//! (Piano, Electric Piano, Church Organ, Dark Synth Bass, Violin, Gothic Cello, Strings,
//! Choir Aahs, Voice Oohs / Humming, Square Lead, Saw Lead, Percussion) so Tuneross makes
//! great music out of the box with zero setup.

use std::f32::consts::TAU;
use tuneross_core::{build_synthetic_sf2, SyntheticPresetSpec};

fn synth_additive(
    freq: f32,
    sr: u32,
    cycles: usize,
    harmonics: &[(f32, f32)],
) -> Vec<i16> {
    let period = (sr as f32 / freq).round() as usize;
    let len = (period * cycles).max(2048);
    let mut raw = Vec::with_capacity(len);
    let mut max_v = 1e-5f32;
    for i in 0..len {
        let phase = (i as f32 / period as f32) * TAU;
        let mut s = 0.0f32;
        for &(mult, amp) in harmonics {
            s += (phase * mult).sin() * amp;
        }
        max_v = max_v.max(s.abs());
        raw.push(s);
    }
    raw.into_iter()
        .map(|s| ((s / max_v) * 24_000.0).clamp(-32_000.0, 32_000.0) as i16)
        .collect()
}

fn synth_drum_pulse(sr: u32) -> Vec<i16> {
    let len = (sr as usize) / 4; // 0.25s punchy kick/perc base
    let mut out = Vec::with_capacity(len);
    let mut phase = 0.0f32;
    let mut lcg: u32 = 0x1234_5678;
    for i in 0..len {
        let t = i as f32 / sr as f32;
        let f = 55.0 + 140.0 * (-t * 28.0).exp();
        phase += TAU * f / sr as f32;
        lcg = lcg.wrapping_mul(1664525).wrapping_add(1013904223);
        let noise = ((lcg >> 16) as f32 / 32768.0) - 1.0;
        let env = (-t * 14.0).exp();
        let click = (-t * 90.0).exp() * noise * 0.25;
        let s = (phase.sin() * env + click) * 26_000.0;
        out.push(s.clamp(-32_000.0, 32_000.0) as i16);
    }
    out
}

/// Builds the embedded default SoundFont bytes once at startup.
pub fn build_default_gm_sf2() -> Vec<u8> {
    let sr = 44_100;
    let piano = synth_additive(261.63, sr, 40, &[(1.0, 1.0), (2.0, 0.55), (3.0, 0.28), (4.0, 0.14), (5.0, 0.07), (6.0, 0.03)]);
    let epiano = synth_additive(261.63, sr, 40, &[(1.0, 1.0), (2.0, 0.22), (3.0, 0.35), (7.0, 0.09)]);
    let organ = synth_additive(261.63, sr, 40, &[(0.5, 0.5), (1.0, 1.0), (1.5, 0.35), (2.0, 0.8), (3.0, 0.55), (4.0, 0.45), (6.0, 0.25), (8.0, 0.2)]);
    let synth_bass = synth_additive(110.0, sr, 24, &[(1.0, 1.0), (2.0, 0.72), (3.0, 0.48), (4.0, 0.36), (5.0, 0.25), (6.0, 0.18), (7.0, 0.12), (8.0, 0.08)]);
    let violin = synth_additive(440.0, sr, 60, &[(1.0, 0.8), (2.0, 1.0), (3.0, 0.65), (4.0, 0.38), (5.0, 0.22), (6.0, 0.14)]);
    let cello = synth_additive(130.81, sr, 28, &[(1.0, 1.0), (2.0, 0.85), (3.0, 0.62), (4.0, 0.32), (5.0, 0.16), (6.0, 0.09)]);
    let strings = synth_additive(261.63, sr, 48, &[(1.0, 1.0), (1.005, 0.45), (2.0, 0.6), (2.008, 0.3), (3.0, 0.35), (4.0, 0.2)]);
    let choir = synth_additive(261.63, sr, 44, &[(1.0, 0.9), (2.0, 0.65), (3.0, 0.75), (4.0, 0.35), (5.0, 0.12)]);
    let humming = synth_additive(261.63, sr, 44, &[(1.0, 1.0), (2.0, 0.32), (3.0, 0.14), (4.0, 0.04)]);
    let sq_lead = synth_additive(440.0, sr, 50, &[(1.0, 1.0), (3.0, 0.33), (5.0, 0.2), (7.0, 0.14), (9.0, 0.1)]);
    let saw_lead = synth_additive(440.0, sr, 50, &[(1.0, 1.0), (2.0, 0.5), (3.0, 0.33), (4.0, 0.25), (5.0, 0.2), (6.0, 0.16), (7.0, 0.14), (8.0, 0.12)]);
    let drums = synth_drum_pulse(sr);

    build_synthetic_sf2(&[
        SyntheticPresetSpec { name: "Grand Piano", bank: 0, preset: 0, root_key: 60, sample_rate: sr, samples: piano },
        SyntheticPresetSpec { name: "Electric Piano", bank: 0, preset: 4, root_key: 60, sample_rate: sr, samples: epiano },
        SyntheticPresetSpec { name: "Church Organ", bank: 0, preset: 19, root_key: 60, sample_rate: sr, samples: organ },
        SyntheticPresetSpec { name: "Dark Synth Bass", bank: 0, preset: 38, root_key: 45, sample_rate: sr, samples: synth_bass },
        SyntheticPresetSpec { name: "Violin", bank: 0, preset: 40, root_key: 69, sample_rate: sr, samples: violin },
        SyntheticPresetSpec { name: "Gothic Cello", bank: 0, preset: 42, root_key: 48, sample_rate: sr, samples: cello },
        SyntheticPresetSpec { name: "String Ensemble", bank: 0, preset: 48, root_key: 60, sample_rate: sr, samples: strings },
        SyntheticPresetSpec { name: "Choir Aahs", bank: 0, preset: 52, root_key: 60, sample_rate: sr, samples: choir },
        SyntheticPresetSpec { name: "Voice Oohs (Hum)", bank: 0, preset: 53, root_key: 60, sample_rate: sr, samples: humming },
        SyntheticPresetSpec { name: "Square Lead", bank: 0, preset: 80, root_key: 69, sample_rate: sr, samples: sq_lead },
        SyntheticPresetSpec { name: "Saw Synth Lead", bank: 0, preset: 81, root_key: 69, sample_rate: sr, samples: saw_lead },
        SyntheticPresetSpec { name: "Percussion Kit", bank: 128, preset: 0, root_key: 36, sample_rate: sr, samples: drums },
    ])
}
