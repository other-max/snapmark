//! Logical positions for monitors that are only known in physical pixels (Windows).
//!
//! The editor works in logical units: each monitor is `pixels / scale` units big, and
//! the monitors sit side by side in one logical desktop. Windows has no such desktop:
//! it places monitors in physical pixels, each at its own scale. Dividing each
//! monitor's pixel position by its own scale would overlap or separate neighbours of
//! different scales (a 200% monitor at pixel x = 1920 would start at unit 960, inside a
//! 100% neighbour that is 1920 units wide). So, as Wayland compositors do, monitors are
//! laid out from the primary outwards, and each one is placed against the edge it
//! shares with a monitor already placed.

#![cfg_attr(not(target_os = "windows"), allow(dead_code))]

/// A monitor in physical desktop pixels, with its scale (pixels per logical unit).
#[derive(Clone, Copy, Debug)]
pub struct PhysicalMonitor {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub scale: f32,
}

impl PhysicalMonitor {
    fn logical_size(&self) -> (f32, f32) {
        (self.w as f32 / self.scale, self.h as f32 / self.scale)
    }
}

/// How many pixels spans [a0, a1) and [b0, b1) share.
fn overlap(a0: i32, a1: i32, b0: i32, b1: i32) -> i32 {
    (a1.min(b1) - a0.max(b0)).max(0)
}

/// Where `b` goes when it shares an edge with `a`, which sits at `at` (logical units),
/// and how long that edge is in pixels. Along the edge the offset is converted at `a`'s
/// scale, so monitors aligned in pixels stay aligned.
fn beside(a: &PhysicalMonitor, at: (f32, f32), b: &PhysicalMonitor) -> Option<((f32, f32), i32)> {
    let (aw, ah) = a.logical_size();
    let (bw, bh) = b.logical_size();
    let along_x = at.0 + (b.x - a.x) as f32 / a.scale;
    let along_y = at.1 + (b.y - a.y) as f32 / a.scale;
    let rows = overlap(a.y, a.y + a.h, b.y, b.y + b.h);
    let cols = overlap(a.x, a.x + a.w, b.x, b.x + b.w);
    let pos = if rows > 0 && b.x == a.x + a.w {
        (at.0 + aw, along_y)
    } else if rows > 0 && b.x + b.w == a.x {
        (at.0 - bw, along_y)
    } else if cols > 0 && b.y == a.y + a.h {
        (along_x, at.1 + ah)
    } else if cols > 0 && b.y + b.h == a.y {
        (along_x, at.1 - bh)
    } else {
        return None;
    };
    Some((pos, rows.max(cols)))
}

/// Each monitor's top-left corner in logical units. The primary monitor (the one at
/// pixel 0, 0) stays at 0, 0. A monitor that touches several placed ones goes against
/// the longest shared edge; one that touches none keeps `pixels / scale`.
pub fn logical_layout(mons: &[PhysicalMonitor]) -> Vec<(f32, f32)> {
    let mut pos: Vec<Option<(f32, f32)>> = vec![None; mons.len()];
    let Some(root) = mons
        .iter()
        .position(|m| m.x <= 0 && m.y <= 0 && m.x + m.w > 0 && m.y + m.h > 0)
        .or((!mons.is_empty()).then_some(0))
    else {
        return Vec::new();
    };
    let m = &mons[root];
    pos[root] = Some((m.x as f32 / m.scale, m.y as f32 / m.scale));
    // Outwards from the primary, one ring of neighbours at a time.
    loop {
        let next: Vec<(usize, (f32, f32))> = (0..mons.len())
            .filter(|&b| pos[b].is_none())
            .filter_map(|b| {
                let edges = (0..mons.len()).filter_map(|a| beside(&mons[a], pos[a]?, &mons[b]));
                edges.max_by_key(|&(_, shared)| shared).map(|(at, _)| (b, at))
            })
            .collect();
        if next.is_empty() {
            break;
        }
        for (b, at) in next {
            pos[b] = Some(at);
        }
    }
    mons.iter().zip(pos).map(|(m, p)| p.unwrap_or((m.x as f32 / m.scale, m.y as f32 / m.scale))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(x: i32, y: i32, w: i32, h: i32, scale: f32) -> PhysicalMonitor {
        PhysicalMonitor { x, y, w, h, scale }
    }

    #[test]
    fn same_scale_is_pixels_over_scale() {
        let l = logical_layout(&[mon(0, 0, 3840, 2160, 2.0), mon(3840, 0, 3840, 2160, 2.0)]);
        assert_eq!(l, vec![(0.0, 0.0), (1920.0, 0.0)]);
    }

    #[test]
    fn hidpi_neighbour_on_the_right_does_not_overlap() {
        // 100% primary, 200% monitor to its right: the second starts where the first ends.
        let l = logical_layout(&[mon(0, 0, 1920, 1080, 1.0), mon(1920, 0, 3840, 2160, 2.0)]);
        assert_eq!(l, vec![(0.0, 0.0), (1920.0, 0.0)]);
    }

    #[test]
    fn hidpi_primary_has_no_gap_to_its_right() {
        let l = logical_layout(&[mon(0, 0, 3840, 2160, 2.0), mon(3840, 0, 1920, 1080, 1.0)]);
        assert_eq!(l, vec![(0.0, 0.0), (1920.0, 0.0)]);
    }

    #[test]
    fn left_above_and_below_and_chains() {
        let l = logical_layout(&[
            mon(-2560, 0, 2560, 1440, 1.25),  // left of the primary
            mon(0, 0, 1920, 1080, 1.0),       // primary
            mon(0, -1440, 2560, 1440, 1.0),   // above
            mon(0, 1080, 1920, 1080, 1.5),    // below
            mon(1920, 1080, 1920, 1080, 1.5), // right of the one below, not of the primary
        ]);
        assert_eq!(l[0], (-2048.0, 0.0));
        assert_eq!(l[1], (0.0, 0.0));
        assert_eq!(l[2], (0.0, -1440.0));
        assert_eq!(l[3], (0.0, 1080.0));
        assert_eq!(l[4], (1280.0, 1080.0));
    }

    #[test]
    fn offset_along_the_shared_edge_uses_the_placed_monitor_scale() {
        // A monitor to the right, 200 px lower than a 200% primary.
        let l = logical_layout(&[mon(0, 0, 3840, 2160, 2.0), mon(3840, 200, 1920, 1080, 1.0)]);
        assert_eq!(l[1], (1920.0, 100.0));
    }

    #[test]
    fn a_detached_monitor_keeps_pixels_over_scale() {
        let l = logical_layout(&[mon(0, 0, 1920, 1080, 1.0), mon(5000, 0, 1920, 1080, 2.0)]);
        assert_eq!(l[1], (2500.0, 0.0));
    }

    #[test]
    fn empty() {
        assert!(logical_layout(&[]).is_empty());
    }
}
