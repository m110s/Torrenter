//! Windows shell: "Show in Explorer", otvaranje foldera.

use std::path::Path;

/// Otvori Explorer sa izabranom stavkom
pub fn show_in_explorer(path: &Path) {
    let path = path.to_string_lossy().replace('/', "\\");
    let _ = std::process::Command::new("explorer").arg(format!("/select,{path}")).spawn();
}

/// Otvori fajl u njegovoj podrazumevanoj aplikaciji. Čeka, pa ne ide na nit prozora.
/// `name` = pravo ime: nedovršen fajl može da se zove „film.mkv.part“, a takav nema svoju aplikaciju.
pub fn open_file(path: &Path, name: &str) -> Result<(), String> {
    let part = path.extension().is_some_and(|e| e == "part");
    #[cfg(windows)]
    let opened = {
        use std::os::windows::ffi::OsStrExt;
        use winapi::um::{combaseapi, objbase, shellapi, winuser};
        let wide = |text: &std::ffi::OsStr| text.encode_wide().chain([0]).collect::<Vec<u16>>();
        // Putanja iz torrenta ima „/“
        let file = wide(std::ffi::OsStr::new(&path.to_string_lossy().replace('/', "\\")));
        let class = Path::new(name).extension().map(|e| wide(std::ffi::OsStr::new(&format!(".{}", e.to_string_lossy()))));
        // SAFETY: nizovi se završavaju nulom i žive do kraja poziva
        unsafe {
            let com = combaseapi::CoInitializeEx(std::ptr::null_mut(), objbase::COINIT_APARTMENTTHREADED | objbase::COINIT_DISABLE_OLE1DDE);
            let mut info: shellapi::SHELLEXECUTEINFOW = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<shellapi::SHELLEXECUTEINFOW>() as u32;
            info.fMask = shellapi::SEE_MASK_NOASYNC | shellapi::SEE_MASK_FLAG_NO_UI;
            info.lpFile = file.as_ptr();
            info.nShow = winuser::SW_SHOWNORMAL;
            if let Some(class) = class.as_ref().filter(|_| part) {
                info.fMask |= shellapi::SEE_MASK_CLASSNAME;
                info.lpClass = class.as_ptr();
            }
            let opened = shellapi::ShellExecuteExW(&mut info) != 0;
            if com >= 0 {
                combaseapi::CoUninitialize();
            }
            opened
        }
    };
    #[cfg(not(windows))]
    let opened = std::process::Command::new("xdg-open").arg(path).spawn().is_ok();
    match (opened, part) {
        (true, _) => Ok(()),
        (false, true) => Err(format!("No application can play {name} before it is finished")),
        (false, false) => Err(format!("Could not open {name}")),
    }
}

/// Otvori folder u Explorer-u (Linux: gtk::FileLauncher)
pub fn open_folder(path: &Path) {
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(path).spawn();
    #[cfg(not(windows))]
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
}
