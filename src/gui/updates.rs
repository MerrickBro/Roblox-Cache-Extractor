use super::VERSION;
use crate::config;
use reqwest::blocking::Client;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::PathBuf,
    process::Command,
    sync::mpsc::{self, Receiver},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const API: &str = "https://api.github.com/repos/MerrickBro/Roblox-Cache-Extractor/releases/latest";
const RELEASES: &str = "https://github.com/MerrickBro/Roblox-Cache-Extractor/releases";
const NAME: &str = "Roblox-Cache-Extractor-Setup-x64.exe";
const INTERVAL: u64 = 3 * 60 * 60;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone)]
struct Asset {
    tag: String,
    url: String,
    hash: String,
    size: u64,
}

fn version(s: &str) -> Option<[u16; 3]> {
    let mut fields = s.split('.');
    let mut nums = [0; 3];
    for n in &mut nums {
        let part = fields.next()?;
        *n = part.parse().ok()?;
        if part != n.to_string() {
            return None;
        }
    }
    fields.next().is_none().then_some(nums)
}

fn release(data: &Value, current: &str) -> Result<Option<Asset>> {
    if data["draft"] == true || data["prerelease"] == true {
        return Ok(None);
    }
    let tag = data["tag_name"].as_str().ok_or("Invalid release data")?;
    let Some(candidate) = tag.strip_prefix('v').and_then(version) else {
        return Ok(None);
    };
    if candidate <= version(current).ok_or("Invalid current version")? {
        return Ok(None);
    }
    let asset = data["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|i| i["name"] == NAME))
        .ok_or("Windows installer missing")?;
    let url = format!("{RELEASES}/download/{tag}/{NAME}");
    let hash = asset["digest"]
        .as_str()
        .and_then(|s| s.strip_prefix("sha256:"))
        .ok_or("Installer checksum missing")?;
    let size = asset["size"].as_u64().unwrap_or(0);
    if asset["browser_download_url"] != url
        || !(2..=256 * 1024 * 1024).contains(&size)
        || hash.len() != 64
        || !hash.bytes().all(|c| c.is_ascii_hexdigit())
    {
        return Err("Invalid installer details");
    }
    Ok(Some(Asset {
        tag: tag.into(),
        url,
        hash: hash.to_ascii_lowercase(),
        size,
    }))
}

fn client(timeout: u64) -> Result<Client> {
    Client::builder()
        .https_only(true)
        .user_agent("MerrickBro-RoExtract")
        .timeout(Duration::from_secs(timeout))
        .build()
        .map_err(|_| "Unable to connect")
}

fn latest(current: &str) -> Result<Option<Asset>> {
    let response = client(20)?
        .get(API)
        .send()
        .map_err(|_| "Could not reach GitHub")?;
    if response.status().as_u16() == 404 {
        return Ok(None);
    }
    if !response.status().is_success() {
        return Err("GitHub release check failed");
    }
    let data = serde_json::from_reader(response.take(2 * 1024 * 1024))
        .map_err(|_| "Invalid release data")?;
    release(&data, current)
}

fn verify(asset: &Asset, bytes: &[u8]) -> Result<()> {
    if bytes.len() as u64 != asset.size
        || !bytes.starts_with(b"MZ")
        || hex::encode(Sha256::digest(bytes)) != asset.hash
    {
        return Err("Installer verification failed");
    }
    Ok(())
}

fn download(asset: &Asset) -> Result<Vec<u8>> {
    let response = client(300)?
        .get(&asset.url)
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|_| "Could not download update")?;
    let mut bytes = Vec::new();
    response
        .take(asset.size + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Incomplete download")?;
    verify(asset, &bytes)?;
    Ok(bytes)
}

#[cfg(windows)]
fn installed() -> bool {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\MerrickBro.RoExtract_is1",
    ) else {
        return false;
    };
    let Ok(folder): std::io::Result<String> = key.get_value("InstallLocation") else {
        return false;
    };
    let target = PathBuf::from(folder).join("Merrick's RoExtract.exe");
    std::env::current_exe().is_ok_and(|exe| exe == target)
}

#[cfg(not(windows))]
fn installed() -> bool {
    false
}

fn update_dir() -> Result<PathBuf> {
    Ok(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("Missing app data folder")?)
            .join("Merrick's RoExtract")
            .join("updates"),
    )
}

