//! Limiti brzine za sve torrente (Linux: speed_menu.rs): jedno dugme u statusnoj traci i njegov
//! popover. Dugme kaže samo šta važi (No limit / Limited / Turtle), bez cifara. Popover ima
//! ista tri izbora: bez limita, obični limiti (config.json + daemon; pamte se i dok su
//! isključeni) i kornjača (samo u daemonu). Izabrani se menja klizačem ili kucanjem ("3 MB/s", "500 KB", prazno = bez limita).

use crate::AppView;
use crate::fluent::{Fluent, fluent, s};
use crate::icons::{self, Svg};
use crate::rpc;
use crate::widgets::{card, text_input};
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    input::{InputEvent, InputState},
    popover::Popover,
    slider::{Slider, SliderEvent, SliderState},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::time::Duration;
use torrenter_core::config::AppConfig;
use torrenter_core::speed_limit::{self, Mode, Scale};
use torrenter_core::transmission::AltSpeed;

/// Posle poslednje izmene se čeka ovoliko, da povlačenje klizača ne šalje svaki korak
const SEND_DELAY: Duration = Duration::from_millis(400);

type Limits = (Option<u32>, Option<u32>);

/// Jedan smer: polje, klizač i vrednost koju pokazuju
struct Direction {
    title: &'static str,
    input: Entity<InputState>,
    slider: Entity<SliderState>,
    /// Osnovna skala (kad limita nema)
    base: Scale,
    scale: Scale,
    limit: Option<u32>,
    /// Najviše što sme (kornjača: koliko i Limited)
    cap: Option<u32>,
    /// U polju je nešto što nije vrednost
    invalid: bool,
}

impl Direction {
    fn show(&mut self, limit: Option<u32>, move_slider: bool, window: &mut Window, cx: &mut Context<SpeedMenu>) {
        let limit = limit.map(|l| self.cap.map_or(l, |cap| l.min(cap)));
        self.limit = limit;
        self.invalid = false;
        self.input.update(cx, |input, cx| input.set_value(speed_limit::text_or_none(limit), window, cx));
        if move_slider {
            // Otkucana vrednost je uvek na 2/3; dok se klizač vuče, skala mora da miruje
            self.scale = self.base.around(limit).capped(self.cap);
            let (position, end) = (self.scale.position(limit) as f32, self.scale.end() as f32);
            self.slider.update(cx, |slider, cx| {
                slider.set_max(end, window, cx);
                slider.set_value(position, window, cx);
            });
        }
    }
}

pub struct SpeedMenu {
    app: WeakEntity<AppView>,
    down: Direction,
    up: Direction,
    /// Limiti u meniju su kornjačini
    turtle: bool,
    /// Limiti izbora Limited, i dok ne važi
    saved: Limits,
    generation: u64,
    /// Izmena koja još nije poslata
    pending: bool,
    /// Polje koje je imalo fokus pri prošlom crtanju
    focused: Option<EntityId>,
    _subscriptions: Vec<Subscription>,
}

impl SpeedMenu {
    fn new(app: WeakEntity<AppView>, turtle: bool, limits: Limits, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let direction = |title, window: &mut Window, cx: &mut Context<Self>| Direction {
            title,
            input: cx.new(|cx| InputState::new(window, cx)),
            slider: cx.new(|_| SliderState::new().min(0.).max(6.).step(0.05)),
            base: speed_limit::DOWNLOAD,
            scale: speed_limit::DOWNLOAD,
            limit: None,
            cap: None,
            invalid: false,
        };
        let (down, up) = (direction("Download", window, cx), direction("Upload", window, cx));
        let mut subscriptions = Vec::new();
        for (download, direction) in [(true, &down), (false, &up)] {
            subscriptions.push(cx.subscribe_in(&direction.slider, window, move |this, _, e: &SliderEvent, window, cx| {
                if let SliderEvent::Change(value) = e {
                    let position = value.end() as f64;
                    let direction = this.direction(download);
                    let limit = direction.scale.limit_at(position);
                    direction.show(limit, false, window, cx);
                    this.schedule(window, cx);
                }
            }));
            subscriptions.push(cx.subscribe_in(&direction.input, window, move |this, _, e: &InputEvent, window, cx| match e {
                InputEvent::PressEnter { .. } | InputEvent::Blur => this.typed(download, window, cx),
                InputEvent::Change => {
                    this.direction(download).invalid = false;
                    cx.notify();
                }
                _ => {}
            }));
        }
        let mut this = Self { app, down, up, turtle, saved: limits, generation: 0, pending: false, focused: None, _subscriptions: subscriptions };
        this.load(turtle, limits, window, cx);
        this
    }

    fn direction(&mut self, download: bool) -> &mut Direction {
        if download { &mut self.down } else { &mut self.up }
    }

