use std::env;
use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer};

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
    pub(crate) font: Option<String>,
    pub(crate) theme: Option<Theme>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ConfigFile {
    placement: Placement,
    clock_format: ClockFormat,
    wallpaper: String,
    theme: String,
    font: String,
    #[serde(flatten)]
    inline_theme: InlineTheme,
}

#[derive(Default, Deserialize)]
struct InlineTheme {
    colors: Option<Colors>,
    password: Option<Password>,
}

impl InlineTheme {
    fn into_theme(self) -> Option<ThemeFile> {
        if self.colors.is_none() && self.password.is_none() {
            return None;
        }
        Some(ThemeFile {
            colors: self.colors.unwrap_or_default(),
            password: self.password.unwrap_or_default(),
        })
    }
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
        Self::load_from(&config_root.join("deadbolt"), home.as_deref())
    }

    fn load_from(config_dir: &Path, home: Option<&Path>) -> Self {
        let config = read_toml::<ConfigFile>(&config_dir.join("config.toml")).unwrap_or_default();
        let theme = resolve_path(&config.theme, config_dir, home)
            .and_then(|path| read_toml::<ThemeFile>(&path))
            .or_else(|| config.inline_theme.into_theme())
            .map(Theme::from);
        let font = config.font.trim();
        Self {
            placement: config.placement,
            clock_format: config.clock_format,
            wallpaper: resolve_path(&config.wallpaper, config_dir, home),
            font: (!font.is_empty() && !font.contains('\0')).then(|| font.to_owned()),
            theme,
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

fn read_toml<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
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

#[derive(Debug, PartialEq)]
pub(crate) struct Theme {
    pub(crate) background: [u8; 4],
    pub(crate) card: [u8; 4],
    pub(crate) text: [u8; 4],
    pub(crate) muted_text: [u8; 4],
    pub(crate) accent: [u8; 4],
    pub(crate) password_background: [u8; 4],
    pub(crate) error: [u8; 4],
    pub(crate) corner_radius: f32,
}

impl Default for Theme {
    fn default() -> Self {
        ThemeFile::default().into()
    }
}

impl From<ThemeFile> for Theme {
    fn from(file: ThemeFile) -> Self {
        Self {
            background: file.colors.background.0,
            card: file.colors.card.0,
            text: file.colors.text.0,
            muted_text: file.colors.muted_text.0,
            accent: file.colors.accent.0,
            password_background: file.colors.password_background.0,
            error: file.colors.error.0,
            corner_radius: file.password.corner_radius,
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ThemeFile {
    colors: Colors,
    password: Password,
}

#[derive(Deserialize)]
#[serde(default)]
struct Colors {
    background: Color,
    card: Color,
    text: Color,
    muted_text: Color,
    accent: Color,
    password_background: Color,
    error: Color,
}

impl Default for Colors {
    fn default() -> Self {
        Self {
            background: Color([0x2e, 0x34, 0x40, 255]),
            card: Color([0x3b, 0x42, 0x52, 255]),
            text: Color([0xec, 0xef, 0xf4, 255]),
            muted_text: Color([0xd8, 0xde, 0xe9, 255]),
            accent: Color([0x88, 0xc0, 0xd0, 255]),
            password_background: Color([0x2e, 0x34, 0x40, 255]),
            error: Color([0xbf, 0x61, 0x6a, 255]),
        }
    }
}

struct Color([u8; 4]);

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        let rgb = value
            .strip_prefix('#')
            .filter(|value| value.len() == 6 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .ok_or_else(|| serde::de::Error::custom("expected a color in #RRGGBB format"))?;
        let red = u8::from_str_radix(&rgb[0..2], 16).map_err(serde::de::Error::custom)?;
        let green = u8::from_str_radix(&rgb[2..4], 16).map_err(serde::de::Error::custom)?;
        let blue = u8::from_str_radix(&rgb[4..6], 16).map_err(serde::de::Error::custom)?;
        Ok(Self([red, green, blue, 255]))
    }
}

#[derive(Deserialize)]
#[serde(default)]
struct Password {
    #[serde(deserialize_with = "corner_radius")]
    corner_radius: f32,
}

impl Default for Password {
    fn default() -> Self {
        Self {
            corner_radius: 10.0,
        }
    }
}

fn corner_radius<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f32, D::Error> {
    let radius = f32::deserialize(deserializer)?;
    if (0.0..=32.0).contains(&radius) {
        Ok(radius)
    } else {
        Err(serde::de::Error::custom(
            "expected a password corner radius from 0 to 32",
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn malformed_font_falls_back_to_the_system_font() {
        let directory = tempfile::tempdir().unwrap();
        fs::write(
            directory.path().join("config.toml"),
            r#"font = "bad\u0000font""#,
        )
        .unwrap();
        assert!(Appearance::load_from(directory.path(), None).font.is_none());
    }

    #[test]
    fn example_uses_system_gtk_and_bundled_nord_is_available() {
        let directory = tempfile::tempdir().unwrap();
        let config_dir = directory.path();
        fs::write(
            config_dir.join("config.toml"),
            include_str!("../config.example.toml"),
        )
        .unwrap();
        fs::create_dir(config_dir.join("themes")).unwrap();
        fs::write(
            config_dir.join("themes/nord.toml"),
            include_str!("../themes/nord.toml"),
        )
        .unwrap();

        let installed_config: ConfigFile = read_toml(&config_dir.join("config.toml")).unwrap();
        assert!(installed_config.theme.is_empty());
        let exported_nord = read_toml::<ThemeFile>(&config_dir.join("themes/nord.toml")).unwrap();
        assert_eq!(Theme::from(exported_nord), Theme::default());

        let configured = Appearance::load_from(config_dir, None);
        let default = Appearance::default();
        assert_eq!(configured.placement, default.placement);
        assert_eq!(configured.clock_format, default.clock_format);
        assert_eq!(configured.wallpaper, None);
        assert_eq!(configured.font, None);
        assert!(configured.theme.is_none());
        fs::write(config_dir.join("config.toml"), "theme = 'themes/nord.toml'").unwrap();
        assert_eq!(
            Appearance::load_from(config_dir, None).theme,
            Some(Theme::default())
        );
    }

    #[test]
    fn appearance_resolves_home_and_relative_paths() {
        let directory = tempfile::tempdir().unwrap();
        let config_dir = directory.path();
        let home = config_dir.join("home");
        fs::write(
            config_dir.join("config.toml"),
            r##"
placement = "bottom"
clock_format = "12h"
wallpaper = "~/Pictures/wallpaper.png"
font = "Inter"
theme = "accent.toml"

[colors]
accent = "#ABCDEF"
"##,
        )
        .unwrap();
        fs::write(
            config_dir.join("accent.toml"),
            "[colors]\naccent = \"#123456\"\n[password]\ncorner_radius = 6",
        )
        .unwrap();

        let configured = Appearance::load_from(config_dir, Some(&home));
        assert_eq!(configured.placement, Placement::Bottom);
        assert_eq!(configured.clock_format, ClockFormat::Twelve);
        assert_eq!(
            configured.wallpaper,
            Some(home.join("Pictures/wallpaper.png"))
        );
        assert_eq!(configured.font.as_deref(), Some("Inter"));
        let theme = configured.theme.expect("imported theme");
        assert_eq!(theme.accent, [0x12, 0x34, 0x56, 255]);
        assert_eq!(theme.corner_radius, 6.0);
        assert_eq!(theme.background, Theme::default().background);
    }

    #[test]
    fn invalid_import_falls_back_to_inline_theme() {
        let directory = tempfile::tempdir().unwrap();
        let config_dir = directory.path();
        fs::write(
            config_dir.join("config.toml"),
            "placement = \"top\"\ntheme = \"bad.toml\"\n[colors]\naccent = \"#ABCDEF\"",
        )
        .unwrap();
        fs::write(config_dir.join("bad.toml"), "[colors]\naccent = \"#é0123\"").unwrap();

        let configured = Appearance::load_from(config_dir, None);
        assert_eq!(configured.placement, Placement::Top);
        let theme = configured.theme.expect("inline theme");
        assert_eq!(theme.accent, [0xab, 0xcd, 0xef, 255]);
        assert_eq!(theme.background, Theme::default().background);

        fs::write(config_dir.join("config.toml"), "theme = 'bad.toml'").unwrap();
        assert!(Appearance::load_from(config_dir, None).theme.is_none());
    }
}
