# Architecture

RustBlox is a workspace of seven small crates. Dependencies only ever point inwards — nothing
depends on a binary crate, and the two "leaf" layers (`codec`, `core`) depend on nothing but
`std`.

```text
        rustblox-client (the app)          rustblox-cli (the `rustblox` tool)
            │      │      │                   │     │     │
     ┌──────┘      │      └──────┐     ┌──────┘     │     └───────┐
     ▼             ▼             ▼     ▼            ▼             ▼
rustblox-render  rustblox-rbx  rustblox-api  (same three crates)
     │    │           │   │          │
     │    └──► rustblox-codec ◄──────┘
     │                │
     └──────────► rustblox-core ◄─────┘
                  (std only)
```

| Crate | Responsibility | Depends on |
|---|---|---|
| `rustblox-core` | datatypes, instance tree, camera, AABB | — |
| `rustblox-codec` | LZ4, DEFLATE/zlib, CRC-32/Adler-32, PNG | `core` (for `Error`) |
| `rustblox-rbx` | `.rbxlx`/`.rbxmx` and `.rbxl`/`.rbxm` readers + writers | `core`, `codec` |
| `rustblox-render` | shape tessellation, textures, rasteriser, PNG/OBJ/ANSI output | `core`, `codec` |
| `rustblox-api` | JSON, HTTP transport, Web API / Open Cloud | `core` |
| `rustblox-client` | the home page and its tabs, thumbnails, camera, terminal, event loop | `core`, `rbx`, `render`, `api` |
| `rustblox-cli` | argument parsing, commands, output formatting | `core`, `rbx`, `render`, `api` |

## Data flow: from a file to a picture

```text
place file bytes
      │
      │  rustblox_rbx::load()          picks XML or binary by extension, then by magic
      ▼
format-specific parser
      │  place_xml::{parse, write}     <Item class=…> → Instance
      │  binary::{parse, write}        INST/PRNT/PROP/SSTR chunks → Instance
      ▼
Instance tree  (rustblox_core::Instance)
      │   class_name, name, BTreeMap<String, Value>, children
      │
      ├─► Scene::from_instance()       BasePart → PartType-specific triangles, UVs, bounds
      │        │        │
      │        │        └─► shapes::part_faces()   block 12, wedge 8, corner wedge 6,
      │        │                                   cylinder 64, ball 224 triangles
      │        ├─► render()            camera → view space → clip → project → z-buffer → pixels
      │        │       ├─► encode_png()    stored-DEFLATE PNG → file
      │        │       └─► to_halfblocks() 24-bit colour + `▀` → terminal frame
      │        └─► export_obj()        Wavefront OBJ with `vt` per corner → file
      │
      └─► printers                     info / tree / props / client screens
```

`rustblox-api` is a separate branch of the diagram: it never touches place files. It turns
`Client` method calls into `HttpRequest`s, hands them to a `Transport` (by default a `curl`
subprocess, which supplies TLS), parses the JSON answer with `rustblox_api::json` and maps it
into `models::{User, Game, Server, Thumbnail}`.

## The client

`rustblox-client` is a full-screen terminal application, deliberately: a window would need
`winit`/`egui`/`wgpu`, and this project's premise is that the rewrite stands on `std` alone. The
pieces are separate on purpose so a native window can replace the last one without touching the
engine:

| Module | Responsibility |
|---|---|
| `app.rs` | the state machine: pages, tabs, cursors, orbit camera, toggles, background fetches |
| `pages.rs` | the content of each page as lines of exactly the terminal width, plus focus lines |
| `view.rs` | a frame is a `String`: top bar, title bar, scrolled body, footer, and the viewport |
| `widgets.rs` | the vocabulary of the pages: cards, grids, sections, rows, fields, paragraphs |
| `thumbs.rs` | the image cache: request, decode (`rustblox_codec::decode_png`), draw as half blocks |
| `theme.rs` | colours, painting, and every width-aware text operation (`fit`, `wrap`, `count`) |
| `data.rs` | place discovery and lazy loading, plus the Web API models and fetchers |
| `launch.rs` | the hand-off to the official client: `roblox://` deep links, the platform opener, `--player` |
| `config.rs` | the three remembered settings, in a plain `key = value` file; forgiving parse, atomic save |
| `terminal.rs` | `stty` raw mode, alternate screen, terminal size, escape-sequence decoding |
| `main.rs` | argument parsing, the event loop, `--still` for CI |

### Pages, and why the layout is testable

