//! Monitor state as reported by Hyprland (`hyprctl monitors all -j`).

use serde::Deserialize;

use crate::layout::Rect;

/// One output, deserialized from Hyprland's monitor JSON. Only the fields
/// monalisa needs are kept; the rest of the payload is ignored.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Monitor {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub make: String,
    pub model: String,
    pub serial: String,
    /// Mode width in physical pixels (before scale and transform).
    pub width: u32,
    /// Mode height in physical pixels (before scale and transform).
    pub height: u32,
    pub refresh_rate: f64,
    /// Position of the top-left corner, in layout (logical) pixels.
    pub x: i32,
    pub y: i32,
    pub scale: f64,
    /// wl_output transform: 0-3 = 0/90/180/270°, 4-7 = the same, flipped.
    pub transform: u8,
    pub focused: bool,
    pub disabled: bool,
    /// Name of the monitor this one mirrors, or `"none"`.
    pub mirror_of: String,
}

impl Monitor {
    /// Whether the monitor takes up its own space in the layout. Disabled
    /// monitors keep a stale position and mirrors overlap their source, so
    /// neither should be used when working out the arrangement.
    pub fn occupies_layout(&self) -> bool {
        !self.disabled && self.mirror_of == "none"
    }

    /// Size in layout pixels: the mode divided by the scale, with width and
    /// height swapped when the output is rotated by 90° or 270°.
    pub fn logical_size(&self) -> (i32, i32) {
        let w = (f64::from(self.width) / self.scale).round() as i32;
        let h = (f64::from(self.height) / self.scale).round() as i32;
        if self.transform % 2 == 1 {
            (h, w)
        } else {
            (w, h)
        }
    }

    /// The area the monitor covers in the global layout.
    pub fn rect(&self) -> Rect {
        let (w, h) = self.logical_size();
        Rect::new(self.x, self.y, w, h)
    }

    /// Lua call (Hyprland 0.57+ config API) that keeps the current mode, scale
    /// and transform but places the monitor at `x`,`y`.
    pub fn lua_rule_at(&self, x: i32, y: i32) -> String {
        format!(
            "hl.monitor({{ output = {}, mode = \"{}x{}@{:.2}\", position = \"{}x{}\", scale = {}, transform = {} }})",
            crate::config::lua_quote(&self.name),
            self.width,
            self.height,
            self.refresh_rate,
            x,
            y,
            self.scale,
            self.transform
        )
    }
}

/// Parse the output of `j/monitors` (or `hyprctl monitors -j`).
pub fn parse_monitors(json: &str) -> serde_json::Result<Vec<Monitor>> {
    serde_json::from_str(json)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(width: u32, height: u32, scale: f64, transform: u8) -> Monitor {
        Monitor {
            id: 0,
            name: "TEST-1".into(),
            description: String::new(),
            make: String::new(),
            model: String::new(),
            serial: String::new(),
            width,
            height,
            refresh_rate: 60.0,
            x: 0,
            y: 0,
            scale,
            transform,
            focused: false,
            disabled: false,
            mirror_of: "none".into(),
        }
    }

    #[test]
    fn logical_size_unscaled() {
        assert_eq!(monitor(1920, 1080, 1.0, 0).logical_size(), (1920, 1080));
    }

    #[test]
    fn logical_size_divides_by_scale() {
        assert_eq!(monitor(3840, 2160, 2.0, 0).logical_size(), (1920, 1080));
        assert_eq!(monitor(2560, 1600, 1.6, 0).logical_size(), (1600, 1000));
    }

    #[test]
    fn logical_size_swaps_for_rotation() {
        for transform in [1, 3, 5, 7] {
            assert_eq!(
                monitor(1920, 1080, 1.0, transform).logical_size(),
                (1080, 1920)
            );
        }
        for transform in [2, 4, 6] {
            assert_eq!(
                monitor(1920, 1080, 1.0, transform).logical_size(),
                (1920, 1080)
            );
        }
    }

    #[test]
    fn lua_rule_keeps_mode_scale_and_transform() {
        let mut m = monitor(1366, 768, 1.0, 0);
        m.name = "eDP-1".into();
        m.refresh_rate = 60.059;
        assert_eq!(
            m.lua_rule_at(1920, 432),
            r#"hl.monitor({ output = "eDP-1", mode = "1366x768@60.06", position = "1920x432", scale = 1, transform = 0 })"#
        );
        m.scale = 1.6;
        m.transform = 1;
        assert_eq!(
            m.lua_rule_at(-800, 0),
            r#"hl.monitor({ output = "eDP-1", mode = "1366x768@60.06", position = "-800x0", scale = 1.6, transform = 1 })"#
        );
    }

    #[test]
    fn occupies_layout_excludes_disabled_and_mirrors() {
        let mut m = monitor(1920, 1080, 1.0, 0);
        assert!(m.occupies_layout());
        m.mirror_of = "eDP-1".into();
        assert!(!m.occupies_layout());
        m.mirror_of = "none".into();
        m.disabled = true;
        assert!(!m.occupies_layout());
    }

    #[test]
    fn parses_hyprctl_output() {
        // Trimmed from real `hyprctl monitors all -j` output; unknown fields
        // must be ignored.
        let json = r#"[{
            "id": 1, "name": "HDMI-A-1",
            "description": "Dell Inc. DELL U2415 7MT0184S045L",
            "make": "Dell Inc.", "model": "DELL U2415", "serial": "7MT0184S045L",
            "width": 1920, "height": 1200, "refreshRate": 59.95000,
            "x": 0, "y": 0, "scale": 1, "transform": 0,
            "focused": true, "disabled": false, "mirrorOf": "none",
            "activeWorkspace": {"id": 2, "name": "2"},
            "availableModes": ["1920x1200@59.95Hz"]
        }]"#;
        let monitors = parse_monitors(json).unwrap();
        assert_eq!(monitors.len(), 1);
        let m = &monitors[0];
        assert_eq!(m.name, "HDMI-A-1");
        assert_eq!(m.rect(), Rect::new(0, 0, 1920, 1200));
        assert!(m.focused);
    }
}
