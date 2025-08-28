use crate::fsutil::dev_ino;
use crate::model::{Node, Kind};
use anyhow::{Context, Result};
use ignore::WalkBuilder;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};
use rayon::prelude::*;

#[derive(Debug, Clone, Copy)]
pub struct ScanOptions {
    pub follow_links: bool,
    pub one_file_system: bool,
    pub show_hidden: bool,
}

#[derive(Debug, Clone)]
pub struct ScanProgress {
    pub files_scanned: u64,
    pub dirs_scanned: u64,
    pub bytes_found: u64,
    pub current_path: PathBuf,
    pub elapsed: Duration,
}

#[derive(Debug, Clone)]
pub enum ScanUpdate {
    Progress(ScanProgress),
    PartialResult(Node),
    Complete(Node),
    Error(String),
}

pub fn scan_path_async(
    root: &Path,
    opts: ScanOptions,
) -> Result<(mpsc::Receiver<ScanUpdate>, thread::JoinHandle<Result<Node>>)> {
    let root = root.canonicalize()
        .with_context(|| format!("bad root path: {}", root.display()))?;
    let root_clone = root.clone();
    
    let (tx, rx) = mpsc::channel::<ScanUpdate>();
    
    let handle = thread::spawn(move || {
        scan_with_progress(root_clone, opts, tx)
    });
    
    Ok((rx, handle))
}

fn scan_with_progress(
    root: PathBuf,
    opts: ScanOptions,
    tx: mpsc::Sender<ScanUpdate>,
) -> Result<Node> {
    let start_time = Instant::now();
    let progress = Arc::new(Mutex::new(ScanProgress {
        files_scanned: 0,
        dirs_scanned: 0,
        bytes_found: 0,
        current_path: root.clone(),
        elapsed: Duration::from_secs(0),
    }));
    
    // Send initial progress
    if let Ok(p) = progress.lock() {
        let _ = tx.send(ScanUpdate::Progress(p.clone()));
    }
    
    // Use ignore crate for better performance and respect .gitignore
    let mut builder = WalkBuilder::new(&root);
    builder
        .follow_links(opts.follow_links)
        .same_file_system(opts.one_file_system)
        .hidden(!opts.show_hidden)
        // Do NOT respect .gitignore/.ignore by default; we want true disk usage.
        // This aligns totals with the non-parallel scanner and with our verifier.
        .ignore(false)
        .git_ignore(false)
        .git_global(false)
        .git_exclude(false)
        .threads(num_cpus::get().min(8)); // Limit threads to prevent resource exhaustion
    
    let walker = builder.build_parallel();
    
    // Thread-safe collections
    let file_sizes = Arc::new(Mutex::new(HashMap::<PathBuf, u64>::new()));
    let dir_sizes = Arc::new(Mutex::new(HashMap::<PathBuf, (u64,u64)>::new()));
    let children = Arc::new(Mutex::new(HashMap::<PathBuf, Vec<PathBuf>>::new()));
    let visited_inodes = Arc::new(Mutex::new(HashSet::<(u64,u64)>::new()));
    
    // Initialize root directory
    if let Ok(mut dirs) = dir_sizes.lock() {
        dirs.insert(root.clone(), (0, 0));
    }
    
    let root_dev = std::fs::metadata(&root).ok()
        .and_then(|m| dev_ino(&m).map(|(d,_)| d));
    
    // Progress reporting thread
    let progress_clone = progress.clone();
    let tx_clone = tx.clone();
    let progress_handle = thread::spawn(move || {
        loop {
            thread::sleep(Duration::from_millis(100));
            
            if let Ok(mut p) = progress_clone.lock() {
                p.elapsed = start_time.elapsed();
                let _ = tx_clone.send(ScanUpdate::Progress(p.clone()));
            }
            
            // Stop if we've been running for too long without updates
            if start_time.elapsed() > Duration::from_secs(300) {
                break;
            }
        }
    });
    
    // Parallel walking with progress updates
    let root_clone = root.clone();
    let tx_clone = tx.clone();
    
    walker.run(|| {
        let file_sizes = file_sizes.clone();
        let dir_sizes = dir_sizes.clone();
        let children = children.clone();
        let visited_inodes = visited_inodes.clone();
        let progress = progress.clone();
        let root = root_clone.clone();
        let tx = tx_clone.clone();
        
        Box::new(move |result| {
            match result {
                Ok(entry) => {
                    let path = entry.path().to_path_buf();
                    
                    // Skip root directory itself
                    if path == root {
                        return ignore::WalkState::Continue;
                    }
                    
                    // Skip based on options
                    if should_skip(&entry, &root, opts, root_dev) {
                        return ignore::WalkState::Continue;
                    }
                    
                    if let Ok(meta) = entry.metadata() {
                        let mut progress_updated = false;
                        
                        if entry.file_type().map_or(false, |ft| ft.is_dir()) {
                            if let Ok(mut dirs) = dir_sizes.lock() {
                                dirs.entry(path.clone()).or_insert((0, 0));
                            }
                            if let Ok(mut p) = progress.lock() {
                                p.dirs_scanned += 1;
                                p.current_path = path.clone();
                                progress_updated = true;
                            }
                        } else if entry.file_type().map_or(false, |ft| ft.is_file()) {
                            // Handle hardlinks
                            let mut should_count = true;
                            if let Some((dev, ino)) = dev_ino(&meta) {
                                if let Ok(mut visited) = visited_inodes.lock() {
                                    should_count = visited.insert((dev, ino));
                                }
                            }
                            
                            if should_count {
                                let size = meta.len();
                                if let Ok(mut files) = file_sizes.lock() {
                                    files.insert(path.clone(), size);
                                }
                                if let Ok(mut p) = progress.lock() {
                                    p.files_scanned += 1;
                                    p.bytes_found += size;
                                    p.current_path = path.clone();
                                    progress_updated = true;
                                }
                            }
                        }
                        
                        // Record parent-child relationship
                        if let Some(parent) = path.parent() {
                            if let Ok(mut ch) = children.lock() {
                                ch.entry(parent.to_path_buf()).or_default().push(path.clone());
                            }
                        }
                        
                        // Send progress update periodically
                        if progress_updated {
                            if let Ok(p) = progress.lock() {
                                if p.files_scanned % 100 == 0 || p.dirs_scanned % 50 == 0 {
                                    let _ = tx.send(ScanUpdate::Progress(p.clone()));
                                }
                            }
                        }
                    }
                    
                    ignore::WalkState::Continue
                }
                Err(e) => {
                    let _ = tx.send(ScanUpdate::Error(format!("Walk error: {}", e)));
                    ignore::WalkState::Continue
                }
            }
        })
    });
    
    // Stop progress thread
    drop(progress_handle);
    
    // Aggregate sizes (this part is still sequential but much faster)
    let file_sizes = Arc::try_unwrap(file_sizes).unwrap().into_inner().unwrap();
    let mut dir_sizes = Arc::try_unwrap(dir_sizes).unwrap().into_inner().unwrap();
    let children = Arc::try_unwrap(children).unwrap().into_inner().unwrap();
    
    // Aggregate file sizes into directory sizes
    for (file_path, sz) in &file_sizes {
        if let Some(parent) = file_path.parent() {
            let entry = dir_sizes.entry(parent.to_path_buf()).or_insert((0, 0));
            entry.0 += *sz;
            entry.1 += 1;
        }
    }
    
    // Propagate directory totals upward
    let mut dirs: Vec<PathBuf> = dir_sizes.keys().cloned().collect();
    dirs.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    
    for dir in &dirs {
        if let Some(parent) = dir.parent() {
            if let Some(&(size, files)) = dir_sizes.get(dir) {
                let entry = dir_sizes.entry(parent.to_path_buf()).or_insert((0, 0));
                entry.0 += size;
                entry.1 += files;
            }
        }
    }
    
    // Build tree
    let tree = build_tree_fast(&root, &dir_sizes, &file_sizes, &children);
    
    // Send final progress
    if let Ok(p) = progress.lock() {
        let final_progress = ScanProgress {
            elapsed: start_time.elapsed(),
            ..p.clone()
        };
        let _ = tx.send(ScanUpdate::Progress(final_progress));
    }
    
    let _ = tx.send(ScanUpdate::Complete(tree.clone()));
    Ok(tree)
}

