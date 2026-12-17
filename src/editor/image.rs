//! Pixel work for the overlay: cutting images into GPU-friendly tiles, and cropping a
//! region out of the frozen monitors.

use cosmic::iced::widget::image::Handle as ImageHandle;
use cosmic::iced::{Point, Rectangle, Size};
use tiny_skia::Pixmap;

use super::Region;
use crate::platform::OutputImage;
use crate::render;

/// Images are drawn as tiles. Each tile must stay under the renderer's 2 MB limit for
/// same-frame uploads: anything bigger is uploaded on a worker thread and skipped until
/// it lands, which shows as flicker. 512 × 512 × 4 = 1 MB. Tile rectangles are in the
/// image's own pixels.
pub type Tiles = Vec<(Rectangle, ImageHandle)>;
const TILE: u32 = 512;

/// Cuts `pm` into tiles. With `prev`, any tile whose pixels are unchanged keeps its old
/// handle, so a drag only re-uploads the few tiles under what moved.
pub fn tiles(pm: &Pixmap, prev: Option<(&Pixmap, &Tiles)>) -> Tiles {
    let (w, h) = (pm.width(), pm.height());
    let prev = prev.filter(|(old, t)| old.width() == w && old.height() == h && !t.is_empty());
    let mut out = Vec::new();
    for ty in (0..h).step_by(TILE as usize) {
        for tx in (0..w).step_by(TILE as usize) {
            let (tw, th) = (TILE.min(w - tx), TILE.min(h - ty));
            let rows = || (ty..ty + th).map(move |y| (((y * w + tx) * 4) as usize, (tw * 4) as usize));
            let rect = Rectangle::new(Point::new(tx as f32, ty as f32), Size::new(tw as f32, th as f32));
            let reused = prev.and_then(|(old, t)| {
                let same = rows().all(|(o, n)| old.data()[o..o + n] == pm.data()[o..o + n]);
                same.then(|| t[out.len()].1.clone())
            });
            let handle = reused.unwrap_or_else(|| {
                let mut buf = Vec::with_capacity((tw * th * 4) as usize);
                for (o, n) in rows() {
                    buf.extend_from_slice(&pm.data()[o..o + n]);
                }
                ImageHandle::from_rgba(tw, th, buf)
            });
            out.push((rect, handle));
        }
    }
    out
}

/// The monitor, darkened, as the backdrop outside the region.
pub fn dim_tiles(img: &OutputImage) -> Tiles {
    let dim: Vec<u8> = img
        .rgba
        .chunks_exact(4)
        .flat_map(|c| {
            let f = |v: u8| (v as u16 * 115 / 255) as u8;
            [f(c[0]), f(c[1]), f(c[2]), 255]
        })
        .collect();
    tiles(&render::pixmap_from_rgba(img.width, img.height, dim), None)
}

/// The monitor as captured, for the inside of a region being dragged out.
pub fn full_tiles(img: &OutputImage) -> Tiles {
    tiles(&render::pixmap_from_rgba(img.width, img.height, img.rgba.clone()), None)
}

/// A monitor as placed on the desktop.
pub struct Placed<'a> {
    pub image: &'a OutputImage,
    /// Top-left corner, logical units.
    pub pos: (f32, f32),
    /// Image pixels per logical unit.
    pub scale: f32,
}

/// The region's rectangle in output pixels at `scale` pixels per logical unit:
/// (x, y, width, height), at least 1 × 1.
pub fn region_px(r: Region, scale: f32) -> (i32, i32, i32, i32) {
    let x = (r.x * scale).round() as i32;
    let y = (r.y * scale).round() as i32;
    let w = ((r.w * scale).round() as i32).max(1);
    let h = ((r.h * scale).round() as i32).max(1);
    (x, y, w, h)
}

