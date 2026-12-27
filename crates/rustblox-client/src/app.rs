//! The application: the home screen's state, its tabs, and what every key press does.
//!
//! This is the part of the Roblox client a player sits in when they are *not* in a game: the
//! home shelf, Discover, their avatar, their friends, their profile. The state machine is
//! deliberately separate from drawing and from the terminal, so it can be driven head-lessly in
//! tests: [`App::handle`] takes a [`Key`] and returns a [`Command`] the event loop has to act on.

use crate::data::{
    self, Account, CatalogItem, FriendRow, GameRow, PlaceEntry, ServerRow, SortRow, UserProfile,
    WornItem,
};
use crate::launch::{self, Launch};
use crate::terminal::Key;
use crate::theme;
use crate::thumbs::{self, Thumb, Thumbs};
use crate::widgets;
use rustblox_core::{Camera, Result};
use rustblox_render::{RenderOptions, Texture};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

/// Which page is showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// The start page: continue playing, popular, friends.
    Home,
    /// The chart of popular experiences.
    Discover,
    /// The signed-in account's avatar and about text.
    Avatar,
    /// The friends list.
    Friends,
    /// Account facts and the places on this machine.
    Profile,
    /// One experience, with its servers.
    Game,
    /// One user (a friend), with their profile.
    User,
    /// Key bindings and what RustBlox is.
    Help,
    /// The switches this client offers, remembered between runs.
    Settings,
    /// The avatar shop: what the catalog sells, straight from `catalog.roblox.com`.
    Shop,
    /// A loaded place, with the live 3D viewport — the closest thing to being in the game.
    Place,
}

/// The tabs of the top navigation, in order.
pub const TABS: [Page; 5] = [Page::Home, Page::Discover, Page::Avatar, Page::Friends, Page::Profile];

impl Page {
    /// The label on the tab.
    pub fn tab_title(self) -> &'static str {
        match self {
            Page::Home => "Home",
            Page::Discover => "Discover",
            Page::Avatar => "Avatar",
            Page::Friends => "Friends",
            Page::Profile => "Profile",
            Page::Game => "Experience",
            Page::User => "Player",
            Page::Help => "Help",
            Page::Settings => "Settings",
            Page::Shop => "Shop",
            Page::Place => "Place",
        }
    }

    /// The tab this page belongs to, for the highlight in the top bar.
    pub fn tab_index(self) -> Option<usize> {
        TABS.iter().position(|tab| *tab == self)
    }

    /// The name [`crate::config`] stores for this tab, i.e. what `--page` also accepts.
    pub fn config_name(self) -> &'static str {
        match self {
            Page::Home => "home",
            Page::Discover => "discover",
            Page::Avatar => "avatar",
            Page::Friends => "friends",
            Page::Profile => "profile",
            Page::Game => "game",
            Page::User => "user",
            Page::Help => "help",
            Page::Settings => "settings",
            Page::Shop => "shop",
            Page::Place => "place",
        }
    }

    /// Whether the page is one of the tabs.
    pub fn is_tab(self) -> bool {
        self.tab_index().is_some()
    }
}

/// What the event loop has to do after a key press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Nothing beyond redrawing.
    None,
    /// Leave the client.
    Quit,
    /// Fetch the charts again.
    Refresh,
}

/// Something a click can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// Switch to a tab (the top bar).
    Tab(Page),
    /// Select an item on the home page's focus list and open it.
    Home(usize),
    /// Select a card on Discover and open it.
    Discover(usize),
    /// Select a friend and open their profile.
    Friend(usize),
    /// Select one of the servers on an experience page.
    Server(usize),
    /// The PLAY button.
    Play,
    /// The "open on roblox.com" line.
    OpenUrl,
    /// One line of the settings list: select it and change it.
    Setting(usize),
    /// One item on the shop page: select it and open its page on the website.
    Shop(usize),
    /// One chart order chip: switch the charts to it.
    Sort(usize),
}

/// How many switches the Settings page lists.
pub const SETTINGS_ROWS: usize = 6;

/// A clickable area of the screen, in 1-based terminal cells, inclusive on both ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotspot {
    /// Leftmost column.
    pub x0: u16,
    /// Top row.
    pub y0: u16,
    /// Rightmost column.
    pub x1: u16,
    /// Bottom row.
    pub y1: u16,
    /// What a click there does.
    pub hit: Hit,
}

impl Hotspot {
    /// A rectangle from a content position (0-based cells inside the page body).
    pub fn content(x0: u16, y0: u16, x1: u16, y1: u16, hit: Hit) -> Hotspot {
        Hotspot { x0, y0, x1, y1, hit }
    }

    /// Whether a click landed inside.
    pub fn contains(&self, x: u16, y: u16) -> bool {
        x >= self.x0 && x <= self.x1 && y >= self.y0 && y <= self.y1
    }
}

/// The orbit camera plus the render toggles of the place viewport.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orbit {
    /// Rotation around the vertical axis, degrees.
    pub yaw: f32,
    /// Elevation, degrees, kept inside `-85..=85`.
    pub pitch: f32,
    /// Distance from the centre; `None` fits the whole place.
    pub distance: Option<f32>,
    /// Whether directional shading is on.
    pub shading: bool,
    /// Whether the built-in checkerboard texture is on.
    pub textured: bool,
}

impl Default for Orbit {
    fn default() -> Self {
        Orbit { yaw: 45.0, pitch: 30.0, distance: None, shading: true, textured: false }
    }
}

impl Orbit {
    /// Turns the camera, wrapping the yaw and clamping the pitch.
    pub fn rotate(&mut self, yaw: f32, pitch: f32) {
        self.yaw = (self.yaw + yaw).rem_euclid(360.0);
        self.pitch = (self.pitch + pitch).clamp(-85.0, 85.0);
    }

    /// Zooms in (`factor < 1`) or out (`factor > 1`) relative to the current distance.
    pub fn zoom(&mut self, factor: f32, bounds: &rustblox_core::Aabb) {
        let current = self.distance.unwrap_or_else(|| default_distance(bounds));
        self.distance = Some((current * factor).clamp(1.0, 1_000_000.0));
    }

    /// Back to the framing the place was opened with.
    pub fn reset(&mut self) {
        *self = Orbit::default();
    }
}

/// The distance that fits a scene's bounding box, used as the starting point for zooming.
pub fn default_distance(bounds: &rustblox_core::Aabb) -> f32 {
    if bounds.is_empty() {
        return 20.0;
    }
    let radius = bounds.size().length() * 0.5;
    (radius * 2.2).max(2.0)
}

/// One unit of background work.
#[derive(Clone, Debug)]
enum Job {
    Account(String),
    Games { token: String, cookie: Option<String> },
    Sorts(Option<String>),
    GameIcon { universe_id: u64, cookie: Option<String> },
    UserIcon { user_id: u64, cookie: Option<String> },
    Servers { universe_id: u64, cookie: Option<String> },
    User { user_id: u64, cookie: Option<String> },
    PlaceId { universe_id: u64, cookie: Option<String> },
    Catalog { category: u32, cookie: Option<String> },
    Worn { user_id: u64, cookie: Option<String> },
}

/// What the background work produced.
enum JobDone {
    Account(Result<(Account, Vec<FriendRow>)>),
    Games { token: String, result: Result<Vec<GameRow>> },
    Sorts(Result<Vec<SortRow>>),
    GameIcon { universe_id: u64, result: Result<Texture> },
    UserIcon { user_id: u64, result: Result<Texture> },
    Servers { universe_id: u64, result: Result<Vec<ServerRow>> },
    User { user_id: u64, result: Result<UserProfile> },
    PlaceId { universe_id: u64, result: Result<u64> },
    Catalog { category: u32, result: Result<Vec<CatalogItem>> },
    Worn { user_id: u64, result: Result<Vec<WornItem>> },
}

