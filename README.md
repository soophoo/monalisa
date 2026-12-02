# monalisa

[![CI](https://github.com/soophoo/monalisa/actions/workflows/ci.yml/badge.svg)](https://github.com/soophoo/monalisa/actions/workflows/ci.yml)

A screen manager for the [Hyprland](https://hypr.land) Wayland compositor. It shows your monitors on a grid where you can drag them into place, and it sets wallpapers on all screens at once or on each screen separately.

- **Layout:** every connected screen is drawn at its real position and size (scale and rotation included). Drag a screen and it snaps to its neighbours' edges. When you drop it, the new layout is applied immediately and saved, so it survives a reload or a reboot.
- **Wallpapers:** pick images from a folder gallery and apply them to all screens or to one screen. Each screen's current wallpaper is drawn inside its box on the grid. Wallpapers come back at login.
- **Your config stays yours:** monalisa writes its own file, `~/.config/hypr/monalisa.lua`, and only adds an import to `hyprland.lua`. See [How monalisa changes your config](#how-monalisa-changes-your-config).

## Requirements

- **Hyprland 0.57 or newer** with the Lua config (`~/.config/hypr/hyprland.lua`). monalisa talks to Hyprland over its IPC socket, so it must run inside a Hyprland session.
- **Rust 1.95 or newer** to build it (required by egui/eframe 0.38).
- **[awww](https://codeberg.org/LGFae/awww)** (formerly swww) for wallpapers. Optional: without it, the layout editor works and the wallpaper panel tells you how to install it. On Arch:

  ```sh
  sudo pacman -S awww
  ```

## Install

Prebuilt files are attached to each [GitHub release](https://github.com/soophoo/monalisa/releases).

### Arch Linux

Download `monalisa-bin-<version>-1-x86_64.pkg.tar.zst` from the latest release and install it with pacman:

```sh
sudo pacman -U monalisa-bin-*-x86_64.pkg.tar.zst
```

The package installs `/usr/bin/monalisa` and a desktop entry, so monalisa also shows up in app launchers. It depends on `hyprland`, `wayland`, `libxkbcommon` and `libglvnd`. `awww` (wallpapers) and `vulkan-icd-loader` are optional. The PKGBUILD is in [`packaging/arch`](packaging/arch/PKGBUILD) and attached to each release.

### Other Linux distributions

Download `monalisa-<version>-<arch>-unknown-linux-gnu.tar.gz` for x86_64 or aarch64, check it against `SHA256SUMS`, and put the binary on your `PATH`:

```sh
sha256sum --check --ignore-missing SHA256SUMS
tar -xzf monalisa-*-x86_64-unknown-linux-gnu.tar.gz
install -Dm755 monalisa-*/monalisa ~/.local/bin/monalisa
```

The binaries are built on GitHub's Ubuntu runners, so they need a reasonably recent glibc.

### From source

```sh
git clone https://github.com/soophoo/monalisa.git
cd monalisa
cargo install --path .
```

This puts the `monalisa` binary in `~/.cargo/bin`. Make sure that directory is on your `PATH`.

## Usage

```text
monalisa         open the window (same as `monalisa gui`)
monalisa list    print monitor positions and how they touch
monalisa save    write the current monitor positions to ~/.config/hypr/monalisa.lua
monalisa --help  show this help
```

### Arranging screens

1. Run `monalisa`. Each screen is a box on the grid, labelled with its name, model, mode, position and scale. The focused screen is marked "focused".
2. Drag a screen. It snaps to the edges of the other screens, either flush beside them or lined up with their top, bottom or sides. Hold **Shift** while dragging to place it without snapping.
3. Drop it. monalisa applies the new layout to Hyprland and saves it to `monalisa.lua`. It also shifts the whole layout so its top-left corner is at `0,0`, because some XWayland apps mishandle negative positions.

Toolbar buttons:

| Button | What it does |
|---|---|
| **Reload** | Re-reads the screens from Hyprland and the wallpapers from awww. |
| **Undo** | Restores the layout before your last move, and saves it. You can undo several moves. |
| **Reset** | Discards a move that wasn't applied (see overlaps below). |

Warnings appear in the bottom bar:

- **Overlapping screens** get a red border. Nothing is applied until you move them apart.
- **A screen that doesn't touch any other** is flagged, because the mouse cursor can't reach it.
- **Disabled and mirrored screens** are listed there instead of being drawn.

`monalisa list` prints the same information as text, for example:

```text
Layout:
  HDMI-A-1 is above eDP-1 (offset -66)
```

The offset is how far the second screen is shifted along the shared edge, in layout pixels.

### Setting wallpapers

The panel on the right manages wallpapers.

1. **Choose the target:** "All screens" or a single screen. You can also click a screen on the grid to select it (it gets a highlighted border); clicking the empty grid goes back to "All screens".
2. **Click an image** in the gallery. awww fades it in.

Details:

- **Folder:** the gallery shows images directly inside `~/Pictures/Wallpapers` (not subfolders). Type another folder in the field and press **Rescan**; the folder is remembered between runs.
- **Formats:** PNG, JPEG, WebP, GIF, BMP and TIFF get thumbnails. AVIF files are listed but shown as "can't preview".
- **What's showing where:** the image on the selected target has a highlighted border. Hovering a thumbnail lists the screens currently showing it.
- **The daemon:** if `awww-daemon` isn't running, monalisa starts it when you pick a wallpaper. It keeps running after you close monalisa.
- **At login:** awww remembers the last image on each screen, and monalisa adds a startup block (below) that brings them back.

## How monalisa changes your config

monalisa never rewrites `hyprland.lua`. It owns one file, `~/.config/hypr/monalisa.lua` (`$XDG_CONFIG_HOME` is respected), and regenerates it on every save:

```lua
-- Generated by monalisa. Edits are overwritten on the next save.
-- Imported from hyprland.lua with require("monalisa").

hl.monitor({ output = "desc:BOE 0x0757", mode = "1366x768@60.06", position = "66x1200", scale = 1, transform = 0 })
hl.monitor({ output = "desc:Dell Inc. DELL U2415 7MT0184S045L", mode = "1920x1200@59.95", position = "0x0", scale = 1, transform = 0 })
```

- **Matching screens:** screens are identified by their description (`desc:`), so a screen keeps its position if you plug it into a different port.
- **Disconnected screens are kept.** Saving with only the laptop connected doesn't erase where your desk monitor goes.
- **Wallpaper autostart:** after you set your first wallpaper, the file also gets this block. It starts the awww daemon when Hyprland starts and restores each screen's last wallpaper:

  ```lua
  hl.on("hyprland.start", function()
      hl.exec_cmd("awww-daemon")
      hl.exec_cmd("sh -c 'for i in $(seq 50); do awww query >/dev/null 2>&1 && exec awww restore; sleep 0.1; done'")
  end)
  ```

The first save appends this import to the end of `hyprland.lua`, if it isn't already there. It is the only change monalisa makes to that file:

```lua
-- Monitor layout managed by monalisa. Keep this last: Hyprland uses the
-- last matching monitor rule, so these override the rules above.
package.loaded["monalisa"] = nil
require("monalisa")
```

- **Keep the import last.** When several monitor rules match a screen, Hyprland uses the last one. With the import at the end, monalisa's rules win over any `hl.monitor` calls earlier in your config.
- **Your old monitor rules become redundant.** You can delete your own `hl.monitor` blocks for screens monalisa manages. Keep a catch-all rule (`output = ""`) for screens you haven't arranged yet.
- **Reloads re-read the file.** The `package.loaded` line makes Hyprland read `monalisa.lua` again on every config reload.

### Removing monalisa

1. Delete the import lines from the end of `hyprland.lua`.
2. Delete `~/.config/hypr/monalisa.lua`.
3. Put your own `hl.monitor` rules back if you removed them.
4. Run `awww kill` to stop the wallpaper daemon.
5. Optionally delete `~/.local/share/monalisa`, which only holds window settings such as the wallpaper folder.

## Troubleshooting

- **"HYPRLAND_INSTANCE_SIGNATURE is not set"**: monalisa was started outside a Hyprland session, for example over SSH or from a TTY. Run it from a terminal inside Hyprland.
- **"awww is not installed"**: install awww (see [Requirements](#requirements)), then click **Check again** in the panel.
- **The layout jumps back after a reload**: check that the import is the last thing in `hyprland.lua`, and that `hyprctl configerrors` is empty.
- **Wallpapers don't come back after login**: check that `monalisa.lua` contains the `hl.on("hyprland.start", ...)` block. If it doesn't, set any wallpaper once to add it. awww 0.12 stores its cache per version, so after an awww upgrade, set each wallpaper again.

## Development

```sh
cargo run                    # open the window
cargo run -- list            # text report
cargo test                   # unit tests (no Hyprland session needed)
cargo clippy --all-targets   # lint
cargo fmt                    # format
```

Layout geometry, config generation and awww output parsing are pure functions with unit tests. Only `src/hyprland.rs` and `src/awww.rs` talk to the outside world.

To try config changes without touching your real config, point monalisa at a copy:

```sh
mkdir -p /tmp/hypr-test/hypr && cp ~/.config/hypr/hyprland.lua /tmp/hypr-test/hypr/
XDG_CONFIG_HOME=/tmp/hypr-test cargo run -- save
```

### Releasing

1. Bump `version` in `Cargo.toml` (and `pkgver` in `packaging/arch/PKGBUILD`), then commit.
2. Tag the commit and push the tag:

   ```sh
   git tag v0.2.0 && git push origin v0.2.0
   ```

The [release workflow](.github/workflows/release.yml) checks that the tag matches `Cargo.toml`. It then builds the x86_64 and aarch64 archives and the Arch package, and publishes them with `SHA256SUMS` as a GitHub release. To try it without publishing, run the workflow by hand from the Actions tab: the files are kept as build artifacts and no release is created.

[AGENTS.md](AGENTS.md) describes the architecture module by module, and the Hyprland details the code relies on.

## License

MIT. See [LICENSE](LICENSE).
