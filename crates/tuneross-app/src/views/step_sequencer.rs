//! FL-style 16/32-step grid editing the exact same unified `Pattern` / `Note` data.

use crate::state::AppState;
use rossframework::egui::{
    self, pos2, vec2, Align2, CornerRadius, FontId, Id, Rect, Sense, Stroke, StrokeKind,
};
use rossframework::ThemeColors;
use tuneross_core::{midi_note_name, Command, PPQ};

const STEP_ROWS: &[(&str, u8)] = &[
    ("Hi-Hat (F#2)", 42),
    ("Clap (D#2)", 39),
    ("Snare (D2)", 38),
    ("Kick (C2)", 36),
    ("Bass C3", 48),
    ("Bass A2", 45),
    ("Bass F2", 41),
    ("Lead A4", 69),
];

pub fn show_step_sequencer(
    ui: &mut egui::Ui,
    rect: Rect,
    colors: &ThemeColors,
    state: &mut AppState,
) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, colors.clear_color32());

    let Some(pat_id) = state.active_pattern else {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Select or double-click a pattern clip to edit steps",
            FontId::proportional(13.0),
            colors.text_muted32(),
        );
        return;
    };
    let Some(pat) = state.project.pattern(pat_id).cloned() else {
        return;
    };

    let step_ticks = PPQ / 4; // 1/16th notes
    let num_steps = (pat.length_ticks / step_ticks).clamp(16, 32) as usize;
    let scope = state.edit_scope;
    let mut pending = Vec::new();

    let pad = 16.0;
    let label_w = 120.0;
    let avail_w = (rect.width() - pad * 2.0 - label_w).max(200.0);
    let cell_w = ((avail_w / num_steps as f32) - 3.0).clamp(16.0, 38.0);
    let cell_h = 28.0;

    for (r_idx, &(label, pitch)) in STEP_ROWS.iter().enumerate() {
        let y = rect.top() + pad + r_idx as f32 * (cell_h + 6.0);
        if y + cell_h > rect.bottom() {
            break;
        }
        painter.text(
            pos2(rect.left() + pad, y + cell_h * 0.5),
            Align2::LEFT_CENTER,
            format!("{label} ({})", midi_note_name(pitch)),
            FontId::monospace(11.0),
            colors.text_primary32(),
        );

        for s in 0..num_steps {
            let x = rect.left() + pad + label_w + s as f32 * (cell_w + 3.0);
            let cell_rect = Rect::from_min_size(pos2(x, y), vec2(cell_w, cell_h));
            let active = pat.note_at_step(s as u64, step_ticks, pitch).is_some();
            let beat_group = (s / 4) % 2 == 0;
            let fill = if active {
                colors.selection_stroke32()
            } else if beat_group {
                colors.panel_bg32().linear_multiply(1.3)
            } else {
                colors.list_stripe_bg32()
            };
            painter.rect_filled(cell_rect, CornerRadius::same(3), fill);
            painter.rect_stroke(
                cell_rect,
                CornerRadius::same(3),
                Stroke::new(1.0, colors.panel_border32()),
                StrokeKind::Inside,
            );
            let resp = ui.interact(
                cell_rect,
                Id::new(("step_cell", pat_id.raw(), pitch, s)),
                Sense::click(),
            );
            if resp.clicked() {
                if !active {
                    state.audition_note(pitch, 105);
                }
                pending.push(Command::ToggleStep {
                    pattern_id: pat_id,
                    step_index: s as u64,
                    step_ticks,
                    pitch,
                    velocity: 105,
                    scope,
                });
            }
        }
    }

    for cmd in pending {
        let _ = state.dispatch(cmd);
    }
}
