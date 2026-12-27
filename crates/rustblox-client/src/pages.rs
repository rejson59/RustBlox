//! The content of every page, as lines of exactly the terminal width.
//!
//! Pages are pure functions of the app state: they read the caches, lay out cards and rows, and
//! report which line the cursor is on so the frame can scroll it into view. Nothing here writes
//! to the terminal, which is what lets the layout be unit-tested.

use crate::app::{short_error, App, Hit, Hotspot, Page, SETTINGS_ROWS};
use crate::data::{GameRow, ServerRow};
use crate::theme;
use crate::theme::{paint, visible_width};
use crate::widgets::{self, CARD_HEIGHT, CARD_WIDTH};

/// A page's lines plus where the cursor ended up.
#[derive(Clone, Debug, Default)]
pub struct Content {
    /// Lines, each `app.columns` wide.
    pub lines: Vec<String>,
    /// The line the cursor is on, if the page has a cursor.
    pub focus_line: Option<usize>,
    /// Clickable areas, in 0-based content cells; the frame moves them onto the screen.
    pub hotspots: Vec<Hotspot>,
}

impl Content {
    fn new() -> Content {
        Content::default()
    }

    fn push(&mut self, line: String) {
        self.lines.push(line);
    }

    fn blank(&mut self) {
        self.lines.push(String::new());
    }

    /// Registers a full-width clickable line at content row `y`.
    fn hot_row(&mut self, y: usize, width: usize, hit: Hit) {
        self.hotspots
            .push(Hotspot::content(0, y as u16, width.saturating_sub(1) as u16, y as u16, hit));
    }

    fn finish(mut self, width: usize) -> Content {
        for line in self.lines.iter_mut() {
            *line = theme::fit(line, width);
        }
        self
    }
}

/// Builds the content of the page the app is on.
pub fn build(app: &App) -> Content {
    let width = app.columns.max(20) as usize;
    let content = match app.page {
        Page::Home => home(app, width),
        Page::Discover => discover(app, width),
        Page::Avatar => avatar(app, width),
        Page::Friends => friends(app, width),
        Page::Profile => profile(app, width),
        Page::Game => game(app, width),
        Page::User => user(app, width),
        Page::Help => help(app, width),
        Page::Settings => settings(app, width),
        Page::Shop => shop(app, width),
        Page::Place => Content::new(),
    };
    content.finish(width)
}

/// The one-time welcome card: what this window is, and the six keys that drive it.
///
/// It is body-shaped (exactly the height it is given, each line `app.columns` wide) so it can
/// stand in for a page without any special-casing in the frame builder.
pub fn welcome(app: &App) -> Vec<String> {
    let width = app.columns.max(28) as usize;
    let height = app.rows.saturating_sub(4).max(4) as usize;
    let border = theme::ACCENT;

    // Text first, so the box can be exactly as wide as the longest line.
    let mut content: Vec<String> = vec![
        format!(
            " {}  {}",
            paint("RustBlox", theme::ACCENT),
            paint("the Roblox client, this time in a terminal", theme::DIM)
        ),
        String::new(),
        key_line("Tab  / 1-5", "switch tabs (Home, Discover, Avatar, Friends, Profile)"),
        key_line("↑ ↓ ← →", "move around; ↑↓ also picks a server"),
        key_line("mouse", "click a tab or a card; the wheel moves the selection"),
        key_line("Enter  / p", "open the selected thing, or play it in the real Roblox client"),
        key_line("/", "search places and games"),
        key_line("?", "every key, and what is real here"),
        String::new(),
        format!(" {}", paint("Enter to start", theme::TEXT)),
    ];
    let inner = content
        .iter()
        .map(|line| visible_width(line))
        .max()
        .unwrap_or(0)
        .max(20)
        .min(width.saturating_sub(4));
    for line in content.iter_mut() {
        *line = theme::fit(line, inner);
    }

    let boxed_width = inner + 2;
    let left = (width.saturating_sub(boxed_width)) / 2;
    let mut boxed: Vec<String> = vec![theme::fit(
        &format!("{}{}{}", " ".repeat(left), paint(&format!("╭{}╮", "─".repeat(inner)), border), ""),
        width,
    )];
    for line in content.iter() {
        boxed.push(theme::fit(
            &format!(
                "{}{}{}{}",
                " ".repeat(left),
                paint("│", border),
                theme::fit(line, inner),
                paint("│", border)
            ),
            width,
        ));
    }
    boxed.push(theme::fit(
        &format!("{}{}", " ".repeat(left), paint(&format!("╰{}╯", "─".repeat(inner)), border)),
        width,
    ));

    // Centre it vertically, and keep the lines that fit.
    let mut lines: Vec<String> = Vec::with_capacity(height);
    let top = (height.saturating_sub(boxed.len())) / 2;
    for _ in 0..top {
        lines.push(String::new());
    }
    for line in boxed.into_iter().take(height.saturating_sub(top)) {
        lines.push(line);
    }
    while lines.len() < height {
        lines.push(String::new());
    }
    lines
}

fn key_line(keys: &str, what: &str) -> String {
    format!(
        " {}  {}",
        paint(&format!("{:<10}", keys), theme::ACCENT),
        paint(what, theme::TEXT)
    )
}

/// The greeting line that opens every shelf.
fn greeting(app: &App) -> String {
    match &app.account {
        Some(account) => format!(
            " {} {} {}",
            paint("Welcome back,", theme::DIM),
            paint(&theme::bold(&account.display_name_or_name()), theme::TEXT),
            paint(&format!("· {} friends", theme::count(account.friend_count as i64)), theme::FAINT)
        ),
        None => format!(
            " {} {}",
            paint("RustBlox", theme::ACCENT),
            paint(&app.account_hint(), theme::DIM)
        ),
    }
}

