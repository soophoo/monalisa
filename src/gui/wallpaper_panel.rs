//! Side panel for wallpapers: pick a target (all screens or one), browse a
//! folder of images, click one to set it through awww.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};

use eframe::egui::{self, Color32, Sense, Stroke, StrokeKind, TextureId, Vec2};

use super::Status;
use super::thumbnails::{Thumbnails, cover_uv};
use crate::awww;
use crate::config;
use crate::wallpaper;

/// Gallery tiles are 16:10, at least this wide.
const MIN_TILE_WIDTH: f32 = 120.0;
const TILE_SPACING: f32 = 6.0;

/// Which screens a clicked wallpaper is applied to.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    All,
    Screen(String),
}

enum Daemon {
    NotInstalled,
    /// Installed, but `awww query` fails: it is started on first use.
    Stopped,
    Running,
}

pub struct WallpaperPanel {
    pub target: Target,
    /// Folder as typed in the text field.
    folder: String,
    images: Vec<PathBuf>,
    folder_error: Option<String>,
    thumbnails: Thumbnails,
    /// Image each screen shows, by output name, according to awww.
    current: HashMap<String, PathBuf>,
    daemon: Daemon,
    /// A wallpaper being applied in the background; yields the status line.
    applying: Option<JoinHandle<Status>>,
}

impl WallpaperPanel {
    pub fn new(ctx: &egui::Context, folder: Option<String>) -> Self {
        let folder =
            folder.unwrap_or_else(|| wallpaper::default_folder().to_string_lossy().into_owned());
        let mut panel = Self {
            target: Target::All,
            folder,
            images: Vec::new(),
            folder_error: None,
            thumbnails: Thumbnails::new(ctx),
            current: HashMap::new(),
            daemon: Daemon::Stopped,
            applying: None,
        };
        panel.rescan();
        panel.refresh();
        panel
    }

    /// The folder to remember between runs.
    pub fn folder(&self) -> &str {
        &self.folder
    }

    /// Re-read which image each screen shows.
    pub fn refresh(&mut self) {
        if !awww::installed() {
            self.daemon = Daemon::NotInstalled;
            self.current.clear();
            return;
        }
        match awww::query() {
            Ok(outputs) => {
                self.daemon = Daemon::Running;
                self.current = outputs
                    .into_iter()
                    .filter_map(|o| Some((o.name, o.image?)))
                    .collect();
            }
            Err(_) => {
                self.daemon = Daemon::Stopped;
                self.current.clear();
            }
        }
    }

    fn rescan(&mut self) {
        let dir = wallpaper::expand_home(self.folder.trim());
        match wallpaper::list_images(&dir) {
            Ok(images) => {
                self.folder_error = images
                    .is_empty()
                    .then(|| format!("No images in {}", dir.display()));
                self.images = images;
            }
            Err(e) => {
                self.images.clear();
                self.folder_error = Some(format!("{}: {e}", dir.display()));
            }
        }
    }

    /// Thumbnails of the wallpaper each screen shows, for the layout canvas.
    pub fn screen_textures(&mut self, screens: &[String]) -> HashMap<String, (TextureId, Vec2)> {
        let mut textures = HashMap::new();
        for screen in screens {
            if let Some(path) = self.current.get(screen).cloned()
                && let Some(texture) = self.thumbnails.get(&path)
            {
                textures.insert(screen.clone(), (texture.id(), texture.resolution_vec2()));
            }
        }
        textures
    }

    /// Per-frame housekeeping: upload finished thumbnails and pick up the
    /// result of a wallpaper being applied.
    pub fn poll(&mut self, ctx: &egui::Context, status: &mut Status) {
        self.thumbnails.poll(ctx);
        if self.applying.as_ref().is_some_and(JoinHandle::is_finished) {
            let job = self.applying.take().expect("checked above");
            *status = job
                .join()
                .unwrap_or_else(|_| Status::Error("Setting the wallpaper crashed".into()));
            self.refresh();
        }
    }

