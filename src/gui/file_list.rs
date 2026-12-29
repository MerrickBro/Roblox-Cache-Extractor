use super::{library::Library, preview, shortcuts, terminal};
use crate::{
    config, gui, locale,
    logic::{self, AssetInfo},
};
use egui::{Color32, TextureHandle};
// Used for functionality
use fluent_bundle::{FluentBundle, FluentResource};
use native_dialog::{DialogBuilder, MessageLevel};
use std::num::NonZero;
use std::{
    sync::{Arc, LazyLock, Mutex},
    thread,
    time::Duration,
};

static ASSETS_LOADING: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(Vec::new()));

fn double_click(
    asset: logic::AssetInfo,
    swapping: &mut bool,
    copying: &mut bool,
    swapping_asset: &mut Option<logic::AssetInfo>,
) {
    if *copying {
        if swapping_asset.is_none() {
            *swapping_asset = Some(asset);
        } else {
            logic::copy_assets(swapping_asset.clone().unwrap(), asset);
        }
    } else if *swapping {
        if swapping_asset.is_none() {
            *swapping_asset = Some(asset);
        } else {
            logic::swap_assets(swapping_asset.clone().unwrap(), asset);
            *swapping_asset = None;
            *swapping = false
        }
    } else {
        let temp_dir = logic::get_temp_dir();
        let alias = config::get_asset_alias(&asset.name);
        let destination = temp_dir.join(logic::safe_name(&alias));
        match logic::extract_to_file(asset, destination.clone(), true) {
            Ok(new_destination) => match open::that(new_destination) {
                Ok(()) => (),
                Err(err) => {
                    logic::update_status(locale::get_message(
                        &locale::get_locale(None),
                        "failed-opening-file",
                        None,
                    ));
                    log_error!("Failed opening file: {}", err)
                }
            },
            Err(e) => {
                logic::update_status(locale::get_message(
                    &locale::get_locale(None),
                    "failed-opening-file",
                    None,
                ));
                log_error!("Failed opening file: {}", e)
            }
        }
    }
}

fn extract_all_of_type(category: logic::Category, locale: &FluentBundle<Arc<FluentResource>>) {
    let mut no = logic::get_list_task_running();

    // Confirmation dialog, the program is still listing files
    if no {
        // NOT result, will become false if user clicks yes
        no = !DialogBuilder::message()
            .set_level(MessageLevel::Info)
            .set_title(locale::get_message(
                locale,
                "confirmation-filter-confirmation-title",
                None,
            ))
            .set_text(locale::get_message(
                locale,
                "confirmation-filter-confirmation-description",
                None,
            ))
            .confirm()
            .show()
            .unwrap();
    }

    // The user either agreed or the program is not listing files
    if !no {
        let option_path = config::choose_export_folder();

        // If the user provides a directory, the program will extract the assets to that directory
        if let Some(path) = option_path {
            logic::extract_dir(
                path,
                category,
                false,
                config::get_config_bool("use_alias").unwrap_or(true),
            );
        }
    }
}
fn toggle_swap(
    swapping: &mut bool,
    swapping_asset: &mut Option<AssetInfo>,
    locale: &FluentBundle<Arc<FluentResource>>,
) {
    let mut warning_acknowledged = config::get_config_bool("ban-warning-ack").unwrap_or(false);

    if !warning_acknowledged {
        warning_acknowledged = DialogBuilder::message()
            .set_level(MessageLevel::Info)
            .set_title(locale::get_message(
                locale,
                "confirmation-ban-warning-title",
                None,
            ))
            .set_text(locale::get_message(
                locale,
                "confirmation-ban-warning-description",
                None,
            ))
            .confirm()
            .show()
            .unwrap();
    }

    if warning_acknowledged {
        config::set_config_value("ban-warning-ack", warning_acknowledged.into());
        if *swapping {
            *swapping_asset = None;
        }
        *swapping = !*swapping;
    }
}

pub(super) fn extract_file_button(asset: logic::AssetInfo) {
    let alias = config::get_asset_alias(&asset.name);
    if let Some(destination) = config::export_dialog()
        .set_filename(&logic::safe_name(&alias))
        .save_single_file()
        .show()
        .unwrap()
    {
        if let Some(dir) = destination.parent() {
            config::set_config_value("last_export_folder", dir.to_string_lossy().as_ref().into());
        }
        match logic::extract_to_file(asset, destination, false) {
            Ok(path) => logic::update_status(format!(
                "Saved {}",
                path.file_name().unwrap_or_default().to_string_lossy()
            )),
            Err(e) => log_critical!("{}", e),
        }
    }
}