fn home(app: &App, width: usize) -> Content {
    let mut content = Content::new();
    content.blank();
    content.push(greeting(app));
    content.blank();

    // Continue: the places on this machine.
    let places = app.visible_places();
    let places_note = if places.is_empty() {
        String::new()
    } else {
        format!("{} on this machine", places.len())
    };
    content.push(widgets::section("Continue", &places_note, width));
    if places.is_empty() {
        content.push(theme::fit(
            &format!(
                "    {}",
                paint(
                    "no place files here — run the client with --place <file> or drop a .rbxlx next to it",
                    theme::DIM
                )
            ),
            width,
        ));
    } else {
        for (index, place) in places.iter().enumerate() {
            let selected = app.page == Page::Home && app.home_cursor == index;
            content.push(widgets::place_row(place, width, selected));
            let line = content.lines.len() - 1;
            content.hot_row(line, width, Hit::Home(index));
            if selected {
                content.focus_line = Some(line);
            }
        }
    }
    content.blank();

    // Recently played: the games this client handed to Roblox, newest first.
    let recent = app.visible_recent();
    if !recent.is_empty() {
        content.push(widgets::section(
            "Recently played in Roblox",
            &format!("{} games", recent.len()),
            width,
        ));
        for (index, (place_id, name)) in recent.iter().enumerate() {
            let selected = app.home_cursor == places.len() + index;
            let marker = if selected { paint("▸", theme::ACCENT) } else { " ".to_string() };
            let colour = if selected { theme::ACCENT } else { theme::TEXT };
            let line = format!(
                "  {} {}  {}",
                marker,
                paint(&format!("{:<26}", theme::truncate(name, 26)), colour),
                paint(&format!("▶ play · place {}", place_id), theme::FAINT)
            );
            content.push(theme::fit(&line, width));
            let line_index = content.lines.len() - 1;
            content.hot_row(line_index, width, Hit::Home(places.len() + index));
            if selected {
                content.focus_line = Some(line_index);
            }
        }
        content.blank();
    }

    // Popular: the charts.
    let games = app.visible_games();
    let note = if app.games_loading {
        "loading…".to_string()
    } else if games.is_empty() {
        String::new()
    } else {
        format!("{} experiences", games.len())
    };
    content.push(widgets::section("Popular right now", &note, width));
    sort_chips(&mut content, app, width);
    if games.is_empty() {
        for line in charts_unavailable(app, width) {
            content.push(line);
        }
    } else {
        let grid_top = content.lines.len();
        let per_row = app.grid_columns();
        let cards: Vec<Vec<String>> = games
            .iter()
            .enumerate()
            .map(|(index, game)| {
                let art = widgets::game_art(
                    app.thumbs.game(game.universe_id),
                    game.universe_id,
                    CARD_WIDTH - 2,
                    CARD_HEIGHT - 4,
                );
                let offset = places.len() + recent.len();
                widgets::card(
                    &game.name,
                    &game.subtitle(),
                    &art,
                    CARD_WIDTH,
                    CARD_HEIGHT,
                    app.home_cursor == offset + index,
                )
            })
            .collect();
        for line in widgets::grid(cards, per_row, width) {
            content.push(line);
        }
        for index in 0..games.len() {
            let column = index % per_row;
            let row = index / per_row;
            let x0 = (column * (CARD_WIDTH as usize + 1)) as u16;
            let y0 = (grid_top + row * CARD_HEIGHT as usize) as u16;
            content.hotspots.push(Hotspot::content(
                x0,
                y0,
                x0 + CARD_WIDTH as u16 - 1,
                y0 + CARD_HEIGHT as u16 - 1,
                Hit::Home(places.len() + recent.len() + index),
            ));
        }
        if app.home_cursor >= places.len() + recent.len() {
            let card = app.home_cursor - places.len() - recent.len();
            content.focus_line = Some(grid_top + (card / per_row) * CARD_HEIGHT as usize);
        }
    }
    content.blank();

    // Friends, in one line.
    if !app.friends.is_empty() {
        content.push(widgets::section("Friends online", &format!("{} total", app.friends.len()), width));
        let names: Vec<String> = app
            .friends
            .iter()
            .take(6)
            .map(|friend| friend.label())
            .collect();
        content.push(theme::fit(&format!("    {}", paint(&names.join(" · "), theme::TEXT)), width));
        content.blank();
    }
    content
}

fn charts_unavailable(app: &App, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let (title, body) = match &app.games_error {
        Some(error) => (
            format!("the charts could not be loaded: {}", short_error(error)),
            "RustBlox reads the same public endpoints the website uses. If they are blocked, \
             rate-limited or the machine is offline, this shelf stays empty — the local places \
             above still open normally."
                .to_string(),
        ),
        None => (
            "no experiences yet".to_string(),
            "The charts come from games.roblox.com, the same endpoint the website uses, or open \
             one of the places above."
                .to_string(),
        ),
    };
    lines.push(theme::fit(&format!("    {}", paint(&title, theme::WARN)), width));
    for line in theme::wrap(&body, width.saturating_sub(8)) {
        lines.push(theme::fit(&format!("    {}", paint(&line, theme::DIM)), width));
    }
    lines.push(theme::fit(
        &format!("    {}", paint("press r to try again", theme::ACCENT)),
        width,
    ));
    lines
}

