use crate::model::{Node, Kind};
use crate::async_scan::{ScanUpdate, ScanProgress};
use crate::delete::{DeleteMode, DeleteGuard, delete_path, log_action};
use crate::theme::{Theme, default_theme, registry, get_theme_by_name};
use crate::config::{load_theme_preference, save_theme_preference};
use anyhow::Result;
use std::sync::mpsc;
use bytesize::ByteSize;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyModifiers};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode};
use crossterm::{execute, terminal};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Style, Modifier, Color};
use ratatui::text::{Span, Line};
use ratatui::widgets::{Block, Borders, List, ListItem, Paragraph, Clear};
use ratatui::Terminal;
use std::io::{stdout, Stdout};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SortMode { SizeDesc, SizeAsc, NameAsc, NameDesc, TypeDesc, ModifiedDesc }

#[allow(dead_code)]
pub fn run_tui(root: Node, show_hidden: bool) -> Result<()> {
    let mut term = init_terminal()?;
    let res = do_app(&mut term, Some(root), show_hidden, None);
    restore_terminal()?;
    res
}

pub fn run_tui_with_progress(
    show_hidden: bool, 
    scan_rx: mpsc::Receiver<ScanUpdate>
) -> Result<()> {
    let mut term = init_terminal()?;
    let res = do_app(&mut term, None, show_hidden, Some(scan_rx));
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Modal { None, ConfirmDelete, ThemePicker }

struct AppState {
    stack: Vec<Node>,       // path stack; last is current dir
    selected: usize,
    sort: SortMode,
    show_hidden: bool,
    show_help: bool,
    filter_text: String,
    in_filter_mode: bool,
    show_files: bool,
    loading: bool,
    scan_progress: Option<ScanProgress>,
    modal: Modal,
    last_error: Option<String>,
    theme: Theme,
    theme_index: usize,
    picker_index: usize,
    picker_prev_index: Option<usize>,
}

fn do_app(
    term: &mut Terminal<CrosstermBackend<Stdout>>, 
    root: Option<Node>, 
    show_hidden: bool,
    scan_rx: Option<mpsc::Receiver<ScanUpdate>>
) -> Result<()> {
    let theme_from_env = std::env::var("RDU_THEME").ok();
    let theme_from_cfg = load_theme_preference();
    let themes = registry();
    let initial_theme = theme_from_env
        .or(theme_from_cfg)
        .as_deref()
        .map(get_theme_by_name)
        .unwrap_or_else(default_theme);
    let initial_index = themes.iter().position(|t| t.name == initial_theme.name).unwrap_or(0);

    let mut state = if let Some(root_node) = root {
        AppState { 
            stack: vec![root_node], 
            selected: 0, 
            sort: SortMode::SizeDesc, 
            show_hidden,
            show_help: false,
            filter_text: String::new(),
            in_filter_mode: false,
            show_files: true,
            loading: false,
            scan_progress: None,
            modal: Modal::None,
            last_error: None,
            theme: initial_theme.clone(),
            theme_index: initial_index,
            picker_index: initial_index,
            picker_prev_index: None,
        }
    } else {
        // Create minimal root node for loading state
        let placeholder = Node {
            name: "Loading...".to_string(),
            path: PathBuf::from("."),
            kind: Kind::Dir,
            size: 0,
            files: 0,
            children: vec![],
        };
        AppState { 
            stack: vec![placeholder], 
            selected: 0, 
            sort: SortMode::SizeDesc, 
            show_hidden,
            show_help: false,
            filter_text: String::new(),
            in_filter_mode: false,
            show_files: true,
            loading: true,
            scan_progress: None,
            modal: Modal::None,
            last_error: None,
            theme: initial_theme.clone(),
            theme_index: initial_index,
            picker_index: initial_index,
            picker_prev_index: None,
        }
    };

    loop {
        // Check for scan updates if we have a receiver
        if let Some(ref rx) = scan_rx {
            while let Ok(update) = rx.try_recv() {
                match update {
                    ScanUpdate::Progress(progress) => {
                        state.scan_progress = Some(progress);
                    },
                    ScanUpdate::Complete(tree) => {
                        state.stack = vec![tree];
                        state.loading = false;
                        state.scan_progress = None;
                    },
                    ScanUpdate::Error(err) => {
                        eprintln!("Scan error: {}", err);
                    },
                    // No other variants
                }
            }
        }
        
        term.draw(|f| {
            let size = f.size();
            // Fill background according to theme
            let bg = Block::default().style(Style::default().bg(state.theme.bg));
            f.render_widget(bg, size);
            
            if state.show_help {
                render_help(f, size, &state);
                return;
            }
            
            if state.loading {
                render_loading(f, size, &state);
                return;
            }
            
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(4), // Header with breadcrumbs
                    Constraint::Min(3),    // Body list
                    Constraint::Length(3), // Footer with more info
                ])
                .split(size);

            // Header with breadcrumbs
            let hdr = header_with_breadcrumbs(&state);
            f.render_widget(hdr, chunks[0]);

            // Body list
            let items = visible_children(&state);
            let title = if state.in_filter_mode {
                format!("Filter: {} | ESC to cancel, Enter to apply", state.filter_text)
            } else {
                format!("rdu — j/k/↕ move | Enter/→ open | ←/Backspace up | s sort | f filter | t toggle files | x/Del delete | h help | q quit")
            };
            let list = List::new(items)
                .block(Block::default().title(title).borders(Borders::ALL).style(Style::default().bg(state.theme.bg)))
                .style(Style::default().fg(state.theme.fg).bg(state.theme.bg))
                .highlight_style(Style::default().add_modifier(Modifier::REVERSED).bg(state.theme.select_bg));
            let mut list_state = ratatui::widgets::ListState::default();
            list_state.select(Some(state.selected.min(list_len(&state).saturating_sub(1))));
            f.render_stateful_widget(list, chunks[1], &mut list_state);

            // Enhanced Footer
            let foot = enhanced_footer(&state);
            f.render_widget(foot, chunks[2]);

            // Modal overlays
            if state.modal == Modal::ConfirmDelete {
                let area = ratatui::layout::Rect { 
                    x: chunks[1].x + 4, 
                    y: chunks[1].y + 2, 
                    width: chunks[1].width.saturating_sub(8), 
                    height: 7 
                };
                // Clear background so text doesn't mix with underlying list
                f.render_widget(Clear, area);
                render_confirm_delete(f, area, &state);
            } else if state.modal == Modal::ThemePicker {
                // Center the theme picker within the full frame
                let desired_w: u16 = 50;
                let desired_h: u16 = (registry().len() as u16 + 4).min(size.height.saturating_sub(4)).max(7);
                let w = desired_w.min(size.width.saturating_sub(4));
                let h = desired_h;
                let x = size.x + (size.width.saturating_sub(w)) / 2;
                let y = size.y + (size.height.saturating_sub(h)) / 2;
                let area = ratatui::layout::Rect { x, y, width: w, height: h };
                f.render_widget(Clear, area);
                render_theme_picker(f, area, &state);
            }
        })?;

        // Input handling
        if event::poll(std::time::Duration::from_millis(200))? {
            if let Event::Key(KeyEvent { code, modifiers, .. }) = event::read()? {
                if state.modal == Modal::ConfirmDelete {
                    match code {
                        KeyCode::Char('y') => {
                            if let Some(item) = current_selected(&state) {
                                let root_path = state.stack.first().map(|n| n.path.clone()).unwrap_or_else(|| PathBuf::from("."));
                                let guard = DeleteGuard::new(true, &root_path);
                                match guard.validate(&item.path) {
                                    Ok(()) => {
                                        let size = item.size; 
                                        let files = item.files;
                                        let ok = delete_path(&item.path, DeleteMode::Soft).is_ok();
                                        log_action(&item.path, DeleteMode::Soft, size, ok, "soft-delete");
                                        if ok { apply_local_delete(&mut state, &item.path, size, files); }
                                        state.modal = Modal::None;
                                    },
                                    Err(e) => { state.last_error = Some(e.to_string()); state.modal = Modal::None; }
                                }
                            } else {
                                state.modal = Modal::None;
                            }
                        },
                        KeyCode::Char('n') | KeyCode::Esc => { state.modal = Modal::None; },
                        _ => {}
                    }
                } else if state.modal == Modal::ThemePicker {
                    match code {
                        KeyCode::Esc => {
                            if let Some(prev) = state.picker_prev_index.take() {
                                state.theme_index = prev;
                                state.picker_index = prev;
                                state.theme = registry()[state.theme_index].clone();
                            }
                            state.modal = Modal::None;
                        }
                        KeyCode::Enter => {
                            state.picker_prev_index = None;
                            state.theme_index = state.picker_index;
                            // Persist selection
                            let name = registry()[state.theme_index].name;
                            save_theme_preference(name);
                            state.modal = Modal::None;
                        }
                        KeyCode::Up | KeyCode::Char('k') => {
                            if state.picker_index > 0 { state.picker_index -= 1; }
                            state.theme = registry()[state.picker_index].clone();
                        }
                        KeyCode::Down | KeyCode::Char('j') => {
                            let max = registry().len().saturating_sub(1);
                            if state.picker_index < max { state.picker_index += 1; }
                            state.theme = registry()[state.picker_index].clone();
                        }
                        _ => {}
                    }
                } else if state.show_help {
                    match code {
                        KeyCode::Char('q') | KeyCode::Esc | KeyCode::Char('h') => state.show_help = false,
                        _ => {}
                    }
                } else if state.in_filter_mode {
                    match code {
                        KeyCode::Char(c) => state.filter_text.push(c),
                        KeyCode::Backspace => { state.filter_text.pop(); },
                        KeyCode::Enter => { state.in_filter_mode = false; state.selected = 0; },
                        KeyCode::Esc => { state.in_filter_mode = false; state.filter_text.clear(); state.selected = 0; },
                        _ => {}
                    }
                } else {
                    match (code, modifiers) {
                        (KeyCode::Char('q'), _) => break,
                        (KeyCode::Esc, _) => { state.filter_text.clear(); state.selected = 0; },
                        (KeyCode::Char('h'), _) => state.show_help = true,
                        (KeyCode::Char('T'), _) | (KeyCode::Char('t'), KeyModifiers::CONTROL) => {
                            state.modal = Modal::ThemePicker;
                            state.picker_prev_index = Some(state.theme_index);
                            state.picker_index = state.theme_index;
                        },
                        (KeyCode::Char('j'), _) | (KeyCode::Down, _) => move_sel(&mut state, 1),
                        (KeyCode::Char('k'), _) | (KeyCode::Up, _) => move_sel(&mut state, -1),
                        (KeyCode::PageDown, _) => move_sel(&mut state, 10),
                        (KeyCode::PageUp, _) => move_sel(&mut state, -10),
                        (KeyCode::Home, _) => state.selected = 0,
                        (KeyCode::End, _) => state.selected = list_len(&state).saturating_sub(1),
                        (KeyCode::Enter, _) | (KeyCode::Right, _) => enter(&mut state),
                        (KeyCode::Backspace, _) | (KeyCode::Left, _) => up(&mut state),
                        (KeyCode::Char('s'), _) => toggle_sort(&mut state),
                        (KeyCode::Char('f'), _) => state.in_filter_mode = true,
                        (KeyCode::Char('t'), _) => state.show_files = !state.show_files,
                        (KeyCode::Char('.'), _) | (KeyCode::Char('H'), KeyModifiers::SHIFT) => state.show_hidden = !state.show_hidden,
                        (KeyCode::Delete, _) | (KeyCode::Char('x'), _) => { state.modal = Modal::ConfirmDelete; },
                        _ => {}
                    }
                }
            }
        }
    }
    Ok(())
}

