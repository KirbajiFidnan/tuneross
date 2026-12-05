//! Integer-tick (960 PPQ) musical timing, tempo conversion, and grid snapping.

use serde::{Deserialize, Serialize};

/// Pulses (ticks) per quarter note.
/// 960 divides evenly by 2, 3, 4, 5, 6, 8, 12, 16, 24, 32, 48, 64 — supporting
/// both binary subdivisions and triplets with zero floating-point drift.
pub const PPQ: u64 = 960;

/// Musical position or duration in ticks.
pub type Tick = u64;

/// Time signature (e.g., 4/4, 3/4, 6/8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeSignature {
    pub numerator: u8,
    pub denominator: u8,
}

impl Default for TimeSignature {
    fn default() -> Self {
        Self {
            numerator: 4,
            denominator: 4,
        }
    }
}

impl TimeSignature {
    pub fn new(numerator: u8, denominator: u8) -> Self {
        let num = numerator.clamp(1, 32);
        let den = match denominator {
            2 | 4 | 8 | 16 => denominator,
            _ => 4,
        };
        Self {
            numerator: num,
            denominator: den,
        }
    }

    /// Ticks in one full bar (measure).
    pub const fn ticks_per_bar(self) -> Tick {
        // One beat = PPQ * 4 / denominator
        (PPQ * 4 / self.denominator as u64) * self.numerator as u64
    }

    /// Ticks in a single beat according to the denominator.
    pub const fn ticks_per_beat(self) -> Tick {
        PPQ * 4 / self.denominator as u64
    }
}

/// Standard grid subdivisions for Piano Roll / Playlist snapping and Step Sequencer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GridDivision {
    Bar,
    Half,
    Quarter,
    Eighth,
    Sixteenth,
    ThirtySecond,
    QuarterTriplet,
    EighthTriplet,
    SixteenthTriplet,
}

impl GridDivision {
    pub const fn ticks(self, time_sig: TimeSignature) -> Tick {
        match self {
            Self::Bar => time_sig.ticks_per_bar(),
            Self::Half => PPQ * 2,
            Self::Quarter => PPQ,
            Self::Eighth => PPQ / 2,
            Self::Sixteenth => PPQ / 4,
            Self::ThirtySecond => PPQ / 8,
            Self::QuarterTriplet => (PPQ * 2) / 3,
            Self::EighthTriplet => PPQ / 3,
            Self::SixteenthTriplet => PPQ / 6,
        }
    }
}

/// Converts musical ticks to seconds at a constant BPM.
pub fn ticks_to_seconds(ticks: Tick, bpm: f64) -> f64 {
    let bpm = bpm.clamp(20.0, 400.0);
    (ticks as f64 / PPQ as f64) * (60.0 / bpm)
}

/// Converts seconds to musical ticks (rounded to nearest tick) at a constant BPM.
pub fn seconds_to_ticks(seconds: f64, bpm: f64) -> Tick {
    if seconds <= 0.0 {
        return 0;
    }
    let bpm = bpm.clamp(20.0, 400.0);
    let beats = seconds * (bpm / 60.0);
    (beats * PPQ as f64).round() as Tick
}

/// Converts musical ticks to sample frames at a given BPM and sample rate.
pub fn ticks_to_samples(ticks: Tick, bpm: f64, sample_rate: u32) -> u64 {
    (ticks_to_seconds(ticks, bpm) * sample_rate as f64).round() as u64
}

/// Converts sample frames to fractional ticks (useful for sample-accurate playback).
pub fn samples_to_ticks_f64(samples: u64, bpm: f64, sample_rate: u32) -> f64 {
    if sample_rate == 0 {
        return 0.0;
    }
    let bpm = bpm.clamp(20.0, 400.0);
    let seconds = samples as f64 / sample_rate as f64;
    seconds * (bpm / 60.0) * PPQ as f64
}

/// Snaps a tick to the nearest grid line.
pub fn snap_tick_nearest(tick: Tick, grid: Tick) -> Tick {
    if grid == 0 {
        return tick;
    }
    ((tick + grid / 2) / grid) * grid
}

/// Snaps a tick down to the previous or equal grid line.
pub fn snap_tick_floor(tick: Tick, grid: Tick) -> Tick {
    if grid == 0 {
        return tick;
    }
    (tick / grid) * grid
}

/// Formats a tick as `(bar_1based, beat_1based, remaining_ticks)`.
pub fn tick_to_bar_beat_tick(tick: Tick, time_sig: TimeSignature) -> (u64, u64, Tick) {
    let bar_ticks = time_sig.ticks_per_bar().max(1);
    let beat_ticks = time_sig.ticks_per_beat().max(1);
    let bar = tick / bar_ticks;
    let in_bar = tick % bar_ticks;
    let beat = in_bar / beat_ticks;
    let rem = in_bar % beat_ticks;
    (bar + 1, beat + 1, rem)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ppq_divides_binary_and_triplet_cleanly() {
        let ts = TimeSignature::default();
        assert_eq!(ts.ticks_per_bar(), 3840);
        assert_eq!(GridDivision::Sixteenth.ticks(ts) * 16, 3840);
        assert_eq!(GridDivision::EighthTriplet.ticks(ts) * 3, PPQ);
        assert_eq!(GridDivision::SixteenthTriplet.ticks(ts) * 6, PPQ);
    }

    #[test]
    fn tempo_conversions_roundtrip() {
        // At 120 BPM, 1 quarter note (960 ticks) = 0.5 seconds = 24000 samples @ 48kHz
        assert!((ticks_to_seconds(PPQ, 120.0) - 0.5).abs() < 1e-9);
        assert_eq!(seconds_to_ticks(0.5, 120.0), PPQ);
        assert_eq!(ticks_to_samples(PPQ, 120.0, 48_000), 24_000);
        assert!((samples_to_ticks_f64(24_000, 120.0, 48_000) - PPQ as f64).abs() < 1e-6);
    }

    #[test]
    fn snapping_and_bar_beat_formatting() {
        let ts = TimeSignature::default();
        let grid = GridDivision::Sixteenth.ticks(ts); // 240
        assert_eq!(snap_tick_nearest(230, grid), 240);
        assert_eq!(snap_tick_nearest(110, grid), 0);
        assert_eq!(snap_tick_floor(479, grid), 240);
        assert_eq!(tick_to_bar_beat_tick(3840 + 960 + 120, ts), (2, 2, 120));
    }
}
