//! Properties › Files model without UI: the folder tree built once from the file paths,
//! wanted state and progress per FILE INDEX. Folder counts / sizes / progress and the
//! tri-state folder checkbox are computed from the model, never from widget text
//! (the old GTK code matched folders with `title.contains(path)`, which mixed up a
//! folder with its subfolders and siblings that share a prefix).
//!
//! Used by the Windows version; the GTK version has the same model inside
//! `widgets/files/file_tree.rs` (with widget updaters).

use crate::transmission::TorrentInfo;

pub struct FolderNode {
    pub name: String,
    /// Path relative to the torrent root
    pub path: String,
    pub folders: Vec<FolderNode>,
    /// Files directly in this folder (indices)
    pub files: Vec<usize>,
    /// All files in this folder and its subfolders (indices)
    pub all_files: Vec<usize>,
}

impl FolderNode {
    fn new(name: &str, path: &str) -> Self {
        Self { name: name.to_string(), path: path.to_string(), folders: Vec::new(), files: Vec::new(), all_files: Vec::new() }
    }

    fn insert(&mut self, components: &[&str], index: usize, prefix: &str) {
        self.all_files.push(index);
        if components.len() <= 1 {
            self.files.push(index);
            return;
        }
        let name = components[0];
        let path = if prefix.is_empty() { name.to_string() } else { format!("{}/{}", prefix, name) };
        let pos = match self.folders.iter().position(|f| f.name == name) {
            Some(pos) => pos,
            None => {
                self.folders.push(FolderNode::new(name, &path));
                self.folders.len() - 1
            }
        };
        self.folders[pos].insert(&components[1..], index, &path);
    }

    fn sort(&mut self, names: &[String]) {
        self.folders.sort_by_key(|f| f.name.to_lowercase());
        self.files.sort_by_key(|&i| file_name(&names[i]).to_lowercase());
        for f in &mut self.folders {
            f.sort(names);
        }
    }
}

pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Aggregate for a folder (or the whole torrent)
pub struct FolderStats {
    pub file_count: usize,
    pub wanted_count: usize,
    pub wanted_size: i64,
    pub wanted_completed: i64,
    /// All files, also the skipped ones
    pub size: i64,
    pub completed: i64,
}

impl FolderStats {
    /// How much of a skipped folder was downloaded before it was skipped
    pub fn downloaded(&self) -> f64 {
        if self.size > 0 { self.completed as f64 / self.size as f64 } else { 1.0 }
    }

    pub fn progress(&self) -> f64 {
        if self.wanted_size > 0 { self.wanted_completed as f64 / self.wanted_size as f64 } else { 1.0 }
    }
}

/// Folder checkbox state
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Check {
    All,
    Some,
    None,
}

pub struct FileTree {
    pub names: Vec<String>,
    pub lengths: Vec<i64>,
    pub completed: Vec<i64>,
    pub wanted: Vec<bool>,
    /// Wanted state was set from server data (after that only the user changes it)
    wanted_initialized: bool,
    pub root: FolderNode,
}

impl FileTree {
    pub fn from_torrent(torrent: &TorrentInfo) -> Self {
        let files = torrent.files.clone().unwrap_or_default();
        let names: Vec<String> = files
            .iter()
            .map(|f| f.get("name").and_then(|n| n.as_str()).unwrap_or("Unknown").to_string())
            .collect();
        let lengths: Vec<i64> = files.iter().map(|f| f.get("length").and_then(|l| l.as_i64()).unwrap_or(0)).collect();

        let mut root = FolderNode::new("", "");
        for (i, name) in names.iter().enumerate() {
            let components: Vec<&str> = name.split('/').filter(|c| !c.is_empty()).collect();
            if components.is_empty() {
                root.all_files.push(i);
                root.files.push(i);
            } else {
                root.insert(&components, i, "");
            }
        }
        root.sort(&names);

        let mut tree = Self {
            completed: vec![0; names.len()],
            wanted: vec![true; names.len()],
            wanted_initialized: false,
            names,
            lengths,
            root,
        };
        tree.apply_server_data(torrent);
        tree
    }

    pub fn file_count(&self) -> usize {
        self.names.len()
    }

    /// Progress always; wanted only the first time (after that the user controls it —
    /// a refresh must not "bring back" a checkbox before the RPC reached the daemon)
    pub fn apply_server_data(&mut self, torrent: &TorrentInfo) {
        let file_stats = torrent.file_stats.as_ref();
        let files = torrent.files.as_ref();
        for (i, c) in self.completed.iter_mut().enumerate() {
            let bytes = file_stats
                .and_then(|fs| fs.get(i))
                .and_then(|f| f.get("bytesCompleted"))
                .or_else(|| files.and_then(|f| f.get(i)).and_then(|f| f.get("bytesCompleted")))
                .and_then(|b| b.as_i64());
            if let Some(bytes) = bytes {
                *c = bytes;
            }
        }
        if !self.wanted_initialized {
            let mut any = false;
            for (i, w) in self.wanted.iter_mut().enumerate() {
                let value = file_stats
                    .and_then(|fs| fs.get(i))
                    .and_then(|f| f.get("wanted"))
                    .and_then(|w| w.as_bool())
                    .or_else(|| torrent.wanted.as_ref().and_then(|w| w.get(i)).map(|&v| v != 0));
                if let Some(value) = value {
                    *w = value;
                    any = true;
                }
            }
            if any {
                self.wanted_initialized = true;
            }
        }
    }

