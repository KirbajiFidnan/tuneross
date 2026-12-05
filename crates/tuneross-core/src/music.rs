//! Music theory guardrails: Scale Lock, Chord Stamp, and theory_check analysis.

use crate::ids::{NoteId, PatternId, TrackId};
use crate::model::{Project, TrackKind};
use serde::{Deserialize, Serialize};

/// Pitch class 0..=11 (C = 0, C# = 1, ..., B = 11).
pub type PitchClass = u8;

/// Common musical scales for game soundtracks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScaleKind {
    Chromatic,
    Major,
    Minor,
    HarmonicMinor,
    Dorian,
    Phrygian,
    Lydian,
    Mixolydian,
    PentatonicMajor,
    PentatonicMinor,
    Blues,
}

impl ScaleKind {
    /// Semitone intervals relative to root (0..12).
    pub const fn intervals(self) -> &'static [u8] {
        match self {
            Self::Chromatic => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            Self::Major => &[0, 2, 4, 5, 7, 9, 11],
            Self::Minor => &[0, 2, 3, 5, 7, 8, 10],
            Self::HarmonicMinor => &[0, 2, 3, 5, 7, 8, 11],
            Self::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Self::Phrygian => &[0, 1, 3, 5, 7, 8, 10],
            Self::Lydian => &[0, 2, 4, 6, 7, 9, 11],
            Self::Mixolydian => &[0, 2, 4, 5, 7, 9, 10],
            Self::PentatonicMajor => &[0, 2, 4, 7, 9],
            Self::PentatonicMinor => &[0, 3, 5, 7, 10],
            Self::Blues => &[0, 3, 5, 6, 7, 10],
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Chromatic => "Chromatic",
            Self::Major => "Major",
            Self::Minor => "Natural Minor",
            Self::HarmonicMinor => "Harmonic Minor",
            Self::Dorian => "Dorian",
            Self::Phrygian => "Phrygian",
            Self::Lydian => "Lydian",
            Self::Mixolydian => "Mixolydian",
            Self::PentatonicMajor => "Major Pentatonic",
            Self::PentatonicMinor => "Minor Pentatonic",
            Self::Blues => "Blues",
        }
    }
}

/// 3-mode Scale Lock behavior for Piano Roll guardrails.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScaleLockMode {
    Off,
    Highlight,
    Snap,
}

/// Project-wide scale configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScaleConfig {
    /// Root pitch class (0 = C .. 11 = B).
    pub root: PitchClass,
    pub kind: ScaleKind,
    pub mode: ScaleLockMode,
}

impl Default for ScaleConfig {
    fn default() -> Self {
        Self {
            root: 9, // A Minor — most popular default for game soundtracks
            kind: ScaleKind::Minor,
            mode: ScaleLockMode::Highlight,
        }
    }
}

impl ScaleConfig {
    pub fn new(root: PitchClass, kind: ScaleKind, mode: ScaleLockMode) -> Self {
        Self {
            root: root % 12,
            kind,
            mode,
        }
    }

    /// Returns true if the MIDI pitch (0..=127) belongs to this scale.
    pub fn is_in_scale(&self, midi_pitch: u8) -> bool {
        let rel = (midi_pitch % 12 + 12 - (self.root % 12)) % 12;
        self.kind.intervals().contains(&rel)
    }

    /// Snaps a MIDI pitch to the nearest note in this scale (preferring downward on ties).
    pub fn snap_pitch(&self, midi_pitch: u8) -> u8 {
        let clamped = midi_pitch.min(127);
        if self.is_in_scale(clamped) {
            return clamped;
        }
        for delta in 1..=6u8 {
            if clamped >= delta && self.is_in_scale(clamped - delta) {
                return clamped - delta;
            }
            if clamped + delta <= 127 && self.is_in_scale(clamped + delta) {
                return clamped + delta;
            }
        }
        clamped
    }

    /// Applies Scale Lock according to `self.mode`: snaps only in `Snap` mode.
    pub fn apply_lock(&self, midi_pitch: u8) -> u8 {
        match self.mode {
            ScaleLockMode::Snap => self.snap_pitch(midi_pitch),
            ScaleLockMode::Off | ScaleLockMode::Highlight => midi_pitch.min(127),
        }
    }

    /// Returns all MIDI pitches in this scale in ascending order (0..=127).
    pub fn all_scale_pitches(&self) -> Vec<u8> {
        (0..=127u8).filter(|&p| self.is_in_scale(p)).collect()
    }
}

