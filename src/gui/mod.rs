//! The monalisa window: the screen layout canvas in the middle and the
//! wallpaper panel on the right.

mod layout_view;
mod thumbnails;
mod wallpaper_panel;

use eframe::egui;

use layout_view::{CanvasClick, CanvasContext, LayoutEditor};
use wallpaper_panel::{Target, WallpaperPanel};

/// Key under which the wallpaper folder is remembered between runs.
const FOLDER_KEY: &str = "wallpaper_folder";

pub fn run() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("monalisa")
            .with_app_id("monalisa")
            .with_inner_size([1200.0, 700.0])
            .with_min_inner_size([640.0, 400.0]),
        ..Default::default()
    };
    eframe::run_native(
        "monalisa",
        options,
        Box::new(|cc| {
            let folder = cc.storage.and_then(|s| s.get_string(FOLDER_KEY));
            Ok(Box::new(App::new(&cc.egui_ctx, folder)))
        }),
    )
}

/// The message shown in the toolbar.
pub enum Status {
    None,
    Info(String),
    Error(String),
}

struct App {
    layout: LayoutEditor,
    wallpapers: WallpaperPanel,
    status: Status,
}

impl App {
    fn new(ctx: &egui::Context, folder: Option<String>) -> Self {
        let mut status = Status::None;
        let layout = LayoutEditor::load(&mut status);
        Self {
            layout,
            wallpapers: WallpaperPanel::new(ctx, folder),
            status,
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui
                .button("Reload")
                .on_hover_text("Re-read screens from Hyprland and wallpapers from awww")
                .clicked()
            {
                self.status = Status::None;
                self.layout.reload(&mut self.status);
                self.wallpapers.refresh();
            }
            let undo = ui
                .add_enabled(self.layout.can_undo(), egui::Button::new("Undo"))
                .on_hover_text("Restore the layout before the last move (applied and saved)");
            if undo.clicked() {
                self.layout.undo(&mut self.status);
            }
            if ui
                .add_enabled(self.layout.is_dirty(), egui::Button::new("Reset"))
                .on_hover_text("Discard the move that hasn't been applied")
                .clicked()
            {
                self.layout.reset();
                self.status = Status::None;
            }
            ui.separator();
            match &self.status {
                Status::None => {
                    ui.weak(
                        "Drag a screen to move it (Shift: no snapping). Click a screen, \
                         then a wallpaper on the right to set it.",
                    );
                }
                Status::Info(msg) => {
                    ui.label(msg);
                }
                Status::Error(msg) => {
                    ui.colored_label(ui.visuals().error_fg_color, msg);
                }
            }
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.wallpapers.poll(ui.ctx(), &mut self.status);
        let screens = self.layout.screen_names();

        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.add_space(4.0);
            self.toolbar(ui);
            ui.add_space(4.0);
        });
        egui::Panel::bottom("footer").show(ui, |ui| {
            ui.add_space(2.0);
            self.layout.footer(ui);
            ui.add_space(2.0);
        });
        egui::Panel::right("wallpapers")
            .resizable(true)
            .default_size(340.0)
            .min_size(280.0)
            .show(ui, |ui| {
                ui.add_space(6.0);
                self.wallpapers.ui(ui, &screens);
            });
        egui::CentralPanel::default().show(ui, |ui| {
            let textures = self.wallpapers.screen_textures(&screens);
            let selected = match &self.wallpapers.target {
                Target::Screen(name) => Some(name.as_str()),
                Target::All => None,
            };
            let click = self.layout.canvas(
                ui,
                &CanvasContext {
                    wallpapers: &textures,
                    selected,
                },
            );
            match click {
                Some(CanvasClick::Screen(name)) => self.wallpapers.target = Target::Screen(name),
                Some(CanvasClick::Background) => self.wallpapers.target = Target::All,
                None => {}
            }
        });
        self.layout.commit_if_dropped(&mut self.status);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        storage.set_string(FOLDER_KEY, self.wallpapers.folder().to_string());
    }
}
