#![forbid(unsafe_code)]

//! `rustblox-client` — the RustBlox application.
//!
//! ```text
//! rustblox-client                                   # the home page, with the places it can find
//! rustblox-client --place examples/showcase.rbxlx   # open a place straight away
//! rustblox-client --still --page discover           # one frame as text, then exit
//! ROBLOSECURITY=<cookie> rustblox-client            # sign in
//! ```
//!
//! What this is: the Roblox client rewritten in Rust — the same job the official client does,
//! implemented against the public side of Roblox. It reads the real place file formats, draws
//! every shape the engine draws, shows the charts, avatars and friends the website shows, and
//! renders a place you have locally.
//!
//! What it cannot be: a drop-in replacement for the *live game session*. Joining a server means
//! speaking the client↔server protocol, which is proprietary, encrypted, actively obfuscated and
//! against the terms of service to reverse-engineer. That is stated plainly here, in the app's
//! Help page and in the README instead of being pretended away with a stub.

mod app;
mod config;
mod data;
mod launch;
mod pages;
mod terminal;
mod theme;
mod thumbs;
mod view;
mod widgets;

use std::io::Write;

use app::{short_error, App, Command, Page};
use terminal::Terminal;

const HELP: &str = "\
RustBlox client — the Roblox client, rewritten in Rust

Usage: rustblox-client [flags]

Flags
  --place <file>       open a .rbxlx/.rbxl straight away
  --cookie <value>     .ROBLOSECURITY cookie (default: $ROBLOSECURITY)
  --still              print one frame and exit (used by CI and screenshots)
  --page <name>        which page --still draws: home, discover, avatar, friends,
                       profile, game, user, help, settings, shop, place
                       (default: home, or place with --place)
  --screen <name>      the same as --page (kept for older scripts)
  --universe <id>      the experience a game page is about
  --user <id>          the profile a user page is about
  --fetch              in --still mode, wait for the network data (charts, icons, servers)
  --no-launch          never start the official client; print the command instead
  --no-prewarm         do not read the official client into the cache at startup
  --player <command>   the program that opens roblox:// links (e.g. sober, vinegar)
  --columns <n>        width for --still (default: 100)
  --rows <n>           height for --still (default: 32)
  --offline            never touch the network
  --no-config          ignore the saved settings (last tab, welcome card, player)
  --help               this text
  --version            the version

Keys
  ↑ ↓ ← →              move around a page, orbit the camera in a place
  Enter                open the selected place, experience or friend
  Tab  / 1-5           next tab, or straight to one (Home, Discover, Avatar, Friends, Profile)
  /                    search the places and the charts
  r                    reload the charts
  s                    reload a server list
  p / Enter            play: hand the experience to the installed Roblox client
  o                    open the experience's page on roblox.com, in the browser
  b                    the avatar shop: what the catalog sells, opened on roblox.com
  ,                    the settings: thumbnails, shading, texture, player command
  + / -                zoom the place viewport
  t / l                toggle the texture / the shading
  c                    reset the camera
  n                    next place in the viewport
  Esc / q              back, or quit from Home
  Ctrl-C               quit from anywhere
";

/// How long `--still --fetch` waits for the background jobs.
const FETCH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(6);

/// The parsed command line.
struct Options {
    place: Option<String>,
    cookie: Option<String>,
    still: bool,
    columns: u32,
    rows: u32,
    page: String,
    universe: Option<u64>,
    user: Option<u64>,
    fetch: bool,
    offline: bool,
    no_launch: bool,
    player: Option<String>,
    no_config: bool,
    no_prewarm: bool,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("error: {}", error);
        std::process::exit(1);
    }
}

fn run() -> rustblox_core::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = match parse(&args) {
        Ok(Some(options)) => options,
        Ok(None) => {
            println!("{}", HELP);
            return Ok(());
        }
        Err(error) => {
            eprintln!("error: {}", error);
            eprintln!();
            println!("{}", HELP);
            std::process::exit(2);
        }
    };

    let settings = if options.still || options.no_config {
        config::Config::default()
    } else {
        config::Config::load()
    };

    if options.still {
        return run_still(&options, &settings);
    }
    run_interactive(&options, settings)
}

