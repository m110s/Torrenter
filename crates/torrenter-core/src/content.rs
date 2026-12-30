//! What a torrent is made of: the size and progress of its video, audio, subtitles…
//! Files tab, card "Content". Skipped files are left out.

use crate::wanted::percent;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Video,
    Audio,
    Pictures,
    Subtitles,
    Documents,
    Archives,
    DiskImages,
    Other,
}

const KINDS: usize = 8;
/// More kinds than this are added up as "Other"
const SHOWN: usize = 4;
/// The smallest part of the bar, so that subtitles next to a film are still visible
const MIN_WIDTH: f32 = 0.02;

impl Kind {
    pub fn of(name: &str) -> Self {
        let ext = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
        match ext.as_str() {
            "mkv" | "mp4" | "avi" | "mov" | "webm" | "m4v" | "wmv" | "mpg" | "mpeg" | "ts" | "m2ts" | "vob" | "flv" | "ogv" => Self::Video,
            "mp3" | "flac" | "wav" | "ogg" | "m4a" | "m4b" | "opus" | "aac" | "ape" | "wv" | "wma" | "alac" | "aiff" | "dsf" | "mka" => {
                Self::Audio
            }
            "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "avif" | "heic" => Self::Pictures,
            "srt" | "ass" | "ssa" | "sub" | "idx" | "vtt" | "sup" => Self::Subtitles,
            "pdf" | "epub" | "mobi" | "azw3" | "djvu" | "cbz" | "cbr" | "doc" | "docx" | "odt" | "txt" | "md" => Self::Documents,
            "zip" | "rar" | "7z" | "tar" | "gz" | "xz" | "zst" | "bz2" => Self::Archives,
            "iso" | "img" | "dmg" => Self::DiskImages,
            _ => Self::Other,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::Pictures => "Pictures",
            Self::Subtitles => "Subtitles",
            Self::Documents => "Documents",
            Self::Archives => "Archives",
            Self::DiskImages => "Disk image",
            Self::Other => "Other",
        }
    }

    /// A double click opens such a file; the rest may be a program, so only its folder is shown
    pub fn opens(name: &str) -> bool {
        let text = [".nfo", ".log", ".cue"].iter().any(|end| name.to_lowercase().ends_with(end));
        text || Self::of(name) != Self::Other
    }

