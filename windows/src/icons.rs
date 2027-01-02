//! Torrenter's own symbolic icons (same SVGs as the Linux GResource), recolored:
//! Segoe Fluent Icons has no turtle and no gauge like the Linux version.

use gpui_kit::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Svg {
    Turtle,
    SpeedLimit,
    App,
    /// Header: filter (tri linije) i sort (↑↓) — tanje (1 px) od Linux ikonica
    /// (1,5 px), kao Segoe Fluent ikonice pored njih
    Filter,
    Sort,
    /// Header sklopljenog prikaza: bočna traka (Linux: sidebar-show-symbolic)
    Sidebar,
    /// Zatvara panel desno: sajt i mapu delova (Linux: sidebar-show-right-symbolic)
    SidebarRight,
    /// Play u listi: trougao na ekranu, da se razlikuje od Start (Linux: torrenter-watch-symbolic)
    Watch,
}

const FILTER_THIN: &str = r##"<svg width="16" height="16" viewBox="0 0 16 16" xmlns="http://www.w3.org/2000/svg">
 <rect x="1" y="3.5" width="14" height="1" rx=".5" fill="#2e3436"/>
 <rect x="3.5" y="7.5" width="9" height="1" rx=".5" fill="#2e3436"/>
 <rect x="5.5" y="11.5" width="5" height="1" rx=".5" fill="#2e3436"/>
</svg>"##;

const SORT_THIN: &str = r##"<svg width="16" height="16" viewBox="0 0 16 16" xmlns="http://www.w3.org/2000/svg">
 <rect x="4.5" y="2" width="1" height="12" rx=".5" fill="#2e3436"/>
 <rect x="4.5" y="2" width="1" height="4.74" rx=".5" transform="rotate(45 5 2.5)" fill="#2e3436"/>
 <rect x="4.5" y="2" width="1" height="4.74" rx=".5" transform="rotate(-45 5 2.5)" fill="#2e3436"/>
 <rect x="10.5" y="2" width="1" height="12" rx=".5" fill="#2e3436"/>
 <rect x="10.5" y="9.26" width="1" height="4.74" rx=".5" transform="rotate(45 11 13.5)" fill="#2e3436"/>
 <rect x="10.5" y="9.26" width="1" height="4.74" rx=".5" transform="rotate(-45 11 13.5)" fill="#2e3436"/>
</svg>"##;

const SIDEBAR_THIN: &str = r##"<svg width="16" height="16" viewBox="0 0 16 16" xmlns="http://www.w3.org/2000/svg">
 <rect x="1.5" y="2.5" width="13" height="11" rx="2" fill="none" stroke="#2e3436"/>
 <rect x="6" y="2.5" width="1" height="11" fill="#2e3436"/>
 <rect x="3" y="5" width="1.75" height="1" rx=".5" fill="#2e3436"/>
 <rect x="3" y="7.5" width="1.75" height="1" rx=".5" fill="#2e3436"/>
</svg>"##;

const SIDEBAR_RIGHT_THIN: &str = r##"<svg width="16" height="16" viewBox="0 0 16 16" xmlns="http://www.w3.org/2000/svg">
 <rect x="1.5" y="2.5" width="13" height="11" rx="2" fill="none" stroke="#2e3436"/>
 <rect x="9" y="2.5" width="1" height="11" fill="#2e3436"/>
 <rect x="11.25" y="5" width="1.75" height="1" rx=".5" fill="#2e3436"/>
 <rect x="11.25" y="7.5" width="1.75" height="1" rx=".5" fill="#2e3436"/>
</svg>"##;

const WATCH_THIN: &str = r##"<svg width="16" height="16" viewBox="0 0 16 16" xmlns="http://www.w3.org/2000/svg">
 <rect x="1.5" y="2.5" width="13" height="11" rx="2" fill="none" stroke="#2e3436"/>
 <path d="M6.5 5.7v4.6l3.8-2.3z" fill="none" stroke="#2e3436" stroke-linejoin="round"/>
</svg>"##;

fn source(kind: Svg) -> &'static str {
    match kind {
        Svg::Turtle => include_str!("../../resources/icons/scalable/actions/torrenter-turtle-symbolic.svg"),
        Svg::SpeedLimit => include_str!("../../resources/icons/scalable/actions/torrenter-speed-limit-symbolic.svg"),
        Svg::App => include_str!("../../resources/icons/scalable/apps/io.github.m110s.Torrenter.svg"),
        Svg::Filter => FILTER_THIN,
        Svg::Sort => SORT_THIN,
        Svg::Sidebar => SIDEBAR_THIN,
        Svg::SidebarRight => SIDEBAR_RIGHT_THIN,
        Svg::Watch => WATCH_THIN,
    }
}

/// The icon in `color` (symbolic icons are drawn in #2e3436)
pub fn image(kind: Svg, color: Hsla) -> Arc<Image> {
    static CACHE: Mutex<Option<HashMap<(Svg, u32), Arc<Image>>>> = Mutex::new(None);
    let rgba = Rgba::from(color);
    let hex = ((rgba.r * 255.) as u32) << 16 | ((rgba.g * 255.) as u32) << 8 | (rgba.b * 255.) as u32;
    let key = (kind, if kind == Svg::App { 0 } else { hex });
    let mut cache = CACHE.lock().unwrap();
    cache
        .get_or_insert_with(HashMap::new)
        .entry(key)
        .or_insert_with(|| {
            let svg = if kind == Svg::App {
                source(kind).to_string()
            } else {
                source(kind).replace("#2e3436", &format!("#{:06x}", hex))
            };
            Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))
        })
        .clone()
}
