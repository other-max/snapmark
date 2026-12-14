//! Annotation model: objects, geometry, hit-testing and handles. All coordinates are
//! logical desktop units (f32). Nothing here draws; see render.rs.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct P {
    pub x: f32,
    pub y: f32,
}

pub const fn p(x: f32, y: f32) -> P {
    P { x, y }
}

// Plain methods rather than operator traits: chains like `a.sub(b).rot(r).add(c)` read
// left to right, which suits the geometry here.
#[allow(clippy::should_implement_trait)]
impl P {
    pub fn add(self, o: P) -> P {
        p(self.x + o.x, self.y + o.y)
    }
    pub fn sub(self, o: P) -> P {
        p(self.x - o.x, self.y - o.y)
    }
    pub fn mul(self, k: f32) -> P {
        p(self.x * k, self.y * k)
    }
    pub fn len(self) -> f32 {
        self.x.hypot(self.y)
    }
    pub fn dist(self, o: P) -> f32 {
        self.sub(o).len()
    }
    pub fn norm(self) -> P {
        let l = self.len();
        if l < 1e-6 { p(1.0, 0.0) } else { self.mul(1.0 / l) }
    }
    pub fn rot(self, a: f32) -> P {
        let (s, c) = a.sin_cos();
        p(self.x * c - self.y * s, self.x * s + self.y * c)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// Black or white, whichever reads better on this colour.
    pub fn contrast(self) -> Rgb {
        let l = 0.299 * self.0 as f32 + 0.587 * self.1 as f32 + 0.114 * self.2 as f32;
        if l > 160.0 { Rgb(20, 20, 20) } else { Rgb(255, 255, 255) }
    }
}

pub const PALETTE: [Rgb; 8] = [
    Rgb(0xE5, 0x2B, 0x2B), // red
    Rgb(0xF5, 0x8A, 0x07), // orange
    Rgb(0xF5, 0xC5, 0x18), // yellow
    Rgb(0x22, 0xA8, 0x4A), // green
    Rgb(0x1E, 0x7B, 0xE6), // blue
    Rgb(0x8B, 0x4C, 0xE0), // purple
    Rgb(0x1A, 0x1A, 0x1A), // black
    Rgb(0xFF, 0xFF, 0xFF), // white
];

#[derive(Clone, Debug, PartialEq)]
pub enum Obj {
    /// Polyline of control points the curve passes through: [tail, bends…, head].
    /// `head: false` makes it a plain line.
    /// `from`: the `tid` of a text box the tail is attached to; the tail then sits on
    /// that box's nearest edge midpoint and follows it.
    Arrow {
        pts: Vec<P>,
        color: Rgb,
        width: f32,
        head: bool,
        from: Option<u32>,
    },
    /// Rotatable rectangle. `cross` draws both diagonals (an X-box).
    Rect {
        center: P,
        size: (f32, f32),
        rot: f32,
        color: Rgb,
        width: f32,
        cross: bool,
    },
    /// Numbered marker with a pointer whose tip is at `tip`.
    Step {
        n: u32,
        center: P,
        tip: P,
        color: Rgb,
        r: f32,
    },
    /// Text on a filled background. `center` is the box centre; `size` is font px.
    /// `tid`: stable id, so arrows can stay attached across undo/delete.
    Text {
        center: P,
        text: String,
        size: f32,
        rot: f32,
        color: Rgb,
        measured: (f32, f32),
        tid: u32,
    },
    Emoji {
        center: P,
        ch: String,
        size: f32,
        rot: f32,
        measured: (f32, f32),
    },
}

/// What part of an object a handle controls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Handle {
    /// Arrow/line control point by index.
    Point(usize),
    /// Rect corner: 0=tl, 1=tr, 2=br, 3=bl (in the box's own rotated frame).
    Corner(usize),
    StepTip,
    /// Text/emoji resize corner 0..4 (tl, tr, br, bl of the rotated box); scales about the centre.
    Resize(usize),
    Rotate,
}

// ---------- arrow curve ----------

/// Samples a Catmull-Rom spline through `pts`. Each sample is tagged with the index
/// of the control segment (pts[i]..pts[i+1]) it belongs to.
pub fn spline_tagged(pts: &[P]) -> Vec<(P, usize)> {
    if pts.len() < 2 {
        return pts.iter().map(|q| (*q, 0)).collect();
    }
    let mut out = vec![(pts[0], 0)];
    for i in 0..pts.len() - 1 {
        let p0 = if i == 0 { pts[0] } else { pts[i - 1] };
        let p1 = pts[i];
        let p2 = pts[i + 1];
        let p3 = if i + 2 < pts.len() { pts[i + 2] } else { pts[i + 1] };
        let steps = ((p1.dist(p2) / 3.0).ceil() as usize).clamp(4, 200);
        for s in 1..=steps {
            let t = s as f32 / steps as f32;
            let t2 = t * t;
            let t3 = t2 * t;
            let f = |a: f32, b: f32, c: f32, d: f32| {
                0.5 * ((2.0 * b)
                    + (-a + c) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
                    + (-a + 3.0 * b - 3.0 * c + d) * t3)
            };
            out.push((p(f(p0.x, p1.x, p2.x, p3.x), f(p0.y, p1.y, p2.y, p3.y)), i));
        }
    }
    out
}

