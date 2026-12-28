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
// Asset lists are `Arc<Vec<AssetInfo>>` so the GUI can snapshot them per-frame
// with a refcount bump instead of a deep clone; writers use `Arc::make_mut` for
// copy-on-write (clones only when a reader holds the previous snapshot).
static FILE_LIST: LazyLock<Mutex<Arc<Vec<AssetInfo>>>> =
    LazyLock::new(|| Mutex::new(Arc::new(Vec::new())));
static REQUEST_REPAINT: LazyLock<Mutex<bool>> = LazyLock::new(|| Mutex::new(false));
static PROGRESS: LazyLock<Mutex<f32>> = LazyLock::new(|| Mutex::new(1.0));
static LIST_TASK_RUNNING: LazyLock<Mutex<bool>> = LazyLock::new(|| Mutex::new(false));
static STOP_LIST_RUNNING: LazyLock<Mutex<bool>> = LazyLock::new(|| Mutex::new(false));
static FILTERED_FILE_LIST: LazyLock<Mutex<Arc<Vec<AssetInfo>>>> =
    LazyLock::new(|| Mutex::new(Arc::new(Vec::new())));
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

// Define local functions
fn update_file_list(value: AssetInfo, cli_list_mode: bool) {
    // cli_list_mode will print out to console
    // It is done this way so it can read files and print to console in the same stage
    if cli_list_mode {
        println!("{}", value.name);
    }
    let mut file_list = FILE_LIST.lock().unwrap();
    // make_mut clones only if a snapshot is still being read elsewhere.
    Arc::make_mut(&mut file_list).push(value);
    REVISION.fetch_add(1, Ordering::Relaxed);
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
    let request = REQUEST.fetch_add(1, Ordering::SeqCst) + 1;
    *LIST_TASK_RUNNING.lock().unwrap() = true;
    *STOP_LIST_RUNNING.lock().unwrap() = true;
    clear_file_list();
    let handle = thread::spawn(move || {
        let _scan = SCAN.lock().unwrap();
        if request != REQUEST.load(Ordering::SeqCst) {
            return;
        }
        *STOP_LIST_RUNNING.lock().unwrap() = false;
        let locale = locale::get_locale(None);
        clear_file_list();
        sql_database::refresh(category, cli_list_mode, &locale);
        cache_directory::refresh(category, cli_list_mode, &locale);
        rbx_storage_directory::refresh(category, cli_list_mode, &locale);
        if request == REQUEST.load(Ordering::SeqCst) {
            *LIST_TASK_RUNNING.lock().unwrap() = false;
            update_status(locale::get_message(&locale, "idling", None));
        }
    });
    if yield_for_thread {
        let _ = handle.join();
    }
}

pub fn extract_to_file(
    asset: AssetInfo,
    destination: PathBuf,
    add_extension: bool,
) -> Result<PathBuf, std::io::Error> {
    let mut destination = destination.clone(); // Get own mutable destination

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

    fs::write(&destination, extracted_bytes)?;

    if let Some(sys_modified_time) = asset.last_modified {
        let modified_time = filetime::FileTime::from_system_time(sys_modified_time);
        match filetime::set_file_times(&destination, modified_time, modified_time) {
            Ok(_) => (),
            Err(e) => log_error!("Failed to write file modification time {}", e),
        };
    }

    Ok(destination)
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
                match extract_to_file(entry.clone(), destination.join(safe_name(&name)), true) {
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

pub fn filter_file_list(query: String) {
    let query_lower = query.to_lowercase();
    let file_list = get_file_list(); // Snapshot (Arc refcount bump)

    // Match case-insensitively on name and alias; collect once and assign under
    // a single lock rather than locking per match.
    let filtered: Vec<AssetInfo> = file_list
        .iter()
        .filter(|file| {
            file.name.to_lowercase().contains(&query_lower)
                || config::get_asset_alias(&file.name)
                    .to_lowercase()
                    .contains(&query_lower)
        })
        .cloned()
        .collect();

    *FILTERED_FILE_LIST.lock().unwrap() = Arc::new(filtered);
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

pub fn get_filtered_file_list() -> Arc<Vec<AssetInfo>> {
    FILTERED_FILE_LIST.lock().unwrap().clone()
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

    // A snapshot from get_file_list() must stay stable after later writes (the
    // copy-on-write guarantee the GUI relies on), and filter_file_list must
    // produce the matching subset. Kept in one test to avoid racing other tests
    // over the global list.
    #[test]
    fn test_file_list_arc_snapshot_and_filter() {
        clear_file_list();
        update_file_list(dummy_asset("apple"), false);

        // Take a snapshot, then mutate the live list.
        let snapshot = get_file_list();
        assert_eq!(snapshot.len(), 1);
        update_file_list(dummy_asset("banana"), false);

        // The snapshot is unchanged; the live list reflects the new push.
        assert_eq!(snapshot.len(), 1, "snapshot must not see later writes");
        assert_eq!(snapshot[0].name, "apple");
        let live = get_file_list();
        assert_eq!(live.len(), 2);
        // The write should have copied-on-write to a fresh allocation.
        assert!(!Arc::ptr_eq(&snapshot, &live));

        // Filtering matches on the asset name (case-insensitive).
        filter_file_list("APP".to_owned());
        let filtered = get_filtered_file_list();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "apple");

        clear_file_list();
        assert_eq!(get_file_list().len(), 0);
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
