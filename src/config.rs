//! The configuration file: `$XDG_CONFIG_HOME/prism-lock/config.toml` (else
//! `~/.config/prism-lock/config.toml`), or the file given with `--config`.
//!
//! A lock screen must lock even with a broken configuration: a file that cannot be read or
//! parsed is reported on stderr and the defaults are used. `--check-config` reports the same
//! problems from a terminal.

use serde::Deserialize;
use std::path::{Path, PathBuf};

/// The commented example, also printed by `--print-config`.
pub const EXAMPLE: &str = include_str!("../docs/config.example.toml");

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Design id: classic, stencil, sentence, aperture, tide, ink, rings, fireflies, halftone, slits.
    pub theme: String,
    /// "left", "center" or "right": where the clock, date and password field sit. Classic has
    /// no centred layout and uses "left" for "center".
    pub alignment: String,
    /// Picture behind the design. Empty: the background colour only.
    pub wallpaper: String,
    /// Font family of every text (Classic and most designs).
    pub font: String,
    /// 24-hour clock instead of 12-hour.
    pub clock_24h: bool,
    /// Show SHUTDOWN, REBOOT and the session name.
    pub session_controls: bool,
    /// Commands the SHUTDOWN and REBOOT buttons run.
    pub shutdown_command: Vec<String>,
    pub reboot_command: Vec<String>,
    /// Seconds without input before an open password field closes and is cleared.
    pub idle_clear_secs: u64,
    pub colors: Colors,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Colors {
    /// A JSON file with matugen-style colour names (`primary`, `on_primary_container`, ...),
    /// read every time the screen locks. The single colours below override it.
    pub palette: String,
    pub foreground: Option<String>,
    pub accent: Option<String>,
    pub error: Option<String>,
    pub outline: Option<String>,
    pub background: Option<String>,
    pub container: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            theme: "classic".into(),
            alignment: "left".into(),
            wallpaper: String::new(),
            font: "Inter".into(),
            clock_24h: false,
            session_controls: true,
            shutdown_command: vec!["systemctl".into(), "poweroff".into()],
            reboot_command: vec!["systemctl".into(), "reboot".into()],
            idle_clear_secs: 15,
            colors: Colors::default(),
        }
    }
}

const KEYS: &[&str] = &[
    "theme",
    "alignment",
    "wallpaper",
    "font",
    "clock_24h",
    "session_controls",
    "shutdown_command",
    "reboot_command",
    "idle_clear_secs",
    "colors",
];
const COLOR_KEYS: &[&str] = &["palette", "foreground", "accent", "error", "outline", "background", "container"];
/// `alignment = "center"` with the classic theme (reported, then the left side is used).
pub const CENTER_ON_CLASSIC: &str = "alignment \"center\" does not apply to the classic theme; it uses \"left\"";
pub const THEMES: &[&str] = &["classic", "stencil", "sentence", "aperture", "tide", "ink", "rings", "fireflies", "halftone", "slits"];

/// The resolved colours the designs draw with (hex strings).
#[derive(Debug, Clone)]
pub struct Palette {
    pub foreground: String,
    pub accent: String,
    pub error: String,
    pub outline: String,
    pub background: String,
    pub container: String,
}

impl Default for Palette {
    fn default() -> Self {
        Palette {
            foreground: "#bee9ff".into(),
            accent: "#8bd0f0".into(),
            error: "#ffb4ab".into(),
            outline: "#40484c".into(),
            background: "#0f1417".into(),
            container: "#004d64".into(),
        }
    }
}

pub fn default_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".config"));
    base.join("prism-lock").join("config.toml")
}

/// `~/` at the start of a path is the home folder.
pub fn expand(path: &str) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(rest),
        None => PathBuf::from(path),
    }
}

