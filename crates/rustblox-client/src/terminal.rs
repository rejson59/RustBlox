//! The terminal: raw mode, size, escape sequences and key decoding.
//!
//! The client is a real interactive application — it takes over the alternate screen, reads
//! keys without waiting for Enter and paints the viewport in 24-bit colour — and all of that is
//! done with escape sequences plus `stty`, so the crate stays dependency-free and builds
//! anywhere `std` does. On a terminal without `stty` the client still runs, it just needs Enter
//! after every key and leaves the cursor visible.

use rustblox_core::{Error, Result};
use std::io::{self, Read, Write};
use std::process::{Command, Stdio};

/// Entering the alternate screen restores the user's scrollback on exit; mouse reporting is SGR
/// style (`1006`), which is what lets clicks and wheel turns be decoded from ordinary input.
const ENTER_SCREEN: &str = "\x1b[?1049h\x1b[?25l\x1b[?1000h\x1b[?1006h";
/// Leaving it, putting the cursor back and switching mouse reporting off again.
const LEAVE_SCREEN: &str = "\x1b[?1006l\x1b[?1000l\x1b[?25h\x1b[?1049l";

/// A terminal in raw mode; dropping it restores everything.
pub struct Terminal {
    raw: bool,
}

impl Terminal {
    /// Switches to the alternate screen and, when `stty` works, to raw mode.
    pub fn attach() -> Result<Terminal> {
        let raw = Command::new("stty")
            .args(["raw", "-echo"])
            .stdin(Stdio::inherit())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        print!("{}", ENTER_SCREEN);
        io::stdout().flush()?;
        Ok(Terminal { raw })
    }

    /// Makes a read give up after about a tenth of a second, so the event loop can redraw.
    ///
    /// Raw mode already turns off line buffering; this only adds the idle timeout. Without it a
    /// read blocks until a key arrives and the client would not repaint when a background fetch
    /// finished.
    pub fn set_read_timeout(&self) {
        if !self.raw {
            return;
        }
        let _ = Command::new("stty")
            .args(["min", "0", "time", "1"])
            .stdin(Stdio::inherit())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    /// Whether raw mode is in effect.
    pub fn is_raw(&self) -> bool {
        self.raw
    }

    /// Restores the terminal; safe to call more than once.
    pub fn restore(&mut self) {
        if self.raw {
            let _ = Command::new("stty")
                .arg("sane")
                .stdin(Stdio::inherit())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            self.raw = false;
        }
        print!("{}", LEAVE_SCREEN);
        let _ = io::stdout().flush();
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.restore();
    }
}

/// The size of the terminal as `(columns, rows)`.
///
/// `stty size` is asked first because it follows window resizes; the environment and finally a
/// 100x32 default cover the cases where there is no terminal attached.
pub fn size() -> (u32, u32) {
    if let Ok(output) = Command::new("stty")
        .arg("size")
        .stdin(Stdio::inherit())
        .stderr(Stdio::null())
        .output()
    {
        let text = String::from_utf8_lossy(&output.stdout);
        let mut parts = text.split_whitespace();
        if let (Some(rows), Some(columns)) = (parts.next(), parts.next()) {
            if let (Ok(rows), Ok(columns)) = (rows.parse::<u32>(), columns.parse::<u32>()) {
                if columns > 0 && rows > 0 {
                    return (columns, rows);
                }
            }
        }
    }
    let columns = std::env::var("COLUMNS").ok().and_then(|text| text.parse().ok()).unwrap_or(100);
    let rows = std::env::var("LINES").ok().and_then(|text| text.parse().ok()).unwrap_or(32);
    (columns, rows)
}

/// Which mouse button was used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    /// Left button.
    Left,
    /// Middle button.
    Middle,
    /// Right button.
    Right,
}

/// What a mouse event was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseKind {
    /// A button went down.
    Press(MouseButton),
    /// A button came back up.
    Release,
    /// The wheel turned away from the user.
    WheelUp,
    /// The wheel turned towards the user.
    WheelDown,
    /// Movement or something the client does not use.
    Other,
}

/// One mouse event, in 1-based terminal cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mouse {
    /// Column, 1-based.
    pub x: u16,
    /// Row, 1-based.
    pub y: u16,
    /// What happened.
    pub kind: MouseKind,
}

