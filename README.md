# Merrick's RoExtract

A Windows desktop app for browsing and exporting local Roblox cache files. It reads the HTTP cache, the SQLite database and the rbx-storage directory. You can change those paths in **Settings**.

[Download the latest Windows x64 installer](https://github.com/MerrickBro/Roblox-Cache-Extractor/releases/latest/download/Roblox-Cache-Extractor-Setup-x64.exe)

## Updates

Click the version in the header or **About** to check GitHub and download a newer installer. This works even when scheduled checks are off and leaves your update preference unchanged. **What's new** opens the release notes. Portable copies show a direct download link.

In **Settings** or **About**, choose **Auto** (installed copies), **Notify** or **Off**. Installed copies check this repository for stable releases every three hours by default. Auto verifies the installer against GitHub’s SHA-256 digest and installs it when you exit. **Install now** reopens the app after updating. **Check now** also works with automatic checks off. Portable copies offer a download link and never silently run an installer.

## Preview files

Select a row with **Preview** enabled to open a resizable pane on the right. Switching files or tabs stops playback.

- **Sounds and Music** support Ogg Vorbis, MP3 and WAV previews. Press **Space** or click **Play** to start or pause. Click or drag on the waveform to seek. The volume slider affects only RoExtract and starts at 30%.
- **RBXM Files** uses the Windows preview handler from MerrickBro's Model-Viewer with its Roblox expansion. The pane appears automatically when RoExtract detects the installed viewer. Use **Open in Model-Viewer** for the full app. Without the viewer the list uses the full window.
- **Images** has an optional thumbnail grid. Set the thumbnail size in Settings.

## Find and export

| Shortcut | Action |
| --- | --- |
| Ctrl + F | Search filenames and aliases |
| Ctrl + 1 through 8 | Switch tabs |
| F5 | Refresh the list |
| F2 | Rename a selected file locally |
| Ctrl + E | Export the selected file |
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
