use crate::config;
use egui::{Context, ThemePreference, Ui};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

fn file() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("APPDATA")?)
            .join("MerrickBro")
            .join("appearance.json"),
    )
}
fn settings() -> Option<serde_json::Value> {
    serde_json::from_slice(&std::fs::read(file()?).ok()?).ok()
}
pub fn apply(ctx: &Context) {
    let data = settings().unwrap_or_default();
    let stored = config::get_config_string("theme").unwrap_or_else(|| "dark".into());
    let theme = data["theme"].as_str().unwrap_or(&stored);
    ctx.set_theme(match theme {
        "light" => ThemePreference::Light,
        "system" => ThemePreference::System,
        _ => ThemePreference::Dark,
    });
    super::terminal::install_style(ctx, data["accent"].as_str().unwrap_or("mint"));
}
pub fn sync(ctx: &Context) {
    ctx.request_repaint_after(Duration::from_millis(2100));
    let key = egui::Id::new("appearance-file");
    let last = ctx.data(|d| d.get_temp::<(Instant, Option<std::time::SystemTime>)>(key));
    if last.is_some_and(|(time, _)| time.elapsed() < Duration::from_secs(2)) {
        return;
    }
    let stamp = file().and_then(|p| std::fs::metadata(p).ok()?.modified().ok());
    if last.is_none_or(|(_, old)| old != stamp) {
        apply(ctx);
    }
    ctx.data_mut(|d| d.insert_temp(key, (Instant::now(), stamp)));
}
pub fn ui(ui: &mut Ui) {
    ui.heading("Shared appearance");
    ui.label("Theme and accent apply to RoExtract and Asset Downloader.");
    let mut theme = ui.ctx().options(|opt| match opt.theme_preference {
        ThemePreference::Light => "light",
        ThemePreference::Dark => "dark",
        _ => "system",
    });
    let mut accent = ui
        .ctx()
        .data(|d| d.get_temp::<String>(egui::Id::new("accent")))
        .unwrap_or_else(|| "mint".into());
    let prev = (theme, accent.clone());
    ui.horizontal_wrapped(|ui| {
        for (id, name) in [("dark", "Dark"), ("light", "Light"), ("system", "System")] {
            ui.selectable_value(&mut theme, id, name);
        }
        ui.separator();
        for (id, name) in [("mint", "Mint"), ("blue", "Blue"), ("amber", "Amber")] {
            ui.selectable_value(&mut accent, id.to_string(), name);
        }
    });
    if prev.0 != theme || prev.1 != accent {
        let data = serde_json::json!({"theme":theme,"accent":accent});
        if let Some(p) = file() {
            if config::write(&p, &data).is_err() {
                crate::logic::update_status("Could not save shared appearance".into());
                return;
            }
        }
        config::set_config_value("theme", theme.into());
        apply(ui.ctx());
    }
}
