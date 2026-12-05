//! Unified per-track and master DSP FX chain (zero-allocation during playback).

pub mod compressor;
pub mod delay;
pub mod distortion;
pub mod eq_filter;
pub mod limiter;
pub mod retro;
pub mod reverb;

use compressor::CompressorDsp;
use delay::DelayDsp;
use distortion::DistortionDsp;
use eq_filter::EqFilterDsp;
use limiter::LimiterDsp;
use retro::RetroDsp;
use reverb::ReverbDsp;
use tuneross_core::{FxKind, FxSlot, FxSlotId, SidechainSource, TrackId};

pub enum FxUnit {
    EqFilter(EqFilterDsp),
    Reverb(ReverbDsp),
    Delay(DelayDsp),
    Compressor(CompressorDsp),
    Retro(RetroDsp),
    Distortion(DistortionDsp),
    Limiter(LimiterDsp),
}

impl FxUnit {
    pub fn from_kind(kind: &FxKind, sample_rate: u32) -> Self {
        match kind {
            FxKind::EqFilter(_) => Self::EqFilter(EqFilterDsp::new(sample_rate)),
            FxKind::Reverb(_) => Self::Reverb(ReverbDsp::new(sample_rate)),
            FxKind::Delay(_) => Self::Delay(DelayDsp::new(sample_rate)),
            FxKind::Compressor(_) => Self::Compressor(CompressorDsp::new(sample_rate)),
            FxKind::Retro(_) => Self::Retro(RetroDsp::new()),
            FxKind::Distortion(_) => Self::Distortion(DistortionDsp::new(sample_rate)),
            FxKind::Limiter(_) => Self::Limiter(LimiterDsp::new(sample_rate)),
        }
    }

    pub fn matches_kind(&self, kind: &FxKind) -> bool {
        matches!(
            (self, kind),
            (Self::EqFilter(_), FxKind::EqFilter(_))
                | (Self::Reverb(_), FxKind::Reverb(_))
                | (Self::Delay(_), FxKind::Delay(_))
                | (Self::Compressor(_), FxKind::Compressor(_))
                | (Self::Retro(_), FxKind::Retro(_))
                | (Self::Distortion(_), FxKind::Distortion(_))
                | (Self::Limiter(_), FxKind::Limiter(_))
        )
    }

    pub fn reset(&mut self) {
        match self {
            Self::EqFilter(d) => d.reset(),
            Self::Reverb(d) => d.reset(),
            Self::Delay(d) => d.reset(),
            Self::Compressor(d) => d.reset(),
            Self::Retro(d) => d.reset(),
            Self::Distortion(d) => d.reset(),
            Self::Limiter(d) => d.reset(),
        }
    }
}

/// Stateful FX chain aligned with a Track's or Master's `Vec<FxSlot>`.
pub struct FxChainState {
    sample_rate: u32,
    units: Vec<(FxSlotId, FxUnit)>,
}

