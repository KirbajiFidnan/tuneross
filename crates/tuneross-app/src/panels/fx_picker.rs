//! Floating, resizable, closeable FX Picker panel with smooth CollapsingHeaders
//! and Pyxross-style Zebra Striping rows. Double-click adds the effect and closes the picker.

use crate::panels::browser::zebra_list_row;
use crate::state::AppState;
use rossframework::egui::{self, Sense};
use rossframework::{PanelChrome, PanelContent};
use std::cell::RefCell;
use std::rc::Rc;
use tuneross_core::{
    Command, CompressorParams, DelayParams, DistortionParams, EqFilterParams, FxKind, FxTarget,
    RetroParams, ReverbParams, SidechainSource,
};

pub struct FxPickerPanel {
    pub state: Rc<RefCell<AppState>>,
}

struct FxCatalogItem {
    name: &'static str,
    desc: &'static str,
    make: fn() -> FxKind,
}

struct FxCategory {
    title: &'static str,
    items: &'static [FxCatalogItem],
}

const FX_CATALOG: &[FxCategory] = &[
    FxCategory {
        title: "Tone & Filter",
        items: &[FxCatalogItem {
            name: "EQ / Filter",
            desc: "3-Band EQ + Low-Pass / High-Pass cutoff",
            make: || FxKind::EqFilter(EqFilterParams::default()),
        }],
    },
    FxCategory {
        title: "Space & Time",
        items: &[
            FxCatalogItem {
                name: "Reverb (Room / Cathedral)",
                desc: "Stereo reverb from tight room to 6s Gothic Cathedral",
                make: || FxKind::Reverb(ReverbParams::default()),
            },
            FxCatalogItem {
                name: "Stereo Delay (Tempo Sync)",
                desc: "BPM-locked echo with ping-pong and warm damping",
                make: || FxKind::Delay(DelayParams::default()),
            },
        ],
    },
    FxCategory {
        title: "Dynamics & Pump",
        items: &[
            FxCatalogItem {
                name: "Compressor",
                desc: "Clean dynamics control & makeup gain",
                make: || FxKind::Compressor(CompressorParams::default()),
            },
            FxCatalogItem {
                name: "Sidechain / Synthwave Pump",
                desc: "Tempo-synced or track-triggered ducking pump",
                make: || {
                    FxKind::Compressor(CompressorParams {
                        sidechain: SidechainSource::TempoPump,
                        duck_depth: 0.65,
                        ..Default::default()
                    })
                },
            },
        ],
    },
    FxCategory {
        title: "Character & Distortion",
        items: &[
            FxCatalogItem {
                name: "Distortion (Overdrive / Fuzz / Tube)",
                desc: "4-mode waveshaper distortion with post-tone filter & mix",
                make: || FxKind::Distortion(DistortionParams::default()),
            },
            FxCatalogItem {
                name: "Retro / Drive (Bitcrusher)",
                desc: "Analog overdrive, bit depth & sample-rate crusher",
                make: || FxKind::Retro(RetroParams::default()),
            },
        ],
    },
];

impl PanelContent for FxPickerPanel {
    fn ui(&mut self, ui: &mut egui::Ui, chrome: &PanelChrome<'_>) {
        let mut st = self.state.borrow_mut();

        ui.add(
            egui::TextEdit::singleline(&mut st.fx_picker_search)
                .hint_text("Search effects...")
                .desired_width(f32::INFINITY),
        );
        ui.add_space(2.0);
        ui.label(
            egui::RichText::new("Double-click an effect to add to selected track")
                .weak()
                .size(10.0),
        );
        ui.separator();

        let filter = st.fx_picker_search.to_ascii_lowercase();
        let mut chosen: Option<FxKind> = None;

        egui::ScrollArea::vertical()
            .id_salt("fx_picker_scroll")
            .show(ui, |ui| {
                for (cat_idx, cat) in FX_CATALOG.iter().enumerate() {
                    let matching: Vec<&FxCatalogItem> = cat
                        .items
                        .iter()
                        .filter(|it| {
                            filter.is_empty()
                                || it.name.to_ascii_lowercase().contains(&filter)
                                || it.desc.to_ascii_lowercase().contains(&filter)
                        })
                        .collect();
                    if matching.is_empty() {
                        continue;
                    }

                    egui::CollapsingHeader::new(
                        egui::RichText::new(format!("{} ({})", cat.title, matching.len()))
                            .strong()
                            .size(11.0),
                    )
                    .id_salt(("fx_cat_hdr", cat_idx))
                    .default_open(true)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for (row_i, item) in matching.iter().enumerate() {
                            let resp = zebra_list_row(
                                ui,
                                chrome,
                                row_i,
                                item.name,
                                false,
                                Sense::click(),
                            )
                            .on_hover_text(item.desc);
                            if resp.double_clicked() {
                                chosen = Some((item.make)());
                            }
                        }
                    });
                }
            });

        if let Some(kind) = chosen {
            if let Some(tid) = st.selected_track {
                let _ = st.dispatch(Command::AddFx {
                    target: FxTarget::Track(tid),
                    kind,
                });
                st.fx_picker_open = false;
                st.set_status(format!("Added {}", kind.display_name()), false);
            } else {
                st.set_status("Select a track first", true);
            }
        }
    }
}
