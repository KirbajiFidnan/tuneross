//! Full-height Bottom Dock Mixer:
//! - Strips stretch all the way to the bottom edge (floor-anchored)
//! - MASTER permanently pinned on the far left
//! - Track strips left-to-right matching Playlist order
//! - Pyxross-grade flat studio hardware aesthetic: zero overlapping text/icons,
//!   dark metallic fader caps, recessed VU meters, uniform M/S toggle chips.

use crate::state::AppState;
use rossframework::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind,
};
use rossframework::{PanelChrome, PanelContent};
use std::cell::RefCell;
use std::rc::Rc;
use tuneross_core::Command;

pub struct MixerPanel {
    pub state: Rc<RefCell<AppState>>,
}

fn vertical_fader(
    ui: &mut egui::Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    accent: Color32,
    muted: bool,
    height: f32,
    border_col: Color32,
    text_muted: Color32,
) -> egui::Response {
    let min = *range.start();
    let max = *range.end();
    let span = (max - min).max(f32::EPSILON);

    let (rect, mut resp) = ui.allocate_exact_size(vec2(56.0, height), Sense::click_and_drag());
    let track_x = rect.left() + 13.0;
    let pad_y = 8.0;
    let top_y = rect.top() + pad_y;
    let bot_y = (rect.bottom() - pad_y).max(top_y + 10.0);
    let track_h = bot_y - top_y;

    if resp.double_clicked() {
        *value = 0.8;
        resp.mark_changed();
    } else if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let norm = (1.0 - (pos.y - top_y) / track_h).clamp(0.0, 1.0);
            let next = (min + norm * span).clamp(min, max);
            if (next - *value).abs() > 1e-4 {
                *value = next;
                resp.mark_changed();
            }
        }
    }

    let p = ui.painter();
    let visuals = ui.visuals();

    // Recessed fader groove
    let slot = Rect::from_center_size(pos2(track_x, (top_y + bot_y) * 0.5), vec2(4.0, track_h));
    p.rect_filled(slot, CornerRadius::same(1), visuals.extreme_bg_color);
    p.rect_stroke(slot, CornerRadius::same(1), Stroke::new(1.0, border_col), StrokeKind::Inside);

    // dB scale ticks — clearly separated from the 16px-wide fader cap
    const TICKS: &[(f32, &str)] = &[
        (1.0, "+3"),
        (0.67, "0"),
        (0.45, "-6"),
        (0.25, "-12"),
        (0.0, "-∞"),
    ];
    for &(norm, lbl) in TICKS {
        let ty = bot_y - norm * track_h;
        let tick_w = if lbl == "0" { 5.0 } else { 3.5 };
        let tick_col = if lbl == "0" {
            accent.linear_multiply(0.85)
        } else {
            border_col.linear_multiply(1.15)
        };
        p.hline((track_x + 11.0)..=(track_x + 11.0 + tick_w), ty, Stroke::new(1.0, tick_col));
        p.text(
            pos2(track_x + 18.0, ty),
            Align2::LEFT_CENTER,
            lbl,
            FontId::monospace(8.5),
            text_muted.linear_multiply(0.85),
        );
    }

    let norm = ((*value - min) / span).clamp(0.0, 1.0);
    let thumb_y = bot_y - norm * track_h;
    let fill_col = if muted {
        border_col
    } else {
        accent.linear_multiply(0.85)
    };
    if bot_y > thumb_y + 1.0 {
        let fill = Rect::from_min_max(pos2(slot.left() + 1.0, thumb_y), pos2(slot.right() - 1.0, bot_y));
        p.rect_filled(fill, 0.0, fill_col);
    }

    // Dark metallic studio fader cap (replaces harsh bright white rectangle)
    let cap = Rect::from_center_size(pos2(track_x, thumb_y), vec2(16.0, 9.0));
    let active = resp.hovered() || resp.dragged();
    let cap_fill = if active {
        Color32::from_rgb(82, 86, 94)
    } else {
        Color32::from_rgb(62, 65, 72)
    };
    let cap_stroke = if active { accent } else { Color32::from_rgb(96, 100, 110) };
    p.rect_filled(cap, CornerRadius::same(1), cap_fill);
    p.rect_stroke(cap, CornerRadius::same(1), Stroke::new(1.0, cap_stroke), StrokeKind::Inside);
    p.hline(
        (cap.left() + 3.0)..=(cap.right() - 3.0),
        thumb_y,
        Stroke::new(1.0, Color32::from_rgb(192, 196, 204)),
    );

    resp
}

