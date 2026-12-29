//! Optional Windows Explorer preview component installed by MerrickBro's Model-Viewer.
//! The COM apartment owns the handler and its window for the entire preview.
use std::{path::PathBuf, sync::mpsc, time::Duration};
use windows::{
    core::{Interface, GUID, HSTRING},
    Win32::{
        Foundation::{HWND, RECT},
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_APARTMENTTHREADED,
        },
        UI::{
            Shell::{IPreviewHandler, PropertiesSystem::IInitializeWithFile},
            WindowsAndMessaging::{
                DispatchMessageW, GetWindowLongW, PeekMessageW, SetWindowLongW, TranslateMessage,
                GWL_STYLE, MSG, PM_REMOVE, WS_CLIPCHILDREN,
            },
        },
    },
};
use winreg::{enums::*, RegKey};

const VIEWER: GUID = GUID::from_u128(0x8d0f9c57_3b0e_4e0b_9b53_6a1f7c2e4d90);
const KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{A2E9C6B4-71D3-4C58-9F0E-5B8D1C3E7A46}_is1";

pub fn installed(needs_roblox: bool) -> Option<PathBuf> {
    let dirs = [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER]
        .into_iter()
        .filter_map(|hive| {
            RegKey::predef(hive)
                .open_subkey(KEY)
                .ok()?
                .get_value::<String, _>("InstallLocation")
                .ok()
                .map(PathBuf::from)
        });
    let standard = ["ProgramW6432", "ProgramFiles", "LOCALAPPDATA"]
        .into_iter()
        .filter_map(|k| {
            std::env::var_os(k).map(|dir| {
                if k == "LOCALAPPDATA" {
                    PathBuf::from(dir).join("Programs")
                } else {
                    dir.into()
                }
            })
        })
        .map(|dir| dir.join("Model-Viewer"));
    dirs.chain(standard)
        .find(|dir| {
            dir.join("Model-Viewer.exe").is_file()
                && (!needs_roblox || dir.join("ui/ext/roblox.js").is_file())
        })
        .map(|dir| dir.join("Model-Viewer.exe"))
}

pub fn parent(cc: &eframe::CreationContext<'_>) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match cc.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => {
            let id = handle.hwnd.get();
            // Keep OpenGL clears from painting over the embedded native WebView.
            unsafe {
                let hwnd = HWND(id as _);
                let style = GetWindowLongW(hwnd, GWL_STYLE);
                if style as u32 & WS_CLIPCHILDREN.0 == 0 {
                    SetWindowLongW(hwnd, GWL_STYLE, style | WS_CLIPCHILDREN.0 as i32);
                }
            }
            id
        }
        _ => 0,
    }
}

pub struct Host {
    tx: mpsc::Sender<RECT>,
    result: mpsc::Receiver<Result<(), String>>,
    rect: RECT,
    failed: bool,
}
impl Host {
    pub fn start(parent: isize, path: PathBuf, ctx: egui::Context) -> Self {
        let (tx, rx) = mpsc::channel();
        let (report, result) = mpsc::channel();
        std::thread::spawn(move || {
            let Ok(first) = rx.recv() else { return };
            // Never wait for WinForms on the main UI thread. SetParent can send it messages.
            unsafe {
                let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                if init.is_err() {
                    let _ = report.send(Err(init.to_string()));
                    ctx.request_repaint();
                    return;
                }
                let run = || -> windows::core::Result<()> {
                    let handler: IPreviewHandler =
                        CoCreateInstance(&VIEWER, None, CLSCTX_INPROC_SERVER)?;
                    let file: IInitializeWithFile = handler.cast()?;
                    file.Initialize(&HSTRING::from(path.as_os_str()), 0)?;
                    handler.SetWindow(HWND(parent as _), &first)?;
                    handler.DoPreview()?;
                    let _ = report.send(Ok(()));
                    ctx.request_repaint();
                    let mut msg = MSG::default();
                    loop {
                        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                        match rx.recv_timeout(Duration::from_millis(32)) {
                            Ok(mut rect) => {
                                while let Ok(next) = rx.try_recv() {
                                    rect = next;
                                }
                                if let Err(e) = handler.SetRect(&rect) {
                                    let _ = handler.Unload();
                                    return Err(e);
                                }
                            }
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                            Err(mpsc::RecvTimeoutError::Timeout) => {}
                        }
                    }
                    handler.Unload()
                };
                if let Err(e) = run() {
                    let _ = report.send(Err(e.to_string()));
                    ctx.request_repaint();
                }
                CoUninitialize();
            }
        });
        Self {
            tx,
            result,
            rect: RECT::default(),
            failed: false,
        }
    }
    pub fn place(&mut self, ui: &egui::Ui, rect: egui::Rect) -> bool {
        let px = ui.ctx().pixels_per_point();
        let bounds = RECT {
            left: (rect.left() * px).round() as i32,
            top: (rect.top() * px).round() as i32,
            right: (rect.right() * px).round() as i32,
            bottom: (rect.bottom() * px).round() as i32,
        };
        if self.rect != bounds && !self.failed {
            self.rect = bounds;
            if self.tx.send(bounds).is_err() {
                self.failed = true;
            }
        }
        for result in self.result.try_iter() {
            if let Err(error) = result {
                log_warn!("Model-Viewer preview: {error}");
                self.failed = true;
            }
        }
        !self.failed
    }
}
