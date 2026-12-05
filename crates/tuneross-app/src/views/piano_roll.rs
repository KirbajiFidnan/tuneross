//! Professional Piano Roll:
//! - Full input isolation (never triggers when a floating/dock panel is above it)
//! - Cursor-anchored horizontal zoom (Ctrl+Wheel), vertical zoom (Shift+Wheel), middle-drag pan, horizontal scrollbar
//! - Instant click-to-draw, Shift+Drag marquee multi-selection, Ctrl+D multi-duplicate, Delete/Backspace multi-delete
//! - Dedicated Pattern Loop Play, Linked/Unique toggle, 3-mode Scale Lock, Chord Stamp, NerdFont icons.

use crate::state::{AppState, NoteDragState, PianoTool};
use crate::views::playlist::draw_horizontal_scrollbar;
use rossframework::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Rect, Sense, Stroke, StrokeKind,
};
use rossframework::icons;
use rossframework::ThemeColors;
use tuneross_audio::PlaybackMode;
use tuneross_core::{
    build_scale_chord, build_scale_voicing, midi_note_name, snap_tick_floor, snap_tick_nearest,
    ChordKind, Command, EditScope, GridDivision, ScaleKind, ScaleLockMode, Tick, PPQ,
};

const TOOLBAR_H: f32 = 30.0;
const KEYBOARD_W: f32 = 58.0;
const VELOCITY_H: f32 = 44.0;
const SCROLLBAR_H: f32 = 12.0;

