//! 3-Band RBJ Biquad EQ + Low-Pass / High-Pass filter (zero-allocation).

use tuneross_core::EqFilterParams;

#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1_l: f32,
    z2_l: f32,
    z1_r: f32,
    z2_r: f32,
}

impl Biquad {
    fn identity() -> Self {
        Self {
            b0: 1.0,
            ..Default::default()
        }
    }

    fn reset(&mut self) {
        self.z1_l = 0.0;
        self.z2_l = 0.0;
        self.z1_r = 0.0;
        self.z2_r = 0.0;
    }

    fn set_lowpass(&mut self, sr: f32, freq: f32, q: f32) {
        let f = freq.clamp(20.0, sr * 0.48);
        let w0 = std::f32::consts::TAU * f / sr;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        self.b0 = ((1.0 - cos_w0) * 0.5) / a0;
        self.b1 = (1.0 - cos_w0) / a0;
        self.b2 = self.b0;
        self.a1 = (-2.0 * cos_w0) / a0;
        self.a2 = (1.0 - alpha) / a0;
    }

    fn set_highpass(&mut self, sr: f32, freq: f32, q: f32) {
        let f = freq.clamp(20.0, sr * 0.48);
        let w0 = std::f32::consts::TAU * f / sr;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        self.b0 = ((1.0 + cos_w0) * 0.5) / a0;
        self.b1 = -(1.0 + cos_w0) / a0;
        self.b2 = self.b0;
        self.a1 = (-2.0 * cos_w0) / a0;
        self.a2 = (1.0 - alpha) / a0;
    }

    fn set_peaking(&mut self, sr: f32, freq: f32, q: f32, gain_db: f32) {
        if gain_db.abs() < 0.05 {
            self.b0 = 1.0;
            self.b1 = 0.0;
            self.b2 = 0.0;
            self.a1 = 0.0;
            self.a2 = 0.0;
            return;
        }
        let a = 10.0f32.powf(gain_db / 40.0);
        let w0 = std::f32::consts::TAU * freq.clamp(20.0, sr * 0.45) / sr;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q);
        let a0 = 1.0 + alpha / a;
        self.b0 = (1.0 + alpha * a) / a0;
        self.b1 = (-2.0 * cos_w0) / a0;
        self.b2 = (1.0 - alpha * a) / a0;
        self.a1 = (-2.0 * cos_w0) / a0;
        self.a2 = (1.0 - alpha / a) / a0;
    }

    fn set_low_shelf(&mut self, sr: f32, freq: f32, gain_db: f32) {
        if gain_db.abs() < 0.05 {
            self.b0 = 1.0;
            self.b1 = 0.0;
            self.b2 = 0.0;
            self.a1 = 0.0;
            self.a2 = 0.0;
            return;
        }
        let a = 10.0f32.powf(gain_db / 40.0);
        let w0 = std::f32::consts::TAU * freq.clamp(20.0, sr * 0.45) / sr;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() * 0.5 * 2.0f32.sqrt();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        self.b0 = (a * ((a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha)) / a0;
        self.b1 = (2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w0)) / a0;
        self.b2 = (a * ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha)) / a0;
        self.a1 = (-2.0 * ((a - 1.0) + (a + 1.0) * cos_w0)) / a0;
        self.a2 = ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha) / a0;
    }

    fn set_high_shelf(&mut self, sr: f32, freq: f32, gain_db: f32) {
        if gain_db.abs() < 0.05 {
            self.b0 = 1.0;
            self.b1 = 0.0;
            self.b2 = 0.0;
            self.a1 = 0.0;
            self.a2 = 0.0;
            return;
        }
        let a = 10.0f32.powf(gain_db / 40.0);
        let w0 = std::f32::consts::TAU * freq.clamp(20.0, sr * 0.45) / sr;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() * 0.5 * 2.0f32.sqrt();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        self.b0 = (a * ((a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha)) / a0;
        self.b1 = (-2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0)) / a0;
        self.b2 = (a * ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha)) / a0;
        self.a1 = (2.0 * ((a - 1.0) - (a + 1.0) * cos_w0)) / a0;
        self.a2 = ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha) / a0;
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let out_l = self.b0 * l + self.z1_l;
        self.z1_l = self.b1 * l - self.a1 * out_l + self.z2_l;
        self.z2_l = self.b2 * l - self.a2 * out_l;

        let out_r = self.b0 * r + self.z1_r;
        self.z1_r = self.b1 * r - self.a1 * out_r + self.z2_r;
        self.z2_r = self.b2 * r - self.a2 * out_r;
        (out_l, out_r)
    }
}

pub struct EqFilterDsp {
    sample_rate: f32,
    low: Biquad,
    mid: Biquad,
    high: Biquad,
    lp: Biquad,
    hp: Biquad,
    last_params: EqFilterParams,
}

impl EqFilterDsp {
    pub fn new(sample_rate: u32) -> Self {
        let mut s = Self {
            sample_rate: sample_rate.max(8_000) as f32,
            low: Biquad::identity(),
            mid: Biquad::identity(),
            high: Biquad::identity(),
            lp: Biquad::identity(),
            hp: Biquad::identity(),
            last_params: EqFilterParams::default(),
        };
        s.update_coeffs(&EqFilterParams::default());
        s
    }

    pub fn reset(&mut self) {
        self.low.reset();
        self.mid.reset();
        self.high.reset();
        self.lp.reset();
        self.hp.reset();
    }

    fn update_coeffs(&mut self, p: &EqFilterParams) {
        self.low.set_low_shelf(self.sample_rate, 120.0, p.low_db);
        self.mid.set_peaking(self.sample_rate, 1000.0, 0.8, p.mid_db);
        self.high.set_high_shelf(self.sample_rate, 6500.0, p.high_db);
        if p.low_pass_hz < 19_500.0 {
            self.lp.set_lowpass(self.sample_rate, p.low_pass_hz, 0.707);
        } else {
            self.lp = Biquad { b0: 1.0, z1_l: self.lp.z1_l, z2_l: self.lp.z2_l, z1_r: self.lp.z1_r, z2_r: self.lp.z2_r, ..Default::default() };
        }
        if p.high_pass_hz > 25.0 {
            self.hp.set_highpass(self.sample_rate, p.high_pass_hz, 0.707);
        } else {
            self.hp = Biquad { b0: 1.0, z1_l: self.hp.z1_l, z2_l: self.hp.z2_l, z1_r: self.hp.z1_r, z2_r: self.hp.z2_r, ..Default::default() };
        }
        self.last_params = *p;
    }

    pub fn process_block(&mut self, left: &mut [f32], right: &mut [f32], params: &EqFilterParams) {
        if *params != self.last_params {
            self.update_coeffs(params);
        }
        let use_lp = params.low_pass_hz < 19_500.0;
        let use_hp = params.high_pass_hz > 25.0;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let (mut sl, mut sr) = (*l, *r);
            (sl, sr) = self.low.process(sl, sr);
            (sl, sr) = self.mid.process(sl, sr);
            (sl, sr) = self.high.process(sl, sr);
            if use_lp {
                (sl, sr) = self.lp.process(sl, sr);
            }
            if use_hp {
                (sl, sr) = self.hp.process(sl, sr);
            }
            *l = sl;
            *r = sr;
        }
    }
}