`app.rs` owns no drawing and `pages.rs` owns no state: a page is a function of the app that
returns lines, each exactly `columns` wide, plus the line the cursor is on. `view.rs` then slides a
window of `rows - 4` lines over that content so the cursor is always visible, which is the only
scroll state in the program (`App::scroll`, reset whenever the page changes). Because every widget
is measured in *visible* cells — escape sequences are stripped by `theme::visible_width` before
anything is padded or cut — a frame is exactly `columns × rows`, and a test can assert that.

The focus order on `Home` is the order a player expects: the places on this machine, then the games
they already played in Roblox, then the charts. Only the middle shelf needs no network at all — its
place ids were written to the config file the first time each game was launched.

The pages are `Home` (continue playing, recently played, the charts, friends), `Discover` (the same chart as a
grid), `Avatar` (plus what the account is wearing), `Friends`, `Profile`, the shop (`b`), the
settings (`,`), and the detail pages `Game` (an experience and its public servers), `User`, `Help`
and `Place` (the viewport). Five of them are tabs, which is why the top bar can be drawn from a
single `TABS` array, and details remember the tab they were opened from so `Esc` goes back there.

The chart order chips are the third: `games.roblox.com/v1/games/sorts` is fetched once, the
chosen token goes back into `model.sortToken`, and an answer for an order the user already left is
dropped by the same rule the shop uses.

The shop and the wardrobe are two more public endpoints, not new machinery: `Shop` asks
`catalog.roblox.com/v1/search/items/details?Category=…` (the category list is `CATALOG_CATEGORIES`,
the parser accepts both `Asset` and `Bundle` entries and marks limiteds) and `Avatar` asks
`avatar.roblox.com/v1/users/{id}/avatar` for the `assets` list. Both jobs ride the same channel as
the charts, answer into the app state, and are dropped if the user already moved on — a late
category answer is ignored rather than painted. Buying and wearing stay on the website: that needs
a signed-in `POST` with a CSRF token, which the client does not do.

Images are fetched on worker threads, cached in `Thumbs`, and drawn the moment they arrive: a
150×150 PNG from `thumbnails.roblox.com` is decoded by `rustblox-codec` and reduced to `▀` cells by
`thumbs::blocks`, which averages the top and bottom half of each cell separately. A card whose
icon has not arrived draws a placeholder derived from the universe id, so the grid never reflows.

Two rules keep the event loop cheap. `App::dirty` is set by every key press, every finished fetch
and every freshly parsed place, and `view::frame` clears it: `main` only writes a frame when it is
set, or after a resize. Inside the frame, `view::viewport_key` hashes the open place, the camera, the
toggles and the pixel size; while the hash matches, the previous half-block image is reused instead
of being rasterised again. Place files are parsed lazily — one per `poll`, the selected one first —
so nothing on disk can delay the first frame.

A frame is built like this: the terminal is measured, the viewport is rendered at
`2 × columns × 4 × rows` pixels (two pixels per character cell horizontally because `▀` stacks
two rows vertically), `to_halfblocks` downsamples it by averaging, and the result is padded to the
terminal exactly. Nothing is drawn incrementally, so a frame is a pure function of the app state —
which is why the layout is unit-tested and why `--still` can dump one frame to stdout.

### The welcome card, and why the layout is a pure function

`pages::welcome` returns exactly `rows - 4` lines of exactly `columns` width, like every other
page, so the frame builder does not special-case it — `App::welcome` just selects it instead of the
page body. The card lists the six keys a person actually needs; `?` lists all of them. Dismissing it
sets `App::welcome = false`, and the event loop writes that to `config.rs` so it never comes back.

### Clicks without a window system

The client turns on SGR mouse reporting (`ESC[?1000h ESC[?1006h`) with the alternate screen, so the
terminal sends clicks as `ESC[<button;x;yM` — plain bytes the existing key parser already receives.
`terminal::decode_mouse` turns them into a `Key::Mouse`, and the app turns them into actions through
`App::hotspots`: a list of rectangles in 1-based screen cells that the frame rebuilds from scratch.

Pages register their clickable areas in *content* coordinates (the row a card sits on, before
scrolling); `view::body` translates them onto the screen by adding the two header rows and
subtracting the scroll offset, dropping anything that scrolled out of view. That keeps the pages
free of screen coordinates — the same property that makes their layout testable.

### Where the session lives

`launch.rs` exists because of a boundary the rest of the code keeps: RustBlox can do everything up
to a session and none of the session itself. Pressing `p` on an experience page records a
`Launch { place_id, server }` in `App::pending_launch` — the state machine never spawns a process,
so it stays testable — and the event loop in `main.rs` turns it into the same
`roblox://experiences/start?placeId=…&gameInstanceId=…` link the website's Join button opens, handed
to the platform opener (`cmd /C start`, `open`, `xdg-open`, or `--player`). If the handler is
missing the web form of the link is opened instead. That is a URL and a process spawn, which is
why it is allowed where the game protocol is not: no binary is inspected, no packet is forged.