fn parse(args: &[String]) -> Result<Option<Options>, String> {
    let mut options = Options {
        place: None,
        cookie: std::env::var("ROBLOSECURITY").ok(),
        still: false,
        columns: 100,
        rows: 32,
        page: String::new(),
        universe: None,
        user: None,
        fetch: false,
        offline: false,
        no_launch: false,
        player: None,
        no_config: false,
        no_prewarm: false,
    };
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        let (name, inline) = match argument.split_once('=') {
            Some((name, value)) => (name, Some(value.to_string())),
            None => (argument, None),
        };
        let mut value = |name: &str| -> Result<String, String> {
            if let Some(value) = inline.clone() {
                return Ok(value);
            }
            index += 1;
            args.get(index)
                .cloned()
                .ok_or_else(|| format!("{} needs a value", name))
        };
        match name {
            "--help" | "-h" => return Ok(None),
            "--version" | "-V" => {
                println!("RustBlox client {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--still" => options.still = true,
            "--fetch" => options.fetch = true,
            "--offline" => options.offline = true,
            "--no-launch" => options.no_launch = true,
            "--player" => options.player = Some(value("--player")?),
            "--no-config" => options.no_config = true,
            "--no-prewarm" => options.no_prewarm = true,
            "--place" => options.place = Some(value("--place")?),
            "--cookie" => options.cookie = Some(value("--cookie")?),
            "--columns" => {
                options.columns = value("--columns")?
                    .parse()
                    .map_err(|_| "--columns needs a number".to_string())?
            }
            "--rows" => {
                options.rows = value("--rows")?
                    .parse()
                    .map_err(|_| "--rows needs a number".to_string())?
            }
            "--page" | "--screen" => options.page = value("--page")?,
            "--universe" => {
                options.universe = Some(
                    value("--universe")?
                        .parse()
                        .map_err(|_| "--universe needs a number".to_string())?,
                )
            }
            "--user" => {
                options.user = Some(
                    value("--user")?
                        .parse()
                        .map_err(|_| "--user needs a number".to_string())?,
                )
            }
            other => return Err(format!("unknown flag {:?}", other)),
        }
        index += 1;
    }
    Ok(Some(options))
}

/// Builds the app for either mode, loading `--place` if one was given.
fn build(options: &Options, settings: &config::Config, columns: u32, rows: u32) -> App {
    let cookie = if options.offline { None } else { options.cookie.clone() };
    let mut app = App::new(cookie, columns, rows);
    let player = options.player.clone().or_else(|| settings.player.clone());
    app.player_override = player.clone();
    app.player = player.or_else(launch::player_path);
    app.recent = settings.recent.clone();
    app.thumbnails = settings.icons.unwrap_or(true);
    app.offline = options.offline;
    app.orbit.shading = settings.shading.unwrap_or(true);
    app.orbit.textured = settings.texture.unwrap_or(false);
    app.welcome = !settings.welcome_seen && !options.still;
    // Reopen the tab that was open last time, unless the command line said otherwise.
    if !options.still && options.page.is_empty() && options.place.is_none() {
        if let Some(page) = page_from_name(&settings.last_tab) {
            if page.is_tab() {
                app.go_tab(page);
            }
        }
    }
    if let Some(path) = &options.place {
        let name = path
            .rsplit('/')
            .next()
            .unwrap_or(path.as_str())
            .trim_end_matches(".rbxlx")
            .trim_end_matches(".rbxl")
            .to_string();
        app.push_place(name, path.clone());
        app.open_place = 0;
    }
    app
}

/// `--still`: one frame as text, no raw mode, no event loop.
fn run_still(options: &Options, settings: &config::Config) -> rustblox_core::Result<()> {
    let columns = options.columns.max(40);
    let rows = options.rows.max(12);
    let mut app = build(options, settings, columns, rows);

    let page = if options.page.is_empty() {
        if options.place.is_some() {
            Page::Place
        } else {
            Page::Home
        }
    } else {
        page_from_name(&options.page).ok_or_else(|| {
            rustblox_core::Error::new(format!(
                "unknown page {:?} — try home, discover, avatar, friends, profile, game, user, help, place",
                options.page
            ))
        })?
    };
    app.page = page;
    app.return_page = if page.is_tab() { page } else { Page::Home };
    if let Some(universe) = options.universe {
        app.detail_universe = Some(universe);
    }
    if let Some(user) = options.user {
        app.detail_user = Some(user);
    }

    // A still frame is a dump, not a session: parse the places so the numbers in it are real.
    while app.load_one_place() {}

    if options.fetch && !options.offline {
        app.start_account_fetch();
        app.start_games_fetch();
        if app.page == Page::Game {
            app.request_servers();
        }
        if app.page == Page::Shop {
            app.start_catalog_fetch();
        }
        if matches!(app.page, Page::Avatar | Page::Profile) {
            app.start_worn_fetch();
        }
        wait_for_jobs(&mut app);
    }

    let text = view::frame(&mut app);
    print!("{}", text);
    println!("\x1b[0m");
    Ok(())
}

/// Maps a `--page` name to a page.
fn page_from_name(name: &str) -> Option<Page> {
    match name.trim().to_lowercase().as_str() {
        "home" => Some(Page::Home),
        "discover" | "games" | "charts" => Some(Page::Discover),
        "avatar" => Some(Page::Avatar),
        "friends" => Some(Page::Friends),
        "profile" | "account" => Some(Page::Profile),
        "game" | "experience" => Some(Page::Game),
        "user" => Some(Page::User),
        "help" | "keys" => Some(Page::Help),
        "settings" | "config" => Some(Page::Settings),
        "shop" | "catalog" | "avatar-shop" => Some(Page::Shop),
        "place" | "places" => Some(Page::Place),
        _ => None,
    }
}

/// Pumps the background jobs until they are all done or [`FETCH_TIMEOUT`] expires.
fn wait_for_jobs(app: &mut App) {
    let deadline = std::time::Instant::now() + FETCH_TIMEOUT;
    loop {
        app.poll();
        let settled = !app.sorts_loading
            && !app.games_loading
            && !app.catalog_loading
            && !app.worn_loading
            && (app.account.is_some() || app.account_error.is_some())
            && app.thumbs.pending() == 0
            && !app.servers_loading;
        if settled || std::time::Instant::now() >= deadline {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
}

/// Performs a hand-off the app asked for: `roblox://` first, the web link as a fallback.
///
/// The state machine only records *what* to open ([`App::pending_launch`]); spawning a process is
/// the event loop's job, which is what keeps `app.rs` free of side effects and testable.
fn perform_launch(app: &mut App, options: &Options) {
    if let Some(url) = app.pending_url.take() {
        let os = launch::current_os();
        let player = app.player_override.clone();
        let message = if options.no_launch {
            format!("no-launch: would open {}", url)
        } else {
            match launch::open_url(&url, os, player.as_deref()) {
                Ok(link) => format!("opened {}", link),
                Err(error) => format!("could not open the browser: {}", short_error(&error.to_string())),
            }
        };
        app.status = message;
        app.dirty = true;
    }
    let target = match app.pending_launch.take() {
        Some(target) => target,
        None => return,
    };
    let os = launch::current_os();
    let player = app.player_override.clone();
    let message = if options.no_launch {
        format!(
            "no-launch: would run {}",
            launch::describe_command(&target, os, player.as_deref())
        )
    } else {
        match launch::open(&target, os, player.as_deref()) {
            Ok(link) => format!("opened {}", link),
            Err(error) => match launch::open_web(&target, os, player.as_deref()) {
                Ok(link) => format!(
                    "opened {} (the roblox:// handler failed: {})",
                    link,
                    short_error(&error.to_string())
                ),
                Err(second) => format!(
                    "could not launch: {}",
                    short_error(&second.to_string())
                ),
            },
        }
    };
    app.status = message;
}

/// Reads the official client off the disk in the background, so the operating system's cache is
/// already warm by the time somebody presses Play.
///
/// The player itself cannot be started "invisible and waiting": it is a closed program that brings
/// up its own window and takes a game with it. The cold read of its several hundred megabytes is
/// the part that *is* ours to remove, and this removes it.
fn prewarm(app: &App) {
    let path = app.player.clone();
    if path.is_none() {
        return;
    }
    std::thread::spawn(move || {
        let _ = launch::prewarm_player(path.as_deref());
    });
}

/// Remembers the things worth remembering: that the card was seen, the open tab, the player command.
///
/// Failing to save is not worth interrupting anyone over — the client works fine with defaults.
fn save_settings(app: &App, settings: &config::Config) {
    let updated = config::Config {
        // "Show the card again" wins over both the current state and the saved one.
        welcome_seen: (settings.welcome_seen || !app.welcome) && !app.welcome_again,
        last_tab: if app.page.is_tab() {
            app.page.config_name().to_string()
        } else {
            settings.last_tab.clone()
        },
        player: app.player_override.clone().or_else(|| settings.player.clone()),
        recent: app.recent.clone(),
        // `--player` is a one-off override; the switches are what the Settings page changed.
        icons: Some(app.thumbnails),
        shading: Some(app.orbit.shading),
        texture: Some(app.orbit.textured),
    };
    if updated != *settings {
        let _ = updated.save();
    }
}

/// The interactive client.
fn run_interactive(options: &Options, settings: config::Config) -> rustblox_core::Result<()> {
    let (columns, rows) = terminal::size();
    let mut app = build(options, &settings, columns, rows);
    if !options.offline {
        app.start_account_fetch();
        app.start_games_fetch();
    }
    if !options.no_prewarm {
        prewarm(&app);
    }

    let mut terminal = Terminal::attach()?;
    terminal.set_read_timeout();
    if !terminal.is_raw() {
        app.status = "raw mode unavailable (no stty) — press Enter after each key".to_string();
    }
    let mut previous_size = (columns, rows);
    let mut was_welcome = app.welcome;
    let mut stdout = std::io::stdout();

    // Paint once before polling anything: the window appears immediately, and whatever the network
    // or the disk have to say shows up in the frames after it.
    let started = std::time::Instant::now();
    let text = view::frame(&mut app);
    app.frame_ms = started.elapsed().as_millis();
    stdout.write_all(text.as_bytes())?;
    stdout.write_all(b"\x1b[0m")?;
    stdout.flush()?;

    loop {
        let (columns, rows) = terminal::size();
        let mut resized = false;
        if (columns, rows) != previous_size && columns > 0 && rows > 0 {
            app.columns = columns;
            app.rows = rows;
            previous_size = (columns, rows);
            resized = true;
        }

        app.poll();
        perform_launch(&mut app, options);
        if was_welcome && !app.welcome {
            // Remember that the card was dismissed, so it never appears twice.
            was_welcome = false;
            save_settings(&app, &settings);
        }
        if app.settings_dirty {
            // A switch on the Settings page changed: write the file right away, so closing the
            // window (or losing the terminal) cannot undo it.
            save_settings(&app, &settings);
            app.settings_dirty = false;
        }
        // Only paint when something actually changed: an idle client draws nothing, which is
        // what keeps a terminal window from burning a core just by being open.
        if resized || app.dirty {
            let started = std::time::Instant::now();
            let text = view::frame(&mut app);
            app.frame_ms = started.elapsed().as_millis();

            stdout.write_all(text.as_bytes())?;
            stdout.write_all(b"\x1b[0m")?;
            stdout.flush()?;
        }

        let keys = if terminal.is_raw() {
            terminal::read_keys_poll()?
        } else {
            terminal::read_keys()?
        };
        for key in keys {
            match app.handle(key) {
                Command::Quit => {
                    save_settings(&app, &settings);
                    return finish(&mut terminal, &app);
                }
                Command::Refresh => {
                    app.start_games_fetch();
                    if app.page == Page::Game {
                        app.request_servers();
                    }
                    if app.page == Page::Shop {
                        app.start_catalog_fetch();
                    }
                }
                Command::None => {}
            }
        }

        if !app.running {
            save_settings(&app, &settings);
            return finish(&mut terminal, &app);
        }
    }
}

fn finish(terminal: &mut Terminal, app: &App) -> rustblox_core::Result<()> {
    // Leave the alternate screen first, or the parting line would be erased with it.
    terminal.restore();
    println!(
        "RustBlox client {} — {} places, {}.",
        env!("CARGO_PKG_VERSION"),
        app.places.len(),
        app.account_line()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn parses_every_flag() {
        let args = strings(&[
            "--place",
            "a.rbxlx",
            "--cookie=abc",
            "--still",
            "--fetch",
            "--columns",
            "120",
            "--rows=40",
            "--page",
            "help",
            "--universe",
            "9",
            "--user=7",
            "--player",
            "sober",
            "--no-launch",
            "--no-config",
            "--no-prewarm",
        ]);
        let options = parse(&args).unwrap().unwrap();
        assert_eq!(options.place.as_deref(), Some("a.rbxlx"));
        assert_eq!(options.cookie.as_deref(), Some("abc"));
        assert!(options.still);
        assert!(options.fetch);
        assert_eq!(options.columns, 120);
        assert_eq!(options.rows, 40);
        assert_eq!(options.page, "help");
        assert_eq!(options.universe, Some(9));
        assert_eq!(options.user, Some(7));
        assert!(!options.offline);
        assert!(options.no_launch);
        assert!(options.no_config);
        assert!(options.no_prewarm);
        assert_eq!(options.player.as_deref(), Some("sober"));
    }

    #[test]
    fn the_old_screen_flag_still_works() {
        let options = parse(&strings(&["--screen", "discover"])).unwrap().unwrap();
        assert_eq!(page_from_name(&options.page), Some(Page::Discover));
    }

    #[test]
    fn help_and_bad_input_are_reported() {
        assert!(parse(&strings(&["--help"])).unwrap().is_none());
        assert!(parse(&strings(&["--nope"])).is_err());
        assert!(parse(&strings(&["--columns"])).is_err());
        assert!(parse(&strings(&["--columns", "wide"])).is_err());
        assert!(parse(&strings(&["--universe", "soon"])).is_err());
        assert!(parse(&strings(&["--user"])).is_err());
    }

    #[test]
    fn the_cookie_defaults_to_the_environment() {
        std::env::set_var("ROBLOSECURITY", "from-env");
        let options = parse(&[]).unwrap().unwrap();
        assert_eq!(options.cookie.as_deref(), Some("from-env"));
        std::env::remove_var("ROBLOSECURITY");
    }

    #[test]
    fn every_page_name_maps_to_a_page() {
        for name in [
            "home",
            "discover",
            "avatar",
            "friends",
            "profile",
            "game",
            "user",
            "help",
            "place",
            "Home",
            " Discover ",
        ] {
            assert!(page_from_name(name).is_some(), "{} did not map", name);
        }
        assert_eq!(page_from_name("nope"), None);
    }

    #[test]
    fn a_still_frame_has_the_requested_size() {
        let options = Options {
            place: None,
            cookie: None,
            still: true,
            columns: 60,
            rows: 20,
            page: "home".to_string(),
            universe: None,
            user: None,
            fetch: false,
            offline: true,
            no_launch: true,
            player: None,
            no_config: true,
            no_prewarm: true,
        };
        let mut app = build(&options, &config::Config::default(), 60, 20);
        app.page = page_from_name(&options.page).unwrap();
        let text = view::frame(&mut app);
        assert_eq!(text.trim_end_matches('\n').lines().count(), 20);
        assert!(text.contains("RustBlox"));
        assert!(text.contains("Popular right now"));
    }

    #[test]
    fn a_place_on_the_command_line_opens_into_the_viewport() {
        let options = Options {
            place: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/showcase.rbxlx").to_string()),
            cookie: None,
            still: true,
            columns: 80,
            rows: 24,
            page: String::new(),
            universe: None,
            user: None,
            fetch: false,
            offline: true,
            no_launch: true,
            player: None,
            no_config: true,
            no_prewarm: true,
        };
        let app = build(&options, &config::Config::default(), 80, 24);
        // Whatever the shelf found, the file named on the command line comes first and is
        // already parsed, so the viewport has something to draw straight away.
        assert_eq!(app.places[0].name, "showcase");
        assert!(app.places[0].scene().is_some(), "the example place should load");
        let page = if options.page.is_empty() { Page::Place } else { Page::Home };
        assert_eq!(page, Page::Place);
    }
}
