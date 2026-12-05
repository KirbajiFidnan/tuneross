//! Professional Left Dock Browser:
//! - Smooth animated CollapsingHeader categories
//! - Pyxross-style Zebra Striping (alternating list_bg32 / list_stripe_bg32 rows) for high scannability
//! - Inline static '+' import buttons on SOUNDFONTS and AUDIO CLIPS headers
//! - Drag-and-Drop onto a Playlist Track replaces its instrument; dropping between tracks inserts a new track.

use crate::state::{AppState, DragPayload};
use rossframework::egui::{self, pos2, vec2, Align2, FontId, Rect, Sense, Stroke, StrokeKind};
use rossframework::icons;
use rossframework::{PanelChrome, PanelContent};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use tuneross_audio::PresetInfo;
use tuneross_core::AssetRef;

pub struct BrowserPanel {
    pub state: Rc<RefCell<AppState>>,
}

fn gm_category(bank: i32, preset: i32) -> (u16, &'static str) {
    if bank == 128 {
        return (160, "Percussion & Drums");
    }
    if bank > 0 {
        return (200 + (bank.min(999) as u16), "Extra Bank");
    }
    match preset {
        0..=7 => (0, "000-007  Piano"),
        8..=15 => (10, "008-015  Chromatic Perc"),
        16..=23 => (20, "016-023  Organ"),
        24..=31 => (30, "024-031  Guitar"),
        32..=39 => (40, "032-039  Bass"),
        40..=47 => (50, "040-047  Strings"),
        48..=55 => (60, "048-055  Ensemble & Choir"),
        56..=63 => (70, "056-063  Brass"),
        64..=71 => (80, "064-071  Reed"),
        72..=79 => (90, "072-079  Pipe"),
        80..=87 => (100, "080-087  Synth Lead"),
        88..=95 => (110, "088-095  Synth Pad"),
        96..=103 => (120, "096-103  Synth FX"),
        104..=111 => (130, "104-111  Ethnic"),
        112..=119 => (140, "112-119  Percussive"),
        _ => (150, "120-127  Sound FX"),
    }
}

/// Draws a full-width zebra-striped selectable/draggable list row matching Pyxross Workshop styling.
pub fn zebra_list_row(
    ui: &mut egui::Ui,
    chrome: &PanelChrome<'_>,
    row_index: usize,
    label: &str,
    selected: bool,
    sense: Sense,
) -> egui::Response {
    let width = ui.available_width().max(40.0);
    let height = 22.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), sense);
    let p = ui.painter();

    let bg = if selected {
        chrome.colors.selection_bg_fill32()
    } else if resp.hovered() {
        chrome.colors.list_stripe_bg32().linear_multiply(1.25)
    } else if row_index % 2 == 1 {
        chrome.colors.list_stripe_bg32()
    } else {
        chrome.colors.list_bg32()
    };
    p.rect_filled(rect, 0.0, bg);
    if selected {
        p.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0, chrome.colors.selection_stroke32()),
            StrokeKind::Inside,
        );
    }
    p.text(
        pos2(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(11.5),
        chrome.colors.text_primary32(),
    );
    resp
}

impl PanelContent for BrowserPanel {
    fn ui(&mut self, ui: &mut egui::Ui, chrome: &PanelChrome<'_>) {
        let mut st = self.state.borrow_mut();
        let mut import_sf2_clicked = false;
        let mut import_audio_clicked = false;

        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut st.browser_search)
                        .hint_text("Search instruments...")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(6.0);

                let filter = st.browser_search.to_ascii_lowercase();
                let soundfonts = st.embedded_soundfonts.clone();
                let audio_clips = st.embedded_audio_clips.clone();
                let selected_preset = st.browser_selected_preset.clone();

                egui::ScrollArea::vertical()
                    .id_salt("browser_scroll")
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;