    /// Prikaži limite koji važe
    fn load(&mut self, turtle: bool, limits: Limits, window: &mut Window, cx: &mut Context<Self>) {
        self.turtle = turtle;
        let config = AppConfig::load().unwrap_or_default();
        self.saved = speed_limit::saved(&config);
        (self.down.cap, self.up.cap) = if turtle { speed_limit::turtle_cap(&config) } else { (None, None) };
        self.down.base = if turtle { speed_limit::TURTLE } else { speed_limit::DOWNLOAD };
        self.up.base = if turtle { speed_limit::TURTLE } else { speed_limit::UPLOAD };
        self.down.show(limits.0, true, window, cx);
        self.up.show(limits.1, true, window, cx);
        cx.notify();
    }

    /// Enter ili izlazak iz polja
    fn typed(&mut self, download: bool, window: &mut Window, cx: &mut Context<Self>) {
        let turtle = self.turtle;
        let direction = self.direction(download);
        let text = direction.input.read(cx).value().to_string();
        if text == speed_limit::text_or_none(direction.limit) {
            return;
        }
        match speed_limit::parse(&text, direction.limit) {
            // Kornjača nema "bez limita" (0 u daemonu zaustavlja prenos)
            Some(limit) if limit.is_some() || !turtle => {
                direction.show(limit, true, window, cx);
                self.schedule(window, cx);
            }
            _ => {
                direction.invalid = true;
                cx.notify();
            }
        }
    }

    fn schedule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pending = true;
        let limits = (self.down.limit, self.up.limit);
        if !self.turtle && limits != (None, None) {
            self.saved = limits;
        }
        self.generation += 1;
        let generation = self.generation;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(SEND_DELAY).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.generation == generation {
                    this.send(window, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.pending) {
            return;
        }
        self.generation += 1;
        let (turtle, limits, app) = (self.turtle, (self.down.limit, self.up.limit), self.app.clone());
        // Odloženo: zatvaranje popover-a zove ovo dok je AppView već pozajmljen
        window.defer(cx, move |window, cx| {
            let _ = app.update(cx, |app, cx| match (turtle, limits) {
                (true, (Some(down), Some(up))) => app.set_alt_limits(down, up, window, cx),
                (true, _) => {}
                (false, limits) => app.set_global_limits(limits, window, cx),
            });
        });
    }

