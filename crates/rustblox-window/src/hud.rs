//! A five-by-seven bitmap font, and the bars the window draws over the frame.
//!
//! There is no font file and no text-rendering crate: every glyph is seven rows of five bits, so
//! a HUD costs a few hundred bytes and works the same on every platform. Only `A`–`Z`, the
//! digits and a handful of symbols exist — enough for a place name, a frame rate and a line of
//! controls.

/// The seven rows of one glyph, five bits each, most significant bit leftmost.
type Glyph = [u8; 7];

/// What to draw for anything the font does not have.
const BLANK: Glyph = [0, 0, 0, 0, 0, 0, 0];

/// The glyph for an upper-case ASCII character.
pub fn glyph(character: char) -> Glyph {
    match character.to_ascii_uppercase() {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b11111],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10011, 0b01111],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10011, 0b10101, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111],
        '3' => [0b11111, 0b00010, 0b00100, 0b00010, 0b00001, 0b10001, 0b01110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        '.' => [0, 0, 0, 0, 0, 0b01100, 0b01100],
        ',' => [0, 0, 0, 0, 0b01100, 0b01100, 0b00100],
        ':' => [0, 0b01100, 0b01100, 0, 0b01100, 0b01100, 0],
        '-' => [0, 0, 0, 0b11111, 0, 0, 0],
        '+' => [0, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        '(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        ')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        '[' => [0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110],
        ']' => [0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110],
        '%' => [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011],
        '*' => [0, 0b10101, 0b01110, 0b11111, 0b01110, 0b10101, 0],
        _ => BLANK,
    }
}

/// How wide one character is, at `scale` pixels per font pixel.
pub fn advance(scale: usize) -> usize {
    6 * scale.max(1)
}

/// How tall a line of text is.
pub fn line_height(scale: usize) -> usize {
    7 * scale.max(1)
}

/// Draws `text` into a `width`×`height` pixel buffer of `0x00RRGGBB` values.
///
/// Anything that would land outside the buffer is clipped, so a HUD can be drawn last without
/// checking the size of its own strings.
pub fn draw_text(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    text: &str,
    x: usize,
    y: usize,
    scale: usize,
    colour: u32,
) {
    let scale = scale.max(1);
    let mut pen = x;
    for character in text.chars() {
        let glyph = glyph(character);
        for (row, bits) in glyph.iter().enumerate() {
            for column in 0..5 {
                if bits & (0b10000 >> column) == 0 {
                    continue;
                }
                for dy in 0..scale {
                    for dx in 0..scale {
                        let px = pen + column * scale + dx;
                        let py = y + row * scale + dy;
                        if px < width && py < height {
                            pixels[py * width + px] = colour;
                        }
                    }
                }
            }
        }
        pen += advance(scale);
    }
}

/// Darkens a rectangle by `amount` (`0.0` keeps it, `1.0` makes it black), for a readable HUD bar.
pub fn dim_rect(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    amount: f32,
) {
    let keep = 1.0 - amount.clamp(0.0, 1.0);
    for py in y..(y + h).min(height) {
        for px in x..(x + w).min(width) {
            let index = py * width + px;
            let pixel = pixels[index];
            let r = ((pixel >> 16) & 0xFF) as f32 * keep;
            let g = ((pixel >> 8) & 0xFF) as f32 * keep;
            let b = (pixel & 0xFF) as f32 * keep;
            pixels[index] = ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
        }
    }
}

/// Draws a small cross in the middle of the frame.
pub fn crosshair(pixels: &mut [u32], width: usize, height: usize, size: usize, colour: u32) {
    let (cx, cy) = (width / 2, height / 2);
    if cx < width && cy < height {
        pixels[cy * width + cx] = colour;
    }
    // The arms start at one: the middle is already drawn, and drawing it again changes nothing.
    for offset in 1..size {
        let (left, right) = (cx.saturating_sub(offset), cx.saturating_add(offset));
        let (up, down) = (cy.saturating_sub(offset), cy.saturating_add(offset));
        for (x, y) in [(right, cy), (left, cy), (cx, down), (cx, up)] {
            if x < width && y < height {
                pixels[y * width + x] = colour;
            }
        }
    }
}

/// Everything the window prints over a rendered frame.
pub struct Overlay<'a> {
    /// The place, shown large in the top-left corner.
    pub place: &'a str,
    /// What is on screen, shown under the place name.
    pub detail: &'a str,
    /// The measured frame rate.
    pub fps: f32,
    /// The control hints, shown along the bottom.
    pub hint: &'a str,
}

/// The colours of the HUD: white text, a lighter grey for the detail line, a green frame counter.
const TEXT: u32 = 0x00F2_F2F2;
const MUTED: u32 = 0x00B9_B9B9;
const GOOD: u32 = 0x007C_D97C;

/// How many characters of `text` fit into `room` pixels at `scale`.
fn fitting(text: &str, room: usize, scale: usize) -> String {
    let room = room.max(advance(scale));
    let count = room / advance(scale);
    if text.chars().count() <= count {
        return text.to_string();
    }
    text.chars().take(count.saturating_sub(2)).chain("..".chars()).collect()
}

