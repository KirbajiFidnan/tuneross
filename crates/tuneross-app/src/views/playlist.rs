//! Professional LMMS-style Playlist:
//! - Strictly clipped within viewport (zero overflow) & 100% synced with active Rossframework theme
//! - Smooth cursor-anchored horizontal zoom (Ctrl+Wheel), vertical zoom (Shift+Wheel), middle-drag pan, horizontal scrollbar
//! - Ctrl+Drag = Linked Duplicate, Alt+Drag = Unique Duplicate
//! - Marquee multi-select + Shift+Click + multi-copy/delete
//! - Track drag-and-drop reordering & Browser preset/audio drag-and-drop (replace track or insert between tracks with glowing drop border)
//! - Always-visible Automation curves with easy point creation, dragging, right-click & Delete removal.

use crate::state::{AppState, ClipDragState, DragPayload};
use rossframework::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke,
    StrokeKind,
};
use rossframework::icons;
use rossframework::ThemeColors;
use tuneross_core::{
    snap_tick_floor, snap_tick_nearest, AssetRef, AutomationCurve, AutomationTarget, ClipKind,
    Command, FxKind, FxTarget, InstrumentConfig, LoopRegion, Tick, TrackId, TrackKind, PPQ,
};

const HEADER_W: f32 = 216.0;
const RULER_H: f32 = 26.0;
const SCROLLBAR_H: f32 = 12.0;

#[derive(Clone, Copy, Debug)]
enum DropTarget {
    InsertAt(usize),
    ReplaceTrack(TrackId),
}

