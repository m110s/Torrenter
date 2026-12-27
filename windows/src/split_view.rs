//! Sklapanje bočne trake u uskom prozoru — isto kao AdwOverlaySplitView na Linuxu:
//! ispod `SidebarLayout::collapse_width` traka nestaje i lista dobija ceo prozor, a dugme u title bar-u je
//! prikaže preko liste. Zatvara se klikom van nje, Esc-om ili istim dugmetom.
//!
//! Prelaz pri promeni širine prozora je trenutan (kao na Linuxu); animira se samo
//! prikazivanje i skrivanje preko liste.

use crate::fluent::{Fluent, s};
use crate::layout::SidebarLayout;
use crate::{AppView, HEADER_HEIGHT};
use gpui_kit::component::TitleBar;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::time::{Duration, Instant};

/// Opruga iz AdwOverlaySplitView: `adw_spring_params_new (1, 0.5, 500)` — kritično
/// prigušena, ω = √(500 / 0.5) — i vreme za koje priđe cilju na 0.001 (njen epsilon).
const SPRING_OMEGA: f32 = 31.622_776;
const SPRING_DURATION: Duration = Duration::from_millis(292);

/// Pređeni deo puta opruge posle `t` sekundi (0 → 1, bez prebačaja)
fn spring(t: f32) -> f32 {
    1. - (1. + SPRING_OMEGA * t) * (-SPRING_OMEGA * t).exp()
}

#[derive(Default)]
pub struct SplitView {
    collapsed: bool,
    /// Prikazana preko liste (važi samo dok je sklopljena)
    show: bool,
    /// Animacija u toku: odakle je krenula i kada
    animation: Option<(f32, Instant)>,
}

impl SplitView {
    /// Poziva se iz render-a. Promena je trenutna, bez animacije.
    fn set_collapsed(&mut self, collapsed: bool) {
        if self.collapsed != collapsed {
            *self = Self { collapsed, ..Default::default() };
        }
    }

    pub fn is_collapsed(&self) -> bool {
        self.collapsed
    }

    /// Traka je prikazana preko liste (ili upravo ulazi)
    pub fn is_shown(&self) -> bool {
        self.collapsed && self.show
    }

    /// Kreće od trenutnog položaja, pa klik usred animacije ne pravi skok
    fn set_shown(&mut self, show: bool) {
        if self.collapsed && self.show != show {
            self.animation = Some((self.progress(), Instant::now()));
            self.show = show;
        }
    }

    fn is_animating(&self) -> bool {
        self.animation.is_some_and(|(_, start)| start.elapsed() < SPRING_DURATION)
    }

    /// 0 = skrivena, 1 = cela na ekranu
    fn progress(&self) -> f32 {
        let target = if self.show { 1. } else { 0. };
        match self.animation {
            Some((from, start)) if start.elapsed() < SPRING_DURATION => {
                from + (target - from) * spring(start.elapsed().as_secs_f32())
            }
            _ => target,
        }
    }
}

impl AppView {
    /// Uskladi sa širinom prozora (iz render-a) i traži sledeći frame dok animacija traje
    pub fn sync_split_view(&mut self, window: &mut Window) {
        let width = f32::from(window.viewport_size().width);
        match &self.fitting {
            // Prozor se upravo širi: traka ostaje kakva jeste, da se ne bi sklopila pa otvorila
            Some(fitting) if fitting.waits(width) => window.request_animation_frame(),
            fitting => {
                let switched = fitting.is_some();
                self.fitting = None;
                self.split_view.set_collapsed(width <= self.layout.collapse_width());
                // Prozor nije mogao da se proširi: bez ovoga se nov izgled ne bi video
                if switched {
                    self.split_view.set_shown(true);
                }
            }
        }
        if self.split_view.is_animating() {
            window.request_animation_frame();
        }
    }

    pub fn toggle_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_sidebar(!self.split_view.is_shown(), window, cx);
    }

    pub fn show_sidebar(&mut self, show: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.split_view.set_shown(show);
        // Polje za pretragu je ispod trake; ↑/↓ i dalje biraju torrent, kao na Linuxu
        self.list_focus.focus(window, cx);
        cx.notify();
    }

    /// Sklopljena traka preko cele visine prozora, i preko title bar-a (njen header je isti
    /// kao u širokom prozoru), sa zatamnjenom listom iza
    pub fn render_sidebar_overlay(
        &self,
        f: &Fluent,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let progress = self.split_view.progress();
        if !self.split_view.is_collapsed() || progress <= 0. {
            return None;
        }
        let open = self.split_view.is_shown();
        // libadwaita --shade-color
        let shade = if f.dark { 0.25 } else { 0.07 };
        let overlay = div()
            .absolute()
            .inset_0()
            .child(
                // occlude: ispod je title bar — klik zatvara traku, ne pomera prozor
                div()
                    .id("sidebar-shade")
                    .absolute()
                    .inset_0()
                    .bg(gpui_kit::black().opacity(shade * progress))
                    .when(open, |d| {
                        d.occlude().on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.show_sidebar(false, window, cx);
                            }),
                        )
                    }),
            )
            .child(
                div()
                    .id("sidebar-overlay")
                    .when(open, |d| d.occlude())
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(-width * (1. - progress))
                    .w(width)
                    .flex()
                    .flex_col()
                    .bg(f.chrome_solid)
                    .shadow_lg()
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            // Bez dugmadi prozora, samo pomeranje prozora
                            .child(
                                TitleBar::new()
                                    .window_controls(false)
                                    .pl_0()
                                    .h(s(HEADER_HEIGHT))
                                    .bg(f.chrome_solid)
                                    .border_color(f.stroke)
                                    .when(self.layout == SidebarLayout::Tabs, |d| d.border_b_0()),
                            )
                            .child(div().absolute().inset_0().child(self.render_sidebar_header("overlay-menu", f, window, cx))),
                    )
                    .child(div().flex_1().min_h_0().child(self.render_sidebar(f, width, window, cx))),
            );
        Some(overlay.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    // Ne `super::*`: gpui_kit izvozi i svoj `test` makro
    use super::{SplitView, spring};
    use std::time::{Duration, Instant};

    #[test]
    fn spring_reaches_the_target_without_overshoot() {
        assert_eq!(spring(0.), 0.);
        let samples: Vec<f32> = (0..=292).map(|ms| spring(ms as f32 / 1000.)).collect();
        assert!(samples.windows(2).all(|w| w[0] <= w[1]));
        let end = *samples.last().unwrap();
        assert!((0.9985..=1.).contains(&end), "{end}");
    }

    #[test]
    fn sidebar_opens_only_while_collapsed() {
        let mut view = SplitView::default();
        view.set_shown(true);
        assert!(!view.is_shown());

        view.set_collapsed(true);
        assert_eq!(view.progress(), 0.);
        view.set_shown(true);
        assert!(view.is_shown() && view.is_animating());

        // Širi prozor zatvara traku preko liste, i ponovno sužavanje je ne vraća
        view.set_collapsed(false);
        view.set_collapsed(true);
        assert!(!view.is_shown() && !view.is_animating());
    }

    #[test]
    fn closing_midway_continues_from_the_current_position() {
        let mut view = SplitView { collapsed: true, ..Default::default() };
        view.show = true;
        view.animation = Some((0., Instant::now() - Duration::from_millis(60)));
        let before = view.progress();
        assert!(before > 0.3 && before < 0.9, "{before}");
        view.set_shown(false);
        assert!((view.progress() - before).abs() < 0.1);
    }
}
