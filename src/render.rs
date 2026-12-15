//! One renderer for both the editor view and the export, so they always match.
//! Shapes with tiny-skia, text and colour emoji with cosmic-text.

use std::collections::HashMap;

use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, Weight};
use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, PixmapPaint, Stroke, Transform};

use crate::model::{self, Obj, P, Rgb, p};

#[cfg(target_os = "macos")]
const EMOJI_FONT: &str = "Apple Color Emoji";
#[cfg(target_os = "windows")]
const EMOJI_FONT: &str = "Segoe UI Emoji";
#[cfg(target_os = "linux")]
const EMOJI_FONT: &str = "Noto Color Emoji";

pub struct Renderer {
    fonts: FontSystem,
    swash: SwashCache,
    /// Rendered text/emoji/number pixmaps keyed by content, and their total bytes.
    cache: HashMap<String, Pixmap>,
    cache_bytes: usize,
}

/// Cached pixmaps are dropped once they add up to this many bytes.
const CACHE_LIMIT: usize = 256 << 20;

/// A transparent pixmap of at least 1 × 1, capped so an absurd text size can't ask for
/// gigabytes (the excess is clipped).
fn new_pixmap(w: f32, h: f32) -> Pixmap {
    let side = |v: f32| (v.ceil() as u32).clamp(1, 8192);
    Pixmap::new(side(w), side(h)).expect("a size within 1..=8192 is valid")
}

fn paint(c: Rgb) -> Paint<'static> {
    let mut pt = Paint::default();
    pt.set_color(Color::from_rgba8(c.0, c.1, c.2, 255));
    pt.anti_alias = true;
    pt
}

fn stroke(w: f32) -> Stroke {
    Stroke { width: w, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() }
}

fn path_through(pts: &[P], closed: bool) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(pts.first()?.x, pts[0].y);
    for q in &pts[1..] {
        pb.line_to(q.x, q.y);
    }
    if closed {
        pb.close();
    }
    pb.finish()
}

fn polyline(pts: &[P]) -> Option<tiny_skia::Path> {
    path_through(pts, false)
}

fn polygon(pts: &[P]) -> Option<tiny_skia::Path> {
    path_through(pts, true)
}

fn rounded_rect(w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0);
    let k = 0.5523 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(r, 0.0);
    pb.line_to(w - r, 0.0);
    pb.cubic_to(w - r + k, 0.0, w, r - k, w, r);
    pb.line_to(w, h - r);
    pb.cubic_to(w, h - r + k, w - r + k, h, w - r, h);
    pb.line_to(r, h);
    pb.cubic_to(r - k, h, 0.0, h - r + k, 0.0, h - r);
    pb.line_to(0.0, r);
    pb.cubic_to(0.0, r - k, r - k, 0.0, r, 0.0);
    pb.close();
    pb.finish()
}

