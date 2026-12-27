//! `rustblox-window` — the place, in a real window.
//!
//! ```text
//! cargo run -p rustblox-window --features window -- examples/showcase.rbxlx
//! cargo run -p rustblox-window --features window -- examples/showcase.rbxlx --size 1600x900
//! ```
//!
//! Controls: hold the left mouse button and move to look around, the wheel zooms, `W A S D` walks
//! (the camera keeps its height), `Q`/`E` lowers and raises it, `R` goes back to the framing the
//! place opened with, `T` toggles the checkerboard texture, `L` the shading, `Esc` closes.
//!
//! This is the same renderer as the terminal viewport — the same triangles, the same z-buffer,
//! the same colours — drawn into a pixel buffer instead of `▀` cells. It is not a copy of the
//! Roblox client's window: no meshes, terrain, physics or game session, and it will never look
//! pixel-identical to a program whose renderer is not public.

use std::time::{Duration, Instant};

use minifb::{Key, KeyRepeat, MouseButton, MouseMode, Scale, Window, WindowOptions};
use rustblox_core::Result;
use rustblox_window::hud::{compose, Overlay};
use rustblox_window::{fast_frame, frame, load_scene, Flight};

/// What the command line asked for.
struct Options {
    place: String,
    width: usize,
    height: usize,
    frames: Option<usize>,
}

fn usage() -> &'static str {
    "\
rustblox-window — a place in a real window

Usage: rustblox-window <file.rbxlx|file.rbxl> [flags]

Flags
  --place <file>    the place to open (same as the first argument)
  --size <WxH>      the window size in pixels (default: 1280x720)
  --frames <n>      draw n frames and exit (used by the smoke test)
  --help            this text
"
}

