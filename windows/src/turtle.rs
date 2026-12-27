//! Kornjača u statusnoj traci (Linux: status_bar.rs + turtle_popover.rs): klik uključuje /
//! isključuje spore limite, a strelica pored nje ili desni klik otvara popover sa prekidačem
//! i vrednostima. Vrednosti su u daemonu, iste kao u Preferences › Downloading i tabu Limits.

use crate::fluent::{Fluent, fluent, glyph_sized, icon, s};
use crate::icons::{self, Svg};
use crate::rpc;
use crate::widgets::{Tip as _, card, row_title};
use crate::AppView;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    input::{InputEvent, InputState, NumberInput},
    popover::Popover,
    switch::Switch,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::time::Duration;

/// Posle poslednje izmene se čeka ovoliko, da svaki taster ne šalje svoj zahtev
const SEND_DELAY: Duration = Duration::from_millis(500);

pub struct TurtleView {
    app: WeakEntity<AppView>,
    down: Entity<InputState>,
    up: Entity<InputState>,
    generation: u64,
    /// Polje koje je imalo fokus pri prošlom crtanju
    focused: Option<EntityId>,
    _subscriptions: Vec<Subscription>,
}

impl TurtleView {
    fn new(app: WeakEntity<AppView>, down: u32, up: u32, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let number = |value: u32, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).default_value(value.max(1).to_string()).step(10.).min(1.).max(999_999.))
        };
        let (down, up) = (number(down, window, cx), number(up, window, cx));
        let subscriptions = [&down, &up]
            .into_iter()
            .map(|input| {
                cx.subscribe_in(input, window, |this, _, e: &InputEvent, window, cx| match e {
                    InputEvent::Change => this.schedule(window, cx),
                    InputEvent::PressEnter { .. } => this.send(window, cx),
                    _ => {}
                })
            })
            .collect();
        Self { app, down, up, generation: 0, focused: None, _subscriptions: subscriptions }
    }

    fn value(input: &Entity<InputState>, cx: &App) -> Option<u32> {
        input.read(cx).value().trim().parse::<u32>().ok().filter(|v| (1..=999_999).contains(v))
    }

    fn schedule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
    }

    /// Polje bez ispravnog broja (npr. obrisano dok se kuca nova vrednost) ne šalje ništa
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.generation += 1;
        let (Some(down), Some(up)) = (Self::value(&self.down, cx), Self::value(&self.up, cx)) else { return };
        let app = self.app.clone();
        // Odloženo: zatvaranje popover-a zove ovo dok je AppView već pozajmljen
        window.defer(cx, move |window, cx| {
            let _ = app.update(cx, |app, cx| app.set_alt_limits(down, up, window, cx));
        });
    }
}

impl TurtleView {
    /// Polje koje je upravo dobilo fokus (otvaranje, Tab) označi ceo broj: nov ga zamenjuje,
    /// umesto da se dopiše na njega
    fn select_on_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = [&self.down, &self.up].into_iter().find(|i| i.focus_handle(cx).is_focused(window)).cloned();
        let id = focused.as_ref().map(|i| i.entity_id());
        if self.focused == id {
            return;
        }
        self.focused = id;
        if let Some(input) = focused {
            window.defer(cx, move |window, cx| input.update(cx, |input, cx| input.select_all_from_edit_menu(window, cx)));
        }
    }
}

impl Render for TurtleView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.select_on_focus(window, cx);
        let f = fluent(cx).clone();
        let on = self.app.upgrade().and_then(|app| app.read(cx).alt).is_some_and(|a| a.enabled);
        let line = |last: bool| div().px(s(12.)).min_h(s(52.)).flex().items_center().gap(s(12.)).when(!last, |d| d.border_b_1().border_color(f.divider));
        let limit = |title: &'static str, input: &Entity<InputState>, last: bool| {
            line(last)
                .child(row_title(&f, title, Some("KB/s")))
                .child(div().w(s(150.)).flex_none().child(NumberInput::new(input).accessibility_label(title)))
        };
        card(&f)
            .w(s(320.))
            .font_family(crate::fluent::ui_font())
            .text_color(f.text1)
            .child(
                line(false)
                    .child(row_title(&f, "Turtle Mode", None))
                    .child(Switch::new("turtle-switch").checked(on).on_click(cx.listener(|this, on: &bool, window, cx| {
                        let on = *on;
                        let _ = this.app.update(cx, |app, cx| app.set_alt_speed(on, window, cx));
                        cx.notify();
                    }))),
            )
            .child(limit("Download Limit", &self.down, false))
            .child(limit("Upload Limit", &self.up, true))
    }
}

