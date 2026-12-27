//! What the client shows: places found on disk and the objects the Web API returns.
//!
//! The home screen is the part of the Roblox client a player sees before joining anything —
//! their account, their friends, the continue-playing shelf and the charts. RustBlox builds it
//! from two sources: the place files on this machine, and the same public HTTPS endpoints the
//! website uses. Nothing here touches the game protocol; that line is described in the README.

use rustblox_api::{Client, Json, AVATAR_API, CATALOG_API, GAMES_API};
use rustblox_core::Result;
use rustblox_render::Scene;

/// One place that can be opened.
#[derive(Clone, Debug)]
pub struct PlaceEntry {
    /// What the shelves show.
    pub name: String,
    /// The file it comes from.
    pub path: String,
    scene: Option<Scene>,
    error: Option<String>,
}

impl PlaceEntry {
    /// A place that has not been loaded yet.
    pub fn new(name: impl Into<String>, path: impl Into<String>) -> PlaceEntry {
        PlaceEntry { name: name.into(), path: path.into(), scene: None, error: None }
    }

    /// Loads the file once; later calls are free.
    pub fn ensure_loaded(&mut self) {
        if self.scene.is_some() || self.error.is_some() {
            return;
        }
        match rustblox_rbx::load(&self.path) {
            Ok(tree) => self.scene = Some(Scene::from_instance(&tree)),
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    /// Whether the file has not been touched yet (neither loaded nor failed).
    pub fn is_unloaded(&self) -> bool {
        self.scene.is_none() && self.error.is_none()
    }

    /// The loaded scene, if it has been loaded.
    pub fn scene(&self) -> Option<&Scene> {
        self.scene.as_ref()
    }

    /// What went wrong while loading, if anything.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// How many parts the place has, once loaded.
    pub fn part_count(&self) -> usize {
        self.scene.as_ref().map(|scene| scene.part_count).unwrap_or(0)
    }

    /// How many triangles the place produces, once loaded.
    pub fn triangle_count(&self) -> usize {
        self.scene.as_ref().map(|scene| scene.triangle_count()).unwrap_or(0)
    }

    /// A one-line description for a row: parts, triangles and the shapes used.
    pub fn summary(&self) -> String {
        if let Some(error) = &self.error {
            return format!("cannot open: {}", error);
        }
        match &self.scene {
            Some(scene) => {
                let shapes: Vec<String> = scene
                    .shape_counts
                    .iter()
                    .map(|(shape, count)| format!("{}×{}", count, shape))
                    .collect();
                format!(
                    "{} parts · {} triangles · {}",
                    scene.part_count,
                    scene.triangle_count(),
                    if shapes.is_empty() { "empty".to_string() } else { shapes.join(", ") }
                )
            }
            None => "loading…".to_string(),
        }
    }
}

/// Finds the places shipped with the repository and any `.rbxlx`/`.rbxl` next to the binary.
///
/// The scan is relative to the current directory, which is where a user would keep their own
/// places. When it finds nothing — running the binary from somewhere else, or from a crate
/// subdirectory — the examples that were shipped with the source tree are used instead, so the
/// home page is never mysteriously empty during development.
pub fn discover() -> Vec<PlaceEntry> {
    let mut paths: Vec<String> = Vec::new();
    for directory in ["examples", "places", "."] {
        collect(directory, 1, &mut paths);
    }
    if paths.is_empty() {
        collect(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples"), 0, &mut paths);
    }
    paths.sort();
    paths.dedup();

    let mut places: Vec<PlaceEntry> = paths
        .into_iter()
        .map(|path| {
            let name = path
                .rsplit('/')
                .next()
                .unwrap_or(path.as_str())
                .trim_end_matches(".rbxlx")
                .trim_end_matches(".rbxl")
                .to_string();
            PlaceEntry::new(name, path)
        })
        .collect();
    places.sort_by(|left, right| left.name.cmp(&right.name));
    places
}

fn collect(directory: &str, depth: usize, out: &mut Vec<String>) {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth > 0 {
                if let Some(text) = path.to_str() {
                    collect(text, depth - 1, out);
                }
            }
            continue;
        }
        let extension = path.extension().and_then(|value| value.to_str()).unwrap_or("");
        if extension == "rbxlx" || extension == "rbxl" {
            if let Some(text) = path.to_str() {
                out.push(text.trim_start_matches("./").to_string());
            }
        }
    }
}

/// The signed-in account.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Account {
    /// The user id.
    pub id: u64,
    /// The unique username.
    pub name: String,
    /// The display name.
    pub display_name: String,
    /// The "About me" text.
    pub description: String,
    /// Creation date, ISO-8601 as Roblox sends it.
    pub created: String,
    /// How many friends the account has.
    pub friend_count: usize,
}