Network calls happen on background threads (`std::thread` + `std::sync::mpsc`); the event loop
polls them and never blocks on a socket, so orbiting a place stays responsive while a game list
loads. In raw mode the keyboard read carries a 100 ms timeout (`stty min 0 time 1`) so the loop
also repaints when nothing is pressed — otherwise a thumbnail arriving in the background would not
appear until the next key.

## Design decisions

**Zero dependencies.** Every part of the pipeline that a crate normally provides (`serde`,
`reqwest`, `image`, `lz4`, `flate2`, `clap`, `thiserror`) is either implemented here or replaced
by a smaller mechanism. That keeps `cargo build` offline-capable, the audit surface tiny, and
the repository readable end to end — which is the whole point of a "rewritten from scratch"
project. The cost is honest and documented: the PNG encoder writes uncompressed DEFLATE blocks,
the JSON parser is small, and the HTTP client shells out to `curl` for TLS.

**No `unsafe`.** Every crate begins with `#![forbid(unsafe_code)]`. There is no FFI, no raw
pointer, no transmute.

**Text in, text out.** Everything the CLI prints is plain text on stdout; errors go to stderr
and set a non-zero exit code. `rustblox info examples/showcase.rbxlx` is meant to be scriptable.

**The instance tree is the only scene representation.** There is no "engine" object, no ECS, no
scene graph beyond `Instance { class_name, name, properties, children }`. Parsers produce it,
the renderer consumes it, the CLI prints it. Anything that needs more structure can add it
without changing the format layer.

**Datatypes are values, not references.** `Vector3`, `CFrame`, `Color3` are `Copy`; `Matrix3`
stores its columns the way Roblox's `CFrame` does, so `CFrame::from_rows` reads a place file's
twelve numbers directly, without a conversion matrix.

**Property names are the serialised ones.** `Part.Size` is stored as `size`, its colour as
`Color3uint8`. Rather than guess, `Instance` offers `size()`, `cframe()`, `color()`,
`brick_color()`, `transparency()`, `material()`, `anchored()` which look up the names that
actually occur in files.

## Where the interesting code is

| File | Why look at it |
|---|---|
| `crates/rustblox-core/src/cframe.rs` | the `CFrame` conventions: rotation columns, `lookAt`, composition order |
| `crates/rustblox-rbx/src/binary.rs` | the chunked binary format, interleaved referents, property type ids |
| `crates/rustblox-codec/src/inflate.rs` | a full DEFLATE decoder (fixed, dynamic and stored blocks) |
| `crates/rustblox-codec/src/png.rs` | the PNG encoder *and* the decoder (all five row filters, palette, tRNS, CRC checks) |
| `crates/rustblox-render/src/shapes.rs` | every `Enum.PartType` tessellated in local space, plus planar UV mapping |
| `crates/rustblox-render/src/texture.rs` | wrapped bilinear sampling, checkerboard generator |
| `crates/rustblox-render/src/ansi.rs` | half-block downsampling to 24-bit colour text |
| `crates/rustblox-client/src/app.rs` | the client's state machine, head-lessly testable |
| `crates/rustblox-client/src/pages.rs` | every page as lines, with the focus line that makes scrolling work |
| `crates/rustblox-client/src/thumbs.rs` | a PNG from the thumbnail API → `▀` half blocks, without the `image` crate |
| `crates/rustblox-render/src/raster.rs` | near-plane clipping and the barycentric z-buffer |
| `crates/rustblox-api/src/http.rs` | `curl --include` output → `HttpResponse`, redirect chains included |
| `tools/rbxref.py` | the independent Python reference of the same algorithms |

## Testing strategy

1. **Unit tests** next to the code, for maths and parsers (`cargo test`).
2. **Vector tests** with bytes produced elsewhere: the LZ4 block `[0x15,'a',0x01,0x00,0x00]`,
   three zlib streams generated by Python's `zlib` (one per DEFLATE block type), the exact
   86 bytes of a 2×2 PNG, and three byte-exact PNG *inputs* (RGB with Sub+Paeth filters, palette
   with Up, RGBA with Average) whose decoded RGBA is asserted.
3. **Round-trip tests:** parse → write → parse must reproduce the tree, for XML and (within the
   format's per-class property rules) for binary.
4. **Example tests** with numbers printed by `tools/rbxref.py`, not by the Rust code itself.
5. **End-to-end tests** that spawn the compiled binary and check its output and the files it
   writes.
