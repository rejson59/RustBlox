//! Drawing primitives: cards, shelves, rows and avatars.
//!
//! Every widget returns lines that are exactly as wide as it was asked for, because the page
//! builders stitch them together (`grid`), the frame pads the result to the terminal width, and
//! the tests check the arithmetic. Nothing here knows about the app state: a widget takes the
//! data it draws and the size it has.

use crate::data::{FriendRow, GameRow, PlaceEntry};
use crate::theme;
use crate::theme::{paint, visible_width, Color};
use crate::thumbs::{self, Thumb};
use rustblox_render::Texture;

/// The width of a game card, in cells.
pub const CARD_WIDTH: u32 = 22;
/// The height of a game card, in cells.
pub const CARD_HEIGHT: u32 = 10;

/// A section heading with a rule that fills the remaining width.
pub fn section(title: &str, note: &str, width: usize) -> String {
    let mut left = format!(" {} ", paint(&theme::bold(title), theme::ACCENT));
    if !note.is_empty() {
        left.push_str(&paint(note, theme::DIM));
        left.push(' ');
    }
    let used = visible_width(&left);
    if used >= width {
        return theme::fit(&left, width);
    }
    format!("{}{}", left, theme::rule(width - used, theme::FAINT))
}

/// One game card: a border, a thumbnail, a name and a subtitle.
///
/// `art` comes from [`thumbs::blocks`] and is reused as-is when it is the right size; anything
/// else is replaced by a placeholder line, so a card is never half-drawn.
pub fn card(
    title: &str,
    subtitle: &str,
    art: &[String],
    width: u32,
    height: u32,
    selected: bool,
) -> Vec<String> {
    let width = width.max(6);
    let height = height.max(4);
    let inner = (width - 2) as usize;
    let border = if selected { theme::ACCENT } else { theme::FAINT };
    let edge = |left: &str, right: &str, fill: char| {
        paint(
            &format!("{}{}{}", left, fill.to_string().repeat(inner), right),
            border,
        )
    };

    let mut lines = Vec::with_capacity(height as usize);
    lines.push(edge("╭", "╮", '─'));

    let text_rows = 2_u32;
    let art_rows = height.saturating_sub(2 + text_rows).max(1);
    for row in 0..art_rows {
        let content = match art.get(row as usize) {
            Some(line) => theme::fit(line, inner),
            None => theme::fit(&paint(&"·".repeat(inner), theme::FAINT), inner),
        };
        lines.push(format!(
            "{}{}{}",
            paint("│", border),
            content,
            paint("│", border)
        ));
    }

    let title_color = if selected { theme::ACCENT } else { theme::TEXT };
    let title_line = format!(" {}{}", paint(&theme::truncate(title, inner.saturating_sub(1)), title_color), "");
    lines.push(format!("{}{}{}", paint("│", border), theme::fit(&title_line, inner), paint("│", border)));
    let subtitle_line = format!(" {}", paint(&theme::truncate(subtitle, inner.saturating_sub(1)), theme::DIM));
    lines.push(format!("{}{}{}", paint("│", border), theme::fit(&subtitle_line, inner), paint("│", border)));

    lines.push(edge("╰", "╯", '─'));
    lines
}

/// Places several cards side by side, `per_row` at a time, separated by one column.
pub fn grid(cards: Vec<Vec<String>>, per_row: usize, width: usize) -> Vec<String> {
    let per_row = per_row.max(1);
    let card_width = cards
        .first()
        .and_then(|card| card.first())
        .map(|line| visible_width(line))
        .unwrap_or(0);
    let mut lines = Vec::new();
    for chunk in cards.chunks(per_row) {
        let height = chunk.iter().map(|card| card.len()).max().unwrap_or(0);
        for row in 0..height {
            let mut line = String::new();
            for (index, card) in chunk.iter().enumerate() {
                if index > 0 {
                    line.push(' ');
                }
                match card.get(row) {
                    Some(text) => line.push_str(&theme::fit(text, card_width)),
                    None => line.push_str(&" ".repeat(card_width)),
                }
            }
            lines.push(theme::fit(&line, width));
        }
    }
    lines
}

/// How many cards of a given width fit into `width` columns, with a one-column gap.
pub fn per_row(width: usize, card_width: u32) -> usize {
    let card_width = card_width as usize;
    if card_width == 0 {
        return 1;
    }
    ((width + 1) / (card_width + 1)).max(1)
}

