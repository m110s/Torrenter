//! Clipboard banner (Linux: clipboard_monitor.rs): magnet link u clipboard-u →
//! „Add magnet link "ime"“ iznad liste, sa Add i ✕. Link torrenta koji je već u listi
//! (isti info-hash) se ne nudi. Posle Add / ✕ clipboard se prazni.
//!
//! GPUI nema događaj promene clipboard-a: provera pri svakom osvežavanju liste (2 s)
//! i kad prozor postane aktivan. Isti tekst se nudi samo jednom.

use crate::fluent::{glyph, icon, s};
use crate::{AppView, rpc};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::*;
use torrenter_core::magnet::{display_name, is_magnet_link, magnet_info_hash, normalize_magnet};

impl AppView {
    pub fn check_clipboard(&mut self, cx: &mut Context<Self>) {
        // Pre prvog fetch-a ne znamo šta je već dodato
        if !self.loaded {
            return;
        }
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else { return };
        let text = text.trim().to_string();
        if !is_magnet_link(&text) || text == self.clip_last {
            return;
        }
        self.clip_last = text.clone();
        if self.magnet_in_list(&text) {
            return;
        }
        self.clip_offer = Some(text);
        cx.notify();
    }

    fn magnet_in_list(&self, magnet: &str) -> bool {
        let Some(hash) = magnet_info_hash(magnet) else { return false };
        self.torrents.iter().any(|t| t.hash_string.as_deref().is_some_and(|h| h.eq_ignore_ascii_case(&hash)))
    }

    fn dismiss_clipboard(&mut self, cx: &mut Context<Self>) {
        self.clip_offer = None;
        self.clip_last.clear();
        cx.write_to_clipboard(ClipboardItem::new_string(String::new()));
        cx.notify();
    }

    fn add_from_clipboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(link) = self.clip_offer.clone() else { return };
        self.dismiss_clipboard(cx);
        let link = normalize_magnet(&link);
        self.run_action(
            "Add magnet link",
            rpc::call(move |mut c| async move {
                let r = c.add_magnet(&link, None).await;
                (c, r)
            }),
            window,
            cx,
        );
    }

    pub fn render_clipboard_banner(&self, cx: &mut Context<Self>) -> AnyElement {
        // Tekst ostaje i dok se baner zatvara (clip_offer je tada već None)
        // Linux: label max_width_chars(50), skraćivanje u sredini
        let label = format!("Add magnet link \"{}\"", ellipsize_middle(&display_name(&self.clip_shown), 32));
        // Adwaita .toolbar.osd: tamna podloga, svetao tekst (u obe teme)
        let osd = hsla(0., 0., 0.1, 0.9);
        // U samoj listi iznad torrenta (Linux: GtkRevealer SlideDown), gura listu na dole
        div()
            .pt(s(12.))
            .px(s(12.))
            .flex()
            .justify_center()
            .child(
                div()
                    .id("clipboard-banner")
                    // Uzak prozor: baner se skuplja (tekst se dodatno skraćuje), ne izlazi van liste
                    .min_w_0()
                    .min_h(s(48.))
                    .flex()
                    .items_center()
                    .gap(s(12.))
                    .pl(s(16.))
                    .pr(s(8.))
                    .py(s(6.))
                    .rounded(px(12.))
                    .bg(osd)
                    .text_color(gpui_kit::white())
                    .child(glyph(icon::LINK).text_size(s(18.)))
                    .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(label))
                    .child(
                        Button::new("clipboard-add")
                            .primary()
                            .label("Add")
                            .on_click(cx.listener(|this, _, window, cx| this.add_from_clipboard(window, cx))),
                    )
                    .child(
                        div()
                            .id("clipboard-close")
                            .size(s(32.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .cursor_pointer()
                            .hover(|st| st.bg(gpui_kit::white().opacity(0.12)))
                            .child(glyph(icon::CANCEL).text_size(s(12.)))
                            .on_click(cx.listener(|this, _, _, cx| this.dismiss_clipboard(cx))),
                    ),
            )
            .into_any_element()
    }
}

/// „početak…kraj“ (GTK EllipsizeMode::Middle) — najviše `max` znakova
fn ellipsize_middle(text: &str, max: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max {
        return text.to_string();
    }
    let keep = max.saturating_sub(1);
    let head = keep.div_ceil(2);
    let tail = keep - head;
    let mut out: String = chars[..head].iter().collect();
    out.push('…');
    out.extend(&chars[chars.len() - tail..]);
    out
}

#[cfg(test)]
mod tests {
    use super::ellipsize_middle;

    #[test]
    fn middle_ellipsis() {
        assert_eq!(ellipsize_middle("short", 32), "short");
        let s = ellipsize_middle("The Man with the Bag 2026 1080p WEB-DL HEVC x265 5.1 BONE", 32);
        assert_eq!(s.chars().count(), 32);
        assert!(s.starts_with("The Man with the") && s.ends_with("5.1 BONE"));
    }
}
