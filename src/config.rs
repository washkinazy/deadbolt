use std::env;
use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use serde::Deserialize;

const MAX_CONFIG_BYTES: u64 = 64 * 1024;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Placement {
    Top,
    #[default]
    Center,
    Bottom,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub(crate) enum ClockFormat {
    #[serde(rename = "12h")]
    Twelve,
    #[default]
    #[serde(rename = "24h")]
    TwentyFour,
}

#[derive(Default)]
pub(crate) struct Appearance {
    pub(crate) placement: Placement,
    pub(crate) clock_format: ClockFormat,
    pub(crate) wallpaper: Option<PathBuf>,
    pub(crate) wallpaper_dim: i64,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ConfigFile {
    placement: Placement,
    clock_format: ClockFormat,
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
        let config = read_config(&config_dir.join("config.toml")).unwrap_or_default();
        Self {
            placement: config.placement,
            clock_format: config.clock_format,
            wallpaper: resolve_path(&config.wallpaper, config_dir, home),
            wallpaper_dim: config.wallpaper_dim,
        }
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

fn read_config(path: &Path) -> Option<ConfigFile> {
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
    toml::from_str(&text).ok()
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
            config_dir.join("config.toml"),
            include_str!("../config.example.toml"),
        )
        .unwrap();

        let configured = Appearance::load_from(config_dir, None);
        let default = Appearance::default();
        assert_eq!(configured.placement, default.placement);
        assert_eq!(configured.clock_format, default.clock_format);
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
        assert_eq!(configured.clock_format, ClockFormat::Twelve);
        assert_eq!(configured.wallpaper_dim, 20);
        assert_eq!(
            configured.wallpaper,
            Some(home.join("Pictures/wallpaper.png"))
        );

        fs::write(&config_file, contents.replace("~/Pictures/", "pictures/")).unwrap();
        assert_eq!(
            Appearance::load_from(config_dir, Some(&home)).wallpaper,
            Some(config_dir.join("pictures/wallpaper.png"))
        );
    }
}