fn load_asset_image(asset: AssetInfo, ctx: egui::Context) -> Option<TextureHandle> {
    let key = format!(
        "cache:{}:{}:{}:{}:{:?}",
        asset.from_sql, asset.from_file, asset.name, asset._size, asset.last_modified
    );
    let existing = gui::IMAGES.lock().unwrap().get(&key).cloned();
    if let Some(texture) = existing {
        Some(texture)
    } else {
        {
            let mut assets_loading = ASSETS_LOADING.lock().unwrap(); // Default to 2 CPU threads
            if assets_loading.contains(&asset.name)
                || assets_loading.len()
                    >= thread::available_parallelism()
                        .unwrap_or(NonZero::new(2).unwrap())
                        .into()
            {
                return None; // Don't load multiple at a time or more than CPU threads
            }
            assets_loading.push(asset.name.clone());
        }
        thread::spawn(move || {
            match logic::extract_asset_to_bytes(asset.clone()) {
                Ok(bytes) => {
                    match gui::load_image(&key, bytes.as_slice(), ctx.clone()) {
                        Ok(_) => {
                            ctx.request_repaint();
                            let mut assets_loading = ASSETS_LOADING.lock().unwrap();
                            assets_loading.retain(|x| x != &asset.name); // Remove the asset from the loading set
                        }
                        Err(e) => {
                            log_warn!(
                                "Failed to load {} as image, cooldown for 1000 ms ({})",
                                asset.name,
                                e
                            );
                            thread::sleep(Duration::from_millis(1000));
                            let mut assets_loading = ASSETS_LOADING.lock().unwrap();
                            assets_loading.retain(|x| x != &asset.name); // Remove the asset from the loading set
                        }
                    }
                }
                Err(e) => {
                    log_error!("Unable read file, 1000 ms cooldown: {}", e);
                    thread::sleep(Duration::from_millis(1000));
                    let mut assets_loading = ASSETS_LOADING.lock().unwrap();
                    assets_loading.retain(|x| x != &asset.name); // Remove the asset from the loading set
                }
            }
        });
        None
    }
}

fn clear_cache(locale: &FluentBundle<Arc<FluentResource>>) {
    // Confirmation dialog
    let yes = DialogBuilder::message()
        .set_level(MessageLevel::Info)
        .set_title(locale::get_message(
            locale,
            "confirmation-clear-cache-title",
            None,
        ))
        .set_text(locale::get_message(
            locale,
            "confirmation-clear-cache-description",
            None,
        ))
        .confirm()
        .show()
        .unwrap();

    if yes {
        logic::clear_cache();
    }
}

fn toggle_swap_or_copy(
    swapping_or_copying: &mut bool,
    swapping_asset: &mut Option<AssetInfo>,
    locale: &FluentBundle<Arc<FluentResource>>,
) {
    let mut warning_acknowledged = config::get_config_bool("ban-warning-ack").unwrap_or(false);

    if !warning_acknowledged {
        warning_acknowledged = DialogBuilder::message()
            .set_level(MessageLevel::Info)
            .set_title(locale::get_message(
                locale,
                "confirmation-ban-warning-title",
                None,
            ))
            .set_text(locale::get_message(
                locale,
                "confirmation-ban-warning-description",
                None,
            ))
            .confirm()
            .show()
            .unwrap();
    }

    if warning_acknowledged {
        config::set_config_value("ban-warning-ack", warning_acknowledged.into());
        if *swapping_or_copying {
            *swapping_asset = None;
        }
        *swapping_or_copying = !*swapping_or_copying;
    }
}

