//! Handing an experience over to the real Roblox client.
//!
//! RustBlox can do everything up to the moment a session starts: find the experience, show it,
//! list its servers, and render any place file you have. What it cannot do is *join*. The official
//! client can, so the last step is delegated to it — with the same deep link the website's own
//! "Join" button uses (`roblox://experiences/start?placeId=…&gameInstanceId=…`), handed to whatever
//! program the operating system has registered for the `roblox://` scheme.
//!
//! Nothing here inspects, patches or reverse-engineers the official client: it is the browser's
//! behaviour, a URL and a process spawn. That is why it is legitimate while the game protocol is
//! not, and the two are kept firmly apart — this module makes no network calls and speaks no
//! protocol.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

use rustblox_core::{Error, Result};

/// What to hand over: an experience, optionally a specific server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    /// What the player will see in its own window title and history.
    pub name: String,
    /// The place id the deep link needs.
    pub place_id: u64,
    /// The job id of one public server, when a particular one was picked.
    pub server: Option<String>,
}

impl Launch {
    /// A launch of the experience's start place, letting Roblox pick the server.
    pub fn new(name: impl Into<String>, place_id: u64, server: Option<String>) -> Launch {
        Launch { name: name.into(), place_id, server }
    }

    /// `roblox://experiences/start?placeId=…[&gameInstanceId=…]` — the link the website's Join
    /// button opens, which launches the installed Roblox app directly.
    pub fn deep_link(&self) -> String {
        match &self.server {
            Some(server) if !server.is_empty() => format!(
                "roblox://experiences/start?placeId={}&gameInstanceId={}",
                self.place_id, server
            ),
            _ => format!("roblox://experiences/start?placeId={}", self.place_id),
        }
    }

    /// The web form of the same link, used when no `roblox://` handler is installed: it opens the
    /// site, which then offers to launch the app.
    pub fn web_link(&self) -> String {
        match &self.server {
            Some(server) if !server.is_empty() => format!(
                "https://www.roblox.com/games/start?placeId={}&gameInstanceId={}",
                self.place_id, server
            ),
            _ => format!("https://www.roblox.com/games/start?placeId={}", self.place_id),
        }
    }

    /// One line for the footer: what is being handed over.
    pub fn describe(&self) -> String {
        match &self.server {
            Some(server) if !server.is_empty() => format!(
                "{} (place {}, server {})",
                self.name,
                self.place_id,
                &server[..server.len().min(8)]
            ),
            _ => format!("{} (place {})", self.name, self.place_id),
        }
    }
}

/// The operating system, as [`opener`] spells it.
pub fn current_os() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

/// The program that hands a URL to the OS, as `(program, arguments that go before the URL)`.
///
/// `player` is the `--player` override: a command that opens a `roblox://` link itself, e.g.
/// `sober` or `vinegar` on Linux, where there is no Roblox registry entry.
pub fn opener(os: &str, player: Option<&str>) -> Option<(String, Vec<String>)> {
    if let Some(player) = player {
        let player = player.trim();
        if !player.is_empty() {
            return Some((player.to_string(), Vec::new()));
        }
    }
    match os {
        "windows" => Some((
            "cmd".to_string(),
            vec!["/C".to_string(), "start".to_string(), "".to_string()],
        )),
        "macos" => Some(("open".to_string(), Vec::new())),
        "linux" => Some(("xdg-open".to_string(), Vec::new())),
        _ => None,
    }
}

/// The full command line, for `--no-launch` and for the tests.
pub fn describe_command(target: &Launch, os: &str, player: Option<&str>) -> String {
    match opener(os, player) {
        Some((program, arguments)) => {
            let mut parts = vec![program];
            parts.extend(arguments);
            parts.push(target.deep_link());
            parts.join(" ")
        }
        None => format!("(no opener for {}) {}", os, target.deep_link()),
    }
}

/// Hands `target` to the operating system, returning the link that was opened.
pub fn open(target: &Launch, os: &str, player: Option<&str>) -> Result<String> {
    let (program, arguments) = opener(os, player)
        .ok_or_else(|| Error::new(format!("no way to open a URL on {}", os)))?;
    let link = target.deep_link();
    let mut command = Command::new(&program);
    command
        .args(&arguments)
        .arg(&link)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let status = command
        .status()
        .map_err(|error| Error::new(format!("could not run {}: {}", program, error)))?;
    if !status.success() {
        // `xdg-open` and friends exit non-zero when no handler is registered; the caller falls
        // back to the web link, which always has a handler.
        return Err(Error::new(format!(
            "{} exited with {} — no roblox:// handler?",
            program,
            status.code().unwrap_or(-1)
        )));
    }
    Ok(link)
}

/// Opens the web form of the link, used when the `roblox://` handler is missing.
pub fn open_web(target: &Launch, os: &str, player: Option<&str>) -> Result<String> {
    open_url(&target.web_link(), os, player)
}

/// Opens any URL with the platform's own opener.
pub fn open_url(url: &str, os: &str, player: Option<&str>) -> Result<String> {
    let (program, arguments) = opener(os, player)
        .ok_or_else(|| Error::new(format!("no way to open a URL on {}", os)))?;
    Command::new(&program)
        .args(&arguments)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|error| Error::new(format!("could not run {}: {}", program, error)))?;
    Ok(url.to_string())
}

/// The website's page for an experience — everything RustBlox does not cover (purchases,
/// settings, the chat, the rest of the site) is one key away in the real browser.
pub fn game_page_url(place_id: u64) -> String {
    format!("https://www.roblox.com/games/{}", place_id)
}