/// The whole client state.
pub struct App {
    /// The page that is showing.
    pub page: Page,
    /// Where "back" goes from a detail page.
    pub return_page: Page,
    /// The places on this machine.
    pub places: Vec<PlaceEntry>,
    /// Games launched from this client, newest first: `(place_id, name)`.
    pub recent: Vec<(u64, String)>,
    /// The charts.
    pub games: Vec<GameRow>,
    /// The orders the charts can be shown in (`games.roblox.com/v1/games/sorts`).
    pub sorts: Vec<SortRow>,
    /// Which of [`App::sorts`] the charts use.
    pub sort_index: usize,
    /// Whether the sort list is being fetched.
    pub sorts_loading: bool,
    /// The account's friends.
    pub friends: Vec<FriendRow>,
    /// The signed-in account.
    pub account: Option<Account>,
    /// Why the account lookup failed.
    pub account_error: Option<String>,
    /// Why the chart fetch failed.
    pub games_error: Option<String>,
    /// Whether the chart fetch is in flight.
    pub games_loading: bool,
    /// The image caches.
    pub thumbs: Thumbs,
    /// The cursor on the home page (places first, then cards).
    pub home_cursor: usize,
    /// The cursor on Discover.
    pub discover_cursor: usize,
    /// The cursor in the friends list.
    pub friends_cursor: usize,
    /// Which place the viewport shows, as an index into [`App::places`].
    pub open_place: usize,
    /// The universe the experience page is about.
    pub detail_universe: Option<u64>,
    /// The servers of that universe, once fetched.
    pub servers: Option<Vec<ServerRow>>,
    /// Which server on the experience page is selected.
    pub servers_cursor: usize,
    /// Why the server list is empty.
    pub servers_error: Option<String>,
    /// Whether the server fetch is in flight.
    pub servers_loading: bool,
    /// The user the profile page is about.
    pub detail_user: Option<u64>,
    /// That user's profile, once fetched.
    pub user_profile: Option<UserProfile>,
    /// Why the profile fetch failed.
    pub user_error: Option<String>,
    /// The viewport camera.
    pub orbit: Orbit,
    /// The search box, when it is open.
    pub search: Option<String>,
    /// The applied filter.
    pub filter: String,
    /// A short message shown in the footer.
    pub status: String,
    /// A hand-off to the official client waiting to be performed by the event loop.
    pub pending_launch: Option<Launch>,
    /// A URL waiting to be opened in the browser (the parts of the site RustBlox does not cover).
    pub pending_url: Option<String>,
    /// Everything a click can hit, in screen coordinates, rebuilt by every frame.
    pub hotspots: Vec<Hotspot>,
    /// The `roblox://` opener the user asked for with `--player`, if any.
    pub player_override: Option<String>,
    /// The official client, when one was found on this machine.
    pub player: Option<String>,
    /// Terminal width.
    pub columns: u32,
    /// Terminal height.
    pub rows: u32,
    /// How far the current page is scrolled, in lines.
    pub scroll: usize,
    /// A "lines 4–12 of 30" note, filled in by the frame when a page overflows.
    pub scroll_note: String,
    /// How long the last frame took.
    pub frame_ms: u128,
    /// Whether the one-time welcome card is on screen.
    pub welcome: bool,
    /// Set from the Settings page: show the welcome card again the next time the client starts.
    pub welcome_again: bool,
    /// Whether thumbnails are downloaded at all (the Settings page can turn them off).
    pub thumbnails: bool,
    /// Whether the network is off limits (`--offline`), which every fetch checks.
    pub offline: bool,
    /// Which settings row is selected.
    pub settings_cursor: usize,
    /// The shop, as the catalog last returned it.
    pub catalog: Vec<CatalogItem>,
    /// Why the shop is empty.
    pub catalog_error: Option<String>,
    /// Whether a catalog request is in flight.
    pub catalog_loading: bool,
    /// Which shop row is selected.
    pub catalog_cursor: usize,
    /// Which entry of [`data::CATALOG_CATEGORIES`] the shop is showing.
    pub catalog_category: usize,
    /// What the signed-in account is wearing, once the avatar API answered.
    pub worn: Option<Vec<WornItem>>,
    /// Why the wardrobe is empty.
    pub worn_error: Option<String>,
    /// Whether the wardrobe request is in flight.
    pub worn_loading: bool,
    /// Set when a setting changed, so the event loop can write the file.
    pub settings_dirty: bool,
    /// Whether the frame has to be repainted; cleared by [`crate::view::frame`].
    pub dirty: bool,
    /// The camera/scene key the cached viewport was rendered for.
    pub viewport_key: Option<u64>,
    /// The last rendered viewport, reused when nothing about it changed.
    pub viewport_lines: Vec<String>,
    /// Whether the client should keep running.
    pub running: bool,
    cookie: Option<String>,
    sender: Sender<JobDone>,
    receiver: Receiver<JobDone>,
}

impl App {
    /// A fresh client, optionally with a `.ROBLOSECURITY` cookie.
    pub fn new(cookie: Option<String>, columns: u32, rows: u32) -> App {
        // Nothing is parsed before the first frame: the shelf says "loading…" and the files are
        // read one per poll, selected place first, so the window appears immediately.
        let places = data::discover();
        let (sender, receiver) = mpsc::channel();
        let status = if places.is_empty() {
            "no place files found — pass --place <file> to open one".to_string()
        } else {
            format!(
                "{} place{} on this machine",
                places.len(),
                if places.len() == 1 { "" } else { "s" }
            )
        };
        App {
            page: Page::Home,
            return_page: Page::Home,
            places,
            recent: Vec::new(),
            games: Vec::new(),
            sorts: Vec::new(),
            sort_index: 0,
            sorts_loading: false,
            friends: Vec::new(),
            account: None,
            account_error: None,
            games_error: None,
            games_loading: false,
            thumbs: Thumbs::new(),
            home_cursor: 0,
            discover_cursor: 0,
            friends_cursor: 0,
            open_place: 0,
            detail_universe: None,
            servers: None,
            servers_cursor: 0,
            servers_error: None,
            servers_loading: false,
            detail_user: None,
            user_profile: None,
            user_error: None,
            orbit: Orbit::default(),
            search: None,
            filter: String::new(),
            status,
            pending_launch: None,
            pending_url: None,
            hotspots: Vec::new(),
            player_override: None,
            player: None,
            columns,
            rows,
            scroll: 0,
            scroll_note: String::new(),
            frame_ms: 0,
            welcome: false,
            welcome_again: false,
            thumbnails: true,
            offline: false,
            settings_cursor: 0,
            settings_dirty: false,
            catalog: Vec::new(),
            catalog_error: None,
            catalog_loading: false,
            catalog_cursor: 0,
            catalog_category: 0,
            worn: None,
            worn_error: None,
            worn_loading: false,
            dirty: true,
            viewport_key: None,
            viewport_lines: Vec::new(),
            running: true,
            cookie,
            sender,
            receiver,
        }
    }

    /// Adds a place to the front of the shelf (used by `--place`).
    pub fn push_place(&mut self, name: String, path: String) {
        let mut place = PlaceEntry::new(name, path);
        place.ensure_loaded();
        self.places.insert(0, place);
    }

    // ---------------------------------------------------------------------------------
    // Derived views of the data
    // ---------------------------------------------------------------------------------

    /// The query in lower case, for filtering.
    pub fn query(&self) -> String {
        self.filter.trim().to_lowercase()
    }

    /// The places the shelf shows, filtered by the search box.
    pub fn visible_places(&self) -> Vec<&PlaceEntry> {
        let query = self.query();
        self.places
            .iter()
            .filter(|place| {
                query.is_empty()
                    || place.name.to_lowercase().contains(&query)
                    || place.path.to_lowercase().contains(&query)
            })
            .collect()
    }

    /// The recently played games the search box lets through.
    pub fn visible_recent(&self) -> Vec<&(u64, String)> {
        let query = self.query();
        self.recent
            .iter()
            .filter(|(_, name)| query.is_empty() || name.to_lowercase().contains(&query))
            .collect()
    }

    /// Remembers a game that was just handed to the official client, newest first.
    pub fn note_played(&mut self, place_id: u64, name: &str) {
        if place_id == 0 || name.is_empty() {
            return;
        }
        self.recent.retain(|(id, _)| *id != place_id);
        self.recent.insert(0, (place_id, name.to_string()));
        self.recent.truncate(6);
    }

    /// Plays a game straight from the home page's "recently played" shelf.
    pub fn replay_recent(&mut self, index: usize) {
        let item = match self.visible_recent().get(index) {
            Some(item) => (*item).clone(),
            None => return,
        };
        let launch = Launch::new(item.1.clone(), item.0, None);
        self.status = format!("handing over to Roblox: {}", launch.describe());
        self.pending_launch = Some(launch);
        self.note_played(item.0, &item.1);
    }

    /// The games the charts show, filtered by the search box.
    pub fn visible_games(&self) -> Vec<&GameRow> {
        let query = self.query();
        self.games.iter().filter(|game| game.matches(&query)).collect()
    }

    /// The game the detail page is about.
    pub fn detail_game(&self) -> Option<&GameRow> {
        let universe = self.detail_universe?;
        self.games.iter().find(|game| game.universe_id == universe)
    }

    /// How many cards fit in one row of the grid.
    pub fn grid_columns(&self) -> usize {
        widgets::per_row(self.columns.max(24) as usize, widgets::CARD_WIDTH)
    }

    /// How many focusable items the current page has.
    pub fn focus_len(&self) -> usize {
        match self.page {
            Page::Home => {
                self.visible_places().len() + self.visible_recent().len() + self.visible_games().len()
            }
            Page::Discover => self.visible_games().len(),
            Page::Friends => self.friends.len(),
            Page::Settings => SETTINGS_ROWS,
            Page::Shop => self.catalog.len(),
            _ => 0,
        }
    }

    /// The cursor of the current page.
    pub fn cursor(&self) -> usize {
        match self.page {
            Page::Home => self.home_cursor,
            Page::Discover => self.discover_cursor,
            Page::Friends => self.friends_cursor,
            Page::Settings => self.settings_cursor,
            Page::Shop => self.catalog_cursor,
            _ => 0,
        }
    }

