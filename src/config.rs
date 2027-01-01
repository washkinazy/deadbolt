use std::collections::HashSet;
use std::env;
use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use kdl::KdlDocument;
use serde::Deserialize;

const MAX_CONFIG_BYTES: u64 = 64 * 1024;
const DEFAULT_CLOCK_PLACEMENT: Placement = Placement::Top;
pub(crate) const DEFAULT_TIME_FORMAT: &str = "%H:%M";
pub(crate) const TWELVE_HOUR_TIME_FORMAT: &str = "%-I:%M %p";
pub(crate) const DEFAULT_DATE_FORMAT: &str = "%A, %B %-d";

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Placement {
    Top,
    #[default]
    Center,
    Bottom,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
enum LegacyClockFormat {
    #[serde(rename = "12h")]
    Twelve,
    #[default]
    #[serde(rename = "24h")]
    TwentyFour,
}

pub(crate) struct Appearance {
    pub(crate) placement: Placement,
    pub(crate) clock_placement: Placement,
    pub(crate) clock_font_size: Option<u16>,
    pub(crate) password_font_size: Option<u16>,
    pub(crate) time_format: String,
    pub(crate) date_format: String,
    pub(crate) wallpaper: Option<PathBuf>,
    pub(crate) wallpaper_dim: i64,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            placement: Placement::Center,
            clock_placement: DEFAULT_CLOCK_PLACEMENT,
            clock_font_size: None,
            password_font_size: None,
            time_format: DEFAULT_TIME_FORMAT.into(),
            date_format: DEFAULT_DATE_FORMAT.into(),
            wallpaper: None,
            wallpaper_dim: 0,
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct LegacyConfig {
    placement: Placement,
    clock_placement: Option<Placement>,
    clock_font_size: Option<u16>,
    password_font_size: Option<u16>,
    clock_format: LegacyClockFormat,
    wallpaper: String,
    wallpaper_dim: i64,
}

impl Appearance {
    pub(crate) fn load() -> Self {
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute());
        let config_root = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| home.as_ref().map(|path| path.join(".config")));
        let Some(config_root) = config_root else {
            return Self::default();
        };
        Self::load_from(&config_root.join("waytumbler"), home.as_deref())
    }

    fn load_from(config_dir: &Path, home: Option<&Path>) -> Self {
        if let Some(appearance) = read_config(&config_dir.join("config.kdl"))
            .and_then(|text| Self::parse_kdl(&text, config_dir, home))
        {
            return appearance;
        }

        let Some(config) = read_config(&config_dir.join("config.toml"))
            .and_then(|text| toml::from_str::<LegacyConfig>(&text).ok())
        else {
            return Self::default();
        };
        Self {
            placement: config.placement,
            clock_placement: config.clock_placement.unwrap_or(DEFAULT_CLOCK_PLACEMENT),
            clock_font_size: config.clock_font_size,
            password_font_size: config.password_font_size,
            time_format: match config.clock_format {
                LegacyClockFormat::Twelve => TWELVE_HOUR_TIME_FORMAT.into(),
                LegacyClockFormat::TwentyFour => DEFAULT_TIME_FORMAT.into(),
            },
            wallpaper: resolve_path(&config.wallpaper, config_dir, home),
            wallpaper_dim: config.wallpaper_dim,
            ..Self::default()
        }
    }

    fn parse_kdl(text: &str, config_dir: &Path, home: Option<&Path>) -> Option<Self> {
        let doc = KdlDocument::parse_v2(text).ok()?;
        let mut settings = Self::default();
        let mut seen_sections = HashSet::new();
        for section in doc.nodes() {
            let name = section.name().value();
            if !matches!(name, "date" | "prompt" | "wallpaper")
                || !seen_sections.insert(name)
                || section.ty().is_some()
                || !section.entries().is_empty()
            {
                return None;
            }
            let mut seen_settings = HashSet::new();
            for node in section.children()?.nodes() {
                let key = node.name().value();
                let [entry] = node.entries() else {
                    return None;
                };
                if !seen_settings.insert(key)
                    || node.ty().is_some()
                    || node.children().is_some()
                    || entry.name().is_some()
                    || entry.ty().is_some()
                {
                    return None;
                }
                let value = entry.value();
                match (name, key) {
                    ("date", "placement") => {
                        settings.clock_placement = parse_placement(value.as_string()?)?;
                    }
                    ("date", "time-format") => {
                        settings.time_format = match value.as_string()? {
                            "12h" => TWELVE_HOUR_TIME_FORMAT,
                            "24h" => DEFAULT_TIME_FORMAT,
                            custom => custom,
                        }
                        .into();
                    }
                    ("date", "date-format") => settings.date_format = value.as_string()?.into(),
                    ("date", "font-size") => {
                        settings.clock_font_size = Some(u16::try_from(value.as_integer()?).ok()?);
                    }
                    ("prompt", "placement") => {
                        settings.placement = parse_placement(value.as_string()?)?;
                    }
                    ("prompt", "font-size") => {
                        settings.password_font_size =
                            Some(u16::try_from(value.as_integer()?).ok()?);
                    }
                    ("wallpaper", "image") => {
                        settings.wallpaper = resolve_path(value.as_string()?, config_dir, home);
                    }
                    ("wallpaper", "dim") => {
                        settings.wallpaper_dim = i64::try_from(value.as_integer()?).ok()?;
                    }
                    _ => return None,
                }
            }
        }
        Some(settings)
    }
}