impl Account {
    /// The display name, falling back to the username when Roblox has none.
    pub fn display_name_or_name(&self) -> String {
        if self.display_name.trim().is_empty() {
            self.name.clone()
        } else {
            self.display_name.clone()
        }
    }

    /// `DisplayName (@name)`, or `@name` when they are the same.
    pub fn label(&self) -> String {
        if self.display_name.is_empty() || self.display_name == self.name {
            format!("@{}", self.name)
        } else {
            format!("{} (@{})", self.display_name, self.name)
        }
    }
}

/// One friend.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FriendRow {
    /// The user id.
    pub id: u64,
    /// The username.
    pub name: String,
    /// The display name.
    pub display_name: String,
}

impl FriendRow {
    /// `DisplayName (@name)`.
    pub fn label(&self) -> String {
        if self.display_name.is_empty() || self.display_name == self.name {
            format!("@{}", self.name)
        } else {
            format!("{} (@{})", self.display_name, self.name)
        }
    }
}

/// A game card, i.e. one experience on the charts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GameRow {
    /// The universe id, which every other API call wants.
    pub universe_id: u64,
    /// The start place, i.e. what a `roblox://` deep link needs.
    pub place_id: u64,
    /// The name.
    pub name: String,
    /// The creator's name.
    pub creator: String,
    /// Players in it right now.
    pub playing: i64,
    /// Total visits.
    pub visits: i64,
    /// Players one server holds.
    pub max_players: i64,
    /// The genre, as the API spells it.
    pub genre: String,
    /// The description, when the endpoint returned one.
    pub description: String,
}

impl GameRow {
    /// A short subtitle for a card: players, genre.
    pub fn subtitle(&self) -> String {
        let mut parts = Vec::new();
        if self.playing > 0 {
            parts.push(format!("{} playing", crate::theme::count(self.playing)));
        }
        if !self.genre.is_empty() {
            parts.push(self.genre.clone());
        }
        if parts.is_empty() {
            parts.push("no live data".to_string());
        }
        parts.join(" · ")
    }

    /// Whether `query` (already lower-cased) matches the name, creator or genre.
    pub fn matches(&self, query: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        self.name.to_lowercase().contains(query)
            || self.creator.to_lowercase().contains(query)
            || self.genre.to_lowercase().contains(query)
    }
}

/// One public server of a game.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerRow {
    /// The job id.
    pub id: String,
    /// Players currently connected.
    pub playing: i64,
    /// How many players it holds.
    pub max_players: i64,
    /// Ping in milliseconds, when reported.
    pub ping: i64,
    /// The server's reported frame rate.
    pub fps: f64,
}

/// A user's public profile.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UserProfile {
    /// The user id.
    pub id: u64,
    /// The username.
    pub name: String,
    /// The display name.
    pub display_name: String,
    /// The "About me" text.
    pub description: String,
    /// Creation date.
    pub created: String,
}

impl UserProfile {
    /// The display name, falling back to the username.
    pub fn display_name_or_name(&self) -> String {
        if self.display_name.trim().is_empty() {
            self.name.clone()
        } else {
            self.display_name.clone()
        }
    }