    fn set_cursor(&mut self, value: usize) {
        match self.page {
            Page::Home => self.home_cursor = value,
            Page::Discover => self.discover_cursor = value,
            Page::Friends => self.friends_cursor = value,
            Page::Settings => self.settings_cursor = value,
            Page::Shop => self.catalog_cursor = value,
            _ => {}
        }
    }

    /// Moves the cursor by `delta`, wrapping inside the page's focus list.
    pub fn move_cursor(&mut self, delta: i32) {
        let len = self.focus_len();
        if len == 0 {
            return;
        }
        let current = self.cursor() as i32;
        let next = (current + delta).rem_euclid(len as i32);
        self.set_cursor(next as usize);
    }

    /// Moves the cursor by whole grid rows (used by the arrow keys on card grids).
    pub fn move_cursor_rows(&mut self, rows: i32) {
        let step = self.grid_columns().max(1) as i32 * rows;
        self.move_cursor(step);
    }

    // ---------------------------------------------------------------------------------
    // Navigation
    // ---------------------------------------------------------------------------------

    /// Handles a click or a wheel turn.
    pub fn handle_mouse(&mut self, mouse: crate::terminal::Mouse) {
        use crate::terminal::{MouseButton, MouseKind};
        match mouse.kind {
            MouseKind::Press(MouseButton::Left) => {
                self.click(mouse.x, mouse.y);
            }
            MouseKind::WheelUp => self.wheel(-1),
            MouseKind::WheelDown => self.wheel(1),
            _ => {}
        }
    }

    /// Acts on a click at a screen position, if it landed on something.
    pub fn click(&mut self, x: u16, y: u16) {
        let hit = self
            .hotspots
            .iter()
            .rev()
            .find(|spot| spot.contains(x, y))
            .map(|spot| spot.hit);
        let hit = match hit {
            Some(hit) => hit,
            None => return,
        };
        match hit {
            Hit::Tab(page) => self.go_tab(page),
            Hit::Home(index) => {
                self.home_cursor = index;
                self.activate();
            }
            Hit::Discover(index) => {
                self.discover_cursor = index;
                self.activate();
            }
            Hit::Friend(index) => {
                self.friends_cursor = index;
                self.activate();
            }
            Hit::Server(index) => {
                self.servers_cursor = index;
                self.status = format!("server {} selected", index + 1);
            }
            Hit::Play => self.start_play(),
            Hit::OpenUrl => self.open_in_browser(),
            Hit::Setting(index) => {
                self.settings_cursor = index;
                self.toggle_setting(index);
            }
            Hit::Shop(index) => {
                self.catalog_cursor = index;
                self.open_catalog_item(index);
            }
            Hit::Sort(index) => self.change_sort_to(index),
        }
    }

    /// Moves the cursor with the wheel, one row of whatever the page is showing.
    pub fn wheel(&mut self, delta: i32) {
        match self.page {
            Page::Home | Page::Discover => self.move_cursor_rows(delta),
            Page::Friends => self.move_cursor(delta * 3),
            Page::Game => self.move_server(delta),
            Page::Place => {}
            _ => self.move_cursor(delta),
        }
    }

    /// Switches to a tab, remembering nothing else.
    pub fn go_tab(&mut self, page: Page) {
        self.return_page = page;
        self.page = page;
        self.search = None;
        self.scroll = 0;
        self.clamp_cursor();
    }

    /// Clamps the cursor after the lists changed size.
    pub fn clamp_cursor(&mut self) {
        let len = self.focus_len();
        if len == 0 {
            self.set_cursor(0);
        } else if self.cursor() >= len {
            self.set_cursor(len - 1);
        }
    }

    /// Goes back one step: closes the search box, leaves a detail page, or quits.
    pub fn back(&mut self) -> Command {
        if self.search.is_some() {
            self.search = None;
            return Command::None;
        }
        if self.page.is_tab() {
            if self.page == Page::Home {
                self.running = false;
                return Command::Quit;
            }
            self.go_tab(Page::Home);
            return Command::None;
        }
        self.page = self.return_page;
        self.scroll = 0;
        self.clamp_cursor();
        Command::None
    }

    /// The chart order that is showing, once the API has offered any.
    pub fn sort(&self) -> Option<&SortRow> {
        self.sorts.get(self.sort_index)
    }

    /// Switches the charts to another order and asks for them again.
    pub fn change_sort(&mut self, delta: i32) {
        if self.sorts.is_empty() {
            return;
        }
        let count = self.sorts.len() as i32;
        let next = (self.sort_index as i32 + delta).rem_euclid(count) as usize;
        self.change_sort_to(next);
    }

    /// Switches to the order at `index`, if the API offered that many.
    pub fn change_sort_to(&mut self, index: usize) {
        if index >= self.sorts.len() {
            return;
        }
        self.sort_index = index;
        self.games = Vec::new();
        self.discover_cursor = 0;
        self.home_cursor = 0;
        self.status = format!("charts: {}", self.sorts[index].name);
        self.start_games_fetch();
    }

    /// The shop category that is showing.
    pub fn category(&self) -> (String, u32) {
        let (label, value) = data::CATALOG_CATEGORIES
            .get(self.catalog_category)
            .copied()
            .unwrap_or(data::CATALOG_CATEGORIES[0]);
        (label.to_string(), value)
    }

    /// Moves the shop to another category and asks for it.
    pub fn change_category(&mut self, delta: i32) {
        let count = data::CATALOG_CATEGORIES.len() as i32;
        let next = (self.catalog_category as i32 + delta).rem_euclid(count);
        self.catalog_category = next as usize;
        self.catalog = Vec::new();
        self.catalog_cursor = 0;
        self.start_catalog_fetch();
        let (label, _) = self.category();
        self.status = format!("shop: {}", label);
    }

    /// Asks for the selected shop category.
    pub fn start_catalog_fetch(&mut self) {
        let (label, _) = self.category();
        if self.offline {
            self.catalog_loading = false;
            self.catalog_error = Some("offline: the shop needs the network".to_string());
            self.status = "offline: --offline never touches the network".to_string();
            return;
        }
        self.catalog_loading = true;
        self.catalog_error = None;
        self.status = format!("loading the {} items…", label);
        let category = self.category().1;
        self.spawn(Job::Catalog { category, cookie: self.cookie.clone() });
    }

    /// Opens the selected item's page in the browser — buying stays on the website.
    pub fn open_catalog_item(&mut self, index: usize) {
        let item = match self.catalog.get(index) {
            Some(item) => item.clone(),
            None => {
                self.status = "nothing selected in the shop".to_string();
                return;
            }
        };
        self.status = format!("{} — {} on roblox.com", item.name, item.price_line());
        self.pending_url = Some(item.url());
    }

    /// Asks what the signed-in account is wearing.
    pub fn start_worn_fetch(&mut self) {
        let user_id = match &self.account {
            Some(account) => account.id,
            None => return,
        };
        if self.worn_loading || self.offline {
            return;
        }
        self.worn_loading = true;
        self.worn_error = None;
        self.spawn(Job::Worn { user_id, cookie: self.cookie.clone() });
    }

    /// Changes one row of the settings page and remembers that the file has to be rewritten.
    ///
    /// Every row is a switch, a cycle or a one-shot action, and each one says what it did in the
    /// footer. Nothing here touches the disk: the event loop saves, which keeps this testable.
    pub fn toggle_setting(&mut self, index: usize) {
        self.dirty = true;
        match index {
            0 => {
                // Not shown right now — it comes back the next time the client starts, which is
                // what somebody asking for it again actually means.
                self.welcome_again = !self.welcome_again;
                self.status = if self.welcome_again {
                    "the welcome card will be back at the next start".to_string()
                } else {
                    "the welcome card stays dismissed".to_string()
                };
            }
            1 => {
                self.thumbnails = !self.thumbnails;
                self.status = if self.thumbnails {
                    "thumbnails on: icons are downloaded again".to_string()
                } else {
                    "thumbnails off: no images will be downloaded".to_string()
                };
            }
            2 => {
                self.orbit.shading = !self.orbit.shading;
                self.status = format!(
                    "shading {}",
                    if self.orbit.shading { "on" } else { "off" }
                );
            }
            3 => {
                self.orbit.textured = !self.orbit.textured;
                self.status = format!(
                    "texture {}",
                    if self.orbit.textured { "on" } else { "off" }
                );
            }
            4 => {
                // Cycle through the openers that exist, then back to the system default.
                self.player_override = match self.player_override.as_deref() {
                    None => Some("sober".to_string()),
                    Some("sober") => Some("vinegar".to_string()),
                    Some("vinegar") => None,
                    Some(other) => {
                        self.status = format!("keeping the player command {}", other);
                        self.player_override = None;
                        self.settings_dirty = true;
                        return;
                    }
                };
                self.status = match &self.player_override {
                    Some(player) => format!("roblox:// links open with {}", player),
                    None => "roblox:// links open with the system handler".to_string(),
                };
            }
            5 => {
                self.recent.clear();
                self.status = "the recently played list is empty".to_string();
            }
            _ => {}
        }
        self.settings_dirty = true;
    }

