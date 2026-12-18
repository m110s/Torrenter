//! Tray ikonica (Linux: tray.rs sa ksni) — Windows notification area: levi klik
//! prikazuje prozor, desni daje meni (Show Torrenter, Resume All, Pause All, Alternative
//! Speed Limits, Quit). Postoji samo kad je uključena opcija Preferences › General ›
//! „Keep running in the tray“; tada zatvaranje prozora samo sakrije prozor.
//!
//! GPUI nema tray: Shell_NotifyIconW sa sopstvenim (nevidljivim) prozorom u svojoj
//! niti i svojom petljom poruka; događaji idu u aplikaciju kroz kanal. Na drugim
//! sistemima (test na Linuxu) tray ne postoji i opcija je neaktivna.

use futures::channel::mpsc::UnboundedSender;
use gpui_kit::Window;

#[derive(Clone, Copy, Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum TrayEvent {
    Show,
    ResumeAll,
    PauseAll,
    AltSpeed(bool),
    Quit,
}

pub use imp::{Tray, hide_window, is_available, show_window};

#[cfg(not(windows))]
mod imp {
    use super::*;

    pub fn is_available() -> bool {
        false
    }

    pub struct Tray;

    impl Tray {
        pub fn start(_: UnboundedSender<TrayEvent>) -> Option<Tray> {
            None
        }
        pub fn update(&self, _: &str, _: Option<bool>) {}
        pub fn notify(&self, _: &str, _: &str) {}
    }

    pub fn hide_window(window: &Window) {
        window.minimize_window();
    }

    pub fn show_window(window: &Window) {
        window.activate_window();
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::cell::RefCell;
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use winapi::shared::minwindef::{DWORD, LPARAM, LRESULT, UINT, WPARAM};
    use winapi::shared::windef::{HICON, HWND, POINT};
    use winapi::um::libloaderapi::GetModuleHandleW;
    use winapi::um::shellapi::{
        NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
        Shell_NotifyIconW,
    };
    use winapi::um::winuser::*;

    const WM_TRAY: UINT = WM_APP + 1;
    const ID_SHOW: usize = 1;
    const ID_RESUME: usize = 2;
    const ID_PAUSE: usize = 3;
    const ID_ALT: usize = 4;
    const ID_QUIT: usize = 5;

    pub fn is_available() -> bool {
        true
    }

    /// Dok postoji, ikonica je u tray-u; Drop je uklanja
    pub struct Tray {
        hwnd: usize,
        alt: Arc<AtomicBool>,
        last_tip: Mutex<String>,
    }

    struct State {
        tx: UnboundedSender<TrayEvent>,
        alt: Arc<AtomicBool>,
        /// Explorer je ponovo pokrenut → ikonicu treba dodati iznova
        taskbar_created: UINT,
    }

    thread_local! {
        static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    /// Tekst u fiksni niz (skraćen, sa nulom na kraju)
    fn copy_into(dst: &mut [u16], text: &str) {
        let max = dst.len() - 1;
        let mut n = 0;
        for unit in text.encode_utf16().take(max) {
            dst[n] = unit;
            n += 1;
        }
        dst[n] = 0;
    }

    fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as DWORD;
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid
    }

    unsafe fn add_icon(hwnd: HWND) {
        let mut nid = icon_data(hwnd);
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY;
        // Ikonica aplikacije iz .exe (resurs 1, build.rs), mala veličina
        nid.hIcon = LoadImageW(
            GetModuleHandleW(null()),
            MAKEINTRESOURCEW(1),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            0,
        ) as HICON;
        copy_into(&mut nid.szTip, "Torrenter WinUI");
        Shell_NotifyIconW(NIM_ADD, &mut nid);
    }

    fn send(event: TrayEvent) {
        STATE.with(|s| {
            if let Some(state) = s.borrow().as_ref() {
                let _ = state.tx.unbounded_send(event);
            }
        });
    }

    unsafe fn show_menu(hwnd: HWND) {
        let alt = STATE.with(|s| s.borrow().as_ref().map(|s| s.alt.load(Ordering::SeqCst))).unwrap_or(false);
        let menu = CreatePopupMenu();
        let item = |id: usize, text: &str, flags: UINT| {
            let text = wide(text);
            AppendMenuW(menu, MF_STRING | flags, id, text.as_ptr());
        };
        item(ID_SHOW, "Show Torrenter", 0);
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        item(ID_RESUME, "Resume All", 0);
        item(ID_PAUSE, "Pause All", 0);
        item(ID_ALT, "Alternative Speed Limits", if alt { MF_CHECKED } else { 0 });
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        item(ID_QUIT, "Quit", 0);
        SetMenuDefaultItem(menu, ID_SHOW as UINT, 0);

        let mut pt: POINT = std::mem::zeroed();
        GetCursorPos(&mut pt);
        // Bez ovoga meni ne nestaje kad se klikne pored njega
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, pt.x, pt.y, 0, hwnd, null());
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);

