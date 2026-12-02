//! The layout canvas: every screen drawn as a box on a grid at its real
//! position, showing its current wallpaper. Boxes can be dragged (snapping to
//! neighbours) and clicked to select them; dropping one applies the layout to
//! Hyprland and saves it to monalisa.lua.

use std::collections::HashMap;

use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Pos2, Sense, Stroke, StrokeKind, TextureId, Vec2,
};

use super::Status;
use super::thumbnails::cover_uv;
use crate::config;
use crate::hyprland;
use crate::layout::{self, Rect};
use crate::monitor::Monitor;

/// Empty space kept around the layout inside the canvas, in screen points.
const MARGIN: f32 = 32.0;
/// How close (in screen points) an edge must be dragged to another to snap.
const SNAP_DISTANCE: f32 = 12.0;
/// Grid spacings to pick from, in layout pixels.
const GRID_STEPS: [i32; 8] = [50, 100, 250, 500, 1000, 2500, 5000, 10000];
/// Minimum on-screen distance between grid lines, in screen points.
const MIN_GRID_SPACING: f32 = 24.0;

/// Maps layout pixels to screen points: the layout's bounding box is scaled to
/// fit the canvas and centred in it.
#[derive(Debug, Clone, Copy)]
struct View {
    canvas: egui::Rect,
    /// Layout point drawn at the centre of the canvas.
    center: (f32, f32),
    /// Screen points per layout pixel.
    scale: f32,
}

impl View {
    fn fit(canvas: egui::Rect, bounds: Rect) -> Self {
        let avail = (canvas.size() - Vec2::splat(2.0 * MARGIN)).max(Vec2::splat(1.0));
        let scale = (avail.x / bounds.w.max(1) as f32).min(avail.y / bounds.h.max(1) as f32);
        let center = (
            bounds.x as f32 + bounds.w as f32 / 2.0,
            bounds.y as f32 + bounds.h as f32 / 2.0,
        );
        Self {
            canvas,
            center,
            scale,
        }
    }

    fn to_screen(self, x: f32, y: f32) -> Pos2 {
        self.canvas.center() + Vec2::new(x - self.center.0, y - self.center.1) * self.scale
    }

    fn to_layout(self, p: Pos2) -> (f32, f32) {
        let d = (p - self.canvas.center()) / self.scale;
        (self.center.0 + d.x, self.center.1 + d.y)
    }

    fn rect_to_screen(self, r: Rect) -> egui::Rect {
        egui::Rect::from_min_max(
            self.to_screen(r.x as f32, r.y as f32),
            self.to_screen(r.right() as f32, r.bottom() as f32),
        )
    }
}

/// A monitor being dragged. `grab` is where the pointer holds it, relative to
/// its top-left corner in layout pixels, so it doesn't jump on drag start.
struct Drag {
    index: usize,
    grab: (f32, f32),
    /// The view is frozen while dragging so the canvas doesn't rescale under
    /// the pointer as the bounding box changes.
    view: View,
}

/// What the canvas needs from the rest of the app to draw a frame.
pub struct CanvasContext<'a> {
    /// Thumbnail texture and its pixel size, by output name.
    pub wallpapers: &'a HashMap<String, (TextureId, Vec2)>,
    /// Output name of the screen selected in the wallpaper panel.
    pub selected: Option<&'a str>,
}

/// A click on the canvas.
pub enum CanvasClick {
    Screen(String),
    Background,
}

pub struct LayoutEditor {
    /// Monitors as last read from Hyprland.
    monitors: Vec<Monitor>,
    /// Edited positions, parallel to `monitors`.
    positions: Vec<(i32, i32)>,
    drag: Option<Drag>,
    /// Positions before each applied change, by monitor name, newest last.
    undo: Vec<Vec<(String, (i32, i32))>>,
    /// A drag ended this frame; apply and save at the end of the frame.
    commit_pending: bool,
}

