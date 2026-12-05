//! Fast-attack Brickwall Master Limiter preventing digital clipping (0 dBFS guardrail).

use tuneross_core::LimiterParams;

pub struct LimiterDsp {
    sample_rate: f32,
    gain: f32,
}

impl LimiterDsp {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate: sample_rate.max(8_000) as f32,
            gain: 1.0,
        }
    }

    pub fn reset(&mut self) {
        self.gain = 1.0;
    }

    pub fn process_block(&mut self, left: &mut [f32], right: &mut [f32], params: &LimiterParams) {
        let ceiling = 10.0f32.powf(params.ceiling_db.clamp(-6.0, -0.1) / 20.0);
        let release_sec = (params.release_ms.clamp(20.0, 500.0)) * 0.001;
        let release_coeff = (-1.0 / (release_sec * self.sample_rate)).exp();

        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            // NaN/Inf safety guardrail
            if !l.is_finite() { *l = 0.0; }
            if !r.is_finite() { *r = 0.0; }

            let peak = l.abs().max(r.abs());
            let target_gain = if peak > ceiling {
                ceiling / peak
            } else {
                1.0
            };

            if target_gain < self.gain {
                // Instant brickwall attack
                self.gain = target_gain;
            } else {
                self.gain = release_coeff * self.gain + (1.0 - release_coeff) * target_gain;
            }

            *l = (*l * self.gain).clamp(-ceiling, ceiling);
            *r = (*r * self.gain).clamp(-ceiling, ceiling);
        }
    }
}