fn should_skip(
    entry: &ignore::DirEntry,
    root: &Path,
    opts: ScanOptions,
    root_dev: Option<u64>
) -> bool {
    let path = entry.path();
    
    // Check hidden files
    if !opts.show_hidden && path.strip_prefix(root).ok()
        .and_then(|rel| rel.components().next())
        .map(|_| crate::fsutil::is_hidden(path))
        .unwrap_or(false) {
        return true;
    }
    
    // Check filesystem boundary
    if opts.one_file_system {
        if let (Some(root_dev), Ok(meta)) = (root_dev, entry.metadata()) {
            if let Some((dev, _)) = dev_ino(&meta) {
                if dev != root_dev {
                    return true;
                }
            }
        }
    }
    
    false
}

fn build_tree_fast(
    root: &Path,
    dir_sizes: &HashMap<PathBuf, (u64, u64)>,
    file_sizes: &HashMap<PathBuf, u64>,
    children: &HashMap<PathBuf, Vec<PathBuf>>
) -> Node {
    fn build_node_fast(
        path: &Path,
        dir_sizes: &HashMap<PathBuf, (u64, u64)>,
        file_sizes: &HashMap<PathBuf, u64>,
        children: &HashMap<PathBuf, Vec<PathBuf>>
    ) -> Node {
        let name = path.file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| path.to_string_lossy().to_string());
        
        if let Some(&size) = file_sizes.get(path) {
            return Node {
                name,
                path: path.to_path_buf(),
                kind: Kind::File,
                size,
                files: 1,
                children: Vec::new()
            };
        }
        
        let (size, files) = dir_sizes.get(path).copied().unwrap_or((0, 0));
        let kids = children.get(path).cloned().unwrap_or_default();
        
        // Build children in parallel for large directories
        let built: Vec<Node> = if kids.len() > 100 {
            kids.par_iter()
                .map(|child| build_node_fast(child, dir_sizes, file_sizes, children))
                .collect()
        } else {
            kids.iter()
                .map(|child| build_node_fast(child, dir_sizes, file_sizes, children))
                .collect()
        };
        
        Node {
            name,
            path: path.to_path_buf(),
            kind: Kind::Dir,
            size,
            files,
            children: built
        }
    }
    
    build_node_fast(root, dir_sizes, file_sizes, children)
}
