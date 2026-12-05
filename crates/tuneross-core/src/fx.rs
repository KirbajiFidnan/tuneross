//! Built-in 6+1 game-music-focused DSP FX parameter models.

use crate::ids::{FxSlotId, TrackId};
use serde::{Deserialize, Serialize};

/// Tempo-synced delay note divisions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DelayDivision {
    Sixteenth,
    Eighth,
    DottedEighth,
    Quarter,
    Half,
}

impl DelayDivision {
    /// Duration in beats (quarter notes).
    pub const fn beats(self) -> f32 {
        match self {
            Self::Sixteenth => 0.25,
            Self::Eighth => 0.5,
            Self::DottedEighth => 0.75,
            Self::Quarter => 1.0,
            Self::Half => 2.0,
        }
    }

    pub fn seconds(self, bpm: f64) -> f32 {
        let bpm = bpm.clamp(20.0, 400.0) as f32;
        self.beats() * (60.0 / bpm)
    }
}

/// Sidechain / ducking trigger source for the Compressor / Pump effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SidechainSource {
    None,
    /// Automatic 4-on-the-floor tempo-synced synthwave pumping.
    TempoPump,
    /// Real audio-driven sidechain ducking from another track (e.g. Drums).
    Track(TrackId),
}

/// 3-Band EQ + Low-Pass / High-Pass filter.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EqFilterParams {
    /// Low shelf gain in dB (-12.0 ..= +12.0).
    pub low_db: f32,
    /// Mid peak gain in dB (-12.0 ..= +12.0).
    pub mid_db: f32,
    /// High shelf gain in dB (-12.0 ..= +12.0).
    pub high_db: f32,
    /// Low-pass cutoff frequency in Hz (120.0 ..= 20000.0).
    pub low_pass_hz: f32,
    /// High-pass cutoff frequency in Hz (20.0 ..= 4000.0).
    pub high_pass_hz: f32,
}

impl Default for EqFilterParams {
    fn default() -> Self {
        Self {
            low_db: 0.0,
            mid_db: 0.0,
            high_db: 0.0,
            low_pass_hz: 20_000.0,
            high_pass_hz: 20.0,
        }
    }
}

fn default_one() -> f32 {
    1.0
}

fn default_half() -> f32 {
    0.5
}

/// Stereo Reverb (from tight room up to 6-second gothic cathedral).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReverbParams {
    /// Room size / decay (0.0 ..= 1.0; >0.85 enters Large Hall / Cathedral).
    pub room_size: f32,
    /// High-frequency damping (0.0 = bright, 1.0 = dark/warm).
    pub damping: f32,
    /// Independent dry signal level (0.0 ..= 1.5, default 1.0).
    #[serde(default = "default_one")]
    pub dry: f32,
    /// Independent wet reverb tail level (0.0 ..= 1.5, default 1.0).
    #[serde(default = "default_one")]
    pub wet: f32,
    /// Stereo crossing / cross-feed between L and R reverb channels (0.0 ..= 1.0, default 0.5).
    #[serde(default = "default_half")]
    pub crossing: f32,
    /// Master Dry/Wet mix blend (0.0 ..= 1.0).
    pub mix: f32,
}

impl Default for ReverbParams {
    fn default() -> Self {
        Self {
            room_size: 0.55,
            damping: 0.45,
            dry: 1.0,
            wet: 1.0,
            crossing: 0.5,
            mix: 0.25,
        }
    }
}

/// Tempo-synced stereo / ping-pong delay.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DelayParams {
    pub division: DelayDivision,
    /// Feedback amount (0.0 ..= 0.90).
    pub feedback: f32,
    /// Dry/Wet mix (0.0 ..= 1.0).
    pub mix: f32,
    /// Alternates repeats left/right when enabled.
    pub ping_pong: bool,
}

impl Default for DelayParams {
    fn default() -> Self {
        Self {
            division: DelayDivision::DottedEighth,
            feedback: 0.38,
            mix: 0.22,
            ping_pong: true,
        }
    }
}

/// Compressor with optional Synthwave Ducking / Sidechain Pump.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompressorParams {
    /// Threshold in dB (-40.0 ..= 0.0).
    pub threshold_db: f32,
    /// Compression ratio (1.0 ..= 12.0).
    pub ratio: f32,
    /// Makeup gain in dB (0.0 ..= 18.0).
    pub makeup_db: f32,
    /// Sidechain/ducking mode.
    pub sidechain: SidechainSource,
    /// Ducking depth 0.0 ..= 1.0 when `sidechain` is active.
    pub duck_depth: f32,
}

impl Default for CompressorParams {
    fn default() -> Self {
        Self {
            threshold_db: -16.0,
            ratio: 3.0,
            makeup_db: 2.0,
            sidechain: SidechainSource::None,
            duck_depth: 0.55,
        }
    }
}

/// Retro / Character effect: Bitcrusher + Sample Rate Reduction + Analog Drive.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RetroParams {
    /// Bit depth (2.0 ..= 16.0; 16.0 = clean).
    pub bit_depth: f32,
    /// Sample-rate decimation factor (1.0 ..= 32.0; 1.0 = clean).
    pub downsample: f32,
    /// Saturation/overdrive amount (0.0 ..= 1.0; >0.6 gives aggressive darksynth grit).
    pub drive: f32,
    /// Dry/Wet mix (0.0 ..= 1.0).
    pub mix: f32,
}

impl Default for RetroParams {
    fn default() -> Self {
        Self {
            bit_depth: 16.0,
            downsample: 1.0,
            drive: 0.25,
            mix: 0.5,
        }
    }
}

/// Waveshaper distortion modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DistortionMode {
    Overdrive,
    HardClip,
    Fuzz,
    Tube,
}