pub fn show_piano_roll(
    ui: &mut egui::Ui,
    rect: Rect,
    colors: &ThemeColors,
    state: &mut AppState,
    show_popout_btn: bool,
    allow_input: bool,
) {
    let accent = colors.selection_stroke32();
    let accent_soft = colors.selection_bg_fill32();

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, colors.clear_color32());

    let Some(pat_id) = state.active_pattern else {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "No Pattern Selected — Double-click a clip in Playlist to edit notes",
            FontId::proportional(13.0),
            colors.text_muted32(),
        );
        return;
    };

    // --- Top Toolbar ---
    let bar_rect = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + TOOLBAR_H));
    painter.rect_filled(bar_rect, 0.0, colors.panel_header_bg32());
    painter.hline(
        bar_rect.x_range(),
        bar_rect.bottom(),
        Stroke::new(1.0, colors.panel_border32()),
    );

    let group_size = state.project.linked_group_size(pat_id);
    let is_pat_playing = state.telemetry.is_playing()
        && matches!(state.playback_mode, PlaybackMode::Pattern { pattern_id, .. } if pattern_id == pat_id);

    let mut tb_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bar_rect.shrink2(vec2(6.0, 2.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    tb_ui.set_clip_rect(bar_rect);
    tb_ui.spacing_mut().item_spacing.x = 3.0;
    {
        let ui = &mut tb_ui;
        let play_icon = if is_pat_playing { icons::PAUSE } else { icons::PLAY };
        if pr_toolbar_btn(
            ui,
            24.0,
            play_icon,
            is_pat_playing,
            true,
            colors,
            "Loop-play only this pattern (Space)",
        )
        .clicked()
        {
            state.toggle_pattern_play();
        }

        pr_toolbar_sep(ui, colors);

        let linked_active = state.edit_scope == EditScope::LinkedGroup;
        let linked_label = if group_size > 1 {
            format!("{} {group_size}", icons::LOCK)
        } else {
            icons::LOCK.to_owned()
        };
        let linked_w = if group_size > 1 { 34.0 } else { 24.0 };
        if pr_toolbar_btn(
            ui,
            linked_w,
            &linked_label,
            linked_active,
            true,
            colors,
            "Linked Mode: edits propagate to linked sibling clips",
        )
        .clicked()
        {
            state.edit_scope = EditScope::LinkedGroup;
        }
        if pr_toolbar_btn(
            ui,
            24.0,
            icons::UNLOCK,
            !linked_active,
            true,
            colors,
            "Unique Mode: edits stay inside this clip only",
        )
        .clicked()
        {
            state.edit_scope = EditScope::Unique;
        }

        pr_toolbar_sep(ui, colors);

        if pr_toolbar_btn(
            ui,
            24.0,
            icons::PENCIL,
            state.piano_tool == PianoTool::Draw,
            true,
            colors,
            "Draw Note (B) — Click: single • Alt+Click: lower Triad • Ctrl+Click: upper Triad",
        )
        .clicked()
        {
            state.piano_tool = PianoTool::Draw;
        }
        if pr_toolbar_btn(
            ui,
            24.0,
            icons::CUT,
            state.piano_tool == PianoTool::Cut,
            true,
            colors,
            "Cut / Slice Tool (C) — drag a line across notes to split (Shift: vertical, Alt: free)",
        )
        .clicked()
        {
            state.piano_tool = PianoTool::Cut;
        }
        if pr_toolbar_btn(
            ui,
            44.0,
            "Triad",
            state.piano_tool == PianoTool::ChordStamp(ChordKind::DiatonicTriad),
            true,
            colors,
            "Triad Stamp — Click / Ctrl+Click: upper Triad • Alt+Click: lower Triad",
        )
        .clicked()
        {
            state.piano_tool = PianoTool::ChordStamp(ChordKind::DiatonicTriad);
        }
        if pr_toolbar_btn(
            ui,
            34.0,
            "7th",
            state.piano_tool == PianoTool::ChordStamp(ChordKind::DiatonicSeventh),
            true,
            colors,
            "7th Stamp — Click / Ctrl+Click: upper 7th • Alt+Click: lower 7th",
        )
        .clicked()
        {
            state.piano_tool = PianoTool::ChordStamp(ChordKind::DiatonicSeventh);
        }

        pr_toolbar_sep(ui, colors);

        let cur_grid = state.project.grid_division;
        for (lbl, div) in [
            ("1/4", GridDivision::Quarter),
            ("1/8", GridDivision::Eighth),
            ("1/16", GridDivision::Sixteenth),
            ("1/8T", GridDivision::EighthTriplet),
        ] {
            if pr_toolbar_btn(ui, 34.0, lbl, cur_grid == div, true, colors, "Grid division").clicked() {
                let _ = state.dispatch(Command::SetGridDivision(div));
            }
        }

        pr_toolbar_sep(ui, colors);

        let mut scale = state.project.scale;
        let mut scale_changed = false;
        const ROOTS: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
        egui::ComboBox::from_id_salt(("pr_scale_root", show_popout_btn))
            .width(42.0)
            .selected_text(ROOTS[(scale.root % 12) as usize])
            .show_ui(ui, |ui| {
                for (i, name) in ROOTS.iter().enumerate() {
                    if ui.selectable_label(scale.root == i as u8, *name).clicked() {
                        scale.root = i as u8;
                        scale_changed = true;
                    }
                }
            });
        egui::ComboBox::from_id_salt(("pr_scale_kind", show_popout_btn))
            .width(96.0)
            .selected_text(scale.kind.display_name())
            .show_ui(ui, |ui| {
                for k in [
                    ScaleKind::Minor,
                    ScaleKind::Major,
                    ScaleKind::HarmonicMinor,
                    ScaleKind::Dorian,
                    ScaleKind::Phrygian,
                    ScaleKind::PentatonicMinor,
                    ScaleKind::Blues,
                ] {
                    if ui.selectable_label(scale.kind == k, k.display_name()).clicked() {
                        scale.kind = k;
                        scale_changed = true;
                    }
                }
            });
        let (mode_label, mode_tip) = match scale.mode {
            ScaleLockMode::Off => (icons::EYE_CLOSED, "Scale Lock: Off (click to cycle)"),
            ScaleLockMode::Highlight => (icons::EYE_OPEN, "Scale Lock: Highlight (click to cycle)"),
            ScaleLockMode::Snap => (icons::LOCK, "Scale Lock: Snap (click to cycle)"),
        };
        if pr_toolbar_btn(
            ui,
            24.0,
            mode_label,
            scale.mode == ScaleLockMode::Snap,
            true,
            colors,
            mode_tip,
        )
        .clicked()
        {
            scale.mode = match scale.mode {
                ScaleLockMode::Off => ScaleLockMode::Highlight,
                ScaleLockMode::Highlight => ScaleLockMode::Snap,
                ScaleLockMode::Snap => ScaleLockMode::Off,
            };
            scale_changed = true;
        }
        if scale_changed {
            let _ = state.dispatch(Command::SetScale(scale));
        }

        pr_toolbar_sep(ui, colors);

        let has_sel = !state.selected_notes.is_empty();
        if pr_toolbar_btn(
            ui,
            24.0,
            icons::TRASH,
            false,
            has_sel,
            colors,
            "Delete selected notes (Delete / Backspace)",
        )
        .clicked()
            && has_sel
        {
            state.delete_selected_notes();
        }

        if show_popout_btn {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if pr_toolbar_btn(
                    ui,
                    24.0,
                    "↗",
                    false,
                    true,
                    colors,
                    "Pop-Out Piano Roll as floating window",
                )
                .clicked()
                {
                    state.piano_roll_popped_out = true;
                    state.central_view = crate::state::CentralView::Playlist;
                }
            });
        }
    }

    // Main Roll + Velocity + Scrollbar Rects
    let body_top = bar_rect.bottom();
    let hscroll_top = (rect.bottom() - SCROLLBAR_H).max(body_top + 60.0);
    let vel_top = (hscroll_top - VELOCITY_H).max(body_top + 40.0);
    let keys_rect = Rect::from_min_max(pos2(rect.left(), body_top), pos2(rect.left() + KEYBOARD_W, vel_top));
    let grid_rect = Rect::from_min_max(pos2(keys_rect.right(), body_top), pos2(rect.right(), vel_top));
    let vel_rect = Rect::from_min_max(pos2(keys_rect.right(), vel_top), pos2(rect.right(), hscroll_top));
    let hscroll_rect = Rect::from_min_max(pos2(keys_rect.right(), hscroll_top), rect.max);

    // --- Cursor-Anchored Horizontal Zoom, Vertical Zoom & Middle-Drag Pan ---
    if allow_input && ui.rect_contains_pointer(grid_rect) {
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
            state.pr_scroll_x = (state.pr_scroll_x - ptr_delta.x).max(0.0);
            let pitch_delta = (ptr_delta.y / state.pr_row_height).round() as i32;
            if pitch_delta != 0 {
                state.pr_top_pitch = (state.pr_top_pitch + pitch_delta).clamp(24, 120);
            }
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
            let old_ppt = state.pr_px_per_tick;
            let new_ppt = (old_ppt * factor).clamp(0.025, 0.90);
            if let Some(hp) = hover_pos {
                let rel_x = (hp.x - grid_rect.left()).max(0.0);
                let anchor_tick = (rel_x + state.pr_scroll_x) / old_ppt;
                state.pr_scroll_x = (anchor_tick * new_ppt - rel_x).max(0.0);
            }
            state.pr_px_per_tick = new_ppt;
        } else if shift && scroll_y.abs() > 0.1 {
            state.pr_row_height = (state.pr_row_height + scroll_y * 0.1).clamp(11.0, 28.0);
        } else if alt && scroll_y.abs() > 0.1 {
            state.pr_scroll_x = (state.pr_scroll_x - scroll_y * 1.5).max(0.0);
        } else {
            if scroll_x.abs() > 0.1 {
                state.pr_scroll_x = (state.pr_scroll_x - scroll_x).max(0.0);
            }
            if scroll_y.abs() > 0.1 {
                let step = (scroll_y / 20.0).round() as i32;
                if step != 0 {
                    state.pr_top_pitch = (state.pr_top_pitch + step).clamp(24, 120);
                }
            }
        }
    }

    let row_h = state.pr_row_height;
    let px_per_tick = state.pr_px_per_tick;
    let scroll_x = state.pr_scroll_x;
    let top_pitch = state.pr_top_pitch;
    let visible_rows = (grid_rect.height() / row_h).ceil() as i32 + 1;
    let step_ticks = state.project.grid_division.ticks(state.project.time_signature);
    let scale = state.project.scale;

    let tick_to_x = |t: Tick| grid_rect.left() + (t as f32) * px_per_tick - scroll_x;
    let x_to_tick = |x: f32| (((x - grid_rect.left() + scroll_x).max(0.0)) / px_per_tick).round() as Tick;
    let pitch_to_y = |p: i32| grid_rect.top() + (top_pitch - p) as f32 * row_h;
    let y_to_pitch = |y: f32| (top_pitch - ((y - grid_rect.top()) / row_h).floor() as i32).clamp(0, 127) as u8;

    let grid_painter = ui.painter_at(grid_rect);
    let keys_painter = ui.painter_at(keys_rect);

    for r in 0..visible_rows {
        let p = top_pitch - r;
        if !(0..=127).contains(&p) {
            continue;
        }
        let y0 = grid_rect.top() + r as f32 * row_h;
        let y1 = y0 + row_h;
        let pc = p % 12;
        let is_black = matches!(pc, 1 | 3 | 6 | 8 | 10);
        let in_scale = scale.is_in_scale(p as u8);

        let row_bg = if scale.mode != ScaleLockMode::Off && in_scale {
            if is_black {
                colors.list_stripe_bg32().linear_multiply(1.1)
            } else {
                colors.panel_bg32().linear_multiply(1.22)
            }
        } else if is_black {
            colors.clear_color32()
        } else {
            colors.panel_bg32().linear_multiply(0.82)
        };
        grid_painter.rect_filled(
            Rect::from_min_max(pos2(grid_rect.left(), y0), pos2(grid_rect.right(), y1)),
            0.0,
            row_bg,
        );
        grid_painter.hline(
            grid_rect.x_range(),
            y1,
            Stroke::new(0.5, colors.panel_border32().linear_multiply(0.45)),
        );

        let krect = Rect::from_min_max(pos2(keys_rect.left(), y0), pos2(keys_rect.right(), y1));
        let key_fill = if is_black {
            Color32::from_rgb(28, 30, 36)
        } else {
            Color32::from_rgb(205, 210, 218)
        };
        keys_painter.rect_filled(krect, 0.0, key_fill);
        if scale.mode != ScaleLockMode::Off && in_scale {
            keys_painter.rect_filled(
                Rect::from_min_max(pos2(krect.right() - 4.0, y0), pos2(krect.right(), y1)),
                0.0,
                accent,
            );
        }
        keys_painter.hline(krect.x_range(), y1, Stroke::new(0.5, Color32::from_rgb(60, 64, 72)));
        if pc == 0 || row_h >= 15.0 {
            let txt_col = if is_black { Color32::from_gray(180) } else { Color32::from_gray(30) };
            keys_painter.text(
                pos2(krect.left() + 4.0, krect.center().y),
                Align2::LEFT_CENTER,
                midi_note_name(p as u8),
                FontId::monospace(9.5),
                txt_col,
            );
        }
        if allow_input {
            let k_resp = ui.interact(krect, Id::new(("pr_key", show_popout_btn, p)), Sense::click());
            if k_resp.clicked() {
                state.audition_note(p as u8, 105);
            }
        }
    }

    let Some(pat) = state.project.pattern(pat_id).cloned() else {
        return;
    };
    let max_ticks = pat.length_ticks.max(PPQ * 4);

    let pat_end_x = tick_to_x(pat.length_ticks);
    if pat_end_x < grid_rect.right() {
        grid_painter.rect_filled(
            Rect::from_min_max(pos2(pat_end_x.max(grid_rect.left()), grid_rect.top()), grid_rect.max),
            0.0,
            Color32::from_rgba_unmultiplied(0, 0, 0, 90),
        );
    }

    let mut t = 0u64;
    while t <= max_ticks {
        let x = tick_to_x(t);
        if x >= grid_rect.left() && x <= grid_rect.right() {
            let is_bar = t.is_multiple_of(state.project.time_signature.ticks_per_bar());
            let is_beat = t.is_multiple_of(PPQ);
            let stroke = if is_bar {
                Stroke::new(1.2, colors.panel_border32())
            } else if is_beat {
                Stroke::new(0.8, colors.panel_border32().linear_multiply(0.75))
            } else {
                Stroke::new(0.5, colors.panel_border32().linear_multiply(0.35))
            };
            grid_painter.vline(x, grid_rect.y_range(), stroke);
        }
        t = t.saturating_add(step_ticks.max(60));
    }

    // Draw notes
    let mut note_rects: Vec<(tuneross_core::Note, Rect)> = Vec::with_capacity(pat.notes.len());
    for note in &pat.notes {
        let nx0 = tick_to_x(note.start_tick);
        let nx1 = tick_to_x(note.end_tick());
        let ny0 = pitch_to_y(note.pitch as i32);
        let ny1 = ny0 + row_h - 1.0;
        let nrect = Rect::from_min_max(pos2(nx0, ny0 + 0.5), pos2(nx1.max(nx0 + 8.0), ny1));
        if nrect.intersects(grid_rect) {
            let clipped = nrect.intersect(grid_rect);
            let is_sel = state.selected_notes.contains(&note.id);
            let fill = if is_sel {
                accent.linear_multiply(1.35)
            } else {
                accent
            };
            let border = if is_sel {
                Stroke::new(1.5, Color32::WHITE)
            } else {
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 110))
            };
            grid_painter.rect_filled(clipped, CornerRadius::same(2), fill);
            grid_painter.rect_stroke(clipped, CornerRadius::same(2), border, StrokeKind::Inside);
            if clipped.width() > 26.0 {
                let lbl = if note.note_link_group.is_some() {
                    format!("{} {}", icons::LOCK, midi_note_name(note.pitch))
                } else {
                    midi_note_name(note.pitch)
                };
                grid_painter.text(
                    pos2(clipped.left() + 4.0, clipped.center().y),
                    Align2::LEFT_CENTER,
                    lbl,
                    FontId::monospace(9.0),
                    Color32::from_gray(20),
                );
            }
            note_rects.push((*note, nrect));
        }
    }

    // --- Strictly Isolated Pointer Input (Zero bleed-through from overlapping floating panels!) ---
    let mut pending_cmds: Vec<Command> = Vec::new();
    let scope = state.edit_scope;

    if allow_input {
        let grid_resp = ui.interact(
            grid_rect,
            Id::new(("pr_unified_grid", show_popout_btn, pat_id.raw())),
            Sense::click_and_drag(),
        );
        let (primary_pressed, primary_down, secondary_pressed, shift_held, ctrl_held, alt_held, pointer_pos) =
            ui.input(|i| {
                (
                    i.pointer.primary_pressed(),
                    i.pointer.primary_down(),
                    i.pointer.secondary_pressed(),
                    i.modifiers.shift,
                    i.modifiers.ctrl || i.modifiers.command,
                    i.modifiers.alt,
                    i.pointer.interact_pos(),
                )
            });

        if !ui.ctx().egui_wants_keyboard_input() {
            ui.input(|i| {
                if !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.command {
                    if i.key_pressed(egui::Key::C) {
                        state.piano_tool = PianoTool::Cut;
                    } else if i.key_pressed(egui::Key::B) {
                        state.piano_tool = PianoTool::Draw;
                    }
                }
            });
        }

        if !primary_down {
            state.dragging_note = None;
            if let Some((a, b)) = state.pr_marquee.take() {
                let mrect = Rect::from_two_pos(a, b);
                if mrect.width() > 4.0 || mrect.height() > 4.0 {
                    // Additive Shift+Marquee: keeps previous selection intact!
                    for &(note, nrect) in &note_rects {
                        if nrect.intersects(mrect) {
                            state.selected_notes.insert(note.id);
                        }
                    }
                }
            }
            if let Some((a, b)) = state.pr_cut_line.take() {
                let mut cut_cmds = Vec::new();
                let mut cut_count = 0usize;
                for &(note, nrect) in &note_rects {
                    if let Some(cut_x) = line_intersects_note_x(a, b, nrect) {
                        let raw_t = x_to_tick(cut_x);
                        let cut_t = if alt_held {
                            raw_t
                        } else {
                            snap_tick_nearest(raw_t, step_ticks)
                        };
                        if cut_t > note.start_tick && cut_t < note.end_tick() {
                            let left_dur = cut_t - note.start_tick;
                            let right_dur = note.end_tick() - cut_t;
                            cut_cmds.push(Command::UpdateNote {
                                pattern_id: pat_id,
                                note_id: note.id,
                                start_tick: note.start_tick,
                                duration_tick: left_dur,
                                pitch: note.pitch,
                                velocity: note.velocity,
                                scope,
                            });
                            cut_cmds.push(Command::AddNote {
                                pattern_id: pat_id,
                                start_tick: cut_t,
                                duration_tick: right_dur,
                                pitch: note.pitch,
                                velocity: note.velocity,
                                respect_scale_lock: false,
                                scope,
                            });
                            cut_count += 1;
                        }
                    }
                }
                if !cut_cmds.is_empty() {
                    pending_cmds.push(Command::Batch {
                        label: "Cut Notes".into(),
                        commands: cut_cmds,
                    });
                    state.set_status(format!("Cut {cut_count} note(s)"), false);
                }
            }
        }

        if let Some(pos) = pointer_pos {
            if grid_rect.contains(pos)
                && (grid_resp.hovered() || grid_resp.dragged() || primary_pressed || secondary_pressed)
            {
                let hit_note = note_rects.iter().rev().find(|(_, r)| r.contains(pos));

                if secondary_pressed {
                    if let Some((note, _)) = hit_note {
                        state.selected_notes.remove(&note.id);
                        pending_cmds.push(Command::RemoveNote {
                            pattern_id: pat_id,
                            note_id: note.id,
                            scope,
                        });
                    }
                } else if primary_pressed {
                    if state.piano_tool == PianoTool::Cut {
                        state.pr_cut_line = Some((pos, pos));
                    } else if let Some((note, nrect)) = hit_note {
                        state.last_note_duration_tick = note.duration_tick.max(PPQ / 16);
                        let grab_off = x_to_tick(pos.x).saturating_sub(note.start_tick);
                        let near_right = (nrect.right() - pos.x).abs() < 10.0;

                        // Piano Roll Duplicate on Drag: Ctrl+Drag = Unique Duplicate, Alt+Drag = Linked Duplicate!
                        if !near_right && (ctrl_held || alt_held) {
                            let clone_ids: Vec<_> = if state.selected_notes.contains(&note.id) {
                                state.selected_notes.iter().copied().collect()
                            } else {
                                vec![note.id]
                            };
                            let mut add_cmds = Vec::new();
                            let mut source_info = Vec::new();
                            for cid in &clone_ids {
                                if let Some(sn) = pat.notes.iter().find(|n| n.id == *cid) {
                                    source_info.push((sn.id, sn.note_link_group.is_some()));
                                    add_cmds.push(Command::AddNote {
                                        pattern_id: pat_id,
                                        start_tick: sn.start_tick,
                                        duration_tick: sn.duration_tick,
                                        pitch: sn.pitch,
                                        velocity: sn.velocity,
                                        respect_scale_lock: false,
                                        scope,
                                    });
                                }
                            }
                            if let Ok(out) = state.dispatch(Command::Batch {
                                label: if alt_held { "Linked Duplicate Notes".into() } else { "Unique Duplicate Notes".into() },
                                commands: add_cmds,
                            }) {
                                let created = out.created_notes;
                                for ((src_id, was_linked), new_id) in source_info.iter().zip(created.iter()) {
                                    // Alt+Drag always links; Ctrl+Drag preserves existing link if source note already had one!
                                    if alt_held || *was_linked {
                                        let _ = state.dispatch(Command::LinkNotes {
                                            pattern_id: pat_id,
                                            note_ids: vec![*src_id, *new_id],
                                        });
                                    }
                                }
                                if let Some(&first_new) = created.first() {
                                    state.selected_notes = created.into_iter().collect();
                                    state.dragging_note = Some(NoteDragState {
                                        note_id: first_new,
                                        resizing: false,
                                        grab_offset_ticks: grab_off,
                                        resize_origin_x: None,
                                    });
                                    state.set_status(
                                        if alt_held { "Linked duplicate note(s) (Alt+Drag)" } else { "Unique duplicate note(s) (Ctrl+Drag)" },
                                        false,
                                    );
                                }
                            }
                        } else {
                            if !shift_held && !state.selected_notes.contains(&note.id) {
                                state.selected_notes.clear();
                            }
                            state.selected_notes.insert(note.id);
                            state.dragging_note = Some(NoteDragState {
                                note_id: note.id,
                                resizing: near_right,
                                grab_offset_ticks: grab_off,
                                resize_origin_x: None,
                            });
                        }
                        state.audition_note(note.pitch, note.velocity);
                    } else if shift_held {
                        // Shift+Drag on empty grid starts Marquee multi-selection!
                        state.pr_marquee = Some((pos, pos));
                    } else {
                        // Instant click-to-place note using last interacted note duration
                        // and 3-mode modifier voicing: plain = single, Alt = +2 lower, Ctrl = +2 higher
                        let start = snap_tick_floor(x_to_tick(pos.x), step_ticks);
                        let raw_pitch = y_to_pitch(pos.y);
                        let place_dur = state.last_note_duration_tick.max(PPQ / 16);
                        state.selected_notes.clear();
                        match state.piano_tool {
                            PianoTool::Draw => {
                                let direction: i8 = if ctrl_held {
                                    1
                                } else if alt_held {
                                    -1
                                } else {
                                    0
                                };
                                let pitches = build_scale_voicing(raw_pitch, direction, &scale);
                                for &p in &pitches {
                                    state.audition_note(p, 100);
                                }
                                if pitches.len() <= 1 {
                                    let final_pitch = pitches.first().copied().unwrap_or(scale.apply_lock(raw_pitch));
                                    if let Ok(out) = state.dispatch(Command::AddNote {
                                        pattern_id: pat_id,
                                        start_tick: start,
                                        duration_tick: place_dur,
                                        pitch: final_pitch,
                                        velocity: 100,
                                        respect_scale_lock: true,
                                        scope,
                                    }) {
                                        if let Some(&nid) = out.created_notes.first() {
                                            state.selected_notes.insert(nid);
                                            state.dragging_note = Some(NoteDragState {
                                                note_id: nid,
                                                resizing: true,
                                                grab_offset_ticks: 0,
                                                resize_origin_x: Some(pos.x),
                                            });
                                        }
                                    }
                                } else {
                                    let cmds: Vec<Command> = pitches
                                        .iter()
                                        .map(|&p| Command::AddNote {
                                            pattern_id: pat_id,
                                            start_tick: start,
                                            duration_tick: place_dur,
                                            pitch: p,
                                            velocity: 100,
                                            respect_scale_lock: false,
                                            scope,
                                        })
                                        .collect();
                                    let label = if direction > 0 {
                                        "Add Scale Upper Triad"
                                    } else {
                                        "Add Scale Lower Triad"
                                    };
                                    if let Ok(out) = state.dispatch(Command::Batch {
                                        label: label.into(),
                                        commands: cmds,
                                    }) {
                                        for nid in out.created_notes {
                                            state.selected_notes.insert(nid);
                                        }
                                        state.set_status(
                                            if direction > 0 {
                                                "Placed note + 2 higher scale tones (Ctrl+Click)"
                                            } else {
                                                "Placed note + 2 lower scale tones (Alt+Click)"
                                            },
                                            false,
                                        );
                                    }
                                }
                            }
                            PianoTool::Cut => {}
                            PianoTool::ChordStamp(kind) => {
                                // Alt+Click = lower (pes) Triad/7th; plain or Ctrl+Click = upper (tiz) Triad/7th
                                let direction: i8 = if alt_held { -1 } else { 1 };
                                let pitches = build_scale_chord(raw_pitch, kind, direction, &scale);
                                for &p in &pitches {
                                    state.audition_note(p, 96);
                                }
                                let cmds: Vec<Command> = pitches
                                    .iter()
                                    .map(|&p| Command::AddNote {
                                        pattern_id: pat_id,
                                        start_tick: start,
                                        duration_tick: place_dur,
                                        pitch: p,
                                        velocity: 96,
                                        respect_scale_lock: false,
                                        scope,
                                    })
                                    .collect();
                                let lbl = match (kind, direction < 0) {
                                    (ChordKind::DiatonicSeventh, true) => "Stamp Lower 7th",
                                    (ChordKind::DiatonicSeventh, false) => "Stamp Upper 7th",
                                    (_, true) => "Stamp Lower Triad",
                                    (_, false) => "Stamp Upper Triad",
                                };
                                if let Ok(out) = state.dispatch(Command::Batch {
                                    label: lbl.into(),
                                    commands: cmds,
                                }) {
                                    for nid in out.created_notes {
                                        state.selected_notes.insert(nid);
                                    }
                                    state.set_status(lbl, false);
                                }
                            }
                        }
                    }
                } else if primary_down {
                    if let Some((start_p, _)) = state.pr_cut_line {
                        let end_p = if shift_held {
                            pos2(start_p.x, pos.y)
                        } else {
                            pos
                        };
                        state.pr_cut_line = Some((start_p, end_p));
                    } else if let Some((start_p, _)) = state.pr_marquee {
                        state.pr_marquee = Some((start_p, pos));
                    } else if let Some(mut drag) = state.dragging_note {
                        if let Some(note) = state
                            .project
                            .pattern(pat_id)
                            .and_then(|p| p.notes.iter().find(|n| n.id == drag.note_id))
                            .copied()
                        {
                            if drag.resizing {
                                let armed = match drag.resize_origin_x {
                                    Some(ox) if (pos.x - ox).abs() < 6.0 => false,
                                    Some(_) => {
                                        drag.resize_origin_x = None;
                                        state.dragging_note = Some(drag);
                                        true
                                    }
                                    None => true,
                                };
                                if armed {
                                    let end_t = snap_tick_floor(x_to_tick(pos.x) + step_ticks / 2, step_ticks)
                                        .max(note.start_tick + step_ticks);
                                    let new_dur = end_t.saturating_sub(note.start_tick).max(step_ticks);
                                    if new_dur != note.duration_tick {
                                        state.last_note_duration_tick = new_dur;
                                        pending_cmds.push(Command::UpdateNote {
                                            pattern_id: pat_id,
                                            note_id: note.id,
                                            start_tick: note.start_tick,
                                            duration_tick: new_dur,
                                            pitch: note.pitch,
                                            velocity: note.velocity,
                                            scope,
                                        });
                                    }
                                }
                            } else {
                                // Subtract grab_offset_ticks so the note moves smoothly from where you grabbed it!
                                let raw_start = x_to_tick(pos.x).saturating_sub(drag.grab_offset_ticks);
                                let new_start = snap_tick_nearest(raw_start, step_ticks);
                                let new_p = scale.apply_lock(y_to_pitch(pos.y));
                                if new_start != note.start_tick || new_p != note.pitch {
                                    if new_p != note.pitch {
                                        state.audition_note(new_p, note.velocity);
                                    }
                                    // Move all selected notes together by the same delta!
                                    let dt = new_start as i64 - note.start_tick as i64;
                                    let dp = new_p as i32 - note.pitch as i32;
                                    let selected_ids: Vec<_> = state.selected_notes.iter().copied().collect();
                                    let mut batch = Vec::new();
                                    for sid in selected_ids {
                                        if let Some(sn) = state
                                            .project
                                            .pattern(pat_id)
                                            .and_then(|p| p.notes.iter().find(|n| n.id == sid))
                                        {
                                            let st_t = (sn.start_tick as i64 + dt).max(0) as Tick;
                                            let sp = (sn.pitch as i32 + dp).clamp(0, 127) as u8;
                                            batch.push(Command::UpdateNote {
                                                pattern_id: pat_id,
                                                note_id: sn.id,
                                                start_tick: st_t,
                                                duration_tick: sn.duration_tick,
                                                pitch: sp,
                                                velocity: sn.velocity,
                                                scope,
                                            });
                                        }
                                    }
                                    if !batch.is_empty() {
                                        pending_cmds.push(Command::Batch {
                                            label: "Move Notes".into(),
                                            commands: batch,
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some((a, b)) = state.pr_marquee {
        let mrect = Rect::from_two_pos(a, b);
        grid_painter.rect_filled(mrect, 0.0, accent_soft.linear_multiply(0.55));
        grid_painter.rect_stroke(mrect, 0.0, Stroke::new(1.0, accent), StrokeKind::Inside);
    }

    if let Some((a, b)) = state.pr_cut_line {
        let alt_down = ui.input(|i| i.modifiers.alt);
        grid_painter.line_segment([a, b], Stroke::new(1.5, accent));
        grid_painter.circle_filled(a, 2.5, accent);
        grid_painter.circle_filled(b, 2.5, accent);
        for &(note, nrect) in &note_rects {
            if let Some(cut_x) = line_intersects_note_x(a, b, nrect) {
                let raw_t = x_to_tick(cut_x);
                let cut_t = if alt_down {
                    raw_t
                } else {
                    snap_tick_nearest(raw_t, step_ticks)
                };
                if cut_t > note.start_tick && cut_t < note.end_tick() {
                    let sx = tick_to_x(cut_t);
                    grid_painter.vline(
                        sx,
                        nrect.y_range(),
                        Stroke::new(2.0, colors.text_primary32()),
                    );
                }
            }
        }
    }

    // Live Pattern Playhead line
    if matches!(state.playback_mode, PlaybackMode::Pattern { pattern_id, .. } if pattern_id == pat_id) {
        let play_x = tick_to_x(state.telemetry.playhead());
        if play_x >= grid_rect.left() && play_x <= grid_rect.right() {
            grid_painter.vline(
                play_x,
                grid_rect.y_range(),
                Stroke::new(1.25, accent),
            );
        }
    }

    // --- Velocity Lane ---
    let vel_painter = ui.painter_at(vel_rect);
    vel_painter.rect_filled(vel_rect, 0.0, colors.panel_bg32());
    vel_painter.hline(vel_rect.x_range(), vel_rect.top(), Stroke::new(1.0, colors.panel_border32()));
    for (note, _) in &note_rects {
        let x = tick_to_x(note.start_tick);
        if x < vel_rect.left() || x > vel_rect.right() {
            continue;
        }
        let h = (note.velocity as f32 / 127.0) * (vel_rect.height() - 8.0);
        let bar = Rect::from_min_max(pos2(x, vel_rect.bottom() - h - 2.0), pos2(x + 6.0, vel_rect.bottom() - 2.0));
        vel_painter.rect_filled(bar, 1.0, accent);
        if allow_input {
            let v_resp = ui.interact(
                Rect::from_min_max(pos2(x - 2.0, vel_rect.top()), pos2(x + 8.0, vel_rect.bottom())),
                Id::new(("pr_vel", show_popout_btn, pat_id.raw(), note.id.raw())),
                Sense::click_and_drag(),
            );
            if v_resp.dragged() || v_resp.clicked() {
                if let Some(pos) = v_resp.interact_pointer_pos() {
                    let norm = ((vel_rect.bottom() - pos.y) / (vel_rect.height() - 6.0).max(1.0)).clamp(0.05, 1.0);
                    let vel = (norm * 127.0).round() as u8;
                    if vel != note.velocity {
                        pending_cmds.push(Command::UpdateNote {
                            pattern_id: pat_id,
                            note_id: note.id,
                            start_tick: note.start_tick,
                            duration_tick: note.duration_tick,
                            pitch: note.pitch,
                            velocity: vel,
                            scope,
                        });
                    }
                }
            }
        }
    }

    // Horizontal Scrollbar
    draw_horizontal_scrollbar(
        ui,
        hscroll_rect,
        colors,
        &mut state.pr_scroll_x,
        (max_ticks as f32) * px_per_tick + 240.0,
        grid_rect.width(),
        if show_popout_btn { "pr_hscroll_main" } else { "pr_hscroll_float" },
    );

    for cmd in pending_cmds {
        let _ = state.dispatch(cmd);
    }
}

fn pr_toolbar_btn(
    ui: &mut egui::Ui,
    width: f32,
    label: &str,
    active: bool,
    enabled: bool,
    colors: &ThemeColors,
    tooltip: &str,
) -> egui::Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 22.0), sense);
    let resp = resp.on_hover_text(tooltip);
    let p = ui.painter();
    let hovered = enabled && resp.hovered();
    if active {
        p.rect_filled(rect, 0.0, colors.selection_bg_fill32());
        p.rect_stroke(rect, 0.0, Stroke::new(1.0, colors.selection_stroke32()), StrokeKind::Inside);
    } else if hovered {
        p.rect_filled(rect, 0.0, colors.panel_bg32());
        p.rect_stroke(rect, 0.0, Stroke::new(1.0, colors.panel_border32()), StrokeKind::Inside);
    }
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let text_col = if !enabled {
        colors.text_muted32().linear_multiply(0.45)
    } else if active || hovered {
        colors.text_primary32()
    } else {
        colors.text_muted32()
    };
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(11.5),
        text_col,
    );
    resp
}

fn pr_toolbar_sep(ui: &mut egui::Ui, colors: &ThemeColors) {
    let (rect, _) = ui.allocate_exact_size(vec2(7.0, 22.0), Sense::hover());
    ui.painter().vline(
        rect.center().x,
        (rect.top() + 3.0)..=(rect.bottom() - 3.0),
        Stroke::new(1.0, colors.panel_border32()),
    );
}

/// Returns the X coordinate where line segment (a -> b) crosses a note rect,
/// or None if the segment does not intersect the note's vertical & horizontal span.
fn line_intersects_note_x(a: egui::Pos2, b: egui::Pos2, nrect: Rect) -> Option<f32> {
    let min_y = a.y.min(b.y);
    let max_y = a.y.max(b.y);
    if max_y < nrect.top() || min_y > nrect.bottom() {
        return None;
    }
    let cy = nrect.center().y.clamp(min_y, max_y);
    let dy = b.y - a.y;
    let cut_x = if dy.abs() < 0.001 {
        let min_x = a.x.min(b.x);
        let max_x = a.x.max(b.x);
        if max_x <= nrect.left() || min_x >= nrect.right() {
            return None;
        }
        (min_x.max(nrect.left()) + max_x.min(nrect.right())) * 0.5
    } else {
        let t = ((cy - a.y) / dy).clamp(0.0, 1.0);
        a.x + t * (b.x - a.x)
    };
    if cut_x > nrect.left() && cut_x < nrect.right() {
        Some(cut_x)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cut_line_intersects_vertical_and_diagonal_notes() {
        let note_rect = Rect::from_min_max(pos2(100.0, 40.0), pos2(200.0, 56.0));
        let x = line_intersects_note_x(pos2(150.0, 10.0), pos2(150.0, 100.0), note_rect);
        assert_eq!(x, Some(150.0));
        assert_eq!(
            line_intersects_note_x(pos2(50.0, 10.0), pos2(50.0, 100.0), note_rect),
            None
        );
        assert_eq!(
            line_intersects_note_x(pos2(150.0, 0.0), pos2(150.0, 30.0), note_rect),
            None
        );
    }
}