    /// Opens the place at `index` in the shelf.
    pub fn open_place(&mut self, index: usize) {
        if index >= self.places.len() {
            return;
        }
        self.open_place = index;
        self.places[index].ensure_loaded();
        self.status = match self.places[index].error() {
            Some(error) => format!("{}: {}", self.places[index].name, error),
            None => format!("previewing {}", self.places[index].name),
        };
        self.orbit.reset();
        self.return_page = self.page;
        self.page = Page::Place;
        self.scroll = 0;
    }

    /// Opens the experience page for a universe.
    pub fn open_game(&mut self, universe_id: u64) {
        self.detail_universe = Some(universe_id);
        self.servers = None;
        self.servers_cursor = 0;
        self.servers_error = None;
        self.servers_loading = false;
        self.return_page = self.page;
        self.page = Page::Game;
        self.scroll = 0;
        if let Some(game) = self.detail_game() {
            self.status = format!("{} · {}", game.name, game.subtitle());
        }
        self.request_servers();
    }

    /// Opens the profile of a friend.
    pub fn open_user(&mut self, user_id: u64) {
        self.detail_user = Some(user_id);
        self.user_profile = None;
        self.user_error = None;
        self.return_page = self.page;
        self.page = Page::User;
        self.scroll = 0;
        self.status = format!("loading profile {}", user_id);
        self.spawn(Job::User { user_id, cookie: self.cookie.clone() });
    }

    /// The server the experience page has selected, once the list is loaded.
    pub fn selected_server(&self) -> Option<&ServerRow> {
        let servers = self.servers.as_ref()?;
        if servers.is_empty() {
            return None;
        }
        servers.get(self.servers_cursor.min(servers.len() - 1))
    }

    /// Moves the server selection, wrapping at both ends.
    pub fn move_server(&mut self, delta: i32) {
        let len = self.servers.as_ref().map(|servers| servers.len()).unwrap_or(0);
        if len == 0 {
            return;
        }
        let next = (self.servers_cursor as i32 + delta).rem_euclid(len as i32);
        self.servers_cursor = next as usize;
    }

    /// Hands the open experience to the official client.
    ///
    /// RustBlox can do everything up to the session itself; the last step is a `roblox://` deep
    /// link, which is the same link the website's Join button uses. The place id comes from the
    /// chart row when the API reported one, and from `apis.roblox.com` otherwise.
    pub fn start_play(&mut self) {
        let universe = match self.detail_universe {
            Some(universe) => universe,
            None => {
                self.status = "open an experience first".to_string();
                return;
            }
        };
        let server = self.selected_server().map(|server| server.id.clone());
        let known = self.detail_game().map(|game| (game.name.clone(), game.place_id));
        if let Some((name, place_id)) = &known {
            if *place_id != 0 {
                let launch = Launch::new(name.clone(), *place_id, server);
                self.status = format!("handing over to Roblox: {}", launch.describe());
                self.note_played(*place_id, name);
                self.pending_launch = Some(launch);
                return;
            }
        }
        self.status = "looking up the place id…".to_string();
        self.spawn(Job::PlaceId { universe_id: universe, cookie: self.cookie.clone() });
    }

    /// Opens the experience's page on the real website — purchases, settings, chat, everything
    /// RustBlox deliberately does not reimplement.
    pub fn open_in_browser(&mut self) {
        let place_id = self.detail_game().map(|game| game.place_id).unwrap_or(0);
        if place_id == 0 {
            self.status = "no place id yet — press p first, then o".to_string();
            return;
        }
        let url = launch::game_page_url(place_id);
        self.status = format!("opening {}", url);
        self.pending_url = Some(url);
    }

    /// Where the hand-off will go, for the profile and help pages.
    pub fn player_line(&self) -> String {
        if let Some(player) = &self.player_override {
            return format!("{} (--player)", player);
        }
        match &self.player {
            Some(path) => path.clone(),
            None => launch::not_found(launch::current_os()),
        }
    }

    /// Runs whatever the current cursor points at.
    pub fn activate(&mut self) {
        match self.page {
            Page::Home => {
                let places = self.visible_places().len();
                let recent = self.visible_recent().len();
                let cursor = self.home_cursor;
                if cursor < places + recent && cursor >= places {
                    self.replay_recent(cursor - places);
                } else if cursor < places {
                    let path = self.visible_places()[cursor].path.clone();
                    if let Some(index) = self.places.iter().position(|place| place.path == path) {
                        self.open_place(index);
                    }
                } else {
                    let index = cursor - places - recent;
                    if let Some(game) = self.visible_games().get(index) {
                        let universe = game.universe_id;
                        self.open_game(universe);
                    }
                }
            }
            Page::Discover => {
                let cursor = self.discover_cursor;
                if let Some(game) = self.visible_games().get(cursor) {
                    let universe = game.universe_id;
                    self.open_game(universe);
                }
            }
            Page::Friends => {
                let cursor = self.friends_cursor;
                if let Some(friend) = self.friends.get(cursor) {
                    let id = friend.id;
                    self.open_user(id);
                }
            }
            _ => {}
        }
    }

    // ---------------------------------------------------------------------------------
    // Background work
    // ---------------------------------------------------------------------------------

    fn spawn(&self, job: Job) {
        let sender = self.sender.clone();
        let cookie = self.cookie.clone();
        thread::spawn(move || {
            let done = match job {
                Job::Account(cookie) => JobDone::Account(data::fetch_account(&cookie)),
                Job::Games { token, cookie } => {
                    let result = data::fetch_games_for(Some(token.as_str()), cookie.as_deref());
                    JobDone::Games { token, result }
                }
                Job::Sorts(cookie) => JobDone::Sorts(data::fetch_sorts(cookie.as_deref())),
                Job::GameIcon { universe_id, cookie } => JobDone::GameIcon {
                    universe_id,
                    result: data::fetch_game_icon(universe_id, "150x150", cookie.as_deref())
                        .and_then(|bytes| thumbs::decode(&bytes)),
                },
                Job::UserIcon { user_id, cookie } => JobDone::UserIcon {
                    user_id,
                    result: data::fetch_user_icon(user_id, "150x150", cookie.as_deref())
                        .and_then(|bytes| thumbs::decode(&bytes)),
                },
                Job::Servers { universe_id, cookie } => JobDone::Servers {
                    universe_id,
                    result: data::fetch_servers(universe_id, cookie.as_deref()),
                },
                Job::User { user_id, cookie } => JobDone::User {
                    user_id,
                    result: data::fetch_user(user_id, cookie.as_deref()),
                },
                Job::PlaceId { universe_id, cookie } => JobDone::PlaceId {
                    universe_id,
                    result: data::fetch_place_id(universe_id, cookie.as_deref()),
                },
                Job::Catalog { category, cookie } => JobDone::Catalog {
                    category,
                    result: data::fetch_catalog(category, cookie.as_deref()),
                },
                Job::Worn { user_id, cookie } => JobDone::Worn {
                    user_id,
                    result: data::fetch_worn(user_id, cookie.as_deref()),
                },
            };
            let _ = sender.send(done);
            let _ = cookie;
        });
    }

    /// Starts the account lookup, if a cookie is configured.
    pub fn start_account_fetch(&mut self) {
        match &self.cookie {
            Some(cookie) if !cookie.is_empty() => {
                let cookie = cookie.clone();
                self.status = "signing in…".to_string();
                self.spawn(Job::Account(cookie));
            }
            _ => {
                self.account_error = Some(
                    "no .ROBLOSECURITY cookie — set ROBLOSECURITY or pass --cookie".to_string(),
                );
            }
        }
    }

    /// The token the charts are currently asked for (empty string = the site's default order).
    pub fn current_sort_token(&self) -> Option<String> {
        Some(
            self.sort()
                .map(|sort| sort.token.clone())
                .unwrap_or_default(),
        )
    }

    /// Starts the chart fetch, in the order that is selected, and the sort list the first time.
    pub fn start_games_fetch(&mut self) {
        if self.offline {
            self.games_loading = false;
            return;
        }
        if self.sorts.is_empty() && !self.sorts_loading {
            self.sorts_loading = true;
            self.spawn(Job::Sorts(self.cookie.clone()));
        }
        if self.games_loading {
            return;
        }
        self.games_loading = true;
        self.games_error = None;
        self.status = "loading the charts…".to_string();
        let token = self.current_sort_token().unwrap_or_default();
        self.spawn(Job::Games { token, cookie: self.cookie.clone() });
    }

    /// Starts the server fetch for the experience page.
    pub fn request_servers(&mut self) {
        let universe = match self.detail_universe {
            Some(universe) => universe,
            None => return,
        };
        if self.servers_loading || self.servers.is_some() {
            return;
        }
        self.servers_loading = true;
        self.servers_error = None;
        self.spawn(Job::Servers { universe_id: universe, cookie: self.cookie.clone() });
    }

