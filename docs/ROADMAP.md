# Roadmap

An honest plan, in the order things are worth doing.

## v0.1 — the file-level engine (done)

* `rustblox-core`: `Vector2/3`, `Matrix3`, `CFrame`, `Color3`, `BrickColor`, `Value`, `Instance`,
  `Camera`, `Aabb`.
* `rustblox-codec`: LZ4 blocks, DEFLATE/zlib, CRC-32/Adler-32, PNG writer.
* `rustblox-rbx`: XML place/model read + write; binary place/model read + write.
* `rustblox-render`: box scene building, near-plane clipping, z-buffered rasteriser, OBJ export.
* `rustblox-api`: JSON parser, `curl` transport, Web API + Open Cloud endpoints.
* `rustblox-cli`: `info`, `tree`, `props`, `render`, `obj`, `convert`, `colors`, `api`.
* Examples, reference implementation (`tools/rbxref.py`), tests, CI.
* Green CI on Linux, macOS and Windows: build, tests, release build, `rustblox render` and
  `rustblox-client --still` smoke tests, and the Python cross-check.

## v0.2 — a client, and a renderer worth looking at (done)

* **`rustblox-client`**: the application. Home menu, place browser, live 3D viewport (orbit, zoom,
  shading and texture toggles), account screen, help, background Web API fetches, and `--still`
  for CI. Terminal-based on purpose: `std` only, no GUI dependencies.
* **Every `Enum.PartType`**: `Ball`, `Block`, `Cylinder`, `Wedge`, `CornerWedge` tessellated with
  the documented triangle counts (12 / 8 / 6 / 64 / 224).
* **Textures**: object-space coordinates, per-face planar mapping, wrapped bilinear sampling,
  `StudsPerTile` scaling, `--texture` and `--checker` in the CLI.
* **PNG decoder** in `rustblox-codec`: greyscale, RGB, palette, grey+alpha, RGBA, all filters,
  CRC-verified — the client can show real Roblox images without the `image` crate.
* **ANSI output**: `to_halfblocks` turns any render into 24-bit colour text; `rustblox render
  --ansi` prints it, and the client's viewport is built on it.

## v0.3 — the home page (done)

The client stopped being a menu with a viewport behind it and became an application with a front
page, the way the real one has:

* **A tabbed home page.** `Home` (continue playing, the charts, friends), `Discover`, `Avatar`,
  `Friends`, `Profile`, plus `Experience`, `Player`, `Help` and `Place` detail pages. `Tab` cycles
  the tabs, `/` searches, `?` lists every key, `Esc` goes back to the tab a detail page came from.
* **Real images.** Game icons and avatar headshots come from `thumbnails.roblox.com` as 150×150
  PNGs, decoded by `rustblox-codec`'s decoder and painted as `▀` half blocks — two pixels per
  character cell — with a deterministic placeholder until each one arrives.
* **Experience pages** with the icon, creator, visits, genre, description and the public server
  list (players, capacity bar, ping, fps). The page says plainly that joining one of those servers
  needs the game protocol, and points at the local place viewport instead.
* **A layout that can be tested.** Pages are pure functions returning lines of exactly the
  terminal width; `view.rs` scrolls a window over them to keep the cursor visible. Every widget is
  measured in visible cells, so a frame is exactly `columns × rows` — asserted in unit tests and in
  CI via `--still --page <name>`.
* **The hand-off.** `p` on an experience page (with `↑`/`↓` picking one of its public servers)
  opens that experience in the official Roblox client through the website's own
  `roblox://experiences/start?placeId=…&gameInstanceId=…` link, falling back to the
  `roblox.com/games/start` form when no handler is registered. `--player` chooses the opener,
  `--no-launch` prints the command instead. RustBlox covers everything up to the session; the
  session stays with the client that is allowed to run it.
* **The mouse.** Clicks land on the tabs, the cards, the servers and the ▶ PLAY button, and the wheel
  moves the selection; SGR mouse reporting, so it needs no window system. Pages register their
  hit areas in content coordinates and the frame maps them onto the screen.
* **A home page that remembers.** Launching a game writes it to the config, so "Recently played in
  Roblox" sits between your places and the charts and replays with one `Enter` — and the experience
  page has a real **▶ PLAY** button instead of a line of small text.
* **A first run that explains itself.** One welcome card with the six keys that matter, then six
  remembered settings in `~/.config/rustblox/client.conf`: card dismissed, last tab, `--player`.
  `1`–`5` jump straight to a tab, and `?` is always the full list.
