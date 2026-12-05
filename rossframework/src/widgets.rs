//! Shared flat-dark UI widgets styled to match the Rossframework chrome.

use egui::vec2;

/// Compact horizontal slider: dark recessed track, accent fill from origin
/// (or center when `bipolar` is true), and a crisp 8x14px thumb.
pub fn pro_slider(
    ui: &mut egui::Ui,
    id_salt: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    bipolar: bool,
) -> egui::Response {
    let min = *range.start();
    let max = *range.end();
    let span = (max - min).max(f32::EPSILON);
    let width = ui.available_width().max(40.0);
    let height = 18.0;
    let (rect, mut response) =
        ui.allocate_exact_size(vec2(width, height), egui::Sense::click_and_drag());

    let track_inset = 5.0;
    let track_left = rect.left() + track_inset;
    let track_right = (rect.right() - track_inset).max(track_left + 1.0);
    let track_w = track_right - track_left;

    if response.dragged() || response.clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            let t = ((pos.x - track_left) / track_w).clamp(0.0, 1.0);
            let new_val = (min + t * span).clamp(min, max);
            if (new_val - *value).abs() > f32::EPSILON {
                *value = new_val;
                response.mark_changed();
            }
        }
    }

    let t = ((*value - min) / span).clamp(0.0, 1.0);
    let handle_x = track_left + t * track_w;
    let track_rect = egui::Rect::from_center_size(
        egui::pos2(rect.center().x, rect.center().y),
        vec2(track_w, 4.0),
    );

    let visuals = ui.visuals();
    let painter = ui.painter();
    painter.rect_filled(track_rect, 1.0, visuals.extreme_bg_color);
    painter.rect_stroke(
        track_rect,
        1.0,
        visuals.widgets.noninteractive.bg_stroke,
        egui::StrokeKind::Inside,
    );

    let fill_color = visuals.selection.stroke.color;
    let fill_rect = if bipolar {
        let zero_t = ((0.0 - min) / span).clamp(0.0, 1.0);
        let zero_x = track_left + zero_t * track_w;
        egui::Rect::from_min_max(
            egui::pos2(zero_x.min(handle_x), track_rect.top()),
            egui::pos2(zero_x.max(handle_x), track_rect.bottom()),
        )
    } else {
        egui::Rect::from_min_max(
            track_rect.min,
            egui::pos2(handle_x, track_rect.bottom()),
        )
    };
    if fill_rect.width() > 0.5 {
        painter.rect_filled(fill_rect, 1.0, fill_color);
    }

    let handle_rect = egui::Rect::from_center_size(
        egui::pos2(handle_x, rect.center().y),
        vec2(7.0, 13.0),
    );
    let active = response.hovered() || response.dragged();
    let handle_fill = if active {
        visuals.widgets.hovered.bg_fill
    } else {
        visuals.panel_fill.linear_multiply(1.35)
    };
    let handle_stroke = if active {
        visuals.selection.stroke
    } else {
        visuals.widgets.noninteractive.bg_stroke
    };
    painter.rect_filled(handle_rect, 1.0, handle_fill);
    painter.rect_stroke(handle_rect, 1.0, handle_stroke, egui::StrokeKind::Inside);

    let _ = id_salt;
    response
}