/// Reads the official client's binary into memory and throws it away, so the operating system
/// keeps its pages cached and the next launch does not wait for the disk.
///
/// This is the only honest kind of "pre-warming" available: the player is a closed program, so
/// nothing can be loaded *into* it ahead of time. What can be removed is the cold-read cost, which
/// is a measurable part of the seconds between pressing Play and seeing a character.
pub fn prewarm_player(path: Option<&str>) -> usize {
    let path = match path {
        Some(path) => path,
        None => return 0,
    };
    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(_) => return 0,
    };
    let mut buffer = vec![0_u8; 1 << 20];
    let mut total = 0_usize;
    loop {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => total += count,
            Err(_) => break,
        }
    }
    total
}

/// Where the official player is, when it can be found without asking any registry.
///
/// This is only used to tell the user whether the hand-off has somewhere to go; the launch itself
/// goes through the URL handler, so a player installed somewhere unusual still works.
pub fn player_path() -> Option<String> {
    if cfg!(target_os = "windows") {
        let root = std::env::var("LOCALAPPDATA").ok()?;
        let versions = Path::new(&root).join("Roblox").join("Versions");
        let mut candidates: Vec<String> = std::fs::read_dir(&versions)
            .ok()?
            .flatten()
            .map(|entry| entry.path().join("RobloxPlayerBeta.exe"))
            .filter(|path| path.is_file())
            .filter_map(|path| path.to_str().map(|text| text.to_string()))
            .collect();
        candidates.sort();
        return candidates.pop();
    }
    if cfg!(target_os = "macos") {
        let app = "/Applications/Roblox.app/Contents/MacOS/RobloxPlayer";
        return if Path::new(app).is_file() { Some(app.to_string()) } else { None };
    }
    // Linux: there is no official client, but Sober and Vinegar both register a roblox:// handler.
    for program in ["sober", "vinegar", "roblox-player"] {
        if let Some(path) = on_path(program) {
            return Some(path);
        }
    }
    None
}

/// Whether `program` is somewhere on `PATH`, returning the path as found.
pub fn on_path(program: &str) -> Option<String> {
    let path = std::env::var_os("PATH")?;
    for directory in std::env::split_paths(&path) {
        let candidate = directory.join(program);
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}

/// What to say when no Roblox client was found. Pure: the search happens once, in `main`.
pub fn not_found(os: &str) -> String {
    match os {
        "windows" | "macos" => "not found — install the Roblox app, or pass --player".to_string(),
        _ => "no Roblox client on Linux — Sober or Vinegar provide one".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn island() -> Launch {
        Launch::new("Island", 920587237, None)
    }

    #[test]
    fn the_deep_link_matches_the_websites_join_button() {
        assert_eq!(
            island().deep_link(),
            "roblox://experiences/start?placeId=920587237"
        );
        let server = Launch::new("Island", 920587237, Some("5f1c8e2a-1234".to_string()));
        assert_eq!(
            server.deep_link(),
            "roblox://experiences/start?placeId=920587237&gameInstanceId=5f1c8e2a-1234"
        );
    }

    #[test]
    fn the_web_link_is_the_same_target_and_always_has_a_handler() {
        assert_eq!(
            island().web_link(),
            "https://www.roblox.com/games/start?placeId=920587237"
        );
        let server = Launch::new("Island", 920587237, Some("abc".to_string()));
        assert_eq!(
            server.web_link(),
            "https://www.roblox.com/games/start?placeId=920587237&gameInstanceId=abc"
        );
    }

    #[test]
    fn every_platform_has_an_opener() {
        for os in ["windows", "macos", "linux"] {
            assert!(opener(os, None).is_some(), "{} has no opener", os);
        }
        assert_eq!(opener("windows", None).unwrap().0, "cmd");
        assert_eq!(opener("macos", None).unwrap().0, "open");
        assert_eq!(opener("linux", None).unwrap().0, "xdg-open");
        assert!(opener("linux", Some("sober")).unwrap().0 == "sober");
    }

    #[test]
    fn the_command_line_is_what_would_be_run() {
        assert_eq!(
            describe_command(&island(), "linux", None),
            "xdg-open roblox://experiences/start?placeId=920587237"
        );
        assert_eq!(
            describe_command(&island(), "windows", None),
            "cmd /C start  roblox://experiences/start?placeId=920587237"
        );
        assert_eq!(
            describe_command(&island(), "linux", Some("vinegar")),
            "vinegar roblox://experiences/start?placeId=920587237"
        );
    }

    #[test]
    fn an_empty_player_override_is_ignored() {
        assert_eq!(opener("linux", Some("  ")).unwrap().0, "xdg-open");
    }

    #[test]
    fn the_description_names_the_server_when_there_is_one() {
        assert_eq!(island().describe(), "Island (place 920587237)");
        let server = Launch::new("Island", 920587237, Some("abcdef1234567890".to_string()));
        assert_eq!(server.describe(), "Island (place 920587237, server abcdef12)");
    }

    #[test]
    fn the_game_page_is_the_real_website() {
        assert_eq!(
            game_page_url(920587237),
            "https://www.roblox.com/games/920587237"
        );
    }

    #[test]
    fn prewarming_never_panics_and_reports_what_it_read() {
        assert_eq!(prewarm_player(None), 0);
        assert_eq!(prewarm_player(Some("/definitely/not/a/player")), 0);
        // A file that does exist is read in full and dropped.
        let path = std::env::temp_dir().join(format!("rustblox-prewarm-{}", std::process::id()));
        std::fs::write(&path, vec![7_u8; 4096]).expect("the temp directory is writable");
        let read = prewarm_player(path.to_str());
        assert_eq!(read, 4096);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn the_not_found_text_is_platform_specific_and_never_empty() {
        assert!(not_found("windows").contains("--player"));
        assert!(not_found("linux").contains("Sober"));
        for os in ["windows", "macos", "linux"] {
            assert!(!not_found(os).is_empty());
        }
    }
}
