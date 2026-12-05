//! Dynamics Compressor with built-in Synthwave Tempo Pump and audio-driven Sidechain Ducking.

use tuneross_core::{CompressorParams, SidechainSource};

pub struct CompressorDsp {
    sample_rate: f32,
    env: f32,
}

impl CompressorDsp {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate: sample_rate.max(8_000) as f32,
            env: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.env = 0.0;
    }

    /// Processes stereo block.
    /// - `beat_phase_start`: fractional beat position at sample 0 (used for `SidechainSource::TempoPump`)
    /// - `bpm`: project tempo
    /// - `sidechain_mono`: optional external trigger signal (for `SidechainSource::Track`)
    pub fn process_block(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        params: &CompressorParams,
        beat_phase_start: f64,
        bpm: f64,
        sidechain_mono: Option<&[f32]>,
    ) {
        let attack = (-1.0 / (0.005 * self.sample_rate)).exp();
        let release = (-1.0 / (0.12 * self.sample_rate)).exp();
        let threshold_lin = 10.0f32.powf(params.threshold_db / 20.0);
        let makeup = 10.0f32.powf(params.makeup_db / 20.0);
        let ratio = params.ratio.max(1.0);
        let duck_depth = params.duck_depth.clamp(0.0, 1.0);
        let beats_per_sample = (bpm.clamp(20.0, 400.0) / 60.0) / self.sample_rate as f64;

        for i in 0..left.len().min(right.len()) {
            let mut gain = 1.0f32;
            match params.sidechain {
                SidechainSource::TempoPump => {
                    let phase = ((beat_phase_start + i as f64 * beats_per_sample).fract() + 1.0).fract() as f32;
                    // Smooth 4-on-the-floor synthwave pump envelope
                    let duck = (-phase * 5.5).exp();
                    gain = 1.0 - duck_depth * duck;
                }
                SidechainSource::Track(_) => {
                    let key = sidechain_mono
                        .and_then(|sc| sc.get(i).copied())
                        .unwrap_or(0.0)
                        .abs();
                    let coeff = if key > self.env { attack } else { release };
                    self.env = coeff * self.env + (1.0 - coeff) * key;
                    let over = (self.env / threshold_lin.max(1e-4)).clamp(0.0, 4.0);
                    let duck = (over * duck_depth).clamp(0.0, 0.95);
                    gain = 1.0 - duck;
                }
                SidechainSource::None => {
                    let level = left[i].abs().max(right[i].abs());
                    let coeff = if level > self.env { attack } else { release };
                    self.env = coeff * self.env + (1.0 - coeff) * level;
                    if self.env > threshold_lin {
                        let env_db = 20.0 * self.env.max(1e-6).log10();
                        let over_db = env_db - params.threshold_db;
                        let reduced_db = over_db * (1.0 - 1.0 / ratio);
                        gain = 10.0f32.powf(-reduced_db / 20.0);
                    }
                    gain *= makeup;
                }
            }
            left[i] *= gain;
            right[i] *= gain;
        }
    }
}
