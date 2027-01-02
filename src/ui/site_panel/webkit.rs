//! The few WebKitGTK calls the panel needs. The library is loaded when the first site opens,
//! not with the application: starting Torrenter costs nothing more, and WebKitGTK stays an
//! optional dependency (without it the sites open in the browser).

use gtk::glib;
use gtk::glib::translate::*;
use gtk::prelude::*;
use std::ffi::{c_char, c_int, c_void, CString};
use std::path::Path;
use std::sync::OnceLock;

type Obj = *mut glib::gobject_ffi::GObject;
type Ready = unsafe extern "C" fn(Obj, *mut gtk::gio::ffi::GAsyncResult, *mut c_void);

const LIBRARY: &std::ffi::CStr = c"libwebkitgtk-6.0.so.4";
const COOKIES_SQLITE: c_int = 1;

/// Kinds of `decide-policy`
const POLICY_NEW_WINDOW: i32 = 1;
const POLICY_RESPONSE: i32 = 2;

macro_rules! api {
    ($($name:ident: fn($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct Api { $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)* }

        impl Api {
            /// # Safety
            /// The types above must match the C declarations of WebKitGTK 6.0
            unsafe fn load(library: *mut c_void) -> Option<Self> {
                Some(Api { $($name: {
                    let symbol = libc::dlsym(library, concat!("webkit_", stringify!($name), "\0").as_ptr().cast());
                    if symbol.is_null() {
                        eprintln!("❌ WebKitGTK has no webkit_{}", stringify!($name));
                        return None;
                    }
                    std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($arg),*) $(-> $ret)?>(symbol)
                },)* })
            }
        }
    };
}

api! {
    web_view_get_type: fn() -> glib::ffi::GType;
    web_view_load_uri: fn(Obj, *const c_char);
    web_view_reload: fn(Obj);
    web_view_go_back: fn(Obj);
    web_view_go_forward: fn(Obj);
    web_view_can_go_back: fn(Obj) -> glib::ffi::gboolean;
    web_view_can_go_forward: fn(Obj) -> glib::ffi::gboolean;
    web_view_get_back_forward_list: fn(Obj) -> Obj;
    web_view_terminate_web_process: fn(Obj);
    network_session_new: fn(*const c_char, *const c_char) -> Obj;
    network_session_get_cookie_manager: fn(Obj) -> Obj;
    cookie_manager_set_persistent_storage: fn(Obj, *const c_char, c_int);
    user_content_manager_new: fn() -> Obj;
    user_content_manager_add_filter: fn(Obj, *mut c_void);
    user_content_manager_remove_all_filters: fn(Obj);
    user_content_filter_unref: fn(*mut c_void);
    user_content_filter_store_new: fn(*const c_char) -> Obj;
    user_content_filter_store_save: fn(Obj, *const c_char, *mut glib::ffi::GBytes, *mut c_void, Ready, *mut c_void);
    user_content_filter_store_save_finish: fn(Obj, *mut gtk::gio::ffi::GAsyncResult, *mut *mut glib::ffi::GError) -> *mut c_void;
    policy_decision_ignore: fn(Obj);
    policy_decision_use: fn(Obj);
    policy_decision_download: fn(Obj);
    navigation_policy_decision_get_navigation_action: fn(Obj) -> *mut c_void;
    navigation_action_get_request: fn(*mut c_void) -> Obj;
    response_policy_decision_get_response: fn(Obj) -> Obj;
    uri_request_get_uri: fn(Obj) -> *const c_char;
    uri_response_get_uri: fn(Obj) -> *const c_char;
    uri_response_get_mime_type: fn(Obj) -> *const c_char;
    uri_response_get_suggested_filename: fn(Obj) -> *const c_char;
    download_set_destination: fn(Obj, *const c_char);
    download_cancel: fn(Obj);
    response_policy_decision_is_mime_type_supported: fn(Obj) -> glib::ffi::gboolean;
}

static API: OnceLock<Option<Api>> = OnceLock::new();

fn api() -> &'static Api {
    API.get().and_then(Option::as_ref).expect("WebKitGTK is loaded before any page is made")
}

