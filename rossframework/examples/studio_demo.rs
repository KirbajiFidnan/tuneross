//! Showcase example demonstrating Rossframework as a generic creative studio / DAW shell.
//! Run with: cargo run --example studio_demo

use egui::{pos2, vec2, Align2, FontId, Rect, Stroke, StrokeKind};
use rossframework::icons;
use rossframework::widgets::pro_slider;
use rossframework::{
    AppConfig, ButtonStyle, DockAction, DocumentTab, MenuEntry, MenuSpec, PanelChrome,
    PanelContent, PanelId, PanelMetadata, PanelPlacement, PanelSpec, RossApp, RossContext,
    ThemeColors, TopBarEvent,
};

const PANEL_BROWSER: u64 = 1;
const PANEL_INSPECTOR: u64 = 2;
const PANEL_TIMELINE: u64 = 3;

struct BrowserPanel { selected: usize, items: Vec<&'static str> }
impl PanelContent for BrowserPanel {
    fn ui(&mut self, ui: &mut egui::Ui, chrome: &PanelChrome<'_>) {
        ui.label("Project Assets");
        ui.add_space(4.0);
        for (idx, item) in self.items.iter().enumerate() {
            if chrome.button(ui, item, ButtonStyle::toggled(self.selected == idx)).clicked() {
                self.selected = idx;
            }
        }
    }
}

struct InspectorPanel { gain: f32, pan: f32, muted: bool }
impl PanelContent for InspectorPanel {
    fn ui(&mut self, ui: &mut egui::Ui, chrome: &PanelChrome<'_>) {
        ui.label("Channel Strip");
        ui.add_space(6.0);
        ui.label(format!("Gain: {:.0}%", self.gain * 100.0));
        pro_slider(ui, "gain", &mut self.gain, 0.0..=1.0, false);
        ui.add_space(6.0);
        ui.label(format!("Pan: {:+.2}", self.pan));
        pro_slider(ui, "pan", &mut self.pan, -1.0..=1.0, true);
        ui.add_space(8.0);
        if chrome.button(ui, if self.muted { "Muted" } else { "Active" }, ButtonStyle::toggled(self.muted)).clicked() {
            self.muted = !self.muted;
        }
    }
}

struct TimelinePanel { bpm: f32, looping: bool }
impl PanelContent for TimelinePanel {
    fn ui(&mut self, ui: &mut egui::Ui, chrome: &PanelChrome<'_>) {
        ui.horizontal(|ui| {
            ui.label(format!("Tempo: {:.0} BPM", self.bpm));
            if chrome.button(ui, &format!("{} Loop", icons::LOOP), ButtonStyle::toggled(self.looping)).clicked() {
                self.looping = !self.looping;
            }
        });
        ui.add_space(4.0);
        pro_slider(ui, "bpm", &mut self.bpm, 60.0..=200.0, false);
    }
}

struct StudioDemo { next_doc_id: u64, tabs: Vec<DocumentTab>, playing: bool }
impl StudioDemo {
    fn new() -> Self {
        Self {
            next_doc_id: 3,
            tabs: vec![
                DocumentTab { id: 1, title: "Session 01".to_owned(), dirty: false, active: true },
                DocumentTab { id: 2, title: "Sketch Pad".to_owned(), dirty: true, active: false },
            ],
            playing: false,
        }
    }
    fn sync_tabs(&self, ctx: &mut RossContext<'_>) { ctx.top_bar.set_tabs(self.tabs.clone()); }
}

impl RossApp for StudioDemo {
    fn setup(&mut self, ctx: &mut RossContext<'_>) {
        ctx.top_bar.set_menus(vec![
            MenuSpec::new("File", vec![
                MenuEntry::action_with_shortcut("file.new", "New Document", "Ctrl+N"),
                MenuEntry::Separator,
                MenuEntry::action("file.close", "Close Active Tab"),
            ]),
            MenuSpec::new("Options", vec![
                MenuEntry::action("options.style", "Style..."),
                MenuEntry::action("options.banner", "Select Banner..."),
            ]),
        ]);
        self.sync_tabs(ctx);

        let _ = ctx.dock.add_spec(PanelSpec {
            id: PanelId::new(PANEL_BROWSER),
            metadata: PanelMetadata::new("Browser", true, vec2(180.0, 140.0)),
            placement: PanelPlacement::DockedLeft,
            floating_rect: Rect::from_min_size(pos2(80.0, 140.0), vec2(220.0, 340.0)),
            content: Box::new(BrowserPanel {
                selected: 0,
                items: vec!["01_Drums", "02_Bassline", "03_Lead_Synth", "04_Ambience"],
            }),
        });
        let _ = ctx.dock.add_spec(PanelSpec {
            id: PanelId::new(PANEL_INSPECTOR),
            metadata: PanelMetadata::new("Inspector", true, vec2(200.0, 160.0)),
            placement: PanelPlacement::DockedRight,
            floating_rect: Rect::from_min_size(pos2(980.0, 140.0), vec2(240.0, 340.0)),
            content: Box::new(InspectorPanel { gain: 0.78, pan: 0.0, muted: false }),
        });
        let _ = ctx.dock.add_spec(PanelSpec {
            id: PanelId::new(PANEL_TIMELINE),
            metadata: PanelMetadata::new("Timeline", true, vec2(320.0, 110.0)),
            placement: PanelPlacement::DockedBottom,
            floating_rect: Rect::from_min_size(pos2(260.0, 560.0), vec2(520.0, 180.0)),
            content: Box::new(TimelinePanel { bpm: 124.0, looping: true }),
        });
    }