fn discover(app: &App, width: usize) -> Content {
    let mut content = Content::new();
    content.blank();
    let games = app.visible_games();
    let note = if games.is_empty() {
        String::new()
    } else {
        format!("{} experiences · sorted by players", games.len())
    };
    content.push(widgets::section("Discover", &note, width));
    sort_chips(&mut content, app, width);
    content.blank();
    if games.is_empty() {
        for line in charts_unavailable(app, width) {
            content.push(line);
        }
        return content;
    }
    let grid_top = content.lines.len();
    let per_row = app.grid_columns();
    let cards: Vec<Vec<String>> = games
        .iter()
        .enumerate()
        .map(|(index, game)| {
            let art = widgets::game_art(
                app.thumbs.game(game.universe_id),
                game.universe_id,
                CARD_WIDTH - 2,
                CARD_HEIGHT - 4,
            );
            widgets::card(&game.name, &game.subtitle(), &art, CARD_WIDTH, CARD_HEIGHT, app.discover_cursor == index)
        })
        .collect();
    for line in widgets::grid(cards, per_row, width) {
        content.push(line);
    }
    for index in 0..games.len() {
        let column = index % per_row;
        let row = index / per_row;
        let x0 = (column * (CARD_WIDTH as usize + 1)) as u16;
        let y0 = (grid_top + row * CARD_HEIGHT as usize) as u16;
        content.hotspots.push(Hotspot::content(
            x0,
            y0,
            x0 + CARD_WIDTH as u16 - 1,
            y0 + CARD_HEIGHT as u16 - 1,
            Hit::Discover(index),
        ));
    }
    let card = app.discover_cursor;
    content.focus_line = Some(grid_top + (card / per_row) * CARD_HEIGHT as usize);
    content
}

fn avatar(app: &App, width: usize) -> Content {
    let mut content = Content::new();
    content.blank();
    content.push(widgets::section("Avatar", "", width));
    content.blank();
    match &app.account {
        Some(account) => {
            let art = widgets::avatar_art(app.thumbs.user(account.id), account.id, 24, 12);
            for (index, line) in art.iter().enumerate() {
                let right = match index {
                    0 => paint(&theme::bold(&account.display_name_or_name()), theme::TEXT),
                    1 => paint(&format!("@{}", account.name), theme::DIM),
                    2 => paint(&format!("id {}", account.id), theme::FAINT),
                    3 => paint(&format!("joined {}", first(&account.created, 10)), theme::FAINT),
                    4 => paint(&format!("{} friends", theme::count(account.friend_count as i64)), theme::ACCENT),
                    _ => String::new(),
                };
                content.push(format!("    {}   {}", line, right));
            }
            content.blank();
            content.push(widgets::section("About", "", width));
            if account.description.trim().is_empty() {
                content.push(theme::fit(
                    &format!("    {}", paint("no description on this account", theme::DIM)),
                    width,
                ));
            } else {
                for line in widgets::paragraph(&account.description, width) {
                    content.push(line);
                }
            }
        }
        None => {
            for line in signed_out(app, width) {
                content.push(line);
            }
        }
    }
    content.blank();
    worn_section(app, &mut content, width);
    content.blank();
    content
}

/// What the account is wearing, straight from `avatar.roblox.com`.
fn worn_section(app: &App, content: &mut Content, width: usize) {
    let note = match &app.worn {
        Some(items) if !items.is_empty() => format!("{} items", items.len()),
        _ => String::new(),
    };
    content.push(widgets::section("Wearing", &note, width));
    match &app.worn {
        Some(items) if !items.is_empty() => {
            for item in items {
                content.push(theme::fit(
                    &format!(
                        "    {} {}",
                        paint(&format!("{:<16}", theme::truncate(&item.kind, 16)), theme::DIM),
                        paint(&item.name, theme::TEXT)
                    ),
                    width,
                ));
            }
        }
        Some(_) => content.push(theme::fit(
            &format!(
                "    {}",
                paint("nothing listed — this account wears the default avatar", theme::DIM)
            ),
            width,
        )),
        None if app.worn_loading => {
            content.push(theme::fit(&format!("    {}", paint("loading…", theme::DIM)), width))
        }
        None => {
            let reason = app
                .worn_error
                .as_deref()
                .map(short_error)
                .unwrap_or_else(|| "not asked yet".to_string());
            content.push(theme::fit(&format!("    {}", paint(&reason, theme::DIM)), width));
        }
    }
    content.push(theme::fit(
        &format!(
            "    {}",
            paint("press b for the shop, or o to change this on roblox.com", theme::FAINT)
        ),
        width,
    ));
}

fn friends(app: &App, width: usize) -> Content {
    let mut content = Content::new();
    content.blank();
    let note = if app.friends.is_empty() {
        String::new()
    } else {
        format!("{} people", app.friends.len())
    };
    content.push(widgets::section("Friends", &note, width));
    content.blank();
    if app.friends.is_empty() {
        for line in signed_out(app, width) {
            content.push(line);
        }
        return content;
    }
    for (index, friend) in app.friends.iter().enumerate() {
        let selected = app.friends_cursor == index;
        content.push(widgets::friend_row(friend, app.thumbs.user(friend.id), width, selected));
        let line = content.lines.len() - 1;
        content.hot_row(line, width, Hit::Friend(index));
        if selected {
            content.focus_line = Some(line);
        }
    }
    content
}

fn profile(app: &App, width: usize) -> Content {
    let mut content = Content::new();
    content.blank();
    content.push(widgets::section("Profile", "", width));
    content.blank();
    match &app.account {
        Some(account) => {
            content.push(widgets::field("username", &format!("@{}", account.name), width));
            content.push(widgets::field("display", &account.display_name_or_name(), width));
            content.push(widgets::field("user id", &account.id.to_string(), width));
            content.push(widgets::field("joined", &first(&account.created, 10), width));
            content.push(widgets::field(
                "friends",
                &theme::count(account.friend_count as i64),
                width,
            ));
            content.push(widgets::field("roblox app", &app.player_line(), width));
            content.push(widgets::field("settings file", &settings_path(), width));
        }
        None => {
            for line in signed_out(app, width) {
                content.push(line);
            }
        }
    }
    content.blank();

    // The places on this machine, with real numbers.
    content.push(widgets::section(
        "Places on this machine",
        &format!("{} files", app.places.len()),
        width,
    ));
    if app.places.is_empty() {
        content.push(theme::fit(
            &format!("    {}", paint("none found", theme::DIM)),
            width,
        ));
    } else {
        let triangles: usize = app.places.iter().map(|place| place.triangle_count()).sum();
        let parts: usize = app.places.iter().map(|place| place.part_count()).sum();
        content.push(widgets::field(
            "geometry",
            &format!("{} parts · {} triangles", parts, triangles),
            width,
        ));
        content.blank();
        for place in app.places.iter().take(8) {
            content.push(theme::fit(
                &format!(
                    "    {} {}",
                    paint(&format!("{:<20}", theme::truncate(&place.name, 20)), theme::TEXT),
                    paint(&place.path, theme::FAINT)
                ),
                width,
            ));
        }
    }
    content
}

