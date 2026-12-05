//! Floating, resizable, closeable Export Audio dialog supporting WAV, MP3, OGG Vorbis,
//! Ogg Opus, Seamless Loop, Per-Track Stems, and live background progress bar.

use crate::state::{AppState, ExportMode};
use rossframework::egui::{self, RichText};
use rossframework::{PanelChrome, PanelContent};
use std::cell::RefCell;
use std::rc::Rc;
use tuneross_audio::{ExportFormat, WavBitDepth};

pub struct ExportDialogPanel {
    pub state: Rc<RefCell<AppState>>,
}

impl PanelContent for ExportDialogPanel {
    fn ui(&mut self, ui: &mut egui::Ui, chrome: &PanelChrome<'_>) {
        let mut st = self.state.borrow_mut();
        let is_exporting = st.export_job.is_some();
        let mut do_export = false;
        let mut do_close = false;

        ui.spacing_mut().item_spacing.y = 8.0;

        ui.add_enabled_ui(!is_exporting, |ui| {
            // 1. Format selector
            ui.label(
                RichText::new("FORMAT")
                    .size(10.0)
                    .strong()
                    .color(chrome.theme.colors.text_muted32()),
            );
            ui.horizontal(|ui| {
                for fmt in ExportFormat::ALL {
                    let selected = st.export_opts.format == fmt;
                    if ui
                        .selectable_label(selected, RichText::new(fmt.label()).strong())
                        .on_hover_text(fmt.description())
                        .clicked()
                    {
                        st.export_opts.format = fmt;
                    }
                }
            });
            ui.label(
                RichText::new(st.export_opts.format.description())
                    .size(11.0)
                    .color(chrome.theme.colors.text_muted32()),
            );

            ui.separator();

            // 2. Export mode
            ui.label(
                RichText::new("MODE")
                    .size(10.0)
                    .strong()
                    .color(chrome.theme.colors.text_muted32()),
            );
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(st.export_mode == ExportMode::FullMix, "Full Mix")
                    .clicked()
                {
                    st.export_mode = ExportMode::FullMix;
                    st.export_opts.seamless_loop = false;
                }
                if ui
                    .selectable_label(st.export_mode == ExportMode::SeamlessLoop, "Seamless Loop")
                    .on_hover_text("2-pass tail wrap-around for zero-click game loops")
                    .clicked()
                {
                    st.export_mode = ExportMode::SeamlessLoop;
                    st.export_opts.seamless_loop = true;
                }
                if ui
                    .selectable_label(st.export_mode == ExportMode::Stems, "Per-Track Stems")
                    .on_hover_text("Exports every unmuted track as a separate file")
                    .clicked()
                {
                    st.export_mode = ExportMode::Stems;
                    st.export_opts.seamless_loop = false;
                }
            });

            ui.separator();

            // 3. Format-specific quality & sample rate
            ui.label(
                RichText::new("QUALITY & SAMPLE RATE")
                    .size(10.0)
                    .strong()
                    .color(chrome.theme.colors.text_muted32()),
            );

            match st.export_opts.format {
                ExportFormat::Wav => {
                    ui.horizontal(|ui| {
                        ui.label("Bit Depth:");
                        for (bd, lbl) in [
                            (WavBitDepth::Pcm16, "16-bit"),
                            (WavBitDepth::Pcm24, "24-bit"),
                            (WavBitDepth::Float32, "32-bit Float"),
                        ] {
                            if ui
                                .selectable_label(st.export_opts.bit_depth == bd, lbl)
                                .clicked()
                            {
                                st.export_opts.bit_depth = bd;
                            }
                        }
                    });
                }
                ExportFormat::Mp3 => {
                    ui.horizontal(|ui| {
                        ui.label("Bitrate:");
                        for kbps in [128u32, 192, 256, 320] {
                            if ui
                                .selectable_label(st.export_opts.mp3_kbps == kbps, format!("{kbps}k"))
                                .clicked()
                            {
                                st.export_opts.mp3_kbps = kbps;
                            }
                        }
                    });
                }
                ExportFormat::OggVorbis => {
                    ui.horizontal(|ui| {
                        ui.label("VBR Quality:");
                        ui.add(
                            egui::Slider::new(&mut st.export_opts.ogg_quality, 0.0..=1.0)
                                .fixed_decimals(2),
                        );
                    });
                }
                ExportFormat::Opus => {
                    ui.horizontal(|ui| {
                        ui.label("Bitrate:");
                        for kbps in [64u32, 96, 128, 192, 256] {
                            if ui
                                .selectable_label(
                                    st.export_opts.opus_kbps == kbps,
                                    format!("{kbps}k"),
                                )
                                .clicked()
                            {
                                st.export_opts.opus_kbps = kbps;
                            }
                        }
                    });
                }
            }

            ui.horizontal(|ui| {
                ui.label("Sample Rate:");
                for (sr, lbl) in [(44_100u32, "44.1 kHz"), (48_000u32, "48 kHz")] {
                    if ui
                        .selectable_label(st.export_opts.sample_rate == sr, lbl)
                        .clicked()
                    {
                        st.export_opts.sample_rate = sr;
                    }
                }
                if st.export_opts.format == ExportFormat::Opus
                    && st.export_opts.sample_rate != 48_000
                {
                    ui.label(
                        RichText::new("(auto -> 48 kHz)")
                            .size(10.0)
                            .color(chrome.theme.colors.text_muted32()),
                    );
                }
            });

            if st.export_mode != ExportMode::SeamlessLoop {
                ui.horizontal(|ui| {
                    ui.label("Tail:");
                    ui.add(
                        egui::Slider::new(&mut st.export_opts.tail_sec, 0.0..=6.0)
                            .suffix(" s")
                            .fixed_decimals(1),
                    );
                });
            }
        });

        ui.add_space(4.0);
        ui.separator();

        // 4. Progress bar (always visible during export, subtle ready bar when idle)
        if let Some(job) = &st.export_job {
            let frac = job.progress_fraction();
            let stage = job.stage_text();
            let elapsed = job.started_at.elapsed().as_secs_f32();
            ui.horizontal(|ui| {
                ui.label(RichText::new(&stage).size(11.0).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{elapsed:.1}s"))
                            .size(10.0)
                            .monospace()
                            .color(chrome.theme.colors.text_muted32()),
                    );
                });
            });
            ui.add(
                egui::ProgressBar::new(frac)
                    .fill(chrome.theme.colors.selection_stroke32())
                    .show_percentage()
                    .animate(true),
            );
            ui.ctx().request_repaint();
        } else {
            // Footer actions
            ui.horizontal(|ui| {
                let btn_label = if st.export_mode == ExportMode::Stems {
                    format!("Export .{} Stems...", st.export_opts.format.extension())
                } else {
                    format!("Export .{}...", st.export_opts.format.extension())
                };
                let accent = chrome.theme.colors.selection_stroke32();
                if ui
                    .add(
                        egui::Button::new(RichText::new(&btn_label).strong())
                            .fill(chrome.theme.colors.selection_bg_fill32())
                            .stroke(egui::Stroke::new(1.0, accent)),
                    )
                    .clicked()
                {
                    do_export = true;
                }
                if ui.button("Close").clicked() {
                    do_close = true;
                }
            });
        }

        if do_export {
            let opts = st.export_opts;
            let mode = st.export_mode;
            let safe_proj: String = st
                .project
                .name
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            let base = if safe_proj.is_empty() {
                "mix".to_owned()
            } else {
                safe_proj
            };

            if mode == ExportMode::Stems {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    st.start_export_stems(dir, opts);
                }
            } else {
                let ext = opts.format.extension();
                let default_name = if mode == ExportMode::SeamlessLoop {
                    format!("{base}_loop.{ext}")
                } else {
                    format!("{base}.{ext}")
                };
                if let Some(mut p) = rfd::FileDialog::new()
                    .set_file_name(&default_name)
                    .add_filter(opts.format.description(), &[ext])
                    .save_file()
                {
                    if p.extension().is_none() {
                        p.set_extension(ext);
                    }
                    st.start_export_audio(p, opts);
                }
            }
        } else if do_close {
            st.export_dialog_open = false;
        }
    }
}
