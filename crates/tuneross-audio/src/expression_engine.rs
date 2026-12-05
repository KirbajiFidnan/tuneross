//! Per-track Expression / Performance engine: delayed Vibrato LFO, Portamento/Glide,
//! deterministic Humanize, and Tone/Attack shaping layered over any SoundFont preset.

use tuneross_core::{ExpressionConfig, NoteId};

/// Real-time per-track Expression processor (zero allocations in audio callback).
#[derive(Clone, Debug)]
pub struct ExpressionEngine {
    sample_rate: f32,
    active_notes: u32,
    last_pitch: Option<u8>,
    note_age_sec: f32,
    vibrato_phase: f32,
    glide_offset_semitones: f32,
    attack_env: f32,
    lp_l: f32,
    lp_r: f32,
}

impl ExpressionEngine {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate: sample_rate.max(8_000) as f32,
            active_notes: 0,
            last_pitch: None,
            note_age_sec: 0.0,
            vibrato_phase: 0.0,
            glide_offset_semitones: 0.0,
            attack_env: 1.0,
            lp_l: 0.0,
            lp_r: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.active_notes = 0;
        self.last_pitch = None;
        self.note_age_sec = 0.0;
        self.vibrato_phase = 0.0;
        self.glide_offset_semitones = 0.0;
        self.attack_env = 1.0;
        self.lp_l = 0.0;
        self.lp_r = 0.0;
    }

    /// Call whenever a NoteOn is triggered on this track.
    pub fn on_note_on(&mut self, pitch: u8, cfg: &ExpressionConfig) {
        if cfg.glide.enabled {
            if let Some(prev) = self.last_pitch {
                if prev != pitch {
                    self.glide_offset_semitones = (prev as f32 - pitch as f32).clamp(-12.0, 12.0);
                }
            }
        } else {
            self.glide_offset_semitones = 0.0;
        }
        self.last_pitch = Some(pitch);
        if self.active_notes == 0 {
            self.note_age_sec = 0.0;
            self.vibrato_phase = 0.0;
            if cfg.tone.attack_softness > 0.01 {
                self.attack_env = 0.0;
            } else {
                self.attack_env = 1.0;
            }
        }
        self.active_notes = self.active_notes.saturating_add(1);
    }

    /// Call whenever a NoteOff is triggered on this track.
    pub fn on_note_off(&mut self) {
        self.active_notes = self.active_notes.saturating_sub(1);
    }

    /// Advances the LFO & glide state by `num_frames` and returns the total pitch bend offset in semitones.
    pub fn advance_pitch_bend(&mut self, num_frames: usize, cfg: &ExpressionConfig) -> f32 {
        let dt = num_frames as f32 / self.sample_rate;
        let mut total_semitones = 0.0f32;

        // 1. Portamento / Glide decay toward 0
        if cfg.glide.enabled && self.glide_offset_semitones.abs() > 1e-4 {
            let tau = (cfg.glide.time_ms * 0.001).max(0.005);
            let decay = (-dt / (tau * 0.35)).exp();
            self.glide_offset_semitones *= decay;
            if self.glide_offset_semitones.abs() < 1e-4 {
                self.glide_offset_semitones = 0.0;
            }
            total_semitones += self.glide_offset_semitones;
        } else {
            self.glide_offset_semitones = 0.0;
        }

        // 2. Delayed + Fade-in Vibrato LFO
        if cfg.vibrato.enabled && self.active_notes > 0 {
            self.note_age_sec += dt;
            let delay_sec = cfg.vibrato.delay_ms * 0.001;
            if self.note_age_sec > delay_sec {
                let elapsed = self.note_age_sec - delay_sec;
                let ramp = if cfg.vibrato.fade_in_ms <= 1.0 {
                    1.0
                } else {
                    (elapsed / (cfg.vibrato.fade_in_ms * 0.001)).clamp(0.0, 1.0)
                };
                self.vibrato_phase =
                    (self.vibrato_phase + dt * cfg.vibrato.rate_hz) % 1.0;
                let lfo = (self.vibrato_phase * std::f32::consts::TAU).sin();
                let depth_semitones = (cfg.vibrato.depth_cents * 0.01) * ramp;
                total_semitones += lfo * depth_semitones;
            }
        }

        total_semitones
    }

    /// Applies Tone brightness filter and soft attack swell to the track's stereo audio block.
    pub fn process_tone_block(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        cfg: &ExpressionConfig,
    ) {
        let use_lp = cfg.tone.brightness < 0.995;
        let cutoff = 700.0 + cfg.tone.brightness.powi(2) * 18_500.0;
        let alpha = if use_lp {
            let rc = 1.0 / (std::f32::consts::TAU * cutoff);
            let dt = 1.0 / self.sample_rate;
            (dt / (rc + dt)).clamp(0.001, 1.0)
        } else {
            1.0
        };

        let attack_step = if cfg.tone.attack_softness > 0.01 {
            let attack_sec = 0.015 + cfg.tone.attack_softness * 0.28;
            1.0 / (attack_sec * self.sample_rate)
        } else {
            1.0
        };

        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            if self.attack_env < 1.0 {
                self.attack_env = (self.attack_env + attack_step).min(1.0);
            }
            let gain = self.attack_env;
            let mut sl = *l * gain;
            let mut sr = *r * gain;
            if use_lp {
                self.lp_l += alpha * (sl - self.lp_l);
                self.lp_r += alpha * (sr - self.lp_r);
                sl = self.lp_l;
                sr = self.lp_r;
            }
            *l = sl;
            *r = sr;
        }
    }
}

