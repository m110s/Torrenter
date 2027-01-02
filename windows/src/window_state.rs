//! Remembers the window position, size and maximized state between runs.
//!
//! Stored in %APPDATA%\torrenter\window-gpui.json, next to config.json
//! (GPUI works in logical pixels and also keeps the maximized state).

use gpui_kit::*;
use serde::{Deserialize, Serialize};

/// Kao Linux snimci ekrana
const DEFAULT_SIZE: (f32, f32) = (1200., 900.);
const MIN_VISIBLE: f32 = 80.;

#[derive(Serialize, Deserialize)]
struct Saved {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    #[serde(default)]
    maximized: bool,
}

/// Najmanji prozor. Širina je ista kao na Linuxu: slike u Settings › Appearance staju u jedan
/// red. Visina je manja (Linux 900): na laptopu sa skalom 150 % ima mesta za oko 670.
pub const MIN_WIDTH: f32 = 700.;
pub const MIN_HEIGHT: f32 = 560.;

fn config_dir() -> std::path::PathBuf {
    let path = torrenter_core::config::AppConfig::config_path();
    path.parent().map(|p| p.to_path_buf()).unwrap_or_default()
}

fn path() -> std::path::PathBuf {
    config_dir().join("window-gpui.json")
}

/// Bounds to open the window with: the saved ones if they are still on a
/// connected display, otherwise the default size centered.
pub fn restore(cx: &App) -> WindowBounds {
    let default = || {
        WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(DEFAULT_SIZE.0), px(DEFAULT_SIZE.1)),
            cx,
        ))
    };
    let Some(s) = std::fs::read_to_string(path())
        .ok()
        .and_then(|t| serde_json::from_str::<Saved>(&t).ok())
    else {
        return default();
    };
    if s.width < 400. || s.height < 300. {
        return default();
    }
    let bounds = Bounds::new(point(px(s.x), px(s.y)), size(px(s.width.max(MIN_WIDTH)), px(s.height.max(MIN_HEIGHT))));
    // The title bar must be on some display, or the window is unreachable
    // (for example after unplugging a monitor).
    let title_bar = Bounds::new(bounds.origin, size(px(s.width.min(MIN_VISIBLE * 4.)), px(MIN_VISIBLE / 2.)));
    if !cx.displays().iter().any(|d| d.bounds().intersects(&title_bar)) {
        return default();
    }
    if s.maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}

pub fn save(bounds: WindowBounds) {
    let (b, maximized) = match bounds {
        WindowBounds::Windowed(b) => (b, false),
        WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b) => (b, true),
    };
    let saved = Saved {
        x: f32::from(b.origin.x),
        y: f32::from(b.origin.y),
        width: f32::from(b.size.width),
        height: f32::from(b.size.height),
        maximized,
    };
    if let Ok(text) = serde_json::to_string_pretty(&saved) {
        let _ = std::fs::create_dir_all(config_dir());
        let _ = std::fs::write(path(), text);
    }
}

/// Posle širenja prozora: ako je desna ivica izašla van ekrana, pomeri ga ulevo
/// (`Window::resize` ne menja mesto, a na Linuxu o tome brine kompozitor).
#[cfg(windows)]
pub fn keep_on_screen(window: &Window, cx: &mut App) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else { return };
    let hwnd = handle.hwnd.get();
    // GPUI menja veličinu tek kad se ovaj događaj završi; pomeranje ide posle nje, i to van
    // pozajmljenog prozora (SetWindowPos odmah šalje poruke istom prozoru)
    cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(20)).await;
        unsafe { shift_into_work_area(hwnd as winapi::shared::windef::HWND) };
    })
    .detach();
}

#[cfg(not(windows))]
pub fn keep_on_screen(_: &Window, _: &mut App) {}

#[cfg(windows)]
unsafe fn shift_into_work_area(hwnd: winapi::shared::windef::HWND) {
    use winapi::um::winuser::*;
    let mut rect = std::mem::zeroed();
    let mut info: MONITORINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if GetWindowRect(hwnd, &mut rect) == 0 || GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info) == 0 {
        return;
    }
    let overflow = rect.right - info.rcWork.right;
    if overflow > 0 {
        let left = (rect.left - overflow).max(info.rcWork.left);
        SetWindowPos(hwnd, std::ptr::null_mut(), left, rect.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// HWND (0 kad ga nema)
pub fn handle(window: &Window) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get(),
        _ => 0,
    }
}

/// Koliko prozor može da se proširi na svom ekranu
#[cfg(windows)]
pub fn room_to_grow(window: &Window, _: &App) -> f32 {
    unsafe { place_and_screen(handle(window)) }
        .map_or(0., |(rect, screen)| ((screen.right - screen.left) - (rect.right - rect.left)) as f32 / window.scale_factor())
}

#[cfg(not(windows))]
pub fn room_to_grow(window: &Window, cx: &App) -> f32 {
    window.display(cx).map_or(0., |display| f32::from(display.bounds().size.width - window.viewport_size().width))
}

