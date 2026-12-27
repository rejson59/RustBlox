//! End-to-end tests: run the real `rustblox-client` binary in `--still` mode.
//!
//! `--still` exists for exactly this: one frame, no raw mode, no terminal, no event loop and (with
//! `--offline`) no network, so CI and the integration tests can check that the application starts,
//! builds every page and lays a frame out to exactly the requested size.

use std::process::{Command, Output};

fn binary() -> Command {
    Command::new(env!("CARGO_BIN_EXE_rustblox-client"))
}

fn example_place() -> String {
    format!("{}/../../examples/showcase.rbxlx", env!("CARGO_MANIFEST_DIR"))
}

fn run(arguments: &[&str]) -> Output {
    binary()
        .args(arguments)
        .env("ROBLOSECURITY", "")
        .output()
        .expect("the client runs")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Drops 24-bit escape sequences so the frame can be measured in visible characters.
fn plain(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        if character == '\u{1b}' {
            for next in characters.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            output.push(character);
        }
    }
    output
}

fn widths(text: &str) -> Vec<usize> {
    plain(text)
        .trim_end_matches('\n')
        .split('\n')
        .map(|line| line.chars().count())
        .collect()
}

#[test]
fn a_still_frame_fits_the_requested_size() {
    let output = run(&["--still", "--offline", "--columns", "72", "--rows", "20"]);
    assert!(output.status.success());
    let text = stdout(&output);
    let plain_text = plain(&text);
    let lines: Vec<&str> = plain_text.trim_end_matches('\n').split('\n').collect();
    assert_eq!(lines.len(), 20, "one frame is exactly the terminal height");
    for width in widths(&text) {
        assert!(width <= 72, "a line is {} wide", width);
    }
    assert!(text.contains("RustBlox"), "{}", text);
    assert!(text.contains("Popular right now"), "{}", text);
    assert!(text.contains("Continue"), "{}", text);
}

#[test]
fn a_still_frame_of_a_place_reports_its_geometry() {
    let place = example_place();
    let output = run(&[
        "--still",
        "--offline",
        "--place",
        &place,
        "--columns",
        "80",
        "--rows",
        "24",
    ]);
    assert!(output.status.success());
    let text = stdout(&output);
    assert!(text.contains("showcase"), "{}", text);
    assert!(text.contains("parts"), "{}", text);
    assert!(text.contains("triangles"), "{}", text);
    // The viewport is drawn with half blocks, whatever the place looks like.
    assert!(text.contains('▀'), "{}", text);
    for width in widths(&text) {
        assert!(width <= 80, "a line is {} wide", width);
    }
}

#[test]
fn every_page_can_be_dumped() {
    for page in [
        "home",
        "discover",
        "avatar",
        "friends",
        "profile",
        "help",
        "settings",
        "shop",
        "game",
        "user",
    ] {
        let output = run(&[
            "--still",
            "--offline",
            "--page",
            page,
            "--columns",
            "64",
            "--rows",
            "18",
        ]);
        assert!(output.status.success(), "{} failed", page);
        let text = stdout(&output);
        assert!(text.contains("RustBlox"), "{} was empty", page);
        assert_eq!(
            plain(&text).trim_end_matches('\n').split('\n').count(),
            18,
            "{} did not fill the height",
            page
        );
    }
}

#[test]
fn the_detail_pages_take_an_id() {
    let output = run(&[
        "--still", "--offline", "--page", "game", "--universe", "1", "--columns", "80", "--rows",
        "20",
    ]);
    assert!(output.status.success());
    assert!(stdout(&output).contains("Public servers"));

    let output = run(&[
        "--still", "--offline", "--page", "user", "--user", "7", "--columns", "80", "--rows", "20",
    ]);
    assert!(output.status.success());
    assert!(stdout(&output).contains("User 7"));
}

#[test]
fn the_experience_page_shows_the_hand_off() {
    let output = run(&[
        "--still", "--offline", "--no-launch", "--page", "game", "--universe", "1", "--columns",
        "90", "--rows", "30",
    ]);
    assert!(output.status.success());
    let text = stdout(&output);
    assert!(text.contains("in the official client"), "{}", text);
    assert!(text.contains("roblox://"), "{}", text);
    assert!(text.contains("roblox app"), "{}", text);
}

#[test]
fn still_mode_never_shows_the_welcome_card_or_reads_the_settings() {
    let output = run(&["--still", "--offline", "--columns", "80", "--rows", "24"]);
    assert!(output.status.success());
    let text = stdout(&output);
    assert!(!text.contains("Enter to start"), "{}", text);
    assert!(text.contains("Popular right now"), "{}", text);
}

#[test]
fn unknown_flags_and_pages_are_rejected() {
    let output = run(&["--not-a-flag"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("unknown flag"), "stderr: {}", stderr);

    let output = run(&["--still", "--page", "nowhere"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("unknown page"), "stderr: {}", stderr);
}