#[allow(dead_code)]
fn header_line(path: PathBuf, size: u64, files: u64) -> Paragraph<'static> {
    let title = format!("{}  |  total: {}  | files: {}",
        path.display(), ByteSize(size).to_string_as(true), files);
    Paragraph::new(Line::from(vec![Span::styled(title, Style::default().add_modifier(Modifier::BOLD))]))
        .block(Block::default().borders(Borders::ALL).title("Directory"))
}

fn current_dir(state: &AppState) -> &Node { state.stack.last().unwrap() }
#[allow(dead_code)]
fn current_path(state: &AppState) -> PathBuf { current_dir(state).path.clone() }
fn current_selected(state: &AppState) -> Option<Node> {
    let kids = visible_nodes(state);
    if kids.is_empty() { None } else { Some(kids[state.selected.min(kids.len()-1)].clone()) }
}

fn visible_children(state: &AppState) -> Vec<ListItem<'static>> {
    let total = current_dir(state).size.max(1);
    let mut kids: Vec<&Node> = current_dir(state)
        .children
        .iter()
        .filter(|n| {
            // Filter by type (files/dirs)
            if !state.show_files && !n.is_dir() {
                return false;
            }
            // Filter by hidden
            if !state.show_hidden && n.name.starts_with('.') {
                return false;
            }
            // Filter by search text
            if !state.filter_text.is_empty() {
                return n.name.to_lowercase().contains(&state.filter_text.to_lowercase());
            }
            true
        })
        .collect();
    
    // Apply sorting
    match state.sort {
        SortMode::SizeDesc => kids.sort_by(|a,b| b.size.cmp(&a.size).then(a.name.cmp(&b.name))),
        SortMode::SizeAsc => kids.sort_by(|a,b| a.size.cmp(&b.size).then(a.name.cmp(&b.name))),
        SortMode::NameAsc => kids.sort_by(|a,b| a.name.cmp(&b.name)),
        SortMode::NameDesc => kids.sort_by(|a,b| b.name.cmp(&a.name)),
        SortMode::TypeDesc => kids.sort_by(|a,b| {
            match (a.is_dir(), b.is_dir()) {
                (true, false) => std::cmp::Ordering::Less,  // dirs first
                (false, true) => std::cmp::Ordering::Greater,
                _ => b.size.cmp(&a.size).then(a.name.cmp(&b.name))
            }
        }),
        SortMode::ModifiedDesc => kids.sort_by(|a,b| b.size.cmp(&a.size).then(a.name.cmp(&b.name))), // fallback to size
    }
    
    kids
        .into_iter()
        .map(|n| {
            let icon = if n.is_dir() { "📁" } else { "📄" };
            let size = ByteSize(n.size).to_string_as(true);
            let pct = (n.size as f64 * 100.0 / total as f64).round() as u64;
            let bar = bar_str(pct as u8, 20);
            let name_color = if n.is_dir() { state.theme.dir_name } else { state.theme.file_name };
            
            ListItem::new(Line::from(vec![
                Span::styled(format!("{} ", icon), Style::default()),
                Span::styled(format!("{:>10}", size), Style::default().fg(state.theme.size)),
                Span::raw("  "),
                Span::styled(format!("{:>3}%", pct.min(100)), Style::default().fg(Color::DarkGray)),
                Span::raw("  "),
                Span::styled(bar, Style::default().fg(if pct > 80 { state.theme.bar_hot } else if pct > 50 { state.theme.bar_warn } else { state.theme.bar_ok })),
                Span::raw("  "),
                Span::styled(n.name.clone(), Style::default().fg(name_color).add_modifier(if n.is_dir() { Modifier::BOLD } else { Modifier::empty() })),
            ]))
        })
        .collect()
}

