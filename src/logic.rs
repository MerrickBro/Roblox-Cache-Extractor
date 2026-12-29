use std::sync::atomic::{AtomicU64, Ordering};
use std::{
    env, fs,
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex},
    thread,
    time::SystemTime,
};

use clap::ValueEnum;
use fluent_bundle::FluentArgs;

use strum::IntoEnumIterator;
use strum_macros::{Display, EnumIter};

use crate::{config, locale};

pub mod cache_directory;
pub mod rbx_storage_directory;
pub mod sql_database;

static TEMP_DIRECTORY: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
static SCAN: Mutex<()> = Mutex::new(());
static REQUEST: AtomicU64 = AtomicU64::new(0);
static REVISION: AtomicU64 = AtomicU64::new(0);
pub fn revision() -> u64 {
    REVISION.load(Ordering::Relaxed)
}
pub fn task_running() -> bool {
    *TASK_RUNNING.lock().unwrap()
}

// Define global values
static STATUS: LazyLock<Mutex<String>> = LazyLock::new(|| {
    Mutex::new(locale::get_message(
        &locale::get_locale(None),
        "idling",
        None,
    ))
});
// Scans publish complete snapshots so live reloads never expose a partial list.
static FILE_LIST: LazyLock<Mutex<Arc<Vec<AssetInfo>>>> =
    LazyLock::new(|| Mutex::new(Arc::new(Vec::new())));
static REQUEST_REPAINT: LazyLock<Mutex<bool>> = LazyLock::new(|| Mutex::new(false));
static PROGRESS: LazyLock<Mutex<f32>> = LazyLock::new(|| Mutex::new(1.0));
static LIST_TASK_RUNNING: LazyLock<Mutex<bool>> = LazyLock::new(|| Mutex::new(false));
static STOP_LIST_RUNNING: LazyLock<Mutex<bool>> = LazyLock::new(|| Mutex::new(false));
static TASK_RUNNING: LazyLock<Mutex<bool>> = LazyLock::new(|| Mutex::new(false)); // Delete/extract

// CLI stuff
#[derive(ValueEnum, Clone, Debug, Eq, PartialEq, Hash, Copy, EnumIter, Display)]
pub enum Category {
    Music,
    Sounds,
    Images,
    Ktx,
    Rbxm,
    All,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AssetInfo {
    pub name: String,
    pub _size: u64,
    pub last_modified: Option<SystemTime>,
    pub from_file: bool,
    pub from_sql: bool,
    pub from_rbx_storage: bool,
    pub category: Category,
}

fn clear_file_list() {
    let mut file_list = FILE_LIST.lock().unwrap();
    *file_list = Arc::new(Vec::new());
    REVISION.fetch_add(1, Ordering::Relaxed);
}

/// Zstd magic bytes: 0xFD2FB528 (little-endian)
const ZSTD_MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];

/// If `bytes` starts with the zstd magic number, decompress and return the
/// decompressed data.  Otherwise return `bytes` unchanged.
pub fn maybe_decompress(bytes: Vec<u8>) -> Vec<u8> {
    if bytes.starts_with(&ZSTD_MAGIC) {
        match zstd::decode_all(bytes.as_slice()) {
            Ok(decompressed) => {
                log_debug!(
                    "Decompressed zstd-compressed cache file ({} → {} bytes)",
                    bytes.len(),
                    decompressed.len()
                );
                decompressed
            }
            Err(e) => {
                log_warn!("Failed to decompress zstd data, using raw bytes: {}", e);
                bytes
            }
        }
    } else {
        bytes
    }
}

fn bytes_search(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    let len = needle.len();
    if len > 0 {
        haystack.windows(len).position(|window| window == needle)
    } else {
        None
    }
}

fn bytes_contains(haystack: &[u8], needle: &[u8]) -> bool {
    let len = needle.len();
    if len > 0 {
        haystack.windows(len).any(|window| window == needle)
    } else {
        false
    }
}

fn find_header(category: Category, bytes: &[u8]) -> Result<String, String> {
    // Get the header for the current category
    let headers = get_headers(&category);

    // iterate through headers to find the correct one for this file.
    for header in headers {
        if bytes_contains(bytes, header.as_bytes()) {
            return Ok(header.to_owned());
        }
    }
    Err("Headers not found in bytes".to_owned())
}