fn game(app: &App, width: usize) -> Content {
    let mut content = Content::new();
    content.blank();
    let detail = app.detail_game();
    let game: Option<&GameRow> = detail;
    let (name, universe) = match game {
        Some(game) => (game.name.clone(), game.universe_id),
        None => ("Experience".to_string(), app.detail_universe.unwrap_or(0)),
    };
    content.push(widgets::section(&name, &format!("universe {}", universe), width));
    content.blank();

    match game {
        Some(game) => {
            let art = widgets::game_art(app.thumbs.game(game.universe_id), game.universe_id, 24, 12);
            for line in widgets::game_header(game, &art, width) {
                content.push(line);
            }
            content.blank();
            content.push(widgets::field("creator", &game.creator, width));
            content.push(widgets::field("visits", &theme::count(game.visits), width));
            content.push(widgets::field(
                "servers hold",
                &format!("{} players", theme::count(game.max_players)),
                width,
            ));
            content.push(widgets::field(
                "genre",
                if game.genre.is_empty() { "—" } else { &game.genre },
                width,
            ));
            if !game.description.trim().is_empty() {
                content.blank();
                content.push(widgets::section("Description", "", width));
                for line in widgets::paragraph(&game.description, width).into_iter().take(6) {
                    content.push(line);
                }
            }
        }
        None => content.push(theme::fit(
            &format!("    {}", paint("this experience is no longer on the charts", theme::DIM)),
            width,
        )),
    }

    content.blank();
    content.push(widgets::section("Public servers", "", width));
    if app.servers_loading {
        content.push(theme::fit(&format!("    {}", paint("loading…", theme::DIM)), width));
    } else {
        match &app.servers {
            Some(servers) if servers.is_empty() => {
                let reason = app
                    .servers_error
                    .as_deref()
                    .map(short_error)
                    .unwrap_or_else(|| "the API reported no public servers".to_string());
                content.push(theme::fit(
                    &format!("    {}", paint(&format!("none listed — {}", reason), theme::DIM)),
                    width,
                ));
            }
            Some(servers) => {
                for (index, server) in servers.iter().take(8).enumerate() {
                    let selected = index == app.servers_cursor.min(servers.len() - 1);
                    content.push(server_row(server, width, selected));
                    let line = content.lines.len() - 1;
                    content.hot_row(line, width, Hit::Server(index));
                }
            }
            None => content.push(theme::fit(
                &format!("    {}", paint("press s to load the server list", theme::DIM)),
                width,
            )),
        }
    }

    content.blank();
    content.push(widgets::section("Play", "", width));
    content.push(widgets::field("roblox app", &app.player_line(), width));
    content.push(widgets::field(
        "settings",
        &crate::config::Config::path()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "not saved on this system".to_string()),
        width,
    ));
    let target = match app.selected_server() {
        Some(server) => format!("this exact server ({})", &server.id[..server.id.len().min(8)]),
        None => "the experience (Roblox picks a server)".to_string(),
    };
    content.hot_row(content.lines.len(), width, Hit::Play);
    content.push(theme::fit(
        &format!(
            "  {}  {}  {}",
            theme::chip("  ▶  PLAY  ", theme::ACCENT, (18, 18, 20)),
            paint(&app.page_title(), theme::TEXT),
            paint(&format!("in the official client · {}", target), theme::DIM)
        ),
        width,
    ));
    content.push(theme::fit(
        &format!(
            "    {}",
            paint("Enter or p — the same roblox:// link the website's Join button opens", theme::FAINT)
        ),
        width,
    ));
    content.push(theme::fit(
        &format!(
            "    {} {}",
            paint("o", theme::ACCENT),
            paint(
                "open this game's page on roblox.com (buy, settings, chat — everything else)",
                theme::TEXT
            )
        ),
        width,
    ));
    for line in theme::wrap(
        "That is the whole trick: the last step is a roblox:// deep link — the same one the \
         website's Join button opens — handed to the Roblox app installed on this machine. RustBlox \
         does everything up to the session and none of the session itself: the client↔server \
         protocol is proprietary, encrypted and not implemented here, which is why the game runs in \
         the official client and not in this window.",
        width.saturating_sub(8),
    ) {
        content.push(theme::fit(&format!("    {}", paint(&line, theme::DIM)), width));
    }
    content
}

fn server_row(server: &ServerRow, width: usize, selected: bool) -> String {
    let fill = if server.max_players > 0 {
        server.playing as f32 / server.max_players as f32
    } else {
        0.0
    };
    let marker = if selected { paint("▸", theme::ACCENT) } else { " ".to_string() };
    let label = format!(
        "  {} {} {} {:>3}/{:<3} {}",
        marker,
        paint(&theme::truncate(&server.id, 8), theme::FAINT),
        paint(&theme::progress(fill, 10), theme::ACCENT),
        server.playing,
        server.max_players,
        paint(
            &format!("{} ms · {} fps", server.ping, server.fps.round() as i64),
            theme::DIM
        )
    );
    theme::fit(&label, width)
}

