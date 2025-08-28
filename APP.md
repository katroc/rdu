# rdu — ncdu‑style Rust disk usage tool (scaffold)

A minimal, fast, **Rust TUI disk usage analyzer** inspired by `ncdu`. MVP scans a directory, aggregates sizes without double‑counting hardlinks, and presents a navigable TUI: up/down to select, **Enter** to drill into a subdirectory, **Backspace** to go up, **s** to toggle sort, **q** to quit.

> Note: The MVP does a single‑threaded scan for simplicity. We’ll add parallel scanning (ignore::WalkBuilder) and live progress in Phase 2.

---

## Project tree

```
rdu/
├─ Cargo.toml
└─ src/
   ├─ main.rs
   ├─ scan.rs
   ├─ model.rs
   ├─ tui.rs
   └─ fsutil.rs
```

---

## Cargo.toml

```toml
[package]
name = "rdu"
version = "0.1.0"
edition = "2021"

[dependencies]
anyhow = "1"
thiserror = "1"
clap = { version = "4", features = ["derive"] }
walkdir = "2"
ratatui = "0.26"
crossterm = "0.27"
bytesize = "1"
indexmap = "2"
```

---

## src/main.rs

```rust
mod scan;
mod model;
mod tui;
mod fsutil;

use anyhow::Result;
use clap::Parser;
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(name = "rdu", about = "Rust ncdu-like disk usage viewer")]
struct Args {
    /// Directory to scan
    #[arg(default_value = ".")]
    path: PathBuf,
    /// Follow symbolic links
    #[arg(long)]
    follow_links: bool,
    /// Restrict to one filesystem (same device as root)
    #[arg(long)]
    one_file_system: bool,
    /// Show hidden files (names starting with ".")
    #[arg(long)]
    show_hidden: bool,
}

fn main() -> Result<()> {
    let args = Args::parse();

    // 1) Scan filesystem and build tree
    let tree = scan::scan_path(&args.path, scan::ScanOptions {
        follow_links: args.follow_links,
        one_file_system: args.one_file_system,
        show_hidden: args.show_hidden,
    })?;

    // 2) Launch TUI
    tui::run_tui(tree, args.show_hidden)?;
    Ok(())
}
```

---

## src/fsutil.rs

```rust
use std::path::Path;

#[cfg(unix)]
pub fn dev_ino(meta: &std::fs::Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    Some((meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
pub fn dev_ino(_: &std::fs::Metadata) -> Option<(u64, u64)> { None }

pub fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|s| s.to_str())
        .map(|name| name.starts_with('.'))
        .unwrap_or(false)
}
```

---

## src/model.rs

```rust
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
pub fn build_tree(root: &Path,
                  dir_sizes: &std::collections::HashMap<PathBuf, (u64,u64)>,
                  file_sizes: &std::collections::HashMap<PathBuf, u64>,
                  children: &std::collections::HashMap<PathBuf, Vec<PathBuf>>) -> Node {
    let root_path = root.to_path_buf();
    build_node(&root_path, dir_sizes, file_sizes, children)
}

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
```

---

## src/scan.rs

```rust
use crate::fsutil::{dev_ino, is_hidden};
use crate::model::Node;
use anyhow::{bail, Context, Result};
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
```

---

## src/tui.rs

