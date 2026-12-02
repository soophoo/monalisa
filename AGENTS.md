# AGENTS.md

This file provides guidance to AI coding agents (Claude Code, Codex, etc.) when working with code in this repository.

## Project

`monalisa` is a screen (monitor) manager for the Hyprland Wayland compositor: it manages the position and layout of connected displays.

Status: early. `monalisa` (or `monalisa gui`) opens an egui window that draws every monitor as a box on a grid at its real position. You can drag boxes (they snap to neighbouring edges; Shift disables snapping). Dropping a box applies the layout to Hyprland and saves it to `~/.config/hypr/monalisa.lua` straight away, unless screens overlap. Undo restores the previous layout. `monalisa list` prints positions and adjacency as text, and `monalisa save` writes the live layout to `monalisa.lua`. A side panel manages wallpapers through awww: choose "All screens" or one screen (or click a screen on the canvas), then click an image from a folder gallery (default `~/Pictures/Wallpapers`, remembered between runs). Each screen's current wallpaper is drawn inside its box on the canvas. Update this file as modules are added.

## Architecture

- `src/hyprland.rs`: IPC only. Talks to `.socket.sock` directly with `std::os::unix::net::UnixStream` (it does not shell out to `hyprctl`). `monitors()` sends `j/monitors all`; `eval()` runs Lua and treats any reply other than `ok` as an error.
- `src/monitor.rs`: `Monitor` (serde model of the monitor JSON, unknown fields ignored), its logical size and `Rect`, `occupies_layout()` (false for disabled and mirrored monitors), and `lua_rule_at()` which builds the `hl.monitor({...})` call that moves it.
- `src/layout.rs`: pure geometry: `Rect`, `Side`, `adjacencies()` (pairs that share part of an edge, with the offset along that edge), `overlaps()`, `bounds()`, `snap()` and `normalizing_shift()` (Apply shifts the layout so its top-left is 0,0). It has no Hyprland dependency, so put new geometry logic here and unit-test it.
- `src/config.rs`: persistence. monalisa owns `$XDG_CONFIG_HOME/hypr/monalisa.lua` (one `hl.monitor({...})` line per screen, identified by `desc:<description>`) and regenerates it on every save, keeping lines for screens that aren't connected right now. It never edits the user's `hyprland.lua`, except to append the import (`package.loaded["monalisa"] = nil` + `require("monalisa")`) once, if it's missing. The import goes last because Hyprland uses the last matching monitor rule (`CMonitorRuleManager::get` iterates in reverse; `add` replaces a rule with the same name), so monalisa's rules override the user's own `hl.monitor` calls. After the first wallpaper is set, the file also contains an `hl.on("hyprland.start", ...)` block that starts `awww-daemon` and runs `awww restore` once it answers. The block is regenerated from a marker comment, so position saves keep it. Test against a copy with `XDG_CONFIG_HOME=<dir> monalisa save`, never against the real config.
- `src/awww.rs`: wrapper around the `awww` CLI (shells out; awww has no library). awww is the source of truth for wallpapers: `query()` parses `awww query --json` (an object mapping namespace to a list of `{name, displaying: {image|color}}`), `set_image()` runs `awww img <path> [--outputs a,b]` and starts `awww-daemon` first if needed (in its own process group so it outlives monalisa). monalisa stores no wallpaper state of its own.
- `src/wallpaper.rs`: finding images on disk (`list_images`, `default_folder`, `expand_home`).
- `src/gui/`: eframe/egui 0.38 app. egui 0.38 uses `App::ui(&mut self, ui, frame)` and `egui::Panel::top/bottom/right(..).show(ui, ..)`, so check the 0.38 API before copying older egui examples.
  - `mod.rs`: `run()`, the shared `Status` line, toolbar, panel layout, and persistence of the wallpaper folder (eframe `persistence` feature).
  - `layout_view.rs`: `LayoutEditor`: the canvas, dragging/snapping, commit (apply + save) and undo. The view is frozen while dragging so the canvas doesn't rescale under the pointer. Commit runs after drawing, because it re-reads the monitors.
  - `wallpaper_panel.rs`: `WallpaperPanel`: target selection, folder field, gallery. Setting a wallpaper runs on a background thread (awww decodes the image client-side, and may need to start the daemon), then enables the wallpaper autostart in `monalisa.lua`.
  - `thumbnails.rs`: decodes thumbnails on a worker thread with the `image` crate and uploads them as textures; `cover_uv()` crops like awww's default `--resize crop`.