fn extract_bytes(header: &str, bytes: Vec<u8>) -> Vec<u8> {
    if header == "KTX" {
        if let Some(at) = bytes
            .windows(12)
            .position(|v| v == b"\xabKTX 11\xbb\r\n\x1a\n" || v == b"\xabKTX 20\xbb\r\n\x1a\n")
        {
            return bytes[at..].to_vec();
        }
    }
    // Set offset depending on header
    let offset: usize = match header {
        "PNG" => 1,
        "KTX" => 1,
        "WEBP" | "WAVEfmt " => 8,
        _ => 0,
    };

    // Find the header in the file
    if let Some(index) = bytes_search(&bytes, header.as_bytes()) {
        // Apply the offset; saturate so a near-start header can't underflow.
        let index = index.saturating_sub(offset);
        return bytes[index..].to_vec();
    }
    log_warn!("Failed to extract a file!");
    // Return bytes instead if this fails
    bytes
}

fn read_asset(asset: &AssetInfo) -> Result<Vec<u8>, std::io::Error> {
    if asset.from_file {
        cache_directory::read_asset(asset)
    } else if asset.from_sql {
        sql_database::read_asset(asset)
    } else if asset.from_rbx_storage {
        rbx_storage_directory::read_asset(asset)
    } else {
        Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Not from_file, from_sql, or from_rbx_storage",
        ))
    }
}

pub fn resolve_path(directory: &str) -> String {
    let local = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir);
    let home = env::var("HOME")
        .or_else(|_| env::var("USERPROFILE"))
        .unwrap_or_default();
    let result = directory
        .replace("%Temp%", &env::temp_dir().to_string_lossy())
        .replace("%localappdata%", &local.to_string_lossy());
    match result.strip_prefix("~/") {
        Some(rest) => PathBuf::from(home)
            .join(rest)
            .to_string_lossy()
            .into_owned(),
        None => result,
    }
}

pub fn get_temp_dir() -> PathBuf {
    TEMP_DIRECTORY
        .get_or_init(|| {
            let now = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            env::temp_dir().join(format!("MerrickRoExtract-{}-{now}", std::process::id()))
        })
        .clone()
}

// Aliases are display names, never directories or absolute paths.
pub fn safe_name(name: &str) -> String {
    let name = name.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_");
    let name = name.trim_matches(['.', ' ']);
    if name.is_empty() {
        "asset".into()
    } else {
        name.to_owned()
    }
}

pub fn clear_cache() {
    let running = {
        let task = TASK_RUNNING.lock().unwrap();
        *task
    };
    // Stop multiple threads from running
    if !running {
        thread::spawn(move || {
            {
                let mut task = TASK_RUNNING.lock().unwrap();
                *task = true; // Stop other threads from running
            }
            // Get locale for localised status messages
            let locale = locale::get_locale(None);

            sql_database::clear_cache(&locale);
            cache_directory::clear_cache(&locale);

            // Clear the file list for visual feedback to the user that the files are actually deleted
            clear_file_list();

            {
                let mut task = TASK_RUNNING.lock().unwrap();
                *task = false; // Allow other threads to run again
            }
            update_status(locale::get_message(&locale, "idling", None)); // Set the status back
        });
    }
}

pub fn refresh(category: Category, cli_list_mode: bool, yield_for_thread: bool) {
    scan(category, cli_list_mode, yield_for_thread, false);
}

pub fn refresh_live(category: Category) {
    scan(category, false, false, true);
}

// Probe directory entries, the SQLite WAL and each storage shard, not every file's contents.
fn stamp(category: Category) -> Vec<(PathBuf, Option<SystemTime>, u64)> {
    let mut paths =
        vec![
            cache_directory::get_cache_directory().join(if category == Category::Music {
                "sounds"
            } else {
                "http"
            }),
        ];
    if category != Category::Music {
        if let Some(db) = sql_database::get_db_path() {
            paths.push(format!("{db}-wal").into());
            paths.push(db.into());
        }
        if let Some(dir) = rbx_storage_directory::get_rbx_storage_dir() {
            if let Ok(entries) = fs::read_dir(&dir) {
                paths.extend(entries.flatten().map(|entry| entry.path()));
            }
            paths.push(dir);
        }
    }
    paths.sort();
    paths
        .into_iter()
        .map(|p| {
            let meta = fs::metadata(&p).ok();
            let time = meta.as_ref().and_then(|m| m.modified().ok());
            (p, time, meta.map_or(0, |m| m.len()))
        })
        .collect()
}