fn clean_old_installers() {
    let Ok(entries) = update_dir().and_then(|p| fs::read_dir(p).map_err(|_| "No updates")) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(hash) = name
            .to_str()
            .and_then(|s| s.strip_prefix("setup-"))
            .and_then(|s| s.strip_suffix(".exe"))
        else {
            continue;
        };
        if hash.len() == 64
            && hash.bytes().all(|c| c.is_ascii_hexdigit())
            && entry.metadata().is_ok_and(|m| {
                m.is_file()
                    && m.modified()
                        .ok()
                        .and_then(|t| t.elapsed().ok())
                        .is_some_and(|age| age.as_secs() > 86400)
            })
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn launch(asset: &Asset, bytes: &[u8], reopen: bool) -> Result<()> {
    let dir = update_dir()?;
    let file = dir.join(format!("setup-{}.exe", asset.hash));
    fs::create_dir_all(&dir).map_err(|_| "Cannot create update folder")?;
    let error = "Cannot save installer";
    if file.is_file() {
        fs::remove_file(&file).map_err(|_| error)?;
    }
    fs::File::create_new(&file)
        .and_then(|mut f| f.write_all(bytes))
        .map_err(|_| error)?;
    verify(asset, &fs::read(&file).map_err(|_| error)?)?;
    let mut cmd = Command::new(file);
    cmd.args([
        "/VERYSILENT",
        "/SUPPRESSMSGBOXES",
        "/NORESTART",
        "/NOCLOSEAPPLICATIONS",
        "/NORESTARTAPPLICATIONS",
    ])
    .arg(format!("/UPDATEPID={}", std::process::id()));
    if reopen {
        cmd.arg("/REOPEN=1");
    }
    cmd.spawn().map_err(|_| "Could not start installer")?;
    Ok(())
}

enum Event {
    Checked(Option<Asset>),
    Downloaded(Vec<u8>),
}

pub struct Updates {
    installed: bool,
    mode: String,
    checked: u64,
    worker: Option<Receiver<Result<Event>>>,
    asset: Option<Asset>,
    ready: Option<Vec<u8>>,
    requested_download: bool,
    reopen: bool,
    status: String,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

impl Updates {
    pub fn new() -> Self {
        let installed = installed();
        if installed {
            clean_old_installers();
        }
        let mode = match config::get_config_string("update_mode").as_deref() {
            Some("off") => "off",
            Some("notify") => "notify",
            _ if installed => "auto",
            _ => "notify",
        };
        let checked = if config::get_config_string("update_version").as_deref() == Some(VERSION) {
            config::get_config_u64("update_checked").unwrap_or(0)
        } else {
            0
        };
        Self {
            installed,
            mode: mode.into(),
            checked,
            worker: None,
            asset: None,
            ready: None,
            requested_download: false,
            reopen: false,
            status: String::new(),
        }
    }

    fn run(&mut self, ctx: &egui::Context, job: impl FnOnce() -> Result<Event> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.worker = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }

    pub fn hint(&self) -> &'static str {
        if self.ready.is_some() || (self.worker.is_some() && self.asset.is_some()) {
            "View update status"
        } else if self.installed {
            "Check for updates and download a newer installer"
        } else {
            "Check for updates"
        }
    }

    pub fn version_click(&mut self, ctx: &egui::Context) {
        if self.ready.is_some() {
            return;
        }
        // A click during the scheduled check joins that request. It never requests a restart.
        if self.worker.is_some() {
            if self.asset.is_none() {
                self.requested_download = self.installed;
            }
            return;
        }
        if self.installed && self.asset.is_some() {
            self.fetch(ctx);
        } else {
            self.requested_download = self.installed;
            self.check(ctx);
        }
    }

    fn check(&mut self, ctx: &egui::Context) {
        if self.worker.is_some() || self.ready.is_some() {
            return;
        }
        self.status = "Checking GitHub…".into();
        self.asset = None;
        self.checked = now();
        self.run(ctx, || latest(VERSION).map(Event::Checked));
    }

    fn fetch(&mut self, ctx: &egui::Context) {
        if let Some(asset) = self.asset.clone() {
            self.status = format!("Downloading {}…", asset.tag);
            self.run(ctx, move || download(&asset).map(Event::Downloaded));
        }
    }

    pub fn tick(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.worker {
            let result = match rx.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Err("Update check interrupted"),
            };
            self.worker = None;
            let requested = std::mem::take(&mut self.requested_download);
            match result {
                Ok(Event::Checked(Some(asset))) => {
                    self.status = format!("{} available", asset.tag);
                    self.asset = Some(asset);
                    if self.installed && (self.mode == "auto" || requested) {
                        self.fetch(ctx);
                    }
                }
                Ok(Event::Checked(None)) => {
                    self.status = "Up to date".into();
                    config::set_config_value("update_checked", self.checked.into());
                    config::set_config_value("update_version", VERSION.into());
                }
                Ok(Event::Downloaded(data)) => {
                    self.ready = Some(data);
                    let tag = self.asset.as_ref().map_or("", |a| a.tag.as_str());
                    self.status = if self.mode == "auto" {
                        format!("{tag} verified. Installs on exit.")
                    } else {
                        format!("{tag} verified. Choose Install now when ready.")
                    };
                    if self.reopen && !crate::logic::task_running() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    } else {
                        self.reopen = false;
                    }
                }
                Err(reason) => {
                    self.status = reason.into();
                    self.reopen = false;
                }
            }
        }
        if self.mode != "off" && self.worker.is_none() && self.ready.is_none() {
            let age = now().checked_sub(self.checked).unwrap_or(INTERVAL);
            if age >= INTERVAL {
                self.check(ctx);
            } else {
                ctx.request_repaint_after(Duration::from_secs(INTERVAL - age));
            }
        }
    }

    pub fn notice(&self) -> Option<&str> {
        if self.mode == "off" {
            return None;
        }
        self.asset.as_ref().map(|asset| asset.tag.as_str())
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Updates");
            let tag = self
                .asset
                .as_ref()
                .map_or_else(|| format!("v{VERSION}"), |a| a.tag.clone());
            ui.hyperlink_to("What's new", format!("{RELEASES}/tag/{tag}"));
        });
        ui.add_enabled_ui(self.worker.is_none(), |ui| {
            ui.horizontal_wrapped(|ui| {
                for (id, label) in [("auto", "Auto"), ("notify", "Notify"), ("off", "Off")] {
                    if id == "auto" && !self.installed {
                        continue;
                    }
                    if ui.selectable_label(self.mode == id, label).clicked() && self.mode != id {
                        self.mode = id.into();
                        config::set_config_value("update_mode", id.into());
                        self.ready = None;
                        self.asset = None;
                        self.status.clear();
                        if id != "off" {
                            self.check(ui.ctx());
                        }
                    }
                }
                if ui
                    .add_enabled(
                        self.worker.is_none() && self.ready.is_none(),
                        egui::Button::new("Check now"),
                    )
                    .clicked()
                {
                    self.check(ui.ctx());
                }
                if let Some(asset) = &self.asset {
                    if self.installed {
                        if ui.button(format!("Install {} now", asset.tag)).clicked() {
                            self.reopen = true;
                            if self.ready.is_some() {
                                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                            } else {
                                self.fetch(ui.ctx());
                            }
                        }
                    } else {
                        ui.hyperlink_to("Download installer", &asset.url);
                    }
                }
            });
        });
        ui.label(match self.mode.as_str() {
            "auto" => "Checks every 3 hours and installs verified updates on exit.",
            "notify" => "Checks every 3 hours. You choose when to update.",
            _ => "Automatic checks are off.",
        });
        if !self.status.is_empty() {
            ui.label(&self.status);
        }
        ui.separator();
    }

    pub fn on_exit(&mut self) {
        if self.installed && !crate::logic::task_running() && (self.mode == "auto" || self.reopen) {
            if let (Some(asset), Some(bytes)) = (&self.asset, &self.ready) {
                if let Err(reason) = launch(asset, bytes, self.reopen) {
                    eprintln!("{reason}");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn version_click_joins_check_without_changing_mode_or_restarting() {
        let ctx = egui::Context::default();
        for installed in [true, false] {
            let (tx, rx) = mpsc::channel();
            let mut updates = Updates {
                installed,
                mode: "off".into(),
                checked: 0,
                worker: Some(rx),
                asset: None,
                ready: None,
                requested_download: false,
                reopen: false,
                status: String::new(),
            };
            updates.version_click(&ctx);
            updates.version_click(&ctx);
            assert_eq!(updates.requested_download, installed);
            tx.send(Err("Offline")).unwrap();
            updates.tick(&ctx);
            assert_eq!(updates.status, "Offline");
            assert!(!updates.requested_download);
            updates.ready = Some(vec![1, 2, 3]);
            updates.version_click(&ctx);
            assert!(updates.worker.is_none());
            assert_eq!(updates.ready, Some(vec![1, 2, 3]));
            assert_eq!(updates.mode, "off");
            assert!(!updates.reopen);
        }
    }

    #[test]
    fn accepts_only_newer_stable_windows_releases() {
        let mut data = json!({"tag_name":"v1.0.10","assets":[{"name":NAME,"size":3,
            "digest":format!("sha256:{}",hex::encode(Sha256::digest(b"MZ0"))),
            "browser_download_url":format!("{RELEASES}/download/v1.0.10/{NAME}")}]});
        let asset = release(&data, "1.0.9").unwrap().unwrap();
        assert!(verify(&asset, b"MZ0").is_ok());
        assert!(verify(&asset, b"MZ1").is_err());
        assert!(verify(&asset, b"MZ").is_err());
        for current in ["1.0.10", "1.1.0", "2.0.0"] {
            assert!(release(&data, current).unwrap().is_none());
        }
        data["prerelease"] = json!(true);
        assert!(release(&data, "1.0.9").unwrap().is_none());
        data["prerelease"] = json!(false);
        data["assets"][0]["browser_download_url"] = json!("https://example.org/installer.exe");
        assert!(release(&data, "1.0.9").is_err());
        for bad in ["1.0.01", "1.0", "1.0.8-beta", "1.0.0.1", "1.0.65536"] {
            assert!(version(bad).is_none());
        }
    }

    #[test]
    #[ignore = "Requires a published release and network access"]
    fn verify_published_installer() {
        let asset = latest("0.0.0").unwrap().unwrap();
        download(&asset).unwrap();
        println!("Verified {} {}", asset.tag, asset.hash);
    }
}