/// The blocks for a game icon, using the cache and falling back to a placeholder tile.
pub fn game_art(thumb: Option<&Thumb>, universe_id: u64, columns: u32, rows: u32) -> Vec<String> {
    match thumb {
        Some(Thumb::Ready(texture)) => thumbs::blocks(texture, columns, rows),
        Some(Thumb::Failed(_)) | None => {
            let texture = thumbs::placeholder(universe_id, 32);
            thumbs::blocks(&texture, columns, rows)
        }
        Some(Thumb::Loading) => {
            let texture = thumbs::placeholder(universe_id, 32);
            dim_blocks(&thumbs::blocks(&texture, columns, rows))
        }
    }
}

/// The blocks for a user avatar.
pub fn avatar_art(thumb: Option<&Thumb>, user_id: u64, columns: u32, rows: u32) -> Vec<String> {
    match thumb {
        Some(Thumb::Ready(texture)) => thumbs::blocks(texture, columns, rows),
        Some(Thumb::Failed(_)) | None => {
            thumbs::blocks(&thumbs::placeholder(user_id, 32), columns, rows)
        }
        Some(Thumb::Loading) => dim_blocks(&thumbs::blocks(&thumbs::placeholder(user_id, 32), columns, rows)),
    }
}

fn dim_blocks(lines: &[String]) -> Vec<String> {
    // A loading tile is drawn with a dimmer glyph so it reads as "not here yet".
    lines
        .iter()
        .map(|line| line.replace('▀', "▒"))
        .collect()
}

/// A one-cell colour swatch, for places where a full avatar would take too much room.
pub fn swatch(thumb: Option<&Thumb>, seed: u64, cells: usize) -> String {
    let texture = match thumb {
        Some(Thumb::Ready(texture)) => texture.clone(),
        _ => thumbs::placeholder(seed, 8),
    };
    theme::on_background(&" ".repeat(cells.max(1)), average(&texture))
}

fn average(texture: &Texture) -> Color {
    let count = (texture.width as usize * texture.height as usize).max(1);
    let mut r = 0_u64;
    let mut g = 0_u64;
    let mut b = 0_u64;
    for pixel in texture.pixels.chunks(4) {
        if pixel.len() < 3 {
            break;
        }
        r += u64::from(pixel[0]);
        g += u64::from(pixel[1]);
        b += u64::from(pixel[2]);
    }
    ((r / count as u64) as u8, (g / count as u64) as u8, (b / count as u64) as u8)
}

/// One line in the "continue playing" shelf.
pub fn place_row(place: &PlaceEntry, width: usize, selected: bool) -> String {
    let marker = if selected { paint("▸", theme::ACCENT) } else { " ".to_string() };
    let name_color = if selected { theme::ACCENT } else { theme::TEXT };
    let name = format!("{:<22}", theme::truncate(&place.name, 22));
    let line = format!(
        "  {} {} {}",
        marker,
        paint(&name, name_color),
        paint(&place.summary(), theme::DIM)
    );
    theme::fit(&line, width)
}

/// One line in the friends list, with a colour swatch standing in for the avatar.
pub fn friend_row(friend: &FriendRow, thumb: Option<&Thumb>, width: usize, selected: bool) -> String {
    let marker = if selected { paint("▸", theme::ACCENT) } else { " ".to_string() };
    let color = if selected { theme::ACCENT } else { theme::TEXT };
    let name = format!("{:<28}", theme::truncate(&friend.label(), 28));
    let line = format!(
        "  {} {} {}  {}",
        marker,
        swatch(thumb, friend.id, 2),
        paint(&name, color),
        paint(&format!("id {}", friend.id), theme::DIM)
    );
    theme::fit(&line, width)
}

/// A `label: value` line, as the profile pages use.
pub fn field(label: &str, value: &str, width: usize) -> String {
    let line = format!(
        "  {} {}",
        paint(&format!("{:<12}", label), theme::DIM),
        paint(value, theme::TEXT)
    );
    theme::fit(&line, width)
}

/// One line of the settings list: a marker, a label, and the value it is set to.
pub fn setting_row(label: &str, value: &str, selected: bool, width: usize) -> String {
    let marker = if selected { "▸" } else { " " };
    let label_color = if selected { theme::ACCENT } else { theme::TEXT };
    let value_color = if selected { theme::TEXT } else { theme::DIM };
    let line = format!(
        " {} {} {}",
        paint(marker, theme::ACCENT),
        paint(&format!("{:<18}", theme::truncate(label, 18)), label_color),
        paint(value, value_color)
    );
    theme::fit(&line, width)
}

/// A key/value line whose value is allowed to be dim (for "unknown yet" placeholders).
pub fn field_dim(label: &str, value: &str, width: usize) -> String {
    let line = format!(
        "  {} {}",
        paint(&format!("{:<12}", label), theme::DIM),
        paint(value, theme::DIM)
    );
    theme::fit(&line, width)
}

