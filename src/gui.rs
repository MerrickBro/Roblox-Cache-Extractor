// Used for gui
use eframe::egui;
use fluent_bundle::{FluentBundle, FluentResource};
use native_dialog::DialogBuilder;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use std::collections::HashMap;
// Used for input
use crate::{config, locale, log, logic}; // Used for functionality
use eframe::egui::TextureHandle;

mod appearance;
mod audio_preview;
mod file_list;
mod library;
#[cfg(windows)]
mod model_preview;
mod preview;
mod settings;
mod shortcuts;
mod terminal;
mod texture;
mod updates;
#[cfg(windows)]
mod window_state;

const VERSION: &str = env!("APP_VERSION"); // Get version for use in the title bar
const COMPILE_DATE: &str = env!("COMPILE_DATE");
const ICON: &[u8] = include_bytes!("../assets/icon.png");
const CONTRIBUTORS: [&str; 7] = [
    "AeEn123",
    "Vonercent",
    "BlankHtmlPage",
    "MarcelDev",
    "JustKanade",
    "IDDQD1337",
    "yuk1n0w",
];
const DEPENDENCIES: [[&str; 2]; 13] = [
    ["https://github.com/emilk/egui", ""],
    ["https://github.com/RustAudio/rodio", ""],
    ["https://github.com/pdeljanov/Symphonia", ""],
    ["https://github.com/native-dialog-rs/native-dialog-rs", ""],
    ["https://github.com/projectfluent/fluent-rs", ""],
    ["https://github.com/1Password/sys-locale", ""],
    ["https://github.com/zbraniecki/unic-locale", ""],
    ["https://github.com/clap-rs/clap", ""],
    ["https://github.com/ardaku/whoami", ""],
    ["https://github.com/serde-rs/json", ""],
    ["https://github.com/Peternator7/strum", ""],
    ["https://github.com/chronotope/chrono", ""],
    ["https://github.com/image-rs/image", ""],
];

pub static IMAGES: LazyLock<Mutex<HashMap<String, TextureHandle>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

struct TabViewer<'a> {
    updates: &'a mut updates::Updates,
    locale: &'a mut FluentBundle<Arc<FluentResource>>,
    file_list_ui: &'a mut file_list::FileListUi,
}

pub fn load_image(
    id: &str,
    data: &[u8],
    ctx: egui::Context,
) -> Result<TextureHandle, image::ImageError> {
    let existing = IMAGES.lock().unwrap().get(id).cloned();
    if let Some(texture) = existing {
        Ok(texture)
    } else {
        let icon_image = image::load_from_memory(data)?;
        let icon_rgba = icon_image.to_rgba8();
        let icon_size = [icon_rgba.width() as usize, icon_rgba.height() as usize];
        let texture = ctx.load_texture(
            id,
            egui::ColorImage::from_rgba_unmultiplied(
                icon_size,
                icon_rgba.as_flat_samples().as_slice(),
            ),
            Default::default(),
        );
        let mut images = IMAGES.lock().unwrap();
        if images.len() >= 512 {
            images.retain(|k, _| k.starts_with("brand:"));
        }
        images.insert(id.to_string(), texture.clone());
        Ok(texture)
    }
}

fn add_dependency_credit(dependency: [&str; 2], ui: &mut egui::Ui, sponsor_message: &str) {
    if !dependency[1].is_empty() {
        ui.horizontal(|ui| {
            ui.hyperlink_to(
                dependency[0].replace("https://github.com/", ""),
                dependency[0],
            );
            ui.label("|");
            ui.hyperlink_to(sponsor_message, dependency[1]);
        });
    } else {
        ui.hyperlink_to(
            dependency[0].replace("https://github.com/", ""),
            dependency[0],
        );
    }
}