fn list_len(state: &AppState) -> usize {
    current_dir(state)
        .children
        .iter()
        .filter(|n| {
            // Filter by type
            if !state.show_files && !n.is_dir() {
                return false;
            }
            // Filter by hidden
            if !state.show_hidden && n.name.starts_with('.') {
                return false;
            }
            // Filter by search text
            if !state.filter_text.is_empty() {
                return n.name.to_lowercase().contains(&state.filter_text.to_lowercase());
            }
            true
        })
        .count()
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
    if state.stack.len() > 1 {
        // Remember the child we are leaving to reselect it in the parent
        let child = state.stack.pop().unwrap();
        // Default selection
        state.selected = 0;
        // Find child's index in parent's current visible list and select it
        let kids = visible_nodes(state);
        if let Some(idx) = kids.iter().position(|n| n.path == child.path) {
            state.selected = idx;
        }
    }
}

fn toggle_sort(state: &mut AppState) {
    state.sort = match state.sort { 
        SortMode::SizeDesc => SortMode::SizeAsc,
        SortMode::SizeAsc => SortMode::NameAsc,
        SortMode::NameAsc => SortMode::NameDesc,
        SortMode::NameDesc => SortMode::TypeDesc,
        SortMode::TypeDesc => SortMode::ModifiedDesc,
        SortMode::ModifiedDesc => SortMode::SizeDesc,
    };
    state.selected = 0;
}

