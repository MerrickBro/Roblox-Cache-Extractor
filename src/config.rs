use serde_json::{json, Value};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

struct Settings {
    data: Value,
    changed: Option<Instant>,
    failed: bool,
}

static FILE: LazyLock<PathBuf> = LazyLock::new(|| {
    std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        })
        .join("Merrick's RoExtract")
        .join("settings.json")
});
static CONFIG: LazyLock<Mutex<Settings>> = LazyLock::new(|| {
    let data = fs::read(&*FILE)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    Mutex::new(Settings {
        data,
        changed: None,
        failed: false,
    })
});

pub fn get_config_string(key: &str) -> Option<String> {
    CONFIG
        .lock()
        .unwrap()
        .data
        .get(key)?
        .as_str()
        .map(str::to_owned)
}
pub fn get_config_bool(key: &str) -> Option<bool> {
    CONFIG.lock().unwrap().data.get(key)?.as_bool()
}
pub fn get_config_u64(key: &str) -> Option<u64> {
    CONFIG.lock().unwrap().data.get(key)?.as_u64()
}
pub fn get_asset_alias(asset: &str) -> String {
    let config = CONFIG.lock().unwrap();
    config.data["aliases"][asset]
        .as_str()
        .unwrap_or(asset)
        .to_owned()
}
pub fn set_config_value(key: &str, value: Value) {
    let mut config = CONFIG.lock().unwrap();
    if config.data.get(key) != Some(&value) {
        config.data[key] = value;
        config.changed = Some(Instant::now());
    }
}
pub fn remove_config_value(key: &str) {
    let mut config = CONFIG.lock().unwrap();
    if config
        .data
        .as_object_mut()
        .and_then(|obj| obj.remove(key))
        .is_some()
    {
        config.changed = Some(Instant::now());
    }
}
pub fn set_asset_alias(asset: &str, value: &str) {
    let mut config = CONFIG.lock().unwrap();
    if !config.data["aliases"].is_object() {
        config.data["aliases"] = json!({});
    }
    config.data["aliases"][asset] = value.into();
    config.changed = Some(Instant::now());
}

pub fn write(path: &Path, data: &Value) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, serde_json::to_vec_pretty(data)?)?;
    fs::rename(tmp, path)
}
pub fn save_config_file() {
    let mut config = CONFIG.lock().unwrap();
    if config.changed.take().is_some() || config.failed {
        match write(&FILE, &config.data) {
            Ok(()) => config.failed = false,
            Err(err) => {
                config.failed = true;
                log_error!("Could not save settings: {err}");
            }
        }
    }
}
pub fn autosave(ctx: &egui::Context) -> &'static str {
    let pending = CONFIG.lock().unwrap().changed;
    if let Some(when) = pending {
        let delay = Duration::from_millis(350).saturating_sub(when.elapsed());
        if !delay.is_zero() {
            ctx.request_repaint_after(delay);
            return "[ SAVING ]";
        }
        save_config_file();
    }
    if CONFIG.lock().unwrap().failed {
        "[ SAVE FAILED ]"
    } else {
        "[ SAVED LOCALLY ]"
    }
}

pub fn export_dialog() -> native_dialog::FileDialogBuilder {
    let dialog = native_dialog::DialogBuilder::file();
    match get_config_string("last_export_folder")
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
    {
        Some(dir) => dialog.set_location(&dir),
        None => dialog,
    }
}
pub fn choose_export_folder() -> Option<PathBuf> {
    let dir = export_dialog().open_single_dir().show().ok()??;
    set_config_value("last_export_folder", dir.to_string_lossy().as_ref().into());
    Some(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replace_settings_preserves_quotes_and_paths() {
        let file = std::env::temp_dir().join("roextract_test_save.json");
        let data = json!({"search":"a \"quote\"","last_export_folder":r"C:\Test Folder\files","tab":"images"});
        write(&file, &json!({})).unwrap();
        write(&file, &data).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&file).unwrap()).unwrap(),
            data
        );
        fs::remove_file(file).unwrap();
    }
}

pub fn get_favorites() -> std::collections::HashSet<String> {
    serde_json::from_value(CONFIG.lock().unwrap().data["favorites"].clone()).unwrap_or_default()
}

#[cfg(windows)]
pub fn window_bounds() -> Option<[i32; 4]> {
    let config = CONFIG.lock().unwrap();
    let values = config.data.get("window_bounds")?.as_array()?;
    if values.len() != 4 {
        return None;
    }
    let mut bounds = [0; 4];
    for (n, v) in bounds.iter_mut().zip(values) {
        *n = i32::try_from(v.as_i64()?).ok()?;
    }
    Some(bounds)
}
