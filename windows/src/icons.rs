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
}

fn source(kind: Svg) -> &'static str {
    match kind {
        Svg::Turtle => include_str!("../../resources/icons/scalable/actions/torrenter-turtle-symbolic.svg"),
        Svg::SpeedLimit => include_str!("../../resources/icons/scalable/actions/torrenter-speed-limit-symbolic.svg"),
        Svg::App => include_str!("../../resources/icons/scalable/apps/io.github.m110s.Torrenter.svg"),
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
