# AGENTS.md

This file provides guidance to AI coding agents (Claude Code, Codex, etc.) when working with code in this repository.

## Project

`monalisa` is a screen (monitor) manager for the Hyprland Wayland compositor: it manages the position and layout of connected displays.

Status: early. `monalisa` (or `monalisa gui`) opens an egui window that draws every monitor as a box on a grid at its real position. You can drag boxes (they snap to neighbouring edges; Shift disables snapping). Dropping a box applies the layout to Hyprland and saves it to `~/.config/hypr/monalisa.lua` straight away, unless screens overlap. Undo restores the previous layout. `monalisa list` prints positions and adjacency as text, and `monalisa save` writes the live layout to `monalisa.lua`. Update this file as modules are added.

## Architecture

- `src/hyprland.rs`: IPC only. Talks to `.socket.sock` directly with `std::os::unix::net::UnixStream` (it does not shell out to `hyprctl`). `monitors()` sends `j/monitors all`; `eval()` runs Lua and treats any reply other than `ok` as an error.
- `src/monitor.rs`: `Monitor` (serde model of the monitor JSON, unknown fields ignored), its logical size and `Rect`, `occupies_layout()` (false for disabled and mirrored monitors), and `lua_rule_at()` which builds the `hl.monitor({...})` call that moves it.
- `src/layout.rs`: pure geometry: `Rect`, `Side`, `adjacencies()` (pairs that share part of an edge, with the offset along that edge), `overlaps()`, `bounds()`, `snap()` and `normalizing_shift()` (Apply shifts the layout so its top-left is 0,0). It has no Hyprland dependency, so put new geometry logic here and unit-test it.
- `src/config.rs`: persistence. monalisa owns `$XDG_CONFIG_HOME/hypr/monalisa.lua` (one `hl.monitor({...})` line per screen, identified by `desc:<description>`) and regenerates it on every save, keeping lines for screens that aren't connected right now. It never edits the user's `hyprland.lua`, except to append the import (`package.loaded["monalisa"] = nil` + `require("monalisa")`) once, if it's missing. The import goes last because Hyprland uses the last matching monitor rule (`CMonitorRuleManager::get` iterates in reverse; `add` replaces a rule with the same name), so monalisa's rules override the user's own `hl.monitor` calls. Test against a copy with `XDG_CONFIG_HOME=<dir> monalisa save`, never against the real config.
- `src/gui.rs`: eframe/egui 0.38 app. egui 0.38 uses `App::ui(&mut self, ui, frame)` and `egui::Panel::top/bottom(..).show(ui, ..)`, so check the 0.38 API before copying older egui examples. The view is frozen while dragging so the canvas doesn't rescale under the pointer.
- `src/main.rs`: argument handling (`gui` default, `list`, `save`) and the text report.

## Commands

Rust edition 2024, single binary crate.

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