impl LayoutEditor {
    pub fn load(status: &mut Status) -> Self {
        let mut editor = Self {
            monitors: Vec::new(),
            positions: Vec::new(),
            drag: None,
            undo: Vec::new(),
            commit_pending: false,
        };
        editor.reload(status);
        editor
    }

    pub fn reload(&mut self, status: &mut Status) {
        self.drag = None;
        match hyprland::monitors() {
            Ok(monitors) => {
                self.positions = monitors.iter().map(|m| (m.x, m.y)).collect();
                self.monitors = monitors;
            }
            Err(e) => *status = Status::Error(e.to_string()),
        }
    }

    pub fn reset(&mut self) {
        self.positions = self.monitors.iter().map(|m| (m.x, m.y)).collect();
    }

    /// Names of the screens shown on the canvas.
    pub fn screen_names(&self) -> Vec<String> {
        self.active()
            .into_iter()
            .map(|i| self.monitors[i].name.clone())
            .collect()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Indices of the monitors that take part in the layout.
    fn active(&self) -> Vec<usize> {
        (0..self.monitors.len())
            .filter(|&i| self.monitors[i].occupies_layout())
            .collect()
    }

    /// Rect of monitor `i` at its edited position.
    fn rect(&self, i: usize) -> Rect {
        let (w, h) = self.monitors[i].logical_size();
        let (x, y) = self.positions[i];
        Rect::new(x, y, w, h)
    }

    pub fn is_dirty(&self) -> bool {
        self.monitors
            .iter()
            .zip(&self.positions)
            .any(|(m, &p)| (m.x, m.y) != p)
    }

    /// Apply the edited positions to Hyprland and save them to the config,
    /// shifted so the layout starts at 0,0. Overlapping layouts are left
    /// unapplied until the user moves the screens apart.
    fn commit(&mut self, record_undo: bool, status: &mut Status) {
        let active = self.active();
        let rects: Vec<Rect> = active.iter().map(|&i| self.rect(i)).collect();
        if !layout::overlaps(&rects).is_empty() {
            *status = Status::Info("Screens overlap: move them apart to apply.".into());
            return;
        }
        let (dx, dy) = layout::normalizing_shift(&rects);
        let targets: Vec<(usize, (i32, i32))> = active
            .iter()
            .map(|&i| (i, (self.positions[i].0 + dx, self.positions[i].1 + dy)))
            .collect();
        let unchanged = |&(i, p): &(usize, (i32, i32))| {
            let m = &self.monitors[i];
            p == (m.x, m.y)
        };
        if targets.iter().all(unchanged) {
            self.reset();
            return;
        }

        let before: Vec<(String, (i32, i32))> = active
            .iter()
            .map(|&i| {
                (
                    self.monitors[i].name.clone(),
                    (self.monitors[i].x, self.monitors[i].y),
                )
            })
            .collect();
        for &(i, (x, y)) in targets.iter().filter(|t| !unchanged(t)) {
            if let Err(e) = hyprland::eval(&self.monitors[i].lua_rule_at(x, y)) {
                self.reload(status);
                *status = Status::Error(e.to_string());
                return;
            }
        }
        let placements: Vec<(&Monitor, (i32, i32))> = targets
            .iter()
            .map(|&(i, p)| (&self.monitors[i], p))
            .collect();
        let saved = config::save(&placements);
        if record_undo {
            self.undo.push(before);
        }
        self.reload(status);
        *status = match saved {
            Ok(saved) => Status::Info(match saved.import_added {
                Some(main) => format!(
                    "Applied and saved to {} (import added to {})",
                    saved.path.display(),
                    main.display()
                ),
                None => format!("Applied and saved to {}", saved.path.display()),
            }),
            Err(e) => Status::Error(format!("Applied, but couldn't save the config: {e}")),
        };
    }

    /// Go back to the layout before the last applied change.
    pub fn undo(&mut self, status: &mut Status) {
        let Some(previous) = self.undo.pop() else {
            return;
        };
        for (i, m) in self.monitors.iter().enumerate() {
            if let Some((_, p)) = previous.iter().find(|(name, _)| *name == m.name) {
                self.positions[i] = *p;
            }
        }
        self.commit(false, status);
    }

    /// Apply and save if a drag ended during the last frame. Called after
    /// drawing, because it re-reads the monitors from Hyprland, which would
    /// invalidate indices held during the frame.
    pub fn commit_if_dropped(&mut self, status: &mut Status) {
        if std::mem::take(&mut self.commit_pending) {
            self.commit(true, status);
        }
    }

    pub fn footer(&self, ui: &mut egui::Ui) {
        let active = self.active();
        let rects: Vec<Rect> = active.iter().map(|&i| self.rect(i)).collect();
        let overlaps = layout::overlaps(&rects);
        let adjacencies = layout::adjacencies(&rects);
        let mut notes = Vec::new();
        for &(a, b) in &overlaps {
            notes.push((
                true,
                format!(
                    "{} overlaps {}",
                    self.monitors[active[a]].name, self.monitors[active[b]].name
                ),
            ));
        }
        if active.len() > 1 {
            for (k, &i) in active.iter().enumerate() {
                if !adjacencies.iter().any(|a| a.base == k || a.other == k) {
                    notes.push((
                        true,
                        format!(
                            "{} doesn't touch any other screen; the cursor can't reach it",
                            self.monitors[i].name
                        ),
                    ));
                }
            }
        }
        for m in self.monitors.iter().filter(|m| !m.occupies_layout()) {
            let why = if m.disabled {
                "disabled".to_string()
            } else {
                format!("mirrors {}", m.mirror_of)
            };
            notes.push((false, format!("{} is hidden ({why})", m.name)));
        }
        ui.horizontal_wrapped(|ui| {
            if notes.is_empty() {
                ui.weak(format!("{} screen(s)", active.len()));
            }
            for (warning, note) in notes {
                if warning {
                    ui.colored_label(ui.visuals().warn_fg_color, note);
                } else {
                    ui.weak(note);
                }
                ui.separator();
            }
        });
    }

    /// Draw the canvas and handle dragging. Returns what was clicked, if
    /// anything.
    pub fn canvas(&mut self, ui: &mut egui::Ui, cx: &CanvasContext) -> Option<CanvasClick> {
        let active = self.active();
        let overlapping: Vec<usize> = {
            let rects: Vec<Rect> = active.iter().map(|&i| self.rect(i)).collect();
            layout::overlaps(&rects)
                .iter()
                .flat_map(|&(a, b)| [active[a], active[b]])
                .collect()
        };
        let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click());
        let canvas = response.rect;
        let mut click = response.clicked().then_some(CanvasClick::Background);
        painter.rect_filled(canvas, 0.0, ui.visuals().extreme_bg_color);
        if active.is_empty() {
            painter.text(
                canvas.center(),
                Align2::CENTER_CENTER,
                "No monitors",
                FontId::proportional(16.0),
                ui.visuals().weak_text_color(),
            );
            return click;
        }

        let rects: Vec<Rect> = active.iter().map(|&i| self.rect(i)).collect();
        let view = match &self.drag {
            Some(drag) => drag.view,
            None => View::fit(canvas, layout::bounds(&rects).expect("active is non-empty")),
        };
        draw_grid(&painter.with_clip_rect(canvas), view, ui.visuals());

        // Handle input first, so this frame draws the updated positions.
        let snap = !ui.input(|i| i.modifiers.shift);
        let mut hovered = None;
        for (k, &i) in active.iter().enumerate() {
            let screen = view.rect_to_screen(rects[k]).intersect(canvas);
            let resp = ui
                .interact(
                    screen,
                    ui.scope_id().with(("monitor", i)),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(CursorIcon::Grab);
            if resp.hovered() {
                hovered = Some(i);
            }
            if resp.clicked() {
                click = Some(CanvasClick::Screen(self.monitors[i].name.clone()));
            }
            if resp.drag_started()
                && let Some(p) = resp.interact_pointer_pos()
            {
                let (lx, ly) = view.to_layout(p);
                let (x, y) = self.positions[i];
                self.drag = Some(Drag {
                    index: i,
                    grab: (lx - x as f32, ly - y as f32),
                    view,
                });
            }
            if resp.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                if let (Some(drag), Some(p)) = (&self.drag, resp.interact_pointer_pos())
                    && drag.index == i
                {
                    let (lx, ly) = view.to_layout(p);
                    let (w, h) = self.monitors[i].logical_size();
                    let moved = Rect::new(
                        (lx - drag.grab.0).round() as i32,
                        (ly - drag.grab.1).round() as i32,
                        w,
                        h,
                    );
                    let placed = if snap {
                        let others: Vec<Rect> = (0..rects.len())
                            .filter(|&o| o != k)
                            .map(|o| rects[o])
                            .collect();
                        let threshold = (SNAP_DISTANCE / view.scale).round() as i32;
                        layout::snap(moved, &others, threshold)
                    } else {
                        moved
                    };
                    self.positions[i] = (placed.x, placed.y);
                }
            }
            if resp.drag_stopped() {
                self.drag = None;
                self.commit_pending = true;
            }
        }

        // Draw the dragged monitor last so it stays on top.
        let dragging = self.drag.as_ref().map(|d| d.index);
        let mut order = active.clone();
        order.sort_by_key(|&i| Some(i) == dragging);
        let painter = painter.with_clip_rect(canvas);
        for i in order {
            let monitor = &self.monitors[i];
            let state = BoxState {
                dragged: Some(i) == dragging,
                hovered: Some(i) == hovered,
                overlapping: overlapping.contains(&i),
                selected: cx.selected == Some(monitor.name.as_str()),
            };
            draw_monitor(
                &painter,
                view.rect_to_screen(self.rect(i)),
                monitor,
                self.positions[i],
                cx.wallpapers.get(&monitor.name).copied(),
                state,
                ui.visuals(),
            );
        }
        click
    }
}