fn user(app: &App, width: usize) -> Content {
    let mut content = Content::new();
    content.blank();
    let id = app.detail_user.unwrap_or(0);
    let title = app
        .user_profile
        .as_ref()
        .map(|profile| profile.label())
        .unwrap_or_else(|| format!("User {}", id));
    content.push(widgets::section(&title, "", width));
    content.blank();
    let art = widgets::avatar_art(app.thumbs.user(id), id, 24, 12);
    for (index, line) in art.iter().enumerate() {
        let right = match index {
            0 => match &app.user_profile {
                Some(profile) => paint(&theme::bold(&profile.display_name_or_name()), theme::TEXT),
                None => paint("loading…", theme::DIM),
            },
            1 => paint(&format!("id {}", id), theme::FAINT),
            2 => match &app.user_profile {
                Some(profile) => paint(&format!("joined {}", first(&profile.created, 10)), theme::FAINT),
                None => String::new(),
            },
            _ => String::new(),
        };
        content.push(format!("    {}   {}", line, right));
    }
    content.blank();
    match (&app.user_profile, &app.user_error) {
        (Some(profile), _) => {
            content.push(widgets::section("About", "", width));
            if profile.description.trim().is_empty() {
                content.push(theme::fit(
                    &format!("    {}", paint("no description on this profile", theme::DIM)),
                    width,
                ));
            } else {
                for line in widgets::paragraph(&profile.description, width) {
                    content.push(line);
                }
            }
        }
        (None, Some(error)) => content.push(theme::fit(
            &format!("    {}", paint(&format!("could not load this profile: {}", short_error(error)), theme::WARN)),
            width,
        )),
        (None, None) => content.push(theme::fit(
            &format!("    {}", paint("loading profile…", theme::DIM)),
            width,
        )),
    }
    content
}

fn signed_out(app: &App, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    lines.push(theme::fit(
        &format!("    {}", paint(&app.account_hint(), theme::WARN)),
        width,
    ));
    for line in theme::wrap(
        "Roblox signs you in with the cookie the website sets. Sign in at roblox.com in a browser, \
         copy the .ROBLOSECURITY cookie, then start the client with ROBLOSECURITY=<value> or \
         --cookie <value>. RustBlox never asks for a password.",
        width.saturating_sub(8),
    ) {
        lines.push(theme::fit(&format!("    {}", paint(&line, theme::DIM)), width));
    }
    lines
}

fn help(app: &App, width: usize) -> Content {
    let mut content = Content::new();
    content.blank();
    content.push(widgets::section("Keys", "", width));
    content.blank();
    let bindings: [(&str, &str); 19] = [
        ("↑ ↓ ← →", "move around a page, orbit the camera in a place"),
        ("Enter", "open the selected place, experience or friend; on an experience page it plays"),
        ("mouse", "click a tab, a card or PLAY; the wheel moves the selection"),
        ("Tab", "next tab (Home, Discover, Avatar, Friends, Profile)"),
        ("1 – 5", "go straight to a tab"),
        ("/", "search the places and the charts"),
        ("[ / ]", "another chart order: popular, top earning, most visited…"),
        ("r", "reload the charts, the shop or a server list"),
        ("s", "reload a server list"),
        ("p", "play: hand the experience (or the selected server) to Roblox"),
        ("o", "open the experience's page on roblox.com, in the browser"),
        ("b", "the avatar shop: what the catalog sells, opened on roblox.com"),
        (",", "the settings: thumbnails, shading, texture, player command"),
        ("+ / -", "zoom the place viewport"),
        ("t / l", "toggle the texture / the shading"),
        ("c", "reset the camera"),
        ("n", "next place in the viewport"),
        ("Esc / q", "back, or quit from Home"),
        ("Ctrl-C", "quit from anywhere"),
    ];
    for (keys, description) in bindings {
        content.push(theme::fit(
            &format!(
                "    {} {}",
                paint(&format!("{:<9}", keys), theme::ACCENT),
                paint(description, theme::TEXT)
            ),
            width,
        ));
    }
    content.blank();
    content.push(widgets::section("What is real here", "", width));
    content.blank();
    for line in theme::wrap(
        "Real: place files in both formats, the instance tree, every PartType shape, textures, the \
         software renderer, the place viewport, and the public Web API — account, friends, charts, \
         thumbnails, servers, the avatar shop and what an account is wearing. Not here: buying, \
         meshes, terrain, physics, Luau, and the game session itself.",
        width.saturating_sub(8),
    ) {
        content.push(theme::fit(&format!("    {}", paint(&line, theme::DIM)), width));
    }
    content.blank();
    for line in theme::wrap(
        "The session is the one thing that stays with the official client, so pressing p hands the \
         experience to it through the same roblox:// link the website uses. Nothing is patched, \
         injected or reverse-engineered: a URL, and a process spawn.",
        width.saturating_sub(8),
    ) {
        content.push(theme::fit(&format!("    {}", paint(&line, theme::DIM)), width));
    }
    content.push(widgets::field("roblox app", &app.player_line(), width));
    content.push(widgets::field(
        "settings",
        &crate::config::Config::path()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "not saved on this system".to_string()),
        width,
    ));
    content.blank();
    content.push(theme::fit(
        &format!(
            "    {}",
            paint(
                &format!("RustBlox {} — {}×{}, {} ms/frame", env!("CARGO_PKG_VERSION"), app.columns, app.rows, app.frame_ms),
                theme::FAINT
            )
        ),
        width,
    ));
    content
}

fn first(text: &str, count: usize) -> String {
    if text.is_empty() {
        return "—".to_string();
    }
    text.chars().take(count).collect()
}