    /// Asks for the icons the current page can show, one job per image.
    pub fn request_visible_thumbs(&mut self) {
        if !self.thumbnails {
            return;
        }
        let mut game_ids: Vec<u64> = Vec::new();
        match self.page {
            Page::Home | Page::Discover => {
                for game in self.visible_games() {
                    game_ids.push(game.universe_id);
                }
                if let Some(universe) = self.detail_universe {
                    game_ids.push(universe);
                }
            }
            Page::Game => {
                if let Some(universe) = self.detail_universe {
                    game_ids.push(universe);
                }
            }
            Page::Avatar | Page::Profile => {
                if let Some(account) = &self.account {
                    let id = account.id;
                    if self.thumbs.want_user(id) {
                        self.spawn(Job::UserIcon { user_id: id, cookie: self.cookie.clone() });
                    }
                }
            }
            Page::Friends => {
                for friend in &self.friends {
                    let id = friend.id;
                    if self.thumbs.want_user(id) {
                        self.spawn(Job::UserIcon { user_id: id, cookie: self.cookie.clone() });
                    }
                }
            }
            Page::User => {
                if let Some(id) = self.detail_user {
                    if self.thumbs.want_user(id) {
                        self.spawn(Job::UserIcon { user_id: id, cookie: self.cookie.clone() });
                    }
                }
            }
            _ => {}
        }
        game_ids.truncate(24);
        for universe_id in game_ids {
            if self.thumbs.want_game(universe_id) {
                self.spawn(Job::GameIcon { universe_id, cookie: self.cookie.clone() });
            }
        }
    }

    /// Reads at most one place file, starting with the one the viewport would show.
    ///
    /// Returns whether anything was read, so a caller can tell whether the frame changed.
    pub fn load_one_place(&mut self) -> bool {
        let count = self.places.len();
        if count == 0 {
            return false;
        }
        for offset in 0..count {
            let index = (self.open_place + offset) % count;
            if self.places[index].is_unloaded() {
                self.places[index].ensure_loaded();
                return true;
            }
        }
        false
    }

    /// Collects finished background work without blocking.
    pub fn poll(&mut self) {
        while let Ok(done) = self.receiver.try_recv() {
            match done {
                JobDone::Account(result) => match result {
                    Ok((account, friends)) => {
                        self.status = format!("signed in as {}", account.label());
                        self.friends = friends;
                        self.account = Some(account);
                        self.account_error = None;
                    }
                    Err(error) => {
                        self.account_error = Some(error.to_string());
                        self.status = "sign-in failed".to_string();
                    }
                },
                JobDone::Sorts(result) => {
                    self.sorts_loading = false;
                    match result {
                        Ok(sorts) if !sorts.is_empty() => {
                            // Keep the order that was already showing, if the API still offers it.
                            let current = self.sort().map(|sort| sort.token.clone());
                            self.sorts = sorts;
                            self.sort_index = current
                                .and_then(|token| {
                                    self.sorts.iter().position(|sort| sort.token == token)
                                })
                                .unwrap_or(0);
                            self.dirty = true;
                        }
                        Ok(_) => {}
                        Err(error) => {
                            // The chips are a nicety; without them the charts still show.
                            self.status = format!("chart orders unavailable: {}", short_error(&error.to_string()));
                        }
                    }
                }
                JobDone::Games { token, result } => {
                    self.games_loading = false;
                    // A late answer for an order the user already left is dropped.
                    if Some(token.as_str()) != self.current_sort_token().as_deref() {
                        continue;
                    }
                    match result {
                        Ok(games) => {
                            self.status = format!("{} experiences on the charts", games.len());
                            self.games = games;
                            self.games_error = None;
                            self.clamp_cursor();
                        }
                        Err(error) => {
                            self.games_error = Some(error.to_string());
                            self.status = "the charts are unavailable".to_string();
                        }
                    }
                }
                JobDone::GameIcon { universe_id, result } => {
                    self.dirty = true;
                    self.thumbs.insert_game(universe_id, result)
                }
                JobDone::UserIcon { user_id, result } => {
                    self.dirty = true;
                    self.thumbs.insert_user(user_id, result)
                }
                JobDone::Servers { universe_id, result } => {
                    if Some(universe_id) == self.detail_universe {
                        self.servers_loading = false;
                        match result {
                            Ok(servers) => {
                                self.status = format!("{} public servers", servers.len());
                                self.servers_cursor = 0;
                                self.servers = Some(servers);
                                self.servers_error = None;
                            }
                            Err(error) => {
                                self.servers_error = Some(error.to_string());
                                self.servers = Some(Vec::new());
                            }
                        }
                    }
                }
                JobDone::Catalog { category, result } => {
                    self.catalog_loading = false;
                    // A late answer for a category the user already moved away from is dropped.
                    if category == self.category().1 {
                        match result {
                            Ok(items) => {
                                self.status = format!("{} items in the {}", items.len(), self.category().0);
                                self.catalog = items;
                                self.catalog_error = None;
                                self.catalog_cursor = 0;
                            }
                            Err(error) => {
                                self.catalog_error = Some(error.to_string());
                                self.status = "the shop is unavailable".to_string();
                            }
                        }
                        self.clamp_cursor();
                    }
                }
                JobDone::Worn { user_id, result } => {
                    self.worn_loading = false;
                    if self.account.as_ref().map(|account| account.id) == Some(user_id) {
                        match result {
                            Ok(items) => {
                                self.worn = Some(items);
                                self.worn_error = None;
                            }
                            Err(error) => {
                                self.worn_error = Some(error.to_string());
                                self.worn = Some(Vec::new());
                            }
                        }
                        self.dirty = true;
                    }
                }
                JobDone::PlaceId { universe_id, result } => {
                    if Some(universe_id) == self.detail_universe {
                        match result {
                            Ok(place_id) if place_id != 0 => {
                                if let Some(game) = self
                                    .games
                                    .iter_mut()
                                    .find(|game| game.universe_id == universe_id)
                                {
                                    game.place_id = place_id;
                                }
                                let name = self
                                    .detail_game()
                                    .map(|game| game.name.clone())
                                    .unwrap_or_else(|| "Experience".to_string());
                                let launch = Launch::new(name.clone(), place_id, None);
                                self.status = format!("handing over to Roblox: {}", launch.describe());
                                self.note_played(place_id, &name);
                                self.pending_launch = Some(launch);
                            }
                            Ok(_) => {
                                self.status =
                                    "Roblox reports no place for this universe".to_string()
                            }
                            Err(error) => {
                                self.status =
                                    format!("no place id: {}", short_error(&error.to_string()))
                            }
                        }
                    }
                }
                JobDone::User { user_id, result } => {
                    if Some(user_id) == self.detail_user {
                        match result {
                            Ok(profile) => {
                                self.status = format!("{} loaded", profile.label());
                                self.user_profile = Some(profile);
                                self.user_error = None;
                            }
                            Err(error) => {
                                self.user_profile = None;
                                self.user_error = Some(error.to_string());
                            }
                        }
                    }
                }
            }
        }
        // Anything that arrived changes the picture, and so does a freshly parsed place.
        if self.load_one_place() {
            self.dirty = true;
        }
        self.request_visible_thumbs();
        // The avatar page shows what the account is wearing, which is a public lookup.
        if matches!(self.page, Page::Avatar | Page::Profile)
            && self.worn.is_none()
            && !self.worn_loading
        {
            self.start_worn_fetch();
        }
    }

    // ---------------------------------------------------------------------------------
    // Keys
    // ---------------------------------------------------------------------------------

