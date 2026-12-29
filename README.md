# Merrick's RoExtract

A Windows desktop app for browsing and exporting local Roblox cache files. It reads the HTTP cache, the SQLite database and the rbx-storage directory. You can change those paths in **Settings**.

[Download the latest Windows x64 installer](https://github.com/MerrickBro/Roblox-Cache-Extractor/releases/latest/download/Roblox-Cache-Extractor-Setup-x64.exe)

## Updates

Click the version in the header or **About** to check GitHub and download a newer installer. This works even when scheduled checks are off and leaves your update preference unchanged. **What's new** opens the release notes. Portable copies show a direct download link.

In **Settings** or **About**, choose **Auto** (installed copies), **Notify** or **Off**. Installed copies check this repository for stable releases every three hours by default. Auto verifies the installer against GitHub’s SHA-256 digest and installs it when you exit. **Install now** reopens the app after updating. **Check now** also works with automatic checks off. Portable copies offer a download link and never silently run an installer.

The window remembers its size, position and maximized state independently of Asset Downloader. If a monitor is disconnected, the window moves onto an available screen.

## Browse and export

- **Sort** changes the order in lists and image grids. Choose newest, oldest, name, size, source or favorites first. Click **File name**, **Modified** or **Size** to reverse the order. **Source** groups files by location.
- **Live** checks the current category for changes every six seconds and periodically rescans it. New entries get a **NEW** marker. Click the count to filter, then **Seen** to clear the markers. The baseline resets when you switch categories.
- Ctrl+click toggles individual files. Shift+click or Shift+arrow selects a range. **Select all** acts on the visible results. **Export (N)** writes the selected files into a folder, adding numbered suffixes for collisions. **Extract all** still includes hidden files in the category.
- Use **Star** on a selection and **Favorites** to show starred files. Favorites follow cache entries and do not preserve a deleted file.
- Drop a cache root, `http`, `sounds` or `rbx-storage` directory to set the source. Drop one supported image, sound, RBXM or KTX file (up to 128 MB) for a local preview. Press Esc to return to the cache.
- **Settings** lets you reassign shortcuts and share Dark, Light or System mode and a Mint, Blue or Amber accent with Asset Downloader. Only theme and accent are shared in `%APPDATA%\MerrickBro\appearance.json`.

## KTX textures

Select a KTX file with **Preview** enabled. RoExtract shows the base level of a supported 2D texture on a temporary GLB plane in [Model-Viewer](https://github.com/MerrickBro/Model-Viewer). **Open in Model-Viewer** opens the plane in a separate window. Texture previews use the standard viewer. The Roblox expansion is needed only for RBXM files. Export keeps the original texture payload.

The decoder handles common KTX and KTX2 formats, including 8-bit RGB/RGBA, BC1–5, BC7, ETC1/ETC2 and ASTC. KTX2 with Zstandard is supported. Basis Universal, cubemaps, arrays, volumes and images over 16 megapixels aren't previewed. Texture decoding uses [texture2ddecoder](https://crates.io/crates/texture2ddecoder) under its [MIT license](assets/texture2ddecoder-LICENSE.txt).

## Preview files

Select a row with **Preview** enabled to open a resizable pane on the right. Switching files or tabs stops playback.

- **Sounds and Music** support Ogg Vorbis, MP3 and WAV previews. Press **Space** or click **Play** to start or pause. Click or drag on the waveform to seek. Enable **Loop** to repeat the active clip. The volume slider affects only RoExtract and starts at 30%.
- **RBXM Files** uses the Windows preview handler from MerrickBro's Model-Viewer with its Roblox expansion. The pane appears automatically when RoExtract detects the installed viewer. Use **Open in Model-Viewer** for the full app. Without the viewer the list uses the full window.
- **Images** has an optional thumbnail grid. Set the thumbnail size in Settings.

## Find and export

| Shortcut | Action |
| --- | --- |
| Ctrl + F | Search filenames and aliases |
| Ctrl + 1 through 8 | Switch tabs |
| F5 | Refresh the list |
| F2 | Rename a selected file locally |
| Ctrl + A | Select or deselect visible files |
| Ctrl + B | Toggle favorite for selection |
| Space | Play or pause sound |
| Ctrl + E | Export selected files |
| F3 | Export the entire category, including files hidden by search |

Searches, aliases, source locations, export folder, volume and other preferences are saved under `%APPDATA%\Merrick's RoExtract\settings.json`. Updating or uninstalling the app leaves that file in place.

Previewing and exporting leave the cache unchanged. **Clear cache**, **Copy** and **Swap** change local cache data. Only use them when you intend to modify that data.

## Build on Windows x64

Install stable Rust for the MSVC toolchain, the Visual Studio C++ build tools and a Windows SDK. Run these commands in a developer PowerShell at the repository root.

```powershell
cargo test --locked --release
cargo build --locked --release
```

The portable executable is `target\release\RoExtract.exe`. To package it, run `ISCC.exe installer.iss` with Inno Setup 7. The per-user installer appears in `release\`. Model-Viewer is optional and installed separately.

On pushes to `main`, GitHub Actions tests, builds and publishes the installer. The patch number increments with each first-parent commit since `VERSION` was changed. To start a new version series, set that file to a higher three-part version. Set `APP_VERSION` and pass the same value to ISCC via `/DVersion=...` to reproduce a release locally.

## Credits and support

Based on [RoExtract 1.0.7 by AeEn123 and contributors](https://github.com/AeEn123/RoExtract/releases/tag/v1.0.7) under the [MIT license](LICENSE). Uses [3270](https://github.com/rbanffy/3270font) under its [font license](assets/3270-LICENSE.txt). Audio playback uses [Rodio](https://github.com/RustAudio/rodio) and [Symphonia](https://github.com/pdeljanov/Symphonia).

[MerrickBro](https://merrickbro.org/) · [Ko-fi](https://ko-fi.com/merrickbro) · [Buy Me a Coffee](https://buymeacoffee.com/merrickbro) · [M-A-B on Roblox](https://www.roblox.com/communities/16951135/M-A-B)