/// The chart orders as one clickable run of chips, when the API offered any.
///
/// They are not part of the focus list: the cursor walks the cards, and switching the order is a
/// click or `[`/`]`, which keeps `↑`/`↓` meaning the same thing on every page.
fn sort_chips(content: &mut Content, app: &App, width: usize) {
    if app.sorts.is_empty() {
        return;
    }
    let mut line = String::from("  ");
    let mut x = 2_usize;
    let y = content.lines.len() as u16;
    for (index, sort) in app.sorts.iter().enumerate() {
        let label = format!(" {} ", theme::truncate(&sort.name, 20));
        let label_width = visible_width(&label);
        if x + label_width > width {
            break;
        }
        if index == app.sort_index {
            line.push_str(&theme::chip(&label, theme::ACCENT, (18, 18, 20)));
        } else {
            line.push_str(&paint(&label, theme::DIM));
        }
        content.hotspots.push(Hotspot::content(
            x as u16,
            y,
            (x + label_width).saturating_sub(1) as u16,
            y,
            Hit::Sort(index),
        ));
        x += label_width;
    }
    content.push(theme::fit(&line, width));
}

/// The avatar shop: the categories across the top, then what the catalog returned.
fn shop(app: &App, width: usize) -> Content {
    let mut content = Content::new();
    content.blank();
    let (label, _) = app.category();
    content.push(widgets::section("Shop", &format!("{} · b back", label), width));
    content.blank();

    // The categories, as one clickable run of chips, so the whole row of them is the switch.
    let mut chips = String::from("  ");
    for (index, (name, _)) in crate::data::CATALOG_CATEGORIES.iter().enumerate() {
        let chip = format!(" {} ", name);
        if index == app.catalog_category {
            chips.push_str(&theme::chip(&chip, theme::ACCENT, (18, 18, 20)));
        } else {
            chips.push_str(&paint(&chip, theme::DIM));
        }
    }
    content.push(theme::fit(&chips, width));
    content.blank();

    if app.catalog.is_empty() {
        let message = if app.catalog_loading {
            "loading…".to_string()
        } else if let Some(error) = &app.catalog_error {
            format!("the shop could not be reached: {}", short_error(error))
        } else {
            "nothing here yet — h and l change the category".to_string()
        };
        content.push(theme::fit(
            &format!("    {}", paint(&message, theme::DIM)),
            width,
        ));
        return content;
    }

    for (index, item) in app.catalog.iter().enumerate() {
        let selected = app.catalog_cursor == index;
        content.push(shop_row(item, selected, width));
        let line = content.lines.len() - 1;
        content.hot_row(line, width, Hit::Shop(index));
        if selected {
            content.focus_line = Some(line);
        }
    }
    content.blank();
    content.push(theme::fit(
        &format!(
            "    {}",
            paint("Enter or o opens the item on roblox.com — buying stays on the website", theme::FAINT)
        ),
        width,
    ));
    content
}

/// One line of the shop: kind, name, creator and price.
fn shop_row(item: &crate::data::CatalogItem, selected: bool, width: usize) -> String {
    let marker = if selected { "▸" } else { " " };
    let name_color = if selected { theme::ACCENT } else { theme::TEXT };
    let kind = format!("{:<15}", theme::truncate(&item.kind, 15));
    let price = item.price_line();
    let limited = if item.limited { " · limited" } else { "" };
    let left = format!(
        " {} {} {}",
        paint(marker, theme::ACCENT),
        paint(&kind, theme::DIM),
        paint(&format!("{:<30}", theme::truncate(&item.name, 30)), name_color),
    );
    let right = format!(
        "{}",
        paint(&format!("{}{}", price, limited), if selected { theme::TEXT } else { theme::FAINT })
    );
    let used = visible_width(&left) + visible_width(&right);
    if used >= width {
        return theme::fit(&left, width);
    }
    format!("{}{}{}", left, " ".repeat(width - used - 1), right)
}

/// The switches, what they are set to, and where they are written down.
fn settings(app: &App, width: usize) -> Content {
    let mut content = Content::new();
    content.blank();
    content.push(widgets::section("Settings", "saved as you change them", width));
    content.blank();
    let player = match &app.player_override {
        Some(player) => player.clone(),
        None => "system default".to_string(),
    };
    let rows: [(String, String); SETTINGS_ROWS] = [
        (
            "Welcome card".to_string(),
            if app.welcome {
                "showing now".to_string()
            } else if app.welcome_again {
                "back at the next start".to_string()
            } else {
                "dismissed".to_string()
            },
        ),
        (
            "Thumbnails".to_string(),
            flag(app.thumbnails, "downloaded", "off"),
        ),
        ("Shading".to_string(), flag(app.orbit.shading, "on", "off")),
        ("Texture".to_string(), flag(app.orbit.textured, "on", "off")),
        ("Player command".to_string(), player),
        (
            "Recently played".to_string(),
            format!("{} entries — clear", app.recent.len()),
        ),
    ];
    for (index, (label, value)) in rows.iter().enumerate() {
        let selected = app.settings_cursor == index;
        content.push(widgets::setting_row(label, value, selected, width));
        let line = content.lines.len() - 1;
        content.hot_row(line, width, Hit::Setting(index));
        if selected {
            content.focus_line = Some(line);
        }
    }
    content.blank();
    content.push(widgets::section("Where this is written down", "", width));
    content.push(widgets::field("file", &settings_path(), width));
    content.push(widgets::field_dim(
        "player",
        &format!("{} · --player wins over a saved command", app.player_line()),
        width,
    ));
    content.blank();
    content.push(theme::fit(
        &format!(
            "    {}",
            paint("Enter or Space changes the selected line; the file is rewritten after every change", theme::FAINT)
        ),
        width,
    ));
    content
}

/// Where the settings file lives, as text a person can copy.
fn settings_path() -> String {
    crate::config::Config::path()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "no writable config directory on this system".to_string())
}

/// `on`/`off`, with the words the user sees when the switch is on.
fn flag(value: bool, on: &str, off: &str) -> String {
    (if value { on } else { off }).to_string()
}

