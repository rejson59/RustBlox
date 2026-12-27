//! Assembling a frame: the top bar, the page body, the footer, and the place viewport.
//!
//! A frame is a `String` of escape sequences, so it can be compared in tests, printed by the event
//! loop or dumped by `--still` in CI. The layout is fixed: two header lines, `rows - 4` body lines
//! and two footer lines, which is exactly `rows` lines per frame at exactly `columns` characters
//! per line, so nothing jumps around when you change page.

use crate::app::{App, Hit, Hotspot, Page, TABS};
use crate::pages;
use crate::theme;
use crate::theme::{paint, visible_width};
use rustblox_render::{render, to_halfblocks};

/// Builds a complete frame.
pub fn frame(app: &mut App) -> String {
    let mut output = String::with_capacity(96 * 1024);
    // Every frame rebuilds the clickable map from scratch: the layout can scroll between frames.
    app.hotspots.clear();
    output.push_str("\x1b[H");
    output.push_str(&top_bar(app));
    output.push('\n');
    output.push_str(&title_bar(app));
    output.push('\n');
    output.push_str(&body(app));
    output.push_str(&footer(app));
    // Erase anything left over from a larger previous frame.
    output.push_str("\x1b[J");
    app.dirty = false;
    output
}

/// Everything the viewport's pixels depend on, as one number.
///
/// Rendering is the expensive part of a frame, and an idle client (or one where only the cursor
/// moved) does not change the camera at all, so the previous image is reused instead of being
/// rasterised again.
fn viewport_key(app: &App, width: u32, height: u32) -> u64 {
    let mut key = app.open_place as u64;
    for part in [
        app.orbit.yaw.to_bits() as u64,
        app.orbit.pitch.to_bits() as u64,
        app.orbit.distance.map(|distance| distance.to_bits() as u64).unwrap_or(0),
        u64::from(app.orbit.shading),
        u64::from(app.orbit.textured),
        u64::from(width),
        u64::from(height),
    ] {
        key = key.wrapping_mul(0x0000_0100_0000_01b3).wrapping_add(part);
    }
    key
}

/// The line with the wordmark and the tabs; every tab is clickable.
fn top_bar(app: &mut App) -> String {
    let mut left = String::new();
    left.push_str(&format!(
        " {} {} ",
        paint("▐", theme::ACCENT),
        paint(&theme::bold("RustBlox"), theme::ACCENT)
    ));
    let mut x = visible_width(&left);
    for (index, tab) in TABS.iter().enumerate() {
        let label = format!(" {} ", tab.tab_title());
        let label_width = visible_width(&label);
        // The top bar is screen row 1, and the mouse counts from 1.
        app.hotspots.push(Hotspot {
            x0: (x + 1) as u16,
            y0: 1,
            x1: (x + label_width) as u16,
            y1: 1,
            hit: Hit::Tab(*tab),
        });
        x += label_width + 1;
        if app.page.tab_index() == Some(index) {
            left.push_str(&theme::chip(&label, theme::ACCENT, (18, 18, 20)));
        } else {
            left.push_str(&paint(&label, theme::DIM));
        }
        left.push(' ');
    }
    if !app.page.is_tab() {
        left.push_str(&theme::chip(
            &format!(" {} ", app.page.tab_title()),
            theme::SURFACE,
            theme::TEXT,
        ));
    }

    let mut right = paint(&app.account_line(), theme::TEXT);
    if let Some(account) = &app.account {
        right.push_str(&paint(
            &format!(" · {} friends", theme::count(account.friend_count as i64)),
            theme::FAINT,
        ));
    }
    right.push_str(&paint(
        &format!(" · {}", app.frame_ms),
        theme::FAINT,
    ));

    let width = app.columns as usize;
    let used = visible_width(&left) + visible_width(&right);
    if used >= width {
        return theme::fit(&left, width);
    }
    format!("{}{}{}", left, " ".repeat(width - used), right)
}

