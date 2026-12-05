//! Fixed three-slice top bar across the top of the frame.
//!
//! Slices (top -> bottom), totalling `TOP_BAR_HEIGHT`:
//! 1. **Menu bar** (21pt): application-defined dropdown menus.
//! 2. **Middle bar** (56.7pt): customizable left-side action strip + right-aligned
//!    pixel-crisp banner (clicking opens the Banner Picker).
//! 3. **Document tab bar** (25.2pt): open document/project tabs with dirty marker,
//!    close button, and a `+` new-document button.

use egui::{pos2, vec2, Align2, FontId, Id, Rect, Sense, Stroke, StrokeKind};

use crate::theme::ThemeColors;

/// Total fixed top-bar height, in points (`21.0 + 56.7 + 25.2 = 102.9`).
pub const TOP_BAR_HEIGHT: f32 = 102.9;

const MENU_SLICE_HEIGHT: f32 = 21.0;
const MIDDLE_SLICE_HEIGHT: f32 = 56.7;
const TABS_SLICE_HEIGHT: f32 = 25.2;

const SLICE_INSET: f32 = 4.0;
const TAB_WIDTH: f32 = 148.0;
const TAB_GAP: f32 = 4.0;
const TAB_CLOSE_SIZE: f32 = 16.0;
const MENU_TITLE_WIDTH: f32 = 72.0;
const MENU_HEADER_HEIGHT: f32 = 18.0;
const MENU_ITEM_HEIGHT: f32 = 22.0;
const MENU_DROPDOWN_PAD: f32 = 6.0;
const MENU_DROPDOWN_WIDTH: f32 = 268.0;

/// Returns the three slice heights `(menu, middle, tabs)` from top to bottom.
pub fn slice_heights() -> (f32, f32, f32) {
    (MENU_SLICE_HEIGHT, MIDDLE_SLICE_HEIGHT, TABS_SLICE_HEIGHT)
}

/// Splits the full frame rect into `(top_bar_rect, body_rect)`.
pub fn split_frame(frame: Rect) -> (Rect, Rect) {
    let split_y = (frame.top() + TOP_BAR_HEIGHT).min(frame.bottom());
    let top = Rect::from_min_max(frame.min, pos2(frame.right(), split_y));
    let body = Rect::from_min_max(pos2(frame.left(), split_y), frame.max);
    (top, body)
}

/// One entry inside a top-bar dropdown menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuEntry {
    Header(String),
    Action {
        id: String,
        label: String,
        shortcut: Option<String>,
        enabled: bool,
    },
    Separator,
}

impl MenuEntry {
    pub fn header(title: impl Into<String>) -> Self {
        Self::Header(title.into())
    }

    pub fn action(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self::Action {
            id: id.into(),
            label: label.into(),
            shortcut: None,
            enabled: true,
        }
    }

    pub fn action_with_shortcut(
        id: impl Into<String>,
        label: impl Into<String>,
        shortcut: impl Into<String>,
    ) -> Self {
        Self::Action {
            id: id.into(),
            label: label.into(),
            shortcut: Some(shortcut.into()),
            enabled: true,
        }
    }

    pub fn disabled(mut self) -> Self {
        if let Self::Action { enabled, .. } = &mut self {
            *enabled = false;
        }
        self
    }
}

/// One top-level dropdown menu in the menu bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuSpec {
    pub title: String,
    pub items: Vec<MenuEntry>,
}

impl MenuSpec {
    pub fn new(title: impl Into<String>, items: Vec<MenuEntry>) -> Self {
        Self {
            title: title.into(),
            items,
        }
    }
}

/// One document / project tab shown in the bottom slice of the top bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentTab {
    pub id: u64,
    pub title: String,
    pub dirty: bool,
    pub active: bool,
}

/// Events emitted by TopBarHost during painting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TopBarEvent {
    MenuAction(String),
    NewDocument,
    SelectDocument(u64),
    CloseDocument(u64),
    OpenBannerPicker,
}

#[derive(Clone, Copy, Debug)]
struct TopBarLayout {
    full: Rect,
    menu_rect: Rect,
    middle_rect: Rect,
    tabs_rect: Rect,
}

impl TopBarLayout {
    fn compute(top_bar: Rect) -> Self {
        let menu_bottom = top_bar.top() + MENU_SLICE_HEIGHT;
        let middle_bottom = menu_bottom + MIDDLE_SLICE_HEIGHT;
        Self {
            full: top_bar,
            menu_rect: Rect::from_min_max(top_bar.min, pos2(top_bar.right(), menu_bottom)),
            middle_rect: Rect::from_min_max(
                pos2(top_bar.left(), menu_bottom),
                pos2(top_bar.right(), middle_bottom),
            ),
            tabs_rect: Rect::from_min_max(pos2(top_bar.left(), middle_bottom), top_bar.max),
        }
    }
}