pub fn spline(pts: &[P]) -> Vec<P> {
    spline_tagged(pts).into_iter().map(|(q, _)| q).collect()
}

pub fn head_len(width: f32) -> f32 {
    width * 3.2 + 10.0
}

/// Distance from `q` to segment ab, and the parameter t along it.
pub fn seg_dist(q: P, a: P, b: P) -> (f32, f32) {
    let ab = b.sub(a);
    let l2 = ab.x * ab.x + ab.y * ab.y;
    let t = if l2 < 1e-6 { 0.0 } else { ((q.x - a.x) * ab.x + (q.y - a.y) * ab.y) / l2 };
    let t = t.clamp(0.0, 1.0);
    (q.dist(a.add(ab.mul(t))), t)
}

/// For a click on an arrow's shaft: the index at which to insert a new control point
/// so it lands between the right neighbours.
pub fn bend_insert_index(pts: &[P], q: P) -> usize {
    let s = spline_tagged(pts);
    let mut best = (f32::MAX, 1);
    for w in s.windows(2) {
        let (d, _) = seg_dist(q, w[0].0, w[1].0);
        if d < best.0 {
            best = (d, w[1].1 + 1);
        }
    }
    best.1
}

// ---------- step marker ----------

pub fn step_default_len(r: f32) -> f32 {
    r * 2.6
}
/// How far past the default length you must pull before the pointer lets go.
pub fn step_break_extra(r: f32) -> f32 {
    r * 2.0 + 24.0
}

/// Sticky pointer: the tip sits at the default length until the drag goes past
/// default + break distance, then follows the cursor. Returns (tip, broke_free).
pub fn step_tip(center: P, cursor: P, r: f32, broken: bool) -> (P, bool) {
    let d = cursor.sub(center);
    let len = d.len();
    let def = step_default_len(r);
    let broken = broken || len > def + step_break_extra(r);
    let dir = if len < 2.0 { p(-0.6, 0.8).norm() } else { d.norm() };
    let l = if broken { len.max(r * 1.4) } else { def };
    (center.add(dir.mul(l)), broken)
}

// ---------- boxes for text / emoji ----------

pub fn box_of(o: &Obj) -> Option<(P, (f32, f32), f32)> {
    match o {
        Obj::Text { center, rot, measured, .. } | Obj::Emoji { center, rot, measured, .. } => {
            Some((*center, *measured, *rot))
        }
        Obj::Rect { center, size, rot, .. } => Some((*center, *size, *rot)),
        _ => None,
    }
}

/// Rotated box corners: [tl, tr, br, bl].
pub fn box_corners(center: P, (w, h): (f32, f32), rot: f32) -> [P; 4] {
    let hw = w / 2.0;
    let hh = h / 2.0;
    [p(-hw, -hh), p(hw, -hh), p(hw, hh), p(-hw, hh)].map(|c| center.add(c.rot(rot)))
}

pub fn rotate_handle_pos(center: P, (_, h): (f32, f32), rot: f32, gap: f32) -> P {
    center.add(p(0.0, -h / 2.0 - gap).rot(rot))
}

// ---------- per-object queries ----------

impl Obj {
    /// Handles shown when selected, in image coords. `gap` is the rotate-handle offset.
    pub fn handles(&self, gap: f32) -> Vec<(Handle, P)> {
        match self {
            Obj::Arrow { pts, from, .. } => {
                // An attached tail isn't draggable: it belongs to the text box.
                let skip = usize::from(from.is_some());
                pts.iter().enumerate().skip(skip).map(|(i, q)| (Handle::Point(i), *q)).collect()
            }
            Obj::Rect { center, size, rot, .. } => {
                let k = box_corners(*center, *size, *rot);
                let mut v: Vec<_> = (0..4).map(|i| (Handle::Corner(i), k[i])).collect();
                v.push((Handle::Rotate, rotate_handle_pos(*center, *size, *rot, gap)));
                v
            }
            Obj::Step { tip, .. } => vec![(Handle::StepTip, *tip)],
            Obj::Text { .. } | Obj::Emoji { .. } => {
                let (c, m, r) = box_of(self).unwrap();
                let k = box_corners(c, m, r);
                let mut v: Vec<_> = (0..4).map(|i| (Handle::Resize(i), k[i])).collect();
                v.push((Handle::Rotate, rotate_handle_pos(c, m, r, gap)));
                v
            }
        }
    }

