//! Red sa imenom torrenta (Info u izgledu Tabs, „Selected Torrent“ u izgledu Classic): ispod
//! imena folder, a kad torrent stoji ili je spor — razlog i dugme koje pomaže (core `why`,
//! Linux: ui/why_row.rs). Red uvek ima dva reda teksta, pa se raspored ne menja.

use std::rc::Rc;

use crate::AppView;
use crate::fluent::{Fluent, glyph, icon, s};
use crate::list::LIMIT_COLOR;
use crate::widgets::Tip as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use torrenter_core::transmission::TorrentInfo;
use torrenter_core::why::{Fix, Level, Reason, SeedGoal, Session, why};

impl AppView {
    pub fn why_slow(&self, t: &TorrentInfo) -> Option<Reason> {
        why(t, &Session::new(&self.torrents, self.global_limits, self.alt))
    }

    pub fn apply_fix(&mut self, id: i32, fix: Fix, window: &mut Window, cx: &mut Context<Self>) {
        match fix {
            Fix::TorrentLimits => self.open_properties(id, crate::properties::Tab::Limits, window, cx),
            Fix::SpeedMenu => self.show_speed_menu(true, window, cx),
            Fix::TurtleOff => self.set_alt_speed(false, window, cx),
            Fix::StartNow | Fix::TryAgain | Fix::AskAgain => {
                let Some(method) = fix.method() else { return };
                let done = (fix == Fix::AskAgain).then_some("Asked the trackers for more peers");
                self.torrent_rpc(fix.label(), method, serde_json::json!({ "ids": [id] }), done, window, cx);
            }
        }
    }

    /// Jedan RPC poziv, poruka o ishodu i osvežavanje liste
    pub fn torrent_rpc(
        &mut self,
        what: &'static str,
        method: &'static str,
        arguments: serde_json::Value,
        done: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.torrent_rpcs(what, vec![(method, arguments)], done, window, cx);
    }

    /// Pozivi redom; prvi neuspeo prekida
    pub fn torrent_rpcs(
        &mut self,
        what: &'static str,
        calls: Vec<(&'static str, serde_json::Value)>,
        done: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let result = crate::rpc::call(move |mut c| async move {
                let mut r = Ok(());
                for (method, arguments) in calls {
                    r = c.raw_request(method, arguments).await;
                    if r.is_err() {
                        break;
                    }
                }
                (c, r)
            })
            .await;
            let _ = this.update_in(cx, |this, window, cx| {
                match (result, done) {
                    (Err(e), _) => crate::widgets::notify(Notification::error(format!("{what}: {e}")), true, window, cx),
                    (Ok(()), Some(text)) => crate::widgets::notify(Notification::info(text), false, window, cx),
                    _ => {}
                }
                torrenter_core::fixes::check_soon();
                this.refresh();
            });
        })
        .detach();
    }
}

/// `compact` = uzana traka (Classic): dugme je ikonica, da razlog ne bi bio skraćen
pub fn why_row(t: &TorrentInfo, reason: Option<Reason>, plain_icon: char, compact: bool, app: WeakEntity<AppView>, f: &Fluent) -> Stateful<Div> {
    let folder = t.download_dir.clone().unwrap_or_else(|| "Unknown".into());
    let tooltip = match &reason {
        Some(r) => format!("{}\n{}\n\n{}", t.name, folder, r.detail),
        None => format!("{}\n{}", t.name, folder),
    };
    let (symbol, color, text_color) = match reason.as_ref().map(|r| r.level) {
        Some(Level::Error) => (icon::ERROR, f.critical, f.critical),
        Some(Level::Warning) => (icon::WARNING, rgb(LIMIT_COLOR).into(), rgb(LIMIT_COLOR).into()),
        Some(Level::Note) => (icon::INFO, f.accent, f.text2),
        None => (plain_icon, f.accent, f.text2),
    };
    let fix = reason.as_ref().and_then(|r| r.fix);
    let id = t.id;
    let hover = f.subtle_hover;
    div()
        .id("torrent-name")
        .tip(tooltip)
        .flex_1()
        .min_w_0()
        .pl(s(12.))
        .pr(s(if fix.is_some() { 6. } else { 12. }))
        .flex()
        .items_center()
        .gap(s(12.))
        .child(glyph(symbol).text_color(color))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().truncate().font_weight(FontWeight::BOLD).child(t.name.clone()))
                .child(div().text_xs().text_color(text_color).truncate().child(reason.map_or(folder, |r| r.text))),
        )
        .when_some(fix, |d, fix| {
            let content = if compact { glyph(fix_icon(fix)) } else { div().child(fix.label()) };
            let tip = if compact { format!("{}\n{}", fix.label(), fix.tooltip()) } else { fix.tooltip().to_string() };
            d.child(
                div()
                    .id("why-fix")
                    .flex_none()
                    .px(s(8.))
                    .h(s(28.))
                    .flex()
                    .items_center()
                    .rounded(px(4.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(f.accent)
                    .cursor_pointer()
                    .hover(move |d| d.bg(hover))
                    .tip(tip)
                    .child(content)
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        let _ = app.update(cx, |app, cx| app.apply_fix(id, fix, window, cx));
                    }),
            )
        })
}

fn fix_icon(fix: Fix) -> char {
    match fix {
        Fix::StartNow | Fix::TryAgain => icon::PLAY,
        Fix::AskAgain => icon::REFRESH,
        Fix::TorrentLimits | Fix::SpeedMenu | Fix::TurtleOff => icon::SPEED_MEDIUM,
    }
}

/// „Seed up to“: izbor odnosa do kog se deli
pub fn seed_goal_choice(
    id: &'static str,
    choices: &'static [SeedGoal],
    goal: SeedGoal,
    f: &Fluent,
    on_select: impl Fn(SeedGoal, &mut Window, &mut App) + 'static,
) -> Div {
    let labels: Vec<String> = choices.iter().map(|c| c.label()).collect();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    let selected = choices.iter().position(|c| *c == goal).unwrap_or(usize::MAX);
    let on_select = Rc::new(on_select);
    div()
        .flex_none()
        .w(s(if choices.len() > 4 { 270. } else { 200. }))
        .child(crate::widgets::toggle_group(id, f, &labels, selected, move |ix, window, cx| on_select(choices[ix], window, cx)))
}