    /// Popover se zatvara: uzmi i ono što je otkucano bez Enter-a i pošalji odmah
    fn finish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.typed(true, window, cx);
        self.typed(false, window, cx);
        self.send(window, cx);
    }

    /// Polje koje je upravo dobilo fokus (klik, Tab) označi celu vrednost: nova je zamenjuje
    fn select_on_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = [&self.down.input, &self.up.input].into_iter().find(|i| i.focus_handle(cx).is_focused(window)).cloned();
        let id = focused.as_ref().map(|i| i.entity_id());
        if self.focused == id {
            return;
        }
        self.focused = id;
        if let Some(input) = focused {
            window.defer(cx, move |window, cx| input.update(cx, |input, cx| input.select_all_from_edit_menu(window, cx)));
        }
    }

    /// Izabrano; prati klizače: oba na ∞ = No limit, pomeren bilo koji = Limited
    fn mode(&self) -> Mode {
        if self.turtle { Mode::Turtle } else { Mode::of((self.down.limit, self.up.limit), None) }
    }

    /// Klik na izbor: odmah važi
    fn choose(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        self.finish(window, cx);
        let app = self.app.clone();
        // Posle `send`, koji je takođe odložen: stari limiti pa izbor
        window.defer(cx, move |window, cx| {
            let _ = app.update(cx, |app, cx| app.set_limit_mode(mode, window, cx));
        });
    }

    /// Jedan izbor: ime i njegovi limiti ispod
    fn choice(&self, mode: Mode, limits: Limits, f: &Fluent, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let chosen = self.mode() == mode;
        let svg = if mode == Mode::Turtle { Svg::Turtle } else { Svg::SpeedLimit };
        card(f)
            .id(mode.text())
            .flex_1()
            .min_w_0()
            .px(s(6.))
            .py(s(7.))
            .flex()
            .flex_col()
            .items_center()
            .gap(s(2.))
            .rounded(px(8.))
            .when(chosen, |d| d.border_color(f.accent).bg(f.accent.opacity(0.1)))
            .when(!chosen, |d| {
                d.cursor_pointer()
                    .hover(|s| s.bg(f.subtle_hover))
                    .on_click(cx.listener(move |this, _, window, cx| this.choose(mode, window, cx)))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(s(6.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(img(icons::image(svg, if chosen { f.accent } else { f.text2 })).size(s(16.)))
                    .child(div().whitespace_nowrap().child(mode.text())),
            )
            .children(speed_limit::two_lines(limits).lines().map(|line| div().text_xs().text_color(f.text2).child(line.to_string())))
    }

    fn render_direction(&self, direction: &Direction, now: i64, f: &Fluent, window: &Window, cx: &App) -> Div {
        let labels = direction.scale.labels();
        let last = labels.len() - 1;
        div()
            .flex()
            .flex_col()
            .gap(s(2.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(s(8.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(direction.title))
                    .child(div().flex_1().text_xs().text_color(f.text2).child(format!("now {}", now_text(now))))
                    .child(
                        div().w(s(112.)).flex_none().child(
                            text_input(&direction.input, f, window, cx)
                                .text_right()
                                .when(direction.invalid, |i| i.border_color(f.critical)),
                        ),
                    ),
            )
            .child(div().px(s(8.)).child(Slider::new(&direction.slider).horizontal().bg(f.accent).accessibility_label(direction.title)))
            // Oznake: svaka centrirana ispod svog zareza
            .child(
                div().px(s(8.)).child(div().relative().h(s(16.)).text_xs().text_color(f.text2).children(labels.into_iter().enumerate().map(
                    move |(i, label)| {
                        div()
                            .absolute()
                            .top_0()
                            .left(relative(i as f32 / last as f32))
                            .ml(s(-20.))
                            .w(s(40.))
                            .flex()
                            .justify_center()
                            .whitespace_nowrap()
                            .child(label)
                    },
                ))),
            )
    }
}

impl Render for SpeedMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.select_on_focus(window, cx);
        let f = fluent(cx).clone();
        let (turtle, (down, up)) = self
            .app
            .upgrade()
            .map(|app| {
                let app = app.read(cx);
                (app.capped_turtle(), app.session_speeds())
            })
            .unwrap_or_default();
        div()
            .w(s(348.))
            .flex()
            .flex_col()
            .gap(s(12.))
            .font_family(crate::fluent::ui_font())
            .text_color(f.text1)
            .child(
                div()
                    .flex()
                    .gap(s(8.))
                    .child(self.choice(Mode::NoLimit, (None, None), &f, cx))
                    .child(self.choice(Mode::Limited, self.saved, &f, cx))
                    .child(self.choice(Mode::Turtle, turtle.map(|a| (Some(a.down), Some(a.up))).unwrap_or_default(), &f, cx)),
            )
            .child(div().text_xs().text_color(f.text2).child(speed_limit::about(self.mode())))
            .child(self.render_direction(&self.down, down, &f, window, cx))
            .child(self.render_direction(&self.up, up, &f, window, cx))
    }
}

fn now_text(speed: i64) -> String {
    if speed == 0 { "0 KB/s".into() } else { torrenter_core::format_speed(speed) }
}

impl AppView {
    /// Limiti za sve torrente koji sada važe (kornjačini ili iz podešavanja)
    pub fn limits_in_force(&self) -> Limits {
        match self.alt.filter(|a| a.enabled) {
            Some(alt) => (Some(alt.down), Some(alt.up)),
            None => self.global_limits,
        }
    }

    /// Kornjača svedena na limite izbora Limited: nikad nije brža od njih
    fn capped_turtle(&self) -> Option<AltSpeed> {
        self.alt.map(|alt| speed_limit::cap_turtle(alt, self.turtle_cap))
    }

    /// Limited je spušten ispod kornjače: spusti i nju. Dok se limiti još menjaju čeka:
    /// prolazna mala vrednost je ne sme spustiti.
    pub fn settle_turtle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.speed_menu.is_some() || self.settings.is_some() {
            return;
        }
        if let Some(alt) = self.capped_turtle() {
            self.set_alt_limits(alt.down, alt.up, window, cx);
        }
    }

    pub fn set_alt_speed(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut arguments = serde_json::json!({ "alt-speed-enabled": on });
        if let Some(alt) = self.capped_turtle() {
            self.alt = Some(AltSpeed { enabled: on, ..alt });
            arguments["alt-speed-down"] = alt.down.into();
            arguments["alt-speed-up"] = alt.up.into();
        }
        self.sync_speed_menu(window, cx);
        self.send_alt_speed(arguments, window, cx);
    }

    /// Izbor u meniju ili desni klik na dugme: odmah važi
    fn set_limit_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        if self.alt.is_some_and(|a| a.enabled) != (mode == Mode::Turtle) {
            self.set_alt_speed(mode == Mode::Turtle, window, cx);
        }
        match mode {
            Mode::NoLimit => self.set_global_limits((None, None), window, cx),
            Mode::Limited => self.set_global_limits(speed_limit::saved(&AppConfig::load().unwrap_or_default()), window, cx),
            Mode::Turtle => {}
        }
        let limits = self.limits_in_force();
        if let Some(menu) = &self.speed_menu {
            menu.update(cx, |menu, cx| menu.load(mode == Mode::Turtle, limits, window, cx));
        }
    }

    /// Desni klik na dugme: sledeći od tri izbora
    fn next_limit_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mode = Mode::of(self.limits_in_force(), self.alt).next(self.alt);
        match self.speed_menu.clone() {
            // Otvoren meni prvo pošalje ono što je u njemu menjano
            Some(menu) => menu.update(cx, |menu, cx| menu.choose(mode, window, cx)),
            None => self.set_limit_mode(mode, window, cx),
        }
    }

    /// Novi limiti kornjače (meni); da li je uključena ostaje kako jeste
    fn set_alt_limits(&mut self, down: u32, up: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(alt) = &mut self.alt else { return };
        if (alt.down, alt.up) == (down, up) {
            return;
        }
        (alt.down, alt.up) = (down, up);
        self.send_alt_speed(serde_json::json!({ "alt-speed-down": down, "alt-speed-up": up }), window, cx);
    }

    /// Limiti za sve torrente: config.json i daemon
    fn set_global_limits(&mut self, limits: Limits, window: &mut Window, cx: &mut Context<Self>) {
        self.global_limits = limits;
        let mut cfg = AppConfig::load().unwrap_or_default();
        speed_limit::store(&mut cfg, limits.0, limits.1);
        self.turtle_cap = speed_limit::turtle_cap(&cfg);
        if let Err(e) = cfg.save() {
            eprintln!("❌ Failed to save config: {}", e);
        }
        cx.notify();
        self.run_action(
            "Speed limits",
            rpc::call(move |mut c| async move {
                let r = c.set_speed_limits(limits.0.unwrap_or(0), limits.1.unwrap_or(0)).await;
                (c, r)
            }),
            window,
            cx,
        );
    }

    fn send_alt_speed(&mut self, arguments: serde_json::Value, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        self.run_action(
            "Turtle limits",
            rpc::call(move |mut c| async move {
                let r = c.session_set(arguments).await;
                (c, r)
            }),
            window,
            cx,
        );
    }

    /// Otvoren meni prati kornjaču (dugme, tray, druga aplikacija)
    pub fn sync_speed_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (turtle, limits) = (self.alt.is_some_and(|a| a.enabled), self.limits_in_force());
        if let Some(menu) = &self.speed_menu {
            menu.update(cx, |menu, cx| {
                if menu.turtle != turtle && !menu.pending {
                    menu.load(turtle, limits, window, cx);
                } else {
                    // Trenutne brzine
                    cx.notify();
                }
            });
        }
    }

    pub fn show_speed_menu(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if open == self.speed_menu.is_some() {
            return;
        }
        if let Some(menu) = self.speed_menu.take() {
            menu.update(cx, |menu, cx| menu.finish(window, cx));
        } else if let Some(alt) = self.alt {
            let (app, limits) = (cx.weak_entity(), self.limits_in_force());
            self.speed_menu = Some(cx.new(|cx| SpeedMenu::new(app, alt.enabled, limits, window, cx)));
        }
        cx.notify();
    }

    /// Dugme u statusnoj traci: šta važi. Klik otvara meni, desni klik odmah bira sledeće.
    pub fn render_speed_button(&self, f: &Fluent, cx: &mut Context<Self>) -> impl IntoElement {
        let (view, content) = (cx.weak_entity(), self.speed_menu.clone());
        div()
            .id("speed-limits-area")
            .flex_none()
            .on_mouse_down(MouseButton::Right, cx.listener(|this, _, window, cx| this.next_limit_mode(window, cx)))
            .child(
                Popover::new("speed-menu")
                    .anchor(Anchor::BottomLeft)
                    .shadow(crate::widgets::menu_shadow(f))
                    .open(self.speed_menu.is_some())
                    .on_open_change(move |open, window, cx| {
                        let open = *open;
                        let _ = view.update(cx, |this, cx| this.show_speed_menu(open, window, cx));
                    })
                    .trigger(self.speed_button(f))
                    .content(move |_, _, _| div().children(content.clone())),
            )
    }

    fn speed_button(&self, f: &Fluent) -> Button {
        let limits = self.limits_in_force();
        let mode = Mode::of(limits, self.alt);
        let (svg, color) = match mode {
            Mode::NoLimit => (Svg::SpeedLimit, f.text3),
            Mode::Limited => (Svg::SpeedLimit, f.accent),
            Mode::Turtle => (Svg::Turtle, f.critical),
        };
        Button::new("speed-limits").ghost().px(s(8.)).tooltip(speed_limit::button_tip(limits, self.alt)).child(
            div()
                .flex()
                .items_center()
                .gap(s(6.))
                .text_color(color)
                .child(img(icons::image(svg, color)).size(s(16.)))
                .child(div().text_size(s(14.)).whitespace_nowrap().child(mode.text())),
        )
    }
}
