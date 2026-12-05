//! Shared Arc<SoundFont> registry, preset listing, and per-track Synthesizer factory.

use crate::error::AudioError;
use rustysynth::{SoundFont, Synthesizer, SynthesizerSettings};
use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;
use tuneross_core::AssetRef;

/// Pitch bend range in semitones configured on each track synthesizer (±12 semitones
/// so both subtle vibrato and wide portamento glides work cleanly).
pub const PITCH_BEND_RANGE_SEMITONES: f32 = 12.0;

/// Metadata for a single preset inside a SoundFont (.sf2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetInfo {
    pub bank: i32,
    pub preset: i32,
    pub name: String,
}

/// Holds loaded SoundFonts in memory ONCE via `Arc<SoundFont>` so any number of tracks
/// can run independent `Synthesizer` instances without duplicating PCM sample memory.
#[derive(Default, Clone)]
pub struct SoundFontRegistry {
    builtin: Option<Arc<SoundFont>>,
    embedded: HashMap<String, Arc<SoundFont>>,
}

impl SoundFontRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_builtin_bytes(&mut self, sf2_bytes: &[u8]) -> Result<(), AudioError> {
        let sf = load_soundfont(sf2_bytes)?;
        self.builtin = Some(sf);
        Ok(())
    }

    pub fn register_embedded_bytes(
        &mut self,
        hash: impl Into<String>,
        sf2_bytes: &[u8],
    ) -> Result<(), AudioError> {
        let hash = hash.into();
        if self.embedded.contains_key(&hash) {
            return Ok(());
        }
        let sf = load_soundfont(sf2_bytes)?;
        self.embedded.insert(hash, sf);
        Ok(())
    }

    pub fn get(&self, asset: &AssetRef) -> Option<Arc<SoundFont>> {
        match asset {
            AssetRef::BuiltinDefault => self.builtin.clone(),
            AssetRef::Embedded { hash, .. } => self.embedded.get(hash).cloned(),
        }
    }

    /// Lists all presets sorted by `(bank, preset)` for UI browsers and MCP `sf2_list_presets`.
    pub fn list_presets(&self, asset: &AssetRef) -> Option<Vec<PresetInfo>> {
        let sf = self.get(asset)?;
        let mut list: Vec<PresetInfo> = sf
            .get_presets()
            .iter()
            .map(|p| PresetInfo {
                bank: p.get_bank_number(),
                preset: p.get_patch_number(),
                name: p.get_name().trim().to_owned(),
            })
            .collect();
        list.sort_by_key(|p| (p.bank, p.preset));
        Some(list)
    }
}

pub fn load_soundfont(bytes: &[u8]) -> Result<Arc<SoundFont>, AudioError> {
    let mut cursor = Cursor::new(bytes);
    let sf = SoundFont::new(&mut cursor).map_err(|e| AudioError::SoundFont(e.to_string()))?;
    Ok(Arc::new(sf))
}

/// Creates a dedicated per-track `Synthesizer` sharing `sf`, configured for `(bank, preset)`
/// with internal SF2 reverb/chorus disabled (Tuneross applies its own per-track DSP FX chain).
pub fn create_track_synthesizer(
    sf: &Arc<SoundFont>,
    sample_rate: i32,
    bank: i32,
    preset: i32,
) -> Result<Synthesizer, AudioError> {
    let mut settings = SynthesizerSettings::new(sample_rate.clamp(16_000, 192_000));
    settings.enable_reverb_and_chorus = false;
    settings.maximum_polyphony = 48;

    let mut synth =
        Synthesizer::new(sf, &settings).map_err(|e| AudioError::Synth(e.to_string()))?;

    // Use channel 9 for GM percussion bank 128 if requested, else channel 0
    let ch = if bank == 128 { 9 } else { 0 };
    // Bank Select MSB (CC 0)
    synth.process_midi_message(ch, 0xB0, 0, bank.clamp(0, 128));
    // Program Change
    synth.process_midi_message(ch, 0xC0, preset.clamp(0, 127), 0);

    // Configure RPN 0,0 (Pitch Bend Sensitivity) to ±12 semitones
    synth.process_midi_message(ch, 0xB0, 101, 0);
    synth.process_midi_message(ch, 0xB0, 100, 0);
    synth.process_midi_message(ch, 0xB0, 6, PITCH_BEND_RANGE_SEMITONES as i32);
    synth.process_midi_message(ch, 0xB0, 38, 0);

    Ok(synth)
}

/// Helper to convert a pitch offset in semitones to 14-bit MIDI pitch bend `(lsb, msb)`.
pub fn semitones_to_pitch_bend(semitones: f32) -> (i32, i32) {
    let norm = (semitones / PITCH_BEND_RANGE_SEMITONES).clamp(-1.0, 1.0);
    let val = ((norm * 8191.0).round() as i32 + 8192).clamp(0, 16383);
    (val & 0x7F, (val >> 7) & 0x7F)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tuneross_core::{build_synthetic_sf2, SyntheticPresetSpec};

    #[test]
    fn loads_synthetic_sf2_lists_presets_and_renders_audio() {
        let samples: Vec<i16> = (0..4096)
            .map(|i| {
                let t = i as f32 / 44_100.0;
                ((t * 440.0 * std::f32::consts::TAU).sin() * 20_000.0) as i16
            })
            .collect();
        let sf2 = build_synthetic_sf2(&[
            SyntheticPresetSpec {
                name: "TestPiano",
                bank: 0,
                preset: 0,
                root_key: 69,
                sample_rate: 44_100,
                samples: samples.clone(),
            },
            SyntheticPresetSpec {
                name: "TestCello",
                bank: 0,
                preset: 42,
                root_key: 69,
                sample_rate: 44_100,
                samples,
            },
        ]);

        let mut reg = SoundFontRegistry::new();
        reg.register_builtin_bytes(&sf2).unwrap();
        let presets = reg.list_presets(&AssetRef::BuiltinDefault).unwrap();
        assert_eq!(presets.len(), 2);
        assert_eq!(presets[0].name, "TestPiano");
        assert_eq!(presets[1].preset, 42);

        let sf = reg.get(&AssetRef::BuiltinDefault).unwrap();
        let mut synth = create_track_synthesizer(&sf, 48_000, 0, 42).unwrap();
        synth.note_on(0, 69, 110);
        let mut left = vec![0.0f32; 2048];
        let mut right = vec![0.0f32; 2048];
        synth.render(&mut left, &mut right);

        let peak = left.iter().chain(right.iter()).fold(0.0f32, |a, &b| a.max(b.abs()));
        assert!(peak > 0.05, "synthesizer should produce audible signal, peak={peak}");
        assert!(left.iter().all(|s| s.is_finite()));
    }
}
