//! The explorer's rows from a thread's file listing: the tree with its open folders, folders
//! first then by name as Zed's project panel sorts, but those whose names start with a dot after
//! the others, and a search's flat list, ranked as the @ menu ranks files
//! ([`search_folding::rank_files`]).

use agentz_protocol::FileEntry;
use collections::{HashMap, HashSet};
use search_folding::rank_files;

use super::Row;

/// How many files a search lists: enough to scroll, few enough to rank as it's typed.
const MAX_RESULTS: usize = 200;

#[derive(Default)]
pub(crate) struct FileTree {
    /// Each folder's entries in the order shown, the top folder's under "".
    children: HashMap<String, Vec<(String, bool)>>,
    /// In the order of their paths.
    files: Vec<String>,
}

impl FileTree {
    pub(crate) fn new(entries: &[FileEntry]) -> Self {
        let mut folders: HashSet<String> = HashSet::default();
        let mut files = Vec::new();
        for entry in entries {
            if entry.is_dir {
                folders.insert(entry.path.trim_end_matches('/').to_string());
            } else {
                files.push(entry.path.clone());
            }
            // A listing may name a file without its folders: they're there all the same. One
            // known already has those around it too.
            let mut path = entry.path.trim_end_matches('/');
            while let Some((folder, _)) = path.rsplit_once('/')
                && !folders.contains(folder)
            {
                folders.insert(folder.to_string());
                path = folder;
            }
        }
        // By path, which the stable sort below keeps between names that differ only in case.
        files.sort();
        let mut folders: Vec<String> = folders.into_iter().collect();
        folders.sort();
        let mut children: HashMap<String, Vec<(String, bool)>> = HashMap::default();
        let parent = |path: &str| {
            path.rsplit_once('/')
                .map_or(String::new(), |(p, _)| p.into())
        };
        for folder in &folders {
            children
                .entry(parent(folder))
                .or_default()
                .push((folder.clone(), true));
        }
        for file in &files {
            children
                .entry(parent(file))
                .or_default()
                .push((file.clone(), false));
        }
        for entries in children.values_mut() {
            entries.sort_by_cached_key(|(path, is_dir)| {
                let name = name(path);
                (
                    !is_dir,
                    *is_dir && name.starts_with('.'),
                    name.to_lowercase(),
                )
            });
        }
        Self { children, files }
    }

    /// The top folder's entries, and inside each open folder its own, depth first.
    pub(crate) fn visible_rows(&self, expanded: &HashSet<String>) -> Vec<Row> {
        let mut rows = Vec::new();
        self.push_children("", 0, expanded, &mut rows);
        rows
    }

    fn push_children(
        &self,
        folder: &str,
        depth: usize,
        expanded: &HashSet<String>,
        rows: &mut Vec<Row>,
    ) {
        let Some(children) = self.children.get(folder) else {
            return;
        };
        for (path, is_dir) in children {
            let is_expanded = *is_dir && expanded.contains(path);
            rows.push(Row {
                path: path.clone(),
                is_dir: *is_dir,
                depth,
                is_expanded,
                name_matches: Vec::new(),
                folder_matches: Vec::new(),
            });
            if is_expanded {
                self.push_children(path, depth + 1, expanded, rows);
            }
        }
    }

    /// Whether the listing has the file, wherever its folders are open.
    pub(crate) fn has_file(&self, path: &str) -> bool {
        self.files
            .binary_search_by(|file| file.as_str().cmp(path))
            .is_ok()
    }

    /// The files that match, the closest first.
    pub(crate) fn search(&self, query: &str) -> Vec<Row> {
        rank_files(query, self.files.iter().map(String::as_str), MAX_RESULTS)
            .into_iter()
            .filter_map(|found| {
                let path = self.files.get(found.index)?.clone();
                let name_start = path.rfind('/').map_or(0, |slash| slash + 1);
                let (folder_matches, name_matches): (Vec<usize>, Vec<usize>) = found
                    .positions
                    .into_iter()
                    .partition(|position| *position < name_start);
                Some(Row {
                    path,
                    is_dir: false,
                    depth: 0,
                    is_expanded: false,
                    name_matches: name_matches
                        .into_iter()
                        .map(|position| position - name_start)
                        .collect(),
                    folder_matches,
                })
            })
            .collect()
    }
}

fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