* **Speed where it is ours to have.** Nothing is parsed before the first frame (places load one per
  poll, selected first), the loop repaints only when something changed, and the viewport is cached
  against a camera/scene hash — an idle client costs no CPU.
* **An event loop that repaints by itself.** A 100 ms keyboard timeout (`stty min 0 time 1`) means
  a thumbnail or a chart arriving in the background appears without waiting for a key press.

* Not done, on purpose: speaking the game protocol. See the note at the bottom of this file.

## v0.4 — closer to the engine

* `MeshPart` support: download the mesh asset (`assetdelivery.roblox.com`), parse its
  `MeshData`/`CSG` blob, cache it on disk. This is the single biggest visual upgrade left.
* `SurfaceAppearance` decoding (KTX2/DDS → RGBA) and material base colours; a real texture cache
  keyed by `rbxassetid://` so a place's own `Texture`/`Decal` instances draw themselves.
* Terrain: decode the voxel grid and emit a surface mesh.
* Proper lambert + hemisphere ambient, optionally a shadow map, and a `--raytrace`-style
  supersampled still mode for screenshots.
* Trusses, `SpawnLocation` decals, billboard `SurfaceGui` text.
* ~~A native window~~ — done, with one small windowing crate instead of `wgpu`: `cargo run -p
  rustblox-window --features window -- <place>` opens the same renderer in a real window
  (`crates/rustblox-window`). What is still missing there is what is missing everywhere else:
  meshes, terrain, the avatar, and the game session.

## v0.5 — the rest of the website, in the client

The home page now covers what you see when you are *not* in a game: charts, icons, avatars,
friends, profiles, experiences and server lists, all from the same HTTPS endpoints the website
calls. What is left is the interactive half:

* ~~The avatar shop and the wardrobe~~ — done: `b` browses `catalog.roblox.com` by category, the
  avatar page lists what the account wears (`avatar.roblox.com`), and `Enter` opens the item on the
  website. *Buying and wearing* still happen there: they need a signed-in `POST` and a CSRF token.
* Presence and notifications: who is in a game right now, the notification tray, a badge on the
  Friends tab.
* Share links on an experience page (the join hand-off itself landed in v0.3), and a place-file
  picker when the experience matches something on disk.
* The CSRF token dance for `POST` requests (`XSRF-TOKEN` cookie + `X-CSRF-TOKEN` header) so the
  client can authenticate, log out and edit account settings for real.
* Open Cloud consoles: DataStore browser, Messaging Service publisher, asset uploads.
* Preferences: theme (the palette is already in one module), which tabs exist, whether images are
  fetched at all.

## v0.6 — authoring and tooling

* Luau: syntax highlighting and *static* analysis of `Script` sources (a parser is realistic; a
  full interpreter is a project of its own).
* Diff two places (`rustblox diff a.rbxlx b.rbxlx`): added/removed instances, changed properties.
* Batch rendering: render every place in a folder to a contact sheet, for asset archives.
* `rustblox pack`/`unpack`: extract `Content`/`rbxassetid://` references and download them.
* Binary writer upgraded to per-class default property sets and compressed chunks.

## What RustBlox will *not* do

* **Speak the game protocol.** The client↔server session is proprietary, dynamically
  transformed and encrypted; reverse-engineering it is both a moving target and a terms-of-service
  problem. Nothing here logs into a game, spawns a character, or replicates physics.
* **Bypass anything.** No anti-cheat workarounds, no account automation, no "exploits", no
  scraping tools aimed at evading rate limits.
* **Bundle Roblox assets or code.** Only user-supplied files, public API responses, and
  CC-licensed test data (RustBlox's own example places are hand-written).
* **Pretend to be Studio.** Reading and writing place files is interoperable by design; being a
  script IDE, terrain editor and physics sandbox is a decade of work and not the goal.

## Ideas parked for later

* A `rustblox-webview` experiment: the real roblox.com rendered *inside* the client through
  WebView2/WebKitGTK. Rejected for the default build on purpose — it adds the browser engine the
  project exists to avoid, and would be slower than the TUI — but it is the only way to show the
  site itself without leaving the window. The `o` key opens the same page in the browser today.

* `wasm32` build of `rustblox-rbx` + `rustblox-render` so the whole pipeline runs in a browser
  tab (no GPU, no server).
* A `rustblox-fuzz` harness for the parsers, with a corpus of malformed `.rbxl` files.
* Benchmark suite: parse + render time per million triangles, tracked in CI.
