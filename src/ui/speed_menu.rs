//! Limiti brzine za sve torrente: jedno dugme u statusnoj traci i njegov popover. Dugme kaže samo
//! šta važi (No limit / Limited / Turtle), bez cifara. Popover ima ista tri
//! izbora: bez limita, obični limiti (config.json + daemon; pamte se i dok su isključeni) i
//! kornjača (alt-speed-*, samo u daemonu). Izabrani se menja klizačem ili kucanjem ("3 MB/s", "500 KB", prazno = bez limita).

use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use torrenter_core::speed_limit::{self, Mode, Scale};

use super::status_bar::{alt_speed, capped_turtle, set_alt_limits, set_turtle, settle_turtle};

/// Posle poslednje izmene se čeka ovoliko, da povlačenje klizača ne šalje svaki korak
const SEND_DELAY: std::time::Duration = std::time::Duration::from_millis(400);

const LIMIT_ICON: &str = "torrenter-speed-limit-symbolic";
const TURTLE_ICON: &str = "torrenter-turtle-symbolic";

thread_local! {
    static MENU: RefCell<Option<Rc<SpeedMenu>>> = const { RefCell::new(None) };
}

/// Jedan smer: naslov, trenutna brzina, polje i klizač
struct Direction {
    root: gtk::Box,
    now: gtk::Label,
    entry: gtk::Entry,
    slider: gtk::Scale,
    /// Osnovna skala (kad limita nema)
    base: Cell<Scale>,
    scale: Cell<Scale>,
    limit: Cell<Option<u32>>,
    /// Najviše što sme (kornjača: koliko i Limited)
    cap: Cell<Option<u32>>,
}

impl Direction {
    fn new(title: &str) -> Self {
        let name = gtk::Label::builder().label(title).xalign(0.0).build();
        name.add_css_class("heading");
        let now = gtk::Label::builder().xalign(0.0).hexpand(true).build();
        now.add_css_class("dim-label");
        now.add_css_class("caption");
        let entry = gtk::Entry::builder().width_chars(11).max_width_chars(11).xalign(1.0).build();
        entry.set_tooltip_text(Some("Type a value: 3 MB/s, 500 KB/s, or nothing for no limit"));
        let slider = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 0.25);
        slider.set_draw_value(false);
        slider.update_property(&[gtk::accessible::Property::Label(title)]);
        entry.update_property(&[gtk::accessible::Property::Label(title)]);

        let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        for widget in [name.upcast_ref::<gtk::Widget>(), now.upcast_ref(), entry.upcast_ref()] {
            widget.set_valign(gtk::Align::Baseline);
            line.append(widget);
        }
        let root = gtk::Box::new(gtk::Orientation::Vertical, 4);
        root.append(&line);
        root.append(&slider);
        Self { root, now, entry, slider, base: Cell::new(speed_limit::DOWNLOAD), scale: Cell::new(speed_limit::DOWNLOAD), limit: Cell::new(None), cap: Cell::new(None) }
    }

    fn set_scale(&self, scale: Scale) {
        if self.scale.get() == scale && self.slider.adjustment().upper() == scale.end() {
            return;
        }
        self.scale.set(scale);
        self.slider.clear_marks();
        self.slider.set_range(0.0, scale.end());
        self.slider.set_increments(0.25, 1.0);
        for (i, label) in scale.labels().iter().enumerate() {
            self.slider.add_mark(i as f64, gtk::PositionType::Bottom, Some(&format!("<small>{label}</small>")));
        }
    }

    fn show(&self, limit: Option<u32>, move_slider: bool) {
        let limit = limit.map(|l| self.cap.get().map_or(l, |cap| l.min(cap)));
        self.limit.set(limit);
        self.entry.set_text(&speed_limit::text_or_none(limit));
        self.entry.remove_css_class("error");
        if move_slider {
            // Otkucana vrednost je uvek na 2/3; dok se klizač vuče, skala mora da miruje
            self.set_scale(self.base.get().around(limit).capped(self.cap.get()));
            self.slider.set_value(self.scale.get().position(limit));
        }
    }

    /// Vrednost iz polja; `None` ako nije broj ili je ista kao pre
    fn typed(&self, turtle: bool) -> Option<Option<u32>> {
        let text = self.entry.text();
        if text == speed_limit::text_or_none(self.limit.get()) {
            return None;
        }
        match speed_limit::parse(&text, self.limit.get()) {
            // Kornjača nema "bez limita" (0 u daemonu zaustavlja prenos)
            Some(None) if turtle => {
                self.entry.add_css_class("error");
                None
            }
            Some(limit) => Some(limit),
            None => {
                self.entry.add_css_class("error");
                None
            }
        }
    }
}

