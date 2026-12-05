//! Closed-loop DSP audio analysis (EBU R128 LUFS, True Peak, Clipping, and FFT spectral balance)
//! designed for both UI meters and future MCP `audio_analyze` feedback.

use crate::error::AudioError;
use crate::export::{render_offline_stereo, ExportOptions};
use crate::playback::PlaybackSnapshot;
use ebur128::{EbuR128, Mode};
use rustfft::num_complex::Complex;
use rustfft::FftPlanner;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Percentage of spectral energy across 6 musical frequency bands (sums to ~100.0%).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FrequencyBands {
    /// 20 .. 60 Hz
    pub sub_pct: f32,
    /// 60 .. 250 Hz
    pub bass_pct: f32,
    /// 250 .. 1000 Hz
    pub low_mid_pct: f32,
    /// 1000 .. 4000 Hz
    pub high_mid_pct: f32,
    /// 4000 .. 8000 Hz
    pub presence_pct: f32,
    /// 8000 .. 20000 Hz
    pub air_pct: f32,
}

/// Structured audio quality report returned to UI or MCP.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioAnalysisReport {
    pub sample_rate: u32,
    pub duration_sec: f64,
    pub integrated_lufs: f64,
    pub true_peak_db: f64,
    pub sample_peak_db: f64,
    pub rms_db: f64,
    pub clipped_samples: usize,
    pub dc_offset: f32,
    pub bands: FrequencyBands,
    pub warnings: Vec<String>,
}

fn lin_to_db(val: f64) -> f64 {
    if val <= 1e-9 {
        -120.0
    } else {
        20.0 * val.log10()
    }
}

/// Analyzes stereo f32 PCM buffers for loudness (LUFS), true peak, clipping, DC offset, and FFT spectrum.
pub fn analyze_stereo(
    left: &[f32],
    right: &[f32],
    sample_rate: u32,
) -> Result<AudioAnalysisReport, AudioError> {
    let frames = left.len().min(right.len());
    if frames == 0 || sample_rate == 0 {
        return Err(AudioError::Analysis("empty audio buffer or zero sample rate".into()));
    }

    // 1. Sample Peak, RMS, Clipping, DC Offset
    let mut max_peak = 0.0f64;
    let mut sum_sq = 0.0f64;
    let mut sum_dc = 0.0f64;
    let mut clipped = 0usize;

    for i in 0..frames {
        let l = left[i] as f64;
        let r = right[i] as f64;
        max_peak = max_peak.max(l.abs()).max(r.abs());
        if l.abs() >= 0.999 || r.abs() >= 0.999 {
            clipped += 1;
        }
        sum_sq += 0.5 * (l * l + r * r);
        sum_dc += 0.5 * (l + r);
    }
    let rms = (sum_sq / frames as f64).sqrt();
    let dc_offset = (sum_dc / frames as f64) as f32;

    // 2. EBU R128 Integrated LUFS + True Peak
    let mut ebu = EbuR128::new(2, sample_rate, Mode::I | Mode::TRUE_PEAK)
        .map_err(|e| AudioError::Analysis(format!("{e:?}")))?;
    let planar = [&left[..frames], &right[..frames]];
    ebu.add_frames_planar_f32(&planar)
        .map_err(|e| AudioError::Analysis(format!("{e:?}")))?;

    let integrated_lufs = ebu.loudness_global().unwrap_or(-70.0);
    let integrated_lufs = if integrated_lufs.is_finite() {
        integrated_lufs
    } else {
        -70.0
    };
    let tp_l = ebu.true_peak(0).unwrap_or(0.0);
    let tp_r = ebu.true_peak(1).unwrap_or(0.0);
    let true_peak_db = lin_to_db(tp_l.max(tp_r));

    // 3. Averaged Hann-windowed FFT spectral balance
    let bands = compute_spectral_bands(left, right, sample_rate);

    // 4. Actionable warnings
    let mut warnings = Vec::new();
    if max_peak < 1e-5 {
        warnings.push("No audible signal detected".into());
    } else {
        if clipped > 0 || true_peak_db > -0.05 {
            warnings.push(format!("Clipping risk: {clipped} samples near 0 dBFS (True Peak {true_peak_db:.2} dB)"));
        }
        if integrated_lufs < -26.0 {
            warnings.push(format!("Mix is very quiet ({integrated_lufs:.1} LUFS)"));
        } else if integrated_lufs > -7.0 {
            warnings.push(format!("Mix is overly loud/squashed ({integrated_lufs:.1} LUFS)"));
        }
        if bands.low_mid_pct > 55.0 {
            warnings.push("Heavy low-mid buildup (250–1000 Hz) may sound muddy".into());
        }
        if dc_offset.abs() > 0.02 {
            warnings.push(format!("Noticeable DC offset ({dc_offset:+.4})"));
        }
    }

    Ok(AudioAnalysisReport {
        sample_rate,
        duration_sec: frames as f64 / sample_rate as f64,
        integrated_lufs,
        true_peak_db,
        sample_peak_db: lin_to_db(max_peak),
        rms_db: lin_to_db(rms),
        clipped_samples: clipped,
        dc_offset,
        bands,
        warnings,
    })
}