/// Chord stamp types for one-click chord placement in Piano Roll.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChordKind {
    DiatonicTriad,
    DiatonicSeventh,
    Major,
    Minor,
    Diminished,
    Augmented,
    Sus2,
    Sus4,
    Major7,
    Minor7,
    Dominant7,
    Power5,
}

/// Builds MIDI pitches for a chord rooted at `root_pitch`.
/// For `DiatonicTriad` / `DiatonicSeventh`, steps are chosen strictly within `scale`.
pub fn build_chord(root_pitch: u8, kind: ChordKind, scale: &ScaleConfig) -> Vec<u8> {
    let root = root_pitch.min(127);
    match kind {
        ChordKind::DiatonicTriad | ChordKind::DiatonicSeventh => {
            let snapped = scale.snap_pitch(root);
            let scale_notes = scale.all_scale_pitches();
            let Some(idx) = scale_notes.iter().position(|&p| p == snapped) else {
                return vec![snapped];
            };
            let steps: &[usize] = match kind {
                ChordKind::DiatonicTriad => &[0, 2, 4],
                ChordKind::DiatonicSeventh => &[0, 2, 4, 6],
                _ => unreachable!(),
            };
            steps
                .iter()
                .filter_map(|&offset| scale_notes.get(idx + offset).copied())
                .collect()
        }
        other => {
            let intervals: &[u8] = match other {
                ChordKind::Major => &[0, 4, 7],
                ChordKind::Minor => &[0, 3, 7],
                ChordKind::Diminished => &[0, 3, 6],
                ChordKind::Augmented => &[0, 4, 8],
                ChordKind::Sus2 => &[0, 2, 7],
                ChordKind::Sus4 => &[0, 5, 7],
                ChordKind::Major7 => &[0, 4, 7, 11],
                ChordKind::Minor7 => &[0, 3, 7, 10],
                ChordKind::Dominant7 => &[0, 4, 7, 10],
                ChordKind::Power5 => &[0, 7, 12],
                ChordKind::DiatonicTriad | ChordKind::DiatonicSeventh => unreachable!(),
            };
            intervals
                .iter()
                .filter_map(|&semi| root.checked_add(semi).filter(|&p| p <= 127))
                .collect()
        }
    }
}

/// Builds a 1-note or 3-note scale-locked voicing anchored at `anchor_pitch`:
/// - `direction == 0`: single note `[snapped]`
/// - `direction > 0` (Ctrl+Click): `snapped` + 2 higher diatonic triad tones (`+2, +4` scale steps)
/// - `direction < 0` (Alt+Click): `snapped` + 2 lower diatonic triad tones (`-2, -4` scale steps)
pub fn build_scale_voicing(anchor_pitch: u8, direction: i8, scale: &ScaleConfig) -> Vec<u8> {
    let clamped = anchor_pitch.min(127);
    if direction == 0 {
        return vec![scale.apply_lock(clamped)];
    }
    let snapped = scale.snap_pitch(clamped);
    let scale_notes = scale.all_scale_pitches();
    let Some(idx) = scale_notes.iter().position(|&p| p == snapped) else {
        return vec![snapped];
    };
    let mut out = vec![snapped];
    if direction > 0 {
        for step in [2usize, 4usize] {
            if let Some(&p) = scale_notes.get(idx + step) {
                out.push(p);
            }
        }
    } else {
        for step in [2usize, 4usize] {
            if let Some(target_idx) = idx.checked_sub(step) {
                if let Some(&p) = scale_notes.get(target_idx) {
                    out.push(p);
                }
            }
        }
    }
    out
}

/// Builds an upper (direction >= 0) or lower (direction < 0) diatonic Triad or 7th chord
/// anchored at anchor_pitch within scale.
pub fn build_scale_chord(
    anchor_pitch: u8,
    kind: ChordKind,
    direction: i8,
    scale: &ScaleConfig,
) -> Vec<u8> {
    if direction >= 0 {
        return build_chord(anchor_pitch, kind, scale);
    }
    let snapped = scale.snap_pitch(anchor_pitch.min(127));
    let scale_notes = scale.all_scale_pitches();
    let Some(idx) = scale_notes.iter().position(|&p| p == snapped) else {
        return vec![snapped];
    };
    let steps: &[usize] = match kind {
        ChordKind::DiatonicSeventh => &[0, 2, 4, 6],
        _ => &[0, 2, 4],
    };
    steps
        .iter()
        .filter_map(|&offset| idx.checked_sub(offset).and_then(|i| scale_notes.get(i).copied()))
        .collect()
}

/// Human-readable MIDI note name (e.g. 60 -> "C4").
pub fn midi_note_name(pitch: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let name = NAMES[(pitch % 12) as usize];
    let octave = (pitch / 12) as i32 - 1;
    format!("{name}{octave}")
}