    /// `DisplayName (@name)`.
    pub fn label(&self) -> String {
        if self.display_name.is_empty() || self.display_name == self.name {
            format!("@{}", self.name)
        } else {
            format!("{} (@{})", self.display_name, self.name)
        }
    }
}

// ---------------------------------------------------------------------------------------
// Web API
// ---------------------------------------------------------------------------------------

fn client(cookie: Option<&str>) -> Client {
    let client = Client::new();
    match cookie {
        Some(cookie) => client.with_cookie(cookie.to_string()),
        None => client,
    }
}

/// The account a `.ROBLOSECURITY` cookie belongs to, plus its friends.
///
/// A friends failure does not fail the sign-in: the account is still useful without the list.
pub fn fetch_account(cookie: &str) -> Result<(Account, Vec<FriendRow>)> {
    let client = client(Some(cookie));
    let user = client.authenticated_user()?;
    let friends = client
        .friends(user.id)
        .map(|list| {
            list.into_iter()
                .map(|friend| FriendRow {
                    id: friend.id,
                    name: friend.name,
                    display_name: friend.display_name,
                })
                .collect()
        })
        .unwrap_or_else(|_| Vec::new());
    Ok((
        Account {
            id: user.id,
            name: user.name,
            display_name: user.display_name,
            description: user.description,
            created: user.created,
            friend_count: friends.len(),
        },
        friends,
    ))
}

/// A user's public profile.
pub fn fetch_user(user_id: u64, cookie: Option<&str>) -> Result<UserProfile> {
    let user = client(cookie).user(user_id)?;
    Ok(UserProfile {
        id: user.id,
        name: user.name,
        display_name: user.display_name,
        description: user.description,
        created: user.created,
    })
}

/// One way the charts can be ordered (`games.roblox.com/v1/games/sorts`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SortRow {
    /// The token to pass back in `model.sortToken`.
    pub token: String,
    /// The label the website shows ("Top Earning", "Popular", ...).
    pub name: String,
}

/// The sort orders the games API offers, so the client does not have to guess at tokens.
pub fn fetch_sorts(cookie: Option<&str>) -> Result<Vec<SortRow>> {
    let json = client(cookie).get_json(format!("{}/v1/games/sorts", GAMES_API))?;
    Ok(parse_sorts(&json))
}

/// Reads the `sorts` array; the shape has stayed the same for years.
pub fn parse_sorts(json: &Json) -> Vec<SortRow> {
    let items = match json.get("sorts").and_then(Json::as_array) {
        Some(items) => items,
        None => return Vec::new(),
    };
    let mut rows = Vec::new();
    for item in items {
        let token = item.string_at("token").unwrap_or_default().trim().to_string();
        if token.is_empty() {
            continue;
        }
        let name = item
            .string_at("name")
            .or_else(|| item.string_at("displayName"))
            .unwrap_or(&token)
            .to_string();
        rows.push(SortRow { token, name });
    }
    rows
}

/// The charts, in the order `sort_token` asks for (empty is the site's own default).
///
/// `games.roblox.com/v1/games/list` is the endpoint the website's front page uses; when it answers
/// with nothing useful the client says so instead of pretending.
pub fn fetch_games_for(sort_token: Option<&str>, cookie: Option<&str>) -> Result<Vec<GameRow>> {
    let token = sort_token.unwrap_or("");
    let url = format!(
        "{}/v1/games/list?model.maxRows=24&model.sortToken={}",
        GAMES_API,
        crate::data::url_escape(token)
    );
    let json = client(cookie).get_json(url)?;
    Ok(parse_game_list(&json))
}

/// Percent-encodes the few characters a token can contain, without pulling in a URL crate.
fn url_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            other => out.push_str(&format!("%{:02X}", other)),
        }
    }
    out
}

