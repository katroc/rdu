use ratatui::style::Color;

#[derive(Clone, Debug)]
pub struct Theme {
    pub name: &'static str,
    pub fg: Color,
    pub bg: Color,
    pub dir_name: Color,
    pub file_name: Color,
    pub size: Color,
    pub bar_ok: Color,
    pub bar_warn: Color,
    pub bar_hot: Color,
    pub select_bg: Color,
    #[allow(dead_code)]
    pub accent: Color,
    pub footer_fg: Color,
}

fn rgb(r: u8, g: u8, b: u8) -> Color { Color::Rgb(r,g,b) }

pub fn default_theme() -> Theme { system_theme() }

pub fn registry() -> Vec<Theme> {
    vec![
        system_theme(),
        one_dark_pro(), dracula(), monokai(), tokyo_night(), nord(), night_owl(),
        solarized_dark(), solarized_light(), github_dark(), github_light(),
        ayu_dark(), ayu_mirage(), ayu_light(), material_theme(), material_palenight(),
    ]
}

pub fn get_theme_by_name(name: &str) -> Theme {
    let n = name.to_ascii_lowercase();
    for t in registry() { if t.name.to_ascii_lowercase() == n { return t; } }
    default_theme()
}

// Theme definitions (approximate palettes)
fn system_theme() -> Theme { Theme {
    name: "System",
    // Inherit terminal defaults where possible
    fg: Color::Reset,
    bg: Color::Reset,
    dir_name: Color::Cyan,
    file_name: Color::White,
    size: Color::Yellow,
    bar_ok: Color::Green,
    bar_warn: Color::Yellow,
    bar_hot: Color::Red,
    select_bg: Color::DarkGray,
    accent: Color::Blue,
    footer_fg: Color::DarkGray,
} }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_system() {
        let t = default_theme();
        assert_eq!(t.name, "System");
    }

    #[test]
    fn registry_contains_known_themes() {
        let r = registry();
        assert!(r.iter().any(|t| t.name == "Dracula"));
        assert!(r.len() >= 10);
    }

    #[test]
    fn lookup_ignores_case() {
        let t = get_theme_by_name("nOrD");
        assert_eq!(t.name, "Nord");
    }
}
fn one_dark_pro() -> Theme { Theme {
    name: "One Dark Pro",
    fg: rgb(171,178,191),
    bg: rgb(40,44,52),
    dir_name: rgb(86,182,194),
    file_name: rgb(223,223,223),
    size: rgb(229,192,123),
    bar_ok: rgb(152,195,121),
    bar_warn: rgb(229,192,123),
    bar_hot: rgb(224,108,117),
    select_bg: rgb(62,68,81),
    accent: rgb(97,175,239),
    footer_fg: Color::DarkGray,
} }

fn dracula() -> Theme { Theme {
    name: "Dracula",
    fg: rgb(248,248,242), bg: rgb(40,42,54),
    dir_name: rgb(139,233,253), file_name: rgb(240,240,240),
    size: rgb(241,250,140), bar_ok: rgb(80,250,123), bar_warn: rgb(241,250,140), bar_hot: rgb(255,85,85),
    select_bg: rgb(68,71,90), accent: rgb(189,147,249), footer_fg: Color::DarkGray,
} }

fn monokai() -> Theme { Theme {
    name: "Monokai",
    fg: rgb(248,248,242), bg: rgb(39,40,34),
    dir_name: rgb(102,217,239), file_name: rgb(250,250,250),
    size: rgb(253,151,31), bar_ok: rgb(166,226,46), bar_warn: rgb(253,151,31), bar_hot: rgb(249,38,114),
    select_bg: rgb(73,72,62), accent: rgb(102,217,239), footer_fg: Color::DarkGray,
} }

fn tokyo_night() -> Theme { Theme {
    name: "Tokyo Night",
    fg: rgb(192,202,245), bg: rgb(26,27,38),
    dir_name: rgb(125,207,255), file_name: rgb(220,220,235),
    size: rgb(224,175,104), bar_ok: rgb(158,206,106), bar_warn: rgb(224,175,104), bar_hot: rgb(247,118,142),
    select_bg: rgb(45,47,65), accent: rgb(122,162,247), footer_fg: Color::DarkGray,
} }

fn nord() -> Theme { Theme {
    name: "Nord",
    fg: rgb(216,222,233), bg: rgb(46,52,64),
    dir_name: rgb(136,192,208), file_name: rgb(236,239,244),
    size: rgb(235,203,139), bar_ok: rgb(163,190,140), bar_warn: rgb(235,203,139), bar_hot: rgb(191,97,106),
    select_bg: rgb(59,66,82), accent: rgb(129,161,193), footer_fg: Color::DarkGray,
} }