    fn apply(&mut self, image: PathBuf, ctx: &egui::Context) {
        let (outputs, label) = match &self.target {
            Target::All => (Vec::new(), "all screens".to_string()),
            Target::Screen(name) => (vec![name.clone()], name.clone()),
        };
        let ctx = ctx.clone();
        self.applying = Some(thread::spawn(move || {
            let status = set_wallpaper(&image, &outputs, &label);
            ctx.request_repaint();
            status
        }));
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, screens: &[String]) {
        ui.heading("Wallpaper");
        ui.add_space(4.0);

        match self.daemon {
            Daemon::NotInstalled => {
                ui.colored_label(ui.visuals().warn_fg_color, "awww is not installed.");
                ui.label("Install it with:");
                ui.code("sudo pacman -S awww");
                if ui.button("Check again").clicked() {
                    self.refresh();
                }
                return;
            }
            Daemon::Stopped => {
                ui.weak("The awww daemon isn't running; it starts when you pick a wallpaper.");
            }
            Daemon::Running => {}
        }

        ui.label("Apply to:");
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.target, Target::All, "All screens");
            for screen in screens {
                ui.selectable_value(&mut self.target, Target::Screen(screen.clone()), screen);
            }
        });
        if let Target::Screen(name) = &self.target
            && !screens.contains(name)
        {
            self.target = Target::All;
        }
        ui.weak("Tip: click a screen on the left to select it.");
        ui.add_space(6.0);

        ui.label("Folder:");
        ui.horizontal(|ui| {
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.folder)
                    .desired_width(ui.available_width() - 70.0),
            );
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("Rescan").clicked() || entered {
                self.rescan();
            }
        });
        if let Some(error) = &self.folder_error {
            ui.colored_label(ui.visuals().warn_fg_color, error);
        }
        ui.separator();

        if self.applying.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Setting wallpaper…");
            });
        }
        self.gallery(ui);
    }

    fn gallery(&mut self, ui: &mut egui::Ui) {
        let busy = self.applying.is_some();
        let mut clicked = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let width = ui.available_width();
                let columns = ((width + TILE_SPACING) / (MIN_TILE_WIDTH + TILE_SPACING))
                    .floor()
                    .max(1.0);
                let tile_w = (width - TILE_SPACING * (columns - 1.0)) / columns;
                let tile = Vec2::new(tile_w, tile_w * 10.0 / 16.0);
                ui.spacing_mut().item_spacing = Vec2::splat(TILE_SPACING);
                let images = self.images.clone();
                for row in images.chunks(columns as usize) {
                    ui.horizontal(|ui| {
                        for path in row {
                            if self.tile(ui, path, tile, busy).clicked() {
                                clicked = Some(path.clone());
                            }
                        }
                    });
                }
            });
        if let Some(path) = clicked {
            self.apply(path, ui.ctx());
        }
    }

    fn tile(&mut self, ui: &mut egui::Ui, path: &Path, size: Vec2, busy: bool) -> egui::Response {
        let sense = if busy { Sense::hover() } else { Sense::click() };
        let (rect, response) = ui.allocate_exact_size(size, sense);
        if !ui.is_rect_visible(rect) {
            return response;
        }
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
        match self.thumbnails.get(path) {
            Some(texture) => {
                painter.image(
                    texture.id(),
                    rect,
                    cover_uv(texture.resolution_vec2(), size),
                    Color32::WHITE,
                );
            }
            None => {
                painter.rect_filled(rect, 4.0, visuals.faint_bg_color);
                let label = if self.thumbnails.failed(path) {
                    "can't preview"
                } else {
                    "…"
                };
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    label,
                    egui::FontId::proportional(12.0),
                    visuals.weak_text_color(),
                );
            }
        }

        let showing_on: Vec<&str> = self
            .current
            .iter()
            .filter(|(_, image)| image.as_path() == path)
            .map(|(screen, _)| screen.as_str())
            .collect();
        let on_target = match &self.target {
            Target::All => !showing_on.is_empty() && showing_on.len() == self.current.len(),
            Target::Screen(name) => showing_on.contains(&name.as_str()),
        };
        let stroke = if on_target {
            Stroke::new(3.0, visuals.selection.stroke.color)
        } else if response.hovered() {
            visuals.widgets.hovered.bg_stroke
        } else if !showing_on.is_empty() {
            Stroke::new(1.5, visuals.selection.stroke.color.gamma_multiply(0.6))
        } else {
            Stroke::NONE
        };
        painter.rect_stroke(rect, 4.0, stroke, StrokeKind::Inside);

        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut showing_on = showing_on;
        showing_on.sort_unstable();
        let tooltip = if showing_on.is_empty() {
            name
        } else {
            format!("{name}\nShowing on: {}", showing_on.join(", "))
        };
        response.on_hover_text(tooltip)
    }
}

/// Runs on a background thread: set the image, then make sure monalisa.lua
/// brings it back at login.
fn set_wallpaper(image: &Path, outputs: &[String], label: &str) -> Status {
    if let Err(e) = awww::set_image(image, outputs) {
        return Status::Error(e.to_string());
    }
    let name = image
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    match config::enable_wallpaper_autostart() {
        Ok(saved) => Status::Info(match saved.import_added {
            Some(main) => format!("Set {name} on {label} (import added to {})", main.display()),
            None => format!("Set {name} on {label}"),
        }),
        Err(e) => Status::Error(format!(
            "Set {name} on {label}, but couldn't update monalisa.lua, so it won't come back at login: {e}"
        )),
    }
}