fn parse_placement(value: &str) -> Option<Placement> {
    match value {
        "top" => Some(Placement::Top),
        "center" => Some(Placement::Center),
        "bottom" => Some(Placement::Bottom),
        _ => None,
    }
}

fn resolve_path(value: &str, config_dir: &Path, home: Option<&Path>) -> Option<PathBuf> {
    if value.is_empty() {
        return None;
    }
    if value == "~" {
        return home.map(Path::to_path_buf);
    }
    if let Some(relative) = value.strip_prefix("~/") {
        return home.map(|home| home.join(relative.trim_start_matches('/')));
    }
    Some(config_dir.join(value))
}

fn read_config(path: &Path) -> Option<String> {
    // Open in nonblocking mode in case a configuration path points to a FIFO.
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(path)
        .ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > MAX_CONFIG_BYTES {
        return None;
    }

    let mut text = String::new();
    file.take(MAX_CONFIG_BYTES + 1)
        .read_to_string(&mut text)
        .ok()?;
    if text.len() as u64 > MAX_CONFIG_BYTES {
        return None;
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn bundled_config_uses_defaults() {
        let directory = tempfile::tempdir().unwrap();
        let config_dir = directory.path();
        fs::write(
            config_dir.join("config.kdl"),
            include_str!("../config.example.kdl"),
        )
        .unwrap();

        let configured = Appearance::load_from(config_dir, None);
        let default = Appearance::default();
        assert_eq!(configured.placement, default.placement);
        assert_eq!(configured.clock_placement, Placement::Top);
        assert_eq!(configured.clock_font_size, None);
        assert_eq!(configured.password_font_size, None);
        assert_eq!(configured.time_format, default.time_format);
        assert_eq!(configured.date_format, default.date_format);
        assert_eq!(configured.wallpaper, None);
        assert_eq!(configured.wallpaper_dim, 0);
    }

    #[test]
    fn legacy_appearance_config_keeps_layout_and_wallpaper() {
        let directory = tempfile::tempdir().unwrap();
        let config_dir = directory.path();
        let home = config_dir.join("home");
        let contents = r##"
placement = "bottom"
clock_format = "12h"
wallpaper = "~/Pictures/wallpaper.png"
wallpaper_dim = 20
font = "Inter"
theme = "themes/nord.toml"

[colors]
accent = "#ABCDEF"

[password]
corner_radius = 6
"##;
        let config_file = config_dir.join("config.toml");
        fs::write(&config_file, contents).unwrap();

        let configured = Appearance::load_from(config_dir, Some(&home));
        assert_eq!(configured.placement, Placement::Bottom);
        assert_eq!(configured.clock_placement, Placement::Top);
        assert_eq!(configured.time_format, TWELVE_HOUR_TIME_FORMAT);
        assert_eq!(configured.wallpaper_dim, 20);
        assert_eq!(
            configured.wallpaper,
            Some(home.join("Pictures/wallpaper.png"))
        );

        let updated = contents
            .replace("~/Pictures/", "pictures/")
            .replace(
                "clock_format",
                "clock_placement = \"center\"\nclock_font_size = 36\npassword_font_size = 16\nclock_format",
            );
        fs::write(&config_file, updated).unwrap();
        let configured = Appearance::load_from(config_dir, Some(&home));
        assert_eq!(configured.placement, Placement::Bottom);
        assert_eq!(configured.clock_placement, Placement::Center);
        assert_eq!(configured.clock_font_size, Some(36));
        assert_eq!(configured.password_font_size, Some(16));
        assert_eq!(
            configured.wallpaper,
            Some(config_dir.join("pictures/wallpaper.png"))
        );
    }
    #[test]
    fn kdl_controls_each_section_and_takes_priority_over_toml() {
        let directory = tempfile::tempdir().unwrap();
        let config_dir = directory.path();
        fs::write(config_dir.join("config.toml"), "placement = \"top\"").unwrap();
        let canonical = config_dir.join("config.kdl");
        fs::write(
            &canonical,
            r#"
date {
    placement "center"
    time-format "%H:%M:%S"
    date-format "%Y-%m-%d"
    font-size 36
}
prompt {
    placement "bottom"
    font-size 16
}
wallpaper {
    image "pictures/wallpaper.png"
    dim 25
}
"#,
        )
        .unwrap();

        let configured = Appearance::load_from(config_dir, None);
        assert_eq!(configured.placement, Placement::Bottom);
        assert_eq!(configured.clock_placement, Placement::Center);
        assert_eq!(configured.time_format, "%H:%M:%S");
        assert_eq!(configured.date_format, "%Y-%m-%d");
        assert_eq!(configured.clock_font_size, Some(36));
        assert_eq!(configured.password_font_size, Some(16));
        assert_eq!(configured.wallpaper_dim, 25);
        assert_eq!(
            configured.wallpaper,
            Some(config_dir.join("pictures/wallpaper.png"))
        );

        fs::write(&canonical, "prompt { placement \"unknown\"; }").unwrap();
        assert_eq!(
            Appearance::load_from(config_dir, None).placement,
            Placement::Top
        );
    }
}
