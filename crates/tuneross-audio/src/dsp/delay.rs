//! Tempo-synced stereo / ping-pong delay (pre-allocated ring buffer, zero allocation).

use tuneross_core::DelayParams;

pub struct DelayDsp {
    sample_rate: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write_idx: usize,
    lp_l: f32,
    lp_r: f32,
}

impl DelayDsp {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate.max(8_000);
        // Up to 4 seconds max delay line
        let max_len = (sr as usize) * 4;
        Self {
            sample_rate: sr as f32,
            buf_l: vec![0.0; max_len],
            buf_r: vec![0.0; max_len],
            write_idx: 0,
            lp_l: 0.0,
            lp_r: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.buf_l.fill(0.0);
        self.buf_r.fill(0.0);
        self.write_idx = 0;
        self.lp_l = 0.0;
        self.lp_r = 0.0;
    }

    pub fn process_block(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        params: &DelayParams,
        bpm: f64,
    ) {
        let mix = params.mix.clamp(0.0, 1.0);
        if mix <= 1e-4 {
            return;
        }
        let max_len = self.buf_l.len();
        let delay_samples = ((params.division.seconds(bpm) * self.sample_rate).round() as usize)
            .clamp(1, max_len - 1);
        let fb = params.feedback.clamp(0.0, 0.90);
        let dry = 1.0 - mix * 0.4;

        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let read_idx = (self.write_idx + max_len - delay_samples) % max_len;
            let dl = self.buf_l[read_idx];
            let dr = self.buf_r[read_idx];

            // Warm 1-pole damping in feedback path
            self.lp_l += 0.35 * (dl - self.lp_l);
            self.lp_r += 0.35 * (dr - self.lp_r);

            if params.ping_pong {
                self.buf_l[self.write_idx] = *l + self.lp_r * fb;
                self.buf_r[self.write_idx] = *r + self.lp_l * fb;
            } else {
                self.buf_l[self.write_idx] = *l + self.lp_l * fb;
                self.buf_r[self.write_idx] = *r + self.lp_r * fb;
            }

            self.write_idx += 1;
            if self.write_idx >= max_len {
                self.write_idx = 0;
            }

            *l = *l * dry + dl * mix;
            *r = *r * dry + dr * mix;
        }
    }
}