    fn top_bar_middle_left(&mut self, ui: &mut egui::Ui, chrome: &PanelChrome<'_>) {
        let play_label = if self.playing { format!("{} Pause", icons::PAUSE) } else { format!("{} Play", icons::PLAY) };
        if chrome.button(ui, &play_label, ButtonStyle::toggled(self.playing)).clicked() {
            self.playing = !self.playing;
        }
        ui.add_space(6.0);
        let active_name = self.tabs.iter().find(|t| t.active).map(|t| t.title.as_str()).unwrap_or("No active document");
        ui.label(format!("Workspace: {active_name}"));
    }

    fn central_viewport(&mut self, ui: &mut egui::Ui, rect: Rect, colors: &ThemeColors) {
        let painter = ui.painter();
        painter.rect_filled(rect, 0.0, colors.clear_color32());
        let step = 32.0;
        let grid_stroke = Stroke::new(1.0, colors.list_stripe_bg32());
        let mut x = rect.left();
        while x < rect.right() { painter.vline(x, rect.y_range(), grid_stroke); x += step; }
        let mut y = rect.top();
        while y < rect.bottom() { painter.hline(rect.x_range(), y, grid_stroke); y += step; }
        let card = Rect::from_center_size(rect.center(), vec2(380.0, 120.0));
        painter.rect_filled(card, 0.0, colors.panel_bg32());
        painter.rect_stroke(card, 0.0, Stroke::new(1.0, colors.panel_border32()), StrokeKind::Inside);
        painter.text(pos2(card.center().x, card.center().y - 16.0), Align2::CENTER_CENTER, "Rossframework Central Viewport", FontId::proportional(15.0), colors.text_primary32());
        painter.text(pos2(card.center().x, card.center().y + 12.0), Align2::CENTER_CENTER, "Drag panels to float/dock • Options -> Style • Click Banner", FontId::proportional(11.5), colors.text_muted32());
    }

    fn on_top_bar_event(&mut self, event: TopBarEvent, ctx: &mut RossContext<'_>) {
        match event {
            TopBarEvent::NewDocument => {
                let id = self.next_doc_id;
                self.next_doc_id += 1;
                for tab in &mut self.tabs { tab.active = false; }
                self.tabs.push(DocumentTab { id, title: format!("Session {:02}", id), dirty: false, active: true });
                self.sync_tabs(ctx);
            }
            TopBarEvent::SelectDocument(id) => {
                for tab in &mut self.tabs { tab.active = tab.id == id; }
                self.sync_tabs(ctx);
            }
            TopBarEvent::CloseDocument(id) => {
                self.tabs.retain(|t| t.id != id);
                if !self.tabs.iter().any(|t| t.active) {
                    if let Some(first) = self.tabs.first_mut() { first.active = true; }
                }
                self.sync_tabs(ctx);
            }
            TopBarEvent::MenuAction(action) => match action.as_str() {
                "file.new" => self.on_top_bar_event(TopBarEvent::NewDocument, ctx),
                "file.close" => {
                    if let Some(id) = self.tabs.iter().find(|t| t.active).map(|t| t.id) {
                        self.on_top_bar_event(TopBarEvent::CloseDocument(id), ctx);
                    }
                }
                "options.style" => ctx.open_style_panel(),
                "options.banner" => ctx.open_banner_picker(),
                _ => {}
            },
            TopBarEvent::OpenBannerPicker => ctx.open_banner_picker(),
        }
    }

    fn on_dock_action(&mut self, action: DockAction, ctx: &mut RossContext<'_>) {
        if let DockAction::ClosePanel(id) = action {
            let _ = ctx.dock.remove_spec(id);
        }
    }
}

fn main() {
    let config = AppConfig {
        app_id: "rossframework-demo".to_owned(),
        window_title: "Rossframework — Studio Demo".to_owned(),
        default_banner: Some("Crimson night.png".to_owned()),
        ..AppConfig::default()
    };
    rossframework::run(config, StudioDemo::new());
}
