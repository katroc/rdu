mod async_scan;
mod model;
mod tui;
mod fsutil;
mod delete;
mod theme;
mod config;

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

    let scan_opts = async_scan::ScanOptions {
        follow_links: args.follow_links,
        one_file_system: args.one_file_system,
        show_hidden: args.show_hidden,
    };

    // Start async scanning
    let (scan_rx, scan_handle) = async_scan::scan_path_async(&args.path, scan_opts)?;
    
    // Launch TUI immediately with loading screen
    let tui_result = tui::run_tui_with_progress(args.show_hidden, scan_rx);
    
    // Wait for scan to complete (in case TUI exits early)
    let _ = scan_handle.join();
    
    tui_result
}
