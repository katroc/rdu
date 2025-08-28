use crate::fsutil::dev_ino;
use crate::model::Node;
use anyhow::{Context, Result};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use walkdir::{DirEntry, WalkDir};

#[derive(Debug, Clone, Copy)]
pub struct ScanOptions {
    pub follow_links: bool,
    pub one_file_system: bool,
    pub show_hidden: bool,
}

pub fn scan_path(root: &Path, opts: ScanOptions) -> Result<Node> {
    let root = root.canonicalize().with_context(|| format!("bad root path: {}", root.display()))?;
    let root_dev = std::fs::metadata(&root).ok().and_then(|m| dev_ino(&m).map(|(d,_)| d));

    let walker = WalkDir::new(&root)
        .follow_links(opts.follow_links)
        .same_file_system(opts.one_file_system)
        .into_iter();

    // Aggregators
    let mut file_sizes: HashMap<PathBuf, u64> = HashMap::new();
    let mut dir_sizes: HashMap<PathBuf, (u64,u64)> = HashMap::new(); // dir -> (size, file_count)
    let mut children: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
    let mut visited_inodes: HashSet<(u64,u64)> = HashSet::new(); // (dev, ino)

    dir_sizes.entry(root.clone()).or_insert((0,0));

    for entry in walker {
        let entry = match entry { Ok(e) => e, Err(e) => { eprintln!("walk error: {}", e); continue; } };
        if skip(&entry, &root, opts, root_dev) { continue; }

        let path = entry.path().to_path_buf();
        if path == root { continue; } // root already seeded

        let meta = match entry.metadata() { Ok(m) => m, Err(_) => { continue; } };

        if entry.file_type().is_dir() {
            dir_sizes.entry(path.clone()).or_insert((0,0));
        } else if entry.file_type().is_file() {
            // avoid double-counting hardlinks on Unix
            if let Some((dev,ino)) = dev_ino(&meta) {
                if !visited_inodes.insert((dev,ino)) { continue; }
            }
            let sz = meta.len();
            file_sizes.insert(path.clone(), sz);
        } else {
            // symlink or special file: ignore from totals
            continue;
        }

        // record parent → child
        if let Some(parent) = path.parent() {
            children.entry(parent.to_path_buf()).or_default().push(path.clone());
        }
    }

    // 1) start with each dir's direct file sizes
    for (file_path, sz) in &file_sizes {
        if let Some(parent) = file_path.parent() {
            *dir_sizes.entry(parent.to_path_buf()).or_insert((0,0)) = add_tuple(dir_sizes.get(&parent.to_path_buf()).cloned(), (*sz, 1));
        }
    }

    // 2) propagate directory totals upward (post-order by depth)
    let mut dirs: Vec<PathBuf> = dir_sizes.keys().cloned().collect();
    dirs.sort_by_key(|p| std::cmp::Reverse(depth(p)));

    for dir in dirs.iter() {
        if let Some(parent) = dir.parent() {
            if let Some(&(size, files)) = dir_sizes.get(dir) {
                let e = dir_sizes.entry(parent.to_path_buf()).or_insert((0,0));
                e.0 += size; e.1 += files;            
            }
        }
    }

    // Build tree
    let tree = crate::model::build_tree(&root, &dir_sizes, &file_sizes, &children);
    Ok(tree)
}

fn add_tuple(a: Option<(u64,u64)>, b: (u64,u64)) -> (u64,u64) {
    let (mut x, mut y) = a.unwrap_or((0,0));
    x += b.0; y += b.1; (x,y)
}

fn depth(p: &Path) -> usize { p.components().count() }

fn skip(entry: &DirEntry, root: &Path, opts: ScanOptions, root_dev: Option<u64>) -> bool {
    let path = entry.path();
    if !opts.show_hidden && path.strip_prefix(root).ok()
        .and_then(|rel| rel.components().next())
        .and_then(|_| Some(crate::fsutil::is_hidden(path)))
        .unwrap_or(false) {
        return true;
    }
    if opts.one_file_system {
        if let (Some(root_dev), Ok(meta)) = (root_dev, entry.metadata()) {
            if let Some((dev,_)) = dev_ino(&meta) {
                if dev != root_dev { return true; }
            }
        }
    }
    false
}