impl Config {
    /// Load `path` (or the default file). Returns the configuration and the problems found;
    /// a missing default file is not a problem.
    pub fn load(path: Option<&Path>) -> (Config, Vec<String>) {
        let (path, explicit) = match path {
            Some(p) => (p.to_path_buf(), true),
            None => (default_path(), false),
        };
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !explicit => return (Config::default(), Vec::new()),
            Err(e) => return (Config::default(), vec![format!("{}: {e}", path.display())]),
        };
        let (cfg, mut problems) = Config::parse(&text);
        for p in problems.iter_mut() {
            *p = format!("{}: {p}", path.display());
        }
        (cfg, problems)
    }

    /// Parse the file's text. Unknown keys are reported and skipped; a value of the wrong type
    /// makes the whole file fall back to the defaults (reported).
    pub fn parse(text: &str) -> (Config, Vec<String>) {
        let mut problems = Vec::new();
        let table: toml::Table = match toml::from_str(text) {
            Ok(t) => t,
            Err(e) => return (Config::default(), vec![format!("not valid TOML, using the defaults: {}", e.message())]),
        };
        for key in table.keys().filter(|k| !KEYS.contains(&k.as_str())) {
            problems.push(format!("unknown key '{key}'"));
        }
        if let Some(toml::Value::Table(colors)) = table.get("colors") {
            for key in colors.keys().filter(|k| !COLOR_KEYS.contains(&k.as_str())) {
                problems.push(format!("unknown key 'colors.{key}'"));
            }
        }
        let cfg: Config = match toml::Value::Table(table).try_into() {
            Ok(c) => c,
            Err(e) => {
                problems.push(format!("{}; using the defaults", e.message()));
                return (Config::default(), problems);
            }
        };
        if !THEMES.contains(&cfg.theme.as_str()) {
            problems.push(format!("unknown theme '{}' (one of: {}); using classic", cfg.theme, THEMES.join(", ")));
        }
        if !matches!(cfg.alignment.as_str(), "left" | "center" | "right") {
            problems.push(format!("alignment is \"left\", \"center\" or \"right\", not '{}'", cfg.alignment));
        } else if cfg.alignment == "center" && cfg.theme == "classic" {
            problems.push(CENTER_ON_CLASSIC.into());
        }
        if !cfg.wallpaper.is_empty() && !expand(&cfg.wallpaper).is_file() {
            problems.push(format!("wallpaper '{}' is not a file", cfg.wallpaper));
        }
        if cfg.shutdown_command.is_empty() || cfg.reboot_command.is_empty() {
            problems.push("shutdown_command and reboot_command need at least the program".into());
        }
        let mut colors = vec![
            ("foreground", &cfg.colors.foreground),
            ("accent", &cfg.colors.accent),
            ("error", &cfg.colors.error),
            ("outline", &cfg.colors.outline),
            ("background", &cfg.colors.background),
            ("container", &cfg.colors.container),
        ];
        colors.retain(|(_, v)| v.as_deref().is_some_and(|v| !is_hex(v)));
        for (name, v) in colors {
            problems.push(format!("colors.{name} '{}' is not a #rrggbb colour", v.as_deref().unwrap_or_default()));
        }
        if !cfg.colors.palette.is_empty() {
            if let Err(e) = read_palette(&expand(&cfg.colors.palette)) {
                problems.push(format!("colors.palette: {e}"));
            }
        }
        (cfg, problems)
    }

    /// The colours: defaults, then the palette file, then the single colours.
    pub fn palette(&self) -> Palette {
        let mut p = Palette::default();
        if !self.colors.palette.is_empty() {
            match read_palette(&expand(&self.colors.palette)) {
                Ok(file) => p = file,
                Err(e) => eprintln!("[prism-lock] colors.palette: {e}"),
            }
        }
        let c = &self.colors;
        for (slot, v) in [
            (&mut p.foreground, &c.foreground),
            (&mut p.accent, &c.accent),
            (&mut p.error, &c.error),
            (&mut p.outline, &c.outline),
            (&mut p.background, &c.background),
            (&mut p.container, &c.container),
        ] {
            if let Some(v) = v.as_deref().filter(|v| is_hex(v)) {
                *slot = v.to_string();
            }
        }
        p
    }
}

