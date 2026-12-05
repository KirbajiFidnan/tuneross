//! Right Dock Track Inspector with 3 focused tabs: Instrument/Clip, Expression (Vibrato/Glide/Humanize), and FX Chain.

use crate::state::{AppState, InspectorTab};
use rossframework::egui;
use rossframework::widgets::pro_slider;
use rossframework::icons;
use rossframework::{ButtonStyle, PanelChrome, PanelContent};
use std::cell::RefCell;
use std::rc::Rc;
use tuneross_core::{
    ClipKind, Command, DelayDivision, DistortionMode, ExpressionPreset, FxKind, FxTarget,
    SidechainSource, TrackKind,
};

pub struct InspectorPanel {
    pub state: Rc<RefCell<AppState>>,
}

impl PanelContent for InspectorPanel {
    fn ui(&mut self, ui: &mut egui::Ui, chrome: &PanelChrome<'_>) {
        let mut st = self.state.borrow_mut();

        let Some(tid) = st.selected_track else {
            ui.label("Select a track in Playlist to inspect.");
            return;
        };
        let Some(track) = st.project.track(tid).cloned() else {
            ui.label("Track not found.");
            return;
        };

        // Pyxross-style flat underlined tab strip
        let tab_strip_h = 26.0;
        let (strip_rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width().max(60.0), tab_strip_h),
            egui::Sense::hover(),
        );
        let tp = ui.painter();
        tp.rect_filled(strip_rect, 0.0, chrome.colors.panel_header_bg32());
        tp.hline(
            strip_rect.x_range(),
            strip_rect.bottom(),
            egui::Stroke::new(1.0, chrome.colors.panel_border32()),
        );
        let fx_tab_lbl = format!("FX ({})", track.fx_chain.len());
        let tabs = [
            (InspectorTab::Instrument, "Track"),
            (InspectorTab::Expression, "Expression"),
            (InspectorTab::Fx, fx_tab_lbl.as_str()),
        ];
        let seg_w = strip_rect.width() / tabs.len() as f32;
        for (i, (tab_kind, lbl)) in tabs.iter().enumerate() {
            let r = egui::Rect::from_min_max(
                egui::pos2(strip_rect.left() + i as f32 * seg_w, strip_rect.top()),
                egui::pos2(strip_rect.left() + (i + 1) as f32 * seg_w, strip_rect.bottom()),
            );
            let active = st.inspector_tab == *tab_kind;
            let resp = ui.interact(r, egui::Id::new(("inspector_tab", i)), egui::Sense::click());
            if active {
                tp.rect_filled(r, 0.0, chrome.colors.panel_bg32());
                tp.rect_filled(
                    egui::Rect::from_min_max(egui::pos2(r.left(), r.bottom() - 2.0), r.max),
                    0.0,
                    chrome.colors.selection_stroke32(),
                );
            } else if resp.hovered() {
                tp.rect_filled(r, 0.0, chrome.colors.panel_bg32().linear_multiply(0.8));
            }
            tp.text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                *lbl,
                egui::FontId::proportional(11.0),
                if active || resp.hovered() {
                    chrome.colors.text_primary32()
                } else {
                    chrome.colors.text_muted32()
                },
            );
            if resp.clicked() {
                st.inspector_tab = *tab_kind;
            }
        }

        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(8, 8))
            .show(ui, |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| match st.inspector_tab {
            InspectorTab::Instrument => {
                let mut name = track.name.clone();
                ui.label(
                    egui::RichText::new("TRACK NAME")
                        .size(10.0)
                        .strong()
                        .color(chrome.colors.text_muted32()),
                );
                ui.add_space(2.0);
                if ui
                    .add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY))
                    .lost_focus()
                    && name != track.name
                {
                    let _ = st.dispatch(Command::RenameTrack { track_id: tid, name });
                }
                ui.add_space(10.0);

                match &track.kind {
                    TrackKind::Instrument(inst) => {
                        let sf_label = match &inst.soundfont {
                            tuneross_core::AssetRef::BuiltinDefault => "Built-in GM Starter",
                            tuneross_core::AssetRef::Embedded { display_name, .. } => display_name.as_str(),
                        };
                        ui.label(
                            egui::RichText::new("INSTRUMENT")
                                .size(10.0)
                                .strong()
                                .color(chrome.colors.text_muted32()),
                        );
                        ui.add_space(3.0);
                        ui.label(
                            egui::RichText::new(sf_label)
                                .size(11.5)
                                .color(chrome.colors.text_primary32()),
                        );
                        ui.label(
                            egui::RichText::new(format!("Bank {}  •  Preset {}", inst.bank, inst.preset))
                                .size(10.5)
                                .color(chrome.colors.text_muted32()),
                        );
                        ui.add_space(8.0);
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(format!("{}  Preview (C4)", icons::PLAY))
                                        .size(11.0)
                                        .color(chrome.colors.text_primary32()),
                                )
                                .fill(chrome.colors.list_bg32())
                                .stroke(egui::Stroke::new(1.0, chrome.colors.panel_border32())),
                            )
                            .clicked()
                        {
                            st.audition_note(60, 105);
                        }
                    }
                    TrackKind::Audio => {
                        ui.label("Audio Clip Track");
                        if let Some(cid) = st.selected_clip {
                            if let Some(clip) = track.clips.iter().find(|c| c.id == cid) {
                                if let ClipKind::Audio {
                                    mut trim_start_sec,
                                    mut fade_in_sec,
                                    mut fade_out_sec,
                                    mut gain,
                                    ..
                                } = clip.kind
                                {
                                    let mut changed = false;
                                    ui.add_space(6.0);
                                    ui.label(format!("Clip Gain: {:.2}x", gain));
                                    changed |= pro_slider(ui, "clip_gain", &mut gain, 0.0..=2.0, false).changed();
                                    ui.label(format!("Fade In: {:.2} s", fade_in_sec));
                                    changed |= pro_slider(ui, "clip_fi", &mut fade_in_sec, 0.0..=2.0, false).changed();
                                    ui.label(format!("Fade Out: {:.2} s", fade_out_sec));
                                    changed |= pro_slider(ui, "clip_fo", &mut fade_out_sec, 0.0..=2.0, false).changed();
                                    let mut trim_f32 = trim_start_sec as f32;
                                    ui.label(format!("Trim Start: {:.2} s", trim_f32));
                                    if pro_slider(ui, "clip_trim", &mut trim_f32, 0.0..=10.0, false).changed() {
                                        trim_start_sec = trim_f32 as f64;
                                        changed = true;
                                    }
                                    if changed {
                                        let _ = st.dispatch(Command::UpdateAudioClipParams {
                                            track_id: tid,
                                            clip_id: cid,
                                            trim_start_sec,
                                            fade_in_sec,
                                            fade_out_sec,
                                            gain,
                                        });
                                    }
                                }
                            }
                        }
                    }
                }

                ui.add_space(14.0);
                ui.separator();
                ui.add_space(6.0);
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new(format!("{}  Delete Track", icons::TRASH))
                                .size(11.0)
                                .color(chrome.colors.text_muted32()),
                        )
                        .frame(false),
                    )
                    .clicked()
                {
                    let _ = st.dispatch(Command::RemoveTrack { track_id: tid });
                    st.selected_track = st.project.tracks.first().map(|t| t.id);
                }
            }

            InspectorTab::Expression => {
                let TrackKind::Instrument(inst) = &track.kind else {
                    ui.label("Expression applies to SoundFont Instrument tracks.");
                    return;
                };
                let mut expr = inst.expression;
                let mut changed = false;

                ui.label(egui::RichText::new("Quick Profiles").strong().size(11.0));
                ui.horizontal_wrapped(|ui| {
                    for (label, preset) in [
                        ("Dry", ExpressionPreset::Dry),
                        ("Strings", ExpressionPreset::ExpressiveStrings),
                        ("Humming", ExpressionPreset::SoftHumming),
                        ("Piano", ExpressionPreset::NaturalPiano),
                        ("Dark Synth", ExpressionPreset::DarkSynthLead),
                    ] {
                        if ui.small_button(label).clicked() {
                            expr = preset.config();
                            changed = true;
                        }
                    }
                });
                ui.separator();

                // Vibrato
                changed |= ui.checkbox(&mut expr.vibrato.enabled, "Vibrato LFO").changed();
                if expr.vibrato.enabled {
                    ui.label(format!("Rate: {:.1} Hz", expr.vibrato.rate_hz));
                    changed |= pro_slider(ui, "vib_rate", &mut expr.vibrato.rate_hz, 1.0..=10.0, false).changed();
                    ui.label(format!("Depth: {:.0} cents", expr.vibrato.depth_cents));
                    changed |= pro_slider(ui, "vib_depth", &mut expr.vibrato.depth_cents, 0.0..=100.0, false).changed();
                    ui.label(format!("Delay: {:.0} ms", expr.vibrato.delay_ms));
                    changed |= pro_slider(ui, "vib_delay", &mut expr.vibrato.delay_ms, 0.0..=1000.0, false).changed();
                    ui.label(format!("Fade-In: {:.0} ms", expr.vibrato.fade_in_ms));
                    changed |= pro_slider(ui, "vib_fade", &mut expr.vibrato.fade_in_ms, 0.0..=1000.0, false).changed();
                }
                ui.separator();

                // Glide / Portamento
                changed |= ui.checkbox(&mut expr.glide.enabled, "Portamento / Glide").changed();
                if expr.glide.enabled {
                    ui.label(format!("Glide Time: {:.0} ms", expr.glide.time_ms));
                    changed |= pro_slider(ui, "glide_ms", &mut expr.glide.time_ms, 10.0..=300.0, false).changed();
                }
                ui.separator();

                // Humanize
                ui.label(format!("Humanize: {:.0}%", expr.humanize.amount * 100.0));
                changed |= pro_slider(ui, "hum_amt", &mut expr.humanize.amount, 0.0..=1.0, false).changed();

                // Tone & Attack
                ui.label(format!("Tone Brightness: {:.0}%", expr.tone.brightness * 100.0));
                changed |= pro_slider(ui, "tone_br", &mut expr.tone.brightness, 0.0..=1.0, false).changed();
                ui.label(format!("Soft Attack Swell: {:.0}%", expr.tone.attack_softness * 100.0));
                changed |= pro_slider(ui, "tone_atk", &mut expr.tone.attack_softness, 0.0..=1.0, false).changed();

                if changed {
                    let _ = st.dispatch(Command::SetTrackExpression {
                        track_id: tid,
                        expression: expr,
                    });
                }
            }

            InspectorTab::Fx => {
                if chrome
                    .button(ui, &format!("{} Add FX", icons::PLUS), ButtonStyle::plain())
                    .on_hover_text("Open floating FX catalog")
                    .clicked()
                {
                    st.fx_picker_open = true;
                }
                ui.separator();

                let other_tracks: Vec<(tuneross_core::TrackId, String)> = st
                    .project
                    .tracks
                    .iter()
                    .filter(|t| t.id != tid)
                    .map(|t| (t.id, t.name.clone()))
                    .collect();

                for slot in &track.fx_chain {
                    let mut enabled = slot.enabled;
                    let mut kind = slot.kind;
                    let mut params_changed = false;
                    let mut remove_me = false;

                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut enabled, slot.kind.display_name()).changed() {
                                let _ = st.dispatch(Command::SetFxEnabled {
                                    target: FxTarget::Track(tid),
                                    slot_id: slot.id,
                                    enabled,
                                });
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button(icons::CLOSE).clicked() {
                                    remove_me = true;
                                }
                            });
                        });

                        let sid = slot.id.raw();
                        match &mut kind {
                            FxKind::EqFilter(p) => {
                                ui.label(format!("Low: {:+.1} dB", p.low_db));
                                params_changed |= pro_slider(ui, &format!("eq_l_{sid}"), &mut p.low_db, -12.0..=12.0, true).changed();
                                ui.label(format!("Mid: {:+.1} dB", p.mid_db));
                                params_changed |= pro_slider(ui, &format!("eq_m_{sid}"), &mut p.mid_db, -12.0..=12.0, true).changed();
                                ui.label(format!("High: {:+.1} dB", p.high_db));
                                params_changed |= pro_slider(ui, &format!("eq_h_{sid}"), &mut p.high_db, -12.0..=12.0, true).changed();
                                ui.label(format!("LowPass: {:.0} Hz", p.low_pass_hz));
                                params_changed |= pro_slider(ui, &format!("eq_lp_{sid}"), &mut p.low_pass_hz, 120.0..=20000.0, false).changed();
                            }
                            FxKind::Reverb(p) => {
                                ui.label(format!("Room/Cathedral: {:.0}%", p.room_size * 100.0));
                                params_changed |= pro_slider(ui, &format!("rv_sz_{sid}"), &mut p.room_size, 0.0..=1.0, false).changed();
                                ui.label(format!("Damping: {:.0}%", p.damping * 100.0));
                                params_changed |= pro_slider(ui, &format!("rv_dm_{sid}"), &mut p.damping, 0.0..=1.0, false).changed();
                                ui.label(format!("Dry: {:.0}%", p.dry * 100.0));
                                params_changed |= pro_slider(ui, &format!("rv_dr_{sid}"), &mut p.dry, 0.0..=1.5, false).changed();
                                ui.label(format!("Wet: {:.0}%", p.wet * 100.0));
                                params_changed |= pro_slider(ui, &format!("rv_wt_{sid}"), &mut p.wet, 0.0..=1.5, false).changed();
                                ui.label(format!("Crossing: {:.0}%", p.crossing * 100.0));
                                params_changed |= pro_slider(ui, &format!("rv_cr_{sid}"), &mut p.crossing, 0.0..=1.0, false).changed();
                                ui.label(format!("Mix: {:.0}%", p.mix * 100.0));
                                params_changed |= pro_slider(ui, &format!("rv_mx_{sid}"), &mut p.mix, 0.0..=1.0, false).changed();
                            }
                            FxKind::Delay(p) => {
                                ui.horizontal(|ui| {
                                    for (lbl, div) in [
                                        ("1/16", DelayDivision::Sixteenth),
                                        ("1/8", DelayDivision::Eighth),
                                        ("3/16", DelayDivision::DottedEighth),
                                        ("1/4", DelayDivision::Quarter),
                                    ] {
                                        if ui.selectable_label(p.division == div, lbl).clicked() {
                                            p.division = div;
                                            params_changed = true;
                                        }
                                    }
                                });
                                ui.label(format!("Feedback: {:.0}%", p.feedback * 100.0));
                                params_changed |= pro_slider(ui, &format!("dl_fb_{sid}"), &mut p.feedback, 0.0..=0.88, false).changed();
                                ui.label(format!("Mix: {:.0}%", p.mix * 100.0));
                                params_changed |= pro_slider(ui, &format!("dl_mx_{sid}"), &mut p.mix, 0.0..=1.0, false).changed();
                                params_changed |= ui.checkbox(&mut p.ping_pong, "Ping-Pong").changed();
                            }
                            FxKind::Compressor(p) => {
                                let sc_lbl = match p.sidechain {
                                    SidechainSource::None => "Mode: Normal",
                                    SidechainSource::TempoPump => "Mode: Synthwave Pump",
                                    SidechainSource::Track(_) => "Mode: Track Sidechain",
                                };
                                egui::ComboBox::from_id_salt(("sc_mode", sid))
                                    .selected_text(sc_lbl)
                                    .show_ui(ui, |ui| {
                                        if ui.selectable_label(p.sidechain == SidechainSource::None, "Normal Compressor").clicked() {
                                            p.sidechain = SidechainSource::None;
                                            params_changed = true;
                                        }
                                        if ui.selectable_label(p.sidechain == SidechainSource::TempoPump, "Synthwave Tempo Pump").clicked() {
                                            p.sidechain = SidechainSource::TempoPump;
                                            params_changed = true;
                                        }
                                        for (otid, oname) in &other_tracks {
                                            if ui.selectable_label(p.sidechain == SidechainSource::Track(*otid), format!("Sidechain: {oname}")).clicked() {
                                                p.sidechain = SidechainSource::Track(*otid);
                                                params_changed = true;
                                            }
                                        }
                                    });
                                if p.sidechain == SidechainSource::None {
                                    ui.label(format!("Threshold: {:.1} dB", p.threshold_db));
                                    params_changed |= pro_slider(ui, &format!("cp_th_{sid}"), &mut p.threshold_db, -40.0..=0.0, false).changed();
                                    ui.label(format!("Ratio: {:.1}:1", p.ratio));
                                    params_changed |= pro_slider(ui, &format!("cp_rt_{sid}"), &mut p.ratio, 1.0..=12.0, false).changed();
                                } else {
                                    ui.label(format!("Duck Depth: {:.0}%", p.duck_depth * 100.0));
                                    params_changed |= pro_slider(ui, &format!("cp_dk_{sid}"), &mut p.duck_depth, 0.0..=1.0, false).changed();
                                }
                            }
                            FxKind::Retro(p) => {
                                ui.label(format!("Drive: {:.0}%", p.drive * 100.0));
                                params_changed |= pro_slider(ui, &format!("rt_dr_{sid}"), &mut p.drive, 0.0..=1.0, false).changed();
                                ui.label(format!("Bit Depth: {:.0} bit", p.bit_depth));
                                params_changed |= pro_slider(ui, &format!("rt_bd_{sid}"), &mut p.bit_depth, 3.0..=16.0, false).changed();
                                ui.label(format!("Downsample: {:.0}x", p.downsample));
                                params_changed |= pro_slider(ui, &format!("rt_ds_{sid}"), &mut p.downsample, 1.0..=16.0, false).changed();
                                ui.label(format!("Mix: {:.0}%", p.mix * 100.0));
                                params_changed |= pro_slider(ui, &format!("rt_mx_{sid}"), &mut p.mix, 0.0..=1.0, false).changed();
                            }
                            FxKind::Distortion(p) => {
                                ui.horizontal_wrapped(|ui| {
                                    for mode in [
                                        DistortionMode::Overdrive,
                                        DistortionMode::HardClip,
                                        DistortionMode::Fuzz,
                                        DistortionMode::Tube,
                                    ] {
                                        if ui.selectable_label(p.mode == mode, mode.display_name()).clicked() {
                                            p.mode = mode;
                                            params_changed = true;
                                        }
                                    }
                                });
                                ui.label(format!("Drive: {:.0}%", p.drive * 100.0));
                                params_changed |= pro_slider(ui, &format!("ds_dr_{sid}"), &mut p.drive, 0.0..=1.0, false).changed();
                                ui.label(format!("Tone: {:.0} Hz", p.tone_hz));
                                params_changed |= pro_slider(ui, &format!("ds_tn_{sid}"), &mut p.tone_hz, 400.0..=18000.0, false).changed();
                                ui.label(format!("Output: {:.0}%", p.output_gain * 100.0));
                                params_changed |= pro_slider(ui, &format!("ds_og_{sid}"), &mut p.output_gain, 0.0..=1.5, false).changed();
                                ui.label(format!("Mix: {:.0}%", p.mix * 100.0));
                                params_changed |= pro_slider(ui, &format!("ds_mx_{sid}"), &mut p.mix, 0.0..=1.0, false).changed();
                            }
                            FxKind::Limiter(_) => {}
                        }
                    });

                    if remove_me {
                        let _ = st.dispatch(Command::RemoveFx {
                            target: FxTarget::Track(tid),
                            slot_id: slot.id,
                        });
                        break;
                    } else if params_changed {
                        let _ = st.dispatch(Command::SetFxParams {
                            target: FxTarget::Track(tid),
                            slot_id: slot.id,
                            kind,
                        });
                    }
                }
            }
        });
        });
    }
}