fn visible_nodes(state: &AppState) -> Vec<Node> {
    let mut kids: Vec<Node> = current_dir(state)
        .children
        .iter()
        .cloned()
        .filter(|n| {
            // Filter by type
            if !state.show_files && !n.is_dir() {
                return false;
            }
            // Filter by hidden
            if !state.show_hidden && n.name.starts_with('.') {
                return false;
            }
            // Filter by search text
            if !state.filter_text.is_empty() {
                return n.name.to_lowercase().contains(&state.filter_text.to_lowercase());
            }
            true
        })
        .collect();
    
    // Apply sorting (same as visible_children)
    match state.sort {
        SortMode::SizeDesc => kids.sort_by(|a,b| b.size.cmp(&a.size).then(a.name.cmp(&b.name))),
        SortMode::SizeAsc => kids.sort_by(|a,b| a.size.cmp(&b.size).then(a.name.cmp(&b.name))),
        SortMode::NameAsc => kids.sort_by(|a,b| a.name.cmp(&b.name)),
        SortMode::NameDesc => kids.sort_by(|a,b| b.name.cmp(&a.name)),
        SortMode::TypeDesc => kids.sort_by(|a,b| {
            match (a.is_dir(), b.is_dir()) {
                (true, false) => std::cmp::Ordering::Less,
                (false, true) => std::cmp::Ordering::Greater,
                _ => b.size.cmp(&a.size).then(a.name.cmp(&b.name))
            }
        }),
        SortMode::ModifiedDesc => kids.sort_by(|a,b| b.size.cmp(&a.size).then(a.name.cmp(&b.name))),
    }
    kids
}

