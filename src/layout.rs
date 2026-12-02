//! Pure geometry over the monitor layout. Nothing here talks to Hyprland, so
//! it can be tested without a running session.

use std::fmt;

/// Axis-aligned rectangle in layout (logical) pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub const fn right(&self) -> i32 {
        self.x + self.w
    }

    pub const fn bottom(&self) -> i32 {
        self.y + self.h
    }

    /// Whether the two rectangles share some area (touching edges don't count).
    pub fn overlaps(&self, other: &Rect) -> bool {
        span_overlap(self.x, self.right(), other.x, other.right()) > 0
            && span_overlap(self.y, self.bottom(), other.y, other.bottom()) > 0
    }

    /// Where `other` sits relative to `self` if they share part of an edge.
    /// Rectangles that only meet at a corner, or that overlap, are not
    /// considered adjacent.
    pub fn side_of(&self, other: &Rect) -> Option<Side> {
        let shares_vertical_edge = span_overlap(self.y, self.bottom(), other.y, other.bottom()) > 0;
        let shares_horizontal_edge = span_overlap(self.x, self.right(), other.x, other.right()) > 0;
        if shares_vertical_edge && other.x == self.right() {
            Some(Side::Right)
        } else if shares_vertical_edge && other.right() == self.x {
            Some(Side::Left)
        } else if shares_horizontal_edge && other.bottom() == self.y {
            Some(Side::Above)
        } else if shares_horizontal_edge && other.y == self.bottom() {
            Some(Side::Below)
        } else {
            None
        }
    }
}

/// Length of the intersection of `[a0, a1)` and `[b0, b1)` (0 if disjoint).
fn span_overlap(a0: i32, a1: i32, b0: i32, b1: i32) -> i32 {
    (a1.min(b1) - a0.max(b0)).max(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Above,
    Below,
}

impl fmt::Display for Side {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Side::Left => "left of",
            Side::Right => "right of",
            Side::Above => "above",
            Side::Below => "below",
        })
    }
}

/// `other` touches `base` on `side`. `offset` is how far `other`'s start is
/// shifted along the shared edge from `base`'s start (vertical shift for
/// left/right neighbours, horizontal shift for above/below).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Adjacency {
    pub base: usize,
    pub other: usize,
    pub side: Side,
    pub offset: i32,
}

/// Every pair of rectangles that share an edge, reported once per pair with
/// the lower index as `base`.
pub fn adjacencies(rects: &[Rect]) -> Vec<Adjacency> {
    let mut found = Vec::new();
    for (i, a) in rects.iter().enumerate() {
        for (j, b) in rects.iter().enumerate().skip(i + 1) {
            if let Some(side) = a.side_of(b) {
                let offset = match side {
                    Side::Left | Side::Right => b.y - a.y,
                    Side::Above | Side::Below => b.x - a.x,
                };
                found.push(Adjacency {
                    base: i,
                    other: j,
                    side,
                    offset,
                });
            }
        }
    }
    found
}

/// Every pair of rectangles that overlap, which usually means a broken layout.
pub fn overlaps(rects: &[Rect]) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    for (i, a) in rects.iter().enumerate() {
        for (j, b) in rects.iter().enumerate().skip(i + 1) {
            if a.overlaps(b) {
                found.push((i, j));
            }
        }
    }
    found
}

/// Smallest rectangle containing all of `rects`, or `None` if it is empty.
pub fn bounds(rects: &[Rect]) -> Option<Rect> {
    let x = rects.iter().map(|r| r.x).min()?;
    let y = rects.iter().map(|r| r.y).min()?;
    let right = rects.iter().map(Rect::right).max()?;
    let bottom = rects.iter().map(Rect::bottom).max()?;
    Some(Rect::new(x, y, right - x, bottom - y))
}

/// Move `moving` so that its edges line up with the nearest edge of `others`,
/// on each axis independently, if one is within `threshold` layout pixels.
/// Lining up covers both placing it beside a neighbour (its left edge on the
/// neighbour's right edge, ...) and aligning it with one (left on left, ...).
pub fn snap(moving: Rect, others: &[Rect], threshold: i32) -> Rect {
    let nearest = |deltas: &mut dyn Iterator<Item = i32>| {
        deltas
            .filter(|d| d.abs() <= threshold)
            .min_by_key(|d| d.abs())
            .unwrap_or(0)
    };
    let dx = nearest(&mut others.iter().flat_map(|o| {
        [
            o.right() - moving.x,
            o.x - moving.right(),
            o.x - moving.x,
            o.right() - moving.right(),
        ]
    }));
    let dy = nearest(&mut others.iter().flat_map(|o| {
        [
            o.bottom() - moving.y,
            o.y - moving.bottom(),
            o.y - moving.y,
            o.bottom() - moving.bottom(),
        ]
    }));
    Rect::new(moving.x + dx, moving.y + dy, moving.w, moving.h)
}

