//! The page itself: WebView2, the web engine that comes with Windows. It is a child window of
//! the main one; GPUI draws above it (see `vendor/README.md`). On other systems (tests on Linux)
//! there is no engine, and the tabs stay empty.

pub use imp::{Error, Host, View, focus_main, warm_up};

/// Part of the window for the page, in device pixels
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Place {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// Width of the page; more than `width` while the panel slides, then its left part is cut off
    pub full: i32,
}

#[cfg(not(windows))]
mod imp {
    use super::Place;
    use crate::site_panel::page::{Event, Looks, Page};
    use gpui_kit::Window;
    use std::rc::Rc;

    pub enum Error {}

    pub struct Host;

    impl Host {
        pub async fn start(_: isize) -> Result<Host, Error> {
            Ok(Host)
        }
        pub fn place(&self, _: Place) {}
        pub fn enable(&self, _: bool) {}
        pub fn show(&self, _: bool) {}
        pub fn cursor(&self) -> Option<(i32, i32)> {
            None
        }
        pub fn has_keyboard(&self) -> bool {
            false
        }
    }

    pub struct View(Rc<Page>);

    impl View {
        pub async fn new(_: &Host, page: Rc<Page>, _: bool) -> Option<View> {
            Some(View(page))
        }
        pub fn open(&self, url: &str) {
            let title = format!("Page {}", url.rsplit('/').next().unwrap_or_default());
            self.0.send(Event::Looks(Looks { title, url: url.to_string(), ..Default::default() }));
        }
        pub fn reload(&self) {}
        pub fn back(&self) {}
        pub fn forward(&self) {}
        pub fn show(&self, _: bool) {}
        pub fn fit(&self, _: Place) {}
        pub fn moved(&self) {}
        pub fn focus(&self) {}
        pub fn set_dark(&self, _: bool) {}
    }

    pub fn focus_main(_: &Window) {}

    pub async fn warm_up() {}
}

#[cfg(windows)]
mod imp {
    use super::Place;
    use crate::site_panel::page::{Event, Key, Looks, Page};
    use gpui_kit::Window;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use torrenter_core::sites;
    use torrenter_core::transmission::AddSource;
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::*;
    use windows::Win32::Foundation::{E_FAIL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::System::Com::IStream;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR, Result as WinResult, w};

    #[derive(Debug)]
    pub enum Error {
        /// WebView2 is not installed
        Missing,
        Failed(String),
    }

    /// Text a WebView2 getter gives
    fn text(get: impl FnOnce(*mut PWSTR) -> WinResult<()>) -> String {
        let mut value = PWSTR::null();
        match get(&mut value) {
            Ok(()) => take_pwstr(value),
            Err(_) => String::new(),
        }
    }

    fn flag(get: impl FnOnce(*mut BOOL) -> WinResult<()>) -> bool {
        let mut value = BOOL(0);
        get(&mut value).is_ok() && value.as_bool()
    }