fn bar_str(percent: u8, width: usize) -> String {
    let filled = ((percent as usize * width) + 50) / 100; // round
    let mut s = String::with_capacity(width);
    for i in 0..width {
        if i < filled { s.push('█'); } else { s.push(' '); }
    }
    s
}

fn header_with_breadcrumbs(state: &AppState) -> Paragraph<'static> {
    let current = current_dir(state);
    let path_display = current.path.display().to_string();
    
    // Build breadcrumbs from stack
    let breadcrumb = if state.stack.len() > 1 {
        let parts: Vec<String> = state.stack.iter()
            .map(|node| {
                if node.name.is_empty() {
                    "/".to_string()
                } else {
                    node.name.clone()
                }
            })
            .collect();
        parts.join(" › ")
    } else {
        path_display.clone()
    };
    
    let title = format!("{}\ntotal: {} | files: {} | items: {}", 
        breadcrumb,
        ByteSize(current.size).to_string_as(true), 
        current.files,
        list_len(state)
    );
    
    Paragraph::new(title)
        .block(Block::default().borders(Borders::ALL).title("Directory Navigation").style(Style::default().bg(state.theme.bg)))
        .style(Style::default().add_modifier(Modifier::BOLD).fg(state.theme.fg).bg(state.theme.bg))
}

fn enhanced_footer(state: &AppState) -> Paragraph<'static> {
    let sort_name = match state.sort {
        SortMode::SizeDesc => "Size ↓",
        SortMode::SizeAsc => "Size ↑",
        SortMode::NameAsc => "Name ↑",
        SortMode::NameDesc => "Name ↓",
        SortMode::TypeDesc => "Type ↓",
        SortMode::ModifiedDesc => "Modified ↓",
    };
    
    let options = vec![
        format!("Sort: {}", sort_name),
        format!("Hidden: {}", if state.show_hidden { "ON" } else { "OFF" }),
        format!("Files: {}", if state.show_files { "ON" } else { "OFF" }),
        if !state.filter_text.is_empty() {
            format!("Filter: '{}'", state.filter_text)
        } else {
            "Filter: OFF".to_string()
        },
    ];
    
    let footer_text = format!("{} | Press 'h' for help", options.join(" | "));
    
    Paragraph::new(Line::from(vec![
        Span::styled(footer_text, Style::default().fg(state.theme.footer_fg))
    ]))
    .block(Block::default().borders(Borders::ALL).style(Style::default().bg(state.theme.bg)))
    .style(Style::default().fg(state.theme.fg).bg(state.theme.bg))
}

