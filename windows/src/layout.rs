//! Dva izgleda bočne trake (Linux: sidebar_layout.rs), menjaju se u Settings › Appearance
//! ili dugmetom u title bar-u (može da se sakrije):
//! Classic (pregled, Properties u dijalogu) i Tabs (Properties izabranog torrenta stalno u
//! tabovima, `properties/panel.rs`). Lista, veza i ostatak prozora su isti.

use crate::fluent::{Fluent, s};
use crate::properties::{self, PropertiesView};
use crate::widgets::Tip as _;
use crate::AppView;
use gpui_kit::*;
use std::time::{Duration, Instant};
use torrenter_core::config::AppConfig;
pub use torrenter_core::layout::SidebarLayout;

/// Koliko se čeka da se prozor proširi pre nego što se bočna traka ipak sklopi
const RESIZE_TIMEOUT: Duration = Duration::from_millis(400);

/// Dugme Classic / Tabs
pub const BUTTON_WIDTH: f32 = 82.;

/// Prebacivanje izgleda u toku: nova širina prozora stiže tek posle nekoliko frejmova
pub struct Fitting {
    start: Instant,
    /// Širina koja je tražena (0 = nije, prozor je dovoljno širok)
    width: f32,
}

impl Fitting {
    /// Čeka se nova širina — sklapanje bočne trake još ne važi
    pub fn waits(&self, width: f32) -> bool {
        width < self.width && self.start.elapsed() < RESIZE_TIMEOUT
    }
}

impl AppView {
    /// Classic kao Linux: najmanje 372 px. Tabs: dve kolone u Info tabu.
    pub fn sidebar_width(&self, window: &Window) -> Pixels {
        match self.layout {
            SidebarLayout::Classic => px((self.list_area(window) * 0.27).clamp(372., 420.)),
            SidebarLayout::Tabs => px(400.),
        }
    }

    /// Dugme: piše trenutni izgled, klik prebacuje na drugi. Ista širina za oba natpisa.
    /// Reaguje na mouse down, kao i ostala dugmad u title bar-u (`title_bar_button`).
    pub fn layout_button(&self, f: &Fluent, cx: &mut Context<Self>) -> AnyElement {
        let accent = f.accent;
        div()
            .id("layout-switch")
            .flex_none()
            .w(s(BUTTON_WIDTH))
            .h(s(30.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .border_1()
            .border_color(accent.opacity(0.3))
            .bg(accent.opacity(0.12))
            .hover(move |d| d.bg(accent.opacity(0.2)).border_color(accent))
            .cursor_pointer()
            .text_size(s(14.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(accent)
            .tip(self.layout.tooltip())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.switch_layout(window, cx);
                }),
            )
            .child(self.layout.title())
            .into_any_element()
    }

    /// Prebaci na drugi izgled; važi odmah i pamti se
    fn switch_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_layout(self.layout.other(), window, cx);
    }

    /// Dugme u title bar-u, ili Settings › Appearance
    pub fn set_layout(&mut self, layout: SidebarLayout, window: &mut Window, cx: &mut Context<Self>) {
        if self.layout == layout {
            return;
        }
        self.layout = layout;
        if let Ok(mut cfg) = AppConfig::load() {
            cfg.sidebar_layout = self.layout.key().to_string();
            if let Err(e) = cfg.save() {
                eprintln!("❌ Failed to save config: {}", e);
            }
        }
        // Tabovi odmah dobijaju podatke iz poslednjeg osvežavanja, a sveži stižu za njima
        self.sync_panel(window, cx);
        self.refresh();
        self.fit_window(window, cx);
        cx.notify();
    }

    /// Preuzak prozor proširi taman toliko da bočna traka stoji pored liste. Maksimizovan
    /// prozor (i ekran uži od toga) ne može — traka se tada otvori preko liste.
    fn fit_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let size = window.viewport_size();
        let needed = self.layout.collapse_width() + 1.;
        let missing = needed - self.list_area(window);
        let resize = missing > 0. && !window.is_maximized() && !window.is_fullscreen();
        if resize {
            window.resize(gpui_kit::size(size.width + px(missing), size.height));
            self.set_list_width(needed);
            crate::window_state::keep_on_screen(window, cx);
        }
        self.fitting = Some(Fitting { start: Instant::now(), width: if resize { needed } else { 0. } });
    }

    /// Properties tabovi: podaci izabranog torrenta posle svakog osvežavanja liste. Panel se
    /// pravi iznova za svaki torrent, a otvoren tab ostaje isti.
    pub fn sync_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.layout != SidebarLayout::Tabs {
            return;
        }
        if let Some(panel) = &self.panel {
            self.panel_tab = panel.read(cx).tab();
        }
        let Some(t) = self.selected_torrent().cloned() else {
            self.panel = None;
            return;
        };
        // `fileStats` ima samo torrent sa svim poljima. Nema ga kad je izbor promenjen dok je
        // fetch trajao — promena izbora je već naručila novi, pa detalji stižu odmah za ovim.
        if t.file_stats.is_none() {
            return;
        }
        let live = properties::panel::Live::new(&t, self.torrent_hist.get(&t.id), self.alt, self.why_slow(&t));
        match self.panel.as_ref().filter(|p| p.read(cx).torrent_id() == t.id) {
            Some(panel) => panel.update(cx, |panel, cx| panel.update_panel(t, live, cx)),
            None => {
                let (app, refresh, tab) = (cx.weak_entity(), self.refresh_tx.clone(), self.panel_tab);
                self.panel = Some(cx.new(|cx| PropertiesView::new_panel(app, t, live, tab, refresh, self.app_start, window, cx)));
            }
        }
        if self.panel_tab == properties::panel::TAB_PEERS {
            self.check_port_if_old(cx);
        }
    }

    pub fn set_panel_tab(&mut self, tab: usize, cx: &mut Context<Self>) {
        self.panel_tab = tab;
        if let Some(panel) = &self.panel {
            panel.update(cx, |panel, cx| panel.set_tab(tab, cx));
        }
        cx.notify();
    }

    /// Ctrl+PageDown / Ctrl+PageUp dok fokus nije u dijalogu
    pub fn step_panel_tab(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_some() || self.layout != SidebarLayout::Tabs {
            return;
        }
        let count = properties::panel::TABS.len();
        let tab = self.panel.as_ref().map_or(self.panel_tab, |p| p.read(cx).tab());
        self.set_panel_tab((tab + if forward { 1 } else { count - 1 }) % count, cx);
        self.reveal_sidebar(window, cx);
    }

    /// Sklopljenu bočnu traku prikaži preko liste
    pub fn reveal_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.split_view.is_shown() {
            self.show_sidebar(true, window, cx);
        }
    }
}