struct SpeedMenu {
    popover: gtk::Popover,
    button: gtk::MenuButton,
    /// Ikonica i reč za svako stanje; sve su iste širine, da se popover ne pomera ispod miša
    face: gtk::Stack,
    /// No limit | Limited | Turtle (ime izbora = `Mode::text`)
    choice: libadwaita::ToggleGroup,
    limited_text: gtk::Label,
    turtle_text: gtk::Label,
    turtle_toggle: libadwaita::Toggle,
    about: gtk::Label,
    down: Direction,
    up: Direction,
    /// Limiti u popover-u su kornjačini
    turtle: Cell<bool>,
    /// Zakazano slanje; dok postoji, popover ima noviju vrednost od daemona
    pending: RefCell<Option<gtk::glib::SourceId>>,
    /// Kontrole se pune iz koda (ne šalji nazad)
    loading: Cell<bool>,
}

impl SpeedMenu {
    fn limits() -> (Option<u32>, Option<u32>) {
        let Some(config) = super::window::app_config() else { return (None, None) };
        let config = config.borrow();
        speed_limit::in_force(&config, alt_speed())
    }

    /// Popuni popover limitima koji važe
    fn load(&self) {
        if self.pending.borrow().is_some() {
            return;
        }
        let turtle = alt_speed().is_some_and(|a| a.enabled);
        let (down, up) = Self::limits();
        self.loading.set(true);
        self.turtle.set(turtle);
        self.down.base.set(if turtle { speed_limit::TURTLE } else { speed_limit::DOWNLOAD });
        self.up.base.set(if turtle { speed_limit::TURTLE } else { speed_limit::UPLOAD });
        let cap = super::window::app_config().filter(|_| turtle).map(|c| speed_limit::turtle_cap(&c.borrow())).unwrap_or_default();
        self.down.cap.set(cap.0);
        self.up.cap.set(cap.1);
        self.down.show(down, true);
        self.up.show(up, true);
        self.show_choice();
        self.loading.set(false);
    }

    /// Izbor prati klizače: oba na ∞ = No limit, pomeren bilo koji = Limited
    fn show_choice(&self) {
        let mode = if self.turtle.get() { Mode::Turtle } else { Mode::of((self.down.limit.get(), self.up.limit.get()), None) };
        let loading = self.loading.replace(true);
        self.choice.set_active_name(Some(mode.text()));
        self.loading.set(loading);
        self.about.set_text(speed_limit::about(mode));
    }

    /// Klik na izbor: odmah važi
    fn choose(self: &Rc<Self>, mode: Mode) {
        // I ono što je otkucano bez Enter-a pripada starom izboru
        self.entry_done(&self.down);
        self.entry_done(&self.up);
        self.flush();
        set_turtle(mode == Mode::Turtle);
        if mode != Mode::Turtle {
            let saved = super::window::app_config().map(|c| speed_limit::saved(&c.borrow())).unwrap_or_default();
            let (down, up) = if mode == Mode::Limited { saved } else { (None, None) };
            save_limits(down, up);
        }
        self.load();
        self.update_button();
        super::torrent_list::trigger_immediate_refresh();
    }

