//! Tuneross — SoundFont-focused lightweight desktop DAW built on Rossframework,
//! tuneross-core, and tuneross-audio.

mod default_sf2;
mod panels;
mod state;
mod views;

use crate::panels::browser::BrowserPanel;
use crate::panels::export_dialog::ExportDialogPanel;
use crate::panels::fx_picker::FxPickerPanel;
use crate::panels::inspector::InspectorPanel;
use crate::panels::mixer::MixerPanel;
use crate::panels::piano_roll_panel::PianoRollFloatingPanel;
use crate::state::{AppState, CentralView, DragPayload};
use crate::views::piano_roll::show_piano_roll;
use crate::views::playlist::show_playlist;
use crate::views::step_sequencer::show_step_sequencer;
use rossframework::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Key, Rect, Stroke, StrokeKind};
use rossframework::icons;
use rossframework::top_bar::split_frame;
use rossframework::{
    AppConfig, ButtonStyle, DockAction, DocumentTab, MenuEntry, MenuSpec, PanelChrome, PanelId,
    PanelMetadata, PanelPlacement, PanelSpec, RossApp, RossContext, ThemeColors, TopBarEvent,
};
use std::cell::RefCell;
use std::rc::Rc;
use tuneross_audio::{
    analyze_project, export_midi, AudioCommand, ExportFormat, ExportOptions,
};
use tuneross_core::{theory_check, tick_to_bar_beat_tick, Command};

const PANEL_BROWSER: u64 = 1;
const PANEL_INSPECTOR: u64 = 2;
const PANEL_MIXER: u64 = 3;
const PANEL_PIANO_ROLL_FLOAT: u64 = 4;
const PANEL_FX_PICKER: u64 = 5;
const PANEL_EXPORT_DIALOG: u64 = 6;

struct TunerossApp {
    state: Rc<RefCell<AppState>>,
}

impl TunerossApp {
    fn new() -> Self {
        Self {
            state: Rc::new(RefCell::new(AppState::new())),
        }
    }

    fn sync_document_tab(&self, ctx: &mut RossContext<'_>) {
        let st = self.state.borrow();
        ctx.top_bar.set_tabs(vec![DocumentTab {
            id: 1,
            title: st.project.name.clone(),
            dirty: st.undo.is_dirty(),
            active: true,
        }]);
    }

    fn add_browser_panel(&self, ctx: &mut RossContext<'_>) {
        let _ = ctx.dock.add_spec(PanelSpec {
            id: PanelId::new(PANEL_BROWSER),
            metadata: PanelMetadata::new("Browser", true, vec2(220.0, 180.0)),
            placement: PanelPlacement::DockedLeft,
            floating_rect: Rect::from_min_size(pos2(40.0, 140.0), vec2(240.0, 480.0)),
            content: Box::new(BrowserPanel {
                state: self.state.clone(),
            }),
        });
    }

    fn add_inspector_panel(&self, ctx: &mut RossContext<'_>) {
        let _ = ctx.dock.add_spec(PanelSpec {
            id: PanelId::new(PANEL_INSPECTOR),
            metadata: PanelMetadata::new("Track Inspector", true, vec2(236.0, 180.0)),
            placement: PanelPlacement::DockedRight,
            floating_rect: Rect::from_min_size(pos2(980.0, 140.0), vec2(270.0, 480.0)),
            content: Box::new(InspectorPanel {
                state: self.state.clone(),
            }),
        });
    }

    fn add_mixer_panel(&self, ctx: &mut RossContext<'_>) {
        let _ = ctx.dock.add_spec(PanelSpec {
            id: PanelId::new(PANEL_MIXER),
            metadata: PanelMetadata::new("Mixer", true, vec2(320.0, 196.0)),
            placement: PanelPlacement::DockedBottom,
            floating_rect: Rect::from_min_size(pos2(220.0, 540.0), vec2(740.0, 220.0)),
            content: Box::new(MixerPanel {
                state: self.state.clone(),
            }),
        });
    }