/// Reads `/v1/games/list` and `/v1/games`, which are shaped slightly differently.
pub fn parse_game_list(json: &Json) -> Vec<GameRow> {
    let items = match json.get("games").and_then(Json::as_array) {
        Some(items) => items,
        None => match json.get("data").and_then(Json::as_array) {
            Some(items) => items,
            None => return Vec::new(),
        },
    };
    let mut rows = Vec::new();
    for item in items {
        let creator = item
            .get("creator")
            .and_then(|creator| creator.string_at("name"))
            .or_else(|| item.string_at("creatorName"))
            .unwrap_or_default()
            .to_string();
        rows.push(GameRow {
            place_id: item
                .i64_at("rootPlaceId")
                .or_else(|| item.i64_at("placeId"))
                .unwrap_or(0)
                .max(0) as u64,
            universe_id: item
                .i64_at("universeId")
                .or_else(|| item.i64_at("id"))
                .unwrap_or(0)
                .max(0) as u64,
            name: item.string_at("name").unwrap_or_default().to_string(),
            creator,
            playing: item
                .i64_at("playerCount")
                .or_else(|| item.i64_at("playing"))
                .unwrap_or(0),
            visits: item.i64_at("visits").unwrap_or(0),
            max_players: item
                .i64_at("maxPlayers")
                .or_else(|| item.i64_at("maxPlayersPerServer"))
                .unwrap_or(0),
            genre: item.string_at("genre").unwrap_or_default().to_string(),
            description: item.string_at("description").unwrap_or_default().to_string(),
        });
    }
    rows.retain(|row| !row.name.is_empty() && row.universe_id != 0);
    rows
}

/// One item from the avatar shop, as `catalog.roblox.com` describes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CatalogItem {
    /// The asset (or bundle) id, which is also what the website's URL takes.
    pub id: u64,
    /// What it is called.
    pub name: String,
    /// Who made it.
    pub creator: String,
    /// Price in Robux; zero when it is free.
    pub price: u64,
    /// "Free", "off sale", "no resellers" — empty when the price says it all.
    pub price_note: String,
    /// "Hair", "Gear", "Bundle", … — the kind of thing it is.
    pub kind: String,
    /// How many people favourited it.
    pub favourites: i64,
    /// Whether it is a limited (only resellable copies exist).
    pub limited: bool,
}

impl CatalogItem {
    /// The item's page on the website.
    pub fn url(&self) -> String {
        if self.kind == "Bundle" {
            format!("https://www.roblox.com/bundles/{}", self.id)
        } else {
            format!("https://www.roblox.com/catalog/{}", self.id)
        }
    }

    /// The price, in the words the shop uses.
    pub fn price_line(&self) -> String {
        if !self.price_note.is_empty() {
            return self.price_note.clone();
        }
        if self.price == 0 {
            "Free".to_string()
        } else {
            format!("{} R$", self.price)
        }
    }
}

/// The shop categories, as `(label, the value of the `Category` parameter)`.
pub const CATALOG_CATEGORIES: [(&str, u32); 6] = [
    ("Featured", 0),
    ("All", 1),
    ("Clothing", 3),
    ("Body parts", 4),
    ("Gear", 5),
    ("Accessories", 11),
];

/// One category of the shop (`catalog.roblox.com/v1/search/items/details`).
pub fn fetch_catalog(category: u32, cookie: Option<&str>) -> Result<Vec<CatalogItem>> {
    let url = format!(
        "{}/v1/search/items/details?Category={}&Limit=24&SortType=2",
        CATALOG_API, category
    );
    let json = client(cookie).get_json(url)?;
    Ok(parse_catalog(&json))
}