    /// Dugme u statusnoj traci i limiti ispod izbora
    fn update_button(&self) {
        let (limits, alt) = (Self::limits(), alt_speed());
        self.face.set_visible_child_name(Mode::of(limits, alt).text());
        // Otvoren popover stoji nad dugmetom: tooltip bi ga prekrio
        let tip = (!self.popover.is_visible()).then(|| speed_limit::button_tip(limits, alt));
        self.button.set_tooltip_text(tip.as_deref());
        if let Some(config) = super::window::app_config() {
            self.limited_text.set_text(&speed_limit::two_lines(speed_limit::saved(&config.borrow())));
        }
        if let Some(alt) = capped_turtle() {
            self.turtle_text.set_text(&speed_limit::two_lines((Some(alt.down), Some(alt.up))));
        }
        // Dok daemon ne javi limite kornjače ona ne može da se uključi
        self.turtle_toggle.set_enabled(alt.is_some());
    }

    fn slider_moved(self: &Rc<Self>, direction: &Direction) {
        if self.loading.get() {
            return;
        }
        direction.show(direction.scale.get().limit_at(direction.slider.value()), false);
        self.show_choice();
        self.schedule();
    }

    fn entry_done(self: &Rc<Self>, direction: &Direction) {
        if self.loading.get() {
            return;
        }
        if let Some(limit) = direction.typed(self.turtle.get()) {
            self.loading.set(true);
            direction.show(limit, true);
            self.loading.set(false);
            self.show_choice();
            self.schedule();
        }
    }

    fn schedule(self: &Rc<Self>) {
        if let Some(id) = self.pending.take() {
            id.remove();
        }
        let this = self.clone();
        let id = gtk::glib::timeout_add_local_once(SEND_DELAY, move || {
            this.pending.take();
            this.send();
        });
        self.pending.replace(Some(id));
    }

    /// Pošalji odmah ono što čeka (popover se zatvorio, kornjača se menja)
    fn flush(&self) {
        if let Some(id) = self.pending.take() {
            id.remove();
            self.send();
        }
    }

    fn send(&self) {
        let (down, up) = (self.down.limit.get(), self.up.limit.get());
        if self.turtle.get() {
            if let (Some(down), Some(up)) = (down, up) {
                set_alt_limits(down, up);
            }
        } else {
            save_limits(down, up);
        }
        self.update_button();
        super::torrent_list::trigger_immediate_refresh();
    }
}

/// Obični limiti: config.json i daemon
fn save_limits(down: Option<u32>, up: Option<u32>) {
    let Some(config) = super::window::app_config() else { return };
    speed_limit::store(&mut config.borrow_mut(), down, up);
    if let Err(e) = config.borrow().save() {
        eprintln!("❌ Failed to save config: {}", e);
    }
    crate::apply_speed_limits_to_transmission(&config.borrow());
}

fn mode_icon(mode: Mode) -> &'static str {
    if mode == Mode::Turtle { TURTLE_ICON } else { LIMIT_ICON }
}

/// Ikonica i reč na dugmetu za jedno stanje
fn face(mode: Mode) -> gtk::Box {
    let icon = gtk::Image::from_icon_name(mode_icon(mode));
    let label = gtk::Label::new(Some(mode.text()));
    label.add_css_class("status-bar-text");
    let face = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    face.append(&icon);
    face.append(&label);
    face.add_css_class(match mode {
        Mode::NoLimit => "dim-label",
        Mode::Limited => "limited",
        Mode::Turtle => "turtle",
    });
    face
}

/// Jedan izbor: ime i njegovi limiti ispod
fn choice(mode: Mode) -> (libadwaita::Toggle, gtk::Label) {
    let heading = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    heading.set_halign(gtk::Align::Center);
    heading.append(&gtk::Image::from_icon_name(mode_icon(mode)));
    heading.append(&gtk::Label::new(Some(mode.text())));
    let limits = gtk::Label::new(Some(&speed_limit::two_lines((None, None))));
    limits.add_css_class("caption");
    limits.add_css_class("dim-label");
    let content = gtk::Box::new(gtk::Orientation::Vertical, 2);
    content.append(&heading);
    content.append(&limits);
    (libadwaita::Toggle::builder().name(mode.text()).child(&content).build(), limits)
}