/// Prozor se širi ili sužava kadar po kadar (panel sa sajtom). Ako bi desna ivica izašla van
/// ekrana, pomera se ulevo; pri sužavanju se vraća odakle je pošao.
pub struct Grow {
    #[cfg_attr(not(windows), allow(dead_code))]
    hwnd: isize,
    /// (leva ivica, širina) celog prozora, u pikselima ekrana
    from: (i32, i32),
    to: (i32, i32),
    /// Širina sadržaja na kraju, u logičkim pikselima
    target: f32,
}

impl Grow {
    /// `moved` = (pre, posle) iz [`Grow::moves`] širenja, kad se sužava
    pub fn new(window: &Window, by: f32, moved: Option<(i32, i32)>) -> Option<Self> {
        let target = f32::from(window.viewport_size().width) + by;
        #[cfg(windows)]
        {
            let hwnd = handle(window);
            let (rect, screen) = unsafe { place_and_screen(hwnd) }?;
            let width = rect.right - rect.left;
            let to_width = width + (by * window.scale_factor()).round() as i32;
            let to_left = match moved {
                // Korisnik ga u međuvremenu nije pomerio
                Some((before, after)) if after == rect.left => before,
                _ => (rect.left - (rect.left + to_width - screen.right).max(0)).max(screen.left.min(rect.left)),
            };
            Some(Self { hwnd, from: (rect.left, width), to: (to_left, to_width), target })
        }
        #[cfg(not(windows))]
        {
            let _ = moved;
            let width = f32::from(window.viewport_size().width) as i32;
            Some(Self { hwnd: 0, from: (0, width), to: (0, target as i32), target })
        }
    }

    /// (pre, posle) kad je leva ivica morala da se pomeri
    pub fn moves(&self) -> Option<(i32, i32)> {
        (self.from.0 != self.to.0).then_some((self.from.0, self.to.0))
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    /// `part`: 0 = početak, 1 = kraj
    pub fn apply(&self, part: f32, window: &mut Window, cx: &mut App) {
        let at = |from: i32, to: i32| from + ((to - from) as f32 * part).round() as i32;
        let (left, width) = (at(self.from.0, self.to.0), at(self.from.1, self.to.1));
        #[cfg(windows)]
        {
            let (hwnd, _) = (self.hwnd, window);
            // Van pozajmljenog prozora: SetWindowPos odmah šalje poruke istom prozoru
            cx.spawn(async move |_| unsafe {
                use winapi::um::winuser::*;
                let hwnd = hwnd as winapi::shared::windef::HWND;
                let mut rect = std::mem::zeroed();
                if GetWindowRect(hwnd, &mut rect) != 0 && (rect.left, rect.right - rect.left) != (left, width) {
                    let flags = SWP_NOZORDER | SWP_NOACTIVATE;
                    SetWindowPos(hwnd, std::ptr::null_mut(), left, rect.top, width, rect.bottom - rect.top, flags);
                }
            })
            .detach();
        }
        #[cfg(not(windows))]
        {
            let _ = (left, cx);
            if f32::from(window.viewport_size().width) as i32 != width {
                window.resize(size(px(width as f32), window.viewport_size().height));
            }
        }
    }
}

/// Prozor i radna površina njegovog ekrana
#[cfg(windows)]
unsafe fn place_and_screen(hwnd: isize) -> Option<(winapi::shared::windef::RECT, winapi::shared::windef::RECT)> {
    use winapi::um::winuser::*;
    let hwnd = hwnd as winapi::shared::windef::HWND;
    let mut rect = std::mem::zeroed();
    let mut info: MONITORINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    let found = GetWindowRect(hwnd, &mut rect) != 0 && GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info) != 0;
    found.then_some((rect, info.rcWork))
}

/// Mica i ivica prozora prate temu APLIKACIJE. GPUI ih vezuje za temu sistema, pa je tamna tema
/// na svetlom Windows-u imala svetlu pozadinu ispod svetlog teksta.
#[cfg(windows)]
pub fn set_dark_frame(window: &Window, dark: bool, cx: &mut App) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else { return };
    let hwnd = handle.hwnd.get();
    // Pri promeni teme sistema GPUI upisuje svoje tek POSLE našeg događaja
    cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(20)).await;
        unsafe { set_dark_attribute(hwnd as winapi::shared::windef::HWND, dark) };
    })
    .detach();
    unsafe { set_dark_attribute(hwnd as winapi::shared::windef::HWND, dark) };
}

#[cfg(not(windows))]
pub fn set_dark_frame(_: &Window, _: bool, _: &mut App) {}

#[cfg(windows)]
unsafe fn set_dark_attribute(hwnd: winapi::shared::windef::HWND, dark: bool) {
    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    let value: winapi::shared::minwindef::BOOL = dark.into();
    winapi::um::dwmapi::DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE,
        &value as *const _ as _,
        std::mem::size_of_val(&value) as u32,
    );
}