fn pan_slider_lr(
    ui: &mut egui::Ui,
    pan: &mut f32,
    accent: Color32,
    width: f32,
    border_col: Color32,
    text_muted: Color32,
) -> egui::Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width, 18.0), Sense::click_and_drag());
    let left_x = rect.left() + 12.0;
    let right_x = (rect.right() - 12.0).max(left_x + 10.0);
    let track_w = right_x - left_x;
    let cy = rect.center().y;

    if resp.double_clicked() {
        *pan = 0.0;
        resp.mark_changed();
    } else if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = ((pos.x - left_x) / track_w).clamp(0.0, 1.0);
            let next = (t * 2.0 - 1.0).clamp(-1.0, 1.0);
            if (next - *pan).abs() > 1e-3 {
                *pan = next;
                resp.mark_changed();
            }
        }
    }

    let p = ui.painter();
    p.text(pos2(rect.left() + 1.0, cy), Align2::LEFT_CENTER, "L", FontId::monospace(8.5), text_muted);
    p.text(pos2(rect.right() - 1.0, cy), Align2::RIGHT_CENTER, "R", FontId::monospace(8.5), text_muted);

    let slot = Rect::from_center_size(pos2((left_x + right_x) * 0.5, cy), vec2(track_w, 3.5));
    p.rect_filled(slot, 1.0, ui.visuals().extreme_bg_color);
    let mid_x = (left_x + right_x) * 0.5;
    p.vline(mid_x, (cy - 4.5)..=(cy + 4.5), Stroke::new(1.0, border_col.linear_multiply(1.3)));

    let hx = left_x + ((*pan + 1.0) * 0.5) * track_w;
    let (fx0, fx1) = if hx >= mid_x { (mid_x, hx) } else { (hx, mid_x) };
    if fx1 > fx0 + 0.5 {
        p.rect_filled(
            Rect::from_min_max(pos2(fx0, slot.top()), pos2(fx1, slot.bottom())),
            0.0,
            accent.linear_multiply(0.85),
        );
    }
    let active = resp.hovered() || resp.dragged();
    let thumb_fill = if active { Color32::from_rgb(92, 96, 106) } else { Color32::from_rgb(70, 74, 82) };
    let thumb_stroke = if active { accent } else { Color32::from_rgb(112, 116, 126) };
    let thumb_rect = Rect::from_center_size(pos2(hx, cy), vec2(6.0, 10.0));
    p.rect_filled(thumb_rect, 1.0, thumb_fill);
    p.rect_stroke(thumb_rect, 1.0, Stroke::new(1.0, thumb_stroke), StrokeKind::Inside);
    resp
}