/// Dugme sa limitima i njegov popover
pub fn create_speed_menu() -> gtk::MenuButton {
    let [(no_limit, _), (limited, limited_text), (turtle, turtle_text)] = Mode::ALL.map(choice);
    let group = libadwaita::ToggleGroup::builder().homogeneous(true).build();
    group.add_css_class("limit-choice");
    group.add(no_limit);
    group.add(limited);
    group.add(turtle.clone());

    let about = gtk::Label::builder().xalign(0.0).build();
    about.add_css_class("dim-label");
    about.add_css_class("caption");

    let (down, up) = (Direction::new("Download"), Direction::new("Upload"));
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.append(&group);
    content.append(&about);
    content.append(&down.root);
    content.append(&up.root);

    let popover = gtk::Popover::builder()
        .child(&content)
        .position(gtk::PositionType::Top)
        .width_request(360)
        .build();
    popover.add_css_class("speed-popover");

    let stack = gtk::Stack::builder().hhomogeneous(true).build();
    for mode in Mode::ALL {
        stack.add_named(&face(mode), Some(mode.text()));
    }
    let button = gtk::MenuButton::builder()
        .child(&stack)
        .direction(gtk::ArrowType::Up)
        .valign(gtk::Align::Center)
        .popover(&popover)
        .build();
    button.add_css_class("flat");
    button.add_css_class("speed-menu");

    let menu = Rc::new(SpeedMenu {
        popover: popover.clone(),
        button: button.clone(),
        face: stack,
        choice: group.clone(),
        limited_text,
        turtle_text,
        turtle_toggle: turtle,
        about,
        down,
        up,
        turtle: Cell::new(false),
        pending: RefCell::new(None),
        loading: Cell::new(false),
    });
    menu.load();
    menu.update_button();

    group.connect_active_name_notify({
        let menu = Rc::downgrade(&menu);
        move |group| {
            if let Some(menu) = menu.upgrade().filter(|m| !m.loading.get()) {
                if let Some(mode) = Mode::ALL.into_iter().find(|m| group.active_name().as_deref() == Some(m.text())) {
                    menu.choose(mode);
                }
            }
        }
    });

    fn direction(menu: &SpeedMenu, download: bool) -> &Direction {
        if download { &menu.down } else { &menu.up }
    }
    for download in [true, false] {
        let this = direction(&menu, download);
        let weak = Rc::downgrade(&menu);
        this.slider.connect_value_changed(move |_| {
            if let Some(menu) = weak.upgrade() {
                menu.slider_moved(direction(&menu, download));
            }
        });
        let weak = Rc::downgrade(&menu);
        this.entry.connect_activate(move |_| {
            if let Some(menu) = weak.upgrade() {
                menu.entry_done(direction(&menu, download));
            }
        });
        let weak = Rc::downgrade(&menu);
        this.entry.connect_changed(move |entry| {
            if weak.upgrade().is_some_and(|menu| !menu.loading.get()) {
                entry.remove_css_class("error");
            }
        });
        let focus = gtk::EventControllerFocus::new();
        let weak = Rc::downgrade(&menu);
        // Klik u polje označi celu vrednost, pa je nova zamenjuje. Tek kad se taster miša
        // otpusti: do tada izbor teksta vodi sam GtkText.
        let fresh = Rc::new(Cell::new(false));
        focus.connect_enter({
            let fresh = fresh.clone();
            move |_| fresh.set(true)
        });
        let mouse = gtk::EventControllerLegacy::new();
        mouse.set_propagation_phase(gtk::PropagationPhase::Capture);
        mouse.connect_event({
            let entry = this.entry.downgrade();
            move |_, event| {
                if event.event_type() == gtk::gdk::EventType::ButtonRelease && fresh.take() {
                    let entry = entry.clone();
                    gtk::glib::idle_add_local_once(move || {
                        if let Some(entry) = entry.upgrade() {
                            entry.select_region(0, -1);
                        }
                    });
                }
                gtk::glib::Propagation::Proceed
            }
        });
        this.entry.add_controller(mouse);
        focus.connect_leave(move |_| {
            if let Some(menu) = weak.upgrade() {
                menu.entry_done(direction(&menu, download));
            }
        });
        this.entry.add_controller(focus);
    }

    popover.connect_show({
        let menu = Rc::downgrade(&menu);
        move |_| {
            if let Some(menu) = menu.upgrade() {
                menu.load();
                menu.update_button();
                // Fokus na klizač: u polju bi tekst bio odmah označen
                menu.down.slider.grab_focus();
            }
        }
    });
    popover.connect_closed({
        let menu = Rc::downgrade(&menu);
        move |_| {
            if let Some(menu) = menu.upgrade() {
                menu.entry_done(&menu.down);
                menu.entry_done(&menu.up);
                menu.flush();
                menu.update_button();
                settle_turtle();
            }
        }
    });

    // Desni klik: sledeći od tri izbora odmah, bez otvaranja menija
    let right_click = gtk::GestureClick::builder().button(gtk::gdk::BUTTON_SECONDARY).build();
    right_click.set_propagation_phase(gtk::PropagationPhase::Capture);
    right_click.connect_pressed({
        let menu = Rc::downgrade(&menu);
        move |gesture, _, _, _| {
            gesture.set_state(gtk::EventSequenceState::Claimed);
            if let Some(menu) = menu.upgrade() {
                let alt = alt_speed();
                menu.choose(Mode::of(SpeedMenu::limits(), alt).next(alt));
            }
        }
    });
    button.add_controller(right_click);

    MENU.with(|m| *m.borrow_mut() = Some(menu));
    button
}