/// Renders a frame with the HUD drawn on top — a copy, so the frame can be kept for the next draw.
///
/// The bars are dimmed first so the text stays readable over a bright sky or a white wall, exactly
/// as a game overlay does. Everything is clipped, so this is safe for the smallest window.
pub fn compose(frame: &[u32], width: usize, height: usize, overlay: &Overlay) -> Vec<u32> {
    let mut pixels = frame.to_vec();
    if width == 0 || height == 0 || pixels.len() < width * height {
        return pixels;
    }

    let scale: usize = if width >= 900 { 3 } else if width >= 480 { 2 } else { 1 };
    let small = scale.saturating_sub(1).max(1);
    let pad = 4 * scale;
    let top = 2 * line_height(scale) + 3 * pad;

    // The top bar: place name, then what is in the scene, and the frame rate on the far right.
    dim_rect(&mut pixels, width, height, 0, 0, width, top, 0.45);
    draw_text(&mut pixels, width, height, &fitting(overlay.place, width.saturating_sub(2 * pad), scale), pad, pad, scale, TEXT);
    let detail_y = pad + line_height(scale) + pad;
    draw_text(
        &mut pixels,
        width,
        height,
        &fitting(overlay.detail, width.saturating_sub(2 * pad), small),
        pad,
        detail_y,
        small,
        MUTED,
    );
    let rate = format!("{} FPS", overlay.fps.round().max(0.0) as i64);
    let rate_width = rate.chars().count() * advance(small);
    draw_text(
        &mut pixels,
        width,
        height,
        &rate,
        width.saturating_sub(pad + rate_width),
        pad,
        small,
        if overlay.fps >= 55.0 { GOOD } else { MUTED },
    );

    // The bottom bar: the controls, one line, clipped by `fitting`.
    let bar = line_height(small) + 2 * pad;
    if height > top + bar {
        dim_rect(&mut pixels, width, height, 0, height - bar, width, bar, 0.45);
        draw_text(
            &mut pixels,
            width,
            height,
            &fitting(overlay.hint, width.saturating_sub(2 * pad), small),
            pad,
            height - bar + pad,
            small,
            MUTED,
        );
    }

    // The crosshair the player shows in the middle of the viewport.
    if width > 4 * pad && height > 4 * pad {
        crosshair(&mut pixels, width, height, (2 * scale).max(2), 0x00E6_E6E6);
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_and_digit_has_a_glyph() {
        for character in 'A'..='Z' {
            assert_ne!(glyph(character), BLANK, "{} has no glyph", character);
            assert_ne!(glyph(character.to_ascii_lowercase()), BLANK);
        }
        for character in '0'..='9' {
            assert_ne!(glyph(character), BLANK, "{} has no glyph", character);
        }
    }

    #[test]
    fn drawing_text_lands_inside_the_buffer() {
        let width = 64;
        let height = 32;
        let mut pixels = vec![0_u32; width * height];
        draw_text(&mut pixels, width, height, "RUSTBLOX 60 FPS", 4, 4, 2, 0x00FF_FFFF);
        assert!(pixels.iter().any(|pixel| *pixel != 0), "nothing was drawn");
        // Far off the edge must not panic.
        draw_text(&mut pixels, width, height, "OFF THE EDGE", 60, 30, 3, 0x00FF_FFFF);
        assert_eq!(pixels.len(), width * height);
    }

    #[test]
    fn a_dimmed_rectangle_gets_darker_and_nothing_else_changes() {
        let width = 8;
        let height = 4;
        let mut pixels = vec![0x00FF_FFFF_u32; width * height];
        dim_rect(&mut pixels, width, height, 0, 0, 4, 2, 0.5);
        assert_eq!(pixels[0], 0x007F_7F7F, "the corner was dimmed");
        assert_eq!(pixels[7], 0x00FF_FFFF, "the pixel outside was left alone");
    }

    #[test]
    fn the_overlay_leaves_the_frame_the_same_size_and_dims_the_bars() {
        let width = 320;
        let height = 200;
        let mut frame = vec![0x00FF_FFFF_u32; width * height];
        // A light cross so the crosshair is visible against white.
        frame[(height / 2) * width + width / 2] = 0x00FF_FFFF;
        let overlay = Overlay {
            place: "Baseplate",
            detail: "5 parts · 60 triangles",
            fps: 60.0,
            hint: "WASD move · drag look · esc quit",
        };
        let composed = compose(&frame, width, height, &overlay);
        assert_eq!(composed.len(), frame.len(), "the frame keeps its size");
        assert!(composed[0] < frame[0], "the top bar was dimmed");
        assert!(
            composed.iter().any(|pixel| *pixel == TEXT),
            "the place name was drawn"
        );
        assert_eq!(
            composed[(height / 2) * width + 1],
            frame[(height / 2) * width + 1],
            "the frame between the two bars is untouched"
        );
    }

    #[test]
    fn the_overlay_survives_a_tiny_window() {
        for (width, height) in [(16, 16), (40, 12), (200, 8), (1, 1)] {
            let frame = vec![0x0012_3456_u32; width * height];
            let overlay = Overlay { place: "A Very Long Place Name", detail: "x", fps: 12.0, hint: "y" };
            let composed = compose(&frame, width, height, &overlay);
            assert_eq!(composed.len(), width * height, "{}x{}", width, height);
        }
    }

    #[test]
    fn a_long_place_name_is_shortened_with_a_dot_dot() {
        assert_eq!(fitting("SHORT", 100, 1), "SHORT");
        let cut = fitting("A PLACE NAME THAT WILL NOT FIT", 60, 1);
        assert!(cut.ends_with(".."), "{:?}", cut);
        assert!(cut.chars().count() <= 10);
    }

    #[test]
    fn the_crosshair_is_a_plus_not_a_blob() {
        let width = 9;
        let height = 9;
        let mut pixels = vec![0_u32; width * height];
        crosshair(&mut pixels, width, height, 2, 0x00FF_0000);
        let lit = pixels.iter().filter(|pixel| **pixel != 0).count();
        assert_eq!(lit, 5, "the middle and four arms, sharing it");
    }
}
