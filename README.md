<p align="center">
  <img src="resources/icons/scalable/apps/io.github.m110s.Torrenter.svg" width="128" alt="Torrenter icon">
</p>

<h1 align="center">Torrenter</h1>

<p align="center">A BitTorrent client for the GNOME desktop — Rust, GTK4 and libadwaita, powered by Transmission.</p>

Torrenter starts and manages its own Transmission daemon (or connects to one that is already running)
and shows your torrents grouped by what they are doing: downloading, waiting and seeding.

![Torrents downloading, waiting and seeding, with the sidebar of the selected torrent](data/screenshots/main.png)

## Features

- **Torrent list** grouped into *Downloading*, *Waiting* and *Seeding* (sections can be collapsed),
  with search, filters and sorting; progress, speeds, peers and ETA at a glance; a small label marks
  errors, verifying, fetching metadata and stalled torrents.
- **Choose files before downloading** — see what is in a new torrent, pick its files in a folder tree and choose the folder. Works for magnet links too: Torrenter gets the file list from peers first, usually in about a second.
- **Two sidebar layouts**, switched live with a button in the header: **Classic** — session speeds and totals and a summary
  of the selected torrent, with its properties in a dialog; **Tabs** — the properties of the selected torrent always at hand
  in the sidebar (Info, Peers with trackers, Files, Limits), next to the list, with the session below them.
  In a narrow window the sidebar slides over the list from a button in the header.
- **Overview above the list** — download and upload with a chart of the last minute, when everything will be done, and today's transfer with the last seven days.
- **Why is it slow** — the selected torrent says in one line what holds it back (no peers, the queue, a speed limit, silent trackers…), with a button that helps.
- **What to fix** — a warning in the header when something needs you: torrents with errors, a full disk, trackers that no longer answer (remove them all at once), a closed port.
- **Piece map** of the selected torrent.
- **Properties** — information, peers (with countries), trackers, files (select, skip, priorities),
  speed limits and torrent health.
- **Speed limits** — global, per torrent (marked in the list with a gauge icon) and alternative
  limits (*turtle mode*), all set from the status bar.
- **Seeding goal** — stop at a share ratio, for all torrents or for one.
- **Download Later** — a torrent steps aside and starts by itself when another download finishes.
- **Magnet links** from the clipboard, `.torrent` files and magnet links opened from other apps.
- **Tray icon** (optional) — closing the window keeps the torrents running; needs a system tray
  (on GNOME, the AppIndicator extension).
- Notifications when a download finishes.

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="data/screenshots/piece-map.png" alt="Piece map"><br><sub><b>Piece map</b> — transfer details and the pieces of the selected torrent.</sub></td>
    <td width="50%"><img src="data/screenshots/properties.png" alt="Properties"><br><sub><b>Properties</b> — information, peers, trackers, files, limits and health.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="data/screenshots/preferences.png" alt="Preferences"><br><sub><b>Preferences</b> — speed limits and the alternative (turtle) limits.</sub></td>
    <td width="50%"><img src="data/screenshots/main-dark.png" alt="Dark style"><br><sub><b>Dark style</b>.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="data/screenshots/tabs.png" alt="Tabs layout"><br><sub><b>Tabs layout</b> — properties of the selected torrent in the sidebar.</sub></td>
    <td></td>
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