impl FxChainState {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate,
            units: Vec::new(),
        }
    }

    /// Synchronizes DSP instances with the current `slots` (preserving tails for unchanged slots).
    pub fn sync_slots(&mut self, slots: &[FxSlot]) {
        let mut next = Vec::with_capacity(slots.len());
        for slot in slots {
            if let Some(pos) = self
                .units
                .iter()
                .position(|(id, u)| *id == slot.id && u.matches_kind(&slot.kind))
            {
                let item = self.units.remove(pos);
                next.push(item);
            } else {
                next.push((slot.id, FxUnit::from_kind(&slot.kind, self.sample_rate)));
            }
        }
        self.units = next;
    }

    pub fn reset(&mut self) {
        for (_, u) in &mut self.units {
            u.reset();
        }
    }

    pub fn process_block<'a, F>(
        &mut self,
        slots: &[FxSlot],
        left: &mut [f32],
        right: &mut [f32],
        bpm: f64,
        beat_phase_start: f64,
        mut sidechain_lookup: F,
    ) where
        F: FnMut(TrackId) -> Option<&'a [f32]>,
    {
        for (slot, (_, unit)) in slots.iter().zip(self.units.iter_mut()) {
            if !slot.enabled {
                continue;
            }
            match (&slot.kind, unit) {
                (FxKind::EqFilter(p), FxUnit::EqFilter(d)) => d.process_block(left, right, p),
                (FxKind::Reverb(p), FxUnit::Reverb(d)) => d.process_block(left, right, p),
                (FxKind::Delay(p), FxUnit::Delay(d)) => d.process_block(left, right, p, bpm),
                (FxKind::Compressor(p), FxUnit::Compressor(d)) => {
                    let sc = match p.sidechain {
                        SidechainSource::Track(tid) => sidechain_lookup(tid),
                        _ => None,
                    };
                    d.process_block(left, right, p, beat_phase_start, bpm, sc);
                }
                (FxKind::Retro(p), FxUnit::Retro(d)) => d.process_block(left, right, p),
                (FxKind::Distortion(p), FxUnit::Distortion(d)) => d.process_block(left, right, p),
                (FxKind::Limiter(p), FxUnit::Limiter(d)) => d.process_block(left, right, p),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tuneross_core::{
        CompressorParams, DelayDivision, DelayParams, DistortionMode, DistortionParams,
        EqFilterParams, LimiterParams, RetroParams, ReverbParams,
    };

    #[test]
    fn all_six_plus_one_fx_are_stable_and_limiter_enforces_ceiling() {
        let sr = 48_000;
        let slots = vec![
            FxSlot::new(FxSlotId::new(1), FxKind::EqFilter(EqFilterParams { low_db: 4.0, low_pass_hz: 6000.0, ..Default::default() })),
            FxSlot::new(FxSlotId::new(2), FxKind::Retro(RetroParams { drive: 0.85, bit_depth: 12.0, downsample: 2.0, mix: 0.7 })),
            FxSlot::new(FxSlotId::new(7), FxKind::Distortion(DistortionParams { mode: DistortionMode::Fuzz, drive: 0.8, tone_hz: 4500.0, output_gain: 0.9, mix: 0.8 })),
            FxSlot::new(FxSlotId::new(3), FxKind::Compressor(CompressorParams { sidechain: SidechainSource::TempoPump, duck_depth: 0.7, ..Default::default() })),
            FxSlot::new(FxSlotId::new(4), FxKind::Delay(DelayParams { division: DelayDivision::Eighth, feedback: 0.5, mix: 0.3, ping_pong: true })),
            FxSlot::new(FxSlotId::new(5), FxKind::Reverb(ReverbParams { room_size: 0.94, damping: 0.4, dry: 0.9, wet: 1.1, crossing: 0.65, mix: 0.4 })),
            FxSlot::new(FxSlotId::new(6), FxKind::Limiter(LimiterParams { ceiling_db: -0.5, release_ms: 80.0 })),
        ];

        let mut chain = FxChainState::new(sr);
        chain.sync_slots(&slots);

        let mut left: Vec<f32> = (0..4096)
            .map(|i| (i as f32 / sr as f32 * 220.0 * std::f32::consts::TAU).sin() * 2.5) // deliberately hot signal
            .collect();
        let mut right = left.clone();

        chain.process_block(&slots, &mut left, &mut right, 128.0, 0.0, |_| None);

        let ceiling_lin = 10.0f32.powf(-0.5 / 20.0);
        for (&l, &r) in left.iter().zip(right.iter()) {
            assert!(l.is_finite() && r.is_finite(), "FX produced NaN/Inf");
            assert!(l.abs() <= ceiling_lin + 1e-4 && r.abs() <= ceiling_lin + 1e-4, "Limiter failed to enforce ceiling: l={l}, r={r}");
        }
    }
}