/// Otvori meni („Change“ kod razloga zašto je torrent spor)
pub fn open_speed_menu() {
    if let Some(menu) = MENU.with(|m| m.borrow().clone()) {
        menu.button.popup();
    }
}

/// Kornjača se menja iz prozora: prvo sačuvaj ono što važi za stare limite
pub fn turtle_will_change() {
    if let Some(menu) = MENU.with(|m| m.borrow().clone()) {
        menu.flush();
    }
}

/// Limiti ili kornjača su promenjeni
pub fn sync_speed_menu() {
    let Some(menu) = MENU.with(|m| m.borrow().clone()) else { return };
    menu.update_button();
    // Otvoren popover prati kornjaču; ne diraj polje u koje se kuca
    if menu.popover.is_visible() && menu.turtle.get() != alt_speed().is_some_and(|a| a.enabled) {
        menu.load();
    }
    // Dok se limiti još menjaju kornjača čeka: prolazna mala vrednost je ne sme spustiti
    let window = menu.button.root().and_downcast::<libadwaita::ApplicationWindow>();
    let dialog = window.is_some_and(|w| libadwaita::prelude::AdwApplicationWindowExt::visible_dialog(&w).is_some());
    if !menu.popover.is_visible() && !dialog {
        settle_turtle();
    }
}

/// Trenutne ukupne brzine (B/s), posle svakog osvežavanja
pub fn show_current_speeds(down: i64, up: i64) {
    let Some(menu) = MENU.with(|m| m.borrow().clone()) else { return };
    menu.down.now.set_text(&format!("now {}", speed_now(down)));
    menu.up.now.set_text(&format!("now {}", speed_now(up)));
}

fn speed_now(speed: i64) -> String {
    if speed == 0 { "0 KB/s".to_string() } else { crate::utils::format_speed(speed) }
}