fn format_size(bytes: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut i = 0;
    let mut n = bytes as f64;
    while n >= 1024. && i + 1 < units.len() {
        n /= 1024.;
        i += 1;
    }
    if i == 0 {
        format!("{bytes} B")
    } else {
        format!("{n:.1} {}", units[i])
    }
}
pub(super) fn source(a: &AssetInfo) -> &'static str {
    if a.from_sql {
        "DATABASE"
    } else if a.from_rbx_storage {
        "RBX-STORAGE"
    } else if a.category == logic::Category::Music {
        "SOUNDS"
    } else {
        "HTTP"
    }
}
fn modified(a: &AssetInfo) -> String {
    a.last_modified
        .map(|time| {
            chrono::DateTime::<chrono::Local>::from(time)
                .format("%y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "--".into())
}
pub struct FileListUi {
    pub preview: preview::Preview,
    library: Library,
    dropped: Option<(std::path::PathBuf, AssetInfo)>,
    selected: Option<usize>, // Used for storing selected state to retain keyboard navigation as seen in the tkinter version
    current_tab: Option<String>, // Allows for detecting when the user changes tabs to refresh automatically
    renaming: bool,
    filtered_revision: Option<u64>,
    search_query: String,
    swapping: bool,
    swapping_asset: Option<logic::AssetInfo>,
    asset_context_menu_open: Option<usize>,
    copying: bool,
    pub locale: FluentBundle<Arc<FluentResource>>,
}
impl FileListUi {
    fn handle_text_edit(&mut self, ui: &mut egui::Ui, alias: &str, file_name: &str) {
        let mut mutable_name = alias.to_string();
        let response = egui::TextEdit::singleline(&mut mutable_name)
            .desired_width(ui.available_width().min(340.))
            .hint_text(file_name)
            .show(ui)
            .response;

        if mutable_name != alias {
            config::set_asset_alias(file_name, &mutable_name);
        }

        if response.lost_focus() {
            self.renaming = false;
            self.filtered_revision = None;
            if mutable_name.is_empty() {
                config::set_asset_alias(file_name, file_name); // Set it to file name if blank
            }
        } else {
            response.request_focus(); // Request focus if it hasn't lost focus
        }
    }

    fn asset_buttons(
        &mut self,
        ui: &mut egui::Ui,
        category: logic::Category,
        focus_search_box: &mut bool,
        asset: Option<AssetInfo>,
    ) {
        if let Some(asset) = asset.clone() {
            if ui.button("Toggle favorite").clicked() {
                self.library.favorite();
                self.asset_context_menu_open = None;
            }
            if self.library.marked.len() > 1
                && ui
                    .button(format!("Export selected ({})", self.library.marked.len()))
                    .clicked()
            {
                self.library.export();
                self.asset_context_menu_open = None;
            }
            if ui
                .button(locale::get_message(&self.locale, "button-open", None))
                .clicked()
            {
                double_click(
                    asset.clone(),
                    &mut self.swapping,
                    &mut self.copying,
                    &mut self.swapping_asset,
                );
                self.asset_context_menu_open = None;
            }
            if ui
                .button(locale::get_message(
                    &self.locale,
                    "button-extract-file",
                    None,
                ))
                .clicked()
            {
                extract_file_button(asset);
                self.asset_context_menu_open = None;
            }
        }
        if ui
            .button(locale::get_message(&self.locale, "button-search", None))
            .clicked()
        {
            *focus_search_box = true;
            self.asset_context_menu_open = None;
        }

        if asset.is_some()
            && ui
                .button(locale::get_message(&self.locale, "button-rename", None))
                .clicked()
        {
            // Rename button
            self.renaming = self.selected.is_some() && !self.renaming;
            self.asset_context_menu_open = None;
        }

        if ui
            .button(locale::get_message(
                &self.locale,
                "button-clear-cache",
                None,
            ))
            .clicked()
        {
            clear_cache(&self.locale);
            self.asset_context_menu_open = None;
        }

        if ui
            .button(locale::get_message(
                &self.locale,
                "button-extract-type",
                None,
            ))
            .clicked()
        {
            extract_all_of_type(category, &self.locale);
            self.asset_context_menu_open = None;
        }
        if ui
            .button(locale::get_message(&self.locale, "button-refresh", None))
            .clicked()
        {
            logic::refresh(category, false, false);
            self.asset_context_menu_open = None;
        }
        if ui
            .button(locale::get_message(&self.locale, "button-swap", None))
            .clicked()
        {
            toggle_swap(&mut self.swapping, &mut self.swapping_asset, &self.locale);
            self.asset_context_menu_open = None;

            if let Some(n) = asset.clone() {
                self.swapping_asset = Some(n);
            } else {
                self.swapping_asset = None;
            }
        }
        if ui
            .button(locale::get_message(&self.locale, "button-copy", None))
            .clicked()
        {
            toggle_swap(&mut self.copying, &mut self.swapping_asset, &self.locale);
            self.asset_context_menu_open = None;

            if let Some(n) = asset.clone() {
                self.swapping_asset = Some(n);
            } else {
                self.swapping_asset = None;
            }
        }

        if category == logic::Category::Images {
            let message = if config::get_config_bool("display_image_preview").unwrap_or(false) {
                locale::get_message(&self.locale, "button-disable-display-image-preview", None)
            } else {
                locale::get_message(&self.locale, "button-display-image-preview", None)
            };

            if ui.button(message).clicked() {
                config::set_config_value(
                    "display_image_preview",
                    (!config::get_config_bool("display_image_preview").unwrap_or(false)).into(),
                );
                self.asset_context_menu_open = None;
            }
        }
    }

    // Function to handle asset response within asset list
    fn handle_asset_response(
        &mut self,
        response: egui::Response,
        visuals: &egui::Visuals,
        is_selected: bool,
        i: usize,
        scroll_to: Option<usize>,
        navigation_accepted: &mut bool,
        focus_search_box: &mut bool,
        asset: AssetInfo,
    ) -> (Color32, Color32) {
        // Highlight the background when selected
        let background_colour = if is_selected {
            visuals.selection.bg_fill // Primary colour
        } else {
            Color32::TRANSPARENT // No background colour
        };

        // Make the text have more contrast when selected
        let text_colour = if is_selected {
            visuals.strong_text_color() // Brighter
        } else {
            visuals.text_color() // Normal
        };

        // Handle the click/double click
        let response = response.on_hover_text(format!(
            "{}\n{}\n{}  //  {}  //  {}",
            config::get_asset_alias(&asset.name),
            asset.name,
            source(&asset),
            format_size(asset._size),
            modified(&asset)
        ));
        if response.clicked() || response.secondary_clicked() {
            response.ctx.request_repaint();
        }
        if response.clicked() && !self.renaming {
            let m = response.ctx.input(|i| i.modifiers);
            self.library.select(i, m.ctrl, m.shift, &mut self.selected);
        }

        if response.secondary_clicked() {
            if !self.library.marked.contains(&i) {
                self.library.select(i, false, false, &mut self.selected);
            }
            self.selected = Some(i);
            self.asset_context_menu_open = Some(i);
        }

        if let Some(asset_context_menu_open) = self.asset_context_menu_open {
            if asset_context_menu_open == i && !logic::task_running() {
                response.context_menu(|ui| {
                    self.asset_buttons(ui, asset.category, focus_search_box, Some(asset.clone()));
                });
            }
        }

        if response.double_clicked()
            && !response
                .ctx
                .input(|i| i.modifiers.ctrl || i.modifiers.shift)
            && !logic::task_running()
        {
            if preview::audio(asset.category)
                && self.preview.visible
                && !self.copying
                && !self.swapping
            {
                self.preview.trigger = true;
                response.ctx.request_repaint();
            } else {
                double_click(
                    asset,
                    &mut self.swapping,
                    &mut self.copying,
                    &mut self.swapping_asset,
                );
            }
        }
        // Handle keyboard scrolling
        if scroll_to == Some(i) {
            *navigation_accepted = true;
            response.scroll_to_me(Some(egui::Align::Center)) // Align to center to prevent scrolling off the edge
        }

        (background_colour, text_colour)
    }

    pub fn dropped(&mut self, path: std::path::PathBuf) -> Option<usize> {
        let name = path.file_name()?.to_string_lossy().to_string();
        let mut target = 2;
        self.dropped = None;
        if path.is_dir() && name.eq_ignore_ascii_case("rbx-storage") {
            config::set_config_value(
                "rbx_storage_directory",
                path.to_string_lossy().as_ref().into(),
            );
            logic::rbx_storage_directory::set_rbx_storage_dir(Some(path));
        } else if path.is_dir() {
            let folder = if matches!(name.to_lowercase().as_str(), "http" | "sounds") {
                if name.eq_ignore_ascii_case("sounds") {
                    target = 0;
                }
                path.parent()?.to_path_buf()
            } else {
                path
            };
            if !folder.join("http").is_dir() && !folder.join("sounds").is_dir() {
                logic::update_status(
                    "Drop a Roblox cache folder, http, sounds, rbx-storage or a cached file."
                        .into(),
                );
                return None;
            }
            if !folder.join("http").is_dir() {
                target = 0;
            }
            config::set_config_value("cache_directory", folder.to_string_lossy().as_ref().into());
            logic::cache_directory::set_cache_directory(folder);
        } else if path.is_file() {
            use std::io::Read;
            let mut bytes = [0; 2048];
            let n = std::fs::File::open(&path)
                .and_then(|mut f| f.read(&mut bytes))
                .ok()?;
            let kind = if bytes.starts_with(b"ID3")
                || (bytes[0] == 255
                    && bytes[1] & 0xe0 == 0xe0
                    && name.to_lowercase().ends_with(".mp3"))
            {
                logic::Category::Sounds
            } else {
                logic::determine_category(&bytes[..n])
            };
            target = match kind {
                logic::Category::Sounds | logic::Category::Music => {
                    if path.parent()?.ends_with("sounds") {
                        0
                    } else {
                        1
                    }
                }
                logic::Category::Images => 2,
                logic::Category::Rbxm => 3,
                logic::Category::Ktx => 4,
                _ => {
                    logic::update_status(
                        "Unsupported file. Drop a cached image, sound, model or texture.".into(),
                    );
                    return None;
                }
            };
            let meta = path.metadata().ok()?;
            if meta.len() > 128 * 1024 * 1024 {
                logic::update_status("Dropped files are limited to 128 MB.".into());
                return None;
            }
            let category = if target == 0 {
                logic::Category::Music
            } else {
                kind
            };
            self.dropped = Some((
                path,
                AssetInfo {
                    name,
                    category,
                    _size: meta.len(),
                    last_modified: meta.modified().ok(),
                    from_file: false,
                    from_sql: false,
                    from_rbx_storage: false,
                },
            ));
            self.invalidate();
            return Some(target);
        } else {
            return None;
        }
        self.invalidate();
        config::set_config_value("search", "".into());
        self.search_query.clear();
        Some(target)
    }
    pub fn invalidate(&mut self) {
        self.preview.leave();
        self.library.reset();
        self.current_tab = None;
        self.filtered_revision = None;
        self.selected = None;
        self.renaming = false;
        self.asset_context_menu_open = None;
    }
    pub fn ui(&mut self, tab: String, ui: &mut egui::Ui) {
        let category = match tab.as_str() {
            "music" => logic::Category::Music,
            "sounds" => logic::Category::Sounds,
            "images" => logic::Category::Images,
            "ktx-files" => logic::Category::Ktx,
            "rbxm-files" => logic::Category::Rbxm,
            _ => logic::Category::All,
        };

        if self
            .dropped
            .as_ref()
            .is_some_and(|(_, a)| a.category != category)
        {
            self.dropped = None;
        }
        if let Some((path, item)) = &self.dropped {
            if self.current_tab.is_none() {
                self.preview.enter(category);
                self.preview.visible = true;
                self.current_tab = Some(tab);
            }
            let close = ui
                .horizontal(|ui| {
                    let close = ui.button("BACK TO CACHE").clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape));
                    ui.colored_label(terminal::accent(ui), "DROPPED FILE");
                    ui.label(format_size(item._size));
                    close
                })
                .inner;
            if close {
                self.dropped = None;
                self.invalidate();
                ui.ctx().request_repaint();
                return;
            }
            if self.preview.supported(category) || category == logic::Category::Images {
                self.preview
                    .panel(ui, Some(item), category, &self.locale, true, Some(path));
            } else {
                ui.label("Install Model-Viewer to preview this file. RBXM also needs its Roblox expansion.");
            }
            ui.heading(&item.name);
            ui.label(path.to_string_lossy().as_ref());
            ui.label("Local preview only. Drop another file or press Esc to return to the cache.");
            return;
        }
        if self.current_tab.as_ref() != Some(&tab) {
            self.invalidate();
            self.current_tab = Some(tab.clone());
            self.preview.enter(category);
            logic::refresh(category, false, false);
        }
        let mut focus_search_box = false;
        let mut refresh = false;
        let mut changed = false;
        let mut typing = false;
        let mut previews = category == logic::Category::Images
            && config::get_config_bool("display_image_preview").unwrap_or(false);
        let busy = logic::task_running();
        ui.horizontal(|ui| {
            ui.label("SEARCH");
            let reserve = if self.preview.supported(category) {
                303.
            } else if category == logic::Category::Images {
                301.
            } else {
                197.
            };
            let width = (ui.available_width() - reserve).max(140.);
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.search_query)
                    .id(egui::Id::new("asset-filter"))
                    .margin(egui::Margin::symmetric(9, 6))
                    .desired_width(width)
                    .hint_text(format!(
                        "File name or alias   [{}]",
                        shortcuts::label("find")
                    )),
            );
            if !self.renaming
                && (!response.has_focus() || shortcuts::label("find") == "Ctrl+F")
                && shortcuts::pressed(ui, "find")
            {
                response.request_focus();
            }
            typing = response.has_focus() || response.lost_focus();
            changed = response.changed();
            if ui
                .add_enabled(!self.search_query.is_empty(), egui::Button::new("CLEAR"))
                .clicked()
                || (typing && ui.input(|i| i.key_pressed(egui::Key::Escape)))
            {
                self.search_query.clear();
                changed = true;
            }
            if ui
                .add_enabled(!busy, egui::Button::new("REFRESH"))
                .on_hover_text(shortcuts::label("refresh"))
                .clicked()
            {
                refresh = true;
            }
            if self.preview.supported(category)
                && ui
                    .checkbox(
                        &mut self.preview.visible,
                        preview::phrase(&self.locale, "preview-toggle"),
                    )
                    .changed()
            {
                config::set_config_value(preview::setting(category), self.preview.visible.into());
                if !self.preview.visible {
                    self.preview.leave();
                }
            }
            if category == logic::Category::Images
                && ui.checkbox(&mut previews, "PREVIEWS").changed()
            {
                config::set_config_value("display_image_preview", previews.into());
            }
        });
        if !busy
            && (refresh
                || (!self.renaming
                    && (!typing || shortcuts::label("refresh").starts_with("F"))
                    && shortcuts::pressed(ui, "refresh")))
        {
            self.library.clear();
            self.selected = None;
            self.renaming = false;
            self.preview.reset();
            self.filtered_revision = None;
            logic::refresh(category, false, false);
        }
        if changed {
            self.library.clear();
            self.selected = None;
            self.renaming = false;
            self.asset_context_menu_open = None;
            self.filtered_revision = None;
            config::set_config_value("search", self.search_query.clone().into());
        }
        let scanning = logic::get_list_task_running();
        let keys = !busy && !typing && !self.renaming;
        let can_watch = !busy
            && !self.renaming
            && !self.swapping
            && !self.copying
            && !egui::Popup::is_any_open(ui.ctx());
        ui.add_enabled_ui(!busy, |ui| {
            self.library
                .controls(ui, category, &mut self.selected, can_watch, keys)
        });
        let revision = logic::revision();
        let all = logic::get_file_list();
        let total = all.len();
        if self.library.rebuild(
            &all,
            &self.search_query,
            self.filtered_revision != Some(revision),
            &mut self.selected,
        ) {
            self.filtered_revision = Some(revision);
            self.asset_context_menu_open = None;
        }
        let file_list = self.library.files.clone();
        let num = file_list.len();
        if self.selected.is_some_and(|i| i >= num) {
            self.selected = None;
            self.renaming = false;
        }
        let selected_index = self.selected;
        let selected = self.selected.and_then(|i| file_list.get(i)).cloned();
        let mut extract_type = false;
        ui.horizontal(|ui| {
            ui.colored_label(
                terminal::accent(ui),
                if num == total {
                    if total == 1 {
                        preview::phrase(&self.locale, "single-file")
                    } else {
                        format!("{total} FILES")
                    }
                } else {
                    format!("{num} / {total} FILES")
                },
            );
            if config::get_config_bool("use_topbar_buttons").unwrap_or(true) && !busy {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled_ui(!busy && !scanning && total > 0, |ui| {
                        if terminal::button(ui, &format!("EXTRACT ALL ({total})"), true)
                            .on_hover_text(format!(
                                "{}  //  Extract this entire category, including hidden files",
                                shortcuts::label("all")
                            ))
                            .clicked()
                        {
                            extract_type = true;
                        }
                    });
                    if ui
                        .add_enabled(
                            !busy && selected.is_some(),
                            egui::Button::new(if self.library.marked.len() > 1 {
                                format!("EXPORT ({})", self.library.marked.len())
                            } else {
                                "EXTRACT FILE".into()
                            }),
                        )
                        .on_hover_text(shortcuts::label("export"))
                        .clicked()
                    {
                        self.library.export();
                    }
                    ui.menu_button("ACTIONS", |ui| {
                        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                            self.asset_buttons(
                                ui,
                                category,
                                &mut focus_search_box,
                                selected.clone(),
                            );
                        });
                    });
                });
            }
        });
        if extract_type
            || (!typing
                && !self.renaming
                && !busy
                && !scanning
                && total > 0
                && shortcuts::pressed(ui, "all"))
        {
            extract_all_of_type(category, &self.locale);
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.swapping_asset = None;
            self.copying = false;
            self.swapping = false;
            self.renaming = false;
        }
        if file_list.is_empty() {
            self.preview.reset();
            let h = ui.available_height();
            ui.vertical_centered(|ui| {
                ui.add_space(((h - 158.) / 2.).max(0.));
                if let Ok(texture) = gui::load_image(
                    "brand:glyph",
                    include_bytes!("../../assets/glyph.png"),
                    ui.ctx().clone(),
                ) {
                    ui.add(egui::Image::new(&texture).fit_to_exact_size(egui::vec2(56., 56.)));
                }
                if scanning {
                    ui.heading("Scanning the local cache...");
                } else if total > 0 {
                    ui.heading("No matching files");
                    ui.label("Try another file name or clear the search.");
                } else {
                    ui.heading(locale::get_message(&self.locale, "empty-state-title", None));
                    ui.label(locale::get_message(
                        &self.locale,
                        "empty-state-description",
                        None,
                    ));
                    ui.colored_label(
                        terminal::muted(ui),
                        "You can also choose a cache folder in Settings.",
                    );
                }
            });
            return;
        }
        if !typing && !busy && !self.renaming {
            // Handle key shortcuts here
            if shortcuts::pressed(ui, "rename") {
                // Rename hotkey (F2)
                self.renaming = self.selected.is_some() && !self.renaming;
            }
            if ui.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::D)) {
                // Swap (Ctrl+D)
                toggle_swap_or_copy(&mut self.swapping, &mut self.swapping_asset, &self.locale);
                if let Some(i) = self.selected {
                    self.swapping_asset = file_list.get(i).cloned();
                } else {
                    self.swapping_asset = None;
                }
            }
            if shortcuts::pressed(ui, "export") {
                self.library.export();
            }

            // Shortcuts to deactivate during text entry
            if !self.renaming {
                if ui.input(|i| i.key_pressed(egui::Key::Delete)) {
                    // Clear cache (del)
                    clear_cache(&self.locale);
                }

                if ui.input(|inp| inp.events.iter().any(|ev| matches!(ev, egui::Event::Copy))) {
                    // https://github.com/emilk/egui/issues/4065#issuecomment-2071047410
                    // Copy (Ctrl+C)
                    toggle_swap_or_copy(&mut self.copying, &mut self.swapping_asset, &self.locale);
                    if let Some(i) = self.selected {
                        self.swapping_asset = file_list.get(i).cloned();
                    } else {
                        self.swapping_asset = None;
                    }
                }
            }
        }
        let mut scroll_to: Option<usize> = None; // This is reset every frame, so it doesn't constantly scroll to the same label
        let mut none_selected: bool = false; // Used to scroll to the first value shown when none is selected

        if !self.renaming && !typing && !busy {
            // If the user presses up, decrement the selected value
            if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                if let Some(selected) = self.selected {
                    if selected > 0 {
                        // Check if it is larger than 0 otherwise it'll attempt to select non-existant labels
                        self.library.select(
                            selected - 1,
                            false,
                            ui.input(|i| i.modifiers.shift),
                            &mut self.selected,
                        );
                        scroll_to = Some(selected - 1); // This is also set to the same number, allowing for auto scrolling
                    }
                } else {
                    none_selected = true // Select the first visible entry
                }
            }

            // If the user presses down, increment the selected value
            if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                if let Some(selected) = self.selected {
                    if selected < file_list.len() - 1 {
                        // Stop it from overflowing otherwise it'll attempt to select non-existant labels
                        self.library.select(
                            selected + 1,
                            false,
                            ui.input(|i| i.modifiers.shift),
                            &mut self.selected,
                        );
                        scroll_to = Some(selected + 1); // This is also set to the same number, allowing for auto scrolling
                    }
                } else {
                    none_selected = true // Select the first visible entry
                }
            }

            // Allow the user to confirm with enter
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                if let Some(selected) = self.selected {
                    // Get file name after getting the selected value
                    if let Some(asset) = file_list.get(selected) {
                        double_click(
                            asset.clone(),
                            &mut self.swapping,
                            &mut self.copying,
                            &mut self.swapping_asset,
                        );
                    }
                }
            }
        }

        let mut navigation_accepted: bool = false; // Used to check if the selected label is available to accept the keyboard navigation

        if self.swapping {
            if self.swapping_asset.as_ref().is_none() {
                ui.heading(locale::get_message(&self.locale, "swap-choose-file", None));
            } else {
                let mut args = fluent_bundle::FluentArgs::new();
                args.set(
                    "asset",
                    config::get_asset_alias(&self.swapping_asset.as_ref().unwrap().name),
                );
                ui.heading(locale::get_message(&self.locale, "swap-with", Some(&args)));
            }
        }

        if self.copying {
            if self.swapping_asset.as_ref().is_none() {
                ui.heading(locale::get_message(&self.locale, "copy-choose-file", None));
            } else {
                let mut args = fluent_bundle::FluentArgs::new();
                args.set(
                    "asset",
                    config::get_asset_alias(&self.swapping_asset.as_ref().unwrap().name),
                );
                ui.heading(locale::get_message(
                    &self.locale,
                    "overwrite-with",
                    Some(&args),
                ));
            }
        }

        self.preview.panel(
            ui,
            self.selected.and_then(|i| file_list.get(i)),
            category,
            &self.locale,
            !typing && !self.renaming && !self.copying && !self.swapping,
            None,
        );
        let narrow = ui.available_width() < 804.;
        let source_x = if narrow { 0.50 } else { 0.46 };
        let hide_source = ui.available_width() < 508.;
        let display_image_preview = previews;
        let tile = config::get_config_u64("image_preview_size")
            .unwrap_or(128)
            .clamp(32, 512) as f32;
        let row_height = if previews { tile + 24. } else { 24. };
        let amount_per_row = if previews {
            ((ui.available_width() - 8.) / (tile + ui.spacing().item_spacing.x))
                .floor()
                .max(1.) as usize
        } else {
            1
        };
        let total_rows = file_list.len().div_ceil(amount_per_row);
        if !previews {
            let (r, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.), egui::Sense::hover());
            let mut draw = |x: f32, text: &str, sorts: (&str, &str), align: egui::Align2| {
                let active = self.library.order_is(sorts);
                let rect = ui.painter().text(
                    egui::pos2(x, r.center().y),
                    align,
                    text,
                    egui::TextStyle::Button.resolve(ui.style()),
                    if active {
                        terminal::accent(ui)
                    } else {
                        terminal::muted(ui)
                    },
                );
                let response = ui
                    .interact(
                        rect.expand(2.),
                        ui.id().with(("sort", text)),
                        egui::Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(format!("Sort by {}", text.to_lowercase()));
                if response.clicked() {
                    self.library.toggle_sort(sorts);
                }
            };
            draw(
                r.left() + 9.,
                "FILE NAME  /  ALIAS",
                ("Name A-Z", "Name Z-A"),
                egui::Align2::LEFT_CENTER,
            );
            if !hide_source {
                draw(
                    r.left() + r.width() * source_x,
                    "SOURCE",
                    ("Source", "Source"),
                    egui::Align2::LEFT_CENTER,
                );
            }
            if !narrow {
                draw(
                    r.left() + r.width() * 0.635,
                    "MODIFIED",
                    ("Newest", "Oldest"),
                    egui::Align2::LEFT_CENTER,
                );
            }
            draw(
                r.right() - 16.,
                "SIZE",
                ("Largest", "Smallest"),
                egui::Align2::RIGHT_CENTER,
            );
        }
        terminal::rule(ui);
        // File list for assets
        egui::ScrollArea::vertical()
            .id_salt((&tab, previews))
            .auto_shrink(false)
            .show_rows(ui, row_height, total_rows, |ui, row_range| {
                if display_image_preview {
                    for row_idx in row_range {
                        ui.horizontal(|ui| {
                            for amount in 0..amount_per_row {
                                let i = (row_idx * amount_per_row) + amount;
                                if let Some(asset) = file_list.get(i) {
                                    let file_name = &asset.name;
                                    let alias = config::get_asset_alias(file_name);

                                    let is_selected = if none_selected {
                                        // Selecting the very first causes some issues
                                        self.library.select(i, false, false, &mut self.selected); // If there is none selected, Set selected and return true
                                        none_selected = false; // Will select everything if this is not set to false immediately
                                        true
                                    } else {
                                        self.library.marked.contains(&i) // Check if this current one is selected
                                    };

                                    // Draw the text
                                    if self.selected == Some(i) && self.renaming {
                                        self.handle_text_edit(ui, &alias, file_name);
                                    // Allow user to edit
                                    } else {
                                        let desired_size = egui::vec2(tile, row_height); // Set height to the text style height
                                        let (rect, response) = ui.allocate_exact_size(
                                            desired_size,
                                            egui::Sense::click(),
                                        );

                                        ui.painter().rect_filled(
                                            rect,
                                            0.,
                                            ui.visuals().extreme_bg_color,
                                        );
                                        // Only attempt to load if it's a real asset
                                        if asset.from_file | asset.from_sql | asset.from_rbx_storage
                                        {
                                            if let Some(texture) =
                                                load_asset_image(asset.clone(), ui.ctx().clone())
                                            {
                                                let dim = texture.size_vec2();
                                                let scaled = dim * (tile / dim.x.max(dim.y));
                                                let rect = egui::Rect::from_center_size(
                                                    rect.min + egui::vec2(tile * 0.5, tile * 0.5),
                                                    scaled,
                                                );
                                                egui::Image::new(&texture)
                                                    .maintain_aspect_ratio(true)
                                                    .max_height(row_height)
                                                    .paint_at(ui, rect);
                                            }
                                        }

                                        let visuals = ui.visuals();

                                        // Get colours and handle response
                                        let colours = self.handle_asset_response(
                                            response,
                                            visuals,
                                            is_selected,
                                            i,
                                            scroll_to,
                                            &mut navigation_accepted,
                                            &mut focus_search_box,
                                            asset.clone(),
                                        );

                                        let outline = if is_selected {
                                            terminal::accent(ui)
                                        } else {
                                            terminal::edge(ui.ctx())
                                        };
                                        let caption = egui::Rect::from_min_max(
                                            rect.min + egui::vec2(0., tile),
                                            rect.max,
                                        );
                                        ui.painter().rect_filled(
                                            caption,
                                            0.,
                                            if is_selected {
                                                colours.0
                                            } else {
                                                ui.visuals().faint_bg_color
                                            },
                                        );
                                        ui.painter().rect_stroke(
                                            rect,
                                            0.,
                                            egui::Stroke::new(1.0_f32, outline),
                                            egui::StrokeKind::Inside,
                                        );
                                        let mut job = egui::text::LayoutJob::simple_singleline(
                                            self.library.caption(asset, alias),
                                            egui::FontId::monospace(16.),
                                            colours.1,
                                        );
                                        job.wrap = egui::text::TextWrapping::truncate_at_width(
                                            (tile - 8.).max(1.),
                                        );
                                        let galley = ui.painter().layout_job(job);
                                        ui.painter().galley(
                                            caption.center() - galley.size() * 0.5,
                                            galley,
                                            colours.1,
                                        );
                                    }
                                }
                            }
                        });
                    }
                } else {
                    for i in row_range {
                        if let Some(asset) = file_list.get(i) {
                            let alias = config::get_asset_alias(&asset.name);
                            let is_selected = if none_selected {
                                self.selected = Some(i);
                                none_selected = false;
                                true
                            } else {
                                self.library.marked.contains(&i)
                            };

                            if self.selected == Some(i) && self.renaming {
                                self.handle_text_edit(ui, &alias, &asset.name);
                            } else {
                                let full_width = ui.available_width();
                                let desired_size = egui::vec2(full_width, row_height);
                                let (rect, response) =
                                    ui.allocate_exact_size(desired_size, egui::Sense::click());

                                let visuals = ui.visuals();
                                let colours = self.handle_asset_response(
                                    response,
                                    visuals,
                                    is_selected,
                                    i,
                                    scroll_to,
                                    &mut navigation_accepted,
                                    &mut focus_search_box,
                                    asset.clone(),
                                );

                                let text_colour = colours.1;
                                let background_colour = colours.0;

                                ui.painter().rect_filled(rect, 0.0, background_colour);

                                if !is_selected && i % 2 == 0 {
                                    ui.painter()
                                        .rect_filled(rect, 0., ui.visuals().faint_bg_color);
                                }
                                let pos = |a: f32| rect.left() + ui.available_width() * a;
                                let y = rect.center().y;
                                let font = egui::TextStyle::Body.resolve(ui.style());
                                let area = egui::Rect::from_min_max(
                                    rect.min,
                                    egui::pos2(
                                        if hide_source {
                                            rect.right() - 115.
                                        } else {
                                            pos(source_x) - 12.
                                        },
                                        rect.bottom(),
                                    ),
                                );
                                ui.painter()
                                    .with_clip_rect(area.intersect(ui.clip_rect()))
                                    .text(
                                        egui::pos2(rect.left() + 9., y),
                                        egui::Align2::LEFT_CENTER,
                                        self.library.caption(asset, alias),
                                        font.clone(),
                                        text_colour,
                                    );
                                let soft = terminal::muted(ui);
                                let paint = |x: f32, align: egui::Align2, s: &str, c: Color32| {
                                    ui.painter()
                                        .text(egui::pos2(x, y), align, s, font.clone(), c);
                                };
                                if !hide_source {
                                    paint(
                                        pos(source_x),
                                        egui::Align2::LEFT_CENTER,
                                        source(asset),
                                        soft,
                                    );
                                }
                                if !narrow {
                                    paint(
                                        pos(0.635),
                                        egui::Align2::LEFT_CENTER,
                                        &modified(asset),
                                        terminal::accent(ui),
                                    );
                                }
                                paint(
                                    rect.right() - 16.,
                                    egui::Align2::RIGHT_CENTER,
                                    &format_size(asset._size),
                                    soft,
                                );
                            }
                        }
                    }
                }
            });

        if focus_search_box {
            ui.memory_mut(|m| m.request_focus(egui::Id::new("asset-filter")));
        }
        if self.selected != selected_index && self.preview.supported(category) {
            ui.ctx().request_repaint();
        }
        if !navigation_accepted && scroll_to.is_some() {
            // If the keyboard navigation wasn't accepted and there is keyboard navigation then...
            self.library.clear();
            self.selected = None; // Set the selected to none, so it selects something on-screen
        }
    }
}

impl Default for FileListUi {
    fn default() -> Self {
        Self {
            preview: Default::default(),
            library: Default::default(),
            dropped: None,
            selected: None,
            current_tab: None,
            renaming: false,
            filtered_revision: None,
            search_query: config::get_config_string("search").unwrap_or_default(),
            swapping: false,
            swapping_asset: None,
            locale: locale::get_locale(None),
            asset_context_menu_open: None,
            copying: false,
        }
    }
}
