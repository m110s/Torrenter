# gpui_renderer_d3d11

`gpui_renderer_d3d11` 0.3.0 from crates.io (Apache-2.0), with one word changed in
`src/directx_renderer.rs`: `CreateTargetForHwnd(hwnd, true)`.

GPUI draws under the child windows of its window. A torrent site is such a child window
(WebView2), so menus, dialogs and tooltips would be hidden behind the page. With `true` GPUI
draws above it, and the page shows where GPUI paints nothing.

Remove this copy when GPUI can hold native views on Windows, as it already does on macOS.
When `gpui-kit` is updated, copy the crate again and repeat the change.
