<p align="center">
  <img src="resources/icons/scalable/apps/io.github.m110s.Torrenter.svg" width="128" alt="Torrenter icon">
</p>

<h1 align="center">Torrenter</h1>

<p align="center">A BitTorrent client for the GNOME desktop and Windows — written in Rust, with GTK4 and libadwaita on Linux and GPUI on Windows, powered by Transmission.</p>

Torrenter starts and manages its own Transmission daemon (or connects to one that is already running)
and shows your torrents grouped by what they are doing: downloading, waiting and seeding.

![Torrents downloading, waiting and seeding, with the sidebar of the selected torrent](data/screenshots/classic.png)

## Features

- **Torrent list** grouped into *Downloading*, *Waiting* and *Seeding* (sections can be collapsed),
  with search, filters and sorting; progress, speeds, peers and ETA at a glance; a small label marks
  errors, verifying, fetching metadata and stalled torrents.
- **Choose files before downloading** — see what is in a new torrent, pick its files in a folder tree and choose the folder. Works for magnet links too: Torrenter gets the file list from peers first, usually in about a second.
- **Play while it downloads** — with *Download in order* the beginning of a film or an album comes first; Play opens it in your player as soon as enough of it is there. For one torrent or for all new ones. Everything already downloaded has Play in the list too.
- **What is inside** — video, audio, subtitles… of a torrent in one bar, with the size and progress of each.
- **Two sidebar layouts**, switched live in the settings or with a button in the header, which can be hidden: **Classic** — session speeds and totals and a summary
  of the selected torrent, with its properties in a dialog; **Tabs** — the properties of the selected torrent always at hand
  in the sidebar (Info, Peers with trackers, Files, Limits), next to the list, with the session below them.
  In a narrow window the sidebar slides over the list from a button in the header.
- **Overview above the list** — download and upload with a chart of the last minute, when everything will be done, and today's transfer with the last seven days.
- **Why is it slow** — the selected torrent says in one line what holds it back (no peers, the queue, a speed limit, silent trackers…), with a button that helps.
- **What to fix** — a warning in the header when something needs you: torrents with errors, a full disk, trackers that no longer answer (remove them all at once), a closed port.
- **Piece map** of the selected torrent.
- **Properties** — information, peers (with countries), trackers, files (select, skip, priorities),
  speed limits and torrent health.
- **Speed limits** — global, per torrent (marked in the list with a gauge icon) and a second set
  for a while (*Turtle*). The status bar says which one is in force; a click changes them, a right click goes to the next one. The turtle is never faster than *Limited*.
- **Seeding goal** — stop at a share ratio, for all torrents or for one.
- **Download Later** — a torrent steps aside and starts by itself when another download finishes.
- **Magnet links** from the clipboard, `.torrent` files and magnet links opened from other apps.
- **Tray icon** (optional) — closing the window keeps the torrents running; needs a system tray
  (on GNOME, the AppIndicator extension).
- Notifications when a download finishes.

## Screenshots

### Linux

<table>
  <tr>
    <td width="50%"><img src="data/screenshots/classic.png" alt="Classic layout"><br><sub><b>Classic layout</b> — totals and a summary of the selected torrent in the sidebar.</sub></td>
    <td width="50%"><img src="data/screenshots/tabs-info.png" alt="Tabs layout"><br><sub><b>Tabs layout</b> — the properties of the selected torrent always at hand.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="data/screenshots/tabs-peers.png" alt="Peers"><br><sub><b>Peers</b> — countries, clients and speeds, and the trackers below.</sub></td>
    <td width="50%"><img src="data/screenshots/tabs-files.png" alt="Files"><br><sub><b>Files</b> — play a film while it downloads, what is inside, and a folder tree to pick from.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="data/screenshots/tabs-limits.png" alt="Limits"><br><sub><b>Limits</b> — speed limits and the seeding goal of one torrent.</sub></td>
    <td width="50%"><img src="data/screenshots/speed-menu.png" alt="Speed menu"><br><sub><b>Speed menu</b> — No limit, Limited or Turtle, from the status bar.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="data/screenshots/piece-map.png" alt="Piece map"><br><sub><b>Piece map</b> — what is already here and what is missing.</sub></td>
    <td width="50%"><img src="data/screenshots/what-to-fix.png" alt="What to fix"><br><sub><b>What to fix</b> — problems that need you, each with a button that helps.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="data/screenshots/choose-files.png" alt="Choose files"><br><sub><b>Choose files</b> — before the download starts, for magnet links too.</sub></td>
    <td width="50%"><img src="data/screenshots/properties.png" alt="Properties"><br><sub><b>Properties</b> — in the Classic layout they open in a dialog; here, Health.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="data/screenshots/narrow.png" alt="Narrow window"><br><sub><b>Narrow window</b> — the sidebar is hidden and the list has all the room.</sub></td>
    <td width="50%"><img src="data/screenshots/narrow-sidebar.png" alt="Sidebar over the list"><br><sub><b>Sidebar over the list</b> — opened with the first button in the header.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="data/screenshots/classic-dark.png" alt="Dark style"><br><sub><b>Dark style</b> — Classic.</sub></td>
    <td width="50%"><img src="data/screenshots/context-menu.png" alt="Dark style"><br><sub><b>Dark style</b> — Tabs, with the menu of a torrent.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="data/screenshots/preferences.png" alt="Preferences"><br><sub><b>Preferences</b> — style and sidebar layout chosen from pictures.</sub></td>
    <td width="50%"><img src="data/screenshots/tabs-dark.png" alt="Dark style"><br><sub><b>Dark style</b> — Tabs.</sub></td>
  </tr>
