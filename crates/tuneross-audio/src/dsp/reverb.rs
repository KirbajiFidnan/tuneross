//! Stereo Schroeder/Freeverb reverb supporting tight rooms up to 6-second Gothic Cathedrals.

use tuneross_core::ReverbParams;

struct Comb {
    buf: Vec<f32>,
    idx: usize,
    filter_store: f32,
}

impl Comb {
    fn new(size: usize) -> Self {
        Self {
            buf: vec![0.0; size.max(1)],
            idx: 0,
            filter_store: 0.0,
        }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.idx = 0;
        self.filter_store = 0.0;
    }

    #[inline]
    fn process(&mut self, input: f32, feedback: f32, damp1: f32, damp2: f32) -> f32 {
        let out = self.buf[self.idx];
        self.filter_store = out * damp2 + self.filter_store * damp1;
        // Denormal flush
        if self.filter_store.abs() < 1e-20 {
            self.filter_store = 0.0;
        }
        self.buf[self.idx] = input + self.filter_store * feedback;
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        out
    }
}

struct Allpass {
    buf: Vec<f32>,
    idx: usize,
}

impl Allpass {
    fn new(size: usize) -> Self {
        Self {
            buf: vec![0.0; size.max(1)],
            idx: 0,
        }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.idx = 0;
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let buf_out = self.buf[self.idx];
        let out = -input + buf_out;
        self.buf[self.idx] = input + buf_out * 0.5;
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        out
    }
}

const COMB_TUNINGS_44K: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const ALLPASS_TUNINGS_44K: [usize; 4] = [556, 441, 341, 225];
const STEREO_SPREAD: usize = 23;

pub struct ReverbDsp {
    combs_l: Vec<Comb>,
    combs_r: Vec<Comb>,
    allpasses_l: Vec<Allpass>,
    allpasses_r: Vec<Allpass>,
}

impl ReverbDsp {
    pub fn new(sample_rate: u32) -> Self {
        let scale = sample_rate.max(8_000) as f32 / 44_100.0;
        let scaled = |n: usize| ((n as f32 * scale).round() as usize).max(8);
        let combs_l = COMB_TUNINGS_44K.iter().map(|&n| Comb::new(scaled(n))).collect();
        let combs_r = COMB_TUNINGS_44K
            .iter()
            .map(|&n| Comb::new(scaled(n + STEREO_SPREAD)))
            .collect();
        let allpasses_l = ALLPASS_TUNINGS_44K
            .iter()
            .map(|&n| Allpass::new(scaled(n)))
            .collect();
        let allpasses_r = ALLPASS_TUNINGS_44K
            .iter()
            .map(|&n| Allpass::new(scaled(n + STEREO_SPREAD)))
            .collect();
        Self {
            combs_l,
            combs_r,
            allpasses_l,
            allpasses_r,
        }
    }

    pub fn reset(&mut self) {
        for c in &mut self.combs_l { c.reset(); }
        for c in &mut self.combs_r { c.reset(); }
        for a in &mut self.allpasses_l { a.reset(); }
        for a in &mut self.allpasses_r { a.reset(); }
    }

    pub fn process_block(&mut self, left: &mut [f32], right: &mut [f32], params: &ReverbParams) {
        let mix = params.mix.clamp(0.0, 1.0);
        let dry_param = params.dry.clamp(0.0, 1.5);
        let wet_param = params.wet.clamp(0.0, 1.5);
        let cross = params.crossing.clamp(0.0, 1.0);

        if mix <= 1e-4 && (dry_param - 1.0).abs() <= 1e-4 {
            return;
        }
        // Map room_size 0..1 to feedback 0.62..0.968 (0.95+ yields deep 5-6s Cathedral tails)
        let feedback = 0.62 + params.room_size.clamp(0.0, 1.0) * 0.348;
        let damp1 = params.damping.clamp(0.0, 1.0) * 0.65;
        let damp2 = 1.0 - damp1;
        let dry_gain = dry_param * (1.0 - mix * 0.5);
        let wet_gain = wet_param * mix * 0.035; // Comb sum scaling

        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let in_l = *l * (1.0 - cross) + *r * cross;
            let in_r = *r * (1.0 - cross) + *l * cross;
            let mut out_l = 0.0f32;
            let mut out_r = 0.0f32;
            for c in &mut self.combs_l {
                out_l += c.process(in_l, feedback, damp1, damp2);
            }
            for c in &mut self.combs_r {
                out_r += c.process(in_r, feedback, damp1, damp2);
            }
            for a in &mut self.allpasses_l {
                out_l = a.process(out_l);
            }
            for a in &mut self.allpasses_r {
                out_r = a.process(out_r);
            }
            let wet_l = out_l * (1.0 - cross * 0.5) + out_r * (cross * 0.5);
            let wet_r = out_r * (1.0 - cross * 0.5) + out_l * (cross * 0.5);
            *l = *l * dry_gain + wet_l * wet_gain;
            *r = *r * dry_gain + wet_r * wet_gain;
        }
    }
}