fn night_owl() -> Theme { Theme {
    name: "Night Owl",
    fg: rgb(214,222,235), bg: rgb(1,22,39),
    dir_name: rgb(127,219,202), file_name: rgb(235,238,245),
    size: rgb(236,196,141), bar_ok: rgb(34,218,110), bar_warn: rgb(236,196,141), bar_hot: rgb(239,83,80),
    select_bg: rgb(2,31,53), accent: rgb(130,170,255), footer_fg: Color::DarkGray,
} }

fn solarized_dark() -> Theme { Theme {
    name: "Solarized Dark",
    fg: rgb(147,161,161), bg: rgb(0,43,54),
    dir_name: rgb(42,161,152), file_name: rgb(238,232,213),
    size: rgb(181,137,0), bar_ok: rgb(133,153,0), bar_warn: rgb(181,137,0), bar_hot: rgb(220,50,47),
    select_bg: rgb(7,54,66), accent: rgb(38,139,210), footer_fg: Color::DarkGray,
} }

fn solarized_light() -> Theme { Theme {
    name: "Solarized Light",
    fg: rgb(101,123,131), bg: rgb(253,246,227),
    dir_name: rgb(42,161,152), file_name: rgb(88,110,117),
    size: rgb(181,137,0), bar_ok: rgb(133,153,0), bar_warn: rgb(181,137,0), bar_hot: rgb(220,50,47),
    select_bg: rgb(238,232,213), accent: rgb(38,139,210), footer_fg: Color::Gray,
} }

fn github_dark() -> Theme { Theme {
    name: "GitHub Dark",
    fg: rgb(201,209,217), bg: rgb(13,17,23),
    dir_name: rgb(121,192,255), file_name: rgb(230,237,243),
    size: rgb(227,179,65), bar_ok: rgb(86,211,100), bar_warn: rgb(227,179,65), bar_hot: rgb(255,123,114),
    select_bg: rgb(33,38,45), accent: rgb(88,166,255), footer_fg: Color::DarkGray,
} }

fn github_light() -> Theme { Theme {
    name: "GitHub Light",
    fg: rgb(36,41,47), bg: rgb(255,255,255),
    dir_name: rgb(9,105,218), file_name: rgb(36,41,47),
    size: rgb(154,103,0), bar_ok: rgb(31,136,61), bar_warn: rgb(154,103,0), bar_hot: rgb(207,34,46),
    select_bg: rgb(234,238,242), accent: rgb(9,105,218), footer_fg: Color::Gray,
} }

fn ayu_dark() -> Theme { Theme {
    name: "Ayu Dark",
    fg: rgb(230,225,207), bg: rgb(15,20,25),
    dir_name: rgb(57,186,230), file_name: rgb(230,225,207),
    size: rgb(230,180,80), bar_ok: rgb(194,217,76), bar_warn: rgb(230,180,80), bar_hot: rgb(240,113,120),
    select_bg: rgb(32,39,46), accent: rgb(89,194,255), footer_fg: Color::DarkGray,
} }

fn ayu_mirage() -> Theme { Theme {
    name: "Ayu Mirage",
    fg: rgb(203,204,198), bg: rgb(31,36,48),
    dir_name: rgb(57,186,230), file_name: rgb(203,204,198),
    size: rgb(230,180,80), bar_ok: rgb(194,217,76), bar_warn: rgb(230,180,80), bar_hot: rgb(240,113,120),
    select_bg: rgb(45,51,64), accent: rgb(89,194,255), footer_fg: Color::DarkGray,
} }

fn ayu_light() -> Theme { Theme {
    name: "Ayu Light",
    fg: rgb(92,103,115), bg: rgb(250,250,250),
    dir_name: rgb(57,158,230), file_name: rgb(92,103,115),
    size: rgb(230,180,80), bar_ok: rgb(134,179,0), bar_warn: rgb(230,180,80), bar_hot: rgb(245,24,46),
    select_bg: rgb(235,239,245), accent: rgb(57,158,230), footer_fg: Color::Gray,
} }

fn material_theme() -> Theme { Theme {
    name: "Material Theme",
    fg: rgb(176,190,197), bg: rgb(38,50,56),
    dir_name: rgb(128,203,196), file_name: rgb(224,224,224),
    size: rgb(255,203,107), bar_ok: rgb(195,232,141), bar_warn: rgb(255,203,107), bar_hot: rgb(240,113,120),
    select_bg: rgb(55,71,79), accent: rgb(130,170,255), footer_fg: Color::DarkGray,
} }

fn material_palenight() -> Theme { Theme {
    name: "Material Palenight",
    fg: rgb(166,172,205), bg: rgb(41,45,62),
    dir_name: rgb(137,221,255), file_name: rgb(220,224,232),
    size: rgb(250,208,0), bar_ok: rgb(195,232,141), bar_warn: rgb(250,208,0), bar_hot: rgb(255,83,112),
    select_bg: rgb(68,71,90), accent: rgb(130,170,255), footer_fg: Color::DarkGray,
} }