    fn open_export_dialog(&self, ctx: &mut RossContext<'_>) {
        let id = PanelId::new(PANEL_EXPORT_DIALOG);
        if ctx.dock.placement(id).is_some() {
            ctx.dock.raise_floating(id);
            return;
        }
        let _ = ctx.dock.add_spec(PanelSpec {
            id,
            metadata: PanelMetadata::new("Export Audio", false, vec2(340.0, 310.0)),
            placement: PanelPlacement::Floating,
            floating_rect: Rect::from_min_size(pos2(510.0, 210.0), vec2(400.0, 370.0)),
            content: Box::new(ExportDialogPanel {
                state: self.state.clone(),
            }),
        });
    }

    fn open_fx_picker(&self, ctx: &mut RossContext<'_>) {
        let id = PanelId::new(PANEL_FX_PICKER);
        if ctx.dock.placement(id).is_some() {
            ctx.dock.raise_floating(id);
            return;
        }
        // Float-only resizable & closeable Add FX catalog
        let _ = ctx.dock.add_spec(PanelSpec {
            id,
            metadata: PanelMetadata::new("Add FX", false, vec2(280.0, 260.0)),
            placement: PanelPlacement::Floating,
            floating_rect: Rect::from_min_size(pos2(860.0, 180.0), vec2(320.0, 360.0)),
            content: Box::new(FxPickerPanel {
                state: self.state.clone(),
            }),
        });
    }

    fn open_floating_piano_roll(&self, ctx: &mut RossContext<'_>) {
        let id = PanelId::new(PANEL_PIANO_ROLL_FLOAT);
        if ctx.dock.placement(id).is_some() {
            ctx.dock.raise_floating(id);
            return;
        }
        // can_pop_out: false + Placement::Floating => float-only window with Close (X) button & full edge/corner resizing!
        let _ = ctx.dock.add_spec(PanelSpec {
            id,
            metadata: PanelMetadata::new("Piano Roll", false, vec2(520.0, 300.0)),
            placement: PanelPlacement::Floating,
            floating_rect: Rect::from_min_size(pos2(240.0, 150.0), vec2(860.0, 460.0)),
            content: Box::new(PianoRollFloatingPanel {
                state: self.state.clone(),
            }),
        });
    }
}

impl RossApp for TunerossApp {
    fn setup(&mut self, ctx: &mut RossContext<'_>) {
        ctx.top_bar.set_menus(vec![
            MenuSpec::new(
                "File",
                vec![
                    MenuEntry::header("Document"),
                    MenuEntry::action_with_shortcut("file.new", "New Project", "Ctrl+N"),
                    MenuEntry::action_with_shortcut("file.open", "Open .tuneross...", "Ctrl+O"),
                    MenuEntry::action_with_shortcut("file.save", "Save Project", "Ctrl+S"),
                    MenuEntry::action("file.save_as", "Save Project As..."),
                    MenuEntry::Separator,
                    MenuEntry::header("Export"),
                    MenuEntry::action_with_shortcut("export.dialog", "Export Audio...", "Ctrl+Shift+E"),
                    MenuEntry::action("export.wav", "Quick Export WAV (.wav)..."),
                    MenuEntry::action("export.mp3", "Quick Export MP3 (.mp3)..."),
                    MenuEntry::action("export.ogg", "Quick Export OGG (.ogg)..."),
                    MenuEntry::action("export.opus", "Quick Export Opus (.opus)..."),
                    MenuEntry::action("export.loop_wav", "Seamless Loop (.wav)..."),
                    MenuEntry::action("export.stems", "Per-Track Stems..."),
                    MenuEntry::action("export.midi", "Export MIDI (.mid)..."),
                    MenuEntry::action("file.export_pruned", "Pruned .tuneross..."),
                ],
            ),
            MenuSpec::new(
                "Edit",
                vec![
                    MenuEntry::header("History"),
                    MenuEntry::action_with_shortcut("edit.undo", "Undo", "Ctrl+Z"),
                    MenuEntry::action_with_shortcut("edit.redo", "Redo", "Ctrl+Y"),
                    MenuEntry::Separator,
                    MenuEntry::header("Analysis"),
                    MenuEntry::action("edit.theory_check", "Music Theory Check"),
                    MenuEntry::action("edit.analyze", "Audio DSP Analysis (LUFS)"),
                ],
            ),
            MenuSpec::new(
                "Track",
                vec![
                    MenuEntry::header("Add Track"),
                    MenuEntry::action("track.add_inst", "Instrument Track (SF2)"),
                    MenuEntry::action("track.add_audio", "Audio Clip Track"),
                    MenuEntry::Separator,
                    MenuEntry::header("Import"),
                    MenuEntry::action("track.import_sf2", "Import SoundFont (.sf2)..."),
                    MenuEntry::action("track.import_audio", "Import Audio Clip..."),
                ],
            ),
            MenuSpec::new(
                "Panels",
                vec![
                    MenuEntry::header("Workspace"),
                    MenuEntry::action("panel.browser", "Browser"),
                    MenuEntry::action("panel.inspector", "Track Inspector"),
                    MenuEntry::action("panel.mixer", "Mixer"),
                    MenuEntry::action("panel.piano_roll", "Pop-Out Piano Roll"),
                ],
            ),
            MenuSpec::new(
                "Options",
                vec![
                    MenuEntry::header("Appearance"),
                    MenuEntry::action("options.style", "Style Editor..."),
                    MenuEntry::action("options.banner", "Select Banner..."),
                ],
            ),
        ]);

        ctx.top_bar.set_version_label("Tuneross Studio 0.1.0");
        self.add_browser_panel(ctx);
        self.add_inspector_panel(ctx);
        self.add_mixer_panel(ctx);
        self.sync_document_tab(ctx);
    }