pub fn show_playlist(
    ui: &mut egui::Ui,
    rect: Rect,
    colors: &ThemeColors,
    state: &mut AppState,
) {
    let allow_input = state.pointer_over_canvas;
    let accent = colors.selection_stroke32();
    let accent_soft = colors.selection_bg_fill32();

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, colors.clear_color32());

    let ruler_rect = Rect::from_min_max(
        pos2(rect.left() + HEADER_W, rect.top()),
        pos2(rect.right(), rect.top() + RULER_H),
    );
    let corner_rect = Rect::from_min_max(
        rect.min,
        pos2(rect.left() + HEADER_W, rect.top() + RULER_H),
    );
    let tracks_rect = Rect::from_min_max(
        pos2(rect.left(), rect.top() + RULER_H),
        pos2(rect.right(), (rect.bottom() - SCROLLBAR_H).max(rect.top() + RULER_H + 40.0)),
    );
    let hscroll_rect = Rect::from_min_max(
        pos2(rect.left() + HEADER_W, tracks_rect.bottom()),
        rect.max,
    );
    let lane_clip_rect = Rect::from_min_max(
        pos2(rect.left() + HEADER_W, tracks_rect.top()),
        tracks_rect.max,
    );

    // --- Cursor-anchored Horizontal Zoom, Vertical Zoom, and Middle-Drag Pan ---
    if allow_input && ui.rect_contains_pointer(rect) {
        let (raw_scroll, zoom_delta, ctrl, shift, alt, mid_down, ptr_delta, hover_pos) =
            ui.input(|i| {
                (
                    i.smooth_scroll_delta,
                    i.zoom_delta(),
                    i.modifiers.ctrl || i.modifiers.command,
                    i.modifiers.shift,
                    i.modifiers.alt,
                    i.pointer.middle_down(),
                    i.pointer.delta(),
                    i.pointer.hover_pos(),
                )
            });

        if mid_down {
            state.playlist_scroll_x = (state.playlist_scroll_x - ptr_delta.x).max(0.0);
            state.playlist_scroll_y = (state.playlist_scroll_y - ptr_delta.y).max(0.0);
        }

        let scroll_y = raw_scroll.y;
        let scroll_x = raw_scroll.x;
        let zoom_factor = if (zoom_delta - 1.0).abs() > 0.001 {
            Some(zoom_delta)
        } else if ctrl && scroll_y.abs() > 0.1 {
            Some((1.0 + scroll_y * 0.003).clamp(0.75, 1.35))
        } else {
            None
        };

        if let Some(factor) = zoom_factor {
            let old_ppt = state.playlist_px_per_tick;
            let new_ppt = (old_ppt * factor).clamp(0.008, 0.50);
            if let Some(hp) = hover_pos {
                let rel_x = (hp.x - lane_clip_rect.left()).max(0.0);
                let anchor_tick = (rel_x + state.playlist_scroll_x) / old_ppt;
                state.playlist_scroll_x = (anchor_tick * new_ppt - rel_x).max(0.0);
            }
            state.playlist_px_per_tick = new_ppt;
        } else if shift && scroll_y.abs() > 0.1 {
            state.playlist_track_height =
                (state.playlist_track_height + scroll_y * 0.25).clamp(52.0, 150.0);
        } else if alt && scroll_y.abs() > 0.1 {
            state.playlist_scroll_x = (state.playlist_scroll_x - scroll_y * 1.5).max(0.0);
        } else {
            if scroll_x.abs() > 0.1 {
                state.playlist_scroll_x = (state.playlist_scroll_x - scroll_x).max(0.0);
            }
            if scroll_y.abs() > 0.1 {
                let max_y = (state.project.tracks.len() as f32 * state.playlist_track_height
                    - tracks_rect.height()
                    + 80.0)
                    .max(0.0);
                state.playlist_scroll_y = (state.playlist_scroll_y - scroll_y).clamp(0.0, max_y);
            }
        }
    }

    // --- Top-left corner controls ---
    painter.rect_filled(corner_rect, 0.0, colors.panel_header_bg32());
    painter.rect_stroke(
        corner_rect,
        0.0,
        Stroke::new(1.0, colors.panel_border32()),
        StrokeKind::Inside,
    );
    let mut corner_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(corner_rect.shrink2(vec2(6.0, 2.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    corner_ui.set_clip_rect(corner_rect);
    corner_ui.spacing_mut().item_spacing.x = 4.0;
    if flat_corner_btn(
        &mut corner_ui,
        &format!("{} Inst", icons::PLUS),
        46.0,
        colors.text_primary32(),
        colors,
        "Add Instrument Track",
    )
    .clicked()
    {
        let n = state.project.tracks.len() + 1;
        if let Ok(out) = state.dispatch(Command::AddInstrumentTrack {
            name: format!("Instrument {n}"),
            config: Default::default(),
        }) {
            state.selected_track = out.created_track;
        }
    }
    if flat_corner_btn(
        &mut corner_ui,
        &format!("{} Audio", icons::PLUS),
        54.0,
        colors.text_primary32(),
        colors,
        "Add Audio Clip Track",
    )
    .clicked()
    {
        let n = state.project.tracks.len() + 1;
        if let Ok(out) = state.dispatch(Command::AddAudioTrack {
            name: format!("Audio {n}"),
        }) {
            state.selected_track = out.created_track;
        }
    }
    corner_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let auto_col = if state.auto_loop_to_song {
            accent
        } else {
            colors.text_muted32()
        };
        if flat_corner_btn(
            ui,
            &format!("{} Auto", icons::LOOP),
            48.0,
            auto_col,
            colors,
            "Smart Loop: fit loop region automatically to song length",
        )
        .clicked()
        {
            state.auto_loop_to_song = !state.auto_loop_to_song;
            if state.auto_loop_to_song {
                state.sync_auto_loop();
                state.push_audio_snapshot();
            }
        }
    });

    let px_per_tick = state.playlist_px_per_tick;
    let scroll_x = state.playlist_scroll_x;
    let bar_ticks = state.project.time_signature.ticks_per_bar();
    let snap_grid = PPQ;
    let tick_to_x = |t: Tick| ruler_rect.left() + (t as f32) * px_per_tick - scroll_x;
    let x_to_tick = |x: f32| -> Tick {
        (((x - ruler_rect.left() + scroll_x).max(0.0)) / px_per_tick).round() as Tick
    };

    // --- Ruler + Loop Band (Left = Seek, Right-Drag = Manual Loop) ---
    let ruler_painter = ui.painter_at(ruler_rect);
    ruler_painter.rect_filled(ruler_rect, 0.0, colors.panel_header_bg32());
    if state.project.loop_region.enabled {
        let lx0 = tick_to_x(state.project.loop_region.start_tick).max(ruler_rect.left());
        let lx1 = tick_to_x(state.project.loop_region.end_tick).min(ruler_rect.right());
        if lx1 > lx0 {
            let lrect = Rect::from_min_max(pos2(lx0, ruler_rect.top()), pos2(lx1, ruler_rect.bottom()));
            ruler_painter.rect_filled(lrect, 0.0, accent_soft);
            ruler_painter.hline(lx0..=lx1, ruler_rect.top() + 2.0, Stroke::new(2.5, accent));
        }
    }

    let first_bar = (x_to_tick(ruler_rect.left()) / bar_ticks).saturating_sub(1);
    let last_bar = (x_to_tick(ruler_rect.right()) / bar_ticks) + 2;
    for b in first_bar..=last_bar {
        let x = tick_to_x(b * bar_ticks);
        if x >= ruler_rect.left() - 2.0 && x <= ruler_rect.right() + 2.0 {
            ruler_painter.vline(x, ruler_rect.y_range(), Stroke::new(1.0, colors.panel_border32()));
            ruler_painter.text(
                pos2(x + 4.0, ruler_rect.center().y),
                Align2::LEFT_CENTER,
                format!("{}", b + 1),
                FontId::monospace(10.5),
                colors.text_muted32(),
            );
        }
    }
    ruler_painter.hline(
        ruler_rect.x_range(),
        ruler_rect.bottom(),
        Stroke::new(1.0, colors.panel_border32()),
    );

    if allow_input {
        let ruler_resp = ui.interact(ruler_rect, Id::new("playlist_ruler"), Sense::click_and_drag());
        let (sec_pressed, sec_down, ptr_pos) = ui.input(|i| {
            (
                i.pointer.secondary_pressed(),
                i.pointer.secondary_down(),
                i.pointer.interact_pos(),
            )
        });
        if !sec_down {
            state.dragging_loop_start = None;
        }
        if let Some(pos) = ptr_pos {
            if ruler_rect.contains(pos) && sec_pressed {
                let start = snap_tick_floor(x_to_tick(pos.x), bar_ticks);
                state.dragging_loop_start = Some(start);
                state.auto_loop_to_song = false;
            } else if sec_down {
                if let Some(anchor) = state.dragging_loop_start {
                    let cur = snap_tick_nearest(x_to_tick(pos.x), bar_ticks);
                    let (s, e) = if cur >= anchor {
                        (anchor, cur.max(anchor + bar_ticks))
                    } else {
                        (cur, anchor.max(cur + bar_ticks))
                    };
                    if state.project.loop_region.start_tick != s
                        || state.project.loop_region.end_tick != e
                    {
                        let _ = state.dispatch(Command::SetLoopRegion(LoopRegion {
                            enabled: true,
                            start_tick: s,
                            end_tick: e,
                        }));
                    }
                }
            }
        }
        if (ruler_resp.clicked() || ruler_resp.dragged_by(egui::PointerButton::Primary))
            && ruler_resp.interact_pointer_pos().is_some()
        {
            let pos = ruler_resp.interact_pointer_pos().unwrap();
            let tick = snap_tick_floor(x_to_tick(pos.x), PPQ);
            state.seek(tick);
        }
    }

    // --- Strictly Clipped Tracks Area ---
    let track_h = state.playlist_track_height;
    let scroll_y = state.playlist_scroll_y;
    let track_ids: Vec<TrackId> = state.project.tracks.iter().map(|t| t.id).collect();
    let mut pending_cmds: Vec<Command> = Vec::new();
    let mut pending_open_pr: Option<(TrackId, tuneross_core::ClipId, tuneross_core::PatternId)> = None;

    let header_clip_rect = Rect::from_min_max(
        tracks_rect.min,
        pos2(rect.left() + HEADER_W, tracks_rect.bottom()),
    );
    let header_painter = ui.painter_at(header_clip_rect);
    let lane_painter = ui.painter_at(lane_clip_rect);

    for b in first_bar..=last_bar {
        let x = tick_to_x(b * bar_ticks);
        if x >= lane_clip_rect.left() && x <= lane_clip_rect.right() {
            lane_painter.vline(
                x,
                lane_clip_rect.y_range(),
                Stroke::new(1.0, colors.panel_border32().linear_multiply(0.55)),
            );
        }
    }

    let (primary_down, primary_released, ctrl_held, alt_held, shift_held, ptr_pos) = ui.input(|i| {
        (
            i.pointer.primary_down(),
            i.pointer.primary_released(),
            i.modifiers.ctrl || i.modifiers.command,
            i.modifiers.alt,
            i.modifiers.shift,
            i.pointer.interact_pos(),
        )
    });
    if !primary_down {
        state.dragging_clip = None;
        state.dragging_auto_point = None;
    }

    // Track visible clip rects for marquee selection
    let mut visible_clips: Vec<(TrackId, tuneross_core::ClipId, Rect)> = Vec::new();

    // Compute dynamic DropTarget if dragging a Browser item or reordering a Track
    let mut drop_target: Option<DropTarget> = None;
    if let (Some(payload), Some(pos)) = (state.active_drag.as_ref(), ptr_pos) {
        if tracks_rect.contains(pos) {
            let rel_y = pos.y - tracks_rect.top() + scroll_y;
            let raw_idx = (rel_y / track_h).floor() as isize;
            let frac = (rel_y / track_h).fract();
            let count = track_ids.len();
            if raw_idx < 0 || count == 0 {
                drop_target = Some(DropTarget::InsertAt(0));
            } else if (raw_idx as usize) >= count {
                drop_target = Some(DropTarget::InsertAt(count));
            } else {
                let idx = raw_idx as usize;
                match payload {
                    DragPayload::BrowserPreset { .. } if (0.25..=0.75).contains(&frac) => {
                        drop_target = Some(DropTarget::ReplaceTrack(track_ids[idx]));
                    }
                    _ => {
                        let insert_idx = if frac < 0.5 { idx } else { idx + 1 };
                        drop_target = Some(DropTarget::InsertAt(insert_idx));
                    }
                }
            }
        }
    }

    for (row_idx, tid) in track_ids.iter().copied().enumerate() {
        let y0 = tracks_rect.top() + row_idx as f32 * track_h - scroll_y;
        let y1 = y0 + track_h;
        if y1 <= tracks_rect.top() || y0 >= tracks_rect.bottom() {
            continue;
        }
        let Some(track) = state.project.track(tid).cloned() else {
            continue;
        };
        let is_selected = state.selected_track == Some(tid);

        // Theme-harmonized track accent color
        let clip_accent = if is_selected {
            accent
        } else {
            accent.linear_multiply(0.78)
        };

        // --- Strictly Clipped Left Track Header ---
        let raw_hdr = Rect::from_min_max(pos2(rect.left(), y0), pos2(rect.left() + HEADER_W, y1));
        let vis_hdr = raw_hdr.intersect(header_clip_rect);
        let h_bg = if is_selected {
            accent_soft
        } else if row_idx % 2 == 1 {
            colors.list_stripe_bg32()
        } else {
            colors.panel_bg32()
        };
        header_painter.rect_filled(vis_hdr, 0.0, h_bg);
        header_painter.rect_filled(
            Rect::from_min_max(vis_hdr.min, pos2(vis_hdr.left() + 3.0, vis_hdr.bottom())),
            0.0,
            clip_accent,
        );
        header_painter.hline(vis_hdr.x_range(), y1, Stroke::new(1.0, colors.panel_border32()));
        header_painter.vline(vis_hdr.right(), vis_hdr.y_range(), Stroke::new(1.0, colors.panel_border32()));

        // Highlight border if Browser preset will replace this track's instrument!
        if matches!(drop_target, Some(DropTarget::ReplaceTrack(t)) if t == tid) {
            header_painter.rect_stroke(vis_hdr.shrink(1.0), 0.0, Stroke::new(2.0, accent), StrokeKind::Inside);
        }

        if allow_input {
            let hdr_resp = ui.interact(
                vis_hdr,
                Id::new(("track_hdr", tid.raw())),
                Sense::click_and_drag(),
            );
            if hdr_resp.clicked() {
                state.selected_track = Some(tid);
            }
            if hdr_resp.drag_started() && state.active_drag.is_none() {
                state.active_drag = Some(DragPayload::TrackReorder(tid));
            }
        }

        // Only draw header widgets when enough vertical space is visible inside tracks_rect
        if vis_hdr.height() >= 36.0 {
            let inner = Rect::from_min_max(
                pos2(vis_hdr.left() + 9.0, (y0 + 5.0).max(tracks_rect.top() + 1.0)),
                pos2(vis_hdr.right() - 6.0, (y1 - 4.0).min(tracks_rect.bottom() - 1.0)),
            );
            let mut h_ui = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            h_ui.set_clip_rect(vis_hdr);
            h_ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
            h_ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    let kind_tag = match track.kind {
                        TrackKind::Instrument(_) => "SF2",
                        TrackKind::Audio => "WAV",
                    };
                    egui::Frame::new()
                        .fill(colors.list_bg32())
                        .stroke(Stroke::new(1.0, colors.panel_border32()))
                        .inner_margin(egui::Margin::symmetric(4, 1))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(kind_tag)
                                    .monospace()
                                    .size(9.0)
                                    .color(colors.text_muted32()),
                            );
                        });
                    ui.add(
                        egui::Label::new(egui::RichText::new(&track.name).strong().size(11.5))
                            .truncate(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (del_rect, del_resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                        let del_resp = del_resp.on_hover_text("Delete Track");
                        if del_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            ui.painter().rect_filled(del_rect, 0.0, Color32::from_rgba_unmultiplied(180, 60, 60, 45));
                        }
                        ui.painter().text(
                            del_rect.center(),
                            Align2::CENTER_CENTER,
                            icons::TRASH,
                            FontId::proportional(11.0),
                            if del_resp.hovered() {
                                Color32::from_rgb(225, 110, 110)
                            } else {
                                colors.text_muted32().linear_multiply(0.75)
                            },
                        );
                        if del_resp.clicked() {
                            pending_cmds.push(Command::RemoveTrack { track_id: tid });
                        }
                    });
                });
                ui.horizontal(|ui| {
                    // Pixel-locked zero-jitter M / S toggle chips
                    if toggle_chip(
                        ui,
                        "M",
                        track.muted,
                        Color32::from_rgb(138, 52, 52),
                        colors,
                        "Mute Track",
                    )
                    .clicked()
                    {
                        pending_cmds.push(Command::SetTrackMix {
                            track_id: tid,
                            volume: track.volume,
                            pan: track.pan,
                            muted: !track.muted,
                            solo: track.solo,
                        });
                    }
                    if toggle_chip(
                        ui,
                        "S",
                        track.solo,
                        Color32::from_rgb(132, 102, 42),
                        colors,
                        "Solo Track",
                    )
                    .clicked()
                    {
                        pending_cmds.push(Command::SetTrackMix {
                            track_id: tid,
                            volume: track.volume,
                            pan: track.pan,
                            muted: track.muted,
                            solo: !track.solo,
                        });
                    }
                    // Always-accessible automation target selector
                    let cur_target = state.active_automation_target(tid);
                    let cur_label = automation_target_label(&cur_target);
                    egui::ComboBox::from_id_salt(("auto_tgt", tid.raw()))
                        .width(86.0)
                        .selected_text(egui::RichText::new(cur_label).size(10.0))
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(cur_target == AutomationTarget::TrackVolume, "Vol")
                                .clicked()
                            {
                                state
                                    .active_automation_targets
                                    .insert(tid, AutomationTarget::TrackVolume);
                            }
                            if ui
                                .selectable_label(cur_target == AutomationTarget::TrackPan, "Pan")
                                .clicked()
                            {
                                state
                                    .active_automation_targets
                                    .insert(tid, AutomationTarget::TrackPan);
                            }
                            for slot in &track.fx_chain {
                                let params: &[(&str, &str)] = match slot.kind {
                                    FxKind::EqFilter(_) => &[("low_pass_hz", "EQ LP"), ("high_pass_hz", "EQ HP")],
                                    FxKind::Reverb(_) => &[("mix", "Rev Mix"), ("room_size", "Rev Size"), ("dry", "Rev Dry"), ("wet", "Rev Wet"), ("crossing", "Rev Cross")],
                                    FxKind::Delay(_) => &[("mix", "Dly Mix"), ("feedback", "Dly Fb")],
                                    FxKind::Retro(_) => &[("drive", "Drive"), ("mix", "Retro Mix")],
                                    FxKind::Distortion(_) => &[("drive", "Dist Drive"), ("tone_hz", "Dist Tone"), ("mix", "Dist Mix")],
                                    FxKind::Compressor(_) => &[("duck_depth", "Pump")],
                                    FxKind::Limiter(_) => &[],
                                };
                                for &(pname, plabel) in params {
                                    let t = AutomationTarget::FxParam {
                                        slot_id: slot.id,
                                        param: pname.to_owned(),
                                    };
                                    if ui.selectable_label(cur_target == t, plabel).clicked() {
                                        state.active_automation_targets.insert(tid, t);
                                    }
                                }
                            }
                        });
                    // Clear active automation lane button if it has points
                    if let Some(lane) = track.automations.iter().find(|l| l.target == cur_target && !l.points.is_empty()) {
                        if ui
                            .small_button(icons::CLOSE)
                            .on_hover_text("Clear automation points on this lane")
                            .clicked()
                        {
                            pending_cmds.push(Command::ClearAutomationLane {
                                target_owner: FxTarget::Track(tid),
                                lane_id: lane.id,
                            });
                        }
                    }
                });
            });
        }

        // --- Right Track Timeline Lane ---
        let lane_rect = Rect::from_min_max(
            pos2(lane_clip_rect.left(), y0.max(tracks_rect.top())),
            pos2(lane_clip_rect.right(), y1.min(tracks_rect.bottom())),
        );
        if row_idx % 2 == 1 {
            lane_painter.rect_filled(lane_rect, 0.0, colors.list_stripe_bg32().linear_multiply(0.32));
        }
        lane_painter.hline(lane_rect.x_range(), y1, Stroke::new(1.0, colors.panel_border32()));

        // Click empty lane to deselect clips; double-click to create new clip
        if allow_input && !state.automation_edit_mode {
            let lane_resp = ui.interact(lane_rect, Id::new(("track_lane", tid.raw())), Sense::click());
            if lane_resp.clicked() && !shift_held {
                state.selected_clips.clear();
                state.selected_clip = None;
                state.selected_track = Some(tid);
            }
            if lane_resp.double_clicked() {
                if let Some(pos) = lane_resp.interact_pointer_pos() {
                    if matches!(track.kind, TrackKind::Instrument(_)) {
                        let start = snap_tick_floor(x_to_tick(pos.x), bar_ticks);
                        pending_cmds.push(Command::CreateClipWithNewPattern {
                            track_id: tid,
                            start_tick: start,
                            length_ticks: bar_ticks,
                            name: format!("{} Clip", track.name),
                        });
                        state.selected_track = Some(tid);
                    }
                }
            }
        }

        // --- Draw Clips (Theme-harmonized!) ---
        for clip in &track.clips {
            let cx0 = tick_to_x(clip.start_tick);
            let cx1 = tick_to_x(clip.end_tick());
            if cx1 < lane_clip_rect.left() || cx0 > lane_clip_rect.right() {
                continue;
            }
            let clip_rect = Rect::from_min_max(
                pos2(cx0.max(lane_clip_rect.left()), (y0 + 3.0).max(tracks_rect.top())),
                pos2(cx1.min(lane_clip_rect.right()), (y1 - 3.0).min(tracks_rect.bottom())),
            );
            if clip_rect.width() < 4.0 || clip_rect.height() < 8.0 {
                continue;
            }
            visible_clips.push((tid, clip.id, clip_rect));

            let is_sel = state.selected_clips.contains(&(tid, clip.id))
                || state.selected_clip == Some(clip.id);
            let fill = if is_sel {
                accent_soft.linear_multiply(1.15)
            } else {
                colors.panel_bg32().linear_multiply(1.15)
            };
            let hdr_fill = if is_sel {
                accent_soft.linear_multiply(1.45)
            } else {
                colors.panel_header_bg32()
            };
            let border = if is_sel { accent } else { colors.panel_border32() };
            lane_painter.rect_filled(clip_rect, CornerRadius::ZERO, fill);
            let clip_hdr = Rect::from_min_max(
                clip_rect.min,
                pos2(clip_rect.right(), (clip_rect.top() + 18.0).min(clip_rect.bottom())),
            );
            lane_painter.rect_filled(clip_hdr, CornerRadius::ZERO, hdr_fill);
            lane_painter.rect_filled(
                Rect::from_min_max(clip_rect.min, pos2(clip_rect.right(), (clip_rect.top() + 2.0).min(clip_rect.bottom()))),
                0.0,
                clip_accent,
            );
            lane_painter.hline(
                clip_rect.x_range(),
                clip_hdr.bottom(),
                Stroke::new(1.0, colors.panel_border32().linear_multiply(0.7)),
            );
            lane_painter.rect_stroke(clip_rect, CornerRadius::ZERO, Stroke::new(1.0, border), StrokeKind::Inside);

            match &clip.kind {
                ClipKind::Pattern { pattern_id } => {
                    if let Some(pat) = state.project.pattern(*pattern_id) {
                        let title = match state.project.linked_group_root_name(*pattern_id) {
                            Some(root_name) => format!("{} [linked: {}]", pat.name, root_name),
                            None => pat.name.clone(),
                        };
                        lane_painter.text(
                            pos2(clip_rect.left() + 5.0, clip_rect.top() + 5.0),
                            Align2::LEFT_TOP,
                            title,
                            FontId::proportional(10.5),
                            colors.text_primary32(),
                        );
                        if !pat.notes.is_empty() && pat.length_ticks > 0 {
                            let min_p = pat.notes.iter().map(|n| n.pitch).min().unwrap_or(48);
                            let max_p = pat.notes.iter().map(|n| n.pitch).max().unwrap_or(72).max(min_p + 12);
                            let span = (max_p - min_p) as f32;
                            let note_top = clip_rect.top() + 19.0;
                            let note_h = (clip_rect.bottom() - note_top - 4.0).max(6.0);
                            let mut rep = 0u64;
                            while rep < clip.length_ticks {
                                for n in &pat.notes {
                                    let ns = rep + n.start_tick;
                                    if ns >= clip.length_ticks { continue; }
                                    let ne = (ns + n.duration_tick).min(clip.length_ticks);
                                    let nx0 = tick_to_x(clip.start_tick + ns).max(clip_rect.left() + 1.0);
                                    let nx1 = tick_to_x(clip.start_tick + ne).min(clip_rect.right() - 1.0);
                                    if nx1 > nx0 {
                                        let norm_y = 1.0 - (n.pitch - min_p) as f32 / span;
                                        let ny = note_top + norm_y * note_h;
                                        lane_painter.rect_filled(
                                            Rect::from_min_max(pos2(nx0, ny), pos2(nx1, (ny + 2.5).min(clip_rect.bottom() - 2.0))),
                                            0.0,
                                            clip_accent,
                                        );
                                    }
                                }
                                rep = rep.saturating_add(pat.length_ticks);
                            }
                        }
                    }
                }
                ClipKind::Audio { asset, .. } => {
                    let (label, hash_opt) = match asset {
                        AssetRef::Embedded { display_name, hash } => (display_name.as_str(), Some(hash.as_str())),
                        AssetRef::BuiltinDefault => ("Audio", None),
                    };
                    lane_painter.text(
                        pos2(clip_rect.left() + 5.0, clip_rect.top() + 5.0),
                        Align2::LEFT_TOP,
                        label,
                        FontId::proportional(10.5),
                        colors.text_primary32(),
                    );
                    if let Some(peaks) = hash_opt.and_then(|h| state.waveform_cache.get(h)) {
                        let mid_y = clip_rect.center().y + 5.0;
                        let half_h = (clip_rect.height() * 0.34).max(4.0);
                        let bins = peaks.len().max(1);
                        for (i, &(mn, mx)) in peaks.iter().enumerate() {
                            let x = clip_rect.left() + (i as f32 / bins as f32) * clip_rect.width();
                            lane_painter.vline(
                                x,
                                (mid_y - mx * half_h)..=(mid_y - mn * half_h),
                                Stroke::new(1.0, clip_accent),
                            );
                        }
                    }
                }
            }

            if allow_input && !state.automation_edit_mode {
                let c_resp = ui.interact(
                    clip_rect,
                    Id::new(("pl_clip", tid.raw(), clip.id.raw())),
                    Sense::click_and_drag(),
                );
                if c_resp.clicked() {
                    state.selected_track = Some(tid);
                    state.selected_clip = Some(clip.id);
                    if shift_held {
                        // Additive Shift+Click: never deselects previous items
                        state.selected_clips.insert((tid, clip.id));
                    } else {
                        state.selected_clips.clear();
                        state.selected_clips.insert((tid, clip.id));
                    }
                    if let Some(pid) = clip.pattern_id() {
                        state.active_pattern = Some(pid);
                    }
                }
                if c_resp.double_clicked() {
                    if let Some(pid) = clip.pattern_id() {
                        pending_open_pr = Some((tid, clip.id, pid));
                    }
                }
                if c_resp.drag_started_by(egui::PointerButton::Primary) {
                    if let Some(pos) = c_resp.interact_pointer_pos() {
                        state.selected_track = Some(tid);
                        let near_right = (clip_rect.right() - pos.x).abs() < 12.0;
                        let grab_off = x_to_tick(pos.x).saturating_sub(clip.start_tick);

                        // Consistent with Piano Roll: Ctrl+Drag = Unique Duplicate, Alt+Drag = Linked Duplicate!
                        // Supports duplicating ALL selected clips together as a group!
                        if !near_right && (ctrl_held || alt_held) && clip.pattern_id().is_some() {
                            let targets: Vec<(TrackId, tuneross_core::ClipId)> =
                                if state.selected_clips.contains(&(tid, clip.id)) && state.selected_clips.len() > 1 {
                                    state.selected_clips.iter().copied().collect()
                                } else {
                                    vec![(tid, clip.id)]
                                };
                            let mut new_sel = std::collections::HashSet::new();
                            let mut primary_new_cid = None;
                            for (ctid, ccid) in targets {
                                let start_t = state
                                    .project
                                    .track(ctid)
                                    .and_then(|t| t.clips.iter().find(|c| c.id == ccid))
                                    .map(|c| c.start_tick)
                                    .unwrap_or(clip.start_tick);
                                let clone_cmd = if alt_held {
                                    Command::CloneClipLinked {
                                        track_id: ctid,
                                        clip_id: ccid,
                                        new_start_tick: start_t,
                                    }
                                } else {
                                    Command::CloneClipUnique {
                                        track_id: ctid,
                                        clip_id: ccid,
                                        new_start_tick: start_t,
                                    }
                                };
                                if let Ok(out) = state.dispatch(clone_cmd) {
                                    if let Some(new_cid) = out.created_clip {
                                        new_sel.insert((ctid, new_cid));
                                        if ctid == tid && ccid == clip.id {
                                            primary_new_cid = Some(new_cid);
                                            if let Some(new_pid) = out.created_pattern {
                                                state.active_pattern = Some(new_pid);
                                            }
                                        }
                                    }
                                }
                            }
                            if let Some(lead_cid) = primary_new_cid {
                                state.selected_clip = Some(lead_cid);
                                state.selected_clips = new_sel;
                                state.dragging_clip = Some(ClipDragState {
                                    track_id: tid,
                                    clip_id: lead_cid,
                                    resizing: false,
                                    grab_offset_ticks: grab_off,
                                });
                                state.set_status(
                                    if alt_held { "Linked duplicate (Alt+Drag)" } else { "Unique duplicate (Ctrl+Drag)" },
                                    false,
                                );
                            }
                        } else {
                            state.selected_clip = Some(clip.id);
                            if !state.selected_clips.contains(&(tid, clip.id)) {
                                state.selected_clips.clear();
                                state.selected_clips.insert((tid, clip.id));
                            }
                            state.dragging_clip = Some(ClipDragState {
                                track_id: tid,
                                clip_id: clip.id,
                                resizing: near_right,
                                grab_offset_ticks: grab_off,
                            });
                        }
                    }
                }

                c_resp.context_menu(|ui| {
                    if let Some(pid) = clip.pattern_id() {
                        if ui.button("Open in Piano Roll").clicked() {
                            pending_open_pr = Some((tid, clip.id, pid));
                            ui.close();
                        }
                        if ui.button("Linked Clone (Alt+Drag)").clicked() {
                            pending_cmds.push(Command::CloneClipLinked {
                                track_id: tid,
                                clip_id: clip.id,
                                new_start_tick: clip.end_tick(),
                            });
                            ui.close();
                        }
                        if ui.button("Unique Duplicate (Ctrl+Drag)").clicked() {
                            pending_cmds.push(Command::CloneClipUnique {
                                track_id: tid,
                                clip_id: clip.id,
                                new_start_tick: clip.end_tick(),
                            });
                            ui.close();
                        }
                        if ui.button("Make Unique (Unlink)").clicked() {
                            pending_cmds.push(Command::MakeClipUnique {
                                track_id: tid,
                                clip_id: clip.id,
                            });
                            ui.close();
                        }
                        ui.separator();
                    }
                    if ui.button(format!("{} Delete Clip (Del)", icons::TRASH)).clicked() {
                        pending_cmds.push(Command::DeleteClip {
                            track_id: tid,
                            clip_id: clip.id,
                        });
                        ui.close();
                    }
                });
            }
        }

        // --- ALWAYS-VISIBLE & COMFORTABLE AUTOMATION OVERLAY ---
        let target = state.active_automation_target(tid);
        let lane_opt = track.automations.iter().find(|l| l.target == target);
        let val_to_y = |v: f32| lane_rect.bottom() - 6.0 - v.clamp(0.0, 1.0) * (lane_rect.height() - 12.0);
        let y_to_val = |y: f32| ((lane_rect.bottom() - 6.0 - y) / (lane_rect.height() - 12.0).max(1.0)).clamp(0.0, 1.0);

        if state.automation_edit_mode {
            lane_painter.rect_filled(lane_rect, 0.0, Color32::from_rgba_unmultiplied(12, 14, 18, 110));
        }

        let curve_color = if state.automation_edit_mode {
            accent
        } else {
            accent.linear_multiply(0.65)
        };

        if let Some(lane) = lane_opt {
            if !lane.points.is_empty() {
                let mut pts: Vec<Pos2> = Vec::with_capacity(lane.points.len() + 2);
                pts.push(pos2(lane_rect.left(), val_to_y(lane.points[0].value)));
                for p in &lane.points {
                    pts.push(pos2(tick_to_x(p.tick), val_to_y(p.value)));
                }
                pts.push(pos2(lane_rect.right(), val_to_y(lane.points.last().unwrap().value)));
                lane_painter.add(egui::Shape::line(
                    pts,
                    Stroke::new(if state.automation_edit_mode { 2.0 } else { 1.3 }, curve_color),
                ));

                for p in &lane.points {
                    let px = tick_to_x(p.tick);
                    let py = val_to_y(p.value);
                    if px >= lane_rect.left() - 8.0 && px <= lane_rect.right() + 8.0 {
                        let is_pt_sel = state.selected_auto_point == Some((tid, lane.id, p.id));
                        let radius = if state.automation_edit_mode || is_pt_sel { 5.0 } else { 3.5 };
                        lane_painter.circle_filled(pos2(px, py), radius, if is_pt_sel { Color32::WHITE } else { accent });
                        lane_painter.circle_stroke(pos2(px, py), radius, Stroke::new(1.0, Color32::WHITE));

                        if allow_input {
                            let hit_rect = Rect::from_center_size(pos2(px, py), vec2(16.0, 16.0));
                            let p_resp = ui.interact(
                                hit_rect,
                                Id::new(("auto_pt", tid.raw(), p.id.raw())),
                                Sense::click_and_drag(),
                            );
                            if p_resp.hovered() || p_resp.dragged() {
                                lane_painter.text(
                                    pos2(px + 8.0, (py - 10.0).max(lane_rect.top() + 8.0)),
                                    Align2::LEFT_CENTER,
                                    format!("{:.0}%", p.value * 100.0),
                                    FontId::monospace(9.5),
                                    Color32::WHITE,
                                );
                            }
                            if p_resp.secondary_clicked() {
                                if is_pt_sel {
                                    state.selected_auto_point = None;
                                }
                                pending_cmds.push(Command::RemoveAutomationPoint {
                                    target_owner: FxTarget::Track(tid),
                                    lane_id: lane.id,
                                    point_id: p.id,
                                });
                            } else if p_resp.clicked() {
                                state.selected_auto_point = Some((tid, lane.id, p.id));
                            } else if p_resp.dragged() {
                                state.selected_auto_point = Some((tid, lane.id, p.id));
                                if let Some(pos) = p_resp.interact_pointer_pos() {
                                    pending_cmds.push(Command::UpsertAutomationPoint {
                                        target_owner: FxTarget::Track(tid),
                                        target: target.clone(),
                                        point_id: Some(p.id),
                                        tick: snap_tick_nearest(x_to_tick(pos.x), PPQ / 4),
                                        value: y_to_val(pos.y),
                                        curve: p.curve,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }

        // Instant press-and-drag automation point creation (no waiting for mouse release!)
        if allow_input && state.automation_edit_mode {
            let (prim_pressed, pos_opt) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.interact_pos()));
            if let Some(pos) = pos_opt {
                if lane_rect.contains(pos) && prim_pressed && state.dragging_auto_point.is_none() {
                    // Check if we didn't press an existing point
                    let hit_existing = lane_opt.is_some_and(|l| {
                        l.points.iter().any(|p| {
                            let px = tick_to_x(p.tick);
                            let py = val_to_y(p.value);
                            pos.distance(pos2(px, py)) < 10.0
                        })
                    });
                    if !hit_existing {
                        if let Ok(out) = state.dispatch(Command::UpsertAutomationPoint {
                            target_owner: FxTarget::Track(tid),
                            target: target.clone(),
                            point_id: None,
                            tick: snap_tick_nearest(x_to_tick(pos.x), PPQ / 4),
                            value: y_to_val(pos.y),
                            curve: AutomationCurve::Linear,
                        }) {
                            let lane_id = out.created_automation_lane.or_else(|| {
                                state
                                    .project
                                    .track(tid)
                                    .and_then(|t| t.automations.iter().find(|l| l.target == target))
                                    .map(|l| l.id)
                            });
                            if let (Some(lid), Some(pid)) = (lane_id, out.created_automation_point) {
                                state.selected_auto_point = Some((tid, lid, pid));
                                state.dragging_auto_point = Some((tid, lid, pid, target.clone()));
                            }
                        }
                    }
                } else if primary_down {
                    if let Some((dtid, dlid, dpid, ref dtgt)) = state.dragging_auto_point.clone() {
                        if dtid == tid && *dtgt == target {
                            let new_tick = snap_tick_nearest(x_to_tick(pos.x), PPQ / 4);
                            let new_val = y_to_val(pos.y);
                            pending_cmds.push(Command::UpsertAutomationPoint {
                                target_owner: FxTarget::Track(tid),
                                target: dtgt.clone(),
                                point_id: Some(dpid),
                                tick: new_tick,
                                value: new_val,
                                curve: AutomationCurve::Linear,
                            });
                            let _ = dlid;
                        }
                    }
                }
            }
        }
    }

    // --- Active Clip Dragging (works seamlessly even right after Ctrl+Drag / Alt+Drag clone!) ---
    if allow_input && primary_down {
        if let (Some(drag), Some(pos)) = (state.dragging_clip, ptr_pos) {
            if let Some(clip) = state
                .project
                .track(drag.track_id)
                .and_then(|t| t.clips.iter().find(|c| c.id == drag.clip_id))
                .cloned()
            {
                if drag.resizing {
                    let raw_end = x_to_tick(pos.x);
                    let snapped = snap_tick_nearest(raw_end, snap_grid);
                    let new_len = snapped.saturating_sub(clip.start_tick).max(PPQ);
                    if new_len != clip.length_ticks {
                        pending_cmds.push(Command::MoveResizeClip {
                            track_id: drag.track_id,
                            clip_id: drag.clip_id,
                            start_tick: clip.start_tick,
                            length_ticks: new_len,
                        });
                    }
                } else {
                    let raw_start = x_to_tick(pos.x).saturating_sub(drag.grab_offset_ticks);
                    let new_start = snap_tick_nearest(raw_start, snap_grid);
                    if new_start != clip.start_tick {
                        let dt = new_start as i64 - clip.start_tick as i64;
                        let move_list: Vec<(TrackId, tuneross_core::ClipId)> =
                            if state.selected_clips.contains(&(drag.track_id, drag.clip_id))
                                && state.selected_clips.len() > 1
                            {
                                state.selected_clips.iter().copied().collect()
                            } else {
                                vec![(drag.track_id, drag.clip_id)]
                            };
                        let mut batch = Vec::with_capacity(move_list.len());
                        for (mtid, mcid) in move_list {
                            if let Some(mc) = state
                                .project
                                .track(mtid)
                                .and_then(|t| t.clips.iter().find(|c| c.id == mcid))
                            {
                                let ns = (mc.start_tick as i64 + dt).max(0) as Tick;
                                batch.push(Command::MoveResizeClip {
                                    track_id: mtid,
                                    clip_id: mcid,
                                    start_tick: ns,
                                    length_ticks: mc.length_ticks,
                                });
                            }
                        }
                        if !batch.is_empty() {
                            pending_cmds.push(Command::Batch {
                                label: "Move Clip(s)".into(),
                                commands: batch,
                            });
                        }
                    }
                }
            }
        }
    }

    // --- Marquee Multi-Selection Box on Empty Playlist Area (Shift+Drag) ---
    if allow_input && !state.automation_edit_mode && state.dragging_clip.is_none() && state.active_drag.is_none() {
        let (prim_pressed, pos_opt) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.interact_pos()));
        if let Some(pos) = pos_opt {
            if shift_held && prim_pressed && lane_clip_rect.contains(pos) {
                state.playlist_marquee = Some((pos, pos));
            } else if primary_down {
                if let Some((start, _)) = state.playlist_marquee {
                    state.playlist_marquee = Some((start, pos));
                }
            } else if let Some((a, b)) = state.playlist_marquee.take() {
                let mrect = Rect::from_two_pos(a, b);
                if mrect.width() > 4.0 || mrect.height() > 4.0 {
                    // Additive Shift+Marquee: keeps previous selection intact!
                    for &(tid, cid, crect) in &visible_clips {
                        if crect.intersects(mrect) {
                            state.selected_clips.insert((tid, cid));
                            state.selected_clip = Some(cid);
                            state.selected_track = Some(tid);
                        }
                    }
                }
            }
        }
    }
    if let Some((a, b)) = state.playlist_marquee {
        let mrect = Rect::from_two_pos(a, b);
        lane_painter.rect_filled(mrect, 0.0, accent_soft.linear_multiply(0.55));
        lane_painter.rect_stroke(mrect, 0.0, Stroke::new(1.0, accent), StrokeKind::Inside);
    }

    // --- Dynamic Drop Indicator Line (Insert between tracks / top / bottom) ---
    if let Some(DropTarget::InsertAt(idx)) = drop_target {
        let line_y = (tracks_rect.top() + idx as f32 * track_h - scroll_y)
            .clamp(tracks_rect.top() + 1.0, tracks_rect.bottom() - 2.0);
        painter.hline(tracks_rect.x_range(), line_y, Stroke::new(3.0, accent));
    }

    // Handle Drop on Pointer Release!
    if primary_released {
        if let Some(payload) = state.active_drag.take() {
            if let Some(dt) = drop_target {
                match (payload, dt) {
                    (DragPayload::TrackReorder(tid), DropTarget::InsertAt(idx)) => {
                        let cur_idx = track_ids.iter().position(|&id| id == tid).unwrap_or(0);
                        let adj = if idx > cur_idx { idx - 1 } else { idx };
                        pending_cmds.push(Command::ReorderTrack {
                            track_id: tid,
                            new_index: adj,
                        });
                    }
                    (
                        DragPayload::BrowserPreset {
                            soundfont,
                            bank,
                            preset,
                            name,
                        },
                        DropTarget::ReplaceTrack(tid),
                    ) => {
                        if let Some(tr) = state.project.track(tid) {
                            if let TrackKind::Instrument(mut cfg) = tr.kind.clone() {
                                cfg.soundfont = soundfont;
                                cfg.bank = bank;
                                cfg.preset = preset;
                                pending_cmds.push(Command::SetTrackInstrument {
                                    track_id: tid,
                                    config: cfg,
                                });
                                pending_cmds.push(Command::RenameTrack {
                                    track_id: tid,
                                    name,
                                });
                                state.selected_track = Some(tid);
                            }
                        }
                    }
                    (
                        DragPayload::BrowserPreset {
                            soundfont,
                            bank,
                            preset,
                            name,
                        },
                        DropTarget::InsertAt(idx),
                    ) => {
                        if let Ok(out) = state.dispatch(Command::AddInstrumentTrack {
                            name,
                            config: InstrumentConfig {
                                soundfont,
                                bank,
                                preset,
                                ..Default::default()
                            },
                        }) {
                            if let Some(new_tid) = out.created_track {
                                let _ = state.dispatch(Command::ReorderTrack {
                                    track_id: new_tid,
                                    new_index: idx,
                                });
                                state.selected_track = Some(new_tid);
                            }
                        }
                    }
                    (DragPayload::BrowserAudio { asset, name }, DropTarget::InsertAt(idx)) => {
                        if let Ok(out) = state.dispatch(Command::AddAudioTrack { name }) {
                            if let Some(new_tid) = out.created_track {
                                let _ = state.dispatch(Command::ReorderTrack {
                                    track_id: new_tid,
                                    new_index: idx,
                                });
                                let _ = state.dispatch(Command::PlaceAudioClip {
                                    track_id: new_tid,
                                    asset,
                                    start_tick: 0,
                                    length_ticks: bar_ticks * 2,
                                    trim_start_sec: 0.0,
                                    fade_in_sec: 0.05,
                                    fade_out_sec: 0.08,
                                    gain: 1.0,
                                });
                                state.selected_track = Some(new_tid);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    // --- Live Playhead Line (Theme-harmonized with subtle ruler head) ---
    let play_x = tick_to_x(state.telemetry.playhead());
    if play_x >= lane_clip_rect.left() && play_x <= lane_clip_rect.right() {
        let head_col = accent;
        painter.vline(
            play_x,
            ruler_rect.top()..=tracks_rect.bottom(),
            Stroke::new(1.25, head_col.linear_multiply(0.95)),
        );
        let tri = vec![
            pos2(play_x - 5.0, ruler_rect.top()),
            pos2(play_x + 5.0, ruler_rect.top()),
            pos2(play_x, ruler_rect.top() + 7.0),
        ];
        painter.add(egui::Shape::convex_polygon(tri, head_col, Stroke::NONE));
    }

    // --- Horizontal Scrollbar ---
    draw_horizontal_scrollbar(
        ui,
        hscroll_rect,
        colors,
        &mut state.playlist_scroll_x,
        (state.project.song_end_tick().max(bar_ticks * 16) as f32) * px_per_tick,
        lane_clip_rect.width(),
        "pl_hscroll",
    );

    for cmd in pending_cmds {
        if let Ok(out) = state.dispatch(cmd) {
            if let Some(cid) = out.created_clip {
                state.selected_clip = Some(cid);
                if let Some(tid) = state.selected_track {
                    state.selected_clips.clear();
                    state.selected_clips.insert((tid, cid));
                }
            }
            if let Some(pid) = out.created_pattern {
                state.active_pattern = Some(pid);
            }
        }
    }
    if let Some((tid, cid, pid)) = pending_open_pr {
        state.open_pattern_editor(tid, cid, pid);
    }
}

pub fn draw_horizontal_scrollbar(
    ui: &mut egui::Ui,
    rect: Rect,
    colors: &ThemeColors,
    scroll_x: &mut f32,
    content_w: f32,
    viewport_w: f32,
    id_salt: &str,
) {
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 0.0, colors.list_bg32());
    p.hline(rect.x_range(), rect.top(), Stroke::new(1.0, colors.panel_border32()));

    let total_w = content_w.max(viewport_w * 1.5);
    let max_scroll = (total_w - viewport_w).max(1.0);
    *scroll_x = (*scroll_x).clamp(0.0, max_scroll);

    let thumb_frac = (viewport_w / total_w).clamp(0.08, 1.0);
    let thumb_w = (rect.width() * thumb_frac).max(28.0);
    let travel = (rect.width() - thumb_w).max(1.0);
    let thumb_x = rect.left() + (*scroll_x / max_scroll) * travel;
    let thumb = Rect::from_min_size(
        pos2(thumb_x, rect.top() + 2.5),
        vec2(thumb_w, (rect.height() - 5.0).max(4.0)),
    );

    let resp = ui.interact(rect, Id::new(id_salt), Sense::click_and_drag());
    let thumb_col = if resp.dragged() {
        colors.selection_stroke32().linear_multiply(0.85)
    } else if resp.hovered() {
        colors.text_muted32().linear_multiply(0.75)
    } else {
        colors.panel_border32().linear_multiply(1.25)
    };
    p.rect_filled(thumb, CornerRadius::same(2), thumb_col);

    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let norm = ((pos.x - rect.left() - thumb_w * 0.5) / travel).clamp(0.0, 1.0);
            *scroll_x = norm * max_scroll;
        }
    }
}

fn flat_corner_btn(
    ui: &mut egui::Ui,
    label: &str,
    width: f32,
    text_color: Color32,
    colors: &ThemeColors,
    tooltip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 20.0), Sense::click());
    let resp = resp.on_hover_text(tooltip);
    let p = ui.painter();
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        p.rect_filled(rect, 0.0, colors.selection_bg_fill32());
    }
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(11.0),
        if resp.hovered() { colors.text_primary32() } else { text_color },
    );
    resp
}

fn toggle_chip(
    ui: &mut egui::Ui,
    label: &str,
    active: bool,
    active_fill: Color32,
    colors: &ThemeColors,
    tooltip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(20.0, 18.0), Sense::click());
    let resp = resp.on_hover_text(tooltip);
    let p = ui.painter();
    let fill = if active {
        active_fill
    } else if resp.hovered() {
        colors.panel_header_bg32()
    } else {
        colors.list_bg32()
    };
    let stroke_col = if resp.hovered() {
        colors.selection_stroke32()
    } else {
        colors.panel_border32()
    };
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    p.rect_filled(rect, 0.0, fill);
    p.rect_stroke(rect, 0.0, Stroke::new(1.0, stroke_col), StrokeKind::Inside);
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::monospace(10.0),
        if active || resp.hovered() {
            colors.text_primary32()
        } else {
            colors.text_muted32()
        },
    );
    resp
}

fn automation_target_label(target: &AutomationTarget) -> String {
    match target {
        AutomationTarget::TrackVolume => "Vol".into(),
        AutomationTarget::TrackPan => "Pan".into(),
        AutomationTarget::MasterVolume => "Master".into(),
        AutomationTarget::FxParam { param, .. } => format!("FX:{param}"),
    }
}