```rust
use crate::model::{Node, Kind};
use anyhow::Result;
use bytesize::ByteSize;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyModifiers};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode};
use crossterm::{execute, terminal};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Style, Modifier};
use ratatui::text::{Span, Line};
use ratatui::widgets::{Block, Borders, List, ListItem, Paragraph};
use ratatui::Terminal;
use std::io::{stdout, Stdout};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SortMode { SizeDesc, NameAsc }

pub fn run_tui(root: Node, show_hidden: bool) -> Result<()> {
    let mut term = init_terminal()?;
    let res = do_app(&mut term, root, show_hidden);
    restore_terminal()?;
    res
}

fn init_terminal() -> Result<Terminal<CrosstermBackend<Stdout>>> {
    enable_raw_mode()?;
    let mut stdout = stdout();
    execute!(stdout, terminal::EnterAlternateScreen, event::EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let terminal = Terminal::new(backend)?;
    Ok(terminal)
}

fn restore_terminal() -> Result<()> {
    disable_raw_mode()?;
    execute!(stdout(), terminal::LeaveAlternateScreen, event::DisableMouseCapture)?;
    Ok(())
}

struct AppState {
    stack: Vec<Node>,       // path stack; last is current dir
    selected: usize,
    sort: SortMode,
    show_hidden: bool,
}

fn do_app(term: &mut Terminal<CrosstermBackend<Stdout>>, root: Node, show_hidden: bool) -> Result<()> {
    let mut state = AppState { stack: vec![root], selected: 0, sort: SortMode::SizeDesc, show_hidden };

    loop {
        term.draw(|f| {
            let size = f.size();
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Min(3),
                    Constraint::Length(1),
                ])
                .split(size);

            // Header
            let hdr = header_line(current_path(&state), current_dir(&state).size, current_dir(&state).files);
            f.render_widget(hdr, chunks[0]);

            // Body list
            let items = visible_children(&state);
            let list = List::new(items)
                .block(Block::default().title("rdu — j/k to move, Enter to open, Backspace to up, s to sort, q to quit").borders(Borders::ALL))
                .highlight_style(Style::default().add_modifier(Modifier::REVERSED));
            let mut list_state = ratatui::widgets::ListState::default();
            list_state.select(Some(state.selected.min(list_len(&state).saturating_sub(1))));
            f.render_stateful_widget(list, chunks[1], &mut list_state);

            // Footer
            let foot = Paragraph::new(Line::from(vec![Span::raw(format!("sort: {:?}{}", state.sort, if state.show_hidden { ", hidden: on" } else { ", hidden: off" }))]));
            f.render_widget(foot, chunks[2]);
        })?;

        // Input
        if event::poll(std::time::Duration::from_millis(200))? {
            if let Event::Key(KeyEvent { code, modifiers, .. }) = event::read()? {
                match (code, modifiers) {
                    (KeyCode::Char('q'), _) | (KeyCode::Esc, _) => break,
                    (KeyCode::Char('j'), _) | (KeyCode::Down, _) => move_sel(&mut state, 1),
                    (KeyCode::Char('k'), _) | (KeyCode::Up, _) => move_sel(&mut state, -1),
                    (KeyCode::Enter, _) | (KeyCode::Right, _) => enter(&mut state),
                    (KeyCode::Backspace, _) | (KeyCode::Left, _) => up(&mut state),
                    (KeyCode::Char('s'), _) => toggle_sort(&mut state),
                    (KeyCode::Char('h'), KeyModifiers::CONTROL) => { state.show_hidden = !state.show_hidden; },
                    _ => {}
                }
            }
        }
    }
    Ok(())
}

fn header_line(path: PathBuf, size: u64, files: u64) -> Paragraph<'static> {
    let title = format!("{}  |  total: {}  | files: {}",
        path.display(), ByteSize(size).to_string_as(true), files);
    Paragraph::new(Line::from(vec![Span::styled(title, Style::default().add_modifier(Modifier::BOLD))]))
        .block(Block::default().borders(Borders::ALL).title("Directory"))
}

fn current_dir(state: &AppState) -> &Node { state.stack.last().unwrap() }
fn current_path(state: &AppState) -> PathBuf { current_dir(state).path.clone() }

fn visible_children(state: &AppState) -> Vec<ListItem<'static>> {
    let mut kids: Vec<&Node> = current_dir(state).children.iter().collect();
    if !state.show_hidden {
        kids.retain(|n| !n.name.starts_with('.'));
    }
    match state.sort {
        SortMode::SizeDesc => kids.sort_by(|a,b| b.size.cmp(&a.size).then(a.name.cmp(&b.name))),
        SortMode::NameAsc => kids.sort_by(|a,b| a.name.cmp(&b.name)),
    }
    kids.into_iter().map(|n| {
        let icon = if n.is_dir() { "📁" } else { "📄" };
        let size = ByteSize(n.size).to_string_as(true);
        let line = format!("{:2} {:>10}  {}", icon, size, n.name);
        ListItem::new(Line::from(Span::raw(line)))
    }).collect()
}

fn list_len(state: &AppState) -> usize {
    if state.show_hidden { current_dir(state).children.len() } else { current_dir(state).children.iter().filter(|n| !n.name.starts_with('.')).count() }
}

fn move_sel(state: &mut AppState, delta: isize) {
    let len = list_len(state);
    if len == 0 { state.selected = 0; return; }
    let cur = state.selected as isize;
    let mut next = cur + delta;
    if next < 0 { next = 0; }
    if next >= len as isize { next = (len as isize) - 1; }
    state.selected = next as usize;
}

fn enter(state: &mut AppState) {
    let kids = visible_nodes(state);
    if kids.is_empty() { return; }
    let idx = state.selected.min(kids.len()-1);
    let node = kids[idx].clone();
    if node.is_dir() { state.stack.push(node); state.selected = 0; }
}

fn up(state: &mut AppState) {
    if state.stack.len() > 1 { state.stack.pop(); state.selected = 0; }
}

fn toggle_sort(state: &mut AppState) {
    state.sort = match state.sort { SortMode::SizeDesc => SortMode::NameAsc, SortMode::NameAsc => SortMode::SizeDesc };
}

fn visible_nodes(state: &AppState) -> Vec<Node> {
    let mut kids: Vec<Node> = current_dir(state).children.clone();
    if !state.show_hidden { kids.retain(|n| !n.name.starts_with('.')); }
    match state.sort {
        SortMode::SizeDesc => kids.sort_by(|a,b| b.size.cmp(&a.size).then(a.name.cmp(&b.name))),
        SortMode::NameAsc => kids.sort_by(|a,b| a.name.cmp(&b.name)),
    }
    kids
}
```

---

## Build & run

```bash
cargo build
# scan current dir, don’t follow symlinks, stay on one filesystem, hide dotfiles
cargo run -- . --one-file-system

# show hidden files, follow symlinks
cargo run -- . --show-hidden --follow-links
```

---

## Phase 2 (next steps)

1. **Parallel scan (no VCS ignores)**: switch to `ignore::WalkBuilder` (`.hidden(!show_hidden)`, `.build_parallel()`), send entries via channel to aggregator; live progress counter. The scanner intentionally does not respect `.gitignore`/`.ignore` so results reflect true disk usage.
2. **Progress TUI**: show a top bar with items/sec and scanned bytes while walking.
3. **Delete actions** (like ncdu): toggle to action mode; prompt & remove selected path (safe‑guard: trash or confirm).
4. **Filters**: by min size, file type, glob include/exclude.
5. **Caching**: store results in `~/.cache/rdu/index.db` with mtime/inode checks.
6. **Device/FS metadata**: show mount point, device, permissions summary, and last modified.
7. **Export**: `--json` or `--ndjson` dump of the aggregated tree.
8. **Polish**: status bar color, percentage bars, help panel (`?`).

```
```