    /// Colour (0xRRGGBB) when it is not the largest kind; that one has the accent colour
    fn color(self) -> u32 {
        match self {
            Self::Video => 0x3584e4,
            Self::Audio => 0x9141ac,
            Self::Pictures => 0x2ec27e,
            Self::Subtitles => 0xe5a50a,
            Self::Documents => 0xc64600,
            Self::Archives => 0x986a44,
            Self::DiskImages => 0x3a944a,
            Self::Other => 0x8d8d8d,
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Part {
    pub kind: Kind,
    pub size: i64,
    pub done: i64,
    /// `None` = the accent colour
    pub color: Option<u32>,
    /// Part of the bar, 0–1
    pub width: f32,
}

impl Part {
    pub fn progress(&self) -> f32 {
        if self.size > 0 { (self.done as f64 / self.size as f64).clamp(0.0, 1.0) as f32 } else { 1.0 }
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Content {
    /// The largest first
    pub parts: Vec<Part>,
    pub size: i64,
    pub done: i64,
    pub wanted: usize,
    pub files: usize,
}

impl Content {
    /// All four slices have one item per file. With nothing selected it shows the whole torrent.
    pub fn new(names: &[String], lengths: &[i64], completed: &[i64], wanted: &[bool]) -> Self {
        let mut sums = [(0i64, 0i64); KINDS];
        let mut content = Self { files: names.len(), ..Self::default() };
        content.wanted = wanted.iter().filter(|w| **w).count();
        for (i, name) in names.iter().enumerate() {
            if !wanted[i] && content.wanted > 0 {
                continue;
            }
            let sum = &mut sums[Kind::of(name) as usize];
            sum.0 += lengths[i];
            sum.1 += completed[i].min(lengths[i]);
            content.size += lengths[i];
            content.done += completed[i].min(lengths[i]);
        }

        const ALL: [Kind; KINDS] = [
            Kind::Video,
            Kind::Audio,
            Kind::Pictures,
            Kind::Subtitles,
            Kind::Documents,
            Kind::Archives,
            Kind::DiskImages,
            Kind::Other,
        ];
        let mut parts: Vec<(Kind, i64, i64)> =
            ALL.into_iter().map(|k| (k, sums[k as usize].0, sums[k as usize].1)).filter(|p| p.1 > 0).collect();
        parts.sort_by_key(|p| std::cmp::Reverse(p.1));
        if parts.len() > SHOWN {
            // The smallest ones, and "Other" wherever it is
            let (mut size, mut done, mut kept) = (0, 0, Vec::new());
            for part in parts {
                if part.0 == Kind::Other || kept.len() == SHOWN - 1 {
                    size += part.1;
                    done += part.2;
                } else {
                    kept.push(part);
                }
            }
            kept.push((Kind::Other, size, done));
            parts = kept;
        }

        let widths: Vec<f32> = parts.iter().map(|p| (p.1 as f64 / content.size as f64) as f32).map(|w| w.max(MIN_WIDTH)).collect();
        let total: f32 = widths.iter().sum();
        content.parts = parts
            .into_iter()
            .zip(widths)
            .enumerate()
            .map(|(i, ((kind, size, done), width))| Part { kind, size, done, color: (i > 0).then(|| kind.color()), width: width / total })
            .collect();
        content
    }

    fn progress(&self) -> f64 {
        if self.size > 0 { self.done as f64 / self.size as f64 } else { 1.0 }
    }

    /// "31.1% of 3.9 GB"
    pub fn title(&self) -> String {
        if self.wanted == 0 {
            return "Nothing selected".to_string();
        }
        format!("{} of {}", percent(self.progress()), crate::format_size(self.size))
    }

    /// "3 files", "2 of 3 files ✴️"
    pub fn files_text(&self) -> String {
        let word = if self.files == 1 { "file" } else { "files" };
        if self.partial() { format!("{} of {} {word} ✴️", self.wanted, self.files) } else { format!("{} {word}", self.files) }
    }

    /// Some files are skipped (✴️)
    pub fn partial(&self) -> bool {
        self.wanted < self.files
    }

    /// Legend under the bar: "Video", "3.6 GB • 31.1%"; the percentage only while something is missing
    pub fn legend(&self, part: &Part) -> (&'static str, String) {
        let size = crate::format_size(part.size);
        let text = if self.done >= self.size { size } else { format!("{size} • {}", percent(part.progress() as f64)) };
        (part.kind.label(), text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn content(files: &[(&str, i64, i64, bool)]) -> Content {
        let names: Vec<String> = files.iter().map(|f| f.0.to_string()).collect();
        let lengths: Vec<i64> = files.iter().map(|f| f.1).collect();
        let completed: Vec<i64> = files.iter().map(|f| f.2).collect();
        let wanted: Vec<bool> = files.iter().map(|f| f.3).collect();
        Content::new(&names, &lengths, &completed, &wanted)
    }

    #[test]
    fn kinds_are_added_up_without_skipped_files() {
        let c = content(&[
            ("Film/film.MKV", 900, 450, true),
            ("Film/extra.mkv", 500, 500, false),
            ("Film/film.srt", 100, 100, true),
        ]);
        assert_eq!(c.parts.iter().map(|p| (p.kind, p.size, p.done)).collect::<Vec<_>>(), vec![(Kind::Video, 900, 450), (Kind::Subtitles, 100, 100)]);
        assert_eq!(c.files_text(), "2 of 3 files ✴️");
        assert!(c.title().starts_with("55.0% of"));
        assert_eq!(c.parts[0].color, None);
        assert_eq!(c.legend(&c.parts[1]).0, "Subtitles");
        assert!(c.legend(&c.parts[1]).1.ends_with("100%"));
    }

    #[test]
    fn small_parts_stay_visible_and_many_kinds_become_other() {
        let c = content(&[
            ("a.mkv", 1_000_000, 0, true),
            ("a.nfo", 900, 0, true),
            ("a.flac", 800, 0, true),
            ("a.jpg", 700, 0, true),
            ("a.srt", 10, 0, true),
            ("a.pdf", 5, 0, true),
        ]);
        let kinds: Vec<Kind> = c.parts.iter().map(|p| p.kind).collect();
        assert_eq!(kinds, vec![Kind::Video, Kind::Audio, Kind::Pictures, Kind::Other]);
        assert_eq!(c.parts[3].size, 915);
        assert!(c.parts.iter().all(|p| p.width > 0.015));
        assert!((c.parts.iter().map(|p| p.width).sum::<f32>() - 1.0).abs() < 0.001);
    }

    #[test]
    fn nothing_selected_and_no_files() {
        let c = content(&[("a.mkv", 10, 10, false)]);
        assert_eq!((c.title().as_str(), c.files_text().as_str(), c.parts.len()), ("Nothing selected", "0 of 1 file ✴️", 1));
        assert!(content(&[]).parts.is_empty());
    }
}
