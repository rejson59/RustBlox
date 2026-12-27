//! The handful of settings worth remembering between runs.
//!
//! Deliberately tiny and deliberately boring: a `key = value` text file in the platform's config
//! directory, parsed forgivingly, written atomically-ish (write, then rename). Nothing here can
//! break the client — an unreadable or nonsense file simply means the defaults.
//!
//! What is stored is only what a person would be annoyed to set twice: whether the welcome card
//! has been seen, which tab was open last, the `--player` command used for the hand-off, and the
//! handful of switches the Settings page offers.

use std::path::PathBuf;

use rustblox_core::{Error, Result};

/// The settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// Whether the one-time welcome card has been dismissed.
    pub welcome_seen: bool,
    /// The tab to open next time, as `--page` spells it ("home", "discover", …).
    pub last_tab: String,
    /// The command that opens `roblox://` links, when `--player` is not given.
    pub player: Option<String>,
    /// Games launched from the client, newest first, as `(place_id, name)`.
    pub recent: Vec<(u64, String)>,
    /// Whether thumbnails are downloaded, or `None` for the default (on).
    pub icons: Option<bool>,
    /// Whether the viewport starts with shading on, or `None` for the default (on).
    pub shading: Option<bool>,
    /// Whether the viewport starts with the checkerboard texture on, or `None` (off).
    pub texture: Option<bool>,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            welcome_seen: false,
            last_tab: "home".to_string(),
            player: None,
            recent: Vec::new(),
            icons: None,
            shading: None,
            texture: None,
        }
    }
}

impl Config {
    /// Reads a settings file, ignoring anything it does not understand.
    pub fn parse(text: &str) -> Config {
        let mut config = Config::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = match line.split_once('=') {
                Some(pair) => pair,
                None => continue,
            };
            let key = key.trim().to_lowercase();
            let value = value.trim();
            match key.as_str() {
                "welcome_seen" => config.welcome_seen = matches!(value, "true" | "yes" | "1"),
                "last_tab" if !value.is_empty() => config.last_tab = value.to_lowercase(),
                "player" if !value.is_empty() => config.player = Some(value.to_string()),
                "recent" => config.recent = parse_recent(value),
                "icons" => config.icons = parse_flag(value),
                "shading" => config.shading = parse_flag(value),
                "texture" => config.texture = parse_flag(value),
                _ => {}
            }
        }
        config
    }

    /// Writes the settings back out, in the same format [`Config::parse`] reads.
    pub fn render(&self) -> String {
        let mut text = String::new();
        text.push_str("# RustBlox client settings — safe to edit or delete\n");
        text.push_str(&format!("welcome_seen = {}\n", self.welcome_seen));
        text.push_str(&format!("last_tab = {}\n", self.last_tab));
        if let Some(player) = &self.player {
            text.push_str(&format!("player = {}\n", player));
        }
        for (key, value) in [
            ("icons", self.icons),
            ("shading", self.shading),
            ("texture", self.texture),
        ] {
            if let Some(value) = value {
                text.push_str(&format!("{} = {}\n", key, if value { "on" } else { "off" }));
            }
        }
        if !self.recent.is_empty() {
            let items: Vec<String> = self
                .recent
                .iter()
                .map(|(place_id, name)| format!("{}:{}", place_id, name.replace('|', "/")))
                .collect();
            text.push_str(&format!("recent = {}\n", items.join("|")));
        }
        text
    }

    /// Where the file lives: `$RUSTBLOX_CONFIG`, or the platform's config directory.
    pub fn path() -> Option<PathBuf> {
        if let Some(path) = std::env::var_os("RUSTBLOX_CONFIG") {
            if !path.is_empty() {
                return Some(PathBuf::from(path));
            }
        }
        let home = std::env::var_os("HOME").map(PathBuf::from);
        if cfg!(target_os = "windows") {
            let base = std::env::var_os("APPDATA").map(PathBuf::from).or(home)?;
            return Some(base.join("RustBlox").join("client.conf"));
        }
        if cfg!(target_os = "macos") {
            let base = home?;
            return Some(
                base.join("Library")
                    .join("Application Support")
                    .join("RustBlox")
                    .join("client.conf"),
            );
        }
        if let Some(base) = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from) {
            if !base.is_empty() {
                return Some(base.join("rustblox").join("client.conf"));
            }
        }
        Some(home?.join(".config").join("rustblox").join("client.conf"))
    }

    /// Loads the settings, defaulting to [`Config::default`] for anything that goes wrong.
    pub fn load() -> Config {
        match Config::path() {
            Some(path) => match std::fs::read_to_string(&path) {
                Ok(text) => Config::parse(&text),
                Err(_) => Config::default(),
            },
            None => Config::default(),
        }
    }

    /// Saves the settings, creating the directory if it is missing.
    pub fn save(&self) -> Result<()> {
        let path = Config::path()
            .ok_or_else(|| Error::new("no config directory on this system"))?;
        if let Some(directory) = path.parent() {
            std::fs::create_dir_all(directory)
                .map_err(|error| Error::new(format!("creating {}: {}", directory.display(), error)))?;
        }
        // Write next to it first, so an interrupted save cannot leave half a file behind.
        let temporary = path.with_extension("conf.new");
        std::fs::write(&temporary, self.render())
            .map_err(|error| Error::new(format!("writing {}: {}", temporary.display(), error)))?;
        std::fs::rename(&temporary, &path)
            .map_err(|error| Error::new(format!("saving {}: {}", path.display(), error)))?;
        Ok(())
    }
}

