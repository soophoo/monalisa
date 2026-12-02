mod awww;
mod config;
mod gui;
mod hyprland;
mod layout;
mod monitor;
mod wallpaper;

use std::process::ExitCode;

use monitor::Monitor;

const USAGE: &str = "usage: monalisa [gui | list | save]

  gui   open the graphical layout editor (default); dropped screens are
        applied and saved to ~/.config/hypr/monalisa.lua
  list  print monitor positions and how they touch
  save  write the current monitor positions to ~/.config/hypr/monalisa.lua
        (and import it from hyprland.lua if it isn't yet)";

fn main() -> ExitCode {
    let result = match std::env::args().nth(1).as_deref() {
        None | Some("gui") => gui::run().map_err(|e| e.to_string()),
        Some("list") => hyprland::monitors()
            .map(|monitors| print_report(&monitors))
            .map_err(|e| e.to_string()),
        Some("save") => save_current(),
        Some("-h" | "--help" | "help") => {
            println!("{USAGE}");
            Ok(())
        }
        Some(other) => Err(format!("unknown command `{other}`\n{USAGE}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("monalisa: {e}");
            ExitCode::FAILURE
        }
    }
}

fn print_report(monitors: &[Monitor]) {
    println!("Monitors:");
    for m in monitors {
        let rect = m.rect();
        let mut status = Vec::new();
        if m.focused {
            status.push("focused".to_string());
        }
        if m.disabled {
            status.push("disabled".to_string());
        }
        if m.mirror_of != "none" {
            status.push(format!("mirrors {}", m.mirror_of));
        }
        let status = if status.is_empty() {
            String::new()
        } else {
            format!("  [{}]", status.join(", "))
        };
        println!(
            "  {:<10} {}x{}@{:.2}Hz  at {},{}  scale {}  transform {}  -> {}x{} logical  ({}){}",
            m.name,
            m.width,
            m.height,
            m.refresh_rate,
            rect.x,
            rect.y,
            m.scale,
            m.transform,
            rect.w,
            rect.h,
            m.description,
            status,
        );
    }

    let active: Vec<&Monitor> = monitors.iter().filter(|m| m.occupies_layout()).collect();
    let rects: Vec<_> = active.iter().map(|m| m.rect()).collect();

    println!("\nLayout:");
    let adjacencies = layout::adjacencies(&rects);
    for a in &adjacencies {
        println!(
            "  {} is {} {} (offset {})",
            active[a.other].name, a.side, active[a.base].name, a.offset
        );
    }
    for (i, m) in active.iter().enumerate() {
        let connected = adjacencies.iter().any(|a| a.base == i || a.other == i);
        if !connected && active.len() > 1 {
            println!("  {} does not touch any other monitor", m.name);
        }
    }
    for (i, j) in layout::overlaps(&rects) {
        println!("  warning: {} overlaps {}", active[i].name, active[j].name);
    }
}

/// Persist the layout Hyprland is currently using into its config file.
fn save_current() -> Result<(), String> {
    let monitors = hyprland::monitors().map_err(|e| e.to_string())?;
    let placements: Vec<(&Monitor, (i32, i32))> = monitors
        .iter()
        .filter(|m| m.occupies_layout())
        .map(|m| (m, (m.x, m.y)))
        .collect();
    let saved = config::save(&placements).map_err(|e| e.to_string())?;
    if saved.changed {
        println!("Saved the current layout to {}", saved.path.display());
    } else {
        println!(
            "{} already matches the current layout",
            saved.path.display()
        );
    }
    if let Some(main) = saved.import_added {
        println!(
            "Added `require(\"monalisa\")` at the end of {}",
            main.display()
        );
    }
    Ok(())
}