    /// Whether `q` hits the object body; `tol` is the pick tolerance in image px.
    pub fn hit(&self, q: P, tol: f32) -> bool {
        match self {
            Obj::Arrow { pts, width, .. } => {
                let s = spline(pts);
                s.windows(2).any(|w| seg_dist(q, w[0], w[1]).0 <= width / 2.0 + tol)
            }
            Obj::Rect { center, size, rot, width, cross, .. } => {
                let c = box_corners(*center, *size, *rot);
                let t = width / 2.0 + tol;
                let edge = (0..4).any(|i| seg_dist(q, c[i], c[(i + 1) % 4]).0 <= t);
                let diag = *cross && (seg_dist(q, c[0], c[2]).0 <= t || seg_dist(q, c[1], c[3]).0 <= t);
                edge || diag
            }
            Obj::Step { center, tip, r, .. } => q.dist(*center) <= r + tol || seg_dist(q, *center, *tip).0 <= tol + 3.0,
            Obj::Text { .. } | Obj::Emoji { .. } => {
                let (c, (w, h), r) = box_of(self).unwrap();
                let l = q.sub(c).rot(-r);
                l.x.abs() <= w / 2.0 + tol && l.y.abs() <= h / 2.0 + tol
            }
        }
    }

    pub fn translate(&mut self, d: P) {
        match self {
            Obj::Arrow { pts, .. } => pts.iter_mut().for_each(|q| *q = q.add(d)),
            Obj::Rect { center, .. } => *center = center.add(d),
            Obj::Step { center, tip, .. } => {
                *center = center.add(d);
                *tip = tip.add(d);
            }
            Obj::Text { center, .. } | Obj::Emoji { center, .. } => *center = center.add(d),
        }
    }

    /// Scales every length about the origin (positions, widths, font sizes), to render
    /// at `k` image pixels per logical unit.
    pub fn scale(&mut self, k: f32) {
        match self {
            Obj::Arrow { pts, width, .. } => {
                pts.iter_mut().for_each(|q| *q = q.mul(k));
                *width *= k;
            }
            Obj::Rect { center, size, width, .. } => {
                *center = center.mul(k);
                *size = (size.0 * k, size.1 * k);
                *width *= k;
            }
            Obj::Step { center, tip, r, .. } => {
                *center = center.mul(k);
                *tip = tip.mul(k);
                *r *= k;
            }
            Obj::Text { center, size, measured, .. } | Obj::Emoji { center, size, measured, .. } => {
                *center = center.mul(k);
                *size *= k;
                *measured = (measured.0 * k, measured.1 * k);
            }
        }
    }

    pub fn color(&self) -> Option<Rgb> {
        match self {
            Obj::Arrow { color, .. } | Obj::Rect { color, .. } | Obj::Step { color, .. } | Obj::Text { color, .. } => {
                Some(*color)
            }
            Obj::Emoji { .. } => None,
        }
    }

    pub fn set_color(&mut self, c: Rgb) {
        match self {
            Obj::Arrow { color, .. } | Obj::Rect { color, .. } | Obj::Step { color, .. } | Obj::Text { color, .. } => {
                *color = c
            }
            Obj::Emoji { .. } => {}
        }
    }
}

/// Rect from a drag between two points (unrotated).
pub fn rect_from(a: P, b: P) -> (P, (f32, f32)) {
    (a.add(b).mul(0.5), ((b.x - a.x).abs(), (b.y - a.y).abs()))
}

/// The corner opposite corner `i`; it stays put while `i` is dragged.
pub fn opposite_corner(center: P, size: (f32, f32), rot: f32, i: usize) -> P {
    box_corners(center, size, rot)[(i + 2) % 4]
}

/// Box spanned by the fixed corner `o` and the dragged point `q`, in the box's rotated frame.
pub fn box_from_corners(o: P, q: P, rot: f32) -> (P, (f32, f32)) {
    let d = q.sub(o).rot(-rot);
    (o.add(q.sub(o).mul(0.5)), (d.x.abs().max(4.0), d.y.abs().max(4.0)))
}

/// Midpoint of the text box edge nearest `toward`, nudged 3 px outward.
pub fn text_edge_anchor(center: P, measured: (f32, f32), rot: f32, toward: P) -> P {
    let k = box_corners(center, measured, rot);
    (0..4)
        .map(|i| {
            let m = k[i].add(k[(i + 1) % 4]).mul(0.5);
            m.add(m.sub(center).norm().mul(3.0))
        })
        .min_by(|a, b| a.dist(toward).total_cmp(&b.dist(toward)))
        .unwrap_or(center)
}

/// Snaps attached arrow tails onto their text boxes. A tail whose box is gone detaches
/// in place. Returns whether anything moved.
pub fn resolve_attachments(objs: &mut [Obj]) -> bool {
    let boxes: Vec<(u32, P, (f32, f32), f32)> = objs
        .iter()
        .filter_map(|o| match o {
            Obj::Text { tid, center, measured, rot, .. } => Some((*tid, *center, *measured, *rot)),
            _ => None,
        })
        .collect();
    let mut changed = false;
    for o in objs.iter_mut() {
        if let Obj::Arrow { pts, from: from @ Some(_), .. } = o {
            match boxes.iter().find(|b| Some(b.0) == *from) {
                Some(&(_, c, m, r)) if pts.len() >= 2 => {
                    let a = text_edge_anchor(c, m, r, pts[1]);
                    if a.dist(pts[0]) > 0.01 {
                        pts[0] = a;
                        changed = true;
                    }
                }
                _ => *from = None,
            }
        }
    }
    changed
}
