//! Dedicated stereo Distortion / Waveshaper DSP with 4 shaping curves and post-tone LPF.

use std::f32::consts::TAU;
use tuneross_core::{DistortionMode, DistortionParams};

pub struct DistortionDsp {
    sample_rate: f32,
    lp_l: f32,
    lp_r: f32,
}

impl DistortionDsp {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate: sample_rate.max(8_000) as f32,
            lp_l: 0.0,
            lp_r: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.lp_l = 0.0;
        self.lp_r = 0.0;
    }

    #[inline]
    fn shape(x: f32, mode: DistortionMode, pre_gain: f32) -> f32 {
        let driven = x * pre_gain;
        match mode {
            DistortionMode::Overdrive => driven.tanh(),
            DistortionMode::HardClip => driven.clamp(-0.95, 0.95),
            DistortionMode::Fuzz => {
                let biased = driven + 0.12 * driven.abs();
                let clipped = (biased * 1.4).tanh();
                (clipped - 0.18 * (clipped * 2.5).sin()).clamp(-1.0, 1.0)
            }
            DistortionMode::Tube => {
                if driven >= 0.0 {
                    1.0 - (-driven).exp()
                } else {
                    -1.0 + (driven * 0.85).exp()
                }
            }
        }
    }

    pub fn process_block(&mut self, left: &mut [f32], right: &mut [f32], params: &DistortionParams) {
        let mix = params.mix.clamp(0.0, 1.0);
        if mix <= 1e-4 {
            return;
        }
        let drive = params.drive.clamp(0.0, 1.0);
        let pre_gain = 1.0 + drive * drive * 27.0;
        let out_gain = params.output_gain.clamp(0.0, 1.5);
        let cutoff = params.tone_hz.clamp(400.0, (self.sample_rate * 0.45).min(18_000.0));
        let alpha = (TAU * cutoff / self.sample_rate).clamp(0.01, 1.0);
        let alpha = alpha / (1.0 + alpha);

        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let dry_l = *l;
            let dry_r = *r;

            let shaped_l = Self::shape(dry_l, params.mode, pre_gain);
            let shaped_r = Self::shape(dry_r, params.mode, pre_gain);

            self.lp_l += alpha * (shaped_l - self.lp_l);
            self.lp_r += alpha * (shaped_r - self.lp_r);
            if self.lp_l.abs() < 1e-20 { self.lp_l = 0.0; }
            if self.lp_r.abs() < 1e-20 { self.lp_r = 0.0; }

            let wet_l = self.lp_l * out_gain;
            let wet_r = self.lp_r * out_gain;

            *l = dry_l * (1.0 - mix) + wet_l * mix;
            *r = dry_r * (1.0 - mix) + wet_r * mix;
        }
    }
}