/// Deterministic humanization offsets `(delay_samples, humanized_velocity)` for a note.
pub fn humanize_note(
    note_id: NoteId,
    base_velocity: u8,
    sample_rate: u32,
    cfg: &ExpressionConfig,
) -> (u64, u8) {
    let amt = cfg.humanize.amount.clamp(0.0, 1.0);
    if amt <= 1e-4 {
        return (0, base_velocity);
    }
    // SplitMix64 deterministic hash of NoteId
    let mut x = note_id.raw().wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;

    let r_time = ((x & 0xFFFF) as f32) / 65535.0; // 0.0 ..= 1.0 (forward micro-delay)
    let r_vel = ((((x >> 16) & 0xFFFF) as f32) / 65535.0) * 2.0 - 1.0; // -1.0 ..= +1.0

    let delay_ms = r_time * cfg.humanize.max_timing_ms * amt;
    let delay_samples = ((delay_ms * 0.001) * sample_rate as f32).round() as u64;

    let vel_delta = (r_vel * cfg.humanize.max_velocity_delta as f32 * amt).round() as i32;
    let vel = (base_velocity as i32 + vel_delta).clamp(1, 127) as u8;
    (delay_samples, vel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tuneross_core::ExpressionPreset;

    #[test]
    fn vibrato_delays_then_modulates_and_glide_decays() {
        let cfg = ExpressionPreset::ExpressiveStrings.config();
        let mut eng = ExpressionEngine::new(48_000);
        eng.on_note_on(60, &cfg);
        eng.on_note_on(67, &cfg); // +7 semitone jump -> glide starts around -7

        let pb_start = eng.advance_pitch_bend(64, &cfg);
        assert!(pb_start < -2.0, "expected initial glide bend toward previous pitch, got {pb_start}");

        // Advance past delay + glide (0.6s) and observe vibrato oscillation
        let mut min_pb = f32::MAX;
        let mut max_pb = f32::MIN;
        for _ in 0..500 {
            let pb = eng.advance_pitch_bend(128, &cfg);
            if eng.note_age_sec > 0.5 {
                min_pb = min_pb.min(pb);
                max_pb = max_pb.max(pb);
            }
        }
        assert!(max_pb > 0.15 && min_pb < -0.15, "expected vibrato LFO oscillation, range=({min_pb}, {max_pb})");
    }
}