    unsafe extern "system" fn holder_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(hwnd, message, w, l) }
    }

    /// Child window that holds the pages, and the browser behind them
    pub struct Host {
        env: ICoreWebView2Environment,
        main: HWND,
        holder: HWND,
        place: Cell<Place>,
        enabled: Cell<bool>,
    }

    impl Host {
        /// Start the browser (cookies and cache of the sites are its own)
        pub async fn start(main: isize) -> std::result::Result<Host, Error> {
            let (tx, rx) = futures::channel::oneshot::channel();
            let folder = HSTRING::from(sites::data_dir().as_os_str());
            let _ = std::fs::create_dir_all(sites::data_dir());
            let started = unsafe {
                CreateCoreWebView2EnvironmentWithOptions(
                    PCWSTR::null(),
                    &folder,
                    None,
                    &CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |result, env| {
                        let _ = tx.send(result.and_then(|()| env.ok_or_else(|| E_FAIL.into())));
                        Ok(())
                    })),
                )
            };
            // HRESULT_FROM_WIN32 (ERROR_FILE_NOT_FOUND): there is no runtime
            const NOT_FOUND: i32 = 0x8007_0002_u32 as i32;
            let failed = |e: windows::core::Error| if e.code().0 == NOT_FOUND { Error::Missing } else { Error::Failed(e.to_string()) };
            started.map_err(failed)?;
            let env = rx.await.map_err(|_| Error::Failed("the browser did not start".into()))?.map_err(failed)?;

            let main = HWND(main as _);
            let holder = unsafe {
                let class = w!("TorrenterSitePanel");
                let instance = GetModuleHandleW(None).map_err(failed)?.into();
                // Opened again: the class is already there
                RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(holder_proc), hInstance: instance, lpszClassName: class, ..Default::default() });
                let style = WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS;
                CreateWindowExW(WINDOW_EX_STYLE(0), class, w!(""), style, 0, 0, 0, 0, Some(main), None, Some(instance), None).map_err(failed)?
            };
            Ok(Host { env, main, holder, place: Default::default(), enabled: Cell::new(true) })
        }

        pub fn place(&self, place: Place) {
            if self.place.replace(place) != place {
                let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS;
                let _ = unsafe { SetWindowPos(self.holder, None, place.x, place.y, place.width.max(0), place.height.max(0), flags) };
            }
        }

        /// While a menu or a dialog is above the page, clicks belong to them: a disabled child
        /// window leaves the mouse to its parent
        pub fn enable(&self, enabled: bool) {
            if self.enabled.replace(enabled) != enabled {
                unsafe {
                    let _ = EnableWindow(self.holder, enabled);
                    if !enabled && GetFocus() != self.main {
                        let _ = SetFocus(Some(self.main));
                    }
                }
            }
        }

        /// Hidden, it also leaves the mouse to what is drawn in its place
        pub fn show(&self, visible: bool) {
            let _ = unsafe { ShowWindow(self.holder, if visible { SW_SHOWNA } else { SW_HIDE }) };
        }

        /// A page has the keyboard
        pub fn has_keyboard(&self) -> bool {
            unsafe { GetForegroundWindow() == self.main && GetFocus() != self.main }
        }

        /// The pointer in the window, in device pixels
        pub fn cursor(&self) -> Option<(i32, i32)> {
            let mut point = POINT::default();
            unsafe { GetCursorPos(&mut point).ok()? };
            unsafe { ScreenToClient(self.main, &mut point) }.as_bool().then_some((point.x, point.y))
        }
    }

    /// WebView2 loads its library on this thread, and the first time after the computer starts
    /// that waits for the disk, with the whole window. Read it on another thread before that.
    ///
    /// It begins at once, not when it is awaited.
    pub fn warm_up() -> impl std::future::Future<Output = ()> {
        let (tx, rx) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let mut version = PWSTR::null();
            if unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &mut version) }.is_ok() {
                let version = take_pwstr(version);
                let version = version.split(' ').next().unwrap_or_default();
                for root in ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"].iter().filter_map(std::env::var_os) {
                    let folder = std::path::Path::new(&root).join("Microsoft\\EdgeWebView\\Application").join(version);
                    let _ = std::fs::read(folder.join("EBWebView\\x64\\EmbeddedBrowserWebView.dll"));
                }
            }
            let _ = tx.send(());
        });
        async move {
            let _ = rx.await;
        }
    }

    impl Drop for Host {
        fn drop(&mut self) {
            let _ = unsafe { DestroyWindow(self.holder) };
        }
    }

    /// The keyboard stays with a page until the window asks for it back
    pub fn focus_main(window: &Window) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else { return };
        let main = HWND(handle.hwnd.get() as _);
        unsafe {
            if GetForegroundWindow() == main && GetFocus() != main {
                let _ = SetFocus(Some(main));
            }
        }
    }

    /// One page
    pub struct View {
        controller: ICoreWebView2Controller,
        web: ICoreWebView2,
        bounds: Cell<(i32, i32, i32)>,
    }

    impl View {
        pub async fn new(host: &Host, page: Rc<Page>, dark: bool) -> Option<View> {
            let (tx, rx) = futures::channel::oneshot::channel();
            let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |result, controller| {
                let _ = tx.send(result.ok().and(controller));
                Ok(())
            }));
            unsafe { host.env.CreateCoreWebView2Controller(host.holder, &handler) }.ok()?;
            let controller = rx.await.ok()??;
            let web = unsafe { controller.CoreWebView2() }.ok()?;
            let view = View { controller, web, bounds: Default::default() };
            view.fit(host.place.get());
            view.set_dark(dark);
            if let Err(e) = unsafe { view.connect(&host.env, page) } {
                eprintln!("❌ The page is not filtered: {}", e);
                return None;
            }
            Some(view)
        }

        pub fn open(&self, url: &str) {
            let _ = unsafe { self.web.Navigate(&HSTRING::from(url)) };
        }
        pub fn reload(&self) {
            let _ = unsafe { self.web.Reload() };
        }
        pub fn back(&self) {
            let _ = unsafe { self.web.GoBack() };
        }
        pub fn forward(&self) {
            let _ = unsafe { self.web.GoForward() };
        }
        pub fn show(&self, visible: bool) {
            let _ = unsafe { self.controller.SetIsVisible(visible) };
        }

        /// The right edge of the page stays at the right edge of its place
        pub fn fit(&self, place: Place) {
            let bounds = (place.width - place.full, place.full, place.height);
            if place.full > 0 && place.height > 0 && self.bounds.replace(bounds) != bounds {
                let (left, full, height) = bounds;
                let _ = unsafe { self.controller.SetBounds(RECT { left, top: 0, right: left + full, bottom: height }) };
            }
        }

        /// The window moved: menus and lists of the page open relative to it
        pub fn moved(&self) {
            let _ = unsafe { self.controller.NotifyParentWindowPositionChanged() };
        }

        pub fn focus(&self) {
            let _ = unsafe { self.controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
        }

        pub fn set_dark(&self, dark: bool) {
            let scheme = if dark { COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK } else { COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT };
            let _ = self.web.cast::<ICoreWebView2_13>().and_then(|web| unsafe { web.Profile()?.SetPreferredColorScheme(scheme) });
        }

        unsafe fn connect(&self, env: &ICoreWebView2Environment, page: Rc<Page>) -> WinResult<()> {
            let (web, mut token) = (&self.web, 0);
            unsafe {
                let settings = web.Settings()?;
                settings.SetAreDevToolsEnabled(false)?;
                settings.SetIsStatusBarEnabled(false)?;
                settings.SetAreHostObjectsAllowed(false)?;

                // ── Where the page goes ──
                let own = page.clone();
                web.add_NavigationStarting(
                    &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        if !own.visit(&text(|v| args.Uri(v)), false) {
                            args.SetCancel(true)?;
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;
                let own = page.clone();
                web.add_FrameNavigationStarting(
                    &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        if !own.visit(&text(|v| args.Uri(v)), true) {
                            args.SetCancel(true)?;
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;
                let own = page.clone();
                web.add_ContentLoading(
                    &ContentLoadingEventHandler::create(Box::new(move |web, _| {
                        if let Some(web) = web {
                            own.arrive(&text(|v| web.Source(v)));
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;
                let own = page.clone();
                web.add_NewWindowRequested(
                    &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        args.SetHandled(true)?;
                        own.open_window(&text(|v| args.Uri(v)), None);
                        Ok(())
                    })),
                    &mut token,
                )?;
                // Another program for an address: only magnet links matter, and they are ours
                if let Ok(web) = web.cast::<ICoreWebView2_18>() {
                    let own = page.clone();
                    web.add_LaunchingExternalUriScheme(
                        &LaunchingExternalUriSchemeEventHandler::create(Box::new(move |_, args| {
                            let Some(args) = args else { return Ok(()) };
                            args.SetCancel(true)?;
                            own.visit(&text(|v| args.Uri(v)), true);
                            Ok(())
                        })),
                        &mut token,
                    )?;
                }

                // ── The shield ──
                web.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
                let (own, maker) = (page.clone(), env.clone());
                web.add_WebResourceRequested(
                    &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        let mut kind = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
                        args.ResourceContext(&mut kind)?;
                        // Pages and frames are decided above
                        if kind == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
                            return Ok(());
                        }
                        let looks = [
                            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE,
                            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET,
                            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT,
                        ]
                        .contains(&kind);
                        let request = args.Request()?;
                        if !own.load(&text(|v| request.Uri(v)), looks) {
                            args.SetResponse(&maker.CreateWebResourceResponse(None, 403, w!("Blocked"), w!(""))?)?;
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;

                // ── Clicks ──
                // Told by a script that runs before the page: with a word only the two of us
                // know, so the page cannot claim a click that did not happen
                let word = format!("{:?}{:?}", std::time::Instant::now(), std::ptr::from_ref(&*page));
                let word: String = {
                    use std::hash::{BuildHasher, RandomState};
                    (0..2).map(|_| format!("{:016x}", RandomState::new().hash_one(&word))).collect()
                };
                let script = format!(
                    "(() => {{ const w = window.chrome?.webview; if (!w) return; const post = w.postMessage.bind(w);
                     const tell = e => {{ if (e.isTrusted) post('{word}' + (e.button === 1 || (e.type === 'pointerdown' && e.ctrlKey) ? '1' : '0')); }};
                     for (const kind of ['pointerdown', 'keydown']) window.addEventListener(kind, tell, true); }})()"
                );
                web.AddScriptToExecuteOnDocumentCreated(
                    &HSTRING::from(script),
                    &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|_, _| Ok(()))),
                )?;
                let own = page.clone();
                web.add_WebMessageReceived(
                    &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        if let Some(aside) = text(|v| args.TryGetWebMessageAsString(v)).strip_prefix(&word) {
                            own.touch(aside == "1");
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;

                self.connect_looks(&page)?;
                self.connect_downloads(&page)?;
                self.connect_menu(env, &page)?;
                self.connect_keys(&page)
            }
        }

        unsafe fn connect_looks(&self, page: &Rc<Page>) -> WinResult<()> {
            let (web, mut token) = (&self.web, 0);
            let loading = Rc::new(Cell::new(false));
            let tell = {
                let (page, loading) = (page.clone(), loading.clone());
                move |web: Option<ICoreWebView2>| {
                    let Some(web) = web else { return Ok(()) };
                    unsafe {
                        page.send(Event::Looks(Looks {
                            title: text(|v| web.DocumentTitle(v)),
                            url: text(|v| web.Source(v)),
                            loading: loading.get(),
                            back: flag(|v| web.CanGoBack(v)),
                            forward: flag(|v| web.CanGoForward(v)),
                        }));
                    }
                    Ok(())
                }
            };
            unsafe {
                let (run, busy) = (tell.clone(), loading.clone());
                web.add_ContentLoading(
                    &ContentLoadingEventHandler::create(Box::new(move |web, _| {
                        busy.set(true);
                        run(web)
                    })),
                    &mut token,
                )?;
                let (run, busy, own) = (tell.clone(), loading, page.clone());
                web.add_NavigationCompleted(
                    &NavigationCompletedEventHandler::create(Box::new(move |web, _| {
                        busy.set(false);
                        // No answer at all: WebView2 shows its own page about it
                        own.arrived.set(true);
                        run(web)
                    })),
                    &mut token,
                )?;
                let run = tell.clone();
                web.add_DocumentTitleChanged(&DocumentTitleChangedEventHandler::create(Box::new(move |web, _| run(web))), &mut token)?;
                let run = tell.clone();
                web.add_HistoryChanged(&HistoryChangedEventHandler::create(Box::new(move |web, _| run(web))), &mut token)?;
                web.add_SourceChanged(&SourceChangedEventHandler::create(Box::new(move |web, _| tell(web))), &mut token)?;
                let own = page.clone();
                web.add_ProcessFailed(
                    &ProcessFailedEventHandler::create(Box::new(move |_, _| {
                        own.send(Event::Message("The page stopped working. Reload opens it again."));
                        Ok(())
                    })),
                    &mut token,
                )?;
                if let Ok(web) = web.cast::<ICoreWebView2_15>() {
                    let own = page.clone();
                    web.clone().add_FaviconChanged(
                        &FaviconChangedEventHandler::create(Box::new(move |_, _| {
                            let own = own.clone();
                            web.GetFavicon(
                                COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG,
                                &GetFaviconCompletedHandler::create(Box::new(move |_, stream| {
                                    let icon = stream.map(|stream| read(&stream)).unwrap_or_default();
                                    if !icon.is_empty() {
                                        own.send(Event::Icon(icon));
                                    }
                                    Ok(())
                                })),
                            )
                        })),
                        &mut token,
                    )?;
                }
            }
            Ok(())
        }

        /// Torrent files are added; nothing else is downloaded here
        unsafe fn connect_downloads(&self, page: &Rc<Page>) -> WinResult<()> {
            static NUMBER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let mut token = 0;
            let own = page.clone();
            unsafe {
                self.web.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
                    &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        // No list of downloads over the page
                        args.SetHandled(true)?;
                        let download = args.DownloadOperation()?;
                        let (mime, name) = (text(|v| download.MimeType(v)), text(|v| args.ResultFilePath(v)));
                        if !sites::is_torrent_file(&mime, &name) {
                            args.SetCancel(true)?;
                            own.send(Event::Message("Only torrents are downloaded here. Use your browser for other files."));
                            own.close_if_empty();
                            return Ok(());
                        }
                        let number = NUMBER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let _ = std::fs::create_dir_all(sites::cache_dir());
                        let file = sites::cache_dir().join(format!("{}-{number}.torrent", std::process::id()));
                        args.SetResultFilePath(&HSTRING::from(file.as_os_str()))?;
                        let own = own.clone();
                        // The download lives as long as somebody holds it
                        let hold = Rc::new(RefCell::new(Some(download.clone())));
                        let mut token = 0;
                        download.add_StateChanged(
                            &StateChangedEventHandler::create(Box::new(move |download, _| {
                                let Some(download) = download else { return Ok(()) };
                                let mut state = COREWEBVIEW2_DOWNLOAD_STATE::default();
                                download.State(&mut state)?;
                                if state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS {
                                    return Ok(());
                                }
                                hold.borrow_mut().take();
                                let data = std::fs::read(&file).unwrap_or_default();
                                let _ = std::fs::remove_file(&file);
                                if sites::is_torrent_data(&data) {
                                    use base64::Engine as _;
                                    own.add(AddSource::Metainfo(base64::engine::general_purpose::STANDARD.encode(data)));
                                } else {
                                    own.send(Event::Message("The site did not send a torrent file"));
                                    own.close_if_empty();
                                }
                                Ok(())
                            })),
                            &mut token,
                        )
                    })),
                    &mut token,
                )
            }
        }

        /// The menu of the page, without what makes no sense in a panel
        unsafe fn connect_menu(&self, env: &ICoreWebView2Environment, page: &Rc<Page>) -> WinResult<()> {
            const KEEP: [&str; 14] = [
                "back", "forward", "reload", "openLinkInNewWindow", "copyLinkLocation", "undo", "redo", "cut", "copy", "paste",
                "selectAll", "copyImage", "copyImageLocation", "emoji",
            ];
            let (Ok(web), Ok(env)) = (self.web.cast::<ICoreWebView2_11>(), env.cast::<ICoreWebView2Environment9>()) else { return Ok(()) };
            let (own, mut token) = (page.clone(), 0);
            unsafe {
                web.add_ContextMenuRequested(
                    &ContextMenuRequestedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        let (items, target) = (args.MenuItems()?, args.ContextMenuTarget()?);
                        let count = |items: &ICoreWebView2ContextMenuItemCollection| {
                            let mut count = 0;
                            items.Count(&mut count).map(|()| count)
                        };
                        let is_line = |item: &ICoreWebView2ContextMenuItem| {
                            let mut kind = COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND::default();
                            item.Kind(&mut kind).is_ok() && kind == COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR
                        };
                        for index in (0..count(&items)?).rev() {
                            let item = items.GetValueAtIndex(index)?;
                            let name = text(|v| item.Name(v));
                            if !is_line(&item) && !KEEP.contains(&name.as_str()) {
                                items.RemoveValueAtIndex(index)?;
                            } else if name == "openLinkInNewWindow" {
                                let link = text(|v| target.LinkUri(v));
                                let tab = env.CreateContextMenuItem(w!("Open link in new tab"), None, COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND)?;
                                let (own, mut token) = (own.clone(), 0);
                                tab.add_CustomItemSelected(
                                    &CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
                                        // Chosen by the user, whatever the page thinks of it
                                        own.touch(true);
                                        own.open_window(&link, Some(true));
                                        Ok(())
                                    })),
                                    &mut token,
                                )?;
                                items.RemoveValueAtIndex(index)?;
                                items.InsertValueAtIndex(index, &tab)?;
                            }
                        }
                        // Lines with nothing between them
                        let mut after_line = true;
                        let mut index = 0;
                        while index < count(&items)? {
                            let line = is_line(&items.GetValueAtIndex(index)?);
                            if line && (after_line || index + 1 == count(&items)?) {
                                items.RemoveValueAtIndex(index)?;
                                continue;
                            }
                            after_line = line;
                            index += 1;
                        }
                        Ok(())
                    })),
                    &mut token,
                )
            }
        }

        /// Shortcuts of the panel while the page has the keyboard
        unsafe fn connect_keys(&self, page: &Rc<Page>) -> WinResult<()> {
            let (own, mut token) = (page.clone(), 0);
            unsafe {
                self.controller.add_AcceleratorKeyPressed(
                    &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        let (mut kind, mut key) = (COREWEBVIEW2_KEY_EVENT_KIND::default(), 0);
                        args.KeyEventKind(&mut kind)?;
                        args.VirtualKey(&mut key)?;
                        let held = |key: VIRTUAL_KEY| GetKeyState(key.0 as i32) < 0;
                        if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN || !held(VK_CONTROL) || held(VK_MENU) {
                            return Ok(());
                        }
                        let key = match VIRTUAL_KEY(key as u16) {
                            VK_TAB if held(VK_SHIFT) => Key::PreviousTab,
                            VK_TAB | VK_NEXT => Key::NextTab,
                            VK_PRIOR => Key::PreviousTab,
                            _ if held(VK_SHIFT) => return Ok(()),
                            VK_T => Key::NewTab,
                            VK_W => Key::CloseTab,
                            VK_B => Key::ClosePanel,
                            _ => return Ok(()),
                        };
                        args.SetHandled(true)?;
                        own.send(Event::Key(key));
                        Ok(())
                    })),
                    &mut token,
                )
            }
        }
    }

    impl Drop for View {
        fn drop(&mut self) {
            let _ = unsafe { self.controller.Close() };
        }
    }

    fn read(stream: &IStream) -> Vec<u8> {
        let (mut all, mut part) = (Vec::new(), [0u8; 8192]);
        loop {
            let mut count = 0;
            let result = unsafe { stream.Read(part.as_mut_ptr().cast(), part.len() as u32, Some(&mut count)) };
            if result.is_err() || count == 0 || all.len() > 1 << 20 {
                return all;
            }
            all.extend(&part[..count as usize]);
        }
    }
}