    /// Handles one key press.
    pub fn handle(&mut self, key: Key) -> Command {
        self.dirty = true;
        if let Key::Mouse(mouse) = key {
            self.handle_mouse(mouse);
            return Command::None;
        }
        if key == Key::Char('\u{3}') {
            self.running = false;
            return Command::Quit;
        }
        if self.welcome {
            // The card only gets out of the way; every key that a person would try works.
            if matches!(
                key,
                Key::Enter | Key::Escape | Key::Space | Key::Char('q') | Key::Char('?')
            ) {
                self.welcome = false;
                self.status = "press ? any time for every key".to_string();
            }
            return Command::None;
        }
        if self.search.is_some() {
            return self.handle_search(key);
        }
        // Only outside the search box: a digit there is part of the query.
        if let Key::Char(digit) = key {
            if ('1'..='5').contains(&digit) {
                let index = (digit as u8 - b'1') as usize;
                if let Some(page) = TABS.get(index) {
                    self.go_tab(*page);
                    return Command::None;
                }
            }
        }

        match key {
            Key::Tab => {
                let next = match self.page.tab_index() {
                    Some(index) => TABS[(index + 1) % TABS.len()],
                    None => Page::Home,
                };
                self.go_tab(next);
                return Command::None;
            }
            Key::Char('/') => {
                self.search = Some(self.filter.clone());
                return Command::None;
            }
            Key::Char('b') => {
                self.return_page = if self.page.is_tab() { self.page } else { self.return_page };
                self.page = Page::Shop;
                self.scroll = 0;
                self.clamp_cursor();
                if self.catalog.is_empty() && !self.catalog_loading {
                    self.start_catalog_fetch();
                }
                return Command::None;
            }
            Key::Char(',') => {
                self.return_page = if self.page.is_tab() { self.page } else { self.return_page };
                self.page = Page::Settings;
                self.scroll = 0;
                self.clamp_cursor();
                return Command::None;
            }
            Key::Char('?') => {
                self.return_page = if self.page.is_tab() { self.page } else { self.return_page };
                self.page = Page::Help;
                self.scroll = 0;
                return Command::None;
            }
            Key::Char('r') => return Command::Refresh,
            _ => {}
        }

        match self.page {
            Page::Home | Page::Discover => match key {
                Key::Char('[') => self.change_sort(-1),
                Key::Char(']') => self.change_sort(1),
                Key::Up | Key::Char('k') => self.move_cursor_rows(-1),
                Key::Down | Key::Char('j') => self.move_cursor_rows(1),
                Key::Left | Key::Char('h') => self.move_cursor(-1),
                Key::Right | Key::Char('l') => self.move_cursor(1),
                Key::Enter => self.activate(),
                Key::Escape | Key::Char('q') => return self.back(),
                _ => {}
            },
            Page::Friends => match key {
                Key::Up | Key::Char('k') => self.move_cursor(-1),
                Key::Down | Key::Char('j') => self.move_cursor(1),
                Key::Enter => self.activate(),
                Key::Escape | Key::Char('q') => return self.back(),
                _ => {}
            },
            Page::Avatar | Page::Profile => match key {
                Key::Escape | Key::Char('q') => return self.back(),
                _ => {}
            },
            Page::Game => match key {
                // Enter is the obvious thing to press on an experience page, so it plays too.
                Key::Char('p') | Key::Enter => self.start_play(),
                Key::Char('o') => self.open_in_browser(),
                Key::Up | Key::Char('k') => self.move_server(-1),
                Key::Down | Key::Char('j') => self.move_server(1),
                Key::Char('s') => {
                    self.servers = None;
                    self.servers_loading = false;
                    self.request_servers();
                }
                Key::Escape | Key::Char('q') => return self.back(),
                _ => {}
            },
            Page::User => match key {
                Key::Escape | Key::Char('q') => return self.back(),
                _ => {}
            },
            Page::Help => match key {
                Key::Escape | Key::Char('q') | Key::Enter => return self.back(),
                _ => {}
            },
            Page::Shop => match key {
                Key::Up | Key::Char('k') => self.move_cursor(-1),
                Key::Down | Key::Char('j') => self.move_cursor(1),
                Key::Left | Key::Char('h') => self.change_category(-1),
                Key::Right | Key::Char('l') => self.change_category(1),
                Key::Enter | Key::Char('o') => {
                    let index = self.catalog_cursor;
                    self.open_catalog_item(index);
                }
                Key::Escape | Key::Char('q') => return self.back(),
                _ => {}
            },
            Page::Settings => match key {
                Key::Up | Key::Char('k') => self.move_cursor(-1),
                Key::Down | Key::Char('j') => self.move_cursor(1),
                Key::Enter | Key::Space | Key::Right | Key::Char('l') => {
                    let index = self.settings_cursor;
                    self.toggle_setting(index);
                }
                Key::Escape | Key::Char('q') => return self.back(),
                _ => {}
            },
            Page::Place => self.handle_place(key),
        }
        Command::None
    }

    fn handle_search(&mut self, key: Key) -> Command {
        let mut text = self.search.take().unwrap_or_default();
        match key {
            Key::Char(character) => {
                text.push(character);
                self.search = Some(text);
                self.filter = self.search.clone().unwrap_or_default();
                self.clamp_cursor();
            }
            Key::Space => {
                text.push(' ');
                self.search = Some(text);
                self.filter = self.search.clone().unwrap_or_default();
                self.clamp_cursor();
            }
            Key::Backspace => {
                text.pop();
                self.filter = text.clone();
                self.search = Some(text);
                self.clamp_cursor();
            }
            Key::Enter => {
                self.filter = text;
                self.search = None;
                self.clamp_cursor();
            }
            Key::Escape => {
                self.filter.clear();
                self.search = None;
                self.clamp_cursor();
            }
            _ => {
                self.search = Some(text);
            }
        }
        Command::None
    }

    fn handle_place(&mut self, key: Key) {
        let step = 5.0;
        match key {
            Key::Left | Key::Char('a') => self.orbit.rotate(-step, 0.0),
            Key::Right | Key::Char('d') => self.orbit.rotate(step, 0.0),
            Key::Up | Key::Char('w') => self.orbit.rotate(0.0, step),
            Key::Down | Key::Char('s') => self.orbit.rotate(0.0, -step),
            Key::Char('+') | Key::Char('=') => {
                let bounds = self.bounds();
                self.orbit.zoom(0.85, &bounds);
            }
            Key::Char('-') => {
                let bounds = self.bounds();
                self.orbit.zoom(1.15, &bounds);
            }
            Key::Char('t') => self.orbit.textured = !self.orbit.textured,
            Key::Char('l') => self.orbit.shading = !self.orbit.shading,
            Key::Char('c') => self.orbit.reset(),
            Key::Char('n') => {
                if !self.places.is_empty() {
                    self.open_place((self.open_place + 1) % self.places.len());
                }
            }
            Key::Escape | Key::Char('q') => {
                self.page = self.return_page;
            }
            _ => {}
        }
    }

    fn bounds(&self) -> rustblox_core::Aabb {
        self.places
            .get(self.open_place)
            .and_then(|place| place.scene())
            .map(|scene| scene.bounds)
            .unwrap_or_else(rustblox_core::Aabb::empty)
    }

    /// Builds the camera and render options for the viewport.
    pub fn render_options(&mut self, width: u32, height: u32) -> Option<RenderOptions> {
        let index = self.open_place;
        let place = self.places.get_mut(index)?;
        place.ensure_loaded();
        let bounds = place.scene().map(|scene| scene.bounds)?;
        let bounds = if bounds.is_empty() {
            rustblox_core::Aabb::from_center_size(
                rustblox_core::Vector3::ZERO,
                rustblox_core::Vector3::splat(20.0),
            )
        } else {
            bounds
        };

        let aspect = width as f32 / height as f32;
        let camera = match self.orbit.distance {
            Some(distance) => {
                Camera::orbit(bounds.center(), self.orbit.yaw, self.orbit.pitch, distance)
            }
            None => Camera::framing_orbit(&bounds, self.orbit.yaw, self.orbit.pitch, aspect, 70.0),
        };
        let texture = if self.orbit.textured {
            Some(Texture::checker(
                64,
                8,
                rustblox_core::Color3::from_rgb(238, 238, 238),
                rustblox_core::Color3::from_rgb(108, 116, 128),
            ))
        } else {
            None
        };
        let mut options = RenderOptions {
            camera,
            width,
            height,
            shading: self.orbit.shading,
            texture,
            ..RenderOptions::default()
        };
        // The place's own `Lighting`: the terminal viewport and the window should agree about the
        // time of day. The copy avoids holding a borrow of the place while returning.
        if let Some(lighting) = place.scene().map(|scene| scene.lighting) {
            lighting.apply_to_viewport(&mut options);
        }
        Some(options)
    }

    /// How the account line reads in the top bar.
    pub fn account_line(&self) -> String {
        if let Some(account) = &self.account {
            return account.label();
        }
        match &self.account_error {
            Some(_) => "signed out".to_string(),
            None => "signing in…".to_string(),
        }
    }

    /// The reason the account lookup failed, worded for a page rather than a log.
    pub fn account_hint(&self) -> String {
        match &self.account_error {
            Some(error) => error.clone(),
            None => "loading your account…".to_string(),
        }
    }

    /// The place the viewport shows.
    pub fn current_place(&self) -> Option<&PlaceEntry> {
        self.places.get(self.open_place)
    }

    /// A description of the current page for the status line of `--still`.
    pub fn page_title(&self) -> String {
        match self.page {
            Page::Game => self
                .detail_game()
                .map(|game| game.name.clone())
                .unwrap_or_else(|| "Experience".to_string()),
            Page::User => {
                let id = self.detail_user.unwrap_or(0);
                self.user_profile
                    .as_ref()
                    .map(|profile| profile.label())
                    .unwrap_or_else(|| format!("User {}", id))
            }
            other => other.tab_title().to_string(),
        }
    }

    /// The thumbnail of the account, if it is cached.
    pub fn account_thumb(&self) -> Option<&Thumb> {
        self.account.as_ref().and_then(|account| self.thumbs.user(account.id))
    }
}