fn render_help(f: &mut ratatui::Frame, area: ratatui::layout::Rect, state: &AppState) {
    let help_text = vec![
        "rdu - Rust Disk Usage Analyzer",
        "",
        "NAVIGATION:",
        "  j, ↓          Move selection down",
        "  k, ↑          Move selection up",
        "  Page Down     Move down 10 items",
        "  Page Up       Move up 10 items",
        "  Home          Move to first item",
        "  End           Move to last item",
        "  Enter, →      Enter directory/open file",
        "  Backspace, ←  Go up one directory",
        "",
        "SORTING:",
        "  s             Cycle through sort modes:",
        "                Size ↓ → Size ↑ → Name ↑ → Name ↓ → Type → Modified → Size ↓",
        "",
        "FILTERING & VIEW:",
        "  f             Enter filter mode (type to filter)",
        "  t             Toggle file display on/off",
        "  T or Ctrl+T   Open theme picker",
        "  . or Shift+H  Toggle hidden files",
        "  ESC           Clear filter/cancel actions",
        "",
        "ACTIONS:",
        "  x, Delete     Move selected item to Trash (safe delete)",
        "",
        "OTHER:",
        "  h             Show/hide this help",
        "  q             Quit application",
        "",
        "Press any key to close help...",
    ];
    
    let help_items: Vec<ListItem> = help_text.into_iter()
        .map(|line| {
            let style = if line.is_empty() {
                Style::default()
            } else if line.ends_with(':') {
                Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)
            } else if line.starts_with("  ") {
                Style::default().fg(Color::Cyan)
            } else {
                Style::default().fg(Color::White).add_modifier(Modifier::BOLD)
            };
            ListItem::new(Line::from(Span::styled(line, style)))
        })
        .collect();
    
    let help_list = List::new(help_items)
        .block(Block::default().title("Help - rdu Disk Usage Analyzer").borders(Borders::ALL).style(Style::default().bg(state.theme.bg)))
        .style(Style::default().fg(state.theme.fg).bg(state.theme.bg));
    
    f.render_widget(help_list, area);
}

fn render_loading(f: &mut ratatui::Frame, area: ratatui::layout::Rect, state: &AppState) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(8), // Loading info
            Constraint::Min(3),    // Progress details
            Constraint::Length(3), // Instructions
        ])
        .split(area);
    
    // Main loading header
    let loading_text = vec![
        Line::from(vec![
            Span::styled("🔍 Scanning Directory...", 
                Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))
        ]),
        Line::from(""),
        Line::from(vec![
            Span::styled("Please wait while rdu analyzes your disk usage.", 
                Style::default().fg(Color::Cyan))
        ]),
        Line::from(vec![
            Span::styled("The application will become interactive once scanning is complete.", 
                Style::default().fg(Color::DarkGray))
        ]),
    ];
    
    let loading_widget = Paragraph::new(loading_text)
        .block(Block::default().borders(Borders::ALL).title("rdu - Rust Disk Usage Analyzer").style(Style::default().bg(state.theme.bg)))
        .style(Style::default().fg(state.theme.fg).bg(state.theme.bg));
    
    f.render_widget(loading_widget, chunks[0]);
    
    // Progress details
    if let Some(ref progress) = state.scan_progress {
        let progress_lines = vec![
            Line::from(vec![
                Span::styled("Files scanned: ", Style::default().fg(Color::White)),
                Span::styled(format!("{}", progress.files_scanned), Style::default().fg(Color::Green).add_modifier(Modifier::BOLD))
            ]),
            Line::from(vec![
                Span::styled("Directories scanned: ", Style::default().fg(Color::White)),
                Span::styled(format!("{}", progress.dirs_scanned), Style::default().fg(Color::Blue).add_modifier(Modifier::BOLD))
            ]),
            Line::from(vec![
                Span::styled("Data found: ", Style::default().fg(Color::White)),
                Span::styled(ByteSize(progress.bytes_found).to_string_as(true), Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))
            ]),
            Line::from(vec![
                Span::styled("Elapsed: ", Style::default().fg(Color::White)),
                Span::styled(format!("{:.1}s", progress.elapsed.as_secs_f32()), Style::default().fg(Color::Magenta).add_modifier(Modifier::BOLD))
            ]),
            Line::from(""),
            Line::from(vec![
                Span::styled("Current: ", Style::default().fg(Color::DarkGray)),
                Span::styled(progress.current_path.display().to_string(), Style::default().fg(Color::DarkGray))
            ]),
        ];
        
        let progress_widget = Paragraph::new(progress_lines)
            .block(Block::default().borders(Borders::ALL).title("Scan Progress").style(Style::default().bg(state.theme.bg)))
            .style(Style::default().fg(state.theme.fg).bg(state.theme.bg));
        
        f.render_widget(progress_widget, chunks[1]);
    } else {
        let waiting_text = vec![
            Line::from(vec![
                Span::styled("Initializing scan...", Style::default().fg(Color::DarkGray))
            ])
        ];
        
        let waiting_widget = Paragraph::new(waiting_text)
            .block(Block::default().borders(Borders::ALL).title("Scan Progress").style(Style::default().bg(state.theme.bg)))
            .style(Style::default().fg(state.theme.fg).bg(state.theme.bg));
        
        f.render_widget(waiting_widget, chunks[1]);
    }
    
    // Instructions
    let instructions = Paragraph::new(Line::from(vec![
        Span::styled("Press ", Style::default().fg(Color::DarkGray)),
        Span::styled("q", Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
        Span::styled(" to quit | Scanning will continue in the background", Style::default().fg(Color::DarkGray))
    ]))
    .block(Block::default().borders(Borders::ALL).style(Style::default().bg(state.theme.bg)))
    .style(Style::default().fg(state.theme.fg).bg(state.theme.bg));
    
    f.render_widget(instructions, chunks[2]);
}

