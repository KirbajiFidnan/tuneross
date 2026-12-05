//! Per-track Expression / Performance layer that humanizes dry SoundFont presets.

use serde::{Deserialize, Serialize};

/// Automatic vibrato LFO applied to sustained notes on a track.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct VibratoConfig {
    pub enabled: bool,
    /// Modulation frequency in Hz (typical: 4.5 .. 6.5 Hz).
    pub rate_hz: f32,
    /// Pitch modulation depth in cents (100 cents = 1 semitone; typical: 15 .. 45).
    pub depth_cents: f32,
    /// Delay after note-on before vibrato begins, in milliseconds.
    pub delay_ms: f32,
    /// Fade-in ramp duration after delay, in milliseconds.
    pub fade_in_ms: f32,
}

impl Default for VibratoConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            rate_hz: 5.2,
            depth_cents: 25.0,
            delay_ms: 250.0,
            fade_in_ms: 300.0,
        }
    }
}

/// Smooth pitch glide (portamento) between consecutive notes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GlideConfig {
    pub enabled: bool,
    /// Glide time in milliseconds (typical: 25 .. 120 ms).
    pub time_ms: f32,
}

impl Default for GlideConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            time_ms: 55.0,
        }
    }
}

/// Subtle micro-timing and velocity humanization to break robotic MIDI feel.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HumanizeConfig {
    /// Master amount 0.0 ..= 1.0 (0.0 disables humanization).
    pub amount: f32,
    /// Maximum timing jitter in milliseconds (scaled by `amount`).
    pub max_timing_ms: f32,
    /// Maximum velocity variation (0..=30, scaled by `amount`).
    pub max_velocity_delta: u8,
}

impl Default for HumanizeConfig {
    fn default() -> Self {
        Self {
            amount: 0.0,
            max_timing_ms: 12.0,
            max_velocity_delta: 12,
        }
    }
}

/// Simple tone / envelope shaping layered on top of the SoundFont output.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToneShapeConfig {
    /// Brightness 0.0 (warm/humming dark) ..= 1.0 (full bright, bypassed).
    pub brightness: f32,
    /// Softens sharp note attacks (0.0 = raw, 1.0 = gentle bow/swell).
    pub attack_softness: f32,
}

impl Default for ToneShapeConfig {
    fn default() -> Self {
        Self {
            brightness: 1.0,
            attack_softness: 0.0,
        }
    }
}

/// Complete Expression layer attached to an Instrument Track.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ExpressionConfig {
    pub vibrato: VibratoConfig,
    pub glide: GlideConfig,
    pub humanize: HumanizeConfig,
    pub tone: ToneShapeConfig,
}

impl ExpressionConfig {
    pub fn clamped(mut self) -> Self {
        self.vibrato.rate_hz = self.vibrato.rate_hz.clamp(0.5, 14.0);
        self.vibrato.depth_cents = self.vibrato.depth_cents.clamp(0.0, 200.0);
        self.vibrato.delay_ms = self.vibrato.delay_ms.clamp(0.0, 2000.0);
        self.vibrato.fade_in_ms = self.vibrato.fade_in_ms.clamp(0.0, 2000.0);
        self.glide.time_ms = self.glide.time_ms.clamp(5.0, 600.0);
        self.humanize.amount = self.humanize.amount.clamp(0.0, 1.0);
        self.humanize.max_timing_ms = self.humanize.max_timing_ms.clamp(0.0, 40.0);
        self.humanize.max_velocity_delta = self.humanize.max_velocity_delta.min(40);
        self.tone.brightness = self.tone.brightness.clamp(0.0, 1.0);
        self.tone.attack_softness = self.tone.attack_softness.clamp(0.0, 1.0);
        self
    }
}

/// One-click Expression presets for non-musicians.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExpressionPreset {
    Dry,
    ExpressiveStrings,
    SoftHumming,
    NaturalPiano,
    DarkSynthLead,
}

impl ExpressionPreset {
    pub fn config(self) -> ExpressionConfig {
        match self {
            Self::Dry => ExpressionConfig::default(),
            Self::ExpressiveStrings => ExpressionConfig {
                vibrato: VibratoConfig {
                    enabled: true,
                    rate_hz: 5.4,
                    depth_cents: 32.0,
                    delay_ms: 260.0,
                    fade_in_ms: 320.0,
                },
                glide: GlideConfig {
                    enabled: true,
                    time_ms: 65.0,
                },
                humanize: HumanizeConfig {
                    amount: 0.35,
                    max_timing_ms: 14.0,
                    max_velocity_delta: 10,
                },
                tone: ToneShapeConfig {
                    brightness: 0.82,
                    attack_softness: 0.35,
                },
            },
            Self::SoftHumming => ExpressionConfig {
                vibrato: VibratoConfig {
                    enabled: true,
                    rate_hz: 4.8,
                    depth_cents: 22.0,
                    delay_ms: 300.0,
                    fade_in_ms: 400.0,
                },
                glide: GlideConfig {
                    enabled: true,
                    time_ms: 95.0,
                },
                humanize: HumanizeConfig {
                    amount: 0.4,
                    max_timing_ms: 16.0,
                    max_velocity_delta: 12,
                },
                tone: ToneShapeConfig {
                    brightness: 0.52,
                    attack_softness: 0.55,
                },
            },
            Self::NaturalPiano => ExpressionConfig {
                vibrato: VibratoConfig::default(),
                glide: GlideConfig::default(),
                humanize: HumanizeConfig {
                    amount: 0.45,
                    max_timing_ms: 10.0,
                    max_velocity_delta: 14,
                },
                tone: ToneShapeConfig {
                    brightness: 0.92,
                    attack_softness: 0.0,
                },
            },
            Self::DarkSynthLead => ExpressionConfig {
                vibrato: VibratoConfig {
                    enabled: true,
                    rate_hz: 6.0,
                    depth_cents: 18.0,
                    delay_ms: 180.0,
                    fade_in_ms: 180.0,
                },
                glide: GlideConfig {
                    enabled: true,
                    time_ms: 45.0,
                },
                humanize: HumanizeConfig {
                    amount: 0.1,
                    max_timing_ms: 4.0,
                    max_velocity_delta: 5,
                },
                tone: ToneShapeConfig {
                    brightness: 0.78,
                    attack_softness: 0.05,
                },
            },
        }
    }
}