/// Shift that puts the top-left corner of the whole layout at 0,0. Hyprland
/// accepts negative positions, but some XWayland clients mishandle them.
pub fn normalizing_shift(rects: &[Rect]) -> (i32, i32) {
    bounds(rects).map_or((0, 0), |b| (-b.x, -b.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_each_side() {
        let base = Rect::new(0, 0, 100, 100);
        assert_eq!(base.side_of(&Rect::new(100, 0, 50, 50)), Some(Side::Right));
        assert_eq!(base.side_of(&Rect::new(-50, 20, 50, 50)), Some(Side::Left));
        assert_eq!(base.side_of(&Rect::new(10, -50, 50, 50)), Some(Side::Above));
        assert_eq!(base.side_of(&Rect::new(10, 100, 50, 50)), Some(Side::Below));
    }

    #[test]
    fn corner_contact_and_gaps_are_not_adjacent() {
        let base = Rect::new(0, 0, 100, 100);
        assert_eq!(base.side_of(&Rect::new(100, 100, 50, 50)), None);
        assert_eq!(base.side_of(&Rect::new(101, 0, 50, 50)), None);
        assert_eq!(base.side_of(&Rect::new(50, 50, 100, 100)), None);
    }

    #[test]
    fn overlap_ignores_touching_edges() {
        let base = Rect::new(0, 0, 100, 100);
        assert!(!base.overlaps(&Rect::new(100, 0, 100, 100)));
        assert!(base.overlaps(&Rect::new(99, 0, 100, 100)));
    }

    #[test]
    fn laptop_right_of_external_bottom_aligned() {
        // The dev machine's setup: a 1920x1200 Dell at 0,0 and a 1366x768
        // laptop panel to its right, aligned to the bottom edge.
        let rects = [Rect::new(1920, 432, 1366, 768), Rect::new(0, 0, 1920, 1200)];
        assert_eq!(
            adjacencies(&rects),
            vec![Adjacency {
                base: 0,
                other: 1,
                side: Side::Left,
                offset: -432
            }]
        );
        assert!(overlaps(&rects).is_empty());
    }

    #[test]
    fn three_in_a_row() {
        let rects = [
            Rect::new(0, 0, 1920, 1080),
            Rect::new(1920, 0, 2560, 1440),
            Rect::new(4480, 0, 1920, 1080),
        ];
        let adj = adjacencies(&rects);
        assert_eq!(adj.len(), 2);
        assert_eq!(
            (adj[0].base, adj[0].other, adj[0].side),
            (0, 1, Side::Right)
        );
        assert_eq!(
            (adj[1].base, adj[1].other, adj[1].side),
            (1, 2, Side::Right)
        );
    }

    #[test]
    fn bounds_covers_everything() {
        let rects = [Rect::new(-100, 50, 100, 100), Rect::new(0, 0, 200, 50)];
        assert_eq!(bounds(&rects), Some(Rect::new(-100, 0, 300, 150)));
        assert_eq!(bounds(&[]), None);
    }

    #[test]
    fn snap_places_beside_nearby_neighbour() {
        let fixed = [Rect::new(0, 0, 1920, 1200)];
        // Dropped 8px right of the edge and 5px below the top: snaps flush
        // to the right edge and aligned with the top.
        let snapped = snap(Rect::new(1928, 5, 1366, 768), &fixed, 20);
        assert_eq!(snapped, Rect::new(1920, 0, 1366, 768));
    }

    #[test]
    fn snap_aligns_bottom_edges() {
        let fixed = [Rect::new(0, 0, 1920, 1200)];
        let snapped = snap(Rect::new(1920, 440, 1366, 768), &fixed, 20);
        assert_eq!(snapped, Rect::new(1920, 432, 1366, 768));
    }

    #[test]
    fn snap_leaves_far_rect_alone() {
        let fixed = [Rect::new(0, 0, 1920, 1200)];
        let far = Rect::new(2500, 300, 1366, 768);
        assert_eq!(snap(far, &fixed, 20), far);
    }

    #[test]
    fn normalizing_shift_moves_layout_to_origin() {
        let rects = [
            Rect::new(-1366, 432, 1366, 768),
            Rect::new(0, 0, 1920, 1200),
        ];
        assert_eq!(normalizing_shift(&rects), (1366, 0));
    }
}