impl DistortionMode {
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Overdrive => "Overdrive",
            Self::HardClip => "Hard Clip",
            Self::Fuzz => "Fuzz",
            Self::Tube => "Tube",
        }
    }
}

/// Dedicated studio Distortion / Waveshaper effect with post-tone filter.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DistortionParams {
    pub mode: DistortionMode,
    /// Input drive / saturation intensity (0.0 ..= 1.0).
    pub drive: f32,
    /// Post-distortion low-pass tone filter cutoff in Hz (400.0 ..= 18000.0).
    pub tone_hz: f32,
    /// Output level trim (0.0 ..= 1.5).
    pub output_gain: f32,
    /// Parallel dry/wet mix (0.0 ..= 1.0).
    pub mix: f32,
}

impl Default for DistortionParams {
    fn default() -> Self {
        Self {
            mode: DistortionMode::Overdrive,
            drive: 0.45,
            tone_hz: 6_500.0,
            output_gain: 0.85,
            mix: 0.75,
        }
    }
}

/// Master Brickwall Limiter (always present at end of master chain).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LimiterParams {
    /// Ceiling in dBFS (-6.0 ..= -0.1, default -0.3 dBFS).
    pub ceiling_db: f32,
    /// Release time in milliseconds (20.0 ..= 500.0).
    pub release_ms: f32,
}

impl Default for LimiterParams {
    fn default() -> Self {
        Self {
            ceiling_db: -0.3,
            release_ms: 80.0,
        }
    }
}

/// Polymorphic built-in FX kind.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum FxKind {
    EqFilter(EqFilterParams),
    Reverb(ReverbParams),
    Delay(DelayParams),
    Compressor(CompressorParams),
    Retro(RetroParams),
    Distortion(DistortionParams),
    Limiter(LimiterParams),
}

impl FxKind {
    pub fn display_name(&self) -> &'static str {
        match self {
            Self::EqFilter(_) => "EQ / Filter",
            Self::Reverb(_) => "Reverb",
            Self::Delay(_) => "Stereo Delay",
            Self::Compressor(_) => "Compressor / Pump",
            Self::Retro(_) => "Retro / Drive",
            Self::Distortion(_) => "Distortion",
            Self::Limiter(_) => "Limiter",
        }
    }

    pub fn clamped(self) -> Self {
        match self {
            Self::EqFilter(mut p) => {
                p.low_db = p.low_db.clamp(-12.0, 12.0);
                p.mid_db = p.mid_db.clamp(-12.0, 12.0);
                p.high_db = p.high_db.clamp(-12.0, 12.0);
                p.low_pass_hz = p.low_pass_hz.clamp(120.0, 20_000.0);
                p.high_pass_hz = p.high_pass_hz.clamp(20.0, 4_000.0);
                Self::EqFilter(p)
            }
            Self::Reverb(mut p) => {
                p.room_size = p.room_size.clamp(0.0, 1.0);
                p.damping = p.damping.clamp(0.0, 1.0);
                p.dry = p.dry.clamp(0.0, 1.5);
                p.wet = p.wet.clamp(0.0, 1.5);
                p.crossing = p.crossing.clamp(0.0, 1.0);
                p.mix = p.mix.clamp(0.0, 1.0);
                Self::Reverb(p)
            }
            Self::Delay(mut p) => {
                p.feedback = p.feedback.clamp(0.0, 0.90);
                p.mix = p.mix.clamp(0.0, 1.0);
                Self::Delay(p)
            }
            Self::Compressor(mut p) => {
                p.threshold_db = p.threshold_db.clamp(-40.0, 0.0);
                p.ratio = p.ratio.clamp(1.0, 12.0);
                p.makeup_db = p.makeup_db.clamp(0.0, 18.0);
                p.duck_depth = p.duck_depth.clamp(0.0, 1.0);
                Self::Compressor(p)
            }
            Self::Retro(mut p) => {
                p.bit_depth = p.bit_depth.clamp(2.0, 16.0);
                p.downsample = p.downsample.clamp(1.0, 32.0);
                p.drive = p.drive.clamp(0.0, 1.0);
                p.mix = p.mix.clamp(0.0, 1.0);
                Self::Retro(p)
            }
            Self::Distortion(mut p) => {
                p.drive = p.drive.clamp(0.0, 1.0);
                p.tone_hz = p.tone_hz.clamp(400.0, 18_000.0);
                p.output_gain = p.output_gain.clamp(0.0, 1.5);
                p.mix = p.mix.clamp(0.0, 1.0);
                Self::Distortion(p)
            }
            Self::Limiter(mut p) => {
                p.ceiling_db = p.ceiling_db.clamp(-6.0, -0.1);
                p.release_ms = p.release_ms.clamp(20.0, 500.0);
                Self::Limiter(p)
            }
        }
    }
}

/// A single FX slot in a track or master FX chain.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FxSlot {
    pub id: FxSlotId,
    pub enabled: bool,
    pub kind: FxKind,
}

impl FxSlot {
    pub fn new(id: FxSlotId, kind: FxKind) -> Self {
        Self {
            id,
            enabled: true,
            kind: kind.clamped(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverb_params_deserializes_legacy_json_with_defaults() {
        let legacy = r#"{"room_size":0.8,"damping":0.3,"mix":0.4}"#;
        let parsed: ReverbParams = serde_json::from_str(legacy).expect("legacy reverb json");
        assert_eq!(parsed.room_size, 0.8);
        assert_eq!(parsed.damping, 0.3);
        assert_eq!(parsed.mix, 0.4);
        assert_eq!(parsed.dry, 1.0);
        assert_eq!(parsed.wet, 1.0);
        assert_eq!(parsed.crossing, 0.5);
    }
}
