//! Logical positions for monitors that are only known in physical pixels (Windows).
//!
//! The editor works in logical units: each monitor is `pixels / scale` units big, and
//! the monitors sit side by side in one logical desktop. Windows has no such desktop:
//! it places monitors in physical pixels, each at its own scale. Dividing each
//! monitor's pixel position by its own scale would overlap or separate neighbours of
//! different scales (a 200% monitor at pixel x = 1920 would start at unit 960, inside a
//! 100% neighbour that is 1920 units wide). So, as Wayland compositors do, monitors are
//! laid out from the primary outwards, and each one is placed against the edge it
//! shares with a monitor already placed. Where mixed scales would still make two
//! monitors overlap, the later one moves clear, leaving a gap instead.
//!
//! The pointer has the same problem: while dragging, Windows keeps sending its position
//! to the window where the drag started, even over another monitor, so the editor maps
//! it through pixels with `pixel_to_logical`.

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
            pos[b] = Some(clear_of(mons, &pos, b, at));
        }
    }
    mons.iter().zip(pos).map(|(m, p)| p.unwrap_or((m.x as f32 / m.scale, m.y as f32 / m.scale))).collect()
}

/// `at` for monitor `b`, moved off any monitor already placed. Mixed scales can make a
/// monitor that touches one neighbour overlap another it doesn't touch in pixels; it then
/// moves away from that one along the axis that needs the shorter move (leaving a small
/// gap rather than two monitors claiming the same desktop area).
fn clear_of(mons: &[PhysicalMonitor], pos: &[Option<(f32, f32)>], b: usize, mut at: (f32, f32)) -> (f32, f32) {
    let (bw, bh) = mons[b].logical_size();
    // Each move clears one monitor; a few rounds settle any real layout.
    for _ in 0..mons.len() {
        let hit = (0..mons.len()).find_map(|a| {
            let (ax, ay) = pos[a]?;
            let (aw, ah) = mons[a].logical_size();
            let dx = (at.0 + bw).min(ax + aw) - at.0.max(ax);
            let dy = (at.1 + bh).min(ay + ah) - at.1.max(ay);
            (dx > 0.01 && dy > 0.01).then_some((ax + aw / 2.0, ay + ah / 2.0, dx, dy))
        });
        let Some((acx, acy, dx, dy)) = hit else { break };
        let away = |c: f32, ac: f32, d: f32| if c < ac { -d } else { d };
        if dx < dy {
            at.0 += away(at.0 + bw / 2.0, acx, dx);
        } else {
            at.1 += away(at.1 + bh / 2.0, acy, dy);
        }
    }
    at
}

/// A point in physical desktop pixels, in logical units: through the monitor that
/// contains it, or None if it is on none.
pub fn pixel_to_logical(mons: &[PhysicalMonitor], pos: &[(f32, f32)], x: f32, y: f32) -> Option<(f32, f32)> {
    mons.iter().zip(pos).find_map(|(m, &(lx, ly))| {
        let inside = x >= m.x as f32 && y >= m.y as f32 && x < (m.x + m.w) as f32 && y < (m.y + m.h) as f32;
        inside.then(|| (lx + (x - m.x as f32) / m.scale, ly + (y - m.y as f32) / m.scale))
    })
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
    fn mixed_scales_never_overlap() {
        // 200% primary, 100% to its left, 100% below it reaching under the left one.
        let mons = [mon(0, 0, 3840, 2160, 2.0), mon(-2560, 0, 2560, 1440, 1.0), mon(-200, 2160, 1920, 1080, 1.0)];
        let l = logical_layout(&mons);
        assert_eq!(l[1], (-2560.0, 0.0));
        // Below the primary at x = -100 it would overlap the left monitor (which reaches
        // down to y = 1440), so it moves the shorter way out: 100 units right.
        assert_eq!(l[2], (0.0, 1080.0));
    }

    #[test]
    fn pixels_map_through_the_monitor_under_them() {
        let mons = [mon(0, 0, 1920, 1080, 1.0), mon(1920, 0, 3840, 2160, 2.0)];
        let l = logical_layout(&mons);
        assert_eq!(pixel_to_logical(&mons, &l, 3840.0, 100.0), Some((2880.0, 50.0)));
        assert_eq!(pixel_to_logical(&mons, &l, 100.0, 100.0), Some((100.0, 100.0)));
        assert_eq!(pixel_to_logical(&mons, &l, -5.0, 0.0), None);
    }

    #[test]
    fn empty() {
        assert!(logical_layout(&[]).is_empty());
    }
}
