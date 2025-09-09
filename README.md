# rdu — Rust Disk Usage Analyzer (ncdu-style)

rdu is a fast, terminal UI disk usage analyzer written in Rust. It scans a directory, aggregates sizes (without double‑counting hardlinks), and presents a navigable TUI to explore where space is used. It includes safe delete actions and a theme system with a “System” theme by default plus 15 popular palettes.

## Features
- Interactive TUI: navigate with arrow keys or j/k; Enter to open; Backspace to go up; q to quit
- Accurate sizes: sums file byte sizes (not on‑disk blocks); dedupes hardlinks; optional one‑filesystem restriction
- Safe Delete: move files or directories to the system Trash with confirmation
- Theming: “System” theme plus 15 curated themes; live theme picker with preview; persisted preference
- Hidden and filters: toggle hidden entries, filter by text; multiple sorts (size, name, type)
- Async scanning: responsive UI with progress while scanning large trees
####
## Install & Run
Preferred (system‑wide):
```bash
cargo build --release
sudo install -m 0755 target/release/rdu /usr/local/bin/rdu
```

Then run from anywhere:
```bash
rdu /path --one-file-system
```

Alternative (user‑only):
```bash
# Build
cargo build --release

# Analyze current directory (don’t follow symlinks, stay on one filesystem)
cargo run --release -- . --one-file-system

# Analyze a specific directory
cargo run --release -- /path/to/dir --one-file-system
```

## Keybindings
- Navigation: j / k or ↓ / ↑, PageDown / PageUp, Home / End
- Open/Back: Enter (or →) / Backspace (or ←)
- Sort: s (cycles modes)
- Filter: f (type text, Enter to apply, Esc to clear)
- Toggle files: t (show/hide files)
- Toggle hidden: . (or Shift+H)
- Delete: x or Delete (move selected item to Trash; confirm with y)
- Theme Picker: T or Ctrl+T (live preview; Enter to apply, Esc to cancel)
- Quit: q

## Theming
- Default: “System” (inherits terminal colors)
- Live picker: press T or Ctrl+T; preview updates immediately; Enter saves choice
- Persisted preference: stored at `~/.config/rdu/config` as `theme=NAME`
- Environment override: `RDU_THEME="Nord" cargo run --release -- .`

Included themes: System, One Dark Pro, Dracula, Monokai, Tokyo Night, Nord, Night Owl, Solarized Dark/Light, GitHub Dark/Light, Ayu Dark/Mirage/Light, Material, Material Palenight.

## Safe Delete
- Default action moves items to the system Trash (Freedesktop Trash on Linux)
- Protections: blocks destructive paths (/, /boot, /proc, /sys, /dev, run) and your home directory root; never follows symlinks
- Logging: actions logged to `~/.cache/rdu/delete.log`

## Notes on Size Differences vs `du`
- rdu reports the sum of file byte sizes; `du` typically reports allocated blocks. Expect rdu to be ≤ `du -sb` for the same path.

## Development
- Toolchain: Rust 1.75+ recommended
- Build: `cargo build --release`
- Run: `cargo run --release -- /path --one-file-system`
- Code layout: see `src/` for modules (`async_scan`, `tui`, `model`, `delete`, `theme`, `config`, `fsutil`)

## Roadmap Ideas
- Export JSON summaries
- Additional filters (by type, glob, min size)
- Optional permanent delete with typed confirmation
