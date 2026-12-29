//! Kornjača i meni za brzinu u statusnoj traci (Linux: status_bar.rs + speed_menu.rs). Klik na
//! kornjaču uključuje / isključuje spore limite. Dugme pored nje pokazuje limite koji sada
//! važe, a popover ih menja klizačem ili kucanjem ("3 MB/s", "500 KB", prazno = bez limita).
//!
//! Klizači uvek menjaju limite koji su na snazi: kornjača isključena = limiti za sve torrente
//! (config.json + daemon), uključena = limiti kornjače (samo u daemonu).

use crate::AppView;
use crate::fluent::{Fluent, fluent, glyph_sized, icon, s};
use crate::icons::{self, Svg};
use crate::rpc;
use crate::widgets::{Tip as _, card, row_title, text_input};
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    input::{InputEvent, InputState},
    popover::Popover,
    slider::{Slider, SliderEvent, SliderState},
    switch::Switch,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::time::Duration;
use torrenter_core::config::AppConfig;
use torrenter_core::speed_limit::{self, Scale};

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
    /// U polju je nešto što nije vrednost
    invalid: bool,
}

impl Direction {
    fn show(&mut self, limit: Option<u32>, move_slider: bool, window: &mut Window, cx: &mut Context<SpeedMenu>) {
        self.limit = limit;
        self.invalid = false;
        self.input.update(cx, |input, cx| input.set_value(speed_limit::text_or_none(limit), window, cx));
        if move_slider {
            // Otkucana vrednost je uvek na 2/3; dok se klizač vuče, skala mora da miruje
            self.scale = self.base.around(limit);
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
        let mut this = Self { app, down, up, turtle, generation: 0, pending: false, focused: None, _subscriptions: subscriptions };
        this.load(turtle, limits, window, cx);
        this
    }

    fn direction(&mut self, download: bool) -> &mut Direction {
        if download { &mut self.down } else { &mut self.up }
    }

    /// Prikaži limite koji važe
    fn load(&mut self, turtle: bool, limits: Limits, window: &mut Window, cx: &mut Context<Self>) {
        self.turtle = turtle;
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
        let (alt, (down, up)) = self
            .app
            .upgrade()
            .map(|app| {
                let app = app.read(cx);
                (app.alt, app.session_speeds())
            })
            .unwrap_or_default();
        let on = alt.is_some_and(|a| a.enabled);
        div()
            .w(s(348.))
            .flex()
            .flex_col()
            .gap(s(12.))
            .font_family(crate::fluent::ui_font())
            .text_color(f.text1)
            .child(
                card(&f)
                    .px(s(12.))
                    .min_h(s(52.))
                    .flex()
                    .items_center()
                    .gap(s(12.))
                    .child(img(icons::image(Svg::Turtle, if on { f.accent } else { f.text2 })).size(s(16.)))
                    .child(row_title(
                        &f,
                        "Turtle Mode",
                        alt.map(|a| format!("↓ {} · ↑ {}", speed_limit::text(a.down), speed_limit::text(a.up))).as_deref(),
                    ))
                    .child(Switch::new("turtle-switch").checked(on).on_click(cx.listener(|this, on: &bool, window, cx| {
                        let on = *on;
                        this.finish(window, cx);
                        let app = this.app.clone();
                        // Posle `send`, koji je takođe odložen: stari limiti pa kornjača
                        window.defer(cx, move |window, cx| {
                            let _ = app.update(cx, |app, cx| app.set_alt_speed(on, window, cx));
                        });
                    }))),
            )
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(f.text2)
                    .child(if self.turtle { "Turtle limits" } else { "Limits for all torrents" }),
            )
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

    pub fn set_alt_speed(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(alt) = &mut self.alt {
            alt.enabled = on;
        }
        self.sync_speed_menu(window, cx);
        self.send_alt_speed(serde_json::json!({ "alt-speed-enabled": on }), window, cx);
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
            "Alternative speed limits",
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

    /// Kornjača i dugme sa limitima pored nje
    pub fn render_turtle(&self, f: &Fluent, cx: &mut Context<Self>) -> impl IntoElement {
        let alt = self.alt;
        let on = alt.is_some_and(|a| a.enabled);
        let tooltip = match alt {
            Some(a) => {
                let limits = format!("↓ {} · ↑ {}", speed_limit::text(a.down), speed_limit::text(a.up));
                if on {
                    format!("Alternative speed limits are on: {limits}\nClick to turn them off, right-click to change them")
                } else {
                    format!("Turn on alternative speed limits ({limits})\nRight-click to change them")
                }
            }
            None => "Alternative speed limits".to_string(),
        };
        let view = cx.weak_entity();
        let content = self.speed_menu.clone();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(s(4.))
            .child(
                div()
                    .id("turtle")
                    .size(s(32.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .tip(tooltip)
                    .when(on, |d| d.bg(f.accent.opacity(0.12)))
                    .when(alt.is_some(), |d| {
                        d.cursor_pointer()
                            .hover(|s| s.bg(f.subtle_hover))
                            .on_click(cx.listener(move |this, _, window, cx| this.set_alt_speed(!on, window, cx)))
                            .on_mouse_down(MouseButton::Right, cx.listener(|this, _, window, cx| this.show_speed_menu(true, window, cx)))
                    })
                    .when(alt.is_none(), |d| d.opacity(0.5))
                    .child(img(icons::image(Svg::Turtle, if on { f.accent } else { f.text3 })).size(s(16.))),
            )
            .when(alt.is_some(), |d| {
                d.child(
                    Popover::new("speed-menu")
                        .anchor(Anchor::BottomLeft)
                        .shadow(crate::widgets::menu_shadow(f))
                        .open(self.speed_menu.is_some())
                        .on_open_change(move |open, window, cx| {
                            let open = *open;
                            let _ = view.update(cx, |this, cx| this.show_speed_menu(open, window, cx));
                        })
                        .trigger(self.limits_button(f))
                        .content(move |_, _, _| div().children(content.clone())),
                )
            })
    }

    fn limits_button(&self, f: &Fluent) -> Button {
        let limits = self.limits_in_force();
        let limited = limits != (None, None);
        let color: Hsla = if limited { rgb(crate::list::LIMIT_COLOR).into() } else { f.text3 };
        let text = if limited {
            [("↓", limits.0), ("↑", limits.1)]
                .into_iter()
                .filter_map(|(arrow, limit)| limit.map(|l| format!("{arrow} {}", speed_limit::text(l))))
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            "No limit".to_string()
        };
        Button::new("speed-limits")
            .ghost()
            .px(s(8.))
            .tooltip(format!(
                "Speed limits for all torrents\nDownload: {}\nUpload: {}",
                speed_limit::text_or_none(limits.0),
                speed_limit::text_or_none(limits.1)
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(s(6.))
                    // Samo ikonica je narandžasta; tekst je siv kao i ostatak statusne trake
                    .text_color(f.text3)
                    .child(img(icons::image(Svg::SpeedLimit, color)).size(s(16.)))
                    .child(div().text_size(s(14.)).whitespace_nowrap().child(text))
                    .child(glyph_sized(icon::CHEVRON_UP, 10.).text_color(f.text2)),
            )
    }
}