fn draw_grid(painter: &egui::Painter, view: View, visuals: &egui::Visuals) {
    let step = GRID_STEPS
        .into_iter()
        .find(|&s| s as f32 * view.scale >= MIN_GRID_SPACING)
        .unwrap_or(GRID_STEPS[GRID_STEPS.len() - 1]);
    let (x0, y0) = view.to_layout(view.canvas.min);
    let (x1, y1) = view.to_layout(view.canvas.max);
    let line = Stroke::new(1.0, visuals.faint_bg_color.gamma_multiply(2.0));
    let axis = Stroke::new(1.0, visuals.weak_text_color().gamma_multiply(0.5));

    let first = |v: f32| (v / step as f32).floor() as i32 * step;
    let mut x = first(x0);
    while (x as f32) <= x1 {
        let sx = view.to_screen(x as f32, 0.0).x;
        let stroke = if x == 0 { axis } else { line };
        painter.line_segment(
            [
                Pos2::new(sx, view.canvas.top()),
                Pos2::new(sx, view.canvas.bottom()),
            ],
            stroke,
        );
        x += step;
    }
    let mut y = first(y0);
    while (y as f32) <= y1 {
        let sy = view.to_screen(0.0, y as f32).y;
        let stroke = if y == 0 { axis } else { line };
        painter.line_segment(
            [
                Pos2::new(view.canvas.left(), sy),
                Pos2::new(view.canvas.right(), sy),
            ],
            stroke,
        );
        y += step;
    }
    painter.text(
        view.canvas.right_bottom() - Vec2::splat(6.0),
        Align2::RIGHT_BOTTOM,
        format!("grid: {step} px"),
        FontId::proportional(11.0),
        visuals.weak_text_color(),
    );
}

