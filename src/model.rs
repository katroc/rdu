use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind { File, Dir }

#[derive(Debug, Clone)]
pub struct Node {
    pub name: String,
    pub path: PathBuf,
    pub kind: Kind,
    pub size: u64,        // aggregated for dirs; file size for files
    pub files: u64,       // number of files under this node (recursive)
    pub children: Vec<Node>, // empty for files
}

impl Node {
    pub fn is_dir(&self) -> bool { self.kind == Kind::Dir }
}

/// Rebuild a tree from flat maps: `sizes` (dir -> recursive size), `file_sizes`, and `children_map`.
#[allow(dead_code)]
pub fn build_tree(root: &Path,
                  dir_sizes: &std::collections::HashMap<PathBuf, (u64,u64)>,
                  file_sizes: &std::collections::HashMap<PathBuf, u64>,
                  children: &std::collections::HashMap<PathBuf, Vec<PathBuf>>) -> Node {
    let root_path = root.to_path_buf();
    build_node(&root_path, dir_sizes, file_sizes, children)
}

#[allow(dead_code)]
fn build_node(path: &Path,
              dir_sizes: &std::collections::HashMap<PathBuf, (u64,u64)>,
              file_sizes: &std::collections::HashMap<PathBuf, u64>,
              children_map: &std::collections::HashMap<PathBuf, Vec<PathBuf>>) -> Node {
    let name = path.file_name().and_then(|s| s.to_str()).map(|s| s.to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string());

    if let Some(&size) = file_sizes.get(path) {
        return Node { name, path: path.to_path_buf(), kind: Kind::File, size, files: 1, children: vec![] };
    }

    let (size, files) = dir_sizes.get(path).cloned().unwrap_or((0,0));
    let kids = children_map.get(path).cloned().unwrap_or_default();
    let mut built = Vec::with_capacity(kids.len());
    for child in kids {
        built.push(build_node(&child, dir_sizes, file_sizes, children_map));
    }
    // Sort children by size desc by default
    built.sort_by(|a,b| b.size.cmp(&a.size).then(a.name.cmp(&b.name)));

    Node { name, path: path.to_path_buf(), kind: Kind::Dir, size, files, children: built }
}
