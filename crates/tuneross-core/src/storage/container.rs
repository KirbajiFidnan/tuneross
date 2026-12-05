//! Single-file SQLite `.tuneross` container with instant Ctrl+S, SHA-256 deduplication,
//! lossless FLAC compression for SoundFonts, and optional Smart Pruning export.

use crate::model::{AssetRef, Project};
use crate::storage::flac_codec::{
    compress_sf2_lossless, decompress_sf2_lossless, CodecError,
};
use crate::storage::sf2_prune::prune_sf2_to_used_presets;
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::path::Path;
use thiserror::Error;

const FORMAT_VERSION: &str = "1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetKind {
    SoundFont,
    AudioClip,
}

impl AssetKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::SoundFont => "soundfont",
            Self::AudioClip => "audio_clip",
        }
    }

    fn from_str(s: &str) -> Option<Self> {
        match s {
            "soundfont" => Some(Self::SoundFont),
            "audio_clip" => Some(Self::AudioClip),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetCodec {
    Raw,
    Sf2FlacSmpl,
}

impl AssetCodec {
    fn as_str(self) -> &'static str {
        match self {
            Self::Raw => "raw",
            Self::Sf2FlacSmpl => "sf2_flac_smpl",
        }
    }

    fn from_str(s: &str) -> Option<Self> {
        match s {
            "raw" => Some(Self::Raw),
            "sf2_flac_smpl" => Some(Self::Sf2FlacSmpl),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetMetadata {
    pub hash: String,
    pub kind: AssetKind,
    pub codec: AssetCodec,
    pub display_name: String,
    pub orig_size: usize,
    pub stored_size: usize,
}

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("codec error: {0}")]
    Codec(#[from] CodecError),
    #[error("project payload missing in container")]
    MissingProject,
    #[error("asset not found: {0}")]
    AssetNotFound(String),
    #[error("unknown asset codec: {0}")]
    UnknownCodec(String),
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

/// Handle to an open `.tuneross` single-file SQLite project container.
pub struct TunerossFile {
    conn: Connection,
}

impl TunerossFile {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StorageError> {
        let conn = Connection::open(path)?;
        let file = Self { conn };
        file.init_schema()?;
        Ok(file)
    }

    pub fn open_in_memory() -> Result<Self, StorageError> {
        let conn = Connection::open_in_memory()?;
        let file = Self { conn };
        file.init_schema()?;
        Ok(file)
    }

    fn init_schema(&self) -> Result<(), StorageError> {
        self.conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             CREATE TABLE IF NOT EXISTS meta (
                 key TEXT PRIMARY KEY,
                 value TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS project (
                 id INTEGER PRIMARY KEY CHECK (id = 1),
                 json TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS assets (
                 hash TEXT PRIMARY KEY,
                 kind TEXT NOT NULL,
                 codec TEXT NOT NULL,
                 display_name TEXT NOT NULL,
                 orig_size INTEGER NOT NULL,
                 data BLOB NOT NULL
             );",
        )?;
        self.conn.execute(
            "INSERT OR IGNORE INTO meta (key, value) VALUES ('format_version', ?1)",
            params![FORMAT_VERSION],
        )?;
        self.conn.execute(
            "INSERT OR IGNORE INTO meta (key, value) VALUES ('app', 'tuneross')",
            [],
        )?;
        Ok(())
    }

    /// Saves ONLY `project.json` inside a fast atomic transaction (embedded SoundFont blobs are untouched).
    pub fn save_project(&mut self, project: &Project) -> Result<(), StorageError> {
        let json = serde_json::to_string(project)?;
        self.conn.execute(
            "INSERT INTO project (id, json) VALUES (1, ?1)
             ON CONFLICT(id) DO UPDATE SET json = excluded.json",
            params![json],
        )?;
        Ok(())
    }

    /// Loads the `Project` JSON from the container.
    pub fn load_project(&self) -> Result<Project, StorageError> {
        let json: Option<String> = self
            .conn
            .query_row("SELECT json FROM project WHERE id = 1", [], |r| r.get(0))
            .optional()?;
        let json = json.ok_or(StorageError::MissingProject)?;
        Ok(serde_json::from_str(&json)?)
    }

    /// Embeds a SoundFont (.sf2) ONCE by SHA-256 hash with lossless FLAC `smpl` compression.
    /// If the exact same .sf2 is already present, skips compression and returns the existing ref.
    pub fn embed_soundfont(
        &mut self,
        display_name: impl Into<String>,
        raw_sf2: &[u8],
    ) -> Result<AssetRef, StorageError> {
        let display_name = display_name.into();
        let hash = sha256_hex(raw_sf2);
        if self.has_asset(&hash)? {
            return Ok(AssetRef::Embedded { hash, display_name });
        }

        // Compress smpl chunk losslessly with FLAC; fall back to Raw if not smaller
        let (codec, stored_bytes) = match compress_sf2_lossless(raw_sf2) {
            Ok(compressed) if compressed.len() < raw_sf2.len() => {
                (AssetCodec::Sf2FlacSmpl, compressed)
            }
            _ => (AssetCodec::Raw, raw_sf2.to_vec()),
        };

        self.conn.execute(
            "INSERT INTO assets (hash, kind, codec, display_name, orig_size, data)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                hash,
                AssetKind::SoundFont.as_str(),
                codec.as_str(),
                display_name,
                raw_sf2.len() as i64,
                stored_bytes
            ],
        )?;
        Ok(AssetRef::Embedded { hash, display_name })
    }

    /// Embeds an external audio clip (.wav / .ogg / .mp3 / .flac) ONCE by SHA-256 hash.
    pub fn embed_audio_clip(
        &mut self,
        display_name: impl Into<String>,
        raw_audio: &[u8],
    ) -> Result<AssetRef, StorageError> {
        let display_name = display_name.into();
        let hash = sha256_hex(raw_audio);
        if self.has_asset(&hash)? {
            return Ok(AssetRef::Embedded { hash, display_name });
        }
        self.conn.execute(
            "INSERT INTO assets (hash, kind, codec, display_name, orig_size, data)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                hash,
                AssetKind::AudioClip.as_str(),
                AssetCodec::Raw.as_str(),
                display_name,
                raw_audio.len() as i64,
                raw_audio
            ],
        )?;
        Ok(AssetRef::Embedded { hash, display_name })
    }

    pub fn has_asset(&self, hash: &str) -> Result<bool, StorageError> {
        let exists: Option<i64> = self
            .conn
            .query_row(
                "SELECT 1 FROM assets WHERE hash = ?1",
                params![hash],
                |r| r.get(0),
            )
            .optional()?;
        Ok(exists.is_some())
    }

    /// Loads and transparently decompresses an embedded asset back to its exact original bytes.
    pub fn load_asset(&self, hash: &str) -> Result<Vec<u8>, StorageError> {
        let row: Option<(String, Vec<u8>)> = self
            .conn
            .query_row(
                "SELECT codec, data FROM assets WHERE hash = ?1",
                params![hash],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (codec_str, data) = row.ok_or_else(|| StorageError::AssetNotFound(hash.to_owned()))?;
        let codec = AssetCodec::from_str(&codec_str)
            .ok_or_else(|| StorageError::UnknownCodec(codec_str))?;
        match codec {
            AssetCodec::Raw => Ok(data),
            AssetCodec::Sf2FlacSmpl => Ok(decompress_sf2_lossless(&data)?),
        }
    }

    /// Lists metadata for all embedded assets.
    pub fn list_assets(&self) -> Result<Vec<AssetMetadata>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT hash, kind, codec, display_name, orig_size, length(data) FROM assets ORDER BY display_name",
        )?;
        let rows = stmt.query_map([], |r| {
            let kind_s: String = r.get(1)?;
            let codec_s: String = r.get(2)?;
            Ok(AssetMetadata {
                hash: r.get(0)?,
                kind: AssetKind::from_str(&kind_s).unwrap_or(AssetKind::SoundFont),
                codec: AssetCodec::from_str(&codec_s).unwrap_or(AssetCodec::Raw),
                display_name: r.get(3)?,
                orig_size: r.get::<_, i64>(4)? as usize,
                stored_size: r.get::<_, i64>(5)? as usize,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Removes embedded assets that are no longer referenced by `project`.
    pub fn gc_unreferenced_assets(&mut self, project: &Project) -> Result<usize, StorageError> {
        let referenced = project.referenced_asset_hashes();
        let all = self.list_assets()?;
        let mut removed = 0usize;
        for asset in all {
            if !referenced.contains(&asset.hash) {
                self.conn
                    .execute("DELETE FROM assets WHERE hash = ?1", params![asset.hash])?;
                removed += 1;
            }
        }
        Ok(removed)
    }

    /// Exports a compact, shareable copy of the project with Smart Pruning applied to
    /// every embedded SoundFont (stripping unused presets & samples, then FLAC-compressing).
    pub fn export_pruned_copy(
        &self,
        project: &Project,
        dest_path: impl AsRef<Path>,
    ) -> Result<Project, StorageError> {
        let mut dest = TunerossFile::open(dest_path)?;
        let mut pruned_project = project.clone();
        let mut hash_remap = std::collections::HashMap::<String, String>::new();

        for asset in self.list_assets()? {
            if !project.referenced_asset_hashes().contains(&asset.hash) {
                continue;
            }
            let raw = self.load_asset(&asset.hash)?;
            match asset.kind {
                AssetKind::SoundFont => {
                    let used = project.used_presets_for_soundfont(&asset.hash);
                    let pruned_sf2 = prune_sf2_to_used_presets(&raw, &used)?;
                    let new_ref = dest.embed_soundfont(asset.display_name, &pruned_sf2)?;
                    if let AssetRef::Embedded { hash: new_hash, .. } = new_ref {
                        hash_remap.insert(asset.hash, new_hash);
                    }
                }
                AssetKind::AudioClip => {
                    let new_ref = dest.embed_audio_clip(asset.display_name, &raw)?;
                    if let AssetRef::Embedded { hash: new_hash, .. } = new_ref {
                        hash_remap.insert(asset.hash, new_hash);
                    }
                }
            }
        }

        // Update SoundFont hashes in the exported project if pruning produced new hashes
        for track in &mut pruned_project.tracks {
            if let crate::model::TrackKind::Instrument(inst) = &mut track.kind {
                if let AssetRef::Embedded { hash, .. } = &mut inst.soundfont {
                    if let Some(new_h) = hash_remap.get(hash.as_str()) {
                        *hash = new_h.clone();
                    }
                }
            }
        }

        dest.save_project(&pruned_project)?;
        Ok(pruned_project)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::{Command, UndoStack};
    use crate::model::InstrumentConfig;
    use crate::storage::sf2_prune::{build_synthetic_sf2, SyntheticPresetSpec};

    fn sine_samples(freq_hz: f32, sample_rate: u32, len: usize) -> Vec<i16> {
        (0..len)
            .map(|i| {
                let t = i as f32 / sample_rate as f32;
                ((t * freq_hz * std::f32::consts::TAU).sin() * 18_000.0) as i16
            })
            .collect()
    }

    #[test]
    fn sf2_flac_compression_is_bit_identical_and_smaller() {
        let sf2 = build_synthetic_sf2(&[
            SyntheticPresetSpec {
                name: "SineA4",
                bank: 0,
                preset: 0,
                root_key: 69,
                sample_rate: 44_100,
                samples: sine_samples(440.0, 44_100, 16_384),
            },
            SyntheticPresetSpec {
                name: "SineC4",
                bank: 0,
                preset: 42,
                root_key: 60,
                sample_rate: 44_100,
                samples: sine_samples(261.63, 44_100, 16_384),
            },
        ]);

        let compressed = compress_sf2_lossless(&sf2).unwrap();
        assert!(
            compressed.len() < sf2.len(),
            "expected FLAC-compressed SF2 ({}) < raw ({})",
            compressed.len(),
            sf2.len()
        );
        let restored = decompress_sf2_lossless(&compressed).unwrap();
        assert_eq!(restored, sf2, "restored SF2 must be 100% bit-identical");
    }

    #[test]
    fn sqlite_container_deduplicates_and_smart_prunes() {
        let sf2 = build_synthetic_sf2(&[
            SyntheticPresetSpec {
                name: "Piano",
                bank: 0,
                preset: 0,
                root_key: 69,
                sample_rate: 44_100,
                samples: sine_samples(440.0, 44_100, 8_192),
            },
            SyntheticPresetSpec {
                name: "Cello",
                bank: 0,
                preset: 42,
                root_key: 60,
                sample_rate: 44_100,
                samples: sine_samples(261.63, 44_100, 8_192),
            },
            SyntheticPresetSpec {
                name: "UnusedOrgan",
                bank: 0,
                preset: 19,
                root_key: 64,
                sample_rate: 44_100,
                samples: sine_samples(329.63, 44_100, 24_576),
            },
        ]);

        let mut file = TunerossFile::open_in_memory().unwrap();
        let ref1 = file.embed_soundfont("Gothic.sf2", &sf2).unwrap();
        let ref2 = file.embed_soundfont("Gothic.sf2", &sf2).unwrap();
        assert_eq!(ref1, ref2);
        // Must only be stored ONCE even when embedded twice
        assert_eq!(file.list_assets().unwrap().len(), 1);
        assert_eq!(file.list_assets().unwrap()[0].codec, AssetCodec::Sf2FlacSmpl);

        // Build project using ONLY preset 42 (Cello) across two tracks
        let mut project = Project::new("Cello Duet");
        let mut undo = UndoStack::default();
        for name in ["Cello 1", "Cello 2"] {
            undo.execute(
                &mut project,
                Command::AddInstrumentTrack {
                    name: name.into(),
                    config: InstrumentConfig {
                        soundfont: ref1.clone(),
                        bank: 0,
                        preset: 42,
                        ..Default::default()
                    },
                },
            )
            .unwrap();
        }
        file.save_project(&project).unwrap();
        let loaded = file.load_project().unwrap();
        assert_eq!(loaded, project);

        // Verify exact SF2 roundtrip
        let AssetRef::Embedded { hash, .. } = &ref1 else {
            panic!("expected embedded ref");
        };
        assert_eq!(file.load_asset(hash).unwrap(), sf2);

        // Export Smart-Pruned copy to temp file and verify massive size drop
        let tmp = std::env::temp_dir().join("tuneross_prune_test.tuneross");
        let _ = std::fs::remove_file(&tmp);
        let pruned_proj = file.export_pruned_copy(&project, &tmp).unwrap();
        let pruned_file = TunerossFile::open(&tmp).unwrap();
        let pruned_assets = pruned_file.list_assets().unwrap();
        assert_eq!(pruned_assets.len(), 1);
        assert!(
            pruned_assets[0].orig_size < sf2.len() / 2,
            "pruned SF2 ({}) should drop unused presets/samples vs original ({})",
            pruned_assets[0].orig_size,
            sf2.len()
        );
        assert_eq!(pruned_file.load_project().unwrap(), pruned_proj);
        let _ = std::fs::remove_file(&tmp);
    }
}