        let event = match cmd as usize {
            ID_SHOW => TrayEvent::Show,
            ID_RESUME => TrayEvent::ResumeAll,
            ID_PAUSE => TrayEvent::PauseAll,
            ID_ALT => TrayEvent::AltSpeed(!alt),
            ID_QUIT => TrayEvent::Quit,
            _ => return,
        };
        send(event);
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: UINT, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_TRAY => {
                match (lparam & 0xFFFF) as UINT {
                    WM_LBUTTONUP => send(TrayEvent::Show),
                    WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd),
                    _ => {}
                }
                0
            }
            WM_CLOSE => {
                let mut nid = icon_data(hwnd);
                Shell_NotifyIconW(NIM_DELETE, &mut nid);
                DestroyWindow(hwnd);
                0
            }
            WM_DESTROY => {
                // Zatvara kanal → petlja događaja u aplikaciji se završava
                STATE.with(|s| s.borrow_mut().take());
                PostQuitMessage(0);
                0
            }
            _ => {
                let taskbar_created = STATE.with(|s| s.borrow().as_ref().map(|s| s.taskbar_created));
                if taskbar_created == Some(msg) {
                    add_icon(hwnd);
                    return 0;
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
    }

    impl Tray {
        pub fn start(tx: UnboundedSender<TrayEvent>) -> Option<Tray> {
            let alt = Arc::new(AtomicBool::new(false));
            let thread_alt = alt.clone();
            let (hwnd_tx, hwnd_rx) = std::sync::mpsc::channel::<usize>();
            std::thread::spawn(move || unsafe {
                let class = wide("TorrenterTrayWindow");
                let instance = GetModuleHandleW(null());
                let mut wc: WNDCLASSW = std::mem::zeroed();
                wc.lpfnWndProc = Some(wndproc);
                wc.hInstance = instance;
                wc.lpszClassName = class.as_ptr();
                // Drugi start (opcija isključena pa uključena): klasa već postoji — u redu
                RegisterClassW(&wc);
                let hwnd = CreateWindowExW(
                    0,
                    class.as_ptr(),
                    class.as_ptr(),
                    WS_OVERLAPPED,
                    0,
                    0,
                    0,
                    0,
                    null_mut(),
                    null_mut(),
                    instance,
                    null_mut(),
                );
                if hwnd.is_null() {
                    let _ = hwnd_tx.send(0);
                    return;
                }
                let taskbar_created = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
                STATE.with(|s| *s.borrow_mut() = Some(State { tx, alt: thread_alt, taskbar_created }));
                add_icon(hwnd);
                let _ = hwnd_tx.send(hwnd as usize);
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            });
            let hwnd = hwnd_rx.recv().ok().filter(|h| *h != 0)?;
            Some(Tray { hwnd, alt, last_tip: Mutex::new(String::new()) })
        }

        /// Tooltip (brzine) i kvačica kornjače u meniju; posle svakog osvežavanja liste
        pub fn update(&self, tip: &str, alt: Option<bool>) {
            if let Some(alt) = alt {
                self.alt.store(alt, Ordering::SeqCst);
            }
            if let Ok(mut last) = self.last_tip.lock() {
                if *last == tip {
                    return;
                }
                *last = tip.to_string();
            }
            let mut nid = icon_data(self.hwnd as HWND);
            nid.uFlags = NIF_TIP;
            copy_into(&mut nid.szTip, tip);
            unsafe { Shell_NotifyIconW(NIM_MODIFY, &mut nid) };
        }

        /// Obaveštenje iz tray ikonice (Windows toast)
        pub fn notify(&self, title: &str, text: &str) {
            let mut nid = icon_data(self.hwnd as HWND);
            nid.uFlags = NIF_INFO;
            copy_into(&mut nid.szInfoTitle, title);
            copy_into(&mut nid.szInfo, text);
            nid.dwInfoFlags = NIIF_INFO;
            unsafe { Shell_NotifyIconW(NIM_MODIFY, &mut nid) };
        }
    }

    impl Drop for Tray {
        fn drop(&mut self) {
            unsafe { PostMessageW(self.hwnd as HWND, WM_CLOSE, 0, 0) };
        }
    }

    fn hwnd(window: &Window) -> Option<HWND> {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
            _ => None,
        }
    }

    /// Prozor nestaje sa ekrana i iz taskbar-a; aplikacija radi dalje
    pub fn hide_window(window: &Window) {
        if let Some(hwnd) = hwnd(window) {
            unsafe { ShowWindow(hwnd, SW_HIDE) };
        }
    }

    pub fn show_window(window: &Window) {
        if let Some(hwnd) = hwnd(window) {
            unsafe {
                if IsWindowVisible(hwnd) == 0 {
                    ShowWindow(hwnd, SW_SHOW);
                }
            }
        }
        window.activate_window();
    }
}