/// Load the library (once, ~20 ms). False = WebKitGTK is not installed.
pub fn load() -> bool {
    API.get_or_init(|| unsafe {
        let library = libc::dlopen(LIBRARY.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        if library.is_null() {
            println!("ℹ️ WebKitGTK 6.0 is not installed, sites open in the browser");
            return None;
        }
        // Never closed: GObject types cannot be taken back
        Api::load(library)
    })
    .is_some()
}

fn c_path(path: &Path) -> CString {
    use std::os::unix::ffi::OsStrExt;
    CString::new(path.as_os_str().as_bytes()).unwrap_or_default()
}

fn text(pointer: *const c_char) -> String {
    unsafe { Option::<String>::from_glib_none(pointer) }.unwrap_or_default()
}

/// Cookies and cache of the sites, separate from every browser
pub struct Session(pub glib::Object);

impl Session {
    pub fn new(data: &Path, cache: &Path) -> Self {
        let _ = std::fs::create_dir_all(data);
        let _ = std::fs::create_dir_all(cache);
        unsafe {
            let session: glib::Object =
                from_glib_full((api().network_session_new)(c_path(data).as_ptr(), c_path(cache).as_ptr()));
            // Without this the cookies, and with them the passed human check, end with the session
            (api().cookie_manager_set_persistent_storage)(
                (api().network_session_get_cookie_manager)(session.as_ptr()),
                c_path(&data.join("cookies.sqlite")).as_ptr(),
                COOKIES_SQLITE,
            );
            Session(session)
        }
    }

    /// A download of this session started
    pub fn on_download(&self, run: impl Fn(Download) + 'static) {
        self.0.connect_local("download-started", false, move |args| {
            run(Download(args[1].get().ok()?));
            None
        });
    }
}

/// Rules for what a page may load
#[derive(Clone)]
pub struct Blocker {
    manager: glib::Object,
    store: glib::Object,
}

impl Blocker {
    fn new(dir: &Path) -> Self {
        let _ = std::fs::create_dir_all(dir);
        unsafe {
            Blocker {
                manager: from_glib_full((api().user_content_manager_new)()),
                store: from_glib_full((api().user_content_filter_store_new)(c_path(dir).as_ptr())),
            }
        }
    }

    /// Replace the rules; `done` runs when they are in force (at once without rules)
    pub fn set(&self, rules: Option<&str>, done: impl FnOnce(Result<(), glib::Error>) + 'static) {
        unsafe { (api().user_content_manager_remove_all_filters)(self.manager.as_ptr()) };
        let Some(rules) = rules else { return done(Ok(())) };

        struct Call {
            manager: glib::Object,
            done: Box<dyn FnOnce(Result<(), glib::Error>)>,
        }
        unsafe extern "C" fn ready(store: Obj, result: *mut gtk::gio::ffi::GAsyncResult, data: *mut c_void) {
            let call = Box::from_raw(data.cast::<Call>());
            let mut error = std::ptr::null_mut();
            let filter = (api().user_content_filter_store_save_finish)(store, result, &mut error);
            if filter.is_null() {
                return (call.done)(Err(from_glib_full(error)));
            }
            (api().user_content_manager_add_filter)(call.manager.as_ptr(), filter);
            (api().user_content_filter_unref)(filter);
            (call.done)(Ok(()));
        }
        let call = Box::new(Call { manager: self.manager.clone(), done: Box::new(done) });
        let bytes = glib::Bytes::from(rules.as_bytes());
        unsafe {
            (api().user_content_filter_store_save)(
                self.store.as_ptr(),
                c"only-this-site".as_ptr(),
                bytes.to_glib_none().0,
                std::ptr::null_mut(),
                ready,
                Box::into_raw(call).cast(),
            );
        }
    }
}

/// `decide-policy`: must be answered with exactly one of these
pub struct Decision(glib::Object);

impl Decision {
    pub fn allow(self) {
        unsafe { (api().policy_decision_use)(self.0.as_ptr()) }
    }
    pub fn refuse(self) {
        unsafe { (api().policy_decision_ignore)(self.0.as_ptr()) }
    }
    pub fn download(self) {
        unsafe { (api().policy_decision_download)(self.0.as_ptr()) }
    }
}

/// What a page asks for
pub enum Asked {
    /// Go to this address
    Visit(String),
    /// Open this address in a new window
    Window(String),
    /// The server answered
    Answer { url: String, mime: String, file_name: String, can_show: bool },
}

pub struct Download(glib::Object);

impl Download {
    /// Ask for the destination when the name is known; None = do not download
    pub fn on_name(&self, choose: impl Fn(&str) -> Option<std::path::PathBuf> + 'static) {
        self.0.connect_local("decide-destination", false, move |args| {
            let download: glib::Object = args[0].get().ok()?;
            let name: Option<String> = args[1].get().ok()?;
            match choose(&name.unwrap_or_default()) {
                Some(path) => unsafe { (api().download_set_destination)(download.as_ptr(), c_path(&path).as_ptr()) },
                None => unsafe { (api().download_cancel)(download.as_ptr()) },
            }
            Some(true.to_value())
        });
    }

    pub fn on_finished(&self, run: impl Fn() + 'static) {
        self.0.connect_local("finished", false, move |_| {
            run();
            None
        });
    }
}

/// A page
#[derive(Clone)]
pub struct View {
    pub widget: gtk::Widget,
    pub blocker: Blocker,
}

impl View {
    pub fn new(session: &Session, filters: &Path) -> Self {
        let blocker = Blocker::new(filters);
        let widget = unsafe {
            let kind: glib::Type = from_glib((api().web_view_get_type)());
            glib::Object::builder_with_type(kind)
                .property("network-session", &session.0)
                .property("user-content-manager", &blocker.manager)
                .build()
                .unsafe_cast::<gtk::Widget>()
        };
        use_system_fonts();
        View { widget, blocker }
    }

    fn ptr(&self) -> Obj {
        self.widget.upcast_ref::<glib::Object>().as_ptr()
    }

    pub fn open(&self, url: &str) {
        let Ok(url) = CString::new(url) else { return };
        unsafe { (api().web_view_load_uri)(self.ptr(), url.as_ptr()) }
    }
    pub fn reload(&self) {
        unsafe { (api().web_view_reload)(self.ptr()) }
    }
    pub fn back(&self) {
        unsafe { (api().web_view_go_back)(self.ptr()) }
    }
    pub fn forward(&self) {
        unsafe { (api().web_view_go_forward)(self.ptr()) }
    }
    pub fn can_go(&self) -> (bool, bool) {
        unsafe {
            (
                from_glib((api().web_view_can_go_back)(self.ptr())),
                from_glib((api().web_view_can_go_forward)(self.ptr())),
            )
        }
    }
    pub fn url(&self) -> String {
        self.widget.property::<Option<String>>("uri").unwrap_or_default()
    }
    /// End the process of the page, without waiting for WebKit to notice it is not needed
    pub fn end(&self) {
        unsafe { (api().web_view_terminate_web_process)(self.ptr()) }
    }

    pub fn on_history_change(&self, run: impl Fn() + 'static) {
        let list: glib::Object = unsafe { from_glib_none((api().web_view_get_back_forward_list)(self.ptr())) };
        list.connect_local("changed", false, move |_| {
            run();
            None
        });
    }

    /// The first byte of a page arrived: its address is final
    pub fn on_arrived(&self, run: impl Fn() + 'static) {
        const COMMITTED: i32 = 2;
        self.widget.connect_local("load-changed", false, move |args| {
            if enum_value(&args[1]) == COMMITTED {
                run();
            }
            None
        });
    }

    pub fn on_ask(&self, run: impl Fn(Asked, Decision) + 'static) {
        self.widget.connect_local("decide-policy", false, move |args| {
            let decision: glib::Object = args[1].get().ok()?;
            let kind = enum_value(&args[2]);
            let asked = unsafe {
                if kind == POLICY_RESPONSE {
                    let response = (api().response_policy_decision_get_response)(decision.as_ptr());
                    Asked::Answer {
                        url: text((api().uri_response_get_uri)(response)),
                        mime: text((api().uri_response_get_mime_type)(response)),
                        file_name: text((api().uri_response_get_suggested_filename)(response)),
                        can_show: from_glib((api().response_policy_decision_is_mime_type_supported)(decision.as_ptr())),
                    }
                } else {
                    let url = action_url((api().navigation_policy_decision_get_navigation_action)(decision.as_ptr()));
                    if kind == POLICY_NEW_WINDOW { Asked::Window(url) } else { Asked::Visit(url) }
                }
            };
            run(asked, Decision(decision));
            Some(true.to_value())
        });
    }

    pub fn on_crash(&self, run: impl Fn() + 'static) {
        const ENDED_BY_US: i32 = 2;
        self.widget.connect_local("web-process-terminated", false, move |args| {
            if enum_value(&args[1]) != ENDED_BY_US {
                run();
            }
            None
        });
    }
}

fn enum_value(value: &glib::Value) -> i32 {
    unsafe { glib::gobject_ffi::g_value_get_enum(value.to_glib_none().0) }
}

unsafe fn action_url(action: *mut c_void) -> String {
    if action.is_null() {
        return String::new();
    }
    text((api().uri_request_get_uri)((api().navigation_action_get_request)(action)))
}

/// WebKit draws text as the system is set (ClearType, hinting) only when `gtk-font-rendering` is
/// "manual". That is a setting of the whole application and would also change the text and the row
/// heights of Torrenter, so only WebKit gets to see it: it reads the settings when told that they
/// changed, and is not told that they changed back.
fn use_system_fonts() {
    thread_local! {
        static WATCHED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    let Some(settings) = gtk::Settings::default() else { return };
    show_manual_fonts(&settings);
    if !WATCHED.replace(true) {
        // Any other change (light / dark) makes WebKit read all of them again
        settings.connect_notify_local(None, |settings, property| {
            if property.name() != FONT_RENDERING {
                let settings = settings.clone();
                glib::idle_add_local_once(move || show_manual_fonts(&settings));
            }
        });
    }
}

const FONT_RENDERING: &str = "gtk-font-rendering";

fn show_manual_fonts(settings: &gtk::Settings) {
    use glib::gobject_ffi::*;
    let before = settings.gtk_font_rendering();
    if before == gtk::FontRendering::Manual {
        return;
    }
    settings.set_gtk_font_rendering(gtk::FontRendering::Manual);
    unsafe {
        let object: Obj = settings.upcast_ref::<glib::Object>().as_ptr();
        let signal = g_signal_lookup(c"notify".as_ptr(), G_TYPE_OBJECT);
        let detail = glib::Quark::from_str(FONT_RENDERING).into_glib();
        let which = G_SIGNAL_MATCH_ID | G_SIGNAL_MATCH_DETAIL;
        use std::ptr::null_mut;
        g_signal_handlers_block_matched(object, which, signal, detail, null_mut(), null_mut(), null_mut());
        settings.set_gtk_font_rendering(before);
        g_signal_handlers_unblock_matched(object, which, signal, detail, null_mut(), null_mut(), null_mut());
    }
}