/// The search box when it is open, otherwise the page title on a rule.
fn title_bar(app: &App) -> String {
    let width = app.columns as usize;
    if let Some(text) = &app.search {
        let prompt = format!(
            " {} {} {}",
            paint("Search", theme::ACCENT),
            paint(&format!("{}█", text), theme::TEXT),
            paint("Enter keep · Esc clear", theme::FAINT)
        );
        let line = format!("{}{}", prompt, theme::rule(width.saturating_sub(visible_width(&prompt)), theme::FAINT));
        return theme::fit(&line, width);
    }

    let mut left = format!(" {} ", paint(app.page.tab_title(), theme::TEXT));
    if !app.filter.is_empty() {
        left.push_str(&paint(&format!("filter: {} ", app.filter), theme::ACCENT));
    }
    let note = match app.page {
        Page::Home => format!(
            "{} places · {} experiences ",
            app.places.len(),
            app.games.len()
        ),
        Page::Discover | Page::Game => format!("{} experiences ", app.games.len()),
        Page::Friends => format!("{} friends ", app.friends.len()),
        Page::Place => app
            .current_place()
            .map(|place| format!("{} · {} triangles ", place.name, place.triangle_count()))
            .unwrap_or_default(),
        _ => String::new(),
    };
    let used = visible_width(&left) + visible_width(&note);
    let line = if used >= width {
        left
    } else {
        format!(
            "{}{}{}",
            left,
            theme::rule(width - used, theme::FAINT),
            paint(&note, theme::FAINT)
        )
    };
    theme::fit(&line, width)
}

/// The page body, scroll-adjusted, or the viewport on the place page.
fn body(app: &mut App) -> String {
    let rows = app.rows.saturating_sub(4).max(1) as usize;
    if app.welcome {
        // The card is body-shaped, so nothing else in the frame has to change.
        app.scroll_note = String::new();
        let mut output = String::new();
        for line in pages::welcome(app) {
            output.push_str(&line);
            output.push('\n');
        }
        return output;
    }
    if app.page == Page::Place {
        app.scroll_note = String::new();
        return place_body(app, rows);
    }

    let content = pages::build(app);
    let mut scroll = app.scroll;
    let total = content.lines.len();
    if let Some(focus) = content.focus_line {
        if focus < scroll {
            scroll = focus;
        } else if focus >= scroll + rows {
            scroll = focus + 1 - rows;
        }
    }
    let max_scroll = total.saturating_sub(rows);
    app.scroll = scroll.min(max_scroll);
    let scroll = app.scroll;

    // Move the page's clickable areas onto the screen: two header rows above the body, minus
    // whatever the body has scrolled by.
    let top = 3_i32;
    for spot in &content.hotspots {
        let y0 = top + i32::from(spot.y0) - scroll as i32;
        let y1 = top + i32::from(spot.y1) - scroll as i32;
        if y1 < top || y0 >= top + rows as i32 {
            continue;
        }
        app.hotspots.push(Hotspot {
            x0: spot.x0 + 1,
            y0: y0.max(top) as u16,
            x1: spot.x1 + 1,
            y1: y1.min(top + rows as i32 - 1) as u16,
            hit: spot.hit,
        });
    }
    app.scroll_note = if max_scroll == 0 {
        String::new()
    } else {
        format!(
            "lines {}–{} of {}",
            scroll + 1,
            (scroll + rows).min(total),
            total
        )
    };

    let width = app.columns as usize;
    let mut output = String::new();
    for index in 0..rows {
        match content.lines.get(scroll + index) {
            Some(line) => output.push_str(&theme::fit(line, width)),
            None => output.push_str(&" ".repeat(width)),
        }
        output.push('\n');
    }
    output
}

/// The viewport plus a caption, filling the body.
fn place_body(app: &mut App, rows: usize) -> String {
    let columns = app.columns.max(8);
    let viewport_rows = rows.saturating_sub(1).max(3) as u32;
    // Two pixels per character cell horizontally and four per row, which `to_halfblocks`
    // turns back into exactly `columns × viewport_rows` characters.
    let width = (columns * 2).clamp(16, 1920);
    let height = (viewport_rows * 4).clamp(8, 1080);

    let key = viewport_key(app, width, height);
    let mut lines: Vec<String> = if app.viewport_key == Some(key) && !app.viewport_lines.is_empty() {
        // Nothing about the camera or the scene changed: reuse the image that was already drawn.
        app.viewport_lines.clone()
    } else {
        Vec::new()
    };
    let reused = !lines.is_empty();
    if !reused {
        if let Some(options) = app.render_options(width, height) {
            let index = app.open_place;
            if let Some(scene) = app.places.get(index).and_then(|place| place.scene()) {
                let image = render(scene, &options);
                lines = to_halfblocks(&image, columns)
                    .lines()
                    .map(|line| line.to_string())
                    .collect();
                app.viewport_key = Some(key);
                app.viewport_lines = lines.clone();
            }
        }
    }
    lines.resize(viewport_rows as usize, String::new());
    lines.truncate(viewport_rows as usize);

    let caption = match app.current_place() {
        Some(place) => format!(
            "{} · {} parts · {} triangles · yaw {:.0}° pitch {:.0}° {}{}",
            place.name,
            place.part_count(),
            place.triangle_count(),
            app.orbit.yaw,
            app.orbit.pitch,
            if app.orbit.shading { "shaded" } else { "flat" },
            if app.orbit.textured { " · textured" } else { "" }
        ),
        None => "no place open".to_string(),
    };
    lines.push(theme::fit(
        &format!("  {}", paint(&caption, theme::DIM)),
        columns as usize,
    ));

    let mut output = String::new();
    for line in lines {
        output.push_str(&line);
        output.push('\n');
    }
    output
}

