//! The explorer's rows from a thread's file listing: the tree with its open folders, folders
//! first then by name as Zed's project panel sorts, but those whose names start with a dot after
//! the others, and a search's flat list, ranked as the @ menu ranks files
//! (`mention_menu::find_mentions`).

use agentz_protocol::FileEntry;
use collections::{HashMap, HashSet};
use search_folding::{fold_search_text, fuzzy_match};

use super::Row;

/// How many files a search lists: enough to scroll, few enough to rank as it's typed.
const MAX_RESULTS: usize = 200;

#[derive(Default)]
pub(crate) struct FileTree {
    /// Each folder's entries in the order shown, the top folder's under "".
    children: HashMap<String, Vec<(String, bool)>>,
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
            // A listing may name a file without its folders: they're there all the same.
            let mut path = entry.path.trim_end_matches('/');
            while let Some((folder, _)) = path.rsplit_once('/') {
                folders.insert(folder.to_string());
                path = folder;
            }
        }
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
            entries.sort_by(|(a, a_is_dir), (b, b_is_dir)| {
                b_is_dir
                    .cmp(a_is_dir)
                    .then_with(|| {
                        let is_dot_folder = |path, is_dir| is_dir && name(path).starts_with('.');
                        is_dot_folder(a, *a_is_dir).cmp(&is_dot_folder(b, *b_is_dir))
                    })
                    .then_with(|| name(a).to_lowercase().cmp(&name(b).to_lowercase()))
                    .then_with(|| a.cmp(b))
            });
        }
        files.sort();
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

    /// Files whose name matches before those whose path does, the most compact matches first,
    /// then the shallowest and shortest.
    pub(crate) fn search(&self, query: &str) -> Vec<Row> {
        let query = fold_search_text(query);
        let mut scored: Vec<((u8, usize, usize), Row)> = self
            .files
            .iter()
            .filter_map(|path| {
                let name_start = path.rfind('/').map_or(0, |slash| slash + 1);
                let depth = path.matches('/').count();
                let row = |name_matches, folder_matches| Row {
                    path: path.clone(),
                    is_dir: false,
                    depth: 0,
                    is_expanded: false,
                    name_matches,
                    folder_matches,
                };
                if let Some(positions) = fuzzy_match(&query, &path[name_start..]) {
                    Some(((0, span(&positions), depth), row(positions, Vec::new())))
                } else {
                    let positions = fuzzy_match(&query, path)?;
                    let (folder, name): (Vec<usize>, Vec<usize>) = positions
                        .iter()
                        .partition(|position| **position < name_start);
                    let name = name.iter().map(|position| position - name_start).collect();
                    Some(((1, span(&positions), depth), row(name, folder)))
                }
            })
            .collect();
        scored.sort_by(|(a, a_row), (b, b_row)| {
            a.cmp(b)
                .then_with(|| a_row.path.len().cmp(&b_row.path.len()))
                .then_with(|| a_row.path.cmp(&b_row.path))
        });
        scored
            .into_iter()
            .take(MAX_RESULTS)
            .map(|(_, row)| row)
            .collect()
    }
}

fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn span(positions: &[usize]) -> usize {
    match (positions.first(), positions.last()) {
        (Some(first), Some(last)) => last - first,
        _ => 0,
    }
}