fn is_hex(v: &str) -> bool {
    let h = v.trim_start_matches('#');
    v.starts_with('#') && matches!(h.len(), 6 | 8) && h.chars().all(|c| c.is_ascii_hexdigit())
}

/// A matugen-style palette: a JSON object of colour names, flat or under `colors.dark`
/// (matugen's own JSON export). Names missing from it keep their defaults.
fn read_palette(path: &Path) -> Result<Palette, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let obj = json.pointer("/colors/dark").unwrap_or(&json);
    let obj = obj.as_object().ok_or_else(|| format!("{}: not a JSON object of colours", path.display()))?;
    let get = |name: &str| {
        obj.get(name).and_then(|v| v.as_str().or_else(|| v.get("default")?.get("hex")?.as_str()).or_else(|| v.get("hex")?.as_str())).filter(|v| is_hex(v)).map(str::to_string)
    };
    let mut p = Palette::default();
    for (slot, name) in [
        (&mut p.foreground, "on_primary_container"),
        (&mut p.accent, "primary"),
        (&mut p.error, "error"),
        (&mut p.outline, "outline_variant"),
        (&mut p.background, "background"),
        (&mut p.container, "primary_container"),
    ] {
        if let Some(v) = get(name) {
            *slot = v;
        }
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_parses_without_problems() {
        let (cfg, problems) = Config::parse(EXAMPLE);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(cfg.theme, "classic");
    }

    #[test]
    fn empty_file_is_the_defaults() {
        let (cfg, problems) = Config::parse("");
        assert!(problems.is_empty());
        assert!(cfg.session_controls && cfg.idle_clear_secs == 15);
    }

    #[test]
    fn typos_are_reported_and_skipped() {
        let (cfg, problems) = Config::parse("theem = \"tide\"\ntheme = \"ink\"\n[colors]\naccnt = \"#ffffff\"\n");
        assert_eq!(cfg.theme, "ink");
        assert_eq!(problems.len(), 2, "{problems:?}");
    }

    #[test]
    fn center_is_for_every_design_but_classic() {
        assert!(Config::parse("theme = \"ink\"\nalignment = \"center\"\n").1.is_empty());
        assert_eq!(Config::parse("alignment = \"center\"\n").1.len(), 1);
        assert_eq!(Config::parse("alignment = \"middle\"\n").1.len(), 1);
    }

    #[test]
    fn wrong_types_fall_back_to_defaults() {
        let (cfg, problems) = Config::parse("clock_24h = \"yes\"\ntheme = \"ink\"\n");
        assert_eq!(cfg.theme, "classic");
        assert_eq!(problems.len(), 1);
    }

    #[test]
    fn single_colours_override_and_bad_ones_are_ignored() {
        let (cfg, problems) = Config::parse("[colors]\naccent = \"#ff0000\"\nerror = \"red\"\n");
        assert_eq!(problems.len(), 1);
        let p = cfg.palette();
        assert_eq!(p.accent, "#ff0000");
        assert_eq!(p.error, Palette::default().error);
    }

    #[test]
    fn matugen_palettes_flat_and_nested() {
        let dir = std::env::temp_dir().join(format!("prism-lock-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let flat = dir.join("flat.json");
        std::fs::write(&flat, r##"{"primary": "#112233", "background": "#000000"}"##).unwrap();
        let p = read_palette(&flat).unwrap();
        assert_eq!((p.accent.as_str(), p.background.as_str()), ("#112233", "#000000"));
        let nested = dir.join("nested.json");
        std::fs::write(&nested, r##"{"colors": {"dark": {"primary": "#445566"}}}"##).unwrap();
        assert_eq!(read_palette(&nested).unwrap().accent, "#445566");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
