// Čišćenje "siročadi" u config folderu transmission-daemon-a.
//
// Daemon pri startu učitava SVE `torrents/*.torrent` fajlove, a pri brisanju briše samo
// `torrents/<hash>.torrent` i `resume/<hash>.resume`. Ako postoji .torrent fajl čije ime
// NIJE njegov info-hash (npr. magnet koji je posle metadata završio pod drugim imenom),
// on preživi brisanje i torrent se vrati pri sledećem pokretanju daemona.
// Zato posle brisanja tražimo sve .torrent fajlove sa istim info-hash-om i brišemo ih.

use std::path::Path;

/// Kraj bencode vrednosti koja počinje na `i` (bez dekodiranja sadržaja).
fn skip_value(b: &[u8], i: usize) -> Option<usize> {
    match *b.get(i)? {
        b'i' => Some(i + b[i..].iter().position(|&c| c == b'e')? + 1),
        b'l' | b'd' => {
            let mut j = i + 1;
            while *b.get(j)? != b'e' {
                j = skip_value(b, j)?;
            }
            Some(j + 1)
        }
        b'0'..=b'9' => {
            let colon = i + b[i..].iter().position(|&c| c == b':')?;
            let len: usize = std::str::from_utf8(&b[i..colon]).ok()?.parse().ok()?;
            let end = colon.checked_add(1)?.checked_add(len)?;
            (end <= b.len()).then_some(end)
        }
        _ => None,
    }
}

/// Sirovi bajtovi string vrednosti koja počinje na `i` i pozicija posle nje.
fn read_bytes(b: &[u8], i: usize) -> Option<(&[u8], usize)> {
    let end = skip_value(b, i)?;
    let colon = i + b[i..end].iter().position(|&c| c == b':')?;
    Some((&b[colon + 1..end], end))
}

/// v1 info-hash (SHA1 sirovog `info` rečnika) kao hex string malim slovima.
pub fn info_hash(torrent: &[u8]) -> Option<String> {
    if torrent.first() != Some(&b'd') {
        return None;
    }
    let mut i = 1;
    while *torrent.get(i)? != b'e' {
        let (key, value_start) = read_bytes(torrent, i)?;
        let value_end = skip_value(torrent, value_start)?;
        if key == b"info" {
            return gtk::glib::compute_checksum_for_data(
                gtk::glib::ChecksumType::Sha1,
                &torrent[value_start..value_end],
            )
            .map(|s| s.to_lowercase());
        }
        i = value_end;
    }
    None
}

/// Obriši sve `.torrent` fajlove (i njihove `.resume` fajlove) u `config_dir` čiji je
/// info-hash `hash`, a ime im se ne poklapa sa hash-om (taj par briše sam daemon).
/// Vraća broj obrisanih .torrent fajlova. Blokirajuće (fs I/O).
pub fn remove_stray_torrent_files(config_dir: &Path, hash: &str) -> usize {
    let hash = hash.to_lowercase();
    let Ok(entries) = std::fs::read_dir(config_dir.join("torrents")) else {
        return 0;
    };

    let mut removed = 0;
    for path in entries.filter_map(|e| e.ok()).map(|e| e.path()) {
        if path.extension().and_then(|e| e.to_str()) != Some("torrent") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if stem.eq_ignore_ascii_case(&hash) {
            continue;
        }
        let Ok(data) = std::fs::read(&path) else {
            continue;
        };
        if info_hash(&data).as_deref() != Some(hash.as_str()) {
            continue;
        }

        match std::fs::remove_file(&path) {
            Ok(()) => {
                removed += 1;
                println!("🧹 Removed stray torrent file {} (info hash {})", path.display(), hash);
                // Resume fajl siročeta (pod istim pogrešnim imenom) više niko ne koristi
                let resume = config_dir.join("resume").join(format!("{}.resume", stem));
                if resume.exists() {
                    let _ = std::fs::remove_file(&resume);
                }
            }
            Err(e) => eprintln!("⚠️ Could not remove stray torrent file {}: {}", path.display(), e),
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_hash_of_minimal_torrent() {
        // Hešira se tačno sirov `info` rečnik, bez ostatka fajla
        let t = b"d8:announce3:url4:infod4:name1:ae3:zzzi1ee";
        let expected = gtk::glib::compute_checksum_for_data(gtk::glib::ChecksumType::Sha1, b"d4:name1:ae")
            .unwrap()
            .to_string();
        assert_eq!(info_hash(t).as_deref(), Some(expected.as_str()));
        assert_eq!(info_hash(b"garbage"), None);
        assert_eq!(info_hash(b"d4:infod4:name"), None);
    }
}