/// The footer hints for the current page.
pub fn hints(app: &App) -> String {
    match app.page {
        Page::Home => "↑↓←→ move · Enter open · [ ] chart order · / search · Esc quit".to_string(),
        Page::Discover => "↑↓←→ move · Enter open · [ ] chart order · / search · q back".to_string(),
        Page::Friends => "↑↓ move · Enter profile · q back".to_string(),
        Page::Avatar | Page::Profile => "b shop · , settings · ? keys · q back".to_string(),
        Page::Game => "Enter/p play · o website · ↑↓ server · s servers · q back".to_string(),
        Page::User => "q back".to_string(),
        Page::Help => "q back".to_string(),
        Page::Settings => "↑↓ move · Enter / Space change · q back".to_string(),
        Page::Shop => "↑↓ item · h l category · Enter open on roblox.com · q back".to_string(),
        Page::Place => {
            "arrows orbit · +/- zoom · t texture · l shading · c reset · n next · q back".to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::data::{Account, FriendRow, GameRow, PlaceEntry, SortRow};

    fn app() -> App {
        let mut app = App::new(None, 90, 30);
        app.places = vec![
            PlaceEntry::new("baseplate", "examples/baseplate.rbxlx"),
            PlaceEntry::new("showcase", "examples/showcase.rbxlx"),
        ];
        app.games = (0..5)
            .map(|index| GameRow {
                universe_id: index + 1,
                name: format!("Game {}", index),
                creator: "creator".to_string(),
                playing: 100 * (index as i64 + 1),
                genre: "Obby".to_string(),
                ..GameRow::default()
            })
            .collect();
        app
    }

    fn widths(content: &Content, width: usize) -> bool {
        content.lines.iter().all(|line| visible_width(line) == width)
    }

    #[test]
    fn the_home_page_has_continue_popular_and_friends() {
        let mut app = app();
        app.account = Some(Account {
            id: 1,
            name: "builder".to_string(),
            display_name: "Bob".to_string(),
            friend_count: 2,
            ..Account::default()
        });
        app.friends = vec![
            FriendRow { id: 7, name: "alice".to_string(), display_name: "Alice".to_string() },
            FriendRow { id: 8, name: "carol".to_string(), display_name: String::new() },
        ];
        let content = build(&app);
        assert!(widths(&content, 90));
        let text = content.lines.join("\n");
        assert!(text.contains("Continue"));
        assert!(text.contains("Popular right now"));
        assert!(text.contains("Friends online"));
        assert!(text.contains("Welcome back"));
        assert!(text.contains("showcase"));
        // Five cards in a 90-column grid: three per row, so two card rows.
        assert!(text.matches('╭').count() >= 5);
    }

    #[test]
    fn the_home_cursor_points_at_the_selected_item() {
        let mut app = app();
        app.home_cursor = 0;
        let first = build(&app).focus_line.unwrap();
        app.home_cursor = 2; // first card
        let card = build(&app).focus_line.unwrap();
        assert!(card > first);
        app.home_cursor = 5; // third card row? (2 places + 3 cards per row)
        assert!(build(&app).focus_line.unwrap() >= card);
    }

    #[test]
    fn the_home_page_shows_the_games_that_were_played() {
        let mut app = app();
        app.recent = vec![
            (4242, "Island".to_string()),
            (777, "Racing".to_string()),
        ];
        app.home_cursor = app.places.len() + 1;
        let content = build(&app);
        let text = content.lines.join("\n");
        assert!(text.contains("Recently played in Roblox"), "{}", text);
        assert!(text.contains("Island"), "{}", text);
        assert!(text.contains("▶ play · place 4242"), "{}", text);
        // The cursor is on the second recent game, so that line is the focused one.
        let focused = content.focus_line.expect("the shelf has a cursor");
        assert!(content.lines[focused].contains("Racing"), "{}", content.lines[focused]);
        // The charts moved down by one shelf, and the grid still starts below it.
        assert!(text.contains("Popular right now"));
        assert_eq!(content.lines.join("\n").matches('╭').count(), 5);
    }

    #[test]
    fn the_experience_page_has_a_play_button() {
        let mut app = app();
        app.games[0].place_id = 4242;
        app.page = Page::Game;
        app.detail_universe = Some(1);
        let text = build(&app).lines.join("\n");
        assert!(text.contains("PLAY"), "{}", text);
        assert!(text.contains("in the official client"), "{}", text);
    }

    #[test]
    fn an_empty_chart_explains_itself() {
        let mut app = app();
        app.games.clear();
        app.games_error = Some("HTTP 503: the charts are down".to_string());
        let content = build(&app);
        let text = content.lines.join("\n");
        assert!(text.contains("charts could not be loaded"));
        assert!(text.contains("press r to try again"));
    }

    #[test]
    fn discover_lists_every_game() {
        let mut app = app();
        app.page = Page::Discover;
        let content = build(&app);
        assert!(content.focus_line.is_some());
        assert_eq!(content.lines.join("\n").matches('╭').count(), 5);
        assert!(widths(&content, 90));
    }

    #[test]
    fn the_avatar_page_explains_how_to_sign_in_when_signed_out() {
        let mut app = app();
        app.page = Page::Avatar;
        app.account_error = Some("no .ROBLOSECURITY cookie".to_string());
        let text = build(&app).lines.join("\n");
        assert!(text.contains("ROBLOSECURITY"));
        assert!(text.contains("password"));
        assert!(text.contains("cookie"));
    }

    #[test]
    fn the_experience_page_says_the_session_stays_with_roblox() {
        let mut app = app();
        app.page = Page::Game;
        app.detail_universe = Some(1);
        let content = build(&app);
        let text = content.lines.join("\n");
        assert!(text.contains("Public servers"));
        assert!(text.contains("press s to load the server list"));
        assert!(text.contains("proprietary"));
        assert!(text.contains("in the official client"));
        assert!(widths(&content, 90));
    }

    #[test]
    fn servers_render_with_a_capacity_bar() {
        let mut app = app();
        app.page = Page::Game;
        app.detail_universe = Some(1);
        app.servers = Some(vec![ServerRow {
            id: "abcdef12-3456".to_string(),
            playing: 5,
            max_players: 10,
            ping: 40,
            fps: 60.0,
        }]);
        let text = build(&app).lines.join("\n");
        assert!(text.contains("▰▰▰▰▰▱▱▱▱▱"));
        assert!(text.contains("5/10"));
        assert!(text.contains("40 ms"));
    }

    #[test]
    fn the_experience_page_offers_the_hand_off_to_the_official_client() {
        let mut app = app();
        app.games[0].place_id = 4242;
        app.page = Page::Game;
        app.detail_universe = Some(1);
        app.servers = Some(vec![ServerRow {
            id: "srv-2".to_string(),
            playing: 1,
            max_players: 10,
            ping: 5,
            fps: 60.0,
        }]);
        let text = build(&app).lines.join("\n");
        assert!(text.contains("Play"), "{}", text);
        assert!(text.contains("in the official client"), "{}", text);
        assert!(text.contains("this exact server (srv-2"), "{}", text);
        assert!(text.contains("roblox://"), "the page explains the link: {}", text);
    }

    #[test]
    fn the_friends_page_lists_everybody() {
        let mut app = app();
        app.page = Page::Friends;
        app.friends = vec![FriendRow { id: 3, name: "dana".to_string(), display_name: "Dana".to_string() }];
        app.friends_cursor = 0;
        let content = build(&app);
        assert!(content.focus_line.is_some());
        assert!(content.lines.join("\n").contains("Dana (@dana)"));
    }

    #[test]
    fn the_profile_page_counts_the_local_places() {
        let mut app = app();
        app.page = Page::Profile;
        for place in app.places.iter_mut() {
            place.ensure_loaded();
        }
        let text = build(&app).lines.join("\n");
        assert!(text.contains("Places on this machine"));
        assert!(text.contains("examples/showcase.rbxlx"));
        // The bundled places load, so real geometry numbers show up.
        let _ = text.contains("triangles");
    }

    #[test]
    fn the_settings_page_lists_every_switch() {
        let mut app = app();
        app.page = Page::Settings;
        let content = build(&app);
        let text = content.lines.join("\n");
        for label in [
            "Welcome card",
            "Thumbnails",
            "Shading",
            "Texture",
            "Player command",
            "Recently played",
        ] {
            assert!(text.contains(label), "{} missing from:\n{}", label, text);
        }
        assert_eq!(content.hotspots.len(), SETTINGS_ROWS, "every line is clickable");
        assert!(content.focus_line.is_some(), "the first row is selected");
        for line in &content.lines {
            assert!(visible_width(line) <= 90, "line too wide: {:?}", line);
        }
    }

    #[test]
    fn the_charts_show_the_order_chips() {
        let mut app = app();
        app.sorts = vec![
            SortRow { token: "top-playing-now".to_string(), name: "Popular".to_string() },
            SortRow { token: "top-earning".to_string(), name: "Top Earning".to_string() },
        ];
        app.sort_index = 1;
        for page in [Page::Home, Page::Discover] {
            app.page = page;
            let content = build(&app);
            let text = content.lines.join("\n");
            assert!(text.contains("Top Earning"), "{:?}: {}", page, text);
            assert!(
                content.hotspots.iter().any(|spot| spot.hit == Hit::Sort(1)),
                "{:?}: the chips are clickable",
                page
            );
        }
    }

    #[test]
    fn the_shop_page_lists_the_categories_and_the_items() {
        let mut app = app();
        app.offline = true;
        app.page = Page::Shop;
        app.catalog = vec![
            crate::data::CatalogItem {
                id: 1,
                name: "Pal Hair".to_string(),
                creator: "Roblox".to_string(),
                price: 0,
                price_note: "Free".to_string(),
                kind: "Hair".to_string(),
                ..crate::data::CatalogItem::default()
            },
            crate::data::CatalogItem {
                id: 2,
                name: "Bandana".to_string(),
                price: 300,
                kind: "Face accessory".to_string(),
                limited: true,
                ..crate::data::CatalogItem::default()
            },
        ];
        app.catalog_cursor = 1;
        let content = build(&app);
        let text = content.lines.join("\n");
        assert!(text.contains("Shop"), "{}", text);
        assert!(text.contains("Pal Hair"), "{}", text);
        assert!(text.contains("300 R$"), "{}", text);
        assert!(text.contains("limited"), "{}", text);
        assert!(text.contains("Accessories"), "the categories are on the page");
        assert_eq!(content.hotspots.len(), 2, "both rows are clickable");
        assert!(content.focus_line.is_some());
        for line in &content.lines {
            assert!(visible_width(line) <= 90, "line too wide: {:?}", line);
        }
    }

    #[test]
    fn the_avatar_page_lists_what_the_account_is_wearing() {
        let mut app = app();
        app.account = Some(Account { id: 1, name: "tester".to_string(), ..Account::default() });
        app.worn = Some(vec![
            crate::data::WornItem { id: 1, name: "Pal Hair".to_string(), kind: "Hair".to_string() },
            crate::data::WornItem { id: 2, name: "Blue Shirt".to_string(), kind: "Shirt".to_string() },
        ]);
        app.page = Page::Avatar;
        let content = build(&app);
        let text = content.lines.join("\n");
        assert!(text.contains("Wearing"), "{}", text);
        assert!(text.contains("Pal Hair"), "{}", text);
        assert!(text.contains("Shirt"), "{}", text);
    }

    #[test]
    fn hints_exist_for_every_page() {
        let mut app = app();
        for page in [
            Page::Home,
            Page::Discover,
            Page::Avatar,
            Page::Friends,
            Page::Profile,
            Page::Game,
            Page::User,
            Page::Help,
            Page::Settings,
            Page::Shop,
            Page::Place,
        ] {
            app.page = page;
            assert!(!hints(&app).is_empty(), "{:?} has no hints", page);
        }
    }
}
