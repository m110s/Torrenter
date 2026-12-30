//! Play: otvaranje fajla torrenta u podrazumevanoj aplikaciji (Linux: ui/play.rs). Koji je fajl i
//! koliko je spremno računa `torrenter_core::play`.

use crate::rpc;
use gpui_kit::component::notification::Notification;
use gpui_kit::*;
use torrenter_core::content::Kind;
use torrenter_core::file_tree::file_name;
use torrenter_core::play::locate;
use torrenter_core::transmission::TorrentInfo;

/// Pusti film (ili prvu epizodu, prvu pesmu) torrenta
pub fn play_torrent(torrent: &TorrentInfo, window: &mut Window, cx: &mut App) {
    if let Some(playable) = &torrent.play {
        open(torrent.download_dir.clone().unwrap_or_default(), playable.path.clone(), window, cx);
    }
}

/// `path` = od foldera za preuzimanje
pub fn open(download_dir: String, path: String, window: &mut Window, cx: &mut App) {
    window
        .spawn(cx, async move |cx| {
            let result = rpc::run(async move {
                let file = locate(&torrenter_core::config::transmission_url(), &download_dir, &path).await?;
                let name = file_name(&path).to_string();
                // Otvaranje čeka da se aplikacija pokrene
                let opened = tokio::task::spawn_blocking(move || {
                    if Kind::opens(&name) {
                        crate::shell::open_file(&file, &name)
                    } else {
                        // Ovo može biti i program: samo se pokaže u folderu
                        crate::shell::show_in_explorer(&file);
                        Ok(())
                    }
                });
                opened.await.unwrap_or_else(|e| Err(e.to_string()))
            })
            .await;
            if let Some(Err(message)) = result {
                let _ = cx.update(|window, cx| crate::widgets::notify(Notification::error(message), true, window, cx));
            }
        })
        .detach();
}
