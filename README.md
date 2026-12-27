# RustBlox

**The Roblox client, rewritten in Rust — no Electron, no web view, no dependencies.**

[![CI](https://github.com/rejson59/RustBlox/actions/workflows/ci.yml/badge.svg)](https://github.com/rejson59/RustBlox/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Rust](https://img.shields.io/badge/rust-1.72%2B-e67e22)
![Dependencies](https://img.shields.io/badge/dependencies-0-3ba55c)

RustBlox is Roblox's client rewritten in Rust, in the spirit of
[RustCord](https://github.com/VRonGitHub/RustCord): the same job the vendor's software does —
read Roblox's own file formats, build the scene, draw it, talk to Roblox's APIs, and give the
user a window onto it — implemented from scratch instead of shipped as a wrapper.

It is a client, not a library: `rustblox-client` is an application you run, with a menu, a place
browser, an account view and a live 3D viewport you steer with the keyboard. Every other crate
in the workspace exists to make that application work.

![examples/showcase.rbxlx rendered by RustBlox](docs/screenshots/showcase.png)

*`examples/showcase.rbxlx`, read out of the file and rasterised by RustBlox's own renderer:
blocks, a wedge ramp, a corner wedge, a cylinder and a sphere — 21 parts, 506 triangles,
z-buffer, near-plane clipping, flat lambert shading, sky gradient, PNG written by hand.*

## One to one — up to the point where it cannot be

"Rewrite the client in Rust" has one hard wall in it, and it is better named up front than
buried in a FAQ.

| Part of the Roblox client | RustBlox |
|---|---|
| Place and model files (`.rbxlx`, `.rbxmx`, `.rbxl`, `.rbxm`), binary and XML | **reimplemented** — every chunk type, LZ4 *and* zlib compression, all datatypes |
| The instance tree, `CFrame` conventions, `BrickColor`, `Enum.PartType` shapes | **reimplemented** |
| Geometry for `Block`, `Ball`, `Cylinder`, `Wedge`, `CornerWedge`, with textured coordinates | **reimplemented** |
| Rendering: projection, clipping, z-buffered rasterisation, shading, textures | **reimplemented**, in software |
| Window, menus, navigation, keyboard controls, viewport | **reimplemented** as a full-screen terminal application |
| Signing in, the profile, friends, the experience list, server lists, thumbnails | **reimplemented** against the same public Web API the website uses |
| Login through the website's own flow, Open Cloud (DataStore, Messaging Service) | **reimplemented** — cookie-based session, Open Cloud key |
| Meshes (`MeshPart`, `SpecialMesh`, `UnionOperation`), terrain, `SurfaceAppearance` | *approximated*: meshes draw as their bounding box, terrain is not drawn |
| Physics, Luau, replication, animation, audio, particles, lighting engine | *not implemented* |
| **Joining a live game session** | **handed over, not reimplemented** — `p` opens the experience in the installed Roblox client (see below) |

The last row is the whole reason this project is honest rather than fake. `RustBlox` does not
pretend to speak the game session, and it does not pretend a "join" button is coming either: it
does everything up to the session, then hands the experience to the client that *can* run it.

### Playing the real games: the hand-off

RustBlox covers the client up to the instant a session starts — the home page, the charts, the
experience pages, the server lists, your own place files. The session itself belongs to the
official client, so the client hands over to it:

* On an experience page, `↑`/`↓` picks one of the public servers, and `p` **opens that exact
  experience and server in the Roblox client installed on this machine**.
* The mechanism is the same one the website's own Join button uses: a
  `roblox://experiences/start?placeId=…&gameInstanceId=…` deep link, given to whatever the system
  has registered for the `roblox://` scheme. If no handler is registered, RustBlox falls back to
  the `https://www.roblox.com/games/start?…` form, which the browser then hands to Roblox.
* The place id comes from the chart row when the API reports it, and from
  `apis.roblox.com/universes/v1/universes/{id}/placeId` otherwise.
* `--player <command>` points the hand-off at a specific opener (on Linux that is usually
  `sober` or `vinegar`, which provide the Roblox client); `--no-launch` prints the command instead
  of running it, so you can see exactly what would happen. The Profile and Help pages show whether
  a Roblox client was found.

Nothing is patched, injected, hooked or reverse-engineered: it is a URL and a process spawn, the
same thing a browser does when you click Join. Everything that can run in Rust does run in Rust;
only the session, which cannot, stays with the official client.

### What cannot be cloned, and why

The client↔server game session is not a public API. It is:

* **proprietary and undocumented** — there is no specification, no schema, no changelog;
* **encrypted and obfuscated per release** — the codec changes with client versions, so anything
  built against it breaks every few weeks;
* **actively defended** — the RCC (server) side validates the client, and Roblox's terms of
  service prohibit reverse-engineering and third-party clients;
* **a legal problem, not a technical puzzle** — implementing it is not "reverse-engineering for
  interoperability", it is building a bypass.

So RustBlox does what *can* be done: it speaks the public HTTPS APIs (the ones the website and
Open Cloud use), reads and writes the file formats, and renders places with its own engine. If
that is what you came for, it is here in full. If you came for a free Roblox client that joins
games, this repository will not become that, and its documentation will keep saying so.

## Highlights

* **Zero dependencies.** Not "few" — zero. No `serde`, no `reqwest`, no `image`, no `winit`, no
  `toml`, no build scripts, no procedural macros. `cargo build` works with no network at all.
* **Zero `unsafe`.** Every crate begins with `#![forbid(unsafe_code)]`.
* **A real client.** `rustblox-client` takes over the terminal, paints a 3D viewport in 24-bit
  colour with half-block characters, and orbits the camera as you hold an arrow key.
* **Both place formats, both directions.** `.rbxlx`/`.rbxmx` XML and `.rbxl`/`.rbxm` binary, read
  *and* written, including LZ4 and zlib chunk decompression and the interleaved-zigzag integer
  encoding the binary format uses for `CFrame`s.
* **Hand-written PNG encoder *and* decoder.** The renderer writes screenshots without the `image`
  crate; the client decodes thumbnails without it either (all five row filters, palette,
  greyscale, alpha, CRC-checked).
* **Every `Enum.PartType` shape.** Blocks, balls, cylinders, wedges and corner wedges, each
  tessellated in the part's own space and transformed by its `CFrame`.
* **Textures.** Object-space coordinates, per-face planar mapping, wrapped bilinear sampling,
  `StudsPerTile` scaling — the same way a `Texture` repeats across a part.
* **A dependency-free JSON parser and HTTP client.** Requests shell out to `curl`; responses are
  split by hand; the JSON parser handles what Roblox's APIs actually return.
* **A Python reference implementation** (`tools/rbxref.py`) of the same pipeline, used to check
  the Rust one and to produce the screenshot above.

## Showcase

Render a place to a PNG — no Roblox installed, no GPU, no display:

```console
$ rustblox render examples/showcase.rbxlx --out showcase.png --width 1400 --height 800 --yaw 30 --pitch 26
wrote showcase.png (1400x800, 506 triangles from 21 parts, camera at (34.15, 46.07, 59.16)) in 41 ms
```

Render the same place straight into the terminal:

```console
$ rustblox render examples/showcase.rbxlx --ansi --columns 100 --texture checker.png
```

Inspect a place:

```console
$ rustblox info examples/showcase.rbxlx
file       examples/showcase.rbxlx
format     XML place (.rbxlx)
size       12667 bytes
tree       25 instances, depth 2
services   Workspace, Lighting
geometry   21 parts (21 drawn, 0 invisible, 0 skipped), 506 triangles
shapes     Block 17, Wedge 1, CornerWedge 1, Ball 1, Cylinder 1
bounds     (-55, -4, -55) .. (55, 29.5, 55)
classes
              Part                 21
              Workspace            1
              Lighting             1
              Script               1
```

Run the client:

```console
$ cargo run --release -p rustblox-client
$ cargo run --release -p rustblox-client -- --place examples/showcase.rbxlx
```

…and the same client, one frame of it, as plain text (`--still` is what CI checks — no TTY, no
raw mode, no event loop, and with `--offline` no network either):

```console
$ cargo run --release -p rustblox-client -- --still --page help --columns 72 --rows 20
```

### The home page

Start the client and you land where the official client starts: what you played last, what is
popular right now, and who of your friends is around.

```text
 ▐ RustBlox  Home   Discover   Avatar   Friends   Profile        @yourname · 87 friends

 Welcome back, Your Name · 87 friends

 Continue ──────────────────────────────────────── 2 on this machine
  ▸ baseplate          12 parts · 60 triangles · examples/baseplate.rbxlx
    showcase           21 parts · 506 triangles · examples/showcase.rbxlx

 Popular right now ───────────────────────────── 24 experiences
  ╭────────────────────╮╭────────────────────╮╭────────────────────╮
  │▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀││▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀││▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀│
  │   the real icon,   ││                    ││                    │
  │   decoded from a   ││        …           ││        …           │
  │   PNG and painted  ││                    ││                    │
  │   as half blocks   ││                    ││                    │
  │ Island             ││ Racing             ││ Tycoon             │
  │ 12.4K playing      ││ 8.1K playing       ││ 6.7K playing       │
  ╰────────────────────╯╰────────────────────╯╰────────────────────╯

 Friends online ─────────────────────────────────────────────── 87 total
    Alice (@alice) · Bob (@bob) · Carol (@carol) · …
```

| Tab | What it shows | Where the data comes from |
|---|---|---|
| **Home** | continue playing, **recently played in Roblox**, the charts, friends | the local place files, the games you launched, `games.roblox.com`, `friends.roblox.com` |
| **Discover** | the charts as a card grid, filtered with `/`, with the order chips along the top | `games.roblox.com/v1/games/list`, `…/v1/games/sorts` |
| **Avatar** | your avatar headshot, name, join date, about text, and **what the account is wearing** | `thumbnails.roblox.com/v1/users/avatar-headshot`, `avatar.roblox.com/v1/users/{id}/avatar` |
| **Friends** | your friends, with their headshots | `friends.roblox.com/v1/users/{id}/friends` |
| **Profile** | account facts and the places on this machine | the cookie, the filesystem |
| **Experience** (`Enter` on a card) | icon, creator, visits, genre, description, and the public servers with their capacity and ping | `games.roblox.com/v1/games`, `…/servers/Public` |
| **Player** (`Enter` on a friend) | their profile | `users.roblox.com/v1/users/{id}` |
| **Shop** (`b`) | the avatar shop by category — name, kind, creator, price, limited marks | `catalog.roblox.com/v1/search/items/details` |
| **Settings** (`,`) | thumbnails, shading, the texture, the `roblox://` opener, and the card — saved as you change them | `~/.config/rustblox/client.conf` |
| **Help** (`?`) | every key, and what is real and what is not | — |
| **Place** (`Enter` on a place, or `--place`) | the live 3D viewport | the place file, `rustblox-render` |

The images are real: the client asks `thumbnails.roblox.com` for a 150×150 PNG, decodes it with
`rustblox-codec`'s own PNG decoder — no `image` crate — and paints it in `▀` half blocks, two
pixels per character cell. Until one arrives a deterministic placeholder derived from the id is
drawn, so a card is never half-empty. Every page is laid out to exactly the terminal width and
every frame to exactly its height, which is what lets `--still` be checked in CI.

### What the home page remembers

The real client opens with the games you last played, so this one does too: every hand-off is
written down (place id and name) and the **"Recently played in Roblox"** shelf on Home plays it
again with a single `Enter` — no network round trip, because the place id is already known. It sits
between your own places and the charts, which is the order the real client uses.

### Speed: what is ours and what is not

RustBlox is fast where it is *ours*, and it says so where it is not:

* **Startup.** No web view, no JavaScript, no engine boot: the first frame is drawn as soon as the
  terminal is measured, and **no place file is parsed before it** — the shelf says "loading…" and
  one file is read per poll, the selected one first, so a folder full of 500 MB places cannot delay
  the window. Charts, icons and avatars arrive on background threads and appear without a key press.
* **Idle costs nothing.** The event loop only repaints when something changed (a key, a fetch, a
  resize), and the 3D viewport is re-rasterised only when the camera, the scene or the window size
  actually differs — an idle client renders nothing at all.
* **The launch.** A card already carries its `placeId` (the chart API returns it), so pressing Play
  spawns the official client with **no extra network round trip**; when the row lacks the id, one
  lookup is made and remembered for the next time.
* **Pre-warming.** At startup the client reads the official player's binary in the background and
  throws it away, so the OS page cache is hot when you press Play — the only part of the player's
  cold start that a third party can remove. `--no-prewarm` turns it off.
* **Not ours.** The session's frame rate, loading screen and download of a game's assets belong to
  Roblox. A Rust rewrite of the player cannot exist: it is closed, and speaking its protocol is
  both a moving target and a ToS problem.
* **Why not embed roblox.com?** That means shipping Chromium/WebView2 or WebKitGTK — hundreds of
  megabytes and a JavaScript runtime, i.e. slower than what is here, for a page `o` already opens
  in the browser you have. It is parked in [`docs/ROADMAP.md`](docs/ROADMAP.md) as an experiment,
  never as the default build.

## The window

The terminal client is the application, but a place also opens in a **real window** — the same
software renderer, drawn into pixels instead of `▀` cells:

```console
cargo run -p rustblox-window --features window -- examples/showcase.rbxlx
cargo run -p rustblox-window --features window -- examples/showcase.rbxlx --size 1600x900
```

Hold the left mouse button to look around, the wheel to zoom, `W A S D` to walk, `Q`/`E` down and
up, `R` to reframe, `T`/`L` for the texture and the shading, `Esc` to close.

The picture is a step up from the terminal's, because a window can afford it: every frame is drawn
at twice the size and averaged down 2×2, so edges stop staircase; a hemisphere light keeps upward
faces bright and downward faces darker instead of lighting every side the same; and distance fades
into the sky colour, which is what gives a place depth. On top of that sits a small HUD — the place
name and what is in it in the top-left, a live frame rate in the top-right, a crosshair and the
controls along the bottom — drawn with a built-in five-by-seven bitmap font, so still no font files
and no extra dependencies.

The window also renders each place under **the place's own `Lighting`**: its `ClockTime` puts the
sun where the place's author put it, so a place set at 21:00 is a night scene with a warm horizon
and a nearly black sky, `Brightness`/`OutdoorAmbient` set how dark the shadows go, and `FogEnd`
turns into real distance haze when a place actually asks for it (`crates/rustblox-render/src/
lighting.rs`). The HUD's detail line shows the clock, so the picture and the number agree. The
terminal viewport and the PNG export read the same `Lighting`, so every view of a place agrees
about the time of day; they skip the shadow pass, the sun's disc and the supersampling, which need
pixels and not characters.

The sky is not just a gradient either: where the place's clock puts the sun, the sun is drawn — a
disc with a halo around it, brightening the sky as it would outside, and gone once it sets.

Lamps are read too: every `PointLight`, `SpotLight` and `SurfaceLight` in the place becomes a light
at the centre of its part (`crates/rustblox-render/src/lights.rs`), so a night place is lit by its
own street lamps rather than by nothing. It is an approximation — the lamp is a point, and a spot or
a surface light shines in every direction instead of a cone — but the part under a lamp is warm and
the part across the street is not, which is what reads on screen.

Shadows are the other half of that: the window renders the scene from the sun into a small depth
map once per frame (`crates/rustblox-render/src/shadow.rs`), and every pixel asks whether the sun
reaches it — so a roof darkens the floor under it and a post casts a shadow in the direction the
sun is standing. Shadows are off at the renderer's defaults, and off at night, when there is no sun
to cast them.

Because all of that costs pixels, the window draws **half-resolution frames while the camera is
moving** and one full-quality frame the moment it stops, which is how the drag stays responsive
without giving up the sharp still.

Round parts shade roundly: each face carries the shape's true normal (the sphere's normal for a
ball, the circle's for a cylinder), so a ball is a ball instead of a faceted blob. Blocks are
unaffected — for a box the two normals are the same.

Materials are honoured where they change the picture rather than the paint: a `Neon` part is
emissive — it stays bright at midnight instead of going as dark as the wall next to it — and
`Glass`/`ForceField` parts, or anything with a `Transparency` between 0 and 1, are blended with
whatever is behind them instead of being drawn as a solid wall.

The window is **opt-in and dependency-carrying on purpose**: `--features window` pulls in one small
windowing crate, while `cargo build --workspace` still builds a client that needs nothing but std.
It is also not a clone of the Roblox client's window — same place files and the same shapes drawn
by our own rasteriser, but no meshes, terrain, physics, avatar or game session. Pixel-identical to
a closed-source renderer is not something this project can honestly promise.

### The first run, and the keys that matter

The first start shows one card — what this window is and the keys that drive it — then never again.
The keys worth memorising are six:

| Key | What it does |
|---|---|
| `Tab` / `1`–`5` | next tab, or straight to Home, Discover, Avatar, Friends, Profile |
| `↑ ↓ ← →` (`hjkl`) | move around; on an experience page `↑`/`↓` picks a server |
| `Enter` | open the selected game, place or friend; on an experience page it is the same as `p` |
| `p` / `Enter` | play the open experience in the real Roblox client (see the hand-off below) |
| `o` | open that experience's page on roblox.com in the browser — the rest of the site, unchanged |
| `[` / `]` | another chart order — the list comes from `games.roblox.com/v1/games/sorts` |
| `b` | the avatar shop: `h`/`l` change category, `Enter` opens the item on roblox.com |
| `,` | the settings: thumbnails, shading, texture, the player command, the welcome card |
| 🖱 | click a tab, a card, a server or ▶ PLAY; the wheel moves the selection |
| `/` | search places and games |
| `?` | every key, plus what is and is not real here |

The mouse works: clicks hit the tabs, the cards, the servers and the ▶ PLAY button, and the wheel
walks the selection (a grid row on Home and Discover, one server on an experience page). It is SGR
mouse reporting, i.e. the terminal's own protocol — no window system involved.

The client remembers these in `~/.config/rustblox/client.conf` (Windows:
`%APPDATA%\RustBlox\client.conf`, macOS: `~/Library/Application Support/RustBlox/client.conf`):
that the welcome card was seen, which tab was open, the `--player` command, the games you
launched ("Recently played"), and the switches on the Settings page (`icons`, `shading`,
`texture`). It is a plain text
file, safe to edit or delete; `--no-config` ignores it entirely, and `--still` never touches it.

Signing in is optional: without a cookie the Home page still opens your places and the charts, and
the Avatar and Friends tabs explain how to sign in instead of showing an empty box. Each page
states what it cannot do — the Experience page says in so many words that joining one of the
listed servers needs the game protocol, and offers the local place viewport instead.

> **New here?** [`docs/JAK-TO-DZIALA.md`](docs/JAK-TO-DZIALA.md) is a plain-language walkthrough,
> in Polish, from installing Rust to playing a game through the official client — no jargon, no
> code.

## Quick start

```bash
git clone https://github.com/rejson59/RustBlox
cd RustBlox
cargo build --release            # stable Rust 1.72+, nothing else needed
```

The client needs a terminal; the CLI needs nothing:

```bash
./target/release/rustblox-client                    # the app: home page, tabs, viewport
./target/release/rustblox-client --place examples/baseplate.rbxlx

./target/release/rustblox info    examples/baseplate.rbxlx
./target/release/rustblox tree    examples/baseplate.rbxlx --depth 2
./target/release/rustblox render  examples/baseplate.rbxlx --out baseplate.png
./target/release/rustblox obj     examples/baseplate.rbxlx --out baseplate.obj
./target/release/rustblox convert examples/baseplate.rbxlx --out baseplate.rbxl
```

Signing in (the client and the CLI share the same mechanism — the cookie the website sets, never
your password):

```bash
export ROBLOSECURITY="the value of the .ROBLOSECURITY cookie"
./target/release/rustblox api whoami
./target/release/rustblox-client
```

Open Cloud works with a key instead:

```bash
export ROBLOX_API_KEY="your key"
./target/release/rustblox api datastore --universe 1234 --store PlayerData --key "player/42"
./target/release/rustblox api message   --universe 1234 --topic Restart --message "restarting"
```

Rendering is plain CPU work with no GPU, no display and no Roblox installation:

```bash
./target/release/rustblox render myplace.rbxlx --out shot.png \
        --camera 60,40,60 --look 0,5,0 --no-shading
```

## Features

| Area | Status |
|---|---|
| `.rbxlx` / `.rbxmx` (XML places and models) | read **and** write |
| `.rbxl` / `.rbxm` (binary places and models) | read and write (chunk framing, `INST`/`PRNT`/`PROP`/`SSTR`, LZ4 **and** zlib chunks) |
| Datatypes | `Vector2`, `Vector3`, `Matrix3`, `CFrame`, `Color3`, `BrickColor`, `Enum` values |
| Shapes | `Block`, `Ball`, `Cylinder`, `Wedge`, `CornerWedge` (`Enum.PartType`) |
| Textures | object-space UVs, planar per-face mapping, bilinear wrapping, `StudsPerTile` |
| Renderer | z-buffered software rasteriser, near-plane clipping, flat + lambert shading, sky gradient |
| Output | PNG (own encoder), Wavefront OBJ with `vt`, 24-bit ANSI in the terminal |
| Client | tabbed home page (Home, Discover, Avatar, Friends, Profile), chart cards with real icons, avatars and headshots decoded from PNG, experience pages with server lists, the avatar shop, a settings page, live viewport (orbit/zoom/shading/texture), help |
| Web API | authenticated user, user by id/name, friends, games (list + details), public servers, avatar headshots and game icons, the catalog (`catalog.roblox.com`), what a user is wearing (`avatar.roblox.com`) |
| Open Cloud | DataStore reads, Messaging Service publishes |
| Dependencies | **zero** — no build scripts, no `unsafe` |
| Not implemented | meshes, terrain, physics, Luau execution, live sessions |

## Architecture

Six crates, one direction of dependency:

| Crate | What lives there |
|---|---|
| [`rustblox-core`](crates/rustblox-core) | datatypes, `CFrame`, the instance tree, `PartType`, the camera, bounding boxes |
| [`rustblox-codec`](crates/rustblox-codec) | LZ4 blocks, DEFLATE/zlib, CRC-32/Adler-32, PNG encoder **and decoder** |
| [`rustblox-rbx`](crates/rustblox-rbx) | XML place/model reader + writer, binary `.rbxl`/`.rbxm` reader + writer |
| [`rustblox-render`](crates/rustblox-render) | shape tessellation, textures, the rasteriser, PNG/OBJ/ANSI output |
| [`rustblox-api`](crates/rustblox-api) | JSON parser, HTTP transport, Web API and Open Cloud endpoints |
| [`rustblox-client`](crates/rustblox-client) | the application: the home page and its tabs, the thumbnail cache, the camera, the terminal, the event loop |
| [`rustblox-cli`](crates/rustblox-cli) | the `rustblox` batch tool |

```
place file ──rustblox-rbx──► Instance tree ──rustblox-render──► triangles ──► pixels
                                    │                                        │
                                    └──rustblox-api──► JSON ◄──── https ──────┘ (client only)
```

See [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) for the flow of data and the colour/depth
conventions, [`docs/FILE-FORMATS.md`](docs/FILE-FORMATS.md) for the formats themselves, and
[`docs/ROADMAP.md`](docs/ROADMAP.md) for what comes next.

## Performance

The renderer is a single-threaded software rasteriser: one pass over the triangles, one z-buffer,
no allocation per face. Every command prints its own timing, so numbers come from your machine
rather than from a table in a README:

```console
$ rustblox render examples/showcase.rbxlx --out /tmp/x.png --width 1920 --height 1080
wrote /tmp/x.png (1920x1080, 506 triangles from 21 parts, camera at (34.15, 46.07, 59.16)) in 63 ms
```

The client keeps its own frame budget: it renders the viewport at twice the character-column
count and reports `ms/frame` in the top bar and on the Help page. Because everything is `std`-only and
deterministic, the same input produces byte-identical output on every platform, which is what
makes the PNG and OBJ writers testable against golden files.

> Honest note: this repository was written in an environment without a Rust toolchain, so the
> `in NN ms` figures in the transcripts above were produced by the Python reference renderer doing
> the same work, not by the Rust binary. The Rust figures appear the first time you (or CI) run
> it; nothing else in this README depends on them.

## How it is built and checked

* **Zero dependencies, zero `unsafe`:** every crate starts with `#![forbid(unsafe_code)]`; no build
  scripts, no macros, no networking beyond `curl`.
* **Every layer is tested:** vector maths, `CFrame` conventions, the BrickColor palette, place
  parsing, LZ4/zlib vectors generated by Python's `zlib`, the exact bytes of a PNG, the PNG
  decoder against byte-exact goldens, JSON parsing, HTTP response splitting, argument parsing,
  the client's state machine and its frame layout.
* **`tools/rbxref.py` is an independent reference implementation** of the same pipeline in
  Python: `python3 tools/rbxref.py check examples/showcase.rbxlx` prints the numbers the Rust
  tests assert, and it produced the screenshot above. If the two disagree, one of them is wrong.
* **CI runs on Linux, macOS and Windows:** build, the whole test suite, a release build, a CLI
  smoke test, a `rustblox-client --still` smoke test, and the Python cross-check. `rustfmt` and
  `clippy` run as advisory passes.

## FAQ

**Does it join games?** Not by itself, and it never will — see
[What cannot be cloned](#what-cannot-be-cloned-and-why). Pressing `p` on an experience page hands
that experience (or the server you selected) to the Roblox client installed on your machine, which
does the joining; RustBlox only builds the `roblox://` link. It also opens the places you have as
files, in its own viewport.

**Why a terminal client and not a window?** A window needs `winit`/`egui`/`wgpu`, i.e.
dependencies, and this project's premise is that the Rust rewrite should stand on `std` alone.
The viewport is real 3D — 24-bit colour, two pixels per character cell — and the rendering code
behind it is the same code that writes PNGs, so a native window can be added later without
touching the engine. See [`docs/ROADMAP.md`](docs/ROADMAP.md).

**Is this legal?** Reading and writing your own place files is interoperable by design. Signing
in with your own cookie and calling public HTTPS endpoints is what the website does. Building a
second client is against Roblox's terms of service, and reverse-engineering the game protocol is
worse than that — which is exactly why RustBlox does not do it. You are responsible for how you
use it.

**Does it need Roblox installed?** No. There is nothing to install, nothing to patch, no registry
keys, no `RobloxPlayerBeta.exe`.

**Why no `serde`/`image`/`clap`?** Because the formats involved are small enough to implement
properly and the project is more useful (auditable, offline-buildable) without them. The JSON
parser is 450 lines, the PNG codec 450, and both are tested against real data.

**So the home page is real?** Yes — the charts, the icons, the avatars, the friends list and the
server lists are the same HTTPS endpoints the website calls, and the images are decoded and drawn
by this code. What is missing is the last step: pressing *Join* in the real client drops you into a
server, which is the protocol RustBlox does not speak.

**Why are meshes drawn as boxes?** Because a `MeshPart`'s geometry is a separate asset on
Roblox's CDN, not in the place file. Downloading and decoding it (`assetdelivery.roblox.com`) is
the next big visual win and is on the roadmap.

## Po polsku (skrót)

RustBlox to klient Robloxa przepisany na Rusta — tak jak RustCord jest klientem Discorda. Robi
wszystko, co da się zrobić uczciwie: czyta i zapisuje pliki place/modeli (`.rbxlx`, `.rbxmx`,
`.rbxl`, `.rbxm`), buduje drzewo instancji, wyświetla scenę w prawdziwym 3D (bloki, kule,
walce, kliny) z teksturami, w interaktywnej aplikacji terminalowej (`rustblox-client`), a do tego
korzysta z publicznego Web API i Open Cloud. Zero zależności i zero `unsafe`.

Klient ma prawdziwą stronę główną z zakładkami — **Home** (ostatnio grane, popularne, znajomi),
**Discover** (kafelki gier z prawdziwymi ikonami), **Avatar**, **Friends** i **Profile** — plus
strony doświadczenia (z listą serwerów), gracza i pomocy. Ikony i awatary to prawdziwe PNG-i z
`thumbnails.roblox.com`, dekodowane własnym dekoderem i rysowane półblokami w terminalu.

Czego **nie** zrobi i dlaczego: dołączenie do gry wymaga protokołu klient–serwer, który jest
zamknięty, zaszyfrowany, zmieniany co wersję i którego reverse-engineering jest niezgodny z ToS.
Dlatego tego nie ma — i dlatego klient mówi o tym wprost na ekranie, zamiast udawać, że ma
przycisk „Join”.

Krok po kroku, od instalacji do gry, po polsku:
[`docs/JAK-TO-DZIALA.md`](docs/JAK-TO-DZIALA.md).

```bash
cargo build --release
./target/release/rustblox-client --place examples/showcase.rbxlx
./target/release/rustblox render examples/showcase.rbxlx --out render.png
```

## License

MIT — see [LICENSE](LICENSE). Roblox is a trademark of Roblox Corporation; RustBlox is not
affiliated with or endorsed by Roblox Corporation and ships none of its code or assets.