#[derive(Clone, Copy)]
struct BoxState {
    dragged: bool,
    hovered: bool,
    overlapping: bool,
    selected: bool,
}

fn draw_monitor(
    painter: &egui::Painter,
    rect: egui::Rect,
    monitor: &Monitor,
    (x, y): (i32, i32),
    wallpaper: Option<(TextureId, Vec2)>,
    state: BoxState,
    visuals: &egui::Visuals,
) {
    let radius = 4.0;
    match wallpaper {
        Some((texture, size)) => {
            let tint = if state.dragged {
                Color32::from_white_alpha(170)
            } else {
                Color32::WHITE
            };
            painter
                .with_clip_rect(rect)
                .image(texture, rect, cover_uv(size, rect.size()), tint);
            if state.hovered && !state.dragged {
                painter.rect_filled(rect, radius, Color32::from_white_alpha(20));
            }
        }
        None => {
            let fill = if state.dragged {
                visuals.selection.bg_fill
            } else if state.hovered {
                visuals.widgets.hovered.weak_bg_fill
            } else {
                visuals.widgets.inactive.weak_bg_fill
            };
            painter.rect_filled(rect, radius, fill);
        }
    }
    let stroke = if state.overlapping {
        Stroke::new(2.0, visuals.error_fg_color)
    } else if state.selected {
        Stroke::new(3.0, visuals.selection.stroke.color)
    } else {
        visuals.widgets.inactive.bg_stroke
    };
    painter.rect_stroke(rect, radius, stroke, StrokeKind::Inside);

    // Over a wallpaper the text sits on a dark plate so it stays readable.
    let on_image = wallpaper.is_some();
    let (text, strong) = if on_image {
        (Color32::from_gray(225), Color32::WHITE)
    } else if state.dragged {
        (
            visuals.selection.stroke.color,
            visuals.selection.stroke.color,
        )
    } else {
        (visuals.text_color(), visuals.strong_text_color())
    };
    let mut lines: Vec<(String, FontId, Color32)> = vec![
        (monitor.name.clone(), FontId::proportional(16.0), strong),
        (
            format!("{} {}", monitor.make, monitor.model),
            FontId::proportional(12.0),
            text,
        ),
        (
            format!(
                "{}x{} @ {:.2} Hz",
                monitor.width, monitor.height, monitor.refresh_rate
            ),
            FontId::proportional(12.0),
            text,
        ),
        (
            format!("at {x}, {y}  ·  scale {}", monitor.scale),
            FontId::monospace(12.0),
            text,
        ),
    ];
    if monitor.focused {
        lines.push(("focused".into(), FontId::proportional(11.0), text));
    }

    // Drop the lower lines when the box is too small to show them all.
    let gap = 4.0;
    let padding = 6.0;
    let fits = |lines: &[(String, FontId, Color32)]| {
        lines.iter().map(|(_, f, _)| f.size + gap).sum::<f32>() <= rect.height() - 2.0 * padding
    };
    while lines.len() > 1 && !fits(&lines) {
        lines.pop();
    }

    let painter = painter.with_clip_rect(rect.shrink(2.0));
    let total: f32 = lines.iter().map(|(_, f, _)| f.size + gap).sum::<f32>() - gap;
    let galleys: Vec<_> = lines
        .into_iter()
        .map(|(line, font, color)| painter.layout_no_wrap(line, font, color))
        .collect();
    let widest = galleys.iter().map(|g| g.size().x).fold(0.0, f32::max);
    let mut top = rect.center().y - total / 2.0;
    if on_image {
        let plate = egui::Rect::from_center_size(
            rect.center(),
            Vec2::new(widest + 2.0 * padding, total + 2.0 * padding),
        );
        painter.rect_filled(plate, 6.0, Color32::from_black_alpha(150));
    }
    for galley in galleys {
        let height = galley.size().y;
        let pos = Pos2::new(rect.center().x - galley.size().x / 2.0, top);
        painter.galley(pos, galley, text);
        top += height.max(0.0) + gap;
    }
}