impl AppView {
    pub fn set_alt_speed(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(alt) = &mut self.alt {
            alt.enabled = on;
        }
        self.send_alt_speed(serde_json::json!({ "alt-speed-enabled": on }), window, cx);
    }

    /// Novi limiti kornjače (popover); da li je uključena ostaje kako jeste
    fn set_alt_limits(&mut self, down: u32, up: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(alt) = &mut self.alt else { return };
        if (alt.down, alt.up) == (down, up) {
            return;
        }
        (alt.down, alt.up) = (down, up);
        self.send_alt_speed(serde_json::json!({ "alt-speed-down": down, "alt-speed-up": up }), window, cx);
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

    fn show_turtle_menu(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if open == self.turtle.is_some() {
            return;
        }
        if let Some(turtle) = self.turtle.take() {
            // Ono što još čeka šalje se odmah
            turtle.update(cx, |turtle, cx| turtle.send(window, cx));
        } else if let Some(alt) = self.alt {
            let app = cx.weak_entity();
            let turtle = cx.new(|cx| TurtleView::new(app, alt.down, alt.up, window, cx));
            // Odmah može da se kuca nova vrednost (popover pri otvaranju fokusira sebe)
            let down = turtle.read(cx).down.clone();
            window.on_next_frame(move |window, cx| down.update(cx, |input, cx| input.focus(window, cx)));
            self.turtle = Some(turtle);
        }
        cx.notify();
    }

    /// Kornjača i strelica pored nje
    pub fn render_turtle(&self, f: &Fluent, cx: &mut Context<Self>) -> impl IntoElement {
        let alt = self.alt;
        let on = alt.is_some_and(|a| a.enabled);
        let tooltip = match alt {
            Some(a) if on => format!(
                "Alternative speed limits are on: ↓ {} KB/s · ↑ {} KB/s\nClick to turn them off, right-click to change them",
                a.down, a.up
            ),
            Some(a) => format!("Turn on alternative speed limits (↓ {} KB/s · ↑ {} KB/s)\nRight-click to change them", a.down, a.up),
            None => "Alternative speed limits".to_string(),
        };
        let view = cx.weak_entity();
        let content = self.turtle.clone();
        div()
            .flex()
            .items_center()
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
                            .on_mouse_down(MouseButton::Right, cx.listener(|this, _, window, cx| this.show_turtle_menu(true, window, cx)))
                    })
                    .when(alt.is_none(), |d| d.opacity(0.5))
                    .child(img(icons::image(Svg::Turtle, if on { f.accent } else { f.text3 })).size(s(16.))),
            )
            .when(alt.is_some(), |d| {
                d.child(
                    Popover::new("turtle-menu")
                        .anchor(Anchor::BottomLeft)
                        .shadow(crate::widgets::menu_shadow(f))
                        .open(self.turtle.is_some())
                        .on_open_change(move |open, window, cx| {
                            let open = *open;
                            let _ = view.update(cx, |this, cx| this.show_turtle_menu(open, window, cx));
                        })
                        .trigger(
                            Button::new("turtle-arrow")
                                .ghost()
                                .w(s(20.))
                                .px_0()
                                .tooltip("Set turtle speed limits")
                                .child(glyph_sized(icon::CHEVRON_UP, 10.).text_color(f.text2)),
                        )
                        .content(move |_, _, _| div().children(content.clone())),
                )
            })
    }
}