impl TabViewer<'_> {
    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut String) {
        if tab != "settings" && tab != "about" && tab != "logs" {
            // This is only shown on tabs other than settings (Extracting assets)
            self.file_list_ui.ui(tab.to_string(), ui);
        } else if tab == "settings" {
            // This is only shown in the settings tab

            appearance::ui(ui);
            shortcuts::ui(ui);
            ui.separator();
            self.updates.ui(ui);
            ui.heading("CACHE SOURCES");
            settings::cache_dir_management(ui, self.locale);
            settings::sql_db_management(ui, self.locale);
            settings::rbx_storage_dir_management(ui, self.locale);
            settings::behavior(ui, self.locale);
            ui.separator();
            settings::actions(ui, self.locale);
            ui.separator();

            if settings::language(ui, self.locale) {
                // This returns true if the locales need to be refreshed
                *self.locale = locale::get_locale(None);
                self.file_list_ui.locale = locale::get_locale(None);
            }
        } else if tab == "logs" {
            ui.heading(locale::get_message(self.locale, "logs", None));
            ui.label(locale::get_message(self.locale, "logs-description", None));

            let mut hide_username_from_logs =
                config::get_config_bool("hide_username_from_logs").unwrap_or(true);

            let logs = if hide_username_from_logs {
                log::get_anonymous_logs()
            } else {
                log::get_logs()
            };
            let lines = logs.lines();

            ui.horizontal(|ui| {
                ui.checkbox(
                    &mut hide_username_from_logs,
                    locale::get_message(self.locale, "checkbox-hide-user-logs", None),
                );
                config::set_config_value("hide_username_from_logs", hide_username_from_logs.into());

                if ui
                    .button(locale::get_message(self.locale, "button-copy-logs", None))
                    .clicked()
                {
                    ui.ctx().copy_text(logs.clone());
                }
                if ui
                    .button(locale::get_message(self.locale, "button-export-logs", None))
                    .clicked()
                {
                    if let Some(path) = DialogBuilder::file().save_single_file().show().unwrap() {
                        if let Err(e) = std::fs::write(path, logs.clone()) {
                            log_critical!("Failed to save logs: {}", e);
                        }
                    }
                }
            });

            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    for line in lines {
                        let colour = if line.contains("WARN") {
                            egui::Color32::from_rgb(150, 150, 0)
                        } else if line.contains("ERROR") | line.contains("CRITICAL") {
                            egui::Color32::RED
                        } else {
                            ui.visuals().text_color()
                        };
                        ui.colored_label(colour, line);
                    }
                });
        } else {
            // This is only shown in the about tab

            // Display logo and name side by side
            ui.horizontal(|ui| {
                if let Ok(texture) = load_image("brand:icon", ICON, ui.ctx().clone()) {
                    ui.add(egui::Image::new(&texture).fit_to_exact_size(egui::vec2(128.0, 128.0)));
                }
                ui.vertical(|ui| {
                    ui.heading("Merrick's RoExtract");
                    ui.hyperlink_to(
                        "Based on RoExtract by AeEn123 and contributors (MIT)",
                        "https://github.com/AeEn123/RoExtract",
                    );
                    ui.label("Terminal font  //  3270 by Ricardo Banffy and contributors");

                    let mut args = fluent_bundle::FluentArgs::new();
                    args.set("version", VERSION);
                    args.set("date", COMPILE_DATE);

                    ui.horizontal(|ui| {
                        if ui
                            .link(locale::get_message(self.locale, "version", Some(&args)))
                            .on_hover_text(self.updates.hint())
                            .clicked()
                        {
                            self.updates.version_click(ui.ctx());
                        }
                        ui.label("|");
                        ui.hyperlink_to(
                            "GitHub",
                            "https://github.com/MerrickBro/Roblox-Cache-Extractor",
                        );
                        ui.label("|");
                        ui.hyperlink_to("MerrickBro", "https://merrickbro.org/");
                    });
                })
            });

            ui.separator();

            self.updates.ui(ui);
            ui.collapsing("Software and font licenses", |ui| {
                ui.label(include_str!("../LICENSE"));
                ui.separator();
                ui.label(include_str!("../assets/3270-LICENSE.txt"));
                ui.separator();
                ui.label(include_str!("../assets/texture2ddecoder-LICENSE.txt"));
            });
            ui.heading(locale::get_message(
                self.locale,
                "support-project-donate",
                None,
            ));

            ui.horizontal_wrapped(|ui| {
                ui.hyperlink_to("Ko-fi", "https://ko-fi.com/merrickbro");
                ui.label("//");
                ui.hyperlink_to("Buy Me a Coffee", "https://buymeacoffee.com/merrickbro");
                ui.label("//");
                ui.hyperlink_to(
                    "M-A-B on Roblox",
                    "https://www.roblox.com/communities/16951135/M-A-B",
                );
            });

            ui.separator();

            ui.heading(locale::get_message(self.locale, "contributors", None));
            for contributor in CONTRIBUTORS {
                ui.hyperlink_to(
                    format!("@{contributor}"),
                    format!("https://github.com/{contributor}"),
                );
            }

            ui.separator();

            ui.heading(locale::get_message(self.locale, "dependencies", None));

            let sponsor_message = locale::get_message(self.locale, "support-sponsor", None);
            for dependency in DEPENDENCIES {
                add_dependency_credit(dependency, ui, &sponsor_message);
            }
        }
    }
}

