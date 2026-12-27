//! Thumbnails: game icons and avatars, decoded with RustBlox's own PNG decoder and painted with
//! half-block characters.
//!
//! A terminal cell can show two pixels (`▀` paints the top half in the foreground colour and the
//! bottom half in the background), so a 16×8-cell card thumbnail is a 16×16-pixel image. That is
//! small, but it is enough to recognise an icon, and it costs nothing: the bytes come from
//! `thumbnails.roblox.com`, [`rustblox_codec::decode_png`] turns them into RGBA, and [`blocks`]
//! averages them down to cells.
//!
//! Until an image arrives — or when there is no network at all — [`placeholder`] draws a
//! deterministic tile from the id, so a card never shows a hole and the layout never jumps.

use crate::theme;
use rustblox_core::Result;
use rustblox_render::Texture;
use std::collections::{HashMap, HashSet};

/// What the client knows about one image.
#[derive(Clone, Debug, PartialEq)]
pub enum Thumb {
    /// Requested, but not back yet.
    Loading,
    /// Decoded and ready to draw.
    Ready(Texture),
    /// The fetch failed; the reason is kept for the status line.
    Failed(String),
}

/// The image caches, keyed by universe or user id.
#[derive(Default)]
pub struct Thumbs {
    games: HashMap<u64, Thumb>,
    users: HashMap<u64, Thumb>,
    pending_games: HashSet<u64>,
    pending_users: HashSet<u64>,
}

impl Thumbs {
    /// An empty cache.
    pub fn new() -> Thumbs {
        Thumbs::default()
    }

    /// The cached game icon, if there is one.
    pub fn game(&self, universe_id: u64) -> Option<&Thumb> {
        self.games.get(&universe_id)
    }

    /// The cached avatar, if there is one.
    pub fn user(&self, user_id: u64) -> Option<&Thumb> {
        self.users.get(&user_id)
    }

    /// Marks a game icon as wanted; returns `true` the first time, so the caller starts one job.
    pub fn want_game(&mut self, universe_id: u64) -> bool {
        if self.games.contains_key(&universe_id) || !self.pending_games.insert(universe_id) {
            return false;
        }
        self.games.insert(universe_id, Thumb::Loading);
        true
    }

    /// Marks an avatar as wanted; returns `true` the first time.
    pub fn want_user(&mut self, user_id: u64) -> bool {
        if self.users.contains_key(&user_id) || !self.pending_users.insert(user_id) {
            return false;
        }
        self.users.insert(user_id, Thumb::Loading);
        true
    }

    /// Stores a decoded game icon.
    pub fn insert_game(&mut self, universe_id: u64, result: Result<Texture>) {
        self.pending_games.remove(&universe_id);
        self.games.insert(universe_id, into_thumb(result));
    }

    /// Stores a decoded avatar.
    pub fn insert_user(&mut self, user_id: u64, result: Result<Texture>) {
        self.pending_users.remove(&user_id);
        self.users.insert(user_id, into_thumb(result));
    }

    /// How many images are in flight.
    pub fn pending(&self) -> usize {
        self.pending_games.len() + self.pending_users.len()
    }

    /// How many images are ready.
    pub fn ready(&self) -> usize {
        self.games
            .values()
            .chain(self.users.values())
            .filter(|thumb| matches!(thumb, Thumb::Ready(_)))
            .count()
    }
}

fn into_thumb(result: Result<Texture>) -> Thumb {
    match result {
        Ok(texture) => Thumb::Ready(texture),
        Err(error) => Thumb::Failed(short(&error.to_string())),
    }
}

fn short(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() > 70 {
        let clipped: String = trimmed.chars().take(69).collect();
        format!("{}…", clipped)
    } else {
        trimmed.to_string()
    }
}

/// Decodes a PNG from the network into a texture.
pub fn decode(bytes: &[u8]) -> Result<Texture> {
    Texture::decode_png(bytes)
}

/// A deterministic placeholder tile for an id that has no image yet.
///
/// It is a gradient with diagonal banding, seeded by the id, in the client's own palette — it
/// looks deliberate instead of looking broken, and it is never mistaken for a real icon.
pub fn placeholder(seed: u64, side: u32) -> Texture {
    let side = side.clamp(2, 512);
    let phase = (seed % 360) as f32;
    let base = mix(theme::ACCENT, (60, 66, 80), (seed % 100) as f32 / 100.0);
    let mut pixels = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let fx = x as f32 / side as f32;
            let fy = y as f32 / side as f32;
            let diagonal = (fx + fy + phase / 360.0).fract();
            let band = if (fx * 8.0).floor() as i64 + (fy * 8.0).floor() as i64 % 2 == 0 {
                0.16
            } else {
                0.0
            };
            let shade = 0.35 + 0.45 * diagonal + band;
            let (r, g, b) = (
                (base.0 as f32 * shade).min(255.0) as u8,
                (base.1 as f32 * shade).min(255.0) as u8,
                (base.2 as f32 * shade).min(255.0) as u8,
            );
            pixels.extend_from_slice(&[r, g, b, 255]);
        }
    }
    Texture { width: side, height: side, pixels }
}