fn render_confirm_delete(f: &mut ratatui::Frame, area: ratatui::layout::Rect, state: &AppState) {
    let item = current_selected(state);
    let (name, size) = item
        .map(|n| (n.name, n.size))
        .unwrap_or_else(|| ("<none>".into(), 0));
    let lines = vec![
        Line::from(Span::styled("Confirm delete", Style::default().fg(state.theme.bar_hot).add_modifier(Modifier::BOLD))),
        Line::from(""),
        Line::from(vec![
            Span::raw("Move to Trash: "),
            Span::styled(name, Style::default().fg(state.theme.file_name).add_modifier(Modifier::BOLD)),
            Span::raw("  ("),
            Span::styled(ByteSize(size).to_string_as(true), Style::default().fg(state.theme.size)),
            Span::raw(")"),
        ]),
        Line::from("Press y to confirm, n or ESC to cancel"),
    ];
    let widget = Paragraph::new(lines)
        .block(Block::default().title("Confirm Delete").borders(Borders::ALL).style(Style::default().bg(state.theme.bg)))
        .style(Style::default().fg(state.theme.fg).bg(state.theme.bg));
    f.render_widget(widget, area);
}

// cycle_theme: replaced by Theme Picker; intentionally removed.

fn apply_local_delete(state: &mut AppState, path: &std::path::Path, size: u64, files: u64) {
    if let Some(parent) = state.stack.last_mut() {
        // Remove from current children
        if let Some(idx) = parent.children.iter().position(|n| n.path == path) {
            parent.children.remove(idx);
            parent.size = parent.size.saturating_sub(size);
            parent.files = parent.files.saturating_sub(files);
            if state.selected >= parent.children.len() { state.selected = parent.children.len().saturating_sub(1); }
        }
    }
}

fn render_theme_picker(f: &mut ratatui::Frame, area: ratatui::layout::Rect, state: &AppState) {
    let themes = registry();
    let items: Vec<ListItem> = themes.iter().enumerate().map(|(i,t)| {
        let mut style = Style::default().fg(if i == state.picker_index { state.theme.dir_name } else { state.theme.file_name });
        if i == state.picker_index { style = style.add_modifier(Modifier::BOLD) }
        ListItem::new(Line::from(Span::styled(t.name, style)))
    }).collect();

    let mut list_state = ratatui::widgets::ListState::default();
    list_state.select(Some(state.picker_index));
    let title = format!("Select Theme — {} (Enter to apply, Esc to cancel)", themes[state.picker_index].name);
    let list = List::new(items)
        .block(Block::default().title(title).borders(Borders::ALL).style(Style::default().bg(state.theme.bg)))
        .style(Style::default().fg(state.theme.fg).bg(state.theme.bg))
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED).bg(state.theme.select_bg));
    f.render_stateful_widget(list, area, &mut list_state);
}
