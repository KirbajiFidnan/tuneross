//! Floating resizable & closeable Piano Roll panel.

use crate::state::AppState;
use crate::views::piano_roll::show_piano_roll;
use rossframework::egui;
use rossframework::{PanelChrome, PanelContent};
use std::cell::RefCell;
use std::rc::Rc;

pub struct PianoRollFloatingPanel {
    pub state: Rc<RefCell<AppState>>,
}

impl PanelContent for PianoRollFloatingPanel {
    fn ui(&mut self, ui: &mut egui::Ui, chrome: &PanelChrome<'_>) {
        let rect = ui.available_rect_before_wrap();
        let mut st = self.state.borrow_mut();
        show_piano_roll(ui, rect, chrome.colors, &mut st, false, true);
    }
}
