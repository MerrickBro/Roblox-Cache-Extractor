//! Keep an outer, normal-state rectangle in screen pixels. Unlike workspace
//! coordinates this supports monitors to the left and above the primary one.
use crate::config;
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST},
    UI::WindowsAndMessaging::{
        GetWindowRect, IsIconic, IsZoomed, SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER,
    },
};

type Bounds = [i32; 4];
fn fit([x, y, w, h]: Bounds, area: RECT) -> Bounds {
    let width = w.min(area.right - area.left);
    let height = h.min(area.bottom - area.top);
    [
        x.clamp(area.left, area.right - width),
        y.clamp(area.top, area.bottom - height),
        width,
        height,
    ]
}

pub fn restore(parent: isize, ctx: &egui::Context) {
    let Some([x, y, w, h]) = config::window_bounds() else {
        return;
    };
    if parent == 0
        || !(-100000..=100000).contains(&x)
        || !(-100000..=100000).contains(&y)
        || !(300..=32768).contains(&w)
        || !(200..=32768).contains(&h)
    {
        return;
    }
    let rect = RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    };
    unsafe {
        let monitor = MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return;
        }
        let [x, y, w, h] = fit([x, y, w, h], info.rcWork);
        if SetWindowPos(
            HWND(parent as _),
            None,
            x,
            y,
            w,
            h,
            SWP_NOACTIVATE | SWP_NOZORDER,
        )
        .is_err()
        {
            return;
        }
    }
    if config::get_config_bool("window_maximized") == Some(true) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
    }
}

pub fn remember(parent: isize) {
    if parent == 0 {
        return;
    }
    let hwnd = HWND(parent as _);
    unsafe {
        let mut rect = RECT::default();
        if IsIconic(hwnd).as_bool() || GetWindowRect(hwnd, &mut rect).is_err() {
            return;
        }
        let maximized = IsZoomed(hwnd).as_bool();
        if !maximized {
            let bounds = [
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
            ];
            if bounds[2] < 300 || bounds[3] < 200 {
                return;
            }
            if Some(bounds) != config::window_bounds() {
                config::set_config_value("window_bounds", serde_json::json!(bounds));
            }
        }
        config::set_config_value("window_maximized", maximized.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn monitor_work_area() {
        let left = RECT {
            left: -1920,
            top: -140,
            right: 0,
            bottom: 900,
        };
        assert_eq!(fit([-1480, 44, 950, 720], left), [-1480, 44, 950, 720]);
        assert_eq!(
            fit([4000, -2000, 2400, 1800], left),
            [-1920, -140, 1920, 1040]
        );
        assert_eq!(fit([-2300, 800, 900, 600], left), [-1920, 300, 900, 600]);
    }
}