fn scan(category: Category, cli: bool, wait: bool, live: bool) {
    static LAST: Mutex<
        Option<(
            Category,
            std::time::Instant,
            Vec<(PathBuf, Option<SystemTime>, u64)>,
        )>,
    > = Mutex::new(None);
    let request = REQUEST.fetch_add(1, Ordering::SeqCst) + 1;
    *LIST_TASK_RUNNING.lock().unwrap() = true;
    *STOP_LIST_RUNNING.lock().unwrap() = true;
    if !live {
        clear_file_list();
    }
    let handle = thread::spawn(move || {
        let _scan = SCAN.lock().unwrap();
        if request != REQUEST.load(Ordering::SeqCst) {
            return;
        }
        *STOP_LIST_RUNNING.lock().unwrap() = false;
        let current = stamp(category);
        if live
            && LAST
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|(cat, time, old)| {
                    *cat == category && time.elapsed().as_secs() < 60 && old == &current
                })
        {
            if request == REQUEST.load(Ordering::SeqCst) {
                *LIST_TASK_RUNNING.lock().unwrap() = false;
            }
            return;
        }
        let locale = locale::get_locale(None);
        let mut files = Vec::new();
        sql_database::refresh(category, &mut files, &locale);
        cache_directory::refresh(category, &mut files, &locale);
        rbx_storage_directory::refresh(category, &mut files, &locale);
        let mut list = FILE_LIST.lock().unwrap();
        if request == REQUEST.load(Ordering::SeqCst) {
            if cli {
                for asset in &files {
                    println!("{}", asset.name);
                }
            }
            *LAST.lock().unwrap() = Some((category, std::time::Instant::now(), current));
            let changed = !live || list.as_ref() != &files;
            if changed {
                *list = Arc::new(files);
            }
            *LIST_TASK_RUNNING.lock().unwrap() = false;
            if changed {
                REVISION.fetch_add(1, Ordering::Release);
            }
            drop(list);
            update_status(locale::get_message(&locale, "idling", None));
        }
    });
    if wait {
        let _ = handle.join();
    }
}

pub fn extract_to_file(
    asset: AssetInfo,
    destination: PathBuf,
    add_extension: bool,
) -> Result<PathBuf, std::io::Error> {
    write_export(asset, destination, add_extension, false)
}

fn write_export(
    asset: AssetInfo,
    mut destination: PathBuf,
    add_extension: bool,
    unique: bool,
) -> std::io::Result<PathBuf> {
    let bytes = read_asset(&asset)?;

    let header = find_header(asset.category, &bytes);
    let extracted_bytes = match header {
        Ok(header) => {
            // Add the extension if needed
            if add_extension {
                let extension = match header.as_str() {
                    "OggS" => "ogg",
                    "ID3" => "mp3",
                    "WAVEfmt " => "wav",
                    "PNG" => "png",
                    "WEBP" => "webp",
                    "KTX" if bytes_contains(&bytes, b"\xABKTX 20\xBB") => "ktx2",
                    "KTX" => "ktx",
                    "<roblox!" => "rbxm",
                    _ => "ogg",
                };

                destination.set_extension(extension);
            }

            extract_bytes(&header, bytes) // Extract between the header to the end of the file.
        }
        Err(_) => bytes, // No header found; write the raw bytes as-is.
    };

    // Ensure parent directory exists (needed when asset name contains subdirectories,
    // e.g. rbx-storage assets stored as "ab/abcdef...")
    if let Some(parent) = destination.parent() {
        if let Err(e) = fs::create_dir_all(parent) {
            log_error!("Failed to create parent directory: {}", e);
        }
    }

    if unique {
        destination = write_unique(destination, &extracted_bytes)?;
    } else {
        fs::write(&destination, extracted_bytes)?;
    }

    if let Some(sys_modified_time) = asset.last_modified {
        let modified_time = filetime::FileTime::from_system_time(sys_modified_time);
        match filetime::set_file_times(&destination, modified_time, modified_time) {
            Ok(_) => (),
            Err(e) => log_error!("Failed to write file modification time {}", e),
        };
    }

    Ok(destination)
}