fn main() {
    if let Err(error) = run() {
        eprintln!("error: {}", error);
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let options = match parse(&arguments) {
        Ok(Some(options)) => options,
        Ok(None) => {
            print!("{}", usage());
            return Ok(());
        }
        Err(message) => return Err(rustblox_core::Error::new(message)),
    };

    let scene = load_scene(&options.place)?;
    let mut flight = Flight::framing(&scene.bounds);

    let mut window = Window::new(
        &format!("RustBlox — {}", options.place),
        options.width,
        options.height,
        WindowOptions { resize: true, scale: Scale::X1, ..WindowOptions::default() },
    )
    .map_err(|error| rustblox_core::Error::new(format!("opening a window: {}", error)))?;

    // 60 frames a second is plenty for a software renderer, and it leaves the core idle. The
    // method is deprecated in favour of `set_fps_target`, which only newer releases have.
    #[allow(deprecated)]
    window.limit_update_rate(Some(Duration::from_micros(16_667)));

    // The name the HUD shows: the file without its folder, so it reads like a place title.
    let place_name = options
        .place
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(&options.place)
        .trim_end_matches(".rbxlx")
        .trim_end_matches(".rbxl")
        .to_string();
    // The detail line: how big the place is and what time of day it is set to, like a game's own
    // corner of the screen.
    let mut detail = format!(
        "{} parts · {} triangles · {}",
        scene.part_count,
        scene.triangle_count(),
        scene.lighting.clock_label()
    );
    if scene.light_count() > 0 {
        detail.push_str(&format!(" · {} lights", scene.light_count()));
    }
    let hint = "WASD move · drag look · wheel zoom · T texture · L shading · R reframe · esc quit";

    let mut rendered = frame(&scene, &flight, options.width as u32, options.height as u32);
    let mut buffer = rendered.clone();
    let mut dirty = true;
    // Whether the camera is being moved right now: while it is, frames are drawn small and blown
    // up, so a drag stays responsive instead of turning into a slide show.
    let mut moving = false;
    let mut drawn = 0_usize;
    let mut fps = 0.0_f32;
    let mut fps_frames = 0_usize;
    let mut fps_mark = Instant::now();
    let mut dragging = false;
    let mut mouse = (0.0_f32, 0.0_f32);

    while window.is_open() && !window.is_key_down(Key::Escape) {
        let (width, height) = window.get_size();
        if width == 0 || height == 0 {
            continue;
        }

        // Look: dragging with the left button turns the camera.
        if let Some((x, y)) = window.get_mouse_pos(MouseMode::Discard) {
            if window.get_mouse_down(MouseButton::Left) {
                if dragging && (x != mouse.0 || y != mouse.1) {
                    flight.turn(x - mouse.0, y - mouse.1);
                    dirty = true;
                    moving = true;
                }
                dragging = true;
                mouse = (x, y);
            } else {
                dragging = false;
            }
        }

        // Walk: 0.25 studs per frame is about fifteen studs a second at 60 fps.
        let step = 0.25;
        let mut walked = [0.0_f32; 3];
        if window.is_key_down(Key::W) {
            walked[0] += step;
        }
        if window.is_key_down(Key::S) {
            walked[0] -= step;
        }
        if window.is_key_down(Key::A) {
            walked[1] -= step;
        }
        if window.is_key_down(Key::D) {
            walked[1] += step;
        }
        if window.is_key_down(Key::Q) {
            walked[2] -= step;
        }
        if window.is_key_down(Key::E) {
            walked[2] += step;
        }
        if walked != [0.0; 3] {
            flight.walk(walked[0], walked[1], walked[2]);
            dirty = true;
            moving = true;
        }

        // One-shot keys: reset, and the two viewport toggles the terminal client also has.
        for key in window.get_keys_pressed(KeyRepeat::No) {
            match key {
                Key::R => {
                    flight.reset(&scene.bounds);
                    dirty = true;
                }
                Key::T => {
                    flight.textured = !flight.textured;
                    dirty = true;
                }
                Key::L => {
                    flight.shading = !flight.shading;
                    dirty = true;
                }
                _ => {}
            }
        }

        // Zoom with the wheel: one notch is a factor of 1.1 either way.
        if let Some((_, up)) = window.get_scroll_wheel() {
            if up.abs() > 0.01 {
                flight.zoom(if up > 0.0 { 0.9 } else { 1.1 });
                dirty = true;
                moving = true;
            }
        }

        // The frame rate, measured over a run of frames so the number does not flicker.
        fps_frames += 1;
        if fps_frames >= 15 {
            let seconds = fps_mark.elapsed().as_secs_f32();
            if seconds > 0.0 {
                fps = fps_frames as f32 / seconds;
            }
            fps_frames = 0;
            fps_mark = Instant::now();
        }

        // The movement is over: draw one crisp frame to replace the blown-up one.
        if moving && !dirty {
            moving = false;
            dirty = true;
        }

        // Only re-render when something actually changed: a still camera costs nothing. The HUD is
        // composed on top of a copy, because the frame counter changes even when the view does not.
        let mut redrew = false;
        if dirty || rendered.len() != width * height {
            // Small and quick while the camera is moving, full quality the moment it stops.
            rendered = if moving {
                fast_frame(&scene, &flight, width as u32, height as u32)
            } else {
                frame(&scene, &flight, width as u32, height as u32)
            };
            dirty = false;
            redrew = true;
            fps_mark = Instant::now();
            fps_frames = 0;
        }
        if redrew || drawn % 3 == 0 || buffer.len() != width * height {
            buffer = compose(
                &rendered,
                width,
                height,
                &Overlay { place: &place_name, detail: &detail, fps, hint },
            );
        }

        window
            .update_with_buffer(&buffer, width, height)
            .map_err(|error| rustblox_core::Error::new(format!("drawing a frame: {}", error)))?;
        drawn += 1;

        if drawn % 30 == 0 {
            window.set_title(&format!(
                "RustBlox — {} · {:.0} studs out",
                place_name, flight.distance
            ));
        }

        if let Some(limit) = options.frames {
            if drawn >= limit {
                break;
            }
        }
    }

    println!(
        "closed after {} frames: {} parts, {} triangles, looking at ({:.1}, {:.1}, {:.1}) from {:.0} studs",
        drawn,
        scene.part_count,
        scene.triangle_count(),
        flight.target.x,
        flight.target.y,
        flight.target.z,
        flight.distance
    );
    Ok(())
}

fn parse(arguments: &[String]) -> std::result::Result<Option<Options>, String> {
    let mut options = Options { place: String::new(), width: 1280, height: 720, frames: None };
    let mut index = 0;
    while index < arguments.len() {
        let argument = arguments[index].clone();
        let mut next = |name: &str| -> std::result::Result<String, String> {
            index += 1;
            arguments
                .get(index)
                .cloned()
                .ok_or_else(|| format!("{} needs a value", name))
        };
        match argument.as_str() {
            "--help" | "-h" => return Ok(None),
            "--place" => options.place = next("--place")?,
            "--size" => {
                let size = next("--size")?;
                let (width, height) = size
                    .split_once(['x', 'X'])
                    .ok_or_else(|| format!("--size wants WxH, got {:?}", size))?;
                options.width = width
                    .trim()
                    .parse()
                    .map_err(|_| format!("bad --size width in {:?}", size))?;
                options.height = height
                    .trim()
                    .parse()
                    .map_err(|_| format!("bad --size height in {:?}", size))?;
            }
            "--frames" => {
                let count = next("--frames")?;
                options.frames =
                    Some(count.parse().map_err(|_| format!("bad --frames {:?}", count))?);
            }
            other if other.starts_with("--") => {
                return Err(format!("unknown flag {:?} — try --help", other))
            }
            path if options.place.is_empty() => options.place = path.to_string(),
            other => return Err(format!("unexpected argument {:?}", other)),
        }
        index += 1;
    }
    if options.place.is_empty() {
        return Err("no place file: pass one, e.g. examples/showcase.rbxlx".to_string());
    }
    if options.width < 16 || options.height < 16 {
        return Err("the window has to be at least 16x16 pixels".to_string());
    }
    Ok(Some(options))
}