/// Wraps a paragraph into indented, dim lines.
pub fn paragraph(text: &str, width: usize) -> Vec<String> {
    let usable = width.saturating_sub(4).max(8);
    theme::wrap(text, usable)
        .into_iter()
        .map(|line| theme::fit(&format!("    {}", paint(&line, theme::TEXT)), width))
        .collect()
}

/// A game's detail header: icon on the left, facts on the right.
pub fn game_header(game: &GameRow, art: &[String], width: usize) -> Vec<String> {
    let art_width = art.first().map(|line| visible_width(line)).unwrap_or(0);
    let mut lines = Vec::new();
    for (index, art_line) in art.iter().enumerate() {
        let right = match index {
            0 => paint(&theme::truncate(&game.name, width.saturating_sub(art_width + 3)), theme::TEXT),
            1 => paint(&theme::truncate(&game.creator, width.saturating_sub(art_width + 3)), theme::DIM),
            2 => paint(
                &format!("{} playing", theme::count(game.playing)),
                theme::ACCENT,
            ),
            _ => String::new(),
        };
        let line = format!("  {}   {}", art_line, right);
        lines.push(theme::fit(&line, width));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn art(columns: u32, rows: u32) -> Vec<String> {
        thumbs::blocks(&thumbs::placeholder(1, 16), columns, rows)
    }

    #[test]
    fn a_card_is_exactly_the_size_it_was_given() {
        let card = card("Island", "1.2K playing · Obby", &art(20, 6), CARD_WIDTH, CARD_HEIGHT, false);
        assert_eq!(card.len(), CARD_HEIGHT as usize);
        for line in &card {
            assert_eq!(visible_width(line), CARD_WIDTH as usize, "{:?}", line);
        }
        assert!(card[0].contains('╭'));
        assert!(card.last().unwrap().contains('╯'));
    }

    #[test]
    fn a_selected_card_uses_the_accent_colour() {
        let selected = card("Island", "", &art(20, 6), CARD_WIDTH, CARD_HEIGHT, true);
        let normal = card("Island", "", &art(20, 6), CARD_WIDTH, CARD_HEIGHT, false);
        assert!(selected[0].contains("\x1b[38;2;226;61;61m"));
        assert!(!normal[0].contains("\x1b[38;2;226;61;61m"));
    }

    #[test]
    fn cards_line_up_in_a_grid() {
        let cards: Vec<Vec<String>> = (0..5)
            .map(|index| card(&format!("Game {}", index), "no live data", &art(20, 6), CARD_WIDTH, CARD_HEIGHT, false))
            .collect();
        let lines = grid(cards, 3, 80);
        // Five cards over three columns is two rows of cards.
        assert_eq!(lines.len(), CARD_HEIGHT as usize * 2);
        for line in &lines {
            assert!(visible_width(line) <= 80, "{:?}", line);
        }
        // The first line holds three cards.
        assert_eq!(lines[0].matches('╭').count(), 3);
        assert_eq!(lines[CARD_HEIGHT as usize].matches('╭').count(), 2);
    }

    #[test]
    fn a_section_heading_fills_the_width() {
        let line = section("Popular right now", "24 games", 70);
        assert_eq!(visible_width(&line), 70);
        assert!(line.contains("Popular right now"));
        assert!(line.contains("24 games"));
    }

    #[test]
    fn place_rows_show_the_numbers() {
        let place = PlaceEntry::new("showcase", "examples/showcase.rbxlx");
        let line = place_row(&place, 60, true);
        assert_eq!(visible_width(&line), 60);
        assert!(line.contains("showcase"));
        assert!(line.contains("loading…"));
    }

    #[test]
    fn friend_rows_carry_a_swatch_and_the_handle() {
        let friend = FriendRow { id: 42, name: "builder".to_string(), display_name: "Bob".to_string() };
        let line = friend_row(&friend, None, 60, false);
        assert_eq!(visible_width(&line), 60);
        assert!(line.contains("Bob (@builder)"));
        assert!(line.contains("id 42"));
    }

    #[test]
    fn paragraphs_are_indented_and_wrapped() {
        let text = "A very long description that has to wrap across several lines of the card.";
        let lines = paragraph(text, 40);
        assert!(lines.len() > 1);
        for line in &lines {
            assert!(visible_width(line) <= 40);
            assert!(theme::visible_width(line) >= 4);
        }
    }

    #[test]
    fn per_row_never_returns_zero() {
        assert_eq!(per_row(80, CARD_WIDTH), 3);
        assert_eq!(per_row(10, CARD_WIDTH), 1);
        assert_eq!(per_row(0, CARD_WIDTH), 1);
    }
}