    /// The torrent's single top-level folder is shown unwrapped (its content is the root)
    pub fn display_root(&self) -> &FolderNode {
        if self.root.files.is_empty() && self.root.folders.len() == 1 { &self.root.folders[0] } else { &self.root }
    }

    /// Folder by path of names from `display_root()`
    pub fn folder(&self, path: &[String]) -> Option<&FolderNode> {
        let mut node = self.display_root();
        for name in path {
            node = node.folders.iter().find(|f| &f.name == name)?;
        }
        Some(node)
    }

    pub fn stats(&self, indices: &[usize]) -> FolderStats {
        let mut s = FolderStats { file_count: indices.len(), wanted_count: 0, wanted_size: 0, wanted_completed: 0, size: 0, completed: 0 };
        for &i in indices {
            s.size += self.lengths[i];
            s.completed += self.completed[i].min(self.lengths[i]);
            if self.wanted[i] {
                s.wanted_count += 1;
                s.wanted_size += self.lengths[i];
                s.wanted_completed += self.completed[i].min(self.lengths[i]);
            }
        }
        s
    }

    pub fn check(&self, indices: &[usize]) -> Check {
        let wanted = indices.iter().filter(|&&i| self.wanted[i]).count();
        if wanted == 0 {
            Check::None
        } else if wanted == indices.len() {
            Check::All
        } else {
            Check::Some
        }
    }

    pub fn file_progress(&self, i: usize) -> f64 {
        let len = self.lengths[i];
        if len > 0 { (self.completed[i] as f64 / len as f64).min(1.0) } else { 1.0 }
    }

    pub fn total_wanted(&self) -> usize {
        self.wanted.iter().filter(|&&w| w).count()
    }

    /// Set wanted for the given files; returns the indices that actually changed (for the RPC)
    pub fn set_wanted(&mut self, indices: &[usize], value: bool) -> Vec<usize> {
        self.wanted_initialized = true;
        let changed: Vec<usize> = indices.iter().copied().filter(|&i| self.wanted[i] != value).collect();
        for &i in &changed {
            self.wanted[i] = value;
        }
        changed
    }

    /// Single file checkbox: the LAST wanted file may not be skipped (Select None may)
    pub fn toggle_file(&mut self, i: usize) -> Option<(Vec<usize>, bool)> {
        let value = !self.wanted[i];
        if !value && self.total_wanted() <= 1 {
            return None;
        }
        Some((self.set_wanted(&[i], value), value))
    }

    /// Folder checkbox: fully wanted → skip all, otherwise want all
    pub fn toggle_folder(&mut self, indices: &[usize]) -> (Vec<usize>, bool) {
        let value = self.check(indices) != Check::All;
        (self.set_wanted(indices, value), value)
    }

    pub fn select_all(&mut self) -> Vec<usize> {
        let all: Vec<usize> = (0..self.file_count()).collect();
        self.set_wanted(&all, true)
    }

    pub fn select_none(&mut self) -> Vec<usize> {
        let all: Vec<usize> = (0..self.file_count()).collect();
        self.set_wanted(&all, false)
    }

    /// (to want, to skip); nothing when invert would skip every file
    pub fn invert(&mut self) -> Option<(Vec<usize>, Vec<usize>)> {
        let (to_want, to_skip): (Vec<usize>, Vec<usize>) = (0..self.file_count()).partition(|&i| !self.wanted[i]);
        if to_want.is_empty() {
            return None;
        }
        self.set_wanted(&to_want, true);
        self.set_wanted(&to_skip, false);
        Some((to_want, to_skip))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn torrent(paths: &[&str], wanted: &[i32]) -> TorrentInfo {
        let mut t: TorrentInfo = serde_json::from_value(serde_json::json!({
            "id": 1, "name": "t", "status": 0, "percentDone": 0.0, "rateDownload": 0, "rateUpload": 0,
            "totalSize": 0, "downloadedEver": 0, "uploadedEver": 0
        }))
        .unwrap();
        t.files = Some(paths.iter().map(|p| serde_json::json!({"name": p, "length": 100, "bytesCompleted": 50})).collect());
        t.wanted = Some(wanted.to_vec());
        t
    }

    #[test]
    fn prefix_folders_are_separate() {
        let t = torrent(&["A/Frank/1.mp3", "A/Frank - Remixes/2.mp3", "A/Frank - Remixes/3.mp3"], &[1, 1, 0]);
        let tree = FileTree::from_torrent(&t);
        // Single top-level folder "A" is unwrapped
        let root = tree.display_root();
        assert_eq!(root.name, "A");
        assert_eq!(root.folders.len(), 2);
        let remixes = tree.folder(&["Frank - Remixes".to_string()]).unwrap();
        assert_eq!(remixes.all_files.len(), 2);
        assert_eq!(tree.check(&remixes.all_files), Check::Some);
        assert_eq!(tree.stats(&remixes.all_files).wanted_size, 100);
    }

    #[test]
    fn last_wanted_file_stays() {
        let t = torrent(&["a", "b"], &[1, 0]);
        let mut tree = FileTree::from_torrent(&t);
        assert!(tree.toggle_file(0).is_none());
        assert_eq!(tree.toggle_file(1), Some((vec![1], true)));
        // Server data no longer overrides the user's choice
        tree.apply_server_data(&t);
        assert!(tree.wanted[1]);
        assert_eq!(tree.select_none(), vec![0, 1]);
        assert!(tree.invert().is_some());
        assert_eq!(tree.total_wanted(), 2);
    }
}