/// Copies region `r` out of the monitors at `scale` pixels per logical unit. It may span
/// several monitors; one at a different scale is resampled (nearest pixel). Area no
/// monitor covers stays transparent.
pub fn crop(screens: &[Placed], r: Region, scale: f32) -> Pixmap {
    let (x, y, w, h) = region_px(r, scale);
    let mut data = vec![0u8; (w * h * 4) as usize];
    for s in screens {
        let (iw, ih) = (s.image.width as i32, s.image.height as i32);
        // The monitor's extent in output pixels.
        let sx0 = (s.pos.0 * scale).round() as i32;
        let sy0 = (s.pos.1 * scale).round() as i32;
        // Exactly the same scale: copy pixels 1:1. Anything else, however close (two
        // monitors at "150%" can be 1.4997 and 1.5), is resampled.
        let same_scale = s.scale == scale;
        let (sx1, sy1) = if same_scale {
            (sx0 + iw, sy0 + ih)
        } else {
            (
                ((s.pos.0 + iw as f32 / s.scale) * scale).round() as i32,
                ((s.pos.1 + ih as f32 / s.scale) * scale).round() as i32,
            )
        };
        let (ox0, oy0) = (x.max(sx0), y.max(sy0));
        let (ox1, oy1) = ((x + w).min(sx1), (y + h).min(sy1));
        if ox0 >= ox1 || oy0 >= oy1 {
            continue;
        }
        // Source pixel for an output pixel coordinate.
        let src = |o: i32, s0: i32, p0: f32, n: i32| -> i32 {
            if same_scale {
                (o - s0).clamp(0, n - 1)
            } else {
                (((o as f32 + 0.5) / scale - p0) * s.scale).floor().clamp(0.0, (n - 1) as f32) as i32
            }
        };
        for gy in oy0..oy1 {
            let sy = src(gy, sy0, s.pos.1, ih);
            let dst_row = ((gy - y) * w) as usize * 4;
            if same_scale {
                let n = ((ox1 - ox0) * 4) as usize;
                let from = ((sy * iw + src(ox0, sx0, s.pos.0, iw)) * 4) as usize;
                let to = dst_row + ((ox0 - x) * 4) as usize;
                data[to..to + n].copy_from_slice(&s.image.rgba[from..from + n]);
            } else {
                for gx in ox0..ox1 {
                    let from = ((sy * iw + src(gx, sx0, s.pos.0, iw)) * 4) as usize;
                    let to = dst_row + ((gx - x) * 4) as usize;
                    data[to..to + 4].copy_from_slice(&s.image.rgba[from..from + 4]);
                }
            }
        }
    }
    render::pixmap_from_rgba(w as u32, h as u32, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A monitor filled with one grey level.
    fn mon(w: u32, h: u32, v: u8) -> OutputImage {
        OutputImage {
            name: String::new(),
            width: w,
            height: h,
            rgba: vec![v; (w * h * 4) as usize],
            pos: None,
            scale: None,
            pixel_pos: None,
        }
    }

    fn px(pm: &Pixmap, x: u32, y: u32) -> u8 {
        pm.data()[((y * pm.width() + x) * 4) as usize]
    }

    #[test]
    fn crop_spans_two_monitors_and_leaves_gaps_clear() {
        let (a, b) = (mon(100, 50, 10), mon(100, 50, 20));
        let screens =
            [Placed { image: &a, pos: (0.0, 0.0), scale: 1.0 }, Placed { image: &b, pos: (100.0, 0.0), scale: 1.0 }];
        let pm = crop(&screens, Region { x: 90.0, y: 40.0, w: 20.0, h: 20.0 }, 1.0);
        assert_eq!((pm.width(), pm.height()), (20, 20));
        assert_eq!(px(&pm, 0, 0), 10);
        assert_eq!(px(&pm, 19, 0), 20);
        // Below both monitors (y >= 50): transparent.
        assert_eq!(pm.data()[((15 * 20) * 4 + 3) as usize], 0);
    }

    #[test]
    fn crop_at_2x_keeps_native_pixels_and_upscales_a_1x_neighbour() {
        // A Retina monitor (200 × 100 px = 100 × 50 points) next to a 1x one.
        let (hi, lo) = (mon(200, 100, 30), mon(100, 50, 40));
        let screens =
            [Placed { image: &hi, pos: (0.0, 0.0), scale: 2.0 }, Placed { image: &lo, pos: (100.0, 0.0), scale: 1.0 }];
        let pm = crop(&screens, Region { x: 50.0, y: 0.0, w: 100.0, h: 50.0 }, 2.0);
        assert_eq!((pm.width(), pm.height()), (200, 100));
        assert_eq!(px(&pm, 0, 0), 30);
        assert_eq!(px(&pm, 99, 99), 30);
        assert_eq!(px(&pm, 100, 0), 40);
        assert_eq!(px(&pm, 199, 99), 40);
    }

    #[test]
    fn nearly_equal_scales_resample_without_overrunning() {
        // 2560 × 1440 at "150%" reports 1707 logical px wide: scale 1.49971, next to a
        // true 1.5. The region runs to the monitor's bottom-right corner.
        let a = mon(2560, 1440, 50);
        let sa = 2560.0 / 1707.0;
        let screens = [Placed { image: &a, pos: (0.0, 0.0), scale: sa }];
        let r = Region { x: 1600.0, y: 900.0, w: 107.0, h: 60.0 };
        let pm = crop(&screens, r, 1.5);
        assert_eq!(px(&pm, pm.width() - 2, pm.height() - 2), 50);
    }

    #[test]
    fn unchanged_tiles_are_reused() {
        let a = render::pixmap_from_rgba(600, 10, vec![255; 600 * 10 * 4]);
        let t = tiles(&a, None);
        assert_eq!(t.len(), 2);
        let mut b = a.clone();
        b.data_mut()[(599 * 4) as usize] = 0; // change the second tile only
        let t2 = tiles(&b, Some((&a, &t)));
        assert_eq!(t2[0].1, t[0].1);
        assert_ne!(t2[1].1, t[1].1);
    }
}