/// Formats an error for the footer: the first line, shortened.
pub fn short_error(error: &str) -> String {
    let first = error.lines().next().unwrap_or("").trim();
    let clipped = theme::truncate(first, 96);
    if clipped.is_empty() {
        "unknown error".to_string()
    } else {
        clipped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new(None, 100, 30);
        app.places = vec![
            PlaceEntry::new("baseplate", "examples/baseplate.rbxlx"),
            PlaceEntry::new("showcase", "examples/showcase.rbxlx"),
        ];
        app.games = vec![
            GameRow { universe_id: 1, name: "Island".into(), creator: "A".into(), playing: 10, ..GameRow::default() },
            GameRow { universe_id: 2, name: "Racing".into(), creator: "B".into(), playing: 20, ..GameRow::default() },
        ];
        app
    }

    #[test]
    fn the_home_page_focuses_places_then_games() {
        let mut app = app();
        assert_eq!(app.focus_len(), 4);
        assert_eq!(app.cursor(), 0);
        app.move_cursor(1);
        assert_eq!(app.cursor(), 1);
        app.move_cursor(1);
        assert_eq!(app.cursor(), 2, "the third item is the first game card");
        app.move_cursor(2);
        assert_eq!(app.cursor(), 0, "the cursor wraps");
        app.move_cursor(-1);
        assert_eq!(app.cursor(), 3, "and wraps backwards");
    }

    #[test]
    fn activating_a_place_opens_the_viewport() {
        let mut app = app();
        app.activate();
        assert_eq!(app.page, Page::Place);
        assert_eq!(app.open_place, 0);
        app.handle(Key::Escape);
        assert_eq!(app.page, Page::Home);
    }

    #[test]
    fn activating_a_card_opens_the_experience_page() {
        let mut app = app();
        app.home_cursor = 2;
        app.activate();
        assert_eq!(app.page, Page::Game);
        assert_eq!(app.detail_universe, Some(1));
        assert_eq!(app.page_title(), "Island");
    }

    #[test]
    fn every_tab_is_reachable_and_tab_cycles() {
        let mut app = app();
        for expected in [Page::Discover, Page::Avatar, Page::Friends, Page::Profile, Page::Home] {
            app.handle(Key::Tab);
            assert_eq!(app.page, expected);
        }
    }

    #[test]
    fn back_returns_to_the_tab_the_detail_page_came_from() {
        let mut app = app();
        app.go_tab(Page::Discover);
        app.activate();
        assert_eq!(app.page, Page::Game);
        app.back();
        assert_eq!(app.page, Page::Discover);
        app.back();
        assert_eq!(app.page, Page::Home);
        assert_eq!(app.back(), Command::Quit);
        assert!(!app.running);
    }

    #[test]
    fn searching_filters_both_shelves() {
        let mut app = app();
        app.handle(Key::Char('/'));
        assert!(app.search.is_some());
        for character in "show".chars() {
            app.handle(Key::Char(character));
        }
        assert_eq!(app.filter, "show");
        assert_eq!(app.visible_places().len(), 1);
        assert_eq!(app.visible_games().len(), 0);
        assert_eq!(app.focus_len(), 1);

        app.handle(Key::Backspace);
        assert_eq!(app.filter, "sho");
        app.handle(Key::Escape);
        assert_eq!(app.filter, "", "escape clears the filter");
        assert_eq!(app.visible_places().len(), 2);
    }

    #[test]
    fn search_matches_games_by_name_and_creator() {
        let mut app = app();
        app.filter = "rac".to_string();
        assert_eq!(app.visible_games().len(), 1);
        assert_eq!(app.visible_games()[0].name, "Racing");
    }

    #[test]
    fn refining_a_search_keeps_the_cursor_inside_the_list() {
        let mut app = app();
        app.home_cursor = 3;
        app.handle(Key::Char('/'));
        for character in "island".chars() {
            app.handle(Key::Char(character));
        }
        // One game matches, no place does: the focus list shrank to a single card.
        assert_eq!(app.focus_len(), 1);
        assert_eq!(app.cursor(), 0);
    }

    #[test]
    fn the_help_page_returns_where_it_came_from() {
        let mut app = app();
        app.go_tab(Page::Friends);
        app.handle(Key::Char('?'));
        assert_eq!(app.page, Page::Help);
        app.handle(Key::Char('q'));
        assert_eq!(app.page, Page::Friends);
    }

    #[test]
    fn the_viewport_controls_do_not_leave_the_place() {
        let mut app = app();
        app.activate();
        let before = app.orbit.yaw;
        app.handle(Key::Right);
        assert!(app.orbit.yaw > before);
        app.handle(Key::Char('t'));
        assert!(app.orbit.textured);
        app.handle(Key::Char('c'));
        assert_eq!(app.orbit, Orbit::default());
        assert_eq!(app.page, Page::Place);
    }

    #[test]
    fn ctrl_c_always_quits() {
        let mut app = app();
        app.go_tab(Page::Friends);
        assert_eq!(app.handle(Key::Char('\u{3}')), Command::Quit);
        assert!(!app.running);
    }

    #[test]
    fn account_and_chart_fetches_do_not_stack_up() {
        let mut app = app();
        app.start_games_fetch();
        assert!(app.games_loading);
        app.start_games_fetch();
        assert!(app.games_loading);
    }

    #[test]
    fn a_missing_cookie_is_reported_as_a_hint_not_a_crash() {
        let mut app = app();
        app.start_account_fetch();
        assert!(app.account.is_none());
        assert!(app.account_hint().contains("ROBLOSECURITY"));
        assert_eq!(app.account_line(), "signed out");
    }

    #[test]
    fn play_hands_the_selected_server_to_the_official_client() {
        let mut app = app();
        app.games[0].place_id = 4242;
        app.open_game(1);
        app.servers = Some(vec![
            ServerRow { id: "srv-1".to_string(), ..ServerRow::default() },
            ServerRow { id: "srv-2".to_string(), ..ServerRow::default() },
        ]);
        app.move_server(1);
        assert_eq!(app.selected_server().map(|server| server.id.as_str()), Some("srv-2"));
        app.start_play();
        let launch = app.pending_launch.clone().expect("a hand-off was queued");
        assert_eq!(launch.place_id, 4242);
        assert_eq!(launch.server.as_deref(), Some("srv-2"));
        assert_eq!(
            launch.deep_link(),
            "roblox://experiences/start?placeId=4242&gameInstanceId=srv-2"
        );
    }

    #[test]
    fn enter_on_an_experience_page_plays_it_too() {
        let mut app = app();
        app.games[0].place_id = 4242;
        app.open_game(1);
        app.handle(Key::Enter);
        let launch = app.pending_launch.clone().expect("Enter should queue the hand-off");
        assert_eq!(launch.place_id, 4242);
        assert!(launch.server.is_none(), "no server list, so Roblox picks one");
    }

    #[test]
    fn o_opens_the_experiences_page_on_the_real_site() {
        let mut app = app();
        app.games[0].place_id = 4242;
        app.open_game(1);
        app.handle(Key::Char('o'));
        assert_eq!(
            app.pending_url.as_deref(),
            Some("https://www.roblox.com/games/4242")
        );

    }

    #[test]
    fn o_says_why_when_the_place_has_no_id() {
        let mut app = app();
        app.open_game(1);
        app.handle(Key::Char('o'));
        assert!(app.pending_url.is_none());
        assert!(app.status.contains("no place id"));
    }

    #[test]
    fn play_looks_the_place_id_up_when_the_chart_has_none() {
        let mut app = app();
        app.open_game(1);
        app.start_play();
        assert!(app.pending_launch.is_none(), "nothing is opened before the id arrives");
        assert!(app.status.contains("place id"));
    }

    #[test]
    fn playing_a_game_puts_it_on_the_recent_shelf() {
        let mut app = app();
        app.games[0].place_id = 4242;
        app.open_game(1);
        app.start_play();
        assert_eq!(app.recent.len(), 1);
        assert_eq!(app.recent[0], (4242, "Island".to_string()));

        // Playing it again moves it to the front instead of duplicating it.
        app.note_played(777, "Racing");
        app.note_played(4242, "Island");
        assert_eq!(app.recent.len(), 2);
        assert_eq!(app.recent[0].0, 4242);
    }

    #[test]
    fn the_recent_shelf_sits_between_the_places_and_the_charts() {
        let mut app = app();
        app.recent = vec![(4242, "Island".to_string())];
        assert_eq!(app.focus_len(), 2 + 1 + 2);
        // The second item of the shelf is the recently played game: playing it needs no network.
        app.home_cursor = 2;
        app.activate();
        let launch = app.pending_launch.clone().expect("it plays straight away");
        assert_eq!(launch.place_id, 4242);
        // The chart cards are still after it.
        app.pending_launch = None;
        app.home_cursor = 3;
        app.activate();
        assert_eq!(app.page, Page::Game);
    }

    #[test]
    fn the_recent_shelf_drops_the_oldest_game_and_ignores_nonsense() {
        let mut app = app();
        for index in 0..8 {
            app.note_played(index + 1, "Game");
        }
        assert_eq!(app.recent.len(), 6);
        app.note_played(0, "nowhere");
        app.note_played(99, "");
        assert_eq!(app.recent.len(), 6);
    }

    #[test]
    fn the_server_cursor_wraps_and_ignores_an_empty_list() {
        let mut app = app();
        app.move_server(1);
        assert_eq!(app.servers_cursor, 0);
        assert!(app.selected_server().is_none());
        app.servers = Some(vec![ServerRow::default(), ServerRow::default()]);
        app.move_server(-1);
        assert_eq!(app.servers_cursor, 1);
        app.move_server(1);
        assert_eq!(app.servers_cursor, 0);
    }

    #[test]
    fn nothing_is_parsed_before_the_first_frame() {
        let app = App::new(None, 100, 30);
        assert!(
            app.places.iter().all(|place| place.is_unloaded()),
            "the window must not wait for place files"
        );
        assert!(app.dirty, "the first frame has to be drawn");

        let mut app = App::new(None, 100, 30);
        let read = app.load_one_place();
        assert_eq!(read, app.places.len() > 0, "one file per call, if there is one");
        assert!(app.dirty || app.places.is_empty());
    }

    #[test]
    fn a_click_dispatches_to_whatever_is_under_it() {
        let mut app = app();
        app.hotspots = vec![
            Hotspot { x0: 1, y0: 1, x1: 10, y1: 1, hit: Hit::Tab(Page::Friends) },
            Hotspot { x0: 2, y0: 6, x1: 30, y1: 6, hit: Hit::Home(2) },
        ];
        app.click(5, 1);
        assert_eq!(app.page, Page::Friends);

        app.go_tab(Page::Home);
        app.click(4, 6);
        assert_eq!(app.page, Page::Game, "the third home item is the first chart card");

        // A click on nothing does nothing.
        app.go_tab(Page::Home);
        app.hotspots = Vec::new();
        app.click(4, 6);
        assert_eq!(app.page, Page::Home);
    }

    #[test]
    fn the_wheel_moves_the_cursor_a_row_at_a_time() {
        let mut app = app();
        app.games = (0..6_u64)
            .map(|index| GameRow {
                universe_id: index + 1,
                name: format!("Game {}", index),
                ..GameRow::default()
            })
            .collect();
        assert_eq!(app.focus_len(), 2 + 6);
        app.wheel(1);
        assert_eq!(app.cursor(), app.grid_columns());
        app.wheel(-1);
        assert_eq!(app.cursor(), 0);

        app.page = Page::Game;
        app.servers = Some(vec![
            ServerRow { id: "a".to_string(), ..ServerRow::default() },
            ServerRow { id: "b".to_string(), ..ServerRow::default() },
        ]);
        app.servers_cursor = 0;
        app.wheel(1);
        assert_eq!(app.servers_cursor, 1);
    }

    #[test]
    fn a_key_press_marks_the_frame_dirty() {
        let mut app = app();
        app.dirty = false;
        app.handle(Key::Char('j'));
        assert!(app.dirty);
    }

    #[test]
    fn the_welcome_card_swallows_one_key_and_then_gets_out_of_the_way() {
        let mut app = app();
        app.welcome = true;
        // A letter that would normally move the cursor does nothing while the card is up.
        app.handle(Key::Char('j'));
        assert!(app.welcome);
        assert_eq!(app.cursor(), 0);
        app.handle(Key::Enter);
        assert!(!app.welcome);
        // One column at a time: `j` moves a whole card row, which wraps on a four-wide grid.
        app.handle(Key::Char('l'));
        assert_eq!(app.cursor(), 1);
    }

    #[test]
    fn the_settings_page_changes_the_switches_and_asks_for_a_save() {
        let mut app = app();
        app.handle(Key::Char(','));
        assert_eq!(app.page, Page::Settings);
        assert_eq!(app.settings_cursor, 0);
        assert!(!app.settings_dirty, "nothing changed yet");

        // The welcome card can be asked for again, without appearing right now.
        app.handle(Key::Enter);
        assert!(app.welcome_again);
        assert!(!app.welcome, "the card is for the next start, not this frame");
        assert!(app.settings_dirty);

        // Thumbnails, shading and texture are plain on/off switches.
        app.handle(Key::Char('j'));
        assert_eq!(app.settings_cursor, 1);
        app.handle(Key::Enter);
        assert!(!app.thumbnails);
        app.handle(Key::Char('j'));
        app.handle(Key::Space);
        assert!(!app.orbit.shading);
        app.handle(Key::Char('j'));
        app.handle(Key::Enter);
        assert!(app.orbit.textured);

        // The player command cycles through the two known openers and back to the system one.
        app.handle(Key::Char('j'));
        app.handle(Key::Enter);
        assert_eq!(app.player_override.as_deref(), Some("sober"));
        app.handle(Key::Enter);
        assert_eq!(app.player_override.as_deref(), Some("vinegar"));
        app.handle(Key::Enter);
        assert_eq!(app.player_override, None);

        // Clearing the recently played shelf.
        app.recent = vec![(42, "Island".to_string())];
        app.handle(Key::Char('j'));
        app.handle(Key::Enter);
        assert!(app.recent.is_empty());

        // And `q` leaves the page it came from, without quitting the client.
        app.handle(Key::Char('q'));
        assert_eq!(app.page, Page::Home);
        assert!(app.running);
    }

    #[test]
    fn thumbnails_are_not_requested_when_the_switch_is_off() {
        use crate::data::GameRow;
        let mut app = app();
        app.games = vec![GameRow { universe_id: 1, name: "Island".into(), ..GameRow::default() }];
        app.page = Page::Home;
        app.request_visible_thumbs();
        let wanted = app.thumbs.pending();
        assert!(wanted > 0, "with thumbnails on, an icon is asked for");

        app.thumbnails = false;
        app.request_visible_thumbs();
        assert_eq!(app.thumbs.pending(), wanted, "nothing new is asked for");
    }

    #[test]
    fn the_brackets_cycle_the_chart_order() {
        use crate::data::SortRow;
        let mut app = app();
        app.offline = true;
        app.sorts = vec![
            SortRow { token: "top-playing-now".to_string(), name: "Popular".to_string() },
            SortRow { token: "top-earning".to_string(), name: "Top Earning".to_string() },
        ];
        app.games = vec![crate::data::GameRow { universe_id: 1, name: "Old".into(), ..crate::data::GameRow::default() }];
        app.handle(Key::Char(']'));
        assert_eq!(app.sort().unwrap().name, "Top Earning");
        assert!(app.games.is_empty(), "the old chart is not shown under the new order");
        app.handle(Key::Char(']'));
        assert_eq!(app.sort().unwrap().name, "Popular", "and it wraps around");
        app.handle(Key::Char('['));
        assert_eq!(app.sort().unwrap().name, "Top Earning");
    }

    #[test]
    fn the_shop_opens_with_b_and_moves_between_categories() {
        let mut app = app();
        app.offline = true; // no requests are started, so the test never touches the network
        app.handle(Key::Char('b'));
        assert_eq!(app.page, Page::Shop);
        assert!(app.catalog_error.is_some(), "offline says so instead of pretending");
        assert_eq!(app.category().0, "Featured");
        app.handle(Key::Char('l'));
        assert_eq!(app.category().0, "All");
        app.handle(Key::Char('h'));
        app.handle(Key::Char('h'));
        assert_eq!(app.category().0, "Accessories", "the categories wrap around");
        app.handle(Key::Char('q'));
        assert_eq!(app.page, Page::Home);
    }

    #[test]
    fn opening_a_shop_item_hands_its_page_to_the_browser() {
        let mut app = app();
        app.offline = true;
        app.page = Page::Shop;
        app.catalog = vec![
            CatalogItem { id: 42, name: "Pal Hair".to_string(), ..CatalogItem::default() },
            CatalogItem { id: 7, name: "Korblox Deathspeaker".to_string(), kind: "Bundle".to_string(), ..CatalogItem::default() },
        ];
        app.catalog_cursor = 1;
        app.handle(Key::Enter);
        assert_eq!(app.pending_url.as_deref(), Some("https://www.roblox.com/bundles/7"));
        assert!(app.status.contains("Korblox Deathspeaker"));
    }

    #[test]
    fn the_number_keys_jump_straight_to_a_tab() {
        let mut app = app();
        for (digit, expected) in [
            ('1', Page::Home),
            ('2', Page::Discover),
            ('3', Page::Avatar),
            ('4', Page::Friends),
            ('5', Page::Profile),
        ] {
            app.go_tab(Page::Place);
            app.handle(Key::Char(digit));
            assert_eq!(app.page, expected, "{} did not open {:?}", digit, expected);
        }
        // Out of range digits are simply not shortcuts.
        app.go_tab(Page::Home);
        app.handle(Key::Char('9'));
        assert_eq!(app.page, Page::Home);
    }

    #[test]
    fn every_page_has_a_config_name() {
        for page in TABS {
            assert!(!page.config_name().is_empty());
        }
        assert_eq!(Page::Home.config_name(), "home");
        assert_eq!(Page::Place.config_name(), "place");
    }

    #[test]
    fn open_place_ignores_an_index_that_does_not_exist() {
        let mut app = app();
        app.open_place(99);
        assert_eq!(app.page, Page::Home);
    }
}