impl PanelContent for MixerPanel {
    fn ui(&mut self, ui: &mut egui::Ui, chrome: &PanelChrome<'_>) {
        let mut st = self.state.borrow_mut();
        let tracks = st.project.tracks.clone();
        let mut pending = Vec::new();
        let accent = chrome.colors.selection_stroke32();
        let border = chrome.colors.panel_border32();
        let text_primary = chrome.colors.text_primary32();
        let text_muted = chrome.colors.text_muted32();

        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                let total_h = (ui.available_height() - 2.0).max(140.0);
                let fader_h = (total_h - 68.0).max(58.0);

                egui::ScrollArea::horizontal()
                    .id_salt("mixer_scroll")
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.horizontal_top(|ui| {
                            // 1. MASTER CHANNEL STRIP — FAR LEFT, FULL HEIGHT
                            let mut m_vol = st.project.master.volume;
                            let mut lim_on = st.project.master.limiter_enabled;
                            let lim = st.project.master.limiter;
                            let mut m_changed = false;
                            let (pl, pr) = st.telemetry.master_peaks();

                            let master_resp = egui::Frame::new()
                                .fill(chrome.colors.list_bg32())
                                .stroke(Stroke::new(1.0, border))
                                .inner_margin(egui::Margin::symmetric(7, 6))
                                .show(ui, |ui| {
                                    ui.set_min_size(vec2(104.0, total_h - 14.0));
                                    ui.vertical(|ui| {
                                        ui.set_width(104.0);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new("MASTER")
                                                    .strong()
                                                    .size(10.5)
                                                    .color(text_primary),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        egui::RichText::new(format!("{:.0}%", m_vol * 100.0))
                                                            .monospace()
                                                            .size(9.5)
                                                            .color(text_muted),
                                                    );
                                                },
                                            );
                                        });
                                        ui.add_space(4.0);

                                        ui.horizontal(|ui| {
                                            m_changed |= vertical_fader(
                                                ui,
                                                &mut m_vol,
                                                0.0..=1.5,
                                                accent,
                                                false,
                                                fader_h,
                                                border,
                                                text_muted,
                                            )
                                            .changed();

                                            let (vu_rect, _) =
                                                ui.allocate_exact_size(vec2(18.0, fader_h), Sense::hover());
                                            let p = ui.painter();
                                            p.rect_filled(vu_rect, 1.0, chrome.colors.clear_color32());
                                            p.rect_stroke(vu_rect, 1.0, Stroke::new(1.0, border), StrokeKind::Inside);
                                            let pad = 2.0;
                                            let bar_h = (vu_rect.height() - pad * 2.0).max(4.0);
                                            let lh = (pl.clamp(0.0, 1.0) * bar_h).max(1.0);
                                            let rh = (pr.clamp(0.0, 1.0) * bar_h).max(1.0);
                                            let col_l = if pl > 0.92 {
                                                Color32::from_rgb(208, 72, 72)
                                            } else if pl > 0.72 {
                                                Color32::from_rgb(196, 158, 66)
                                            } else {
                                                Color32::from_rgb(76, 168, 108)
                                            };
                                            let col_r = if pr > 0.92 {
                                                Color32::from_rgb(208, 72, 72)
                                            } else if pr > 0.72 {
                                                Color32::from_rgb(196, 158, 66)
                                            } else {
                                                Color32::from_rgb(76, 168, 108)
                                            };
                                            p.rect_filled(
                                                Rect::from_min_max(
                                                    pos2(vu_rect.left() + 2.5, vu_rect.bottom() - pad - lh),
                                                    pos2(vu_rect.left() + 8.0, vu_rect.bottom() - pad),
                                                ),
                                                0.0,
                                                col_l,
                                            );
                                            p.rect_filled(
                                                Rect::from_min_max(
                                                    pos2(vu_rect.left() + 10.0, vu_rect.bottom() - pad - rh),
                                                    pos2(vu_rect.left() + 15.5, vu_rect.bottom() - pad),
                                                ),
                                                0.0,
                                                col_r,
                                            );
                                        });

                                        ui.add_space(4.0);
                                        let lim_fill = if lim_on {
                                            chrome.colors.selection_bg_fill32()
                                        } else {
                                            chrome.colors.panel_bg32()
                                        };
                                        let lim_stroke = if lim_on { accent } else { border };
                                        let lim_txt = if lim_on { text_primary } else { text_muted };
                                        if ui
                                            .add_sized(
                                                vec2(104.0, 18.0),
                                                egui::Button::new(
                                                    egui::RichText::new(if lim_on { "Limiter: ON" } else { "Limiter: OFF" })
                                                        .size(9.5)
                                                        .color(lim_txt),
                                                )
                                                .fill(lim_fill)
                                                .stroke(Stroke::new(1.0, lim_stroke)),
                                            )
                                            .clicked()
                                        {
                                            lim_on = !lim_on;
                                            m_changed = true;
                                        }
                                    });
                                });
                            // Subtle 2px top accent bar on MASTER card
                            let mr = master_resp.response.rect;
                            ui.painter().rect_filled(
                                Rect::from_min_max(mr.min, pos2(mr.right(), mr.top() + 2.0)),
                                0.0,
                                accent,
                            );

                            if m_changed {
                                pending.push(Command::SetMasterMix {
                                    volume: m_vol,
                                    limiter_enabled: lim_on,
                                    limiter: lim,
                                });
                            }

                            ui.add_space(4.0);

                            // 2. TRACK STRIPS — LEFT-TO-RIGHT MATCHING PLAYLIST ORDER
                            for (idx, track) in tracks.iter().enumerate() {
                                let selected = st.selected_track == Some(track.id);
                                let mut vol = track.volume;
                                let mut pan = track.pan;
                                let mut muted = track.muted;
                                let mut solo = track.solo;
                                let mut changed = false;

                                let card_bg = if selected {
                                    chrome.colors.panel_bg32()
                                } else {
                                    chrome.colors.list_bg32()
                                };
                                let strip_resp = egui::Frame::new()
                                    .fill(card_bg)
                                    .stroke(Stroke::new(1.0, border))
                                    .inner_margin(egui::Margin::symmetric(7, 6))
                                    .show(ui, |ui| {
                                        ui.set_min_size(vec2(96.0, total_h - 14.0));
                                        ui.vertical(|ui| {
                                            ui.set_width(96.0);
                                            let title = format!("{}. {}", idx + 1, track.name);
                                            let hdr_btn = ui.add_sized(
                                                vec2(96.0, 18.0),
                                                egui::Button::new(
                                                    egui::RichText::new(title)
                                                        .strong()
                                                        .size(10.5)
                                                        .color(if selected { text_primary } else { text_muted }),
                                                )
                                                .frame(false)
                                                .truncate(),
                                            );
                                            if hdr_btn.clicked() {
                                                st.selected_track = Some(track.id);
                                            }

                                            changed |= pan_slider_lr(ui, &mut pan, accent, 96.0, border, text_muted).changed();
                                            ui.add_space(2.0);

                                            ui.horizontal(|ui| {
                                                changed |= vertical_fader(
                                                    ui,
                                                    &mut vol,
                                                    0.0..=1.5,
                                                    accent,
                                                    muted,
                                                    fader_h,
                                                    border,
                                                    text_muted,
                                                )
                                                .changed();
                                                ui.vertical(|ui| {
                                                    ui.label(
                                                        egui::RichText::new(format!("{:.0}%", vol * 100.0))
                                                            .monospace()
                                                            .size(9.5)
                                                            .color(text_muted),
                                                    );
                                                    ui.add_space(6.0);
                                                    let m_fill = if muted {
                                                        Color32::from_rgb(138, 52, 52)
                                                    } else {
                                                        chrome.colors.panel_header_bg32()
                                                    };
                                                    if ui
                                                        .add_sized(
                                                            vec2(24.0, 18.0),
                                                            egui::Button::new(
                                                                egui::RichText::new("M")
                                                                    .monospace()
                                                                    .size(9.5)
                                                                    .color(if muted { text_primary } else { text_muted }),
                                                            )
                                                            .fill(m_fill)
                                                            .stroke(Stroke::new(1.0, border)),
                                                        )
                                                        .on_hover_text("Mute")
                                                        .clicked()
                                                    {
                                                        muted = !muted;
                                                        changed = true;
                                                    }
                                                    ui.add_space(3.0);
                                                    let s_fill = if solo {
                                                        Color32::from_rgb(132, 102, 42)
                                                    } else {
                                                        chrome.colors.panel_header_bg32()
                                                    };
                                                    if ui
                                                        .add_sized(
                                                            vec2(24.0, 18.0),
                                                            egui::Button::new(
                                                                egui::RichText::new("S")
                                                                    .monospace()
                                                                    .size(9.5)
                                                                    .color(if solo { text_primary } else { text_muted }),
                                                            )
                                                            .fill(s_fill)
                                                            .stroke(Stroke::new(1.0, border)),
                                                        )
                                                        .on_hover_text("Solo")
                                                        .clicked()
                                                    {
                                                        solo = !solo;
                                                        changed = true;
                                                    }
                                                });
                                            });
                                        });
                                    });

                                if selected {
                                    let sr = strip_resp.response.rect;
                                    ui.painter().rect_filled(
                                        Rect::from_min_max(sr.min, pos2(sr.right(), sr.top() + 2.0)),
                                        0.0,
                                        accent,
                                    );
                                }

                                if changed {
                                    pending.push(Command::SetTrackMix {
                                        track_id: track.id,
                                        volume: vol,
                                        pan,
                                        muted,
                                        solo,
                                    });
                                }
                            }
                        });
                    });
            });

        for cmd in pending {
            let _ = st.dispatch(cmd);
        }
    }
}