                        // --- SOUNDFONTS Section Header with quiet inline '+' button ---
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("SOUNDFONTS")
                                    .strong()
                                    .size(10.0)
                                    .color(chrome.colors.text_muted32()),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new(icons::PLUS)
                                                .size(11.0)
                                                .color(chrome.colors.text_muted32()),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text("Import SoundFont (.sf2)")
                                    .clicked()
                                {
                                    import_sf2_clicked = true;
                                }
                            });
                        });
                ui.separator();

                for (sf_idx, sf_ref) in soundfonts.iter().enumerate() {
                    let sf_name = match sf_ref {
                        AssetRef::BuiltinDefault => "Built-in GM Starter",
                        AssetRef::Embedded { display_name, .. } => display_name.as_str(),
                    };
                    let presets = st.presets_for(sf_ref);

                    let mut groups: BTreeMap<(u16, String), Vec<PresetInfo>> = BTreeMap::new();
                    for p in presets {
                        if !filter.is_empty() && !p.name.to_ascii_lowercase().contains(&filter) {
                            continue;
                        }
                        let (ord, cat_name) = gm_category(p.bank, p.preset);
                        let heading = if ord >= 200 {
                            format!("Bank {:03}", p.bank)
                        } else {
                            cat_name.to_owned()
                        };
                        groups.entry((ord, heading)).or_default().push(p);
                    }

                    egui::CollapsingHeader::new(
                        egui::RichText::new(format!(
                            "{sf_name} ({})",
                            groups.values().map(Vec::len).sum::<usize>()
                        ))
                        .strong()
                        .size(11.5),
                    )
                    .id_salt(("sf_root", sf_idx))
                    .default_open(matches!(sf_ref, AssetRef::BuiltinDefault) || !filter.is_empty())
                    .show(ui, |ui| {
                        for ((cat_ord, cat_title), items) in &groups {
                            egui::CollapsingHeader::new(
                                egui::RichText::new(format!("{cat_title} ({})", items.len()))
                                    .size(10.5)
                                    .color(chrome.colors.text_muted32()),
                            )
                            .id_salt(("sf_cat", sf_idx, cat_ord))
                            .default_open(!filter.is_empty() || *cat_ord == 0)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                for (row_i, p) in items.iter().enumerate() {
                                    let is_sel = selected_preset.as_ref().is_some_and(|(r, b, pr)| {
                                        r == sf_ref && *b == p.bank && *pr == p.preset
                                    });
                                    let row_text = format!("{:03}  {}", p.preset, p.name);
                                    let resp = zebra_list_row(
                                        ui,
                                        chrome,
                                        row_i,
                                        &row_text,
                                        is_sel,
                                        Sense::click_and_drag(),
                                    );
                                    if resp.clicked() {
                                        st.browser_selected_preset =
                                            Some((sf_ref.clone(), p.bank, p.preset));
                                    }
                                    if resp.drag_started() {
                                        st.browser_selected_preset =
                                            Some((sf_ref.clone(), p.bank, p.preset));
                                        st.active_drag = Some(DragPayload::BrowserPreset {
                                            soundfont: sf_ref.clone(),
                                            bank: p.bank,
                                            preset: p.preset,
                                            name: p.name.clone(),
                                        });
                                    }
                                }
                            });
                        }
                    });
                }

                ui.add_space(10.0);

                // --- AUDIO CLIPS Section Header with quiet inline '+' button ---
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("AUDIO CLIPS")
                            .strong()
                            .size(10.0)
                            .color(chrome.colors.text_muted32()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(icons::PLUS)
                                        .size(11.0)
                                        .color(chrome.colors.text_muted32()),
                                )
                                .frame(false),
                            )
                            .on_hover_text("Import Audio Clip (.wav, .ogg, .mp3, .flac)")
                            .clicked()
                        {
                            import_audio_clicked = true;
                        }
                    });
                });
                ui.separator();

                if audio_clips.is_empty() {
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new("Click + to import .wav / .ogg / .mp3 / .flac")
                                .size(10.5)
                                .color(chrome.colors.text_muted32().linear_multiply(0.8)),
                        )
                        .wrap(),
                    );
                } else {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (row_i, a_ref) in audio_clips.iter().enumerate() {
                        let name = match a_ref {
                            AssetRef::Embedded { display_name, .. } => display_name.as_str(),
                            AssetRef::BuiltinDefault => "Audio",
                        };
                        let resp = zebra_list_row(
                            ui,
                            chrome,
                            row_i,
                            name,
                            false,
                            Sense::click_and_drag(),
                        );
                        if resp.drag_started() {
                            st.active_drag = Some(DragPayload::BrowserAudio {
                                asset: a_ref.clone(),
                                name: name.to_owned(),
                            });
                        }
                    }
                }
            });

            });

        // Subtle bottom separator visual consistency
        let _ = Rect::NOTHING;

        if import_sf2_clicked {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("SoundFont", &["sf2"])
                .pick_file()
            {
                st.import_soundfont_file(path);
            }
        }
        if import_audio_clicked {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Audio", &["wav", "ogg", "mp3", "flac"])
                .pick_file()
            {
                st.import_audio_clip_file(path);
            }
        }
    }
}