/// Reads the shop's answer: `{"data": [ … ]}`, with `Asset` and `Bundle` items mixed.
pub fn parse_catalog(json: &Json) -> Vec<CatalogItem> {
    let items = match json.get("data").and_then(Json::as_array) {
        Some(items) => items,
        None => return Vec::new(),
    };
    let mut rows = Vec::new();
    for item in items {
        let name = item.string_at("name").unwrap_or_default().to_string();
        let id = item
            .i64_at("id")
            .or_else(|| item.i64_at("assetId"))
            .unwrap_or(0)
            .max(0) as u64;
        if name.is_empty() || id == 0 {
            continue;
        }
        let kind = match item.string_at("itemType") {
            Some("Bundle") => "Bundle".to_string(),
            _ => match item.i64_at("assetType") {
                Some(kind) => asset_type_name(kind).to_string(),
                None => item
                    .string_at("assetType")
                    .unwrap_or("Asset")
                    .to_string(),
            },
        };
        let restricted = item
            .get("itemRestrictions")
            .and_then(Json::as_array)
            .map(|list| {
                list.iter().any(|flag| {
                    matches!(
                        flag.as_str().unwrap_or_default(),
                        "Limited" | "LimitedUnique"
                    )
                })
            })
            .unwrap_or(false);
        let price = item
            .i64_at("price")
            .or_else(|| item.i64_at("lowestPrice"))
            .unwrap_or(0)
            .max(0) as u64;
        rows.push(CatalogItem {
            id,
            name,
            creator: item
                .string_at("creatorName")
                .or_else(|| item.get("creator").and_then(|creator| creator.string_at("name")))
                .unwrap_or_default()
                .to_string(),
            price,
            price_note: match item.string_at("priceStatus") {
                Some("Free") => "Free".to_string(),
                Some("OffSale") => "off sale".to_string(),
                Some("NoResellers") => "no resellers".to_string(),
                _ => String::new(),
            },
            kind,
            favourites: item.i64_at("favoriteCount").unwrap_or(0),
            limited: restricted,
        });
    }
    rows
}

/// The names Roblox uses for avatar asset types, for the ones a shop row can show.
fn asset_type_name(id: i64) -> &'static str {
    match id {
        2 => "T-Shirt",
        8 => "Hat",
        11 => "Shirt",
        12 => "Pants",
        17 => "Head",
        18 => "Face",
        19 => "Gear",
        25 => "Arms",
        26 => "Legs",
        27 => "Torso",
        41 => "Hair",
        42 => "Face accessory",
        43 => "Neck accessory",
        44 => "Shoulder accessory",
        45 => "Front accessory",
        46 => "Back accessory",
        47 => "Waist accessory",
        48..=56 => "Animation",
        61 => "Emote",
        64 => "T-Shirt",
        65 => "Shirt",
        66 => "Pants",
        _ => "Asset",
    }
}

/// One item somebody is wearing, from `avatar.roblox.com`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WornItem {
    /// The asset id.
    pub id: u64,
    /// What it is called.
    pub name: String,
    /// "Hair", "Shirt", …
    pub kind: String,
}

/// What a user is wearing (`avatar.roblox.com/v1/users/{id}/avatar`) — public for any user.
pub fn fetch_worn(user_id: u64, cookie: Option<&str>) -> Result<Vec<WornItem>> {
    let url = format!("{}/v1/users/{}/avatar", AVATAR_API, user_id);
    let json = client(cookie).get_json(url)?;
    Ok(parse_worn(&json))
}

/// Reads the `assets` list of an avatar: each entry has a name and an asset type object.
pub fn parse_worn(json: &Json) -> Vec<WornItem> {
    let assets = match json.get("assets").and_then(Json::as_array) {
        Some(assets) => assets,
        None => return Vec::new(),
    };
    let mut worn = Vec::new();
    for asset in assets {
        let name = asset.string_at("name").unwrap_or_default().to_string();
        if name.is_empty() {
            continue;
        }
        let kind = asset
            .get("assetType")
            .and_then(|kind| kind.string_at("name"))
            .map(|name| name.to_string())
            .unwrap_or_else(|| {
                asset
                    .i64_at("assetTypeId")
                    .map(|id| asset_type_name(id).to_string())
                    .unwrap_or_else(|| "Asset".to_string())
            });
        worn.push(WornItem {
            id: asset
                .i64_at("id")
                .or_else(|| asset.i64_at("currentVersionId"))
                .unwrap_or(0)
                .max(0) as u64,
            name,
            kind,
        });
    }
    worn
}