fn detect_japanese_font() -> Option<std::path::PathBuf> {
    let font_dirs = [
        "C:\\Windows\\Fonts\\msgothic.ttc",
        "/usr/share/fonts/noto-cjk/NotoSerifCJK-Regular.ttc",
        "~/.local/share/fonts/noto-cjk/NotoSerifCJK-Regular.ttc",
        "~/.fonts/noto-cjk/NotoSerifCJK-Regular.ttc",
    ];

    for font in font_dirs {
        let resolved_font = PathBuf::from(logic::resolve_path(font));
        match std::fs::metadata(&resolved_font) {
            Ok(metadata) => {
                if metadata.is_file() {
                    log_info!("{}: valid", resolved_font.display());
                    return Some(resolved_font);
                }
            }
            Err(e) => {
                log_warn!("{}: invalid - {}", resolved_font.display(), e);
            }
        }
    }
    None
}

// Some code in the function below is taken from this URL
// https://users.rust-lang.org/t/is-posible-egui-change-fonts-to-japanese-how/59662/5
fn init_japanese_font(cc: &eframe::CreationContext<'_>) {
    //Custom font install
    // 1. Create a `FontDefinitions` object.
    let mut font = egui::FontDefinitions::default();
    // Install my own font (maybe supporting non-latin characters):
    // 2. register the font content with a name.
    match detect_japanese_font() {
        Some(font_path) => {
            match std::fs::read(font_path) {
                Ok(bytes) => {
                    font.font_data.insert(
                        "japanese".to_owned(),
                        egui::FontData::from_owned(bytes).into(),
                    );
                    font.families
                        .get_mut(&egui::FontFamily::Monospace)
                        .unwrap()
                        .push("japanese".to_owned());
                    font.families
                        .get_mut(&egui::FontFamily::Proportional)
                        .unwrap()
                        .push("japanese".to_owned());
                    // 3. Configure context with modified `FontDefinitions`.
                }
                Err(e) => {
                    log_error!("Error loading Japanese fonts: {e}");
                }
            }
        }
        None => {
            log_warn!("No Japanese fonts detected, Japanese characters will not render.")
        }
    }
    terminal::install_fonts(cc, font);
}

pub fn gui_setup(cc: &eframe::CreationContext<'_>) {
    init_japanese_font(cc);
    appearance::apply(&cc.egui_ctx);
}

