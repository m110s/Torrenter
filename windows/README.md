# Torrenter for Windows

The same app as the GTK/libadwaita version, with a [GPUI Kit](https://gpui-kit.com) UI.
All logic that is not UI comes from `../crates/torrenter-core`, which the Linux version
also uses: the Transmission RPC client, settings, starting and stopping the daemon, the
periodic refresh, list sections, sorting and filtering, Download Later.

## Install

Releases (with the Linux Flatpak) are on the
[Releases](https://github.com/m110s/Torrenter/releases) page. GitHub Actions also builds the
app on every push (Actions › Windows build › Artifacts):

- `Torrenter-<version>-<commit>-setup` — installer. It installs for the current user
  without administrator rights (or for all users), adds a Start menu entry, an
  uninstaller and (optional) opens magnet links and `.torrent` files with Torrenter.
- `Torrenter-<version>-<commit>-portable` — the same files as a folder; run
  `torrenter.exe` from it.

Both include the Transmission daemon (`transmission-daemon.exe` from the official
Transmission installer, with the libraries it needs) in `bin\`, with the licenses in
`licenses\`. Nothing else needs to be installed (torrent sites use
Microsoft Edge WebView2, a part of Windows 11; without it they open in the browser).

The app starts its own daemon with its own folder (`%LOCALAPPDATA%\torrenter\transmission`:
torrents, resume data, daemon settings) on port 9092, so it does not share torrents with
an installed Transmission (port 9091). The daemon closes when the app closes. Settings are
kept in `%APPDATA%\torrenter` and stay after uninstalling.

## Build

Requirements: Rust (MSVC toolchain) and Visual Studio Build Tools with the C++ workload
and the Windows SDK. The app looks for the daemon in `bin\` next to `torrenter.exe`, then
next to it, then in `Program Files\Transmission` and `PATH`.

```powershell
cd windows
cargo run                 # debug, with a console for the log
cargo build --release     # target\release\torrenter.exe, no console
```

The installer: put `torrenter.exe`, `bin\` and `licenses\` in one folder and run
[Inno Setup 6](https://jrsoftware.org/isinfo.php)
(`iscc /DAppVersion=1.0.5 /DStageDir=<folder> windows\installer\torrenter.iss`),
or see `.github/workflows/windows.yml`. The exe is linked with the static C runtime
(`.cargo/config.toml`) and carries the icon and version info (`build.rs`).

This folder is its own Cargo workspace with its own `Cargo.lock`, so the GPUI stack stays
out of the Linux and Flatpak build. It also builds and runs on Linux (for development;
the icons need the Segoe Fluent Icons font).

Pass a magnet link or a `.torrent` file on the command line (`torrenter.exe file.torrent`)
to open the Add Torrent dialog with it.

For testing: `TT_THEME=dark|light` overrides the theme.

## Status

- [x] Sidebar: session speed and totals, the selected torrent (size, progress, transfer,
      speed limits, timeline)
- [x] Torrent list by sections (Downloading, Waiting, Queued, Stopped, Seeding), progress,
      seeders / leechers, speed limit indicator, Start / Stop, Remove; right-click menu
      (Download Later, Open Folder, Show Piece Map, Copy Magnet Link, Update Tracker, priority,
      Properties, Remove)
- [x] Search (Ctrl+F), filter (several statuses at once), sort (saved)
- [x] Keyboard: ↑ / ↓, Enter, Space, Shift+Space, Shift+F10, Delete, Shift+Delete, Ctrl+O, Ctrl+U, Ctrl+M, Ctrl+,, Ctrl+?, Ctrl+Q
- [x] Status bar: which speed limits are in force (No limit, Limited, Turtle), speeds, connection
- [x] Add Torrent (link, magnet, `.torrent` file — Browse or drag and drop), Remove Torrent, Keyboard Shortcuts, About
- [x] Two sidebar layouts switched in Settings or from the title bar (the button can be hidden): Classic, and Tabs with the properties of the
      selected torrent in the sidebar
- [x] Speed menu: No limit, Limited or Turtle, and their limits; a right click on the button goes to the next one; the turtle is never faster than Limited
- [x] Properties (Info, Peers, Trackers, Files with folders, Limits, Health): double click, Enter,
      right-click menu, or the speed limit icon (opens Limits); Ctrl+PageUp / PageDown
- [x] Files: Play and "Download in order" (`play.rs`), what the torrent is made of
      (`content_card.rs`), Select All / None / Invert in the menu of the list, a double click opens
      a finished file
- [x] Own daemon (start, Reconnect, close on exit); installer with the daemon (GitHub Actions)
- [x] Settings as a page of the window (`settings.rs`, building blocks in `settings_ui.rs`), with search: theme, single click, daemon address and
      connection test, DHT / PEX, download folder, speed limits, alternative limits, queue,
      encryption, port, peer limits
- [x] Torrent sites next to the list (`site_panel/`, WebView2): tabs, pinned tabs, the shield; the globe
      in the title bar or Ctrl+B. `vendor/` holds the GPUI renderer with one changed word, so that
      menus and dialogs are drawn above the page (see `vendor/README.md`)
- [x] Piece map (Ctrl+M, title bar button, "Show Piece Map" in the torrent menu)
- [x] Clipboard banner for magnet links (not for torrents already in the list)
- [x] Single instance: a magnet link or `.torrent` file opened while the app runs goes to the
      running window (named pipe)
- [x] "Download Completed" Windows notification (not for torrents that were already done at
      start); clicking it shows the window
- [x] Tray icon: Settings › Keep running in the tray — closing the window hides it; tray
      menu Show, Resume All, Pause All, Alternative Speed Limits, Quit
