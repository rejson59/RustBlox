//! Colours, text measurement and the drawing primitives every page shares.
//!
//! Everything the client draws is a `String` of escape sequences laid out to an exact number of
//! *visible* characters, so the whole UI is testable without a terminal: [`visible_width`] counts
//! what a human sees, [`fit`] pads or clips to a width, and the widgets in [`crate::widgets`]
//! build cards out of those two primitives.

/// An RGB colour.
pub type Color = (u8, u8, u8);

/// The accent colour of the client (Roblox red).
pub const ACCENT: Color = (226, 61, 61);
/// A softer accent, for hover-style highlights.
pub const ACCENT_SOFT: Color = (247, 122, 122);
/// Normal text.
pub const TEXT: Color = (228, 231, 236);
/// Secondary text.
pub const DIM: Color = (132, 140, 152);
/// Borders and hints that should stay quiet.
pub const FAINT: Color = (82, 90, 102);
/// The background of a selected card or row.
pub const SURFACE: Color = (30, 33, 39);
/// Something that worked out.
pub const OK: Color = (112, 202, 132);
/// Something that needs attention but is not an error.
pub const WARN: Color = (232, 184, 96);

/// Applies a foreground colour.
pub fn paint(text: &str, color: Color) -> String {
    let (r, g, b) = color;
    format!("\x1b[38;2;{};{};{}m{}\x1b[0m", r, g, b, text)
}

/// Applies a background colour (and restores it afterwards).
pub fn on_background(text: &str, color: Color) -> String {
    let (r, g, b) = color;
    format!("\x1b[48;2;{};{};{}m{}\x1b[0m", r, g, b, text)
}

/// Inverse video: `text` on a solid background, used for the active tab.
pub fn chip(text: &str, background: Color, foreground: Color) -> String {
    let (br, bg, bb) = background;
    let (fr, fg, fb) = foreground;
    format!(
        "\x1b[48;2;{};{};{}m\x1b[38;2;{};{};{}m{}\x1b[0m",
        br, bg, bb, fr, fg, fb, text
    )
}

/// Bold text.
pub fn bold(text: &str) -> String {
    format!("\x1b[1m{}\x1b[0m", text)
}

/// Counts the characters a human sees, skipping ANSI escape sequences.
pub fn visible_width(text: &str) -> usize {
    let mut count = 0;
    let mut in_escape = false;
    for character in text.chars() {
        if character == '\x1b' {
            in_escape = true;
            continue;
        }
        if in_escape {
            if character == 'm' {
                in_escape = false;
            }
            continue;
        }
        count += 1;
    }
    count
}

/// Pads or clips a line to exactly `width` visible characters.
///
/// Clipping keeps the escape sequences it passed and terminates with a reset, so a painted
/// string that is cut in half cannot leak its colour into the rest of the line.
pub fn fit(text: &str, width: usize) -> String {
    let visible = visible_width(text);
    if visible > width {
        let mut clipped = String::with_capacity(width + 8);
        let mut count = 0;
        let mut in_escape = false;
        for character in text.chars() {
            if character == '\x1b' {
                in_escape = true;
            }
            if in_escape {
                clipped.push(character);
                if character == 'm' {
                    in_escape = false;
                }
                continue;
            }
            if count == width {
                break;
            }
            clipped.push(character);
            count += 1;
        }
        clipped.push_str("\x1b[0m");
        return clipped;
    }
    format!("{}{}", text, " ".repeat(width - visible))
}

/// Pads or clips a line and centres it.
pub fn centre(text: &str, width: usize) -> String {
    let visible = visible_width(text);
    if visible >= width {
        return fit(text, width);
    }
    let left = (width - visible) / 2;
    format!("{}{}", " ".repeat(left), fit(text, width - left))
}

/// Cuts plain text to `limit` characters with an ellipsis.
pub fn truncate(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    if limit == 0 {
        return String::new();
    }
    let mut clipped: String = text.chars().take(limit.saturating_sub(1)).collect();
    clipped.push('…');
    clipped
}

