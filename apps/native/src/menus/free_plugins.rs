//! Free VST3 plug-ins to start with (owner decision, 22 December 2026): a list of links to their
//! makers' own pages. dawsu! downloads and installs nothing here. All were checked that day: free,
//! and a 64-bit VST3 for Windows.

use dawsu_application::Application;
use eframe::egui::{self, RichText};

struct Plugin {
    name: &'static str,
    maker: &'static str,
    about: &'static str,
    page: &'static str,
}

const LIST: [(&str, &[Plugin]); 2] = [
    (
        "Drums and instruments",
        &[
            Plugin {
                name: "ML Drums Free",
                maker: "ML Sound Lab",
                about: "An acoustic drum kit that you mix yourself.",
                page: "https://ml-sound-lab.com/products/ml-drums-free",
            },
            Plugin {
                name: "Decent Sampler",
                maker: "Decent Samples",
                about: "Plays many free instruments, from pianos to toy drums.",
                page: "https://www.decentsamples.com/product/decent-sampler-plugin/",
            },
            Plugin {
                name: "Vital",
                maker: "Vital Audio",
                about: "A synth for leads, basses and sound effects. Choose the free plan.",
                page: "https://vital.audio/",
            },
            Plugin {
                name: "Surge XT",
                maker: "Surge Synth Team",
                about: "A synth with hundreds of ready sounds. Open source.",
                page: "https://surge-synth-team.org/surge-xt/",
            },
        ],
    ),
    (
        "Effects",
        &[
            Plugin {
                name: "TDR Nova",
                maker: "Tokyo Dawn Records",
                about: "An equalizer. Takes harshness out of a clap or cymbal.",
                page: "https://www.tokyodawn.net/tdr-nova/",
            },
            Plugin {
                name: "TDR Kotelnikov",
                maker: "Tokyo Dawn Records",
                about: "A clean compressor. Evens out loud and quiet hits.",
                page: "https://www.tokyodawn.net/tdr-kotelnikov/",
            },
            Plugin {
                name: "Kilohearts Essentials",
                maker: "Kilohearts",
                about: "More than 30 small effects, such as distortion, reverb and a transient shaper.",
                page: "https://kilohearts.com/products/kilohearts_essentials",
            },
            Plugin {
                name: "MFreeFXBundle",
                maker: "MeldaProduction",
                about: "A big bundle with an equalizer, a compressor, a limiter and more.",
                page: "https://www.meldaproduction.com/MFreeFXBundle",
            },
            Plugin {
                name: "Valhalla Supermassive",
                maker: "Valhalla DSP",
                about: "Huge reverbs and echoes for finishes and sound effects.",
                page: "https://valhalladsp.com/shop/reverb/valhalla-supermassive/",
            },
        ],
    ),
];

fn open_id() -> egui::Id {
    egui::Id::unique("free-plugins-open")
}

pub fn is_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp(open_id())).unwrap_or(false)
}

pub fn open(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(open_id(), true));
}

/// The button in the menus that list plug-ins.
pub fn button(ui: &mut egui::Ui) {
    if ui.button("Free plug-ins…").on_hover_text("Free drums, instruments and effects, with links to their makers.").clicked() {
        open(ui.ctx());
        ui.close();
    }
}

pub fn show(ctx: &egui::Context, app: &mut Application) {
    if !is_open(ctx) {
        return;
    }
    let p = crate::theme::palette();
    let (mut stay, mut page) = (true, None);
    crate::chrome::modal_frame(ctx, crate::chrome::ModalSpec::new("free-plugins", "Free plug-ins", 560.0), &mut stay, |m| {
        m.body(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.label("dawsu! only opens the maker's page. Install the plug-in from there, then click Scan VST3 in dawsu!. Some makers ask for an email address.");
            egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                for (title, plugins) in LIST {
                    ui.add_space(4.0);
                    ui.label(RichText::new(title).strong());
                    for plugin in plugins {
                        ui.horizontal(|ui| {
                            let button = ui.button("Open page").on_hover_text(plugin.page);
                            button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Open the page of {}", plugin.name)));
                            if button.clicked() {
                                page = Some(plugin.page);
                            }
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(format!("{} · {}", plugin.name, plugin.maker));
                                ui.label(RichText::new(plugin.about).size(11.5).color(p.muted));
                            });
                        });
                    }
                }
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new("Free does not always mean free to share: some licences forbid giving away single drum sounds. Read the maker's licence before you put them in a map.")
                    .size(11.5)
                    .color(p.warning),
            );
        });
    });
    if let Some(page) = page
        && let Err(error) = dawsu_application::folders::open_external_url(page)
    {
        app.set_error(Some(error));
    }
    if !stay {
        ctx.data_mut(|d| d.remove_temp::<bool>(open_id()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_links_only_to_the_makers_own_pages() {
        let plugins: Vec<_> = LIST.iter().flat_map(|(_, plugins)| *plugins).collect();
        for plugin in &plugins {
            dawsu_application::folders::validate_external_url(plugin.page).unwrap();
            assert!(!plugin.about.is_empty() && !plugin.maker.is_empty(), "{}", plugin.name);
        }
        let pages: std::collections::BTreeSet<_> = plugins.iter().map(|plugin| plugin.page).collect();
        assert_eq!(pages.len(), plugins.len());
    }
}