/// One key press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// A printable character.
    Char(char),
    /// Arrow up.
    Up,
    /// Arrow down.
    Down,
    /// Arrow left.
    Left,
    /// Arrow right.
    Right,
    /// Enter / return.
    Enter,
    /// A bare escape.
    Escape,
    /// Space.
    Space,
    /// Tab.
    Tab,
    /// Backspace / delete.
    Backspace,
    /// A mouse event (only while mouse reporting is on, which the client turns on).
    Mouse(Mouse),
    /// Something the client does not use.
    Unknown,
}

/// Decodes one SGR mouse report (`ESC [ < button ; x ; y M|m`).
pub fn decode_mouse(button: u32, x: u16, y: u16, pressed: bool) -> Key {
    // The low two bits pick the button, bit 6 (value 64) marks a wheel turn, and the bits in
    // between carry modifiers and the motion flag, which the client does not need.
    let low = button & 0b11;
    let kind = if button & 0b0100_0000 != 0 {
        if low == 0 {
            MouseKind::WheelUp
        } else {
            MouseKind::WheelDown
        }
    } else if pressed {
        match low {
            0 => MouseKind::Press(MouseButton::Left),
            1 => MouseKind::Press(MouseButton::Middle),
            2 => MouseKind::Press(MouseButton::Right),
            _ => MouseKind::Other,
        }
    } else {
        MouseKind::Release
    };
    Key::Mouse(Mouse { x, y, kind })
}

/// Decodes the bytes a terminal sends into key presses.
///
/// A terminal sends arrow keys as `ESC [ A`..`ESC [ D`, and the whole sequence usually arrives
/// in one read, which is why this works on a byte slice rather than on a stream.
pub fn parse_keys(bytes: &[u8]) -> Vec<Key> {
    let mut keys = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        match byte {
            0x1b => {
                match bytes.get(index + 1) {
                    // SGR mouse reporting: ESC [ < button ; x ; y M (press) or m (release).
                    Some(b'[') if matches!(bytes.get(index + 2), Some(b'<')) => {
                        let mut cursor = index + 3;
                        let mut numbers = [0_u32; 3];
                        let mut field = 0;
                        let mut final_byte = None;
                        while let Some(byte) = bytes.get(cursor) {
                            match byte {
                                b'0'..=b'9' => {
                                    numbers[field] = numbers[field] * 10 + u32::from(byte - b'0');
                                    cursor += 1;
                                }
                                b';' if field < 2 => {
                                    field += 1;
                                    cursor += 1;
                                }
                                b'M' | b'm' => {
                                    final_byte = Some(*byte);
                                    cursor += 1;
                                    break;
                                }
                                _ => break,
                            }
                        }
                        keys.push(match final_byte {
                            Some(fin) if field == 2 => decode_mouse(
                                numbers[0],
                                numbers[1].min(u16::MAX as u32) as u16,
                                numbers[2].min(u16::MAX as u32) as u16,
                                fin == b'M',
                            ),
                            _ => Key::Unknown,
                        });
                        index = cursor;
                    }
                    Some(b'[') | Some(b'O') => {
                        let mut cursor = index + 2;
                        // Skip numeric parameters such as the "3" in "ESC [ 3 ~".
                        while matches!(bytes.get(cursor), Some(b'0'..=b'9') | Some(b';')) {
                            cursor += 1;
                        }
                        let key = match bytes.get(cursor) {
                            Some(b'A') => Key::Up,
                            Some(b'B') => Key::Down,
                            Some(b'C') => Key::Right,
                            Some(b'D') => Key::Left,
                            Some(b'H') => Key::Up,
                            Some(b'F') => Key::Down,
                            _ => Key::Unknown,
                        };
                        keys.push(key);
                        index = cursor + 1;
                    }
                    _ => {
                        keys.push(Key::Escape);
                        index += 1;
                    }
                }
            }
            b'\r' | b'\n' => {
                keys.push(Key::Enter);
                index += 1;
            }
            b'\t' => {
                keys.push(Key::Tab);
                index += 1;
            }
            0x7f | 0x08 => {
                keys.push(Key::Backspace);
                index += 1;
            }
            b' ' => {
                keys.push(Key::Space);
                index += 1;
            }
            0x20..=0x7e => {
                keys.push(Key::Char(byte as char));
                index += 1;
            }
            _ => {
                // A UTF-8 sequence: decode as much as is there and take the first character.
                match std::str::from_utf8(&bytes[index..]) {
                    Ok(text) => match text.chars().next() {
                        Some(character) => {
                            keys.push(Key::Char(character));
                            index += character.len_utf8();
                        }
                        None => index += 1,
                    },
                    Err(error) => {
                        let valid = error.valid_up_to().max(1);
                        keys.push(Key::Unknown);
                        index += valid;
                    }
                }
            }
        }
    }
    keys
}