/// Source-over blend of one straight-alpha colour into a premultiplied pixmap.
fn blend_px(pm: &mut Pixmap, x: i32, y: i32, c: [u8; 4]) {
    if x < 0 || y < 0 || x >= pm.width() as i32 || y >= pm.height() as i32 || c[3] == 0 {
        return;
    }
    let i = ((y as u32 * pm.width() + x as u32) * 4) as usize;
    let d = &mut pm.data_mut()[i..i + 4];
    let a = c[3] as u32;
    let inv = 255 - a;
    for k in 0..3 {
        d[k] = ((c[k] as u32 * a + d[k] as u32 * inv + 127) / 255) as u8;
    }
    d[3] = (a + (d[3] as u32 * inv + 127) / 255) as u8;
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderer {
    pub fn new() -> Self {
        Renderer { fonts: FontSystem::new(), swash: SwashCache::new(), cache: HashMap::new(), cache_bytes: 0 }
    }

    /// Lays out `text` and returns the buffer plus its (width, height).
    fn layout(&mut self, text: &str, size: f32, emoji: bool, weight: Weight) -> (Buffer, f32, f32) {
        let mut buf = Buffer::new(&mut self.fonts, Metrics::new(size, size * 1.25));
        buf.set_size(None, None);
        let attrs = if emoji {
            Attrs::new().family(Family::Name(EMOJI_FONT))
        } else {
            Attrs::new().family(Family::SansSerif).weight(weight)
        };
        // Lay out at least one glyph's height even when empty.
        let shown = if text.is_empty() { " " } else { text };
        buf.set_text(shown, &attrs, Shaping::Advanced, None);
        buf.shape_until_scroll(&mut self.fonts, false);
        let mut w: f32 = 0.0;
        let mut h: f32 = 0.0;
        for run in buf.layout_runs() {
            w = w.max(run.line_w);
            h = h.max(run.line_top + run.line_height);
        }
        (buf, w, h)
    }

    fn draw_buffer(&mut self, buf: &mut Buffer, pm: &mut Pixmap, ox: f32, oy: f32, color: Rgb) {
        let base = cosmic_text::Color::rgb(color.0, color.1, color.2);
        let (ox, oy) = (ox.round() as i32, oy.round() as i32);
        buf.draw(&mut self.fonts, &mut self.swash, base, |x, y, w, h, c| {
            let px = [c.r(), c.g(), c.b(), c.a()];
            for dy in 0..h as i32 {
                for dx in 0..w as i32 {
                    blend_px(pm, ox + x + dx, oy + y + dy, px);
                }
            }
        });
    }

    /// Text on its filled field. Returns the pixmap; its size is the box size.
    /// `caret`: byte offset in `text` where the typing caret is drawn.
    fn text_pixmap(&mut self, text: &str, size: f32, color: Rgb, caret: Option<usize>) -> Pixmap {
        let key = format!("t|{size}|{color:?}|{caret:?}|{text}");
        if let Some(pm) = self.cache.get(&key) {
            return pm.clone();
        }
        let (mut buf, tw, th) = self.layout(text, size, false, Weight::SEMIBOLD);
        let pad_x = (size * 0.5).round();
        let pad_y = (size * 0.3).round();
        let tw = if text.is_empty() { size * 0.5 } else { tw };
        let w = (tw + pad_x * 2.0).ceil().max(1.0);
        let h = (th + pad_y * 2.0).ceil().max(1.0);
        let mut pm = new_pixmap(w, h);
        if let Some(path) = rounded_rect(w, h, size * 0.35) {
            pm.fill_path(&path, &paint(color), FillRule::Winding, Transform::identity(), None);
        }
        let fg = color.contrast();
        self.draw_buffer(&mut buf, &mut pm, pad_x, pad_y, fg);
        if let Some(at) = caret.filter(|&i| i <= text.len() && text.is_char_boundary(i)) {
            let line = text[..at].matches('\n').count();
            let line_start = text[..at].rfind('\n').map_or(0, |i| i + 1);
            let cursor = cosmic_text::Cursor::new(line, at - line_start);
            let lh = size * 1.25;
            let (cx, top) = if text.is_empty() {
                (0.0, 0.0)
            } else {
                buf.cursor_position(&cursor).unwrap_or((0.0, line as f32 * lh))
            };
            let x = pad_x + cx + 1.0;
            let y0 = pad_y + top + lh * 0.12;
            if let Some(path) = polyline(&[p(x, y0), p(x, y0 + lh * 0.76)]) {
                let s = Stroke { width: (size / 14.0).max(1.5), ..Default::default() };
                pm.stroke_path(&path, &paint(fg), &s, Transform::identity(), None);
            }
        }
        self.remember(key, &pm);
        pm
    }

    fn emoji_pixmap(&mut self, ch: &str, size: f32) -> Pixmap {
        let key = format!("e|{size}|{ch}");
        if let Some(pm) = self.cache.get(&key) {
            return pm.clone();
        }
        let (mut buf, w, h) = self.layout(ch, size, true, Weight::NORMAL);
        let mut pm = new_pixmap(w, h);
        self.draw_buffer(&mut buf, &mut pm, 0.0, 0.0, Rgb(0, 0, 0));
        self.remember(key, &pm);
        pm
    }

    /// Bold label pixmap with no background (step numbers).
    fn label_pixmap(&mut self, text: &str, size: f32, color: Rgb) -> Pixmap {
        let key = format!("l|{size}|{color:?}|{text}");
        if let Some(pm) = self.cache.get(&key) {
            return pm.clone();
        }
        let (mut buf, w, h) = self.layout(text, size, false, Weight::BOLD);
        let mut pm = new_pixmap(w, h);
        self.draw_buffer(&mut buf, &mut pm, 0.0, 0.0, color);
        self.remember(key, &pm);
        pm
    }

    fn remember(&mut self, key: String, pm: &Pixmap) {
        self.cache_bytes += pm.data().len();
        self.cache.insert(key, pm.clone());
    }

    fn blit_centered(dst: &mut Pixmap, src: &Pixmap, center: P, rot: f32) {
        let (hw, hh) = (src.width() as f32 / 2.0, src.height() as f32 / 2.0);
        if rot.abs() < 1e-4 {
            // Unrotated: land on whole pixels and copy 1:1, so text stays sharp.
            let x = (center.x - hw).round() as i32;
            let y = (center.y - hh).round() as i32;
            dst.draw_pixmap(x, y, src.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
            return;
        }
        let t = Transform::from_translate(-hw, -hh).post_rotate(rot.to_degrees()).post_translate(center.x, center.y);
        let pp = PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() };
        dst.draw_pixmap(0, 0, src.as_ref(), &pp, t, None);
    }

    /// Sets each text and emoji object's `measured` box size, in the objects' own units,
    /// as drawn at `scale` image pixels per unit.
    pub fn measure(&mut self, objs: &mut [Obj], scale: f32) {
        for o in objs {
            let size = match o {
                Obj::Text { text, size, color, .. } => {
                    self.text_pixmap(text, *size * scale, *color, None).width_height()
                }
                Obj::Emoji { ch, size, .. } => self.emoji_pixmap(ch, *size * scale).width_height(),
                _ => continue,
            };
            if let Obj::Text { measured, .. } | Obj::Emoji { measured, .. } = o {
                *measured = (size.0 / scale, size.1 / scale);
            }
        }
    }

    /// Draws `objs` (in image pixels) over a copy of `base`. `editing`: the text object
    /// being typed in and the caret's byte offset in it.
    /// `scale`: image pixels per logical unit that `objs` were scaled by, so shapes with a
    /// fixed part (arrowheads) keep their proportions at any scale.
    pub fn render(&mut self, base: &Pixmap, objs: &[Obj], editing: Option<(usize, usize)>, scale: f32) -> Pixmap {
        // A resize drag renders a new size every frame; keep the cache bounded.
        if self.cache_bytes > CACHE_LIMIT {
            self.cache.clear();
            self.cache_bytes = 0;
        }
        let mut pm = base.clone();
        for (i, o) in objs.iter().enumerate() {
            let caret = editing.filter(|e| e.0 == i).map(|e| e.1);
            self.draw_obj(&mut pm, o, caret, scale);
        }
        pm
    }

    fn draw_obj(&mut self, pm: &mut Pixmap, o: &Obj, caret: Option<usize>, scale: f32) {
        let id = Transform::identity();
        match o {
            Obj::Arrow { pts, color, width, head, .. } => {
                let curve = model::spline(pts);
                if curve.len() < 2 {
                    return;
                }
                if !*head {
                    if let Some(path) = polyline(&curve) {
                        pm.stroke_path(&path, &paint(*color), &stroke(*width), id, None);
                    }
                    return;
                }
                let hl = model::head_len(*width / scale) * scale;
                let tip = *curve.last().unwrap();
                // Walk back along the curve to find where the head's base sits.
                let mut acc = 0.0;
                let mut cut = 0;
                for i in (1..curve.len()).rev() {
                    acc += curve[i].dist(curve[i - 1]);
                    if acc >= hl {
                        cut = i - 1;
                        break;
                    }
                }
                let base_pt = curve[cut];
                let dir = tip.sub(base_pt).norm();
                let hb = tip.sub(dir.mul(hl));
                let side = p(-dir.y, dir.x).mul(hl * 0.55);
                let mut shaft: Vec<P> = curve[..=cut].to_vec();
                shaft.push(tip.sub(dir.mul(hl * 0.7)));
                if let Some(path) = polyline(&shaft) {
                    pm.stroke_path(&path, &paint(*color), &stroke(*width), id, None);
                }
                if let Some(path) = polygon(&[tip, hb.add(side), hb.sub(dir.mul(-hl * 0.08)), hb.sub(side)]) {
                    pm.fill_path(&path, &paint(*color), FillRule::Winding, id, None);
                }
            }
            Obj::Rect { center, size, rot, color, width, cross } => {
                let c = model::box_corners(*center, *size, *rot);
                if let Some(path) = polygon(&c) {
                    let s = Stroke { line_join: LineJoin::Miter, ..stroke(*width) };
                    pm.stroke_path(&path, &paint(*color), &s, id, None);
                }
                if *cross {
                    for (a, b) in [(c[0], c[2]), (c[1], c[3])] {
                        if let Some(path) = polyline(&[a, b]) {
                            pm.stroke_path(&path, &paint(*color), &stroke(*width), id, None);
                        }
                    }
                }
            }
            Obj::Step { n, center, tip, color, r } => {
                let d = tip.sub(*center);
                if d.len() > *r {
                    let dir = d.norm();
                    let spread = 0.62;
                    let a = center.add(dir.rot(spread).mul(*r));
                    let b = center.add(dir.rot(-spread).mul(*r));
                    if let Some(path) = polygon(&[a, *tip, b]) {
                        pm.fill_path(&path, &paint(*color), FillRule::Winding, id, None);
                    }
                }
                if let Some(path) = PathBuilder::from_circle(center.x, center.y, *r) {
                    pm.fill_path(&path, &paint(*color), FillRule::Winding, id, None);
                    let ring = Stroke { width: (*r * 0.13).max(1.5), ..Default::default() };
                    if let Some(inner) = PathBuilder::from_circle(center.x, center.y, *r - ring.width / 2.0) {
                        pm.stroke_path(&inner, &paint(color.contrast()), &ring, id, None);
                    }
                }
                let label = self.label_pixmap(&n.to_string(), *r * 1.15, color.contrast());
                Self::blit_centered(pm, &label, *center, 0.0);
            }
            Obj::Text { center, text, size, rot, color, .. } => {
                let t = self.text_pixmap(text, *size, *color, caret);
                Self::blit_centered(pm, &t, *center, *rot);
            }
            Obj::Emoji { center, ch, size, rot, .. } => {
                let e = self.emoji_pixmap(ch, *size);
                Self::blit_centered(pm, &e, *center, *rot);
            }
        }
    }
}

trait WidthHeight {
    fn width_height(&self) -> (f32, f32);
}

impl WidthHeight for Pixmap {
    fn width_height(&self) -> (f32, f32) {
        (self.width() as f32, self.height() as f32)
    }
}

/// Straight RGBA (opaque base) → premultiplied pixmap. Opaque pixels need no conversion.
pub fn pixmap_from_rgba(w: u32, h: u32, rgba: Vec<u8>) -> Pixmap {
    Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(w, h).unwrap()).unwrap()
}

/// Premultiplied pixmap → straight RGBA bytes.
pub fn rgba_from_pixmap(pm: &Pixmap) -> Vec<u8> {
    pm.pixels()
        .iter()
        .flat_map(|c| {
            let c = c.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}
