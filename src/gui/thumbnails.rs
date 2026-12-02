//! Wallpaper thumbnails, decoded on a background thread so browsing a folder
//! of large images never blocks the UI.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use eframe::egui::{self, ColorImage, Pos2, Rect, TextureHandle, TextureOptions, Vec2};

/// Longest side of a decoded thumbnail, in pixels. Large enough to look sharp
/// inside a monitor box on the layout canvas.
const THUMBNAIL_SIZE: u32 = 512;

enum Entry {
    Loading,
    Ready(TextureHandle),
    Failed,
}

pub struct Thumbnails {
    entries: HashMap<PathBuf, Entry>,
    requests: Sender<PathBuf>,
    results: Receiver<(PathBuf, Option<ColorImage>)>,
}

impl Thumbnails {
    pub fn new(ctx: &egui::Context) -> Self {
        let (requests, request_rx) = mpsc::channel::<PathBuf>();
        let (result_tx, results) = mpsc::channel();
        let ctx = ctx.clone();
        thread::Builder::new()
            .name("thumbnails".into())
            .spawn(move || {
                for path in request_rx {
                    let image = decode(&path);
                    if result_tx.send((path, image)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            })
            .expect("failed to spawn the thumbnail thread");
        Self {
            entries: HashMap::new(),
            requests,
            results,
        }
    }

    /// Upload thumbnails the worker has finished. Call once per frame.
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((path, image)) = self.results.try_recv() {
            let entry = match image {
                Some(image) => Entry::Ready(ctx.load_texture(
                    path.to_string_lossy(),
                    image,
                    TextureOptions::LINEAR,
                )),
                None => Entry::Failed,
            };
            self.entries.insert(path, entry);
        }
    }

    /// The thumbnail for `path`, queuing it for decoding the first time it is
    /// asked for. `None` while loading or if the file can't be decoded.
    pub fn get(&mut self, path: &Path) -> Option<&TextureHandle> {
        if !self.entries.contains_key(path) {
            self.entries.insert(path.to_path_buf(), Entry::Loading);
            // The worker only stops when `self` is dropped.
            let _ = self.requests.send(path.to_path_buf());
        }
        match &self.entries[path] {
            Entry::Ready(texture) => Some(texture),
            Entry::Loading | Entry::Failed => None,
        }
    }

    pub fn failed(&self, path: &Path) -> bool {
        matches!(self.entries.get(path), Some(Entry::Failed))
    }
}

fn decode(path: &Path) -> Option<ColorImage> {
    let image = image::open(path)
        .ok()?
        .thumbnail(THUMBNAIL_SIZE, THUMBNAIL_SIZE)
        .to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, image.as_raw()))
}

/// Texture coordinates that crop an image of `image` size to fill `target`
/// without distortion, keeping the centre (what awww's default `crop` does).
pub fn cover_uv(image: Vec2, target: Vec2) -> Rect {
    if image.x <= 0.0 || image.y <= 0.0 || target.x <= 0.0 || target.y <= 0.0 {
        return Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    }
    let image_aspect = image.x / image.y;
    let target_aspect = target.x / target.y;
    if image_aspect > target_aspect {
        let visible = target_aspect / image_aspect;
        let x0 = (1.0 - visible) / 2.0;
        Rect::from_min_max(Pos2::new(x0, 0.0), Pos2::new(x0 + visible, 1.0))
    } else {
        let visible = image_aspect / target_aspect;
        let y0 = (1.0 - visible) / 2.0;
        Rect::from_min_max(Pos2::new(0.0, y0), Pos2::new(1.0, y0 + visible))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_crops_wide_image_sides() {
        let uv = cover_uv(Vec2::new(200.0, 100.0), Vec2::new(100.0, 100.0));
        assert_eq!(
            uv,
            Rect::from_min_max(Pos2::new(0.25, 0.0), Pos2::new(0.75, 1.0))
        );
    }

    #[test]
    fn cover_crops_tall_image_top_and_bottom() {
        let uv = cover_uv(Vec2::new(100.0, 200.0), Vec2::new(100.0, 100.0));
        assert_eq!(
            uv,
            Rect::from_min_max(Pos2::new(0.0, 0.25), Pos2::new(1.0, 0.75))
        );
    }

    #[test]
    fn cover_keeps_matching_aspect() {
        let uv = cover_uv(Vec2::new(1920.0, 1080.0), Vec2::new(16.0, 9.0));
        assert!((uv.min.x).abs() < 1e-6 && (uv.max.x - 1.0).abs() < 1e-6);
    }
}