/// Reads an on/off switch, returning `None` for anything that is neither.
fn parse_flag(value: &str) -> Option<bool> {
    match value.trim().to_lowercase().as_str() {
        "on" | "true" | "yes" | "1" => Some(true),
        "off" | "false" | "no" | "0" => Some(false),
        _ => None,
    }
}

/// Reads the `recent` line: `placeId:name|placeId:name`, newest first.
fn parse_recent(value: &str) -> Vec<(u64, String)> {
    value
        .split('|')
        .filter_map(|item| {
            let (place_id, name) = item.split_once(':')?;
            let place_id = place_id.trim().parse::<u64>().ok()?;
            let name = name.trim();
            if name.is_empty() {
                return None;
            }
            Some((place_id, name.to_string()))
        })
        .take(8)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_file_is_the_defaults() {
        assert_eq!(Config::parse(""), Config::default());
        assert_eq!(Config::parse("# only a comment\n\n"), Config::default());
    }

    #[test]
    fn every_key_round_trips() {
        let config = Config {
            welcome_seen: true,
            last_tab: "friends".to_string(),
            player: Some("sober".to_string()),
            recent: Vec::new(),
            icons: Some(false),
            shading: Some(true),
            texture: Some(false),
        };
        let text = config.render();
        assert_eq!(Config::parse(&text), config);
        assert!(text.contains("player = sober"));
        assert!(text.contains("icons = off"));
        assert!(text.contains("shading = on"));
    }

    #[test]
    fn recently_played_games_round_trip_in_order() {
        let config = Config {
            recent: vec![
                (920587237, "Island".to_string()),
                (1234, "Racing: the sequel".to_string()),
            ],
            ..Config::default()
        };
        let text = config.render();
        assert!(text.contains("recent = 920587237:Island|1234:Racing: the sequel"));
        assert_eq!(Config::parse(&text).recent, config.recent);
    }

    #[test]
    fn a_broken_recent_line_loses_only_the_broken_entries() {
        let config = Config::parse("recent = 42:Island|nope:Bad||7:Also|9:\n");
        assert_eq!(config.recent.len(), 2);
        assert_eq!(config.recent[0], (42, "Island".to_string()));
        assert_eq!(config.recent[1], (7, "Also".to_string()));
    }

    #[test]
    fn rubbish_values_are_ignored_instead_of_panicking() {
        let config = Config::parse("welcome_seen = maybe\nlast_tab =\nplayer =\nunknown = 12\n=");
        assert!(!config.welcome_seen);
        assert_eq!(config.last_tab, "home");
        assert_eq!(config.player, None);
    }

    #[test]
    fn the_tab_name_is_lower_cased_and_spaces_are_trimmed() {
        let config = Config::parse("  Last_Tab =  Discover  \n  welcome_seen=yes\n");
        assert_eq!(config.last_tab, "discover");
        assert!(config.welcome_seen);
    }

    #[test]
    fn the_switches_are_optional_and_round_trip_as_on_off() {
        // Absent means "the default", so a settings file written by an older client still works.
        assert_eq!(Config::parse("").icons, None);
        assert_eq!(Config::parse("icons = on").icons, Some(true));
        assert_eq!(Config::parse("icons = OFF").icons, Some(false));
        assert_eq!(Config::parse("icons = maybe").icons, None);
        let config = Config { icons: Some(true), ..Config::default() };
        assert_eq!(Config::parse(&config.render()), config);
    }

    #[test]
    fn the_environment_can_point_at_a_file_and_the_round_trip_works() {
        // One test, not two: they would otherwise race over the same environment variable.
        let directory = std::env::temp_dir().join(format!("rustblox-config-{}", std::process::id()));
        let path = directory.join("client.conf");
        std::env::set_var("RUSTBLOX_CONFIG", &path);
        assert_eq!(Config::path(), Some(path.clone()));

        let config = Config {
            welcome_seen: true,
            last_tab: "profile".to_string(),
            player: Some("sober".to_string()),
            recent: vec![(9, "Island".to_string())],
            ..Config::default()
        };
        config.save().expect("the config directory is writable");
        assert_eq!(Config::load(), config);

        std::env::remove_var("RUSTBLOX_CONFIG");
        let _ = std::fs::remove_dir_all(&directory);
    }
}