/// Stateful host for the 3-slice top bar.
#[derive(Default)]
pub struct TopBarHost {
    menus: Vec<MenuSpec>,
    tabs: Vec<DocumentTab>,
    events: Vec<TopBarEvent>,
    open_menu: Option<usize>,
    banner: Option<(egui::TextureId, [u32; 2])>,
    version_label: Option<String>,
}

impl TopBarHost {
    pub fn new() -> Self { Self::default() }

    pub fn set_menus(&mut self, menus: Vec<MenuSpec>) {
        self.menus = menus;
        if let Some(idx) = self.open_menu {
            if idx >= self.menus.len() { self.open_menu = None; }
        }
    }

    pub fn set_tabs(&mut self, tabs: Vec<DocumentTab>) { self.tabs = tabs; }
    pub fn set_banner(&mut self, banner: Option<(egui::TextureId, [u32; 2])>) { self.banner = banner; }
    pub fn set_version_label(&mut self, label: impl Into<String>) { self.version_label = Some(label.into()); }
    pub fn take_events(&mut self) -> Vec<TopBarEvent> { std::mem::take(&mut self.events) }

    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        top_bar_rect: Rect,
        colors: &ThemeColors,
        paint_middle_left: impl FnOnce(&mut egui::Ui),
    ) {
        let layout = TopBarLayout::compute(top_bar_rect);
        let painter = ui.painter().clone();

        painter.rect_filled(layout.menu_rect, 0.0, colors.panel_header_bg32());
        painter.rect_filled(layout.middle_rect, 0.0, colors.panel_bg32());
        painter.rect_filled(layout.tabs_rect, 0.0, colors.list_bg32());

        let menu_rects = self.paint_menu_headers(ui, &layout, colors);
        let banner_rect = self.paint_banner(ui, &layout, colors);

        let border = Stroke::new(1.0, colors.panel_border32());
        painter.hline(layout.full.x_range(), layout.menu_rect.bottom(), border);
        painter.hline(layout.full.x_range(), layout.middle_rect.bottom(), border);
        painter.hline(layout.full.x_range(), layout.tabs_rect.bottom(), border);
        let left_max_x = banner_rect
            .map(|r| r.left() - 8.0)
            .unwrap_or(layout.middle_rect.right() - SLICE_INSET);
        let left_slot = Rect::from_min_max(
            pos2(layout.middle_rect.left() + 8.0, layout.middle_rect.top() + 4.0),
            pos2(left_max_x.max(layout.middle_rect.left() + 8.0), layout.middle_rect.bottom() - 4.0),
        );
        if left_slot.width() > 16.0 {
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(left_slot)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            child.set_clip_rect(left_slot);
            paint_middle_left(&mut child);
        }

        self.paint_tabs(ui, &layout, colors);
        self.paint_dropdown(ui, &layout, &menu_rects, colors);
    }

    fn paint_menu_headers(&mut self, ui: &mut egui::Ui, layout: &TopBarLayout, colors: &ThemeColors) -> Vec<Rect> {
        let painter = ui.painter().clone();
        let text_color = colors.text_primary32();
        let mut cursor_x = layout.menu_rect.left() + SLICE_INSET;
        let mut rects = Vec::with_capacity(self.menus.len());

        for idx in 0..self.menus.len() {
            let title = self.menus[idx].title.clone();
            let rect = Rect::from_min_max(
                pos2(cursor_x, layout.menu_rect.top() + 1.0),
                pos2(cursor_x + MENU_TITLE_WIDTH, layout.menu_rect.bottom() - 1.0),
            );
            cursor_x += MENU_TITLE_WIDTH;
            rects.push(rect);

            let resp = ui.interact(rect, Id::new(("ross-menu-header", idx)), Sense::click());
            let is_open = self.open_menu == Some(idx);
            if is_open || resp.hovered() {
                painter.rect_filled(rect, 2.0, colors.selection_bg_fill32());
            }
            if resp.clicked() {
                self.open_menu = if is_open { None } else { Some(idx) };
            } else if resp.hovered() && self.open_menu.is_some() {
                self.open_menu = Some(idx);
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            painter.text(rect.center(), Align2::CENTER_CENTER, &title, FontId::proportional(13.0), text_color);
        }
        rects
    }

    fn paint_banner(&mut self, ui: &mut egui::Ui, layout: &TopBarLayout, colors: &ThemeColors) -> Option<Rect> {
        let middle_rect = layout.middle_rect;
        let menu_painter = ui.painter_at(layout.menu_rect);

        let rect = if let Some((tex_id, [bw, bh])) = self.banner {
            let target_h = middle_rect.height();
            let draw_w = target_h * (bw as f32 / bh.max(1) as f32);
            let banner_rect = Rect::from_min_max(
                pos2(middle_rect.right() - draw_w, middle_rect.top()),
                middle_rect.right_bottom(),
            );

            let fade_frac = 0.38_f32;
            let fade_x = banner_rect.left() + banner_rect.width() * fade_frac;
            let mut mesh = egui::Mesh::with_texture(tex_id);
            let transparent = egui::Color32::TRANSPARENT;
            let opaque = egui::Color32::WHITE;

            let push_v = |m: &mut egui::Mesh, pos: egui::Pos2, uv: egui::Pos2, color: egui::Color32| {
                m.vertices.push(egui::epaint::Vertex { pos, uv, color });
            };

            // Left fade strip: transparent -> opaque (0%..38%)
            let v0 = mesh.vertices.len() as u32;
            push_v(&mut mesh, banner_rect.left_top(), pos2(0.0, 0.0), transparent);
            push_v(&mut mesh, pos2(fade_x, banner_rect.top()), pos2(fade_frac, 0.0), opaque);
            push_v(&mut mesh, pos2(fade_x, banner_rect.bottom()), pos2(fade_frac, 1.0), opaque);
            push_v(&mut mesh, banner_rect.left_bottom(), pos2(0.0, 1.0), transparent);
            mesh.add_triangle(v0, v0 + 1, v0 + 2);
            mesh.add_triangle(v0, v0 + 2, v0 + 3);

            // Right opaque strip: opaque -> opaque (38%..100%)
            let v1 = mesh.vertices.len() as u32;
            push_v(&mut mesh, pos2(fade_x, banner_rect.top()), pos2(fade_frac, 0.0), opaque);
            push_v(&mut mesh, banner_rect.right_top(), pos2(1.0, 0.0), opaque);
            push_v(&mut mesh, banner_rect.right_bottom(), pos2(1.0, 1.0), opaque);
            push_v(&mut mesh, pos2(fade_x, banner_rect.bottom()), pos2(fade_frac, 1.0), opaque);
            mesh.add_triangle(v1, v1 + 1, v1 + 2);
            mesh.add_triangle(v1, v1 + 2, v1 + 3);

            ui.painter()
                .with_clip_rect(middle_rect)
                .add(egui::Shape::Mesh(mesh.into()));

            banner_rect.intersect(middle_rect)
        } else {
            let draw_w = 112.0_f32.min(middle_rect.width() * 0.45);
            let r = Rect::from_min_max(
                pos2(middle_rect.right() - draw_w, middle_rect.top()),
                middle_rect.right_bottom(),
            );
            ui.painter_at(middle_rect).text(
                r.center(),
                Align2::CENTER_CENTER,
                "Select Banner",
                FontId::proportional(11.0),
                colors.text_muted32(),
            );
            r
        };

        // Hidden button: no highlight overlay and no popup tooltip; Pyxross-style hint in top menu bar on hover.
        let resp = ui.interact(rect, Id::new("ross-top-bar-banner"), Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            menu_painter.text(
                pos2(layout.menu_rect.right() - 10.0, layout.menu_rect.center().y),
                Align2::RIGHT_CENTER,
                "Click to change banner",
                FontId::proportional(11.0),
                colors.text_muted32(),
            );
        }
        if resp.clicked() {
            self.events.push(TopBarEvent::OpenBannerPicker);
        }
        Some(rect)
    }

    fn paint_tabs(&mut self, ui: &mut egui::Ui, layout: &TopBarLayout, colors: &ThemeColors) {
        let painter = ui.painter().clone();
        let mut cursor_x = layout.tabs_rect.left() + SLICE_INSET;
        let top = layout.tabs_rect.top() + 3.0;
        let bottom = layout.tabs_rect.bottom();

        for tab in self.tabs.clone() {
            let rect = Rect::from_min_max(pos2(cursor_x, top), pos2(cursor_x + TAB_WIDTH, bottom));
            cursor_x += TAB_WIDTH + TAB_GAP;

            let close_rect = Rect::from_center_size(
                pos2(rect.right() - TAB_CLOSE_SIZE * 0.5 - 4.0, rect.center().y),
                vec2(TAB_CLOSE_SIZE, TAB_CLOSE_SIZE),
            );
            let close_resp = ui.interact(close_rect, Id::new(("ross-tab-close", tab.id)), Sense::click());
            let tab_resp = ui.interact(rect, Id::new(("ross-tab", tab.id)), Sense::click());

            let fill = if tab.active {
                colors.panel_header_bg32()
            } else if tab_resp.hovered() {
                colors.panel_bg32()
            } else {
                colors.list_stripe_bg32()
            };
            painter.rect_filled(rect, 0.0, fill);
            let side_stroke = Stroke::new(1.0, colors.panel_border32());
            painter.vline(rect.left(), rect.y_range(), side_stroke);
            painter.vline(rect.right(), rect.y_range(), side_stroke);
            if tab.active {
                painter.rect_filled(
                    Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + 2.0)),
                    0.0,
                    colors.selection_stroke_color32(),
                );
            } else {
                painter.hline(rect.x_range(), rect.top(), side_stroke);
            }

            let label = if tab.dirty { format!("{} *", tab.title) } else { tab.title.clone() };
            let text_color = if tab.active { colors.text_primary32() } else { colors.text_muted32() };
            painter.text(pos2(rect.left() + 8.0, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(11.5), text_color);

            if close_resp.hovered() {
                painter.rect_filled(close_rect, 2.0, colors.selection_bg_fill32());
            }
            painter.text(
                close_rect.center(),
                Align2::CENTER_CENTER,
                "×",
                FontId::proportional(12.0),
                if close_resp.hovered() { colors.text_primary32() } else { colors.text_muted32() },
            );

            if close_resp.clicked() {
                self.events.push(TopBarEvent::CloseDocument(tab.id));
            } else if tab_resp.clicked() && !tab.active {
                self.events.push(TopBarEvent::SelectDocument(tab.id));
            }
        }

        let add_rect = Rect::from_min_max(pos2(cursor_x, top), pos2(cursor_x + 24.0, bottom - 2.0));
        let add_resp = ui.interact(add_rect, Id::new("ross-tab-add"), Sense::click()).on_hover_text("New document");
        if add_resp.hovered() {
            painter.rect_filled(add_rect, 0.0, colors.selection_bg_fill32());
        }
        painter.text(
            add_rect.center(),
            Align2::CENTER_CENTER,
            "+",
            FontId::proportional(13.0),
            if add_resp.hovered() { colors.text_primary32() } else { colors.text_muted32() },
        );
        if add_resp.clicked() {
            self.events.push(TopBarEvent::NewDocument);
        }

        if let Some(version) = &self.version_label {
            painter.text(
                pos2(layout.tabs_rect.right() - 10.0, layout.tabs_rect.center().y),
                Align2::RIGHT_CENTER,
                version,
                FontId::proportional(10.5),
                colors.text_muted32(),
            );
        }
    }

    fn paint_dropdown(&mut self, ui: &mut egui::Ui, layout: &TopBarLayout, menu_rects: &[Rect], colors: &ThemeColors) {
        let Some(idx) = self.open_menu else { return; };
        let Some(spec) = self.menus.get(idx).cloned() else { self.open_menu = None; return; };
        let Some(&header_rect) = menu_rects.get(idx) else { self.open_menu = None; return; };

        let mut total_h = MENU_DROPDOWN_PAD * 2.0;
        for item in &spec.items {
            total_h += match item {
                MenuEntry::Header(_) => MENU_HEADER_HEIGHT,
                MenuEntry::Action { .. } => MENU_ITEM_HEIGHT,
                MenuEntry::Separator => 7.0,
            };
        }
        let dropdown = Rect::from_min_size(
            pos2(header_rect.left(), layout.menu_rect.bottom() + 1.0),
            vec2(MENU_DROPDOWN_WIDTH, total_h),
        );

        // Full-frame click-swallowing scrim below menu_rect so outside clicks never leak to canvas/panels.
        let screen = ui.ctx().content_rect();
        let scrim_rect = Rect::from_min_max(pos2(screen.left(), layout.menu_rect.bottom()), screen.max);
        egui::Area::new(Id::new("top-bar-menu-scrim"))
            .order(egui::Order::Foreground)
            .fixed_pos(scrim_rect.min)
            .show(ui.ctx(), |ui| {
                let _ = ui.allocate_exact_size(scrim_rect.size(), Sense::click());
            });

        let area_resp = egui::Area::new(Id::new(("ross-menu-dropdown", idx)))
            .order(egui::Order::Tooltip)
            .fixed_pos(dropdown.min)
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(dropdown.size(), Sense::hover());
                let painter = ui.painter();
                painter.rect_filled(rect, 3.0, colors.panel_header_bg32());
                painter.rect_stroke(rect, 3.0, Stroke::new(1.0, colors.panel_border32()), StrokeKind::Inside);

                let inner_left = rect.left() + MENU_DROPDOWN_PAD;
                let inner_w = rect.width() - MENU_DROPDOWN_PAD * 2.0;
                let mut y = rect.top() + MENU_DROPDOWN_PAD;
                let mut chosen: Option<String> = None;
                let weak = colors.text_muted32();

                for (item_idx, entry) in spec.items.iter().enumerate() {
                    match entry {
                        MenuEntry::Separator => {
                            let sep_y = y + 3.5;
                            painter.hline(
                                (rect.left() + 6.0)..=(rect.right() - 6.0),
                                sep_y,
                                Stroke::new(1.0, colors.panel_border32()),
                            );
                            y += 7.0;
                        }
                        MenuEntry::Header(title) => {
                            let hdr_rect = Rect::from_min_size(pos2(inner_left, y), vec2(inner_w, MENU_HEADER_HEIGHT));
                            y += MENU_HEADER_HEIGHT;
                            painter.text(
                                pos2(hdr_rect.left() + 10.0, hdr_rect.center().y),
                                Align2::LEFT_CENTER,
                                title,
                                FontId::proportional(10.5),
                                weak,
                            );
                        }
                        MenuEntry::Action { id, label, shortcut, enabled } => {
                            let item_rect = Rect::from_min_size(pos2(inner_left, y), vec2(inner_w, MENU_ITEM_HEIGHT));
                            y += MENU_ITEM_HEIGHT;
                            if *enabled {
                                let resp = ui.interact(item_rect, Id::new(("ross-menu-item", idx, item_idx)), Sense::click());
                                if resp.hovered() {
                                    painter.rect_filled(item_rect, 2.0, colors.selection_bg_fill32());
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                if resp.clicked() { chosen = Some(id.clone()); }
                                painter.text(
                                    pos2(item_rect.left() + 10.0, item_rect.center().y),
                                    Align2::LEFT_CENTER,
                                    label,
                                    FontId::proportional(12.5),
                                    colors.text_primary32(),
                                );
                                if let Some(sc) = shortcut {
                                    painter.text(
                                        pos2(item_rect.right() - 10.0, item_rect.center().y),
                                        Align2::RIGHT_CENTER,
                                        sc,
                                        FontId::proportional(11.5),
                                        weak,
                                    );
                                }
                            } else {
                                painter.rect_filled(item_rect, 2.0, colors.disabled_row_scrim32());
                                let dim = weak.gamma_multiply(0.55);
                                painter.text(
                                    pos2(item_rect.left() + 10.0, item_rect.center().y),
                                    Align2::LEFT_CENTER,
                                    label,
                                    FontId::proportional(12.5),
                                    dim,
                                );
                                if let Some(sc) = shortcut {
                                    painter.text(
                                        pos2(item_rect.right() - 10.0, item_rect.center().y),
                                        Align2::RIGHT_CENTER,
                                        sc,
                                        FontId::proportional(11.5),
                                        dim,
                                    );
                                }
                            }
                        }
                    }
                }
                chosen
            });

        if let Some(action_id) = area_resp.inner {
            self.events.push(TopBarEvent::MenuAction(action_id));
            self.open_menu = None;
            return;
        }

        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let clicked_outside = ui.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().is_some_and(|p| !dropdown.contains(p) && !layout.menu_rect.contains(p))
        });
        if escape || clicked_outside {
            self.open_menu = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slice_heights_sum_to_top_bar_height() {
        let (a, b, c) = slice_heights();
        assert!((a + b + c - TOP_BAR_HEIGHT).abs() < 1e-4);
    }

    #[test]
    fn split_frame_tiles_top_bar_and_body_without_gap() {
        let frame = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0));
        let (top, body) = split_frame(frame);
        assert_eq!(top.top(), 0.0);
        assert!((top.height() - TOP_BAR_HEIGHT).abs() < 1e-4);
        assert_eq!(body.top(), top.bottom());
        assert_eq!(body.bottom(), frame.bottom());
    }
}