fn compute_spectral_bands(left: &[f32], right: &[f32], sample_rate: u32) -> FrequencyBands {
    const FFT_SIZE: usize = 2048;
    let frames = left.len().min(right.len());
    if frames < 64 {
        return FrequencyBands::default();
    }

    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(FFT_SIZE);

    let hann: Vec<f32> = (0..FFT_SIZE)
        .map(|i| 0.5 * (1.0 - (std::f32::consts::TAU * i as f32 / FFT_SIZE as f32).cos()))
        .collect();

    let hop = FFT_SIZE / 2;
    let mut accum = [0.0f64; 6];
    let mut buf = vec![Complex::new(0.0f32, 0.0f32); FFT_SIZE];
    let bin_hz = sample_rate as f32 / FFT_SIZE as f32;

    let mut start = 0usize;
    let mut windows = 0usize;
    while start < frames && windows < 128 {
        for i in 0..FFT_SIZE {
            let idx = start + i;
            let mono = if idx < frames {
                0.5 * (left[idx] + right[idx])
            } else {
                0.0
            };
            buf[i] = Complex::new(mono * hann[i], 0.0);
        }
        fft.process(&mut buf);

        for (bin, c) in buf.iter().enumerate().take(FFT_SIZE / 2) {
            let freq = bin as f32 * bin_hz;
            if freq < 20.0 || freq > 20_000.0 {
                continue;
            }
            let power = (c.re * c.re + c.im * c.im) as f64;
            let band = if freq < 60.0 {
                0
            } else if freq < 250.0 {
                1
            } else if freq < 1_000.0 {
                2
            } else if freq < 4_000.0 {
                3
            } else if freq < 8_000.0 {
                4
            } else {
                5
            };
            accum[band] += power;
        }

        start += hop;
        windows += 1;
    }

    let total: f64 = accum.iter().sum();
    if total <= 1e-12 {
        return FrequencyBands::default();
    }
    let pct = |i: usize| ((accum[i] / total) * 100.0) as f32;
    FrequencyBands {
        sub_pct: pct(0),
        bass_pct: pct(1),
        low_mid_pct: pct(2),
        high_mid_pct: pct(3),
        presence_pct: pct(4),
        air_pct: pct(5),
    }
}

/// Renders a project offline and runs full DSP analysis on the resulting mix.
pub fn analyze_project(
    snapshot: Arc<PlaybackSnapshot>,
    sample_rate: u32,
) -> Result<AudioAnalysisReport, AudioError> {
    let opts = ExportOptions {
        sample_rate,
        tail_sec: 0.5,
        ..Default::default()
    };
    let (l, r) = render_offline_stereo(snapshot, &opts, None);
    analyze_stereo(&l, &r, sample_rate)
}
