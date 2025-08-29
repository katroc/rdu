use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;

fn config_file() -> Option<PathBuf> {
    let mut p = dirs::config_dir()?;
    p.push("rdu");
    let _ = fs::create_dir_all(&p);
    p.push("config");
    Some(p)
}

pub fn load_theme_preference() -> Option<String> {
    let path = config_file()?;
    let mut buf = String::new();
    fs::File::open(path).ok()?.read_to_string(&mut buf).ok()?;
    let line = buf.lines().find(|l| l.trim_start().starts_with("theme=") )
        .or_else(|| buf.lines().next())?;
    let name = line.trim().trim_start_matches("theme=").trim();
    if name.is_empty() { None } else { Some(name.to_string()) }
}

pub fn save_theme_preference(name: &str) {
    if let Some(path) = config_file() {
        let _ = fs::File::create(path).and_then(|mut f| {
            let content = format!("theme={}\n", name);
            f.write_all(content.as_bytes())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use tempfile::tempdir;

    #[test]
    fn save_and_load_theme_preference() {
        let td = tempdir().unwrap();
        env::set_var("XDG_CONFIG_HOME", td.path());
        save_theme_preference("Nord");
        let v = load_theme_preference();
        assert_eq!(v.as_deref(), Some("Nord"));
        // cleanup
        env::remove_var("XDG_CONFIG_HOME");
    }
}