/// Game details for a set of universes (`games.roblox.com/v1/games`).
pub fn fetch_games(universe_ids: &[u64], cookie: Option<&str>) -> Result<Vec<GameRow>> {
    let games = client(cookie).games(universe_ids)?;
    Ok(games
        .into_iter()
        .map(|game| GameRow {
            universe_id: game.universe_id,
            place_id: game.root_place_id,
            name: game.name,
            creator: game.creator_name,
            playing: game.playing,
            visits: game.visits,
            max_players: game.max_players,
            genre: game.genre,
            description: game.description,
        })
        .collect())
}

/// The public servers of a universe.
pub fn fetch_servers(universe_id: u64, cookie: Option<&str>) -> Result<Vec<ServerRow>> {
    let servers = client(cookie).public_servers(universe_id)?;
    Ok(servers
        .into_iter()
        .map(|server| ServerRow {
            id: server.id,
            playing: server.playing,
            max_players: server.max_players,
            ping: server.ping,
            fps: server.fps,
        })
        .collect())
}

/// The start place id of a universe, for the hand-off to the official client.
pub fn fetch_place_id(universe_id: u64, cookie: Option<&str>) -> Result<u64> {
    client(cookie).universe_place_id(universe_id)
}

/// A PNG for a game icon, ready to decode.
pub fn fetch_game_icon(universe_id: u64, size: &str, cookie: Option<&str>) -> Result<Vec<u8>> {
    client(cookie).game_icon_png(universe_id, size)
}