/// Issue detected by `theory_check`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutOfScaleNote {
    pub track_id: TrackId,
    pub pattern_id: PatternId,
    pub note_id: NoteId,
    pub pitch: u8,
    pub suggested_pitch: u8,
}

/// Result of running music theory quality checks on a project (useful for UI and MCP).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TheoryCheckReport {
    pub total_notes_checked: usize,
    pub out_of_scale: Vec<OutOfScaleNote>,
    pub low_register_clashes: usize,
}

/// Checks non-percussion instrument tracks for out-of-scale notes and muddy low-register clashes.
pub fn theory_check(project: &Project) -> TheoryCheckReport {
    let mut report = TheoryCheckReport::default();
    let scale = &project.scale;

    for track in &project.tracks {
        let TrackKind::Instrument(inst) = &track.kind else {
            continue;
        };
        // Skip General MIDI percussion bank (bank 128)
        if inst.bank == 128 {
            continue;
        }
        // Collect unique pattern IDs used on this track
        let mut seen_patterns = Vec::new();
        for clip in &track.clips {
            if let Some(pid) = clip.pattern_id() {
                if !seen_patterns.contains(&pid) {
                    seen_patterns.push(pid);
                }
            }
        }
        for pid in seen_patterns {
            if let Some(pat) = project.patterns.iter().find(|p| p.id == pid) {
                for note in &pat.notes {
                    report.total_notes_checked += 1;
                    if !scale.is_in_scale(note.pitch) {
                        report.out_of_scale.push(OutOfScaleNote {
                            track_id: track.id,
                            pattern_id: pat.id,
                            note_id: note.id,
                            pitch: note.pitch,
                            suggested_pitch: scale.snap_pitch(note.pitch),
                        });
                    }
                }
                // Check simultaneous narrow intervals below C3 (MIDI 48) inside the pattern
                for (i, a) in pat.notes.iter().enumerate() {
                    if a.pitch >= 48 {
                        continue;
                    }
                    for b in &pat.notes[i + 1..] {
                        if b.pitch >= 48 {
                            continue;
                        }
                        let overlaps = a.start_tick < b.end_tick() && b.start_tick < a.end_tick();
                        let interval = a.pitch.abs_diff(b.pitch);
                        if overlaps && (1..=4).contains(&interval) {
                            report.low_register_clashes += 1;
                        }
                    }
                }
            }
        }
    }

    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_minor_scale_membership_and_snapping() {
        let scale = ScaleConfig::new(9, ScaleKind::Minor, ScaleLockMode::Snap);
        // White keys are in A minor
        assert!(scale.is_in_scale(60)); // C4
        assert!(scale.is_in_scale(69)); // A4
        assert!(!scale.is_in_scale(61)); // C#4
        assert_eq!(scale.snap_pitch(61), 60);
        assert_eq!(scale.apply_lock(61), 60);
        assert_eq!(midi_note_name(60), "C4");
    }

    #[test]
    fn diatonic_chord_stamp_stays_in_scale() {
        let scale = ScaleConfig::new(0, ScaleKind::Major, ScaleLockMode::Highlight);
        // D minor triad in C major: D4(62), F4(65), A4(69)
        let chord = build_chord(62, ChordKind::DiatonicTriad, &scale);
        assert_eq!(chord, vec![62, 65, 69]);
        assert!(chord.iter().all(|&p| scale.is_in_scale(p)));
    }

    #[test]
    fn scale_voicing_single_lower_and_higher_triads() {
        let scale = ScaleConfig::new(9, ScaleKind::Minor, ScaleLockMode::Snap);
        // Single note on A4 (69)
        assert_eq!(build_scale_voicing(69, 0, &scale), vec![69]);
        // Ctrl+Click (higher): A4 (69), C5 (72), E5 (76)
        assert_eq!(build_scale_voicing(69, 1, &scale), vec![69, 72, 76]);
        // Alt+Click (lower): A4 (69), F4 (65), D4 (62)
        assert_eq!(build_scale_voicing(69, -1, &scale), vec![69, 65, 62]);
        // Lower 7th (Alt+Click in 7th mode): A4 (69), F4 (65), D4 (62), B3 (59)
        assert_eq!(
            build_scale_chord(69, ChordKind::DiatonicSeventh, -1, &scale),
            vec![69, 65, 62, 59]
        );
        // Upper 7th (Ctrl/plain Click in 7th mode): A4 (69), C5 (72), E5 (76), G5 (79)
        assert_eq!(
            build_scale_chord(69, ChordKind::DiatonicSeventh, 1, &scale),
            vec![69, 72, 76, 79]
        );
    }
}
