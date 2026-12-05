//! Persistent `.tuneross` single-file storage, FLAC compression, and SoundFont Smart Pruning.

pub mod container;
pub mod flac_codec;
pub mod sf2_prune;

pub use container::{sha256_hex, AssetCodec, AssetKind, AssetMetadata, StorageError, TunerossFile};
pub use flac_codec::{
    compress_sf2_lossless, decode_flac_to_pcm16, decompress_sf2_lossless, encode_pcm16_flac,
    find_sf2_smpl_range, CodecError,
};
pub use sf2_prune::{build_synthetic_sf2, prune_sf2_to_used_presets, SyntheticPresetSpec};
