//! Retro / Character DSP: Bitcrusher + Sample-Rate Decimator + Analog/Darksynth Saturation.

use tuneross_core::RetroParams;

pub struct RetroDsp {
    phase: f32,
    held_l: f32,
    held_r: f32,
}

impl Default for RetroDsp {
    fn default() -> Self {
        Self::new()
    }
}

impl RetroDsp {
    pub fn new() -> Self {
        Self {
            phase: 0.0,
            held_l: 0.0,
            held_r: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.phase = 0.0;
        self.held_l = 0.0;
        self.held_r = 0.0;
    }

    pub fn process_block(&mut self, left: &mut [f32], right: &mut [f32], params: &RetroParams) {
        let mix = params.mix.clamp(0.0, 1.0);
        if mix <= 1e-4 {
            return;
        }
        let downsample = params.downsample.clamp(1.0, 32.0);
        let levels = 2.0f32.powf(params.bit_depth.clamp(2.0, 16.0) - 1.0);
        // Drive 0..1 -> pre-gain 1.0..10.0 for aggressive darksynth/cyberpunk grit
        let drive_gain = 1.0 + params.drive.clamp(0.0, 1.0).powf(1.5) * 9.0;
        let use_crush = params.bit_depth < 15.5;
        let use_ds = downsample > 1.05;

        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let dry_l = *l;
            let dry_r = *r;

            let (mut wl, mut wr) = if use_ds {
                self.phase += 1.0;
                if self.phase >= downsample {
                    self.phase -= downsample;
                    self.held_l = dry_l;
                    self.held_r = dry_r;
                }
                (self.held_l, self.held_r)
            } else {
                (dry_l, dry_r)
            };

            if params.drive > 1e-3 {
                wl = (wl * drive_gain).tanh() / drive_gain.sqrt().max(1.0);
                wr = (wr * drive_gain).tanh() / drive_gain.sqrt().max(1.0);
            }

            if use_crush {
                wl = (wl * levels).round() / levels;
                wr = (wr * levels).round() / levels;
            }

            *l = dry_l * (1.0 - mix) + wl * mix;
            *r = dry_r * (1.0 - mix) + wr * mix;
        }
    }
}