/// Greedy word wrap for plain text (descriptions, help text).
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if current.is_empty() {
            current.push_str(word);
        } else if current.chars().count() + 1 + word.chars().count() <= width {
            current.push(' ');
            current.push_str(word);
        } else {
            lines.push(std::mem::take(&mut current));
            current.push_str(word);
        }
        // A single word longer than the line has to be cut somewhere.
        while current.chars().count() > width {
            let head: String = current.chars().take(width).collect();
            lines.push(head);
            current = current.chars().skip(width).collect();
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// A filled/empty bar, e.g. for "how full is this server".
pub fn progress(value: f32, width: usize) -> String {
    let value = value.clamp(0.0, 1.0);
    let filled = (value * width as f32).round() as usize;
    let filled = filled.min(width);
    format!("{}{}", "▰".repeat(filled), "▱".repeat(width - filled))
}

/// A horizontal rule in a given colour.
pub fn rule(width: usize, color: Color) -> String {
    paint(&"─".repeat(width.max(1)), color)
}

/// Abbreviates a count the way the website does: `950`, `12.3K`, `4.1M`, `2.3B`.
///
/// The value is truncated rather than rounded, so two adjacent values can never render as the
/// same string and `999_999` reads `999K` instead of a misleading `1000K`.
pub fn count(value: i64) -> String {
    let value = value.max(0);
    if value < 1_000 {
        return value.to_string();
    }
    let units = [(1_000_000_000.0, "B"), (1_000_000.0, "M"), (1_000.0, "K")];
    for (scale, suffix) in units {
        if value as f64 >= scale {
            let scaled = (value as f64 / scale * 10.0).floor() / 10.0;
            return if scaled >= 100.0 {
                format!("{}{}", scaled.floor() as i64, suffix)
            } else {
                format!("{:.1}{}", scaled, suffix)
            };
        }
    }
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chips_paint_both_colours() {
        let chip = chip(" Home ", ACCENT, TEXT);
        assert!(chip.contains("\x1b[48;2;226;61;61m"));
        assert!(chip.contains("\x1b[38;2;228;231;236m"));
        assert_eq!(visible_width(&chip), 6);
    }

    #[test]
    fn fitting_pads_and_clips_to_exactly_the_width() {
        assert_eq!(fit("abc", 5), "abc  ");
        assert_eq!(visible_width(&fit("abcdef", 4)), 4);
        assert_eq!(visible_width(&fit(&paint("abcdef", ACCENT), 3)), 3);
    }

    #[test]
    fn clipping_a_painted_string_keeps_the_colour_and_resets_it() {
        let clipped = fit(&paint("hello world", ACCENT), 5);
        assert!(clipped.starts_with("\x1b[38;2;226;61;61m"));
        assert!(clipped.ends_with("\x1b[0m"));
        assert_eq!(visible_width(&clipped), 5);
    }

    #[test]
    fn centring_balances_the_padding() {
        let line = centre("ab", 6);
        assert_eq!(visible_width(&line), 6);
        assert_eq!(line, "  ab  ");
    }

    #[test]
    fn truncation_adds_an_ellipsis() {
        assert_eq!(truncate("abcdef", 4), "abc…");
        assert_eq!(truncate("abc", 4), "abc");
        assert_eq!(truncate("abc", 0), "");
    }

    #[test]
    fn wrapping_splits_on_words_and_cuts_long_ones() {
        let lines = wrap("the quick brown fox", 10);
        assert_eq!(lines, vec!["the quick", "brown fox"]);
        let lines = wrap("abcdefghijkl", 5);
        assert_eq!(lines, vec!["abcde", "fghij", "kl"]);
        assert_eq!(wrap("", 10), vec![""]);
    }

    #[test]
    fn counts_are_abbreviated_like_the_website() {
        assert_eq!(count(999), "999");
        assert_eq!(count(1_000), "1.0K");
        assert_eq!(count(12_345), "12.3K");
        assert_eq!(count(999_999), "999K");
        assert_eq!(count(1_500_000), "1.5M");
        assert_eq!(count(2_300_000_000), "2.3B");
        assert_eq!(count(-5), "0");
    }

    #[test]
    fn progress_bars_fill_proportionally() {
        assert_eq!(progress(0.0, 4), "▱▱▱▱");
        assert_eq!(progress(0.5, 4), "▰▰▱▱");
        assert_eq!(progress(1.0, 4), "▰▰▰▰");
        assert_eq!(progress(2.0, 3), "▰▰▰");
    }
}