/// Reads the keys that are waiting, returning an empty list when the timeout expires.
///
/// Only meaningful after [`Terminal::set_read_timeout`]; it is what lets the loop keep drawing
/// while the user is idle.
pub fn read_keys_poll() -> Result<Vec<Key>> {
    let mut buffer = [0_u8; 64];
    match io::stdin().read(&mut buffer) {
        Ok(0) => Ok(Vec::new()),
        Ok(count) => Ok(parse_keys(&buffer[..count])),
        Err(error)
            if error.kind() == io::ErrorKind::WouldBlock
                || error.kind() == io::ErrorKind::Interrupted =>
        {
            Ok(Vec::new())
        }
        Err(error) => Err(Error::new(format!("reading the keyboard: {}", error))),
    }
}

/// Blocks until at least one key arrives.
pub fn read_keys() -> Result<Vec<Key>> {
    let mut buffer = [0_u8; 64];
    let count = io::stdin().read(&mut buffer)?;
    if count == 0 {
        return Err(Error::new("the terminal closed"));
    }
    Ok(parse_keys(&buffer[..count]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_letters_and_navigation() {
        assert_eq!(parse_keys(b"wasd"), vec![
            Key::Char('w'),
            Key::Char('a'),
            Key::Char('s'),
            Key::Char('d')
        ]);
        assert_eq!(
            parse_keys(b"\x1b[A\x1b[B\x1b[C\x1b[D"),
            vec![Key::Up, Key::Down, Key::Right, Key::Left]
        );
    }

    #[test]
    fn separates_escape_from_escape_sequences() {
        assert_eq!(parse_keys(b"\x1b"), vec![Key::Escape]);
        assert_eq!(parse_keys(b"\x1bq"), vec![Key::Escape, Key::Char('q')]);
    }

    #[test]
    fn decodes_control_keys() {
        assert_eq!(
            parse_keys(b"\r\t\x7f "),
            vec![Key::Enter, Key::Tab, Key::Backspace, Key::Space]
        );
    }

    #[test]
    fn decodes_sgr_mouse_clicks_and_wheel_turns() {
        assert_eq!(
            parse_keys(b"\x1b[<0;12;5M"),
            vec![Key::Mouse(Mouse { x: 12, y: 5, kind: MouseKind::Press(MouseButton::Left) })]
        );
        assert_eq!(
            parse_keys(b"\x1b[<0;12;5m"),
            vec![Key::Mouse(Mouse { x: 12, y: 5, kind: MouseKind::Release })]
        );
        assert_eq!(
            parse_keys(b"\x1b[<64;1;2M"),
            vec![Key::Mouse(Mouse { x: 1, y: 2, kind: MouseKind::WheelUp })]
        );
        assert_eq!(
            parse_keys(b"\x1b[<65;1;2M"),
            vec![Key::Mouse(Mouse { x: 1, y: 2, kind: MouseKind::WheelDown })]
        );
        assert_eq!(
            parse_keys(b"\x1b[<2;7;9M"),
            vec![Key::Mouse(Mouse { x: 7, y: 9, kind: MouseKind::Press(MouseButton::Right) })]
        );
    }

    #[test]
    fn a_truncated_mouse_report_does_not_swallow_the_next_key() {
        let keys = parse_keys(b"\x1b[<0;12Mq");
        assert!(matches!(keys[0], Key::Unknown), "{:?}", keys);
        assert!(keys.contains(&Key::Char('q')), "{:?}", keys);
    }

    #[test]
    fn skips_numeric_escape_parameters() {
        // "ESC [ 3 ~" is the delete key, which RustBlox does not use.
        assert_eq!(parse_keys(b"\x1b[3~"), vec![Key::Unknown]);
    }

    #[test]
    fn decodes_utf8_characters() {
        let keys = parse_keys("ą".as_bytes());
        assert_eq!(keys, vec![Key::Char('ą')]);
    }
}