fn mix(first: theme::Color, second: theme::Color, amount: f32) -> theme::Color {
    let amount = amount.clamp(0.0, 1.0);
    let blend = |a: u8, b: u8| ((a as f32) * (1.0 - amount) + (b as f32) * amount) as u8;
    (
        blend(first.0, second.0),
        blend(first.1, second.1),
        blend(first.2, second.2),
    )
}

/// Paints a texture into `columns` × `rows` terminal cells.
///
/// Each cell is the average of the texture area it covers (top half → foreground, bottom half →
/// background), so shrinking a 150×150 icon to 16×16 cells still shows its colours instead of
/// picking one stray pixel.
pub fn blocks(texture: &Texture, columns: u32, rows: u32) -> Vec<String> {
    let columns = columns.max(1);
    let rows = rows.max(1);
    let mut lines = Vec::with_capacity(rows as usize);
    for row in 0..rows {
        let mut line = String::with_capacity((columns as usize) * 24);
        for column in 0..columns {
            let top = cell(texture, column, row * 2, columns, rows * 2);
            let bottom = cell(texture, column, row * 2 + 1, columns, rows * 2);
            line.push_str(&format!(
                "\x1b[38;2;{};{};{}m\x1b[48;2;{};{};{}m▀",
                top.0, top.1, top.2, bottom.0, bottom.1, bottom.2
            ));
        }
        line.push_str("\x1b[0m");
        lines.push(line);
    }
    lines
}

fn cell(texture: &Texture, column: u32, pixel_row: u32, columns: u32, pixel_rows: u32) -> theme::Color {
    let x0 = column as u64 * texture.width as u64 / columns as u64;
    let x1 = ((column as u64 + 1) * texture.width as u64 / columns as u64).max(x0 + 1);
    let y0 = pixel_row as u64 * texture.height as u64 / pixel_rows as u64;
    let y1 = ((pixel_row as u64 + 1) * texture.height as u64 / pixel_rows as u64).max(y0 + 1);

    let mut r = 0_u64;
    let mut g = 0_u64;
    let mut b = 0_u64;
    let mut count = 0_u64;
    for y in y0..y1.min(texture.height as u64) {
        for x in x0..x1.min(texture.width as u64) {
            let index = (y as usize * texture.width as usize + x as usize) * 4;
            r += u64::from(texture.pixels[index]);
            g += u64::from(texture.pixels[index + 1]);
            b += u64::from(texture.pixels[index + 2]);
            count += 1;
        }
    }
    if count == 0 {
        return (0, 0, 0);
    }
    (
        (r / count) as u8,
        (g / count) as u8,
        (b / count) as u8,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texture(width: u32, height: u32, colour: [u8; 4]) -> Texture {
        Texture {
            width,
            height,
            pixels: colour.iter().copied().cycle().take((width * height * 4) as usize).collect(),
        }
    }

    #[test]
    fn wanting_an_image_starts_exactly_one_job() {
        let mut thumbs = Thumbs::new();
        assert!(thumbs.want_game(7));
        assert!(!thumbs.want_game(7));
        assert_eq!(thumbs.pending(), 1);
        assert_eq!(thumbs.game(7), Some(&Thumb::Loading));

        thumbs.insert_game(7, Ok(texture(2, 2, [255, 0, 0, 255])));
        assert_eq!(thumbs.pending(), 0);
        assert!(matches!(thumbs.game(7), Some(Thumb::Ready(_))));
        assert!(!thumbs.want_game(7), "a cached image is not fetched again");
    }

    #[test]
    fn a_failure_is_remembered_without_retrying_forever() {
        let mut thumbs = Thumbs::new();
        assert!(thumbs.want_user(3));
        thumbs.insert_user(3, Err(rustblox_core::Error::new("no network")));
        assert!(matches!(thumbs.user(3), Some(Thumb::Failed(_))));
        assert!(!thumbs.want_user(3));
        assert_eq!(thumbs.ready(), 0);
    }

    #[test]
    fn blocks_match_the_requested_cell_size() {
        let tile = texture(4, 4, [10, 20, 30, 255]);
        let lines = blocks(&tile, 6, 3);
        assert_eq!(lines.len(), 3);
        for line in &lines {
            assert_eq!(theme::visible_width(line), 6);
        }
        // The colour survives the downscale.
        assert!(lines[0].contains("\x1b[38;2;10;20;30m"));
    }

    #[test]
    fn downscaling_averages_the_area_a_cell_covers() {
        // Left column red, right column blue.
        let mut pixels = Vec::new();
        for _y in 0..2 {
            pixels.extend_from_slice(&[255, 0, 0, 255]);
            pixels.extend_from_slice(&[0, 0, 255, 255]);
        }
        let tile = Texture { width: 2, height: 2, pixels };
        let line = &blocks(&tile, 2, 1)[0];
        assert!(line.starts_with("\x1b[38;2;255;0;0m"), "{}", line);
        // Second cell's foreground is the blue pixel.
        assert!(line.contains("\x1b[38;2;0;0;255m"));
    }

    #[test]
    fn placeholders_are_deterministic_and_never_empty() {
        let first = placeholder(9, 8);
        let second = placeholder(9, 8);
        assert_eq!(first, second);
        assert_eq!(first.width, 8);
        assert_ne!(placeholder(10, 8), first);
        assert!(first.pixels.chunks(4).all(|pixel| pixel[3] == 255));
    }
}
