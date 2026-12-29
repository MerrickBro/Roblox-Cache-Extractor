#[cfg(windows)]
use super::model_preview;
use super::{
    audio_preview::{Clip, Player},
    terminal,
};
use crate::{
    config, locale,
    logic::{self, AssetInfo, Category},
};
use egui::{self, Ui};
use fluent_bundle::{FluentBundle, FluentResource};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};

struct ModelFile {
    description: Option<String>,
    path: PathBuf,
    opened: std::cell::Cell<bool>,
}
impl Drop for ModelFile {
    fn drop(&mut self) {
        // Keep an explicitly opened model until app exit for the standalone viewer.
        if !self.opened.get() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}
enum Media {
    Audio(Clip),
    Image(egui::TextureHandle),
    Model(ModelFile),
}
type Load = Result<Media, String>;
static SERIAL: AtomicU64 = AtomicU64::new(1);
pub struct Preview {
    pub parent: isize,
    pub viewer: Option<PathBuf>,
    pub visible: bool,
    current: Option<AssetInfo>,
    cancel: Arc<AtomicBool>,
    jobs: Option<mpsc::Receiver<Load>>,
    media: Option<Load>,
    #[cfg(windows)]
    host: Option<model_preview::Host>,
    player: Player,
    pub trigger: bool,
}
impl Default for Preview {
    fn default() -> Self {
        Self {
            parent: 0,
            viewer: None,
            visible: true,
            current: None,
            cancel: Default::default(),
            jobs: None,
            media: None,
            #[cfg(windows)]
            host: None,
            player: Default::default(),
            trigger: false,
        }
    }
}
pub fn audio(category: Category) -> bool {
    matches!(category, Category::Sounds | Category::Music)
}
pub fn setting(category: Category) -> &'static str {
    if audio(category) {
        "show_audio_preview"
    } else if category == Category::Ktx {
        "show_ktx_preview"
    } else {
        "show_model_preview"
    }
}
pub fn phrase(bundle: &FluentBundle<Arc<FluentResource>>, key: &str) -> String {
    if bundle.get_message(key).is_some() {
        locale::get_message(bundle, key, None)
    } else {
        ENGLISH.with(|en| locale::get_message(en, key, None))
    }
}
thread_local! {static ENGLISH:FluentBundle<Arc<FluentResource>>=locale::get_locale(Some("en-GB"));}
impl Preview {
    pub fn reset(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.jobs = None;
        self.current = None;
        self.media = None;
        self.trigger = false;
        self.player.stop();
        #[cfg(windows)]
        {
            self.host = None;
        }
    }
    pub fn leave(&mut self) {
        self.reset();
        self.player.close();
    }
    pub fn enter(&mut self, category: Category) {
        self.leave();
        self.visible = config::get_config_bool(setting(category)).unwrap_or(true);
        #[cfg(windows)]
        if matches!(category, Category::Rbxm | Category::Ktx) {
            self.viewer = model_preview::installed(category == Category::Rbxm);
        }
    }
    pub fn supported(&self, category: Category) -> bool {
        audio(category)
            || (matches!(category, Category::Rbxm | Category::Ktx) && self.viewer.is_some())
    }
    fn load(&mut self, asset: &AssetInfo, ctx: egui::Context, external: Option<PathBuf>) {
        let trigger = self.trigger;
        self.reset();
        self.trigger = trigger;
        self.current = Some(asset.clone());
        let item = asset.clone();
        let (tx, rx) = mpsc::channel();
        self.jobs = Some(rx);
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = cancel.clone();
        std::thread::spawn(move || {
            // Let rapid cursor navigation settle before doing disk or decoder work.
            std::thread::sleep(Duration::from_millis(95));
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let result = (|| {
                let bytes = if let Some(path) = external {
                    logic::read_dropped(path, item.category).map_err(|e| e.to_string())?
                } else {
                    logic::extract_asset_to_bytes(item.clone()).map_err(|e| e.to_string())?
                };
                if item.category == Category::Images {
                    let mut reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
                        .with_guessed_format()
                        .map_err(|e| e.to_string())?;
                    let mut limits = image::Limits::default();
                    limits.max_image_width = Some(8192);
                    limits.max_image_height = Some(8192);
                    limits.max_alloc = Some(96 * 1024 * 1024);
                    reader.limits(limits);
                    let img = reader.decode().map_err(|e| e.to_string())?.into_rgba8();
                    let size = [img.width() as usize, img.height() as usize];
                    return Ok(Media::Image(ctx.load_texture(
                        "dropped",
                        egui::ColorImage::from_rgba_unmultiplied(size, &img),
                        Default::default(),
                    )));
                }
                if audio(item.category) {
                    return Clip::decode(bytes, &cancel).map(Media::Audio);
                }
                let (bytes, extension, description) = if item.category == Category::Ktx {
                    let (glb, info) = super::texture::model(&bytes)?;
                    (glb, "glb", Some(info))
                } else {
                    if !bytes.starts_with(b"<roblox!") {
                        return Err("Invalid RBXM".into());
                    }
                    (bytes, "rbxm", None)
                };
                if cancel.load(Ordering::Relaxed) {
                    return Err("Selection changed".into());
                }
                let root = logic::get_temp_dir().join("models");
                std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
                let path = root.join(format!(
                    "preview-{}.{extension}",
                    SERIAL.fetch_add(1, Ordering::Relaxed)
                ));
                std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
                Ok(Media::Model(ModelFile {
                    path,
                    description,
                    opened: std::cell::Cell::new(false),
                }))
            })();
            if !cancel.load(Ordering::Relaxed) {
                let _ = tx.send(result);
                ctx.request_repaint();
            }
        });
    }
    pub fn panel(
        &mut self,
        ui: &mut Ui,
        asset: Option<&AssetInfo>,
        category: Category,
        locale: &FluentBundle<Arc<FluentResource>>,
        keyboard: bool,
        external: Option<&PathBuf>,
    ) {
        if (external.is_none() && !self.supported(category)) || !self.visible || asset.is_none() {
            if self.current.is_some() {
                self.leave();
            }
            return;
        }
        let asset = asset.unwrap();
        if self.current.as_ref() != Some(asset) {
            self.load(asset, ui.ctx().clone(), external.cloned());
        }
        if let Some(rx) = &self.jobs {
            let loaded = match rx.try_recv() {
                Ok(r) => Some(r),
                Err(mpsc::TryRecvError::Disconnected) => Some(Err("Preview unavailable".into())),
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = loaded {
                if let Err(err) = &result {
                    log_warn!("Preview: {err}");
                }
                self.media = Some(result);
                self.jobs = None;
            }
        }
        let tr = |key: &str| phrase(locale, key);
        if audio(category)
            && keyboard
            && !ui.ctx().wants_keyboard_input()
            && super::shortcuts::pressed(ui, "play")
        {
            self.trigger = true;
        }
        let width = ui.available_width();
        let frame = egui::Frame::new()
            .fill(ui.visuals().faint_bg_color)
            .stroke(egui::Stroke::new(1.0_f32, terminal::edge(ui.ctx())))
            .inner_margin(egui::Margin::same(12));
        egui::SidePanel::right("preview-pane")
            .resizable(true)
            .default_width((width * 0.375).clamp(300., 450.))
            .width_range(289.0..=(width - 395.).max(289.))
            .frame(frame)
            .show_inside(ui, |ui| {
                ui.set_min_height(ui.available_height());
                ui.horizontal(|ui| {
                    ui.colored_label(
                        terminal::accent(ui),
                        if audio(category) {
                            tr("preview-audio")
                        } else if category == Category::Images {
                            "IMAGE PREVIEW".into()
                        } else if category == Category::Ktx {
                            "TEXTURE PREVIEW".into()
                        } else {
                            tr("preview-model")
                        },
                    );
                });
                let alias = config::get_asset_alias(&asset.name);
                ui.add(egui::Label::new(&alias).truncate())
                    .on_hover_text(&alias);
                terminal::rule(ui);
                match &self.media {
                    None => {
                        ui.label(tr("preview-loading"));
                    }
                    Some(Err(err)) => {
                        if category == Category::Ktx {
                            ui.label(err);
                        } else {
                            ui.label(tr("preview-invalid"));
                        }
                    }
                    Some(Ok(Media::Image(texture))) => {
                        ui.add(egui::Image::new(texture).max_size(ui.available_size()));
                    }
                    Some(Ok(Media::Audio(clip))) => {
                        self.player
                            .ui(ui, clip, std::mem::take(&mut self.trigger), &tr);
                    }
                    Some(Ok(Media::Model(model))) => {
                        if let Some(info) = &model.description {
                            ui.label(info);
                        }
                        let path = &model.path;
                        #[cfg(windows)]
                        {
                            let h = (ui.available_height() - 44.).max(55.);
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), h),
                                egui::Sense::hover(),
                            );
                            let host = self.host.get_or_insert_with(|| {
                                model_preview::Host::start(
                                    self.parent,
                                    path.clone(),
                                    ui.ctx().clone(),
                                )
                            });
                            let msg = if host.place(ui, rect) {
                                tr("preview-loading")
                            } else {
                                tr("preview-external")
                            };
                            ui.painter()
                                .rect_filled(rect, 0., ui.visuals().extreme_bg_color);
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                msg,
                                egui::FontId::monospace(16.),
                                terminal::muted(ui),
                            );
                        }
                        if let Some(viewer) = &self.viewer {
                            if ui.button(tr("preview-open")).clicked() {
                                if let Err(e) = std::process::Command::new(viewer).arg(path).spawn()
                                {
                                    log_error!("Model-Viewer: {e}");
                                    logic::update_status(tr("preview-external"));
                                } else {
                                    model.opened.set(true);
                                }
                            }
                        }
                    }
                }
            });
    }
}