- `src/main.rs`: argument handling (`gui` default, `list`, `save`) and the text report.

## Commands

Rust edition 2024 (MSRV 1.95, set by egui/eframe 0.38), single binary crate. User-facing documentation is in README.md; keep it in sync when behaviour or the files monalisa writes change.

```sh
cargo build                  # debug build
cargo run -- <args>          # run the binary
cargo test                   # all tests
cargo test <name_substring>  # run a single test or a group of tests
cargo clippy --all-targets   # lint
cargo fmt                    # format
```

## Hyprland integration notes

Development machine runs Hyprland 0.57.x, so `hyprctl` is available for manual checks.

- Read monitor state: `hyprctl monitors -j` (add `all` to include disabled monitors). It returns JSON with name, description, resolution, refresh rate, position (`x`, `y`), scale and transform.
- Hyprland 0.57 uses a Lua config (`~/.config/hypr/hyprland.lua`; the config dir is on Lua's `package.path`, so `require("x")` loads `~/.config/hypr/x.lua`; monitors declared with `hl.monitor({ output = ..., mode = ..., position = ..., scale = ... })`). `hyprctl keyword monitor ...` is gone: it answers `unknown request`, and `hyprctl dispatch` expects Lua too.
- Apply a monitor rule at runtime: `hyprctl eval 'hl.monitor({ output = "eDP-1", mode = "1366x768@60.06", position = "1920x432", scale = 1, transform = 0 })'` (over the socket: `eval <lua>`). It replies `ok`, or an `error: ...` string; unknown fields are rejected. Runtime changes are lost when Hyprland reloads its config, so anything meant to persist has to be written to the Hyprland config. Auto-reload is on (`misc:disable_autoreload` false), so writing the config also makes Hyprland reload it.
- IPC sockets live in `$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/`: `.socket.sock` takes commands (what `hyprctl` uses), and `.socket2.sock` streams events such as `monitoradded>>` / `monitorremoved>>`, which are useful for reacting to hotplug.
- Monitor positions are in layout (logical) pixels, so a scaled monitor's footprint is its resolution divided by its scale (and with width and height swapped for 90°/270° transforms). Keep this in mind when computing adjacent positions.
- Code that talks to Hyprland needs a running Hyprland session (`HYPRLAND_INSTANCE_SIGNATURE` set). Keep layout and geometry logic separate from IPC so it can be unit-tested without one.

## CI and releases

- `.github/workflows/ci.yml`: fmt, clippy and tests on stable with warnings denied, plus `cargo check` on the MSRV (1.95). Keep `rust-version` in `Cargo.toml` and the MSRV job in sync.
- `.github/workflows/release.yml`: on a `v*` tag (which must equal `Cargo.toml`'s version), builds x86_64 and aarch64 Linux archives (binary, README, LICENSE, `packaging/monalisa.desktop`) and an Arch package from `packaging/arch/PKGBUILD` (built with makepkg in an `archlinux:base-devel` container; the PKGBUILD is a `-bin` recipe that repackages the x86_64 archive and works for the AUR as is), then publishes them with `SHA256SUMS`. Running it by hand builds everything as artifacts without publishing. Release steps are in README.md.
- The Arch package's `depends` reflect what the binary loads: it links only glibc and libgcc, and dlopens Wayland, xkbcommon and EGL/Vulkan. Re-check with `ldd` and `strings` if the GUI stack changes.