</table>

### Windows

<table>
  <tr>
    <td width="50%"><img src="data/screenshots/windows/classic.png" alt="Classic layout"><br><sub><b>Classic layout</b> — the same program with the look of Windows 11.</sub></td>
    <td width="50%"><img src="data/screenshots/windows/tabs-peers.png" alt="Tabs layout"><br><sub><b>Tabs layout</b> — peers and trackers of the selected torrent.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="data/screenshots/windows/tabs-info.png" alt="Info"><br><sub><b>Info</b> — what the torrent is doing.</sub></td>
    <td width="50%"><img src="data/screenshots/windows/tabs-files.png" alt="Files"><br><sub><b>Files</b> — play a film while it downloads, what is inside, and a folder tree to pick from.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="data/screenshots/windows/piece-map.png" alt="Piece map"><br><sub><b>Piece map</b> — what is already here and what is missing.</sub></td>
    <td width="50%"><img src="data/screenshots/windows/what-to-fix.png" alt="What to fix"><br><sub><b>What to fix</b> — problems that need you, each with a button that helps.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="data/screenshots/windows/choose-files.png" alt="Choose files"><br><sub><b>Choose files</b> — before the download starts.</sub></td>
    <td width="50%"><img src="data/screenshots/windows/speed-menu.png" alt="Speed menu"><br><sub><b>Speed menu</b> — No limit, Limited or Turtle.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="data/screenshots/windows/narrow.png" alt="Narrow window"><br><sub><b>Narrow window</b> — the sidebar is hidden and the list has all the room.</sub></td>
    <td width="50%"><img src="data/screenshots/windows/narrow-sidebar.png" alt="Sidebar over the list"><br><sub><b>Sidebar over the list</b> — opened with the first button in the header.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="data/screenshots/windows/classic-dark.png" alt="Dark style"><br><sub><b>Dark style</b> — Classic.</sub></td>
    <td width="50%"><img src="data/screenshots/windows/context-menu.png" alt="Dark style"><br><sub><b>Dark style</b> — Tabs, with the menu of a torrent.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="data/screenshots/windows/properties.png" alt="Properties"><br><sub><b>Properties</b> — in the Classic layout they open in a dialog.</sub></td>
    <td width="50%"><img src="data/screenshots/windows/preferences.png" alt="Settings"><br><sub><b>Settings</b> — a page of the window, like the Settings of Windows 11.</sub></td>
  </tr>
</table>

The torrents in the screenshots are Blender Foundation open movies (CC BY 3.0) and Linux installation images.

## Install (Flatpak)

The easiest way: a Flatpak bundle from the [Releases](https://github.com/m110s/Torrenter/releases) page.
It includes its own Transmission daemon; the GNOME 51 runtime comes from [Flathub](https://flathub.org).
The Flatpak is a separate installation with its own torrents and settings.

1. Flatpak with the Flathub repository — already there on most distributions; if not, see
   [flathub.org/setup](https://flathub.org/setup) or add Flathub with:
   `flatpak remote-add --if-not-exists --user flathub https://dl.flathub.org/repo/flathub.flatpakrepo`
2. Download `torrenter.flatpak` from the [latest release](https://github.com/m110s/Torrenter/releases/latest).
3. Install it (the GNOME runtime is downloaded from Flathub the first time, a few hundred MB):
   `flatpak install --user torrenter.flatpak`
4. Start *Torrenter* from the app menu, or with `flatpak run io.github.m110s.Torrenter`.

A newer version is installed the same way, over the old one. Remove: `flatpak uninstall --user io.github.m110s.Torrenter`

## Install (Windows)

Download `Torrenter-<version>-setup.exe` (installer: Start menu, uninstall in Settings › Apps) or
`Torrenter-<version>-portable.zip` (unzip and start `torrenter.exe`) from the
[latest release](https://github.com/m110s/Torrenter/releases/latest). Both include their own
Transmission daemon; see [windows/README.md](windows/README.md).

## Building from source

Requirements: GTK 4.18+, libadwaita 1.8+, Rust and `transmission-daemon` (Transmission 4).

On Arch Linux:

```
sudo pacman -S --needed rust gtk4 libadwaita transmission-cli
```

Run without installing: `cargo run --release` · tests: `cargo test`

Install system-wide into `/usr/local`: `./install.sh` (asks for sudo itself) · for the current user into `~/.local`: `./install.sh --user` · remove: the same command with `--uninstall`

## Status

A personal project, **vibe-coded with [Claude](https://claude.ai)**.

Developed and tested on Arch Linux. It works for the author's everyday use; expect rough edges elsewhere.

## Acknowledgements

Some ideas for the interface and behavior come from [Fragments](https://apps.gnome.org/Fragments/)
by Felix Häcker, a BitTorrent client for GNOME, and from
[BoltTorrent](https://github.com/Piwqust/BoltTorrent) by Piwqust (choosing the files of a magnet link,
the speed menu, *Why is it slow*, the overview tiles and *What to fix*).

Country flags of peers: [IP Geolocation by DB-IP](https://db-ip.com) (DB-IP Lite,
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)). The table is built into the program;
addresses of peers are not sent anywhere.

## License

GPL-3.0-or-later — see [LICENSE](LICENSE).