/// A PNG for a user's headshot, ready to decode.
pub fn fetch_user_icon(user_id: u64, size: &str, cookie: Option<&str>) -> Result<Vec<u8>> {
    client(cookie).avatar_headshot_png(user_id, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_reports_an_error_instead_of_panicking() {
        let mut place = PlaceEntry::new("missing", "definitely-not-a-file.rbxlx");
        place.ensure_loaded();
        assert!(place.scene().is_none());
        assert!(place.error().is_some());
        assert!(place.summary().starts_with("cannot open: "));
        assert_eq!(place.part_count(), 0);
    }

    #[test]
    fn a_place_starts_unloaded_and_remembers_its_failure() {
        let mut place = PlaceEntry::new("missing", "definitely-not-a-file.rbxlx");
        assert!(place.is_unloaded(), "nothing has been read yet");
        place.ensure_loaded();
        assert!(!place.is_unloaded(), "a failure is remembered, not retried");
    }

    #[test]
    fn parses_the_site_game_list_shape() {
        let json = rustblox_api::json::parse(
            r#"{"games":[{"name":"Island","universeId":42,"playerCount":900,"creator":{"name":"Someone"},
                        "genre":"Adventure","visits":1200},
                        {"name":"Racing","id":7,"playing":12,"creatorName":"Another","maxPlayersPerServer":30}]}"#,
        )
        .unwrap();
        let rows = parse_game_list(&json);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].name, "Island");
        assert_eq!(rows[0].creator, "Someone");
        assert_eq!(rows[0].playing, 900);
        assert_eq!(rows[0].universe_id, 42);
        assert_eq!(rows[0].visits, 1200);
        assert_eq!(rows[0].genre, "Adventure");
        assert_eq!(rows[1].universe_id, 7);
        assert_eq!(rows[1].max_players, 30);
        assert_eq!(rows[1].playing, 12);
    }

    #[test]
    fn games_without_a_name_or_universe_are_dropped() {
        let json = rustblox_api::json::parse(
            r#"{"games":[{"name":"","universeId":1},{"name":"NoId"},{"name":"Good","universeId":3}]}"#,
        )
        .unwrap();
        let rows = parse_game_list(&json);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "Good");
    }

    #[test]
    fn an_unrecognised_response_is_an_empty_list() {
        let json = rustblox_api::json::parse(r#"{"errors":[{"message":"nope"}]}"#).unwrap();
        assert!(parse_game_list(&json).is_empty());
    }

    #[test]
    fn reads_the_sort_orders_the_api_offers() {
        let json = rustblox_api::json::parse(
            r#"{"sorts":[
                {"token":"top-earning","name":"Top Earning","displayName":"Top Earning","isDefault":false},
                {"token":"top-playing-now","name":"Popular","isDefault":true},
                {"token":"","name":"dropped"},
                {"name":"no token at all"}
            ]}"#,
        )
        .unwrap();
        let sorts = parse_sorts(&json);
        assert_eq!(sorts.len(), 2);
        assert_eq!(sorts[0].token, "top-earning");
        assert_eq!(sorts[1].name, "Popular");
        assert_eq!(url_escape("top-earning"), "top-earning");
        assert_eq!(url_escape("a b"), "a%20b");
    }

    #[test]
    fn reads_the_shop_list_including_bundles() {
        let json = rustblox_api::json::parse(
            r#"{"data":[
                {"id":527373900,"itemType":"Asset","assetType":42,"name":"Restless Souls Bandana",
                 "creatorName":"Roblox","price":300,"favoriteCount":15943,"itemRestrictions":[]},
                {"id":192,"itemType":"Bundle","name":"Korblox Deathspeaker","creatorName":"Roblox",
                 "price":17000,"itemRestrictions":["Limited"]},
                {"id":63690008,"itemType":"Asset","assetType":41,"name":"Pal Hair","price":0,
                 "priceStatus":"Free","itemRestrictions":[]},
                {"id":0,"name":"dropped: no id"}
            ]}"#,
        )
        .unwrap();
        let rows = parse_catalog(&json);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].kind, "Face accessory");
        assert_eq!(rows[0].price_line(), "300 R$");
        assert_eq!(rows[0].url(), "https://www.roblox.com/catalog/527373900");
        assert_eq!(rows[1].kind, "Bundle");
        assert!(rows[1].limited, "a limited item is marked as one");
        assert_eq!(rows[1].url(), "https://www.roblox.com/bundles/192");
        assert_eq!(rows[2].kind, "Hair");
        assert_eq!(rows[2].price_line(), "Free");
    }

    #[test]
    fn reads_what_a_user_is_wearing() {
        let json = rustblox_api::json::parse(
            r#"{"playerAvatarType":"R15","assets":[
                {"id":1,"name":"Pal Hair","assetType":{"id":41,"name":"Hair"}},
                {"id":11,"name":"Blue Shirt","assetTypeId":11},
                {"id":0,"name":""}
            ]}"#,
        )
        .unwrap();
        let worn = parse_worn(&json);
        assert_eq!(worn.len(), 2);
        assert_eq!(worn[0].kind, "Hair");
        assert_eq!(worn[1].kind, "Shirt", "an id is enough to name the kind");
    }

    #[test]
    fn the_list_keeps_the_start_place_for_the_hand_off() {
        let json = rustblox_api::json::parse(
            r#"{"games":[{"name":"Island","universeId":42,"rootPlaceId":920587237}]}"#,
        )
        .unwrap();
        let rows = parse_game_list(&json);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].universe_id, 42);
        assert_eq!(rows[0].place_id, 920587237);
    }

    #[test]
    fn search_matches_name_creator_and_genre() {
        let game = GameRow {
            name: "Tower of Hell".to_string(),
            creator: "YXCeptional".to_string(),
            genre: "Obby".to_string(),
            ..GameRow::default()
        };
        assert!(game.matches(""));
        assert!(game.matches("tower"));
        assert!(game.matches("yxce"));
        assert!(game.matches("obby"));
        assert!(!game.matches("racing"));
    }

    #[test]
    fn card_subtitles_degrade_gracefully() {
        let game = GameRow::default();
        assert_eq!(game.subtitle(), "no live data");
        let game = GameRow { playing: 1500, genre: "Obby".to_string(), ..GameRow::default() };
        assert_eq!(game.subtitle(), "1.5K playing · Obby");
    }
}
