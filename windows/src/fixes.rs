//! „What to fix“ (core `fixes`, Linux: ui/fixes.rs): dugme sa trouglom i brojem u naslovnoj
//! traci, vidljivo samo kad ima šta da se popravi, i lista problema sa dugmadima koja pomažu.

use crate::AppView;
use crate::fluent::{Fluent, fluent, glyph, icon, s};
use crate::list::LIMIT_COLOR;
use crate::widgets::Tip as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::popover::{Popover, PopoverState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use torrenter_core::config::AppConfig;
use torrenter_core::fixes::{self, Action, Problem, Step};

const WIDTH: f32 = 420.;
const MAX_HEIGHT: f32 = 520.;
/// Širina dugmeta sa razmakom (naslov sklopljene trake ostaje na sredini)
pub const BUTTON_WIDTH: f32 = 54.;

impl AppView {
    /// Posle svakog osvežavanja liste i kad se promeni ono što je sakriveno
    pub fn find_problems(&mut self, hidden: &[String]) {
        self.problems = fixes::current(&self.torrents, self.port.status, hidden);
    }

    pub fn render_fix_button(&self, f: &Fluent, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if self.problems.is_empty() {
            return None;
        }
        let color = if self.problems.iter().any(|p| p.kind.is_serious()) { f.critical } else { rgb(LIMIT_COLOR).into() };
        let view = cx.weak_entity();
        Some(
            Popover::new("fix-menu")
                .anchor(Anchor::TopRight)
                .shadow(crate::widgets::menu_shadow(f))
                .trigger(
                    Button::new("fix").ghost().tooltip("What to fix").child(
                        div()
                            .flex()
                            .items_center()
                            .gap(s(6.))
                            .text_color(color)
                            .child(glyph(icon::WARNING).text_color(color))
                            .child(self.problems.len().to_string()),
                    ),
                )
                .content(move |_, _, cx| {
                    let f = fluent(cx).clone();
                    let problems = view.upgrade().map(|v| v.read(cx).problems.clone()).unwrap_or_default();
                    let popover = cx.entity();
                    let rows = problems.iter().enumerate().map(|(i, p)| problem_row(i, p, &view, &popover, &f)).collect::<Vec<_>>();
                    div()
                        .w(s(WIDTH))
                        .flex()
                        .flex_col()
                        .child(div().px(s(12.)).pt(s(8.)).pb(s(4.)).font_weight(FontWeight::BOLD).child("What to fix"))
                        .child(div().id("fix-list").max_h(s(MAX_HEIGHT)).overflow_y_scroll().children(rows))
                }),
        )
    }

    fn run_fix(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        match step {
            Step::Rpc(calls, done) => self.torrent_rpcs("What to fix", calls, done, window, cx),
            Step::PortForwarding => {
                let on = serde_json::json!({ "port-forwarding-enabled": true });
                let done = Some("Port forwarding is on, checking the port…");
                self.torrent_rpc("Port forwarding", "session-set", on, done, window, cx);
                self.check_port_soon(cx);
            }
            Step::CheckPort => self.check_port(cx),
            Step::ShowTorrent(id) => self.find_in_list(id, window, cx),
            Step::OpenFolder(dir) => crate::shell::open_folder(std::path::Path::new(&dir)),
            Step::Hide(keys) => {
                let mut cfg = AppConfig::load().unwrap_or_default();
                cfg.hidden_problems.extend(keys);
                if let Err(e) = cfg.save() {
                    eprintln!("❌ Failed to save config: {}", e);
                }
                self.find_problems(&cfg.hidden_problems);
                cx.notify();
            }
        }
    }
}

fn problem_row(ix: usize, problem: &Problem, view: &WeakEntity<AppView>, popover: &Entity<PopoverState>, f: &Fluent) -> impl IntoElement {
    let (symbol, color): (char, Hsla) = if problem.kind.is_serious() { (icon::ERROR, f.critical) } else { (icon::WARNING, rgb(LIMIT_COLOR).into()) };
    let actions = problem.actions.iter().enumerate().map(|(i, a)| action_button(ix * 10 + i, a, view, popover, f)).collect::<Vec<_>>();
    div()
        .id(("problem", ix))
        .tip(problem.tooltip.clone())
        .px(s(12.))
        .py(s(10.))
        .flex()
        .gap(s(12.))
        .when(ix > 0, |d| d.border_t_1().border_color(f.stroke))
        .child(div().flex_none().pt(s(2.)).child(glyph(symbol).text_color(color)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(s(2.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(problem.title.clone()))
                .child(div().text_xs().text_color(f.text2).child(problem.text.clone()))
                .child(
                    div()
                        .pt(s(6.))
                        .flex()
                        .items_center()
                        .gap(s(6.))
                        .children(actions)
                        .child(div().flex_1())
                        .when_some(problem.since.clone(), |d, since| d.child(div().flex_none().text_xs().text_color(f.text2).child(since))),
                ),
        )
}

fn action_button(id: usize, action: &Action, view: &WeakEntity<AppView>, popover: &Entity<PopoverState>, f: &Fluent) -> impl IntoElement {
    let (step, view, popover, hover) = (action.step.clone(), view.clone(), popover.clone(), f.subtle_hover);
    div()
        .id(("fix-action", id))
        .tip(action.tooltip)
        .flex_none()
        .px(s(10.))
        .h(s(28.))
        .flex()
        .items_center()
        .rounded(px(4.))
        .border_1()
        .border_color(f.stroke)
        .bg(f.card)
        .text_size(s(13.))
        .cursor_pointer()
        .hover(move |d| d.bg(hover))
        .child(action.label.clone())
        .on_click(move |_, window, cx| {
            // Ovi koraci vode na drugo mesto
            if matches!(step, Step::ShowTorrent(_) | Step::OpenFolder(_)) {
                popover.update(cx, |state, cx| state.dismiss(window, cx));
            }
            let _ = view.update(cx, |this, cx| this.run_fix(step.clone(), window, cx));
        })
}