fn write_unique(path: PathBuf, bytes: &[u8]) -> std::io::Result<PathBuf> {
    use std::io::Write;
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let extension = path
        .extension()
        .map_or(String::new(), |x| format!(".{}", x.to_string_lossy()));
    for n in 0..100000 {
        let file = if n == 0 {
            path.clone()
        } else {
            path.with_file_name(format!("{stem} ({n}){extension}"))
        };
        match fs::File::create_new(&file) {
            Ok(mut f) => {
                if let Err(e) = f.write_all(bytes) {
                    drop(f);
                    let _ = fs::remove_file(&file);
                    return Err(e);
                }
                return Ok(file);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("No available export name"))
}

pub fn export_selection(destination: PathBuf, files: Vec<AssetInfo>) {
    let mut task = TASK_RUNNING.lock().unwrap();
    if *task || files.is_empty() {
        return;
    }
    *task = true;
    drop(task);
    thread::spawn(move || {
        let aliases = config::get_config_bool("use_alias").unwrap_or(true);
        let total = files.len();
        let mut failed = 0;
        for (i, item) in files.into_iter().enumerate() {
            let name = if aliases {
                config::get_asset_alias(&item.name)
            } else {
                item.name.clone()
            };
            update_status(format!("Exporting selection  //  {} of {}", i + 1, total));
            if let Err(e) = write_export(item, destination.join(safe_name(&name)), true, true) {
                log_error!("Selected export failed: {e}");
                failed += 1;
            }
            update_progress((i + 1) as f32 / total as f32);
        }
        update_status(format!(
            "Exported {} selected  //  {failed} failed",
            total - failed
        ));
        *TASK_RUNNING.lock().unwrap() = false;
    });
}

pub fn read_dropped(path: PathBuf, category: Category) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(128 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 128 * 1024 * 1024 {
        return Err(std::io::Error::other("File too large"));
    }
    Ok(match find_header(category, &bytes) {
        Ok(h) => extract_bytes(&h, bytes),
        Err(_) => bytes,
    })
}

pub fn extract_asset_to_bytes(asset: AssetInfo) -> Result<Vec<u8>, std::io::Error> {
    let bytes = read_asset(&asset)?;

    match find_header(asset.category, &bytes) {
        Ok(header) => Ok(extract_bytes(&header, bytes)), // Extract between the header to the end of the file.
        Err(_) => Ok(bytes),                             // No header was found.
    }
}

pub fn extract_dir(destination: PathBuf, category: Category, wait: bool, use_alias: bool) {
    start_export(destination, Some(category), wait, use_alias);
}

pub fn extract_all(destination: PathBuf, wait: bool, use_alias: bool) {
    start_export(destination, None, wait, use_alias);
}

fn start_export(destination: PathBuf, category: Option<Category>, wait: bool, use_alias: bool) {
    {
        let mut task = TASK_RUNNING.lock().unwrap();
        if *task {
            return;
        }
        *task = true;
    }
    let snapshot = get_file_list();
    let handle = thread::spawn(move || {
        let locale = locale::get_locale(None);
        let mut errors = 0usize;
        let mut count = 0usize;
        let categories = match category {
            Some(cat) => vec![cat],
            None => vec![Category::Music, Category::All],
        };
        for cat in categories {
            let files = if category.is_none()
                || config::get_config_bool("refresh_before_extract").unwrap_or(false)
            {
                refresh(cat, false, true);
                get_file_list()
            } else {
                snapshot.clone()
            };
            for (i, entry) in files.iter().enumerate() {
                let name = if use_alias {
                    config::get_asset_alias(&entry.name)
                } else {
                    entry.name.clone()
                };
                let mut args = fluent_bundle::FluentArgs::new();
                args.set("item", i + 1);
                args.set("total", files.len());
                update_status(locale::get_message(
                    &locale,
                    "extracting-files",
                    Some(&args),
                ));
                update_progress((i + 1) as f32 / files.len() as f32);
                match write_export(
                    entry.clone(),
                    destination.join(safe_name(&name)),
                    true,
                    true,
                ) {
                    Ok(_) => count += 1,
                    Err(e) => {
                        errors += 1;
                        log_error!("Error extracting {}: {e}", entry.name);
                    }
                }
            }
        }
        update_status(format!("Extracted {count} files  //  {errors} failed"));
        *TASK_RUNNING.lock().unwrap() = false;
    });
    if wait {
        let _ = handle.join();
    }
}

pub fn swap_assets(asset_a: AssetInfo, asset_b: AssetInfo) {
    let cache_directory_result = cache_directory::swap_assets(&asset_a, &asset_b);
    let sql_database_result = sql_database::swap_assets(&asset_a, &asset_b);
    let rbx_storage_result = rbx_storage_directory::swap_assets(&asset_a, &asset_b);

    // Confirmation and error messages
    let locale = locale::get_locale(None);
    let mut args = FluentArgs::new();

    if cache_directory_result.as_ref().is_err()
        && sql_database_result.as_ref().is_err()
        && rbx_storage_result.as_ref().is_err()
    {
        // cache_directory error
        args.set(
            "error",
            cache_directory_result.as_ref().unwrap_err().to_string(),
        );
        update_status(locale::get_message(
            &locale,
            "failed-opening-file",
            Some(&args),
        ));
        log_error!(
            "Error opening file '{}'",
            cache_directory_result.unwrap_err()
        );

        // sql_database error
        args.set(
            "error",
            sql_database_result.as_ref().unwrap_err().to_string(),
        );
        update_status(locale::get_message(
            &locale,
            "failed-opening-file",
            Some(&args),
        ));
        log_error!("Error opening file '{}'", sql_database_result.unwrap_err());

        // rbx_storage error
        args.set(
            "error",
            rbx_storage_result.as_ref().unwrap_err().to_string(),
        );
        update_status(locale::get_message(
            &locale,
            "failed-opening-file",
            Some(&args),
        ));
        log_error!("Error opening file '{}'", rbx_storage_result.unwrap_err());
    } else {
        args.set("item_a", asset_a.name);
        args.set("item_b", asset_b.name);
        update_status(locale::get_message(&locale, "swapped", Some(&args)));
    }
}

pub fn copy_assets(asset_a: AssetInfo, asset_b: AssetInfo) {
    let cache_directory_result = cache_directory::copy_assets(&asset_a, &asset_b);
    let sql_database_result = sql_database::copy_assets(&asset_a, &asset_b);
    let rbx_storage_result = rbx_storage_directory::copy_assets(&asset_a, &asset_b);

    // Confirmation and error messages
    let locale = locale::get_locale(None);
    let mut args = FluentArgs::new();

    if cache_directory_result.as_ref().is_err()
        && sql_database_result.as_ref().is_err()
        && rbx_storage_result.as_ref().is_err()
    {
        // cache_directory error
        args.set(
            "error",
            cache_directory_result.as_ref().unwrap_err().to_string(),
        );
        update_status(locale::get_message(
            &locale,
            "failed-opening-file",
            Some(&args),
        ));
        log_error!(
            "Error opening file '{}'",
            cache_directory_result.unwrap_err()
        );

        // sql_database error
        args.set(
            "error",
            sql_database_result.as_ref().unwrap_err().to_string(),
        );
        update_status(locale::get_message(
            &locale,
            "failed-opening-file",
            Some(&args),
        ));
        log_error!("Error opening file '{}'", sql_database_result.unwrap_err());

        // rbx_storage error
        args.set(
            "error",
            rbx_storage_result.as_ref().unwrap_err().to_string(),
        );
        update_status(locale::get_message(
            &locale,
            "failed-opening-file",
            Some(&args),
        ));
        log_error!("Error opening file '{}'", rbx_storage_result.unwrap_err());
    } else {
        args.set("item_a", asset_a.name);
        args.set("item_b", asset_b.name);
        update_status(locale::get_message(&locale, "copied", Some(&args)));
    }
}

pub fn create_asset_info(asset: &str, category: Category) -> AssetInfo {
    if let Some(info) = sql_database::create_asset_info(asset, category) {
        return info;
    }

    if let Some(info) = cache_directory::create_asset_info(asset, category) {
        return info;
    }

    // Asset doesn't exist, but info is needed anyways
    AssetInfo {
        name: asset.to_string(),
        _size: 0,
        last_modified: None,
        from_file: false,
        from_sql: false,
        from_rbx_storage: false,
        category,
    }
}

pub fn determine_category(bytes: &[u8]) -> Category {
    // Music shares headers with Sounds and iterates first, so it would shadow
    // Sounds and mis-classify every OggS/ID3 file as Music. Skip both: this
    // classifies *unknown* bytes (e.g. an "All" listing), and Music is a
    // location-based (/sounds) category, not a byte-signature one.
    for category in Category::iter().filter(|&cat| cat != Category::All && cat != Category::Music) {
        for header in get_headers(&category) {
            // ID3 gets false positives, so also require an HTTP "binary/" marker.
            if header == "ID3" {
                if bytes_contains(bytes, header.as_bytes()) && bytes_contains(bytes, b"binary/") {
                    return category;
                }
            } else if bytes_contains(bytes, header.as_bytes()) {
                return category;
            }
        }
    }

    // No category found, return All
    Category::All
}

// File headers for each category.
//
// `Category::Music` reuses the same OggS/ID3 headers as `Sounds` because
// Roblox stores music as raw audio in /sounds with no HTTP header. This lets
// `find_header` succeed on a music file and resolve its extension via the
// existing header→extension table in `extract_to_file`, instead of needing a
// separate magic-byte detector for the no-header path.
pub fn get_headers(category: &Category) -> Vec<&'static str> {
    match category {
        Category::Music => {
            vec!["OggS", "ID3", "WAVEfmt "]
        }
        Category::Sounds => {
            vec!["OggS", "ID3", "WAVEfmt "]
        }
        Category::Ktx => {
            vec!["KTX"]
        }
        Category::Rbxm => {
            vec!["<roblox!"]
        }
        Category::Images => {
            vec!["PNG", "WEBP"]
        }
        Category::All => {
            // Aggregate headers from every category except `All` and `Music`.
            // Music shares its headers with Sounds (see above) and is location-based
            // (/sounds), so including it here would just duplicate the audio headers.
            Category::iter()
                .filter(|&cat| cat != Category::All && cat != Category::Music)
                .flat_map(|cat| get_headers(&cat))
                .collect()
        }
    }
}

pub fn update_status(value: String) {
    let mut status = STATUS.lock().unwrap();
    *status = value;
    let mut request = REQUEST_REPAINT.lock().unwrap();
    *request = true;
}

pub fn update_progress(value: f32) {
    let mut progress = PROGRESS.lock().unwrap();
    *progress = value;
    let mut request = REQUEST_REPAINT.lock().unwrap();
    *request = true;
}

pub fn get_file_list() -> Arc<Vec<AssetInfo>> {
    // Snapshot: bumps the Arc refcount, doesn't clone the Vec.
    FILE_LIST.lock().unwrap().clone()
}

pub fn get_status() -> String {
    STATUS.lock().unwrap().clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_maybe_decompress_no_zstd() {
        let bytes = vec![1, 2, 3, 4];
        let result = maybe_decompress(bytes.clone());
        assert_eq!(result, bytes);
    }

    fn dummy_asset(name: &str) -> AssetInfo {
        AssetInfo {
            name: name.to_owned(),
            _size: 0,
            last_modified: None,
            from_file: true,
            from_sql: false,
            from_rbx_storage: false,
            category: Category::Music,
        }
    }

    #[test]
    fn selected_export_preserves_collisions() {
        let folder = std::env::temp_dir().join(format!(
            "roexport-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&folder).unwrap();
        let original = write_unique(folder.join("asset.png"), b"old").unwrap();
        let second = write_unique(original.clone(), b"new").unwrap();
        assert_eq!(fs::read(&original).unwrap(), b"old");
        assert_eq!(fs::read(&second).unwrap(), b"new");
        fs::remove_file(original).unwrap();
        fs::remove_file(second).unwrap();
        fs::remove_dir(folder).unwrap();
    }

    #[test]
    fn test_file_list_arc_snapshot() {
        *FILE_LIST.lock().unwrap() = Arc::new(vec![dummy_asset("apple")]);
        let snapshot = get_file_list();
        *FILE_LIST.lock().unwrap() = Arc::new(vec![dummy_asset("banana")]);
        assert_eq!(snapshot[0].name, "apple");
        assert_eq!(get_file_list()[0].name, "banana");
        clear_file_list();
    }

    #[test]
    fn test_bytes_search() {
        let haystack = b"hello world";
        assert_eq!(bytes_search(haystack, b"hello"), Some(0));
        assert_eq!(bytes_search(haystack, b"world"), Some(6));
        assert_eq!(bytes_search(haystack, b"rust"), None);
        assert_eq!(bytes_search(haystack, b""), None);
    }

    #[test]
    fn test_bytes_contains() {
        let haystack = b"hello world";
        assert!(bytes_contains(haystack, b"hello"));
        assert!(bytes_contains(haystack, b"world"));
        assert!(!bytes_contains(haystack, b"rust"));
        assert!(!bytes_contains(haystack, b""));
    }

    #[test]
    fn test_determine_category_png() {
        let png_bytes = b"\x89PNG\r\n\x1a\n";
        assert_eq!(determine_category(png_bytes), Category::Images);
    }

    #[test]
    fn test_determine_category_webp() {
        let webp_bytes = b"RIFF....WEBP";
        assert_eq!(determine_category(webp_bytes), Category::Images);
    }

    #[test]
    fn test_determine_category_ktx() {
        let ktx_bytes = b"\xABKTX 11\xBB";
        assert_eq!(determine_category(ktx_bytes), Category::Ktx);
    }

    #[test]
    fn test_determine_category_rbxm() {
        let rbxm_bytes = b"<roblox!";
        assert_eq!(determine_category(rbxm_bytes), Category::Rbxm);
    }

    #[test]
    fn test_determine_category_mp3() {
        // ID3 header requires "binary/" for Category::Sounds in this app
        let mp3_bytes = b"ID3...binary/";
        assert_eq!(determine_category(mp3_bytes), Category::Sounds);
    }

    #[test]
    fn test_determine_category_unknown() {
        let unknown_bytes = b"unknown data";
        assert_eq!(determine_category(unknown_bytes), Category::All);
    }

    #[test]
    fn test_get_headers() {
        assert!(get_headers(&Category::Images).contains(&"PNG"));
        assert!(get_headers(&Category::Images).contains(&"WEBP"));
        // Music reuses the audio headers so find_header can resolve its extension.
        assert!(get_headers(&Category::Music).contains(&"OggS"));
        assert!(get_headers(&Category::Music).contains(&"ID3"));
    }

    #[test]
    fn test_get_headers_all_excludes_music_duplicates() {
        // All aggregates every category except All and Music, so the audio
        // headers appear exactly once (from Sounds), not twice.
        let all = get_headers(&Category::All);
        let oggs = all.iter().filter(|&&h| h == "OggS").count();
        let id3 = all.iter().filter(|&&h| h == "ID3").count();
        assert_eq!(oggs, 1);
        assert_eq!(id3, 1);
    }

    #[test]
    fn test_extract_bytes_offset_underflow() {
        // The WEBP offset is 8. If the header is found at an index smaller than
        // the offset, the index must saturate to 0 instead of underflowing and
        // panicking with an out-of-bounds slice.
        let bytes = b"WEBPdata".to_vec();
        let result = extract_bytes("WEBP", bytes.clone());
        assert_eq!(result, bytes);
    }

    #[test]
    fn test_extract_bytes_png_offset() {
        // PNG has an offset of 1, so extraction starts one byte before "PNG".
        let bytes = b"\x89PNG\r\n".to_vec();
        let result = extract_bytes("PNG", bytes.clone());
        assert_eq!(result, bytes);
    }

    #[test]
    fn test_extract_bytes_no_header_returns_input() {
        let bytes = b"no header here".to_vec();
        let result = extract_bytes("OggS", bytes.clone());
        assert_eq!(result, bytes);
    }
}

pub fn get_progress() -> f32 {
    *PROGRESS.lock().unwrap()
}

pub fn get_list_task_running() -> bool {
    *LIST_TASK_RUNNING.lock().unwrap()
}

pub fn get_stop_list_running() -> bool {
    *STOP_LIST_RUNNING.lock().unwrap()
}

pub fn get_request_repaint() -> bool {
    let mut request_repaint = REQUEST_REPAINT.lock().unwrap();
    let old_request_repaint = *request_repaint;
    *request_repaint = false; // Set to false when this function is called to acknowledge
    old_request_repaint
}

// Delete the temp directory
pub fn clean_up() {
    if let Some(path) = TEMP_DIRECTORY.get() {
        if path.is_dir() && !path.is_symlink() {
            if let Err(e) = fs::remove_dir_all(path) {
                log_warn!("Temporary file cleanup: {e}");
            }
        }
    }

    match sql_database::clean_up() {
        Ok(_) => (),
        Err(e) => log_error!("Failed to clean up SQL database: {:?}", e),
    }
}