    fn update(&mut self, ctx: &mut RossContext<'_>) {
        // 1. Compute strict canvas input isolation (false whenever any floating/docked panel is under pointer!)
        let screen = ctx.ctx.content_rect();
        let (_, body_rect) = split_frame(screen);
        let pointer = ctx.ctx.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()));
        let over_canvas = match pointer {
            Some(p) => body_rect.contains(p) && ctx.dock.surface_at(p, body_rect).is_none(),
            None => false,
        };
        {
            let mut st = self.state.borrow_mut();
            st.pointer_over_canvas = over_canvas;
            // Cancel orphaned drag if primary button was released outside Playlist
            if st.active_drag.is_some() && !ctx.ctx.input(|i| i.pointer.primary_down() || i.pointer.primary_released()) {
                st.active_drag = None;
            }
        }

        // Poll any active background export job & keep UI repainting for smooth progress bar
        if self.state.borrow_mut().poll_export_job() {
            ctx.ctx.request_repaint();
        }

        // Global Ctrl+Shift+E shortcut opens Export Audio dialog
        if !ctx.ctx.egui_wants_keyboard_input()
            && ctx.ctx.input(|i| {
                (i.modifiers.ctrl || i.modifiers.command)
                    && i.modifiers.shift
                    && i.key_pressed(Key::E)
            })
        {
            self.state.borrow_mut().export_dialog_open = true;
        }

        // 2. Sync floating Piano Roll, Add FX Picker & Export Audio dialogs
        let (wants_popout, wants_fx_picker, wants_export_dialog) = {
            let st = self.state.borrow();
            (st.piano_roll_popped_out, st.fx_picker_open, st.export_dialog_open)
        };
        if wants_popout && ctx.dock.placement(PanelId::new(PANEL_PIANO_ROLL_FLOAT)).is_none() {
            self.open_floating_piano_roll(ctx);
        }
        let fx_id = PanelId::new(PANEL_FX_PICKER);
        if wants_fx_picker && ctx.dock.placement(fx_id).is_none() {
            self.open_fx_picker(ctx);
        } else if !wants_fx_picker && ctx.dock.placement(fx_id).is_some() {
            let _ = ctx.dock.remove_spec(fx_id);
        }
        let exp_id = PanelId::new(PANEL_EXPORT_DIALOG);
        if wants_export_dialog && ctx.dock.placement(exp_id).is_none() {
            self.open_export_dialog(ctx);
        } else if !wants_export_dialog && ctx.dock.placement(exp_id).is_some() {
            let _ = ctx.dock.remove_spec(exp_id);
        }

        // 3. Render floating drag-and-drop ghost badge near cursor
        if let (Some(payload), Some(pos)) = (self.state.borrow().active_drag.clone(), pointer) {
            let text = match payload {
                DragPayload::BrowserPreset { name, .. } => format!("{} {name}", icons::PLUS),
                DragPayload::BrowserAudio { name, .. } => format!("{} {name}", icons::PLUS),
                DragPayload::TrackReorder(_) => "Reorder Track".to_owned(),
            };
            let accent = ctx.theme.colors.selection_stroke32();
            let fg = ctx.ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::new("drag_ghost"),
            ));
            let badge = Rect::from_min_size(pos + vec2(12.0, 12.0), vec2(150.0, 22.0));
            fg.rect_filled(badge, CornerRadius::same(3), ctx.theme.colors.panel_header_bg32());
            fg.rect_stroke(badge, CornerRadius::same(3), Stroke::new(1.5, accent), StrokeKind::Inside);
            fg.text(
                badge.center(),
                Align2::CENTER_CENTER,
                text,
                FontId::proportional(11.0),
                Color32::WHITE,
            );
        }

        // 4. Strictly workspace-scoped DAW keyboard shortcuts
        if !ctx.ctx.egui_wants_keyboard_input() {
            let (
                space,
                undo_k,
                redo_k,
                auto_k,
                tab_k,
                esc_k,
                save_k,
                del_k,
                dup_u,
                dup_l,
                sel_all,
                link_k,
                uniq_k,
                k1,
                k2,
                k3,
            ) = ctx.ctx.input(|i| {
                let ctrl = i.modifiers.ctrl || i.modifiers.command;
                (
                    i.key_pressed(Key::Space),
                    ctrl && !i.modifiers.shift && i.key_pressed(Key::Z),
                    ctrl && (i.key_pressed(Key::Y) || (i.modifiers.shift && i.key_pressed(Key::Z))),
                    !ctrl && i.key_pressed(Key::A),
                    !ctrl && i.key_pressed(Key::Tab),
                    i.key_pressed(Key::Escape),
                    ctrl && i.key_pressed(Key::S),
                    i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                    ctrl && !i.modifiers.shift && i.key_pressed(Key::D),
                    ctrl && i.modifiers.shift && i.key_pressed(Key::D),
                    ctrl && i.key_pressed(Key::A),
                    ctrl && i.key_pressed(Key::L),
                    ctrl && i.key_pressed(Key::U),
                    !ctrl && i.key_pressed(Key::Num1),
                    !ctrl && i.key_pressed(Key::Num2),
                    !ctrl && i.key_pressed(Key::Num3),
                )
            });

            let mut st = self.state.borrow_mut();
            // View switching (1 / 2 / 3)
            if k1 {
                st.central_view = CentralView::Playlist;
            } else if k2 {
                st.central_view = CentralView::PianoRoll;
            } else if k3 {
                st.central_view = CentralView::StepSequencer;
            }

            // Global file/history commands
            if undo_k {
                st.undo();
            }
            if redo_k {
                st.redo();
            }

            // Active workspace rule: ALL editing & playback shortcuts apply STRICTLY to the active workspace!
            match st.central_view {
                CentralView::Playlist => {
                    if space {
                        st.toggle_song_play();
                    }
                    if auto_k {
                        st.automation_edit_mode = !st.automation_edit_mode;
                    }
                    if del_k && !st.delete_selected_automation_point() {
                        st.delete_selected_clips();
                    }
                    if dup_u {
                        st.duplicate_selected_clips(false);
                    }
                    if dup_l {
                        st.duplicate_selected_clips(true);
                    }
                    if link_k {
                        st.link_selected_clips();
                    }
                    if uniq_k {
                        st.unlink_selected_clips();
                    }
                }
                CentralView::PianoRoll => {
                    if space {
                        st.toggle_pattern_play();
                    }
                    if del_k {
                        st.delete_selected_notes();
                    }
                    if dup_u {
                        st.duplicate_selected_notes();
                    }
                    if sel_all {
                        st.select_all_notes();
                    }
                    if link_k {
                        st.link_selected_notes();
                    }
                    if uniq_k {
                        st.unlink_selected_notes();
                    }
                }
                CentralView::StepSequencer => {
                    if space {
                        st.toggle_pattern_play();
                    }
                }
            }
            if esc_k {
                match st.central_view {
                    CentralView::Playlist => {
                        st.selected_clips.clear();
                        st.selected_clip = None;
                        st.selected_auto_point = None;
                    }
                    CentralView::PianoRoll => {
                        if !st.selected_notes.is_empty() {
                            st.selected_notes.clear();
                        } else {
                            st.central_view = CentralView::Playlist;
                        }
                    }
                    CentralView::StepSequencer => {
                        st.central_view = CentralView::Playlist;
                    }
                }
            } else if tab_k {
                st.central_view = match st.central_view {
                    CentralView::Playlist => CentralView::PianoRoll,
                    CentralView::PianoRoll | CentralView::StepSequencer => CentralView::Playlist,
                };
            }
            if save_k {
                if let Some(p) = st.project_path.clone() {
                    st.save_project_to(p);
                } else if let Some(p) = rfd::FileDialog::new()
                    .set_file_name("soundtrack.tuneross")
                    .add_filter("Tuneross Project", &["tuneross"])
                    .save_file()
                {
                    st.save_project_to(p);
                }
            }
        }

        self.sync_document_tab(ctx);
    }

    fn top_bar_middle_left(&mut self, ui: &mut egui::Ui, chrome: &PanelChrome<'_>) {
        let mut st = self.state.borrow_mut();
        let playing = st.telemetry.is_playing();
        let well_frame = egui::Frame::new()
            .fill(chrome.colors.list_bg32())
            .stroke(egui::Stroke::new(1.0, chrome.colors.panel_border32()))
            .inner_margin(egui::Margin::symmetric(6, 3));

        // 1. Transport cluster
        well_frame.show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let play_icon = if playing { icons::PAUSE } else { icons::PLAY };
            if chrome
                .button(ui, play_icon, ButtonStyle::toggled(playing))
                .on_hover_text("Play / Pause Song (Space)")
                .clicked()
            {
                st.toggle_song_play();
            }
            if chrome
                .button(ui, icons::PREV, ButtonStyle::plain())
                .on_hover_text("Stop & Rewind")
                .clicked()
            {
                st.stop_playback();
            }
            let looping = st.project.loop_region.enabled;
            if chrome
                .button(ui, icons::LOOP, ButtonStyle::toggled(looping))
                .on_hover_text("Toggle Loop")
                .clicked()
            {
                let mut reg = st.project.loop_region;
                reg.enabled = !reg.enabled;
                let _ = st.dispatch(Command::SetLoopRegion(reg));
                st.send_audio(AudioCommand::SetLoop(reg.enabled));
            }
        });

        ui.add_space(4.0);

        // 2. LCD Tempo & Bar:Beat readout
        well_frame.show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(
                egui::RichText::new("BPM")
                    .size(10.0)
                    .color(chrome.colors.text_muted32()),
            );
            let mut bpm = st.project.bpm as f32;
            if ui
                .add(
                    egui::DragValue::new(&mut bpm)
                        .range(40.0..=260.0)
                        .speed(0.5)
                        .fixed_decimals(1),
                )
                .changed()
            {
                let _ = st.dispatch(Command::SetBpm(bpm as f64));
            }
            ui.label(
                egui::RichText::new("|")
                    .size(11.0)
                    .color(chrome.colors.panel_border32()),
            );
            let (bar, beat, _) =
                tick_to_bar_beat_tick(st.telemetry.playhead(), st.project.time_signature);
            ui.label(
                egui::RichText::new(format!("{bar:03}:{beat}"))
                    .monospace()
                    .strong()
                    .size(12.0)
                    .color(chrome.colors.text_primary32()),
            );
        });

        ui.add_space(4.0);

        // 3. Automation mode toggle
        well_frame.show(ui, |ui| {
            if chrome
                .button(
                    ui,
                    &format!("{} Auto", icons::PENCIL),
                    ButtonStyle::toggled(st.automation_edit_mode),
                )
                .on_hover_text("Automation Edit Mode (A) — press & drag directly on tracks")
                .clicked()
            {
                st.automation_edit_mode = !st.automation_edit_mode;
            }
        });

        ui.add_space(8.0);

        // 4. Subtle status or export progress
        if let Some(job) = &st.export_job {
            let frac = job.progress_fraction();
            let stage = job.stage_text();
            ui.add(
                egui::ProgressBar::new(frac)
                    .desired_width(170.0)
                    .fill(chrome.colors.selection_stroke32())
                    .text(format!("{stage} {:3.0}%", frac * 100.0))
                    .animate(true),
            );
        } else {
            let status_color = if st.status_is_error {
                egui::Color32::from_rgb(220, 95, 95)
            } else {
                chrome.colors.text_muted32()
            };
            ui.label(egui::RichText::new(&st.status_message).size(11.0).color(status_color));
        }
    }

    fn central_viewport(&mut self, ui: &mut egui::Ui, rect: Rect, colors: &ThemeColors) {
        let mut st = self.state.borrow_mut();

        let strip_h = 28.0;
        let strip_rect = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + strip_h));
        let body_rect = Rect::from_min_max(pos2(rect.left(), strip_rect.bottom()), rect.max);

        let painter = ui.painter_at(strip_rect);
        painter.rect_filled(strip_rect, 0.0, colors.panel_header_bg32());
        painter.hline(
            strip_rect.x_range(),
            strip_rect.bottom(),
            egui::Stroke::new(1.0, colors.panel_border32()),
        );

        // Clean flat underlined studio tabs (Pyxross-style restraint, no loud 4-sided boxes)
        let mut cursor_x = strip_rect.left() + 8.0;
        let views = [
            (CentralView::Playlist, "Playlist", "Playlist view (1)"),
            (CentralView::PianoRoll, "Piano Roll", "Piano Roll editor (2)"),
            (CentralView::StepSequencer, "Steps", "Step Sequencer (3)"),
        ];
        for (view_kind, label, tip) in views {
            let active = st.central_view == view_kind;
            let galley = painter.layout_no_wrap(
                label.to_owned(),
                egui::FontId::proportional(11.5),
                colors.text_primary32(),
            );
            let tab_w = galley.size().x + 22.0;
            let tab_rect = Rect::from_min_max(
                pos2(cursor_x, strip_rect.top()),
                pos2(cursor_x + tab_w, strip_rect.bottom()),
            );
            cursor_x += tab_w + 2.0;

            let resp = ui
                .interact(tab_rect, egui::Id::new(("central_view_tab", label)), egui::Sense::click())
                .on_hover_text(tip);
            if active {
                painter.rect_filled(tab_rect, 0.0, colors.panel_bg32());
                painter.rect_filled(
                    Rect::from_min_max(
                        pos2(tab_rect.left(), tab_rect.bottom() - 2.0),
                        tab_rect.max,
                    ),
                    0.0,
                    colors.selection_stroke32(),
                );
            } else if resp.hovered() {
                painter.rect_filled(tab_rect, 0.0, colors.panel_bg32().linear_multiply(0.85));
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            painter.text(
                tab_rect.center(),
                egui::Align2::CENTER_CENTER,
                label,
                egui::FontId::proportional(11.5),
                if active || resp.hovered() {
                    colors.text_primary32()
                } else {
                    colors.text_muted32()
                },
            );
            if resp.clicked() {
                st.central_view = view_kind;
            }
        }

        // Subtle right-aligned concise hint
        let hint = match st.central_view {
            CentralView::Playlist => "Shift+Drag Select  •  Ctrl+Wheel Zoom  •  Mid-Drag Pan",
            CentralView::PianoRoll => "Click Add  •  Right-Click Delete  •  Ctrl+Wheel Zoom",
            CentralView::StepSequencer => "Click Toggle Step  •  Space Pattern Play",
        };
        if strip_rect.right() - cursor_x > 180.0 {
            painter.text(
                pos2(strip_rect.right() - 10.0, strip_rect.center().y),
                egui::Align2::RIGHT_CENTER,
                hint,
                egui::FontId::proportional(10.0),
                colors.text_muted32().linear_multiply(0.8),
            );
        }

        let allow = st.pointer_over_canvas;
        match st.central_view {
            CentralView::Playlist => show_playlist(ui, body_rect, colors, &mut st),
            CentralView::PianoRoll => show_piano_roll(ui, body_rect, colors, &mut st, true, allow),
            CentralView::StepSequencer => show_step_sequencer(ui, body_rect, colors, &mut st),
        }
    }

    fn on_top_bar_event(&mut self, event: TopBarEvent, ctx: &mut RossContext<'_>) {
        match event {
            TopBarEvent::MenuAction(action) => match action.as_str() {
                "file.new" => {
                    let mut st = self.state.borrow_mut();
                    st.stop_playback();
                    st.project_path = None;
                    st.container = None;
                    st.seed_starter_project();
                    st.set_status("Created new project", false);
                }
                "file.open" => {
                    if let Some(p) = rfd::FileDialog::new()
                        .add_filter("Tuneross Project", &["tuneross"])
                        .pick_file()
                    {
                        self.state.borrow_mut().open_project_from(p);
                    }
                }
                "file.save" => {
                    let mut st = self.state.borrow_mut();
                    if let Some(p) = st.project_path.clone() {
                        st.save_project_to(p);
                    } else if let Some(p) = rfd::FileDialog::new()
                        .set_file_name("soundtrack.tuneross")
                        .add_filter("Tuneross Project", &["tuneross"])
                        .save_file()
                    {
                        st.save_project_to(p);
                    }
                }
                "file.save_as" => {
                    if let Some(p) = rfd::FileDialog::new()
                        .set_file_name("soundtrack.tuneross")
                        .add_filter("Tuneross Project", &["tuneross"])
                        .save_file()
                    {
                        self.state.borrow_mut().save_project_to(p);
                    }
                }
                "file.export_pruned" => {
                    if let Some(dest) = rfd::FileDialog::new()
                        .set_file_name("soundtrack_pruned.tuneross")
                        .add_filter("Tuneross Project", &["tuneross"])
                        .save_file()
                    {
                        let mut st = self.state.borrow_mut();
                        let proj = st.project.clone();
                        match st
                            .ensure_container()
                            .and_then(|c| c.export_pruned_copy(&proj, &dest).map_err(|e| e.to_string()))
                        {
                            Ok(_) => st.set_status(format!("Exported pruned project: {}", dest.display()), false),
                            Err(e) => st.set_status(format!("Prune export failed: {e}"), true),
                        }
                    }
                }
                "edit.undo" => self.state.borrow_mut().undo(),
                "edit.redo" => self.state.borrow_mut().redo(),
                "edit.theory_check" => {
                    let mut st = self.state.borrow_mut();
                    let r = theory_check(&st.project);
                    st.set_status(
                        format!(
                            "Theory: {} notes, {} out-of-scale, {} low clashes",
                            r.total_notes_checked,
                            r.out_of_scale.len(),
                            r.low_register_clashes
                        ),
                        !r.out_of_scale.is_empty(),
                    );
                }
                "edit.analyze" => {
                    let mut st = self.state.borrow_mut();
                    let snap = st.snapshot();
                    let sr = st.sample_rate;
                    match analyze_project(snap, sr) {
                        Ok(r) => st.set_status(
                            format!(
                                "DSP: {:.1} LUFS | Peak {:.1} dB | Clips: {}",
                                r.integrated_lufs, r.true_peak_db, r.clipped_samples
                            ),
                            r.clipped_samples > 0,
                        ),
                        Err(e) => st.set_status(format!("Analysis failed: {e}"), true),
                    }
                }
                "track.add_inst" => {
                    let mut st = self.state.borrow_mut();
                    let n = st.project.tracks.len() + 1;
                    if let Ok(out) = st.dispatch(Command::AddInstrumentTrack {
                        name: format!("Instrument {n}"),
                        config: Default::default(),
                    }) {
                        st.selected_track = out.created_track;
                    }
                }
                "track.add_audio" => {
                    let mut st = self.state.borrow_mut();
                    let n = st.project.tracks.len() + 1;
                    if let Ok(out) = st.dispatch(Command::AddAudioTrack {
                        name: format!("Audio {n}"),
                    }) {
                        st.selected_track = out.created_track;
                    }
                }
                "track.import_sf2" => {
                    if let Some(p) = rfd::FileDialog::new()
                        .add_filter("SoundFont", &["sf2"])
                        .pick_file()
                    {
                        self.state.borrow_mut().import_soundfont_file(p);
                    }
                }
                "track.import_audio" => {
                    if let Some(p) = rfd::FileDialog::new()
                        .add_filter("Audio", &["wav", "ogg", "mp3", "flac"])
                        .pick_file()
                    {
                        self.state.borrow_mut().import_audio_clip_file(p);
                    }
                }
                "export.dialog" => {
                    self.state.borrow_mut().export_dialog_open = true;
                    self.open_export_dialog(ctx);
                }
                "export.wav" | "export.mp3" | "export.ogg" | "export.opus" | "export.loop_wav" => {
                    let (fmt, seamless) = match action.as_str() {
                        "export.mp3" => (ExportFormat::Mp3, false),
                        "export.ogg" => (ExportFormat::OggVorbis, false),
                        "export.opus" => (ExportFormat::Opus, false),
                        "export.loop_wav" => (ExportFormat::Wav, true),
                        _ => (ExportFormat::Wav, false),
                    };
                    let ext = fmt.extension();
                    let default_name = if seamless {
                        format!("loop.{ext}")
                    } else {
                        format!("mix.{ext}")
                    };
                    if let Some(mut p) = rfd::FileDialog::new()
                        .set_file_name(&default_name)
                        .add_filter(fmt.description(), &[ext])
                        .save_file()
                    {
                        if p.extension().is_none() {
                            p.set_extension(ext);
                        }
                        let mut st = self.state.borrow_mut();
                        let opts = ExportOptions {
                            format: fmt,
                            sample_rate: st.sample_rate,
                            seamless_loop: seamless,
                            ..st.export_opts
                        };
                        st.start_export_audio(p, opts);
                    }
                }
                "export.stems" => {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        let mut st = self.state.borrow_mut();
                        let opts = ExportOptions {
                            sample_rate: st.sample_rate,
                            seamless_loop: false,
                            ..st.export_opts
                        };
                        st.start_export_stems(dir, opts);
                    }
                }
                "export.midi" => {
                    if let Some(p) = rfd::FileDialog::new()
                        .set_file_name("song.mid")
                        .add_filter("MIDI", &["mid"])
                        .save_file()
                    {
                        let mut st = self.state.borrow_mut();
                        let proj = st.project.clone();
                        match export_midi(&p, &proj) {
                            Ok(()) => st.set_status(format!("Exported MIDI: {}", p.display()), false),
                            Err(e) => st.set_status(format!("MIDI export failed: {e}"), true),
                        }
                    }
                }
                "panel.browser" => self.add_browser_panel(ctx),
                "panel.inspector" => self.add_inspector_panel(ctx),
                "panel.mixer" => self.add_mixer_panel(ctx),
                "panel.piano_roll" => {
                    self.state.borrow_mut().piano_roll_popped_out = true;
                    self.open_floating_piano_roll(ctx);
                }
                "options.style" => ctx.open_style_panel(),
                "options.banner" => ctx.open_banner_picker(),
                _ => {}
            },
            TopBarEvent::OpenBannerPicker => ctx.open_banner_picker(),
            TopBarEvent::NewDocument => {
                let mut st = self.state.borrow_mut();
                st.stop_playback();
                st.seed_starter_project();
            }
            TopBarEvent::SelectDocument(_) | TopBarEvent::CloseDocument(_) => {}
        }
    }

    fn on_dock_action(&mut self, action: DockAction, ctx: &mut RossContext<'_>) {
        if let DockAction::ClosePanel(id) = action {
            if id.raw() == PANEL_PIANO_ROLL_FLOAT {
                self.state.borrow_mut().piano_roll_popped_out = false;
            } else if id.raw() == PANEL_FX_PICKER {
                self.state.borrow_mut().fx_picker_open = false;
            } else if id.raw() == PANEL_EXPORT_DIALOG {
                self.state.borrow_mut().export_dialog_open = false;
            }
            let _ = ctx.dock.remove_spec(id);
        }
    }
}

fn main() {
    let config = AppConfig {
        app_id: "tuneross".to_owned(),
        window_title: "Tuneross — SoundFont DAW".to_owned(),
        initial_size: [1440.0, 900.0],
        min_size: [1024.0, 640.0],
        default_banner: Some("Crimson night.png".to_owned()),
    };
    rossframework::run(config, TunerossApp::new());
}