/// The two footer lines: hints (or the search prompt) and the status message.
fn footer(app: &App) -> String {
    let width = app.columns as usize;
    let mut hints = pages::hints(app);
    if !app.scroll_note.is_empty() {
        hints.push_str(&format!(" · {}", app.scroll_note));
    }
    if app.thumbs.pending() > 0 {
        hints.push_str(&format!(" · {} images loading", app.thumbs.pending()));
    }
    format!(
        "{}\n{}",
        theme::fit(&format!("  {}", paint(&hints, theme::DIM)), width),
        theme::fit(&format!("  {}", paint(&app.status, theme::TEXT)), width)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Page;
    use crate::data::{Account, GameRow, PlaceEntry};

    fn busy_app(columns: u32, rows: u32) -> App {
        let mut app = App::new(None, columns, rows);
        // Absolute paths: the unit tests run with the crate directory as their working directory.
        app.places = vec![
            PlaceEntry::new("baseplate", concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/baseplate.rbxlx")),
            PlaceEntry::new("showcase", concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/showcase.rbxlx")),
        ];
        app.games = (0..6)
            .map(|index| GameRow {
                universe_id: index + 1,
                name: format!("Experience {}", index),
                creator: "creator".to_string(),
                playing: 1000 * (index as i64 + 1),
                genre: "Obby".to_string(),
                ..GameRow::default()
            })
            .collect();
        app.account = Some(Account {
            id: 1,
            name: "builder".to_string(),
            display_name: "Bob".to_string(),
            friend_count: 12,
            ..Account::default()
        });
        app
    }

    fn visible_lines(text: &str) -> Vec<String> {
        text.trim_end_matches('\n')
            .split('\n')
            .map(|line| line.to_string())
            .collect()
    }

    #[test]
    fn every_frame_fills_the_terminal_exactly() {
        let mut app = busy_app(100, 30);
        for page in [
            Page::Home,
            Page::Discover,
            Page::Avatar,
            Page::Friends,
            Page::Profile,
            Page::Help,
            Page::Settings,
            Page::Shop,
        ] {
            app.page = page;
            let text = frame(&mut app);
            let lines = visible_lines(&text);
            assert_eq!(lines.len(), 30, "{:?} had {} lines", page, lines.len());
            for line in &lines {
                assert!(
                    visible_width(line) <= 100,
                    "{:?} line is {} wide: {:?}",
                    page,
                    visible_width(line),
                    line
                );
            }
        }
    }

    #[test]
    fn the_top_bar_marks_the_active_tab_and_the_account() {
        let mut app = busy_app(110, 30);
        app.page = Page::Discover;
        let text = frame(&mut app);
        // The active tab is a chip, i.e. it has a background colour.
        assert!(text.contains("\x1b[48;2;226;61;61m"));
        assert!(text.contains("Bob (@builder)"));
        assert!(text.contains("12 friends"));
        for tab in TABS {
            assert!(text.contains(tab.tab_title()), "missing tab {}", tab.tab_title());
        }
    }

    #[test]
    fn a_narrow_terminal_still_produces_one_line_per_row() {
        let mut app = busy_app(48, 20);
        let text = frame(&mut app);
        let lines = visible_lines(&text);
        assert_eq!(lines.len(), 20);
        for line in &lines {
            assert!(visible_width(line) <= 48, "{:?}", line);
        }
    }

    #[test]
    fn the_frame_maps_clicks_onto_the_tabs_and_the_shelf() {
        let mut app = busy_app(100, 30);
        frame(&mut app);
        let tabs: Vec<&Hotspot> = app
            .hotspots
            .iter()
            .filter(|spot| matches!(spot.hit, Hit::Tab(_)))
            .collect();
        assert_eq!(tabs.len(), TABS.len(), "every tab is clickable");
        assert!(tabs.iter().all(|spot| spot.y0 == 1 && spot.y1 == 1));

        // Content line 0 is blank, 1 the greeting, 2 blank, 3 the section heading, so the first
        // place row is content line 4: screen row 3 (two header lines, 1-based) + 4.
        let first = app
            .hotspots
            .iter()
            .find(|spot| spot.hit == Hit::Home(0))
            .expect("the first place is clickable");
        assert_eq!(first.y0, 7, "content line 4 is screen row 7");
        assert_eq!(first.x0, 1, "the mouse counts from 1");
    }

    #[test]
    fn clicks_follow_the_content_when_the_page_scrolls() {
        let mut app = busy_app(100, 16);
        app.page = Page::Discover;
        // Six cards, four per row: the second card row starts on content line 13, which is below
        // the twelve-line body, so selecting it has to scroll.
        app.discover_cursor = 4;
        frame(&mut app);
        assert!(app.scroll > 0, "the body should have scrolled");
        let scrolled = app
            .hotspots
            .iter()
            .find(|spot| spot.hit == Hit::Discover(4))
            .expect("the fifth card is clickable")
            .y0;
        assert!(
            scrolled >= 3 && scrolled < 3 + 12,
            "row {} should be inside the body",
            scrolled
        );
        // Nothing outside the body is clickable.
        assert!(app
            .hotspots
            .iter()
            .all(|spot| spot.y0 >= 1 && spot.y1 <= 16));
    }

    #[test]
    fn the_welcome_card_fills_the_body_without_breaking_the_frame() {
        let mut app = busy_app(90, 24);
        app.welcome = true;
        let text = frame(&mut app);
        let lines = visible_lines(&text);
        assert_eq!(lines.len(), 24, "the frame is still exactly rows tall");
        assert!(text.contains("Enter to start"));
        assert!(text.contains("play it in the real Roblox client"));
        assert!(text.contains("╭"));
        for line in &lines {
            assert!(visible_width(line) <= 90);
        }
    }

    #[test]
    fn the_welcome_card_survives_a_small_terminal() {
        let mut app = busy_app(40, 12);
        app.welcome = true;
        let text = frame(&mut app);
        assert_eq!(visible_lines(&text).len(), 12);
        assert!(text.contains("RustBlox"));
    }

    #[test]
    fn the_search_box_replaces_the_title_bar() {
        let mut app = busy_app(100, 30);
        app.handle(crate::terminal::Key::Char('/'));
        app.handle(crate::terminal::Key::Char('s'));
        let text = frame(&mut app);
        assert!(text.contains("Search"));
        assert!(text.contains("Esc clear"));
    }

    #[test]
    fn the_body_scrolls_to_keep_the_cursor_visible() {
        let mut app = busy_app(100, 16);
        app.page = Page::Discover;
        // Six cards, four per row at this width, are two card rows of ten lines each — more than
        // the twelve-line body, so selecting the second row has to scroll.
        app.discover_cursor = 4;
        let text = frame(&mut app);
        assert!(app.scroll > 0, "the body should have scrolled, got {}", app.scroll);
        assert!(text.contains(" of "), "the footer should say where we are: {}", text);
    }

    #[test]
    fn an_idle_frame_reuses_the_viewport_instead_of_rendering_it_again() {
        let mut app = busy_app(90, 24);
        app.page = Page::Place;
        app.open_place = 0;
        frame(&mut app);
        let key = app.viewport_key.expect("the first frame renders");
        assert!(!app.viewport_lines.is_empty());
        assert!(!app.dirty, "drawing clears the dirty flag");

        // Same camera: the cached lines are still there, untouched.
        let lines = app.viewport_lines.clone();
        frame(&mut app);
        assert_eq!(app.viewport_key, Some(key));
        assert_eq!(app.viewport_lines, lines);

        // Turning the camera invalidates the cache.
        app.orbit.rotate(12.0, 0.0);
        frame(&mut app);
        assert_ne!(app.viewport_key, Some(key));
    }

    #[test]
    fn the_place_page_draws_a_viewport_and_a_caption() {
        let mut app = busy_app(90, 24);
        app.page = Page::Place;
        app.open_place = 0;
        let text = frame(&mut app);
        let lines = visible_lines(&text);
        assert_eq!(lines.len(), 24);
        assert!(text.contains('▀'), "the viewport should be drawn");
        assert!(text.contains("triangles"));
    }
}