const TABS: [&str; 8] = [
    "music",
    "sounds",
    "images",
    "rbxm-files",
    "ktx-files",
    "settings",
    "logs",
    "about",
];
struct MyApp {
    updates: updates::Updates,
    active: usize,
    locale: FluentBundle<Arc<FluentResource>>,
    file_list_ui: file_list::FileListUi,
}
impl MyApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        gui_setup(cc);
        let tab = config::get_config_string("tab").unwrap_or_default();
        let mut files = file_list::FileListUi::default();
        #[cfg(windows)]
        {
            files.preview.parent = model_preview::parent(cc);
            window_state::restore(files.preview.parent, &cc.egui_ctx);
        }
        Self {
            active: TABS.iter().position(|name| *name == tab).unwrap_or(2),
            locale: locale::get_locale(None),
            file_list_ui: files,
            updates: updates::Updates::new(),
        }
    }
}
impl eframe::App for MyApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        #[cfg(windows)]
        window_state::remember(self.file_list_ui.preview.parent);
        self.updates.on_exit();
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(windows)]
        window_state::remember(self.file_list_ui.preview.parent);
        appearance::sync(ctx);
        self.updates.tick(ctx);
        let busy = logic::task_running();
        let old = self.active;
        if !busy {
            if let Some(path) =
                ctx.input(|i| i.raw.dropped_files.first().and_then(|x| x.path.clone()))
            {
                if let Some(tab) = self.file_list_ui.dropped(path) {
                    self.active = tab;
                }
            }
        }
        if !busy && ctx.input(|i| i.modifiers.ctrl || i.modifiers.alt) {
            for i in 0..TABS.len() {
                if let Some(k) = egui::Key::from_name(&(i + 1).to_string()) {
                    if ctx.input(|inp| inp.key_pressed(k)) {
                        self.active = i;
                    }
                }
            }
        }
        let panel = ctx.style().visuals.panel_fill;
        let color = terminal::edge(ctx);
        let frame = egui::Frame::new()
            .fill(panel)
            .inner_margin(egui::Margin::symmetric(18, 13))
            .outer_margin(egui::Margin::same(7))
            .stroke(egui::Stroke::new(1.0_f32, color));
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            let version_clicked = terminal::header(ui, !busy, self.updates.hint()).clicked();
            if version_clicked {
                self.active = TABS.iter().position(|t| *t == "about").unwrap();
                self.updates.version_click(ctx);
            }
            terminal::rule(ui);
            ui.add_enabled_ui(!busy, |ui| {
                egui::ScrollArea::horizontal()
                    .id_salt("tabs")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            // Keep the utility tabs together at the right edge in the standard English layout.
                            for (index, key) in TABS.iter().enumerate() {
                                let title =
                                    locale::get_message(&self.locale, key, None).to_uppercase();
                                let button = terminal::button(ui, &title, index == self.active)
                                    .on_hover_text(format!("Ctrl + {}", index + 1));
                                if button.clicked() {
                                    self.active = index;
                                }
                                if index == 4 {
                                    let trailing = if self.active > 4 { 270. } else { 250. };
                                    ui.add_space(
                                        (ctx.screen_rect().width()
                                            - ui.cursor().min.x
                                            - trailing
                                            - 64.)
                                            .max(4.),
                                    );
                                    ui.colored_label(terminal::muted(ui), "//");
                                    ui.add_space(4.);
                                }
                            }
                        });
                    });
            });
            if let Some(tag) = self.updates.notice() {
                if !matches!(TABS[self.active], "settings" | "about")
                    && ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(format!("Update {tag}  //  Details")),
                        )
                        .clicked()
                {
                    self.active = TABS.iter().position(|t| *t == "about").unwrap();
                }
            }
            if old != self.active {
                self.file_list_ui.preview.leave();
                config::set_config_value("tab", TABS[self.active].into());
                if old == 5 {
                    self.file_list_ui.invalidate();
                }
            }
            ui.add_space(2.);
            let mut tab = TABS[self.active].to_owned();
            let mut viewer = TabViewer {
                updates: &mut self.updates,
                locale: &mut self.locale,
                file_list_ui: &mut self.file_list_ui,
            };
            let height = (ui.available_height() - 47.).max(1.);
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_min_height(height);
                    if tab == "settings" || tab == "about" {
                        let mut scroll = egui::ScrollArea::vertical()
                            .id_salt(&tab)
                            .auto_shrink(false);
                        if version_clicked {
                            scroll = scroll.vertical_scroll_offset(0.);
                        }
                        scroll.show(ui, |ui| {
                            ui.add_enabled_ui(!busy, |ui| viewer.ui(ui, &mut tab));
                        });
                    } else {
                        viewer.ui(ui, &mut tab);
                    }
                },
            );
            terminal::footer(ui);
        });
        if busy || logic::get_list_task_running() || logic::get_request_repaint() {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
    }
}
pub fn run_gui() {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1150., 720.])
            .with_min_inner_size([840., 548.])
            .with_app_id("MerrickBro.RoExtract")
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/glyph.png"))
                    .expect("embedded icon"),
            ),
        ..Default::default()
    };
    if let Err(error) = eframe::run_native(
        "Merrick's RoExtract",
        options,
        Box::new(|cc| Ok(Box::new(MyApp::new(cc)))),
    ) {
        log_critical!("GUI failed: {}", error);
    }
}
