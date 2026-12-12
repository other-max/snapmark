//! The in-place editor: a frozen, dimmed full-screen overlay on every monitor (one
//! layer-shell surface each). Drag a region, then annotate inside it; the region stays
//! resizable. Everything is in global desktop coordinates (logical px, 100% scale).

use std::time::{Duration, Instant};

use cosmic::app::{Settings, Task};
use cosmic::cctk::sctk::output::OutputInfo;
use cosmic::cctk::wayland_client::protocol::wl_output::WlOutput;
use cosmic::iced::event::{wayland, PlatformSpecific};
use cosmic::iced::keyboard::key::Named;
use cosmic::iced::platform_specific::runtime::wayland::layer_surface::{
    IcedOutput, SctkLayerSurfaceSettings,
};
use cosmic::iced::platform_specific::shell::commands::layer_surface::{
    get_layer_surface, Anchor, KeyboardInteractivity, Layer,
};
use cosmic::iced::widget::canvas::{self, Event, Frame, Geometry, Path, Stroke};
use cosmic::iced::widget::container as icontainer;
use cosmic::iced::widget::image::Handle as ImageHandle;
use cosmic::iced::{
    keyboard, mouse, window, Border, Color, Length, Limits, Point, Rectangle, Size, Subscription,
};
use cosmic::widget;
use cosmic::{Core, Element};
use tiny_skia::Pixmap;

use crate::capture::OutputImage;
use crate::doc::{self, p, Handle, Obj, Rgb, P, PALETTE};
use crate::export;
use crate::render::{self, Renderer};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tool { Select, Arrow, Line, Rect, XBox, Step, Text, Emoji }

/// (tool, name for the tooltip, hotkey).
const TOOLS: [(Tool, &str, &str); 8] = [
    (Tool::Select, "Select", "v"),
    (Tool::Arrow, "Arrow", "a"),
    (Tool::Line, "Line", "l"),
    (Tool::Rect, "Box", "b"),
    (Tool::XBox, "X-box", "x"),
    (Tool::Step, "Step incrementor", "i"),
    (Tool::Text, "Text", "t"),
    (Tool::Emoji, "Emoji", "e"),
];

fn tool_icon(t: Tool) -> cosmic::widget::icon::Handle {
    match t {
        Tool::Select => crate::icons::select(),
        Tool::Arrow => crate::icons::arrow(),
        Tool::Line => crate::icons::line(),
        Tool::Rect => crate::icons::rect(),
        Tool::XBox => crate::icons::xbox(),
        Tool::Step => crate::icons::step(),
        Tool::Text => crate::icons::text(),
        Tool::Emoji => crate::icons::emoji(),
    }
}

/// An icon button with a tooltip below it.
fn icon_btn<'a>(icon: cosmic::widget::icon::Handle, tip: String, msg: Msg, on: bool) -> Element<'a, Msg> {
    let b = widget::button::icon(icon).on_press(msg);
    let b = if on { b.class(cosmic::theme::Button::Suggested) } else { b };
    widget::tooltip(b, widget::text::body(tip), widget::tooltip::Position::Bottom).into()
}

const EMOJI: &[&str] = &[
    "✅", "❌", "⚠️", "❗", "❓", "⭐", "🔥", "💡", "👀", "🎯", "📌", "🚫", "👉", "👈", "👆",
    "👇", "➡️", "⬅️", "⬆️", "⬇️", "👍", "👎", "👏", "🙏", "🎉", "💯", "😀", "😂", "😅", "😬",
    "🤔", "😮", "😍", "🙈", "🐛", "🛠️", "⚙️", "🔒", "🔑", "💰", "🧾", "🏦", "📈", "📉", "📅",
    "⏰", "📝", "📎", "📁", "📧", "💬", "📣", "🔗", "🗑️", "🔴", "🟡", "🟢", "🔵", "✔️", "✏️",
];

/// Small / medium / large presets per kind.
const STROKE: [f32; 3] = [3.0, 5.0, 8.0];
const STEP_R: [f32; 3] = [13.0, 17.0, 23.0];
const TEXT_PX: [f32; 3] = [16.0, 22.0, 32.0];
const EMOJI_PX: [f32; 3] = [36.0, 56.0, 84.0];

/// Pick tolerance and handle grab radius, screen px.
const TOL: f32 = 6.0;
const GRAB: f32 = 9.0;
const ROT_GAP: f32 = 28.0;
/// Rough toolbar footprint, for placing it next to the region.
const BAR_W: f32 = 940.0;
const BAR_H: f32 = 52.0;
const EMOJI_ROWS_H: f32 = 96.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region { x: f32, y: f32, w: f32, h: f32 }

impl Region {
    fn from_pts(a: P, b: P) -> Region {
        Region { x: a.x.min(b.x), y: a.y.min(b.y), w: (a.x - b.x).abs(), h: (a.y - b.y).abs() }
    }
    fn contains(&self, q: P) -> bool {
        q.x >= self.x && q.y >= self.y && q.x <= self.x + self.w && q.y <= self.y + self.h
    }
    /// 8 resize handles: (edge mask, position). Mask bits: 1=left 2=right 4=top 8=bottom.
    fn handles(&self) -> [(u8, P); 8] {
        let (l, t, r, b) = (self.x, self.y, self.x + self.w, self.y + self.h);
        let (cx, cy) = ((l + r) / 2.0, (t + b) / 2.0);
        [
            (1 | 4, p(l, t)), (4, p(cx, t)), (2 | 4, p(r, t)), (2, p(r, cy)),
            (2 | 8, p(r, b)), (8, p(cx, b)), (1 | 8, p(l, b)), (1, p(l, cy)),
        ]
    }
    fn on_border(&self, q: P, tol: f32) -> bool {
        let (l, t, r, b) = (self.x, self.y, self.x + self.w, self.y + self.h);
        let in_x = q.x >= l - tol && q.x <= r + tol;
        let in_y = q.y >= t - tol && q.y <= b + tol;
        (in_y && ((q.x - l).abs() <= tol || (q.x - r).abs() <= tol))
            || (in_x && ((q.y - t).abs() <= tol || (q.y - b).abs() <= tol))
    }
}

#[derive(Clone, Debug)]
pub enum Msg {
    Output(OutputInfo, WlOutput),
    Tool(Tool),
    Color(Rgb),
    Size(usize),
    StepDelta(i32),
    Emoji(&'static str),
    Press { q: P, right: bool },
    Move { q: P },
    Release,
    Mods(keyboard::Modifiers),
    Key { key: keyboard::Key, mods: keyboard::Modifiers, text: Option<String> },
    Undo,
    Redo,
    Delete,
    /// Save a file and copy.
    Done,
    /// Copy to the clipboard only.
    Copy,
    Discard,
    Noop,
}

enum Drag {
    None,
    NewRegion { start: P, prev: Option<Region> },
    RegionResize { mask: u8, orig: Region },
    RegionMove { last: P },
    /// New arrow/line/box being drawn, or a new step's pointer being pulled.
    Create { idx: usize, start: P, broken: bool },
    Point { idx: usize, i: usize },
    Corner { idx: usize, fixed: P },
    StepTip { idx: usize, broken: bool },
    Resize { idx: usize, d0: f32, s0: f32 },
    Rotate { idx: usize },
    /// Double-click held on a text box: becomes an attached arrow once it moves.
    PullFrom { text: usize, start: P },
    /// `click_adds`: a click (no movement) on an already-selected arrow adds an anchor.
    Move { idx: usize, start: P, last: P, click_adds: bool },
}

struct Screen {
    image: OutputImage,
    dim: Tiles,
    /// Filled in when the output is announced.
    pos: Option<(f32, f32)>,
    surface: Option<window::Id>,
}

pub struct Editor {
    core: Core,
    outcome: Outcome,
    screens: Vec<Screen>,
    region: Option<Region>,
    /// Region crop of the desktop, and the region it was cut for.
    base: Option<(Pixmap, Region)>,
    objs: Vec<Obj>,
    rend: Renderer,
    view: Option<Tiles>,
    /// The composite the current `view` tiles were cut from.
    last_pm: Option<Pixmap>,
    tool: Tool,
    color: Rgb,
    size: usize,
    emoji: &'static str,
    step_next: u32,
    step_base: u32,
    selected: Option<usize>,
    editing: Option<usize>,
    drag: Drag,
    undo: Vec<Vec<Obj>>,
    redo: Vec<Vec<Obj>>,
    last_press: (Instant, P),
    mods: keyboard::Modifiers,
    next_tid: u32,
    finished: bool,
}

/// The finished composite, handed back to `main` so saving and copying happen after the
/// overlay is gone (no frozen screen, and wl-copy isn't fighting our keyboard grab).
/// The image, and whether to also save it to a file (false = clipboard only).
pub type Outcome = std::sync::Arc<std::sync::Mutex<Option<(export::Rgba, bool)>>>;

pub struct Flags {
    pub images: Vec<OutputImage>,
    pub outcome: Outcome,
}

/// Runs the overlay; returns the annotated region, or None if cancelled.
pub fn run(images: Vec<OutputImage>) -> Option<(export::Rgba, bool)> {
    let outcome: Outcome = Default::default();
    let settings = Settings::default().no_main_window(true).exit_on_close(false);
    if let Err(e) = cosmic::app::run::<Editor>(settings, Flags { images, outcome: outcome.clone() }) {
        eprintln!("snapmark: editor failed: {e}");
    }
    outcome.lock().ok()?.take()
}

/// Images are drawn as tiles. Each tile must stay under the renderer's 2 MB limit for
/// same-frame uploads: anything bigger is uploaded on a worker thread and skipped until
/// it lands, which shows as flicker. 512 × 512 × 4 = 1 MB.
type Tiles = Vec<(Rectangle, ImageHandle)>;
const TILE: u32 = 512;

fn tiles(w: u32, h: u32, rgba: &[u8]) -> Tiles {
    let mut out = Vec::new();
    for ty in (0..h).step_by(TILE as usize) {
        for tx in (0..w).step_by(TILE as usize) {
            let tw = TILE.min(w - tx);
            let th = TILE.min(h - ty);
            let mut buf = Vec::with_capacity((tw * th * 4) as usize);
            for y in ty..ty + th {
                let o = ((y * w + tx) * 4) as usize;
                buf.extend_from_slice(&rgba[o..o + (tw * 4) as usize]);
            }
            out.push((
                Rectangle::new(Point::new(tx as f32, ty as f32), Size::new(tw as f32, th as f32)),
                ImageHandle::from_rgba(tw, th, buf),
            ));
        }
    }
    out
}

/// Like `tiles`, but keeps the old handle for any tile whose pixels are unchanged since
/// `prev`, so a drag only re-uploads the few tiles under what moved.
fn tiles_reusing(pm: &Pixmap, prev: Option<(&Pixmap, &Tiles)>) -> Tiles {
    let (w, h) = (pm.width(), pm.height());
    let prev = prev.filter(|(old, t)| old.width() == w && old.height() == h && !t.is_empty());
    let mut out = Vec::new();
    let mut k = 0;
    for ty in (0..h).step_by(TILE as usize) {
        for tx in (0..w).step_by(TILE as usize) {
            let tw = TILE.min(w - tx);
            let th = TILE.min(h - ty);
            let rows = || (ty..ty + th).map(move |y| (((y * w + tx) * 4) as usize, (tw * 4) as usize));
            let same = prev.is_some_and(|(old, _)| {
                rows().all(|(o, n)| old.data()[o..o + n] == pm.data()[o..o + n])
            });
            let rect = Rectangle::new(Point::new(tx as f32, ty as f32), Size::new(tw as f32, th as f32));
            if same {
                out.push((rect, prev.unwrap().1[k].1.clone()));
            } else {
                let mut buf = Vec::with_capacity((tw * th * 4) as usize);
                for (o, n) in rows() {
                    buf.extend_from_slice(&pm.data()[o..o + n]);
                }
                out.push((rect, ImageHandle::from_rgba(tw, th, buf)));
            }
            k += 1;
        }
    }
    out
}

fn dim_tiles(img: &OutputImage) -> Tiles {
    let dim: Vec<u8> = img
        .rgba
        .chunks_exact(4)
        .flat_map(|c| {
            let f = |v: u8| (v as u16 * 115 / 255) as u8;
            [f(c[0]), f(c[1]), f(c[2]), 255]
        })
        .collect();
    tiles(img.width, img.height, &dim)
}

impl Editor {
    fn snapshot(&mut self) {
        self.undo.push(self.objs.clone());
        if self.undo.len() > 300 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn sync_step_counter(&mut self) {
        let max = self.objs.iter().filter_map(|o| match o { Obj::Step { n, .. } => Some(*n), _ => None }).max();
        self.step_next = max.map_or(self.step_base, |m| m + 1);
    }

    /// Integer pixel rect actually exported for the region.
    fn region_px(r: Region) -> (i32, i32, i32, i32) {
        let x = r.x.round() as i32;
        let y = r.y.round() as i32;
        (x, y, (r.w.round() as i32).max(1), (r.h.round() as i32).max(1))
    }

    /// Copies a global-coordinate rectangle out of the frozen screens (may span several).
    fn crop(&self, r: Region) -> Pixmap {
        let (x, y, w, h) = Self::region_px(r);
        // Area no monitor covers stays transparent (premultiplied zero).
        let mut data = vec![0u8; (w * h * 4) as usize];
        for s in &self.screens {
            let Some((sx, sy)) = s.pos else { continue };
            let (sx, sy) = (sx as i32, sy as i32);
            let (sw, sh) = (s.image.width as i32, s.image.height as i32);
            let ix0 = x.max(sx);
            let iy0 = y.max(sy);
            let ix1 = (x + w).min(sx + sw);
            let iy1 = (y + h).min(sy + sh);
            if ix0 >= ix1 || iy0 >= iy1 {
                continue;
            }
            let n = ((ix1 - ix0) * 4) as usize;
            for gy in iy0..iy1 {
                let src = (((gy - sy) * sw + (ix0 - sx)) * 4) as usize;
                let dst = (((gy - y) * w + (ix0 - x)) * 4) as usize;
                data[dst..dst + n].copy_from_slice(&s.image.rgba[src..src + n]);
            }
        }
        render::pixmap_from_rgba(w as u32, h as u32, data)
    }

    /// Renders the region with its annotations (objects are global; shift to region space).
    fn compose(&mut self, editing: Option<usize>) -> Option<Pixmap> {
        let r = self.region?;
        if r.w < 1.0 || r.h < 1.0 {
            return None;
        }
        let stale = self.base.as_ref().is_none_or(|(_, br)| *br != r);
        if stale {
            self.base = Some((self.crop(r), r));
        }
        let (x, y, _, _) = Self::region_px(r);
        let off = p(-x as f32, -y as f32);
        doc::resolve_attachments(&mut self.objs);
        let mut local: Vec<Obj> = self.objs.clone();
        local.iter_mut().for_each(|o| o.translate(off));
        let pm = self.rend.render(&self.base.as_ref().unwrap().0, &mut local, editing);
        // Bring measured sizes back.
        for (g, l) in self.objs.iter_mut().zip(local) {
            if let (Obj::Text { measured: a, .. }, Obj::Text { measured: b, .. })
            | (Obj::Emoji { measured: a, .. }, Obj::Emoji { measured: b, .. }) = (g, &l)
            {
                *a = *b;
            }
        }
        // A text box that just changed size moves its arrows' tails: draw once more.
        if doc::resolve_attachments(&mut self.objs) {
            let mut local: Vec<Obj> = self.objs.clone();
            local.iter_mut().for_each(|o| o.translate(off));
            return Some(self.rend.render(&self.base.as_ref().unwrap().0, &mut local, editing));
        }
        Some(pm)
    }

    fn refresh(&mut self) {
        let before = self.editing.and_then(|i| match &self.objs[i] {
            Obj::Text { measured, .. } => Some(*measured),
            _ => None,
        });
        let mut pm = self.compose(self.editing);
        // Text being typed keeps its top-left corner still and grows right/down.
        if let (Some(i), Some(m0)) = (self.editing, before) {
            if let Obj::Text { center, measured, rot, .. } = &mut self.objs[i] {
                let d = p(measured.0 - m0.0, measured.1 - m0.1).mul(0.5);
                if d.len() > 0.01 {
                    *center = center.add(d.rot(*rot));
                    pm = self.compose(self.editing);
                }
            }
        }
        match pm {
            Some(pm) => {
                let prev = self.last_pm.as_ref().zip(self.view.as_ref());
                let t = tiles_reusing(&pm, prev);
                self.view = Some(t);
                self.last_pm = Some(pm);
            }
            None => {
                self.view = None;
                self.last_pm = None;
            }
        }
    }

    fn finish_editing(&mut self) {
        if let Some(i) = self.editing.take() {
            if matches!(&self.objs[i], Obj::Text { text, .. } if text.trim().is_empty()) {
                self.objs.remove(i);
                self.selected = None;
                self.drag = Drag::None;
            }
            self.drop_noop_undo();
        }
    }

    /// Drops the newest undo step if it records no change (a click that moved nothing,
    /// a text box that ended up empty, editing that changed nothing).
    fn drop_noop_undo(&mut self) {
        if self.undo.last() == Some(&self.objs) {
            self.undo.pop();
        }
    }

    fn new_obj(&mut self, o: Obj) -> usize {
        self.objs.push(o);
        let i = self.objs.len() - 1;
        self.selected = Some(i);
        i
    }

    /// Topmost arrow/line with a control point near `q`: (object, point index).
    fn arrow_point_at(&self, q: P) -> Option<(usize, usize)> {
        if !self.near_region(q) {
            return None;
        }
        (0..self.objs.len()).rev().find_map(|oi| match &self.objs[oi] {
            Obj::Arrow { pts, from, .. } => pts
                .iter()
                .enumerate()
                .skip(usize::from(from.is_some()))
                .find(|(_, a)| a.dist(q) <= GRAB)
                .map(|(i, _)| (oi, i)),
            _ => None,
        })
    }

    /// Annotations outside the region are invisible, so they can't be picked there.
    fn near_region(&self, q: P) -> bool {
        self.region.is_some_and(|r| {
            q.x >= r.x - GRAB && q.y >= r.y - GRAB && q.x <= r.x + r.w + GRAB && q.y <= r.y + r.h + GRAB
        })
    }

    /// Bounding box of all monitors: (left, top, right, bottom).
    fn desktop(&self) -> (f32, f32, f32, f32) {
        let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for s in &self.screens {
            if let Some((x, y)) = s.pos {
                b = (b.0.min(x), b.1.min(y), b.2.max(x + s.image.width as f32), b.3.max(y + s.image.height as f32));
            }
        }
        b
    }

    fn hovered_arrow(&self, q: P) -> Option<usize> {
        self.arrow_point_at(q)
            .map(|(oi, _)| oi)
            .or_else(|| self.hit_obj(q))
            .filter(|&oi| matches!(self.objs[oi], Obj::Arrow { .. }))
    }

    fn hit_obj(&self, q: P) -> Option<usize> {
        if !self.near_region(q) {
            return None;
        }
        (0..self.objs.len()).rev().find(|&i| self.objs[i].hit(q, TOL))
    }

    fn press(&mut self, q: P, right: bool) {
        let now = Instant::now();
        let double = now.duration_since(self.last_press.0) < Duration::from_millis(400)
            && q.dist(self.last_press.1) < 6.0;
        self.last_press = (now, q);

        if let Some(ei) = self.editing {
            if !right && self.objs[ei].hit(q, TOL) {
                self.drag = Drag::Move { idx: ei, start: q, last: q, click_adds: false };
                return;
            }
            self.finish_editing();
            return;
        }

        if right {
            // Right-click an arrow/line: on a bend anchor removes it, on the shaft adds one.
            if let Some((oi, i)) = self.arrow_point_at(q) {
                let n = match &self.objs[oi] { Obj::Arrow { pts, .. } => pts.len(), _ => 0 };
                if i > 0 && i + 1 < n {
                    self.snapshot();
                    if let Obj::Arrow { pts, .. } = &mut self.objs[oi] {
                        pts.remove(i);
                    }
                    self.selected = Some(oi);
                }
                return;
            }
            if let Some(oi) = self.hit_obj(q).filter(|&i| matches!(self.objs[i], Obj::Arrow { .. })) {
                self.add_anchor(oi, q);
            }
            return;
        }

        // Handles of the selected object.
        if let Some(si) = self.selected {
            let handles = self.objs[si].handles(ROT_GAP);
            if let Some((h, hp)) = handles.iter().rev().find(|(_, hp)| hp.dist(q) <= GRAB).copied() {
                self.snapshot();
                self.drag = match h {
                    Handle::Point(i) => Drag::Point { idx: si, i },
                    Handle::Corner(i) => match &self.objs[si] {
                        Obj::Rect { center, size, rot, .. } => {
                            Drag::Corner { idx: si, fixed: doc::opposite_corner(*center, *size, *rot, i) }
                        }
                        _ => Drag::None,
                    },
                    Handle::StepTip => {
                        let broken = match &self.objs[si] {
                            Obj::Step { center, tip, r, .. } => tip.dist(*center) > doc::step_default_len(*r) + 1.0,
                            _ => false,
                        };
                        Drag::StepTip { idx: si, broken }
                    }
                    Handle::Resize(_) => match &self.objs[si] {
                        Obj::Text { center, size, .. } | Obj::Emoji { center, size, .. } => {
                            Drag::Resize { idx: si, d0: hp.dist(*center).max(1.0), s0: *size }
                        }
                        _ => Drag::None,
                    },
                    Handle::Rotate => Drag::Rotate { idx: si },
                };
                return;
            }
        }

        // Any arrow's anchor (they show on hover): drag just that point.
        if let Some((oi, i)) = self.arrow_point_at(q) {
            self.selected = Some(oi);
            self.snapshot();
            self.drag = Drag::Point { idx: oi, i };
            return;
        }

        // Region resize handles.
        if let Some(r) = self.region {
            if let Some((mask, _)) = r.handles().iter().find(|(_, hp)| hp.dist(q) <= GRAB) {
                self.drag = Drag::RegionResize { mask: *mask, orig: r };
                return;
            }
        }

        // Objects: select and move.
        if let Some(i) = self.hit_obj(q) {
            let was_selected = self.selected == Some(i);
            self.selected = Some(i);
            if matches!(self.objs[i], Obj::Text { .. }) && double {
                // Double-click: drag pulls an arrow out of the box, a plain double-click edits.
                self.drag = Drag::PullFrom { text: i, start: q };
                return;
            }
            if matches!(self.objs[i], Obj::Text { .. }) && self.tool == Tool::Text {
                self.snapshot();
                self.editing = Some(i);
                return;
            }
            self.snapshot();
            let click_adds = was_selected && matches!(self.objs[i], Obj::Arrow { .. });
            self.drag = Drag::Move { idx: i, start: q, last: q, click_adds };
            return;
        }

        // Region border: move the region.
        if let Some(r) = self.region {
            if r.on_border(q, 5.0) {
                self.drag = Drag::RegionMove { last: q };
                return;
            }
        }

        // Outside the region (or none yet): start a new region.
        if !self.region.is_some_and(|r| r.contains(q)) {
            self.selected = None;
            self.drag = Drag::NewRegion { start: q, prev: self.region };
            self.region = Some(Region { x: q.x, y: q.y, w: 0.0, h: 0.0 });
            return;
        }

        // Empty space inside the region: create with the current tool.
        let (color, size) = (self.color, self.size);
        match self.tool {
            Tool::Select => self.selected = None,
            Tool::Arrow | Tool::Line => {
                self.snapshot();
                let idx = self.new_obj(Obj::Arrow {
                    pts: vec![q, q], color, width: STROKE[size], head: self.tool == Tool::Arrow, from: None,
                });
                self.drag = Drag::Create { idx, start: q, broken: false };
            }
            Tool::Rect | Tool::XBox => {
                self.snapshot();
                let idx = self.new_obj(Obj::Rect {
                    center: q, size: (0.0, 0.0), rot: 0.0, color, width: STROKE[size],
                    cross: self.tool == Tool::XBox,
                });
                self.drag = Drag::Create { idx, start: q, broken: false };
            }
            Tool::Step => {
                self.snapshot();
                let r = STEP_R[size];
                let (tip, _) = doc::step_tip(q, q, r, false);
                let n = self.step_next;
                self.step_next += 1;
                let idx = self.new_obj(Obj::Step { n, center: q, tip, color, r });
                self.drag = Drag::Create { idx, start: q, broken: false };
            }
            Tool::Text => {
                self.snapshot();
                let tid = self.next_tid;
                self.next_tid += 1;
                let i = self.new_obj(Obj::Text {
                    center: q, text: String::new(), size: TEXT_PX[size], rot: 0.0, color,
                    measured: (0.0, 0.0), tid,
                });
                self.editing = Some(i);
            }
            Tool::Emoji => {
                self.snapshot();
                self.new_obj(Obj::Emoji {
                    center: q, ch: self.emoji.to_string(), size: EMOJI_PX[size], rot: 0.0,
                    measured: (0.0, 0.0),
                });
                self.tool = Tool::Select;
            }
        }
    }

    fn add_anchor(&mut self, oi: usize, q: P) {
        self.snapshot();
        let mut new_i = None;
        if let Obj::Arrow { pts, .. } = &mut self.objs[oi] {
            let i = doc::bend_insert_index(pts, q);
            pts.insert(i, q);
            new_i = Some(i);
        }
        self.selected = Some(oi);
        if let Some(i) = new_i {
            self.drag = Drag::Point { idx: oi, i };
        }
    }

    fn drag_to(&mut self, q: P) {
        match self.drag {
            Drag::None => {}
            Drag::NewRegion { start, .. } => self.region = Some(Region::from_pts(start, q)),
            Drag::PullFrom { text, start } => {
                if q.dist(start) < 4.0 {
                    return;
                }
                let Obj::Text { tid, center, measured, rot, color, .. } = &self.objs[text] else { return };
                let tail = doc::text_edge_anchor(*center, *measured, *rot, q);
                let (tid, color) = (*tid, *color);
                self.snapshot();
                let idx = self.new_obj(Obj::Arrow {
                    pts: vec![tail, q], color, width: STROKE[self.size], head: true, from: Some(tid),
                });
                self.drag = Drag::Create { idx, start: q, broken: false };
            }
            Drag::RegionResize { mask, orig } => {
                let (mut l, mut t, mut r, mut b) = (orig.x, orig.y, orig.x + orig.w, orig.y + orig.h);
                if mask & 1 != 0 { l = q.x; }
                if mask & 2 != 0 { r = q.x; }
                if mask & 4 != 0 { t = q.y; }
                if mask & 8 != 0 { b = q.y; }
                let mut nr = Region::from_pts(p(l, t), p(r, b));
                nr.w = nr.w.max(8.0);
                nr.h = nr.h.max(8.0);
                self.region = Some(nr);
            }
            Drag::RegionMove { last } => {
                let desk = self.desktop();
                if let Some(r) = &mut self.region {
                    r.x = (r.x + q.x - last.x).clamp(desk.0, (desk.2 - r.w).max(desk.0));
                    r.y = (r.y + q.y - last.y).clamp(desk.1, (desk.3 - r.h).max(desk.1));
                }
                self.drag = Drag::RegionMove { last: q };
            }
            Drag::Create { idx, start, broken } => match &mut self.objs[idx] {
                Obj::Arrow { pts, .. } => *pts.last_mut().unwrap() = q,
                Obj::Rect { center, size, .. } => (*center, *size) = doc::rect_from(start, q),
                Obj::Step { center, tip, r, .. } => {
                    let (t, b) = doc::step_tip(*center, q, *r, broken);
                    *tip = t;
                    self.drag = Drag::Create { idx, start, broken: b };
                }
                _ => {}
            },
            Drag::Point { idx, i } => {
                if let Obj::Arrow { pts, .. } = &mut self.objs[idx] {
                    pts[i] = q;
                }
            }
            Drag::Corner { idx, fixed } => {
                if let Obj::Rect { center, size, rot, .. } = &mut self.objs[idx] {
                    (*center, *size) = doc::box_from_corners(fixed, q, *rot);
                }
            }
            Drag::StepTip { idx, broken } => {
                if let Obj::Step { center, tip, r, .. } = &mut self.objs[idx] {
                    let (t, b) = doc::step_tip(*center, q, *r, broken);
                    *tip = t;
                    self.drag = Drag::StepTip { idx, broken: b };
                }
            }
            Drag::Resize { idx, d0, s0 } => match &mut self.objs[idx] {
                Obj::Text { center, size, .. } => *size = (s0 * q.dist(*center) / d0).clamp(8.0, 400.0).round(),
                Obj::Emoji { center, size, .. } => *size = (s0 * q.dist(*center) / d0).clamp(12.0, 600.0).round(),
                _ => {}
            },
            Drag::Rotate { idx } => {
                if let Obj::Text { center, rot, .. } | Obj::Emoji { center, rot, .. }
                | Obj::Rect { center, rot, .. } = &mut self.objs[idx]
                {
                    let d = q.sub(*center);
                    let mut a = d.y.atan2(d.x) + std::f32::consts::FRAC_PI_2;
                    let quarter = std::f32::consts::FRAC_PI_2;
                    let snapped = (a / quarter).round() * quarter;
                    if (a - snapped).abs() < 4f32.to_radians() {
                        a = snapped;
                    }
                    *rot = a;
                }
            }
            Drag::Move { idx, start, last, click_adds } => {
                self.objs[idx].translate(q.sub(last));
                self.drag = Drag::Move { idx, start, last: q, click_adds };
            }
        }
    }

    fn release(&mut self) {
        match self.drag {
            Drag::PullFrom { text, .. } => {
                // No pull: it was a plain double-click, so edit the text.
                self.snapshot();
                self.editing = Some(text);
                self.drag = Drag::None;
                return;
            }
            Drag::NewRegion { prev, .. } => {
                if self.region.is_some_and(|r| r.w < 6.0 || r.h < 6.0) {
                    self.region = prev;
                }
            }
            Drag::Create { idx, .. } => {
                let tiny = match &self.objs[idx] {
                    Obj::Arrow { pts, .. } => pts[0].dist(*pts.last().unwrap()) < 4.0,
                    Obj::Rect { size, .. } => size.0 < 4.0 || size.1 < 4.0,
                    _ => false,
                };
                if tiny {
                    self.objs.remove(idx);
                    self.undo.pop();
                    self.selected = None;
                }
            }
            Drag::Move { idx, start, last, click_adds } => {
                if click_adds && start.dist(last) < 3.0 {
                    // Undo the sub-pixel wiggle, then add the anchor as its own step.
                    if let Some(prev) = self.undo.pop() {
                        self.objs = prev;
                    }
                    self.drag = Drag::None;
                    self.add_anchor(idx, start);
                    self.drag = Drag::None;
                    return;
                }
            }
            _ => {}
        }
        self.drag = Drag::None;
        if self.editing.is_none() {
            self.drop_noop_undo();
        }
    }

    fn apply_to_selected(&mut self, f: impl FnOnce(&mut Obj)) {
        if let Some(i) = self.selected {
            self.snapshot();
            f(&mut self.objs[i]);
        }
    }

    fn key(&mut self, key: keyboard::Key, mods: keyboard::Modifiers, text: Option<String>) -> Task<Msg> {
        use keyboard::Key;
        let ctrl = mods.control();
        if let Some(ei) = self.editing {
            if ctrl && matches!(key, Key::Named(Named::Enter)) {
                return self.update_msg(Msg::Done);
            }
            if let Obj::Text { text: t, .. } = &mut self.objs[ei] {
                match key {
                    Key::Named(Named::Escape) => self.finish_editing(),
                    Key::Named(Named::Enter) => t.push('\n'),
                    Key::Named(Named::Backspace) => {
                        t.pop();
                    }
                    _ if !ctrl => {
                        if let Some(s) = text {
                            t.extend(s.chars().filter(|c| !c.is_control()));
                        }
                    }
                    _ => {}
                }
            }
            return Task::none();
        }
        match key.as_ref() {
            Key::Character("z") if ctrl && mods.shift() => return self.update_msg(Msg::Redo),
            Key::Character("Z") if ctrl => return self.update_msg(Msg::Redo),
            Key::Character("z") if ctrl => return self.update_msg(Msg::Undo),
            Key::Character("y") if ctrl => return self.update_msg(Msg::Redo),
            Key::Character("c") if ctrl => return self.update_msg(Msg::Copy),
            Key::Character("s") if ctrl => return self.update_msg(Msg::Done),
            Key::Named(Named::Enter) => return self.update_msg(Msg::Done),
            Key::Named(Named::Delete) | Key::Named(Named::Backspace) => return self.update_msg(Msg::Delete),
            Key::Named(Named::Escape) => {
                // Esc backs out one level: selection, then the whole capture.
                if self.selected.is_some() {
                    self.selected = None;
                } else {
                    return self.update_msg(Msg::Discard);
                }
            }
            Key::Character("[") => return self.update_msg(Msg::StepDelta(-1)),
            Key::Character("]") => return self.update_msg(Msg::StepDelta(1)),
            Key::Character(c) if !ctrl => {
                if let Some((t, _, _)) = TOOLS.iter().find(|(_, _, k)| *k == c) {
                    self.tool = *t;
                } else if let Some(d) = c.chars().next().and_then(|ch| ch.to_digit(10)) {
                    if (1..=8).contains(&d) {
                        return self.update_msg(Msg::Color(PALETTE[d as usize - 1]));
                    }
                }
            }
            _ => {}
        }
        Task::none()
    }

    fn finish(&mut self, save: bool) {
        if self.finished {
            return;
        }
        self.finished = true;
        self.finish_editing();
        let Some(pm) = self.compose(None) else { return };
        let img = export::Rgba { width: pm.width(), height: pm.height(), data: render::rgba_from_pixmap(&pm) };
        if let Ok(mut slot) = self.outcome.lock() {
            *slot = Some((img, save));
        }
    }

    fn add_surface(&mut self, info: OutputInfo, output: WlOutput) -> Task<Msg> {
        let Some(name) = info.name.clone() else { return Task::none() };
        let Some(s) = self.screens.iter_mut().find(|s| s.image.name == name) else {
            return Task::none();
        };
        let (lx, ly) = info.logical_position.unwrap_or((0, 0));
        s.pos = Some((lx as f32, ly as f32));
        self.base = None;
        self.refresh();
        let Some(s) = self.screens.iter_mut().find(|s| s.image.name == name) else {
            return Task::none();
        };
        if s.surface.is_some() {
            return Task::none();
        }
        let id = window::Id::unique();
        s.surface = Some(id);
        get_layer_surface(SctkLayerSurfaceSettings {
            id,
            layer: Layer::Overlay,
            keyboard_interactivity: KeyboardInteractivity::Exclusive,
            anchor: Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
            output: IcedOutput::Output(output),
            namespace: "snapmark".into(),
            size: Some((None, None)),
            exclusive_zone: -1,
            size_limits: Limits::NONE.min_width(1.0).min_height(1.0).max_width(100_000.0).max_height(100_000.0),
            ..Default::default()
        })
    }

    fn update_msg(&mut self, msg: Msg) -> Task<Msg> {
        let mut changed = true;
        match msg {
            Msg::Output(info, output) => return self.add_surface(info, output),
            Msg::Noop => changed = false,
            Msg::Tool(t) => {
                self.finish_editing();
                self.tool = t;
            }
            Msg::Color(c) => {
                self.color = c;
                self.apply_to_selected(|o| o.set_color(c));
            }
            Msg::Size(s) => {
                self.size = s;
                self.apply_to_selected(|o| match o {
                    Obj::Arrow { width, .. } | Obj::Rect { width, .. } => *width = STROKE[s],
                    Obj::Step { r, center, tip, .. } => {
                        let d = tip.sub(*center);
                        let stuck = (d.len() - doc::step_default_len(*r)).abs() < 1.0;
                        *r = STEP_R[s];
                        if stuck {
                            *tip = center.add(d.norm().mul(doc::step_default_len(*r)));
                        }
                    }
                    Obj::Text { size, .. } => *size = TEXT_PX[s],
                    Obj::Emoji { size, .. } => *size = EMOJI_PX[s],
                });
            }
            Msg::StepDelta(d) => {
                let sel_step = self.selected.filter(|&i| matches!(self.objs[i], Obj::Step { .. }));
                if let Some(i) = sel_step {
                    self.snapshot();
                    if let Obj::Step { n, .. } = &mut self.objs[i] {
                        *n = (*n as i32 + d).max(1) as u32;
                    }
                    self.sync_step_counter();
                } else {
                    self.step_next = (self.step_next as i32 + d).max(1) as u32;
                    if !self.objs.iter().any(|o| matches!(o, Obj::Step { .. })) {
                        self.step_base = self.step_next;
                    }
                }
            }
            Msg::Emoji(e) => {
                self.emoji = e;
                self.tool = Tool::Emoji;
                changed = false;
            }
            Msg::Press { q, right } => self.press(q, right),
            Msg::Move { q } => {
                if matches!(self.drag, Drag::None) {
                    changed = false;
                } else {
                    self.drag_to(q);
                }
            }
            Msg::Release => {
                changed = !matches!(self.drag, Drag::None);
                self.release();
            }
            Msg::Mods(m) => {
                self.mods = m;
                changed = false;
            }
            Msg::Key { key, mods, text } => {
                let t = self.key(key, mods, text);
                self.refresh();
                return t;
            }
            Msg::Undo | Msg::Redo | Msg::Delete if !matches!(self.drag, Drag::None) => changed = false,
            Msg::Undo => {
                if let Some(prev) = self.undo.pop() {
                    self.redo.push(std::mem::replace(&mut self.objs, prev));
                    self.selected = None;
                    self.editing = None;
                    self.sync_step_counter();
                }
            }
            Msg::Redo => {
                if let Some(next) = self.redo.pop() {
                    self.undo.push(std::mem::replace(&mut self.objs, next));
                    self.selected = None;
                    self.editing = None;
                    self.sync_step_counter();
                }
            }
            Msg::Delete => {
                if let Some(i) = self.selected.take() {
                    self.snapshot();
                    self.objs.remove(i);
                    self.editing = None;
                    self.sync_step_counter();
                }
            }
            m @ (Msg::Done | Msg::Copy) => {
                if !self.region.is_some_and(|r| r.w >= 1.0 && r.h >= 1.0) {
                    return Task::none();
                }
                self.finish(matches!(m, Msg::Done));
                return cosmic::iced::exit();
            }
            Msg::Discard => {
                self.finished = true;
                return cosmic::iced::exit();
            }
        }
        if changed {
            self.refresh();
        }
        Task::none()
    }

    fn btn<'a>(label: &'a str, msg: Msg, on: bool) -> Element<'a, Msg> {
        let b = widget::button::text(label).on_press(msg);
        if on { b.class(cosmic::theme::Button::Suggested).into() } else { b.into() }
    }

    fn toolbar(&self) -> Element<'_, Msg> {
        let mut row = widget::Row::new().spacing(4).align_y(cosmic::iced::Alignment::Center);
        for (t, name, key) in TOOLS {
            let tip = format!("{name}  ({})", key.to_uppercase());
            row = row.push(icon_btn(tool_icon(t), tip, Msg::Tool(t), self.tool == t));
        }
        row = row.push(widget::Space::new().width(8));
        for c in PALETTE {
            let sel = c == self.color;
            let swatch = widget::container(widget::Space::new().width(18).height(18)).class(
                cosmic::theme::Container::custom(move |theme| icontainer::Style {
                    background: Some(Color::from_rgb8(c.0, c.1, c.2).into()),
                    border: Border {
                        radius: 9.0.into(),
                        width: if sel { 3.0 } else { 1.0 },
                        color: if sel { theme.cosmic().accent_color().into() } else { Color::from_rgba8(128, 128, 128, 0.7) },
                    },
                    ..Default::default()
                }),
            );
            let n = PALETTE.iter().position(|x| *x == c).unwrap_or(0) + 1;
            row = row.push(widget::tooltip(
                widget::button::custom(swatch).padding(3).class(cosmic::theme::Button::Text).on_press(Msg::Color(c)),
                widget::text::body(format!("Colour  ({n})")),
                widget::tooltip::Position::Bottom,
            ));
        }
        row = row.push(widget::Space::new().width(8));
        for (i, l) in ["S", "M", "L"].into_iter().enumerate() {
            row = row.push(Self::btn(l, Msg::Size(i), self.size == i));
        }
        row = row.push(widget::Space::new().width(8));
        let step_label = match self.selected.map(|i| &self.objs[i]) {
            Some(Obj::Step { n, .. }) => format!("Step {n}"),
            _ => format!("Next {}", self.step_next),
        };
        row = row
            .push(icon_btn(crate::icons::minus(), "Lower step number  ([)".into(), Msg::StepDelta(-1), false))
            .push(widget::text::body(step_label))
            .push(icon_btn(crate::icons::plus(), "Raise step number  (])".into(), Msg::StepDelta(1), false))
            .push(widget::Space::new().width(8))
            .push(icon_btn(crate::icons::undo(), "Undo  (Ctrl+Z)".into(), Msg::Undo, false))
            .push(icon_btn(crate::icons::redo(), "Redo  (Ctrl+Shift+Z)".into(), Msg::Redo, false))
            .push(widget::Space::new().width(8))
            .push(icon_btn(crate::icons::close(), "Discard  (Esc)".into(), Msg::Discard, false))
            .push(icon_btn(crate::icons::copy(), "Copy to clipboard  (Ctrl+C)".into(), Msg::Copy, false))
            .push(icon_btn(crate::icons::copy_save(), "Copy and save  (Enter or Ctrl+S)".into(), Msg::Done, true));

        let mut col = widget::Column::new().spacing(6).push(row);
        if self.tool == Tool::Emoji {
            let em: Vec<Element<Msg>> = EMOJI
                .iter()
                .map(|e| {
                    let b = widget::button::text(*e).on_press(Msg::Emoji(e));
                    if *e == self.emoji { b.class(cosmic::theme::Button::Suggested).into() } else { b.class(cosmic::theme::Button::Text).into() }
                })
                .collect();
            col = col.push(widget::container(widget::flex_row(em).spacing(2)).width(Length::Fixed(BAR_W - 24.0)));
        }
        let card = widget::container(col).padding([6, 10]).class(Self::card_style());
        // Swallow clicks on the card's background so they don't reach the canvas.
        widget::mouse_area(card).on_press(Msg::Noop).into()
    }

    fn card_style() -> cosmic::theme::Container<'static> {
        cosmic::theme::Container::custom(|theme| icontainer::Style {
            background: Some(Color::from(theme.cosmic().bg_color()).into()),
            border: Border { radius: 12.0.into(), width: 1.0, color: Color::from_rgba8(255, 255, 255, 0.12) },
            shadow: cosmic::iced::Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.45),
                offset: cosmic::iced::Vector::new(0.0, 4.0),
                blur_radius: 16.0,
            },
            ..Default::default()
        })
    }

    /// Index of the screen that shows the toolbar: the one under the region's
    /// bottom-centre, else the one with the most of the region on it.
    fn toolbar_screen(&self, r: Region) -> Option<usize> {
        let a = p(r.x + r.w / 2.0, r.y + r.h);
        let inside = |s: &Screen| {
            s.pos.is_some_and(|(sx, sy)| {
                a.x >= sx && a.x < sx + s.image.width as f32 && a.y >= sy - 1.0 && a.y <= sy + s.image.height as f32
            })
        };
        if let Some(i) = self.screens.iter().position(inside) {
            return Some(i);
        }
        let overlap = |s: &Screen| -> f32 {
            let Some((sx, sy)) = s.pos else { return 0.0 };
            let w = (r.x + r.w).min(sx + s.image.width as f32) - r.x.max(sx);
            let h = (r.y + r.h).min(sy + s.image.height as f32) - r.y.max(sy);
            w.max(0.0) * h.max(0.0)
        };
        (0..self.screens.len()).max_by(|&i, &j| overlap(&self.screens[i]).total_cmp(&overlap(&self.screens[j])))
    }

    /// Where the toolbar goes on screen `si` (local coords), if on this screen at all.
    fn toolbar_pos(&self, si: usize) -> Option<Point> {
        let r = self.region?;
        if matches!(self.drag, Drag::NewRegion { .. }) || self.toolbar_screen(r) != Some(si) {
            return None;
        }
        let s = &self.screens[si];
        let (sx, sy) = s.pos?;
        let (sw, sh) = (s.image.width as f32, s.image.height as f32);
        let h = BAR_H + if self.tool == Tool::Emoji { EMOJI_ROWS_H } else { 0.0 };
        let x = (r.x + r.w / 2.0 - sx - BAR_W / 2.0).clamp(8.0, (sw - BAR_W - 8.0).max(8.0));
        let mut y = r.y + r.h - sy + 12.0;
        if y + h > sh - 8.0 {
            y = r.y - sy - h - 12.0;
        }
        if y < 8.0 {
            y = (r.y + r.h - sy - h - 12.0).clamp(8.0, (sh - h - 8.0).max(8.0));
        }
        Some(Point::new(x, y))
    }
}

impl cosmic::Application for Editor {
    type Executor = cosmic::executor::Default;
    type Flags = Flags;
    type Message = Msg;
    const APP_ID: &'static str = "dev.snapmark.Snapmark";

    fn core(&self) -> &Core { &self.core }
    fn core_mut(&mut self) -> &mut Core { &mut self.core }

    fn init(core: Core, flags: Flags) -> (Self, Task<Msg>) {
        let screens = flags
            .images
            .into_iter()
            .map(|image| Screen { dim: dim_tiles(&image), image, pos: None, surface: None })
            .collect();
        let ed = Editor {
            core,
            outcome: flags.outcome,
            screens,
            region: None,
            base: None,
            objs: Vec::new(),
            rend: Renderer::new(),
            view: None,
            last_pm: None,
            tool: Tool::Arrow,
            color: PALETTE[0],
            size: 1,
            emoji: EMOJI[0],
            step_next: 1,
            step_base: 1,
            selected: None,
            editing: None,
            drag: Drag::None,
            undo: Vec::new(),
            redo: Vec::new(),
            last_press: (Instant::now() - Duration::from_secs(10), p(-99.0, -99.0)),
            mods: keyboard::Modifiers::default(),
            next_tid: 0,
            finished: false,
        };
        let mut ed = ed;
        // Debug/demo: SNAPMARK_DEBUG_REGION="x,y,w,h" starts with a region and samples.
        if let Some(v) = std::env::var("SNAPMARK_DEBUG_REGION").ok() {
            let n: Vec<f32> = v.split(',').filter_map(|t| t.trim().parse().ok()).collect();
            if n.len() == 4 {
                let (x, y, w, h) = (n[0], n[1], n[2], n[3]);
                ed.region = Some(Region { x, y, w, h });
                ed.objs.push(Obj::Arrow { pts: vec![p(x + 40.0, y + 60.0), p(x + 180.0, y + 20.0), p(x + 320.0, y + 120.0)], color: PALETTE[0], width: 5.0, head: true, from: None });
                ed.objs.push(Obj::Rect { center: p(x + w - 140.0, y + 90.0), size: (180.0, 90.0), rot: 0.2, color: PALETTE[4], width: 5.0, cross: false });
                ed.objs.push(Obj::Text { center: p(x + 160.0, y + h - 60.0), text: "Rotated text".into(), size: 22.0, rot: -0.15, color: PALETTE[2], measured: (0.0, 0.0), tid: 0 });
                ed.next_tid = 1;
                ed.selected = Some(2);
            }
        }
        (ed, Task::none())
    }

    fn subscription(&self) -> Subscription<Msg> {
        cosmic::iced::event::listen_with(|e, _, _| match e {
            cosmic::iced::Event::PlatformSpecific(PlatformSpecific::Wayland(wayland::Event::Output(
                wayland::OutputEvent::Created(Some(info)),
                output,
            ))) => Some(Msg::Output(info, output)),
            cosmic::iced::Event::PlatformSpecific(PlatformSpecific::Wayland(wayland::Event::Output(
                wayland::OutputEvent::InfoUpdate(info),
                output,
            ))) => Some(Msg::Output(info, output)),
            _ => None,
        })
    }

    fn update(&mut self, msg: Msg) -> Task<Msg> {
        self.update_msg(msg)
    }

    fn view(&self) -> Element<'_, Msg> {
        widget::Space::new().into()
    }

    fn view_window(&self, id: window::Id) -> Element<'_, Msg> {
        let Some(si) = self.screens.iter().position(|s| s.surface == Some(id)) else {
            return widget::Space::new().into();
        };
        // Images and shapes on separate layers: within one layer the renderer paints
        // shapes before images, which would hide every handle under the screenshot.
        let images = widget::canvas(Images { ed: self, si }).width(Length::Fill).height(Length::Fill);
        let overlay = widget::canvas(View { ed: self, si }).width(Length::Fill).height(Length::Fill);
        let mut layers: Vec<Element<Msg>> = vec![images.into(), overlay.into()];
        if let Some(pos) = self.toolbar_pos(si) {
            layers.push(cosmic::iced::widget::pin(self.toolbar()).position(pos).width(Length::Fill).height(Length::Fill).into());
        } else if self.region.is_none() {
            let hint = widget::mouse_area(
                widget::container(widget::text::body("Drag to select a region  ·  Esc to cancel"))
                    .padding([8, 14])
                    .class(Self::card_style()),
            )
            .on_press(Msg::Noop);
            let w = self.screens[si].image.width as f32;
            layers.push(
                cosmic::iced::widget::pin(hint).position(Point::new(w / 2.0 - 160.0, 24.0))
                    .width(Length::Fill).height(Length::Fill).into(),
            );
        }
        cosmic::iced::widget::stack(layers).into()
    }
}

struct View<'a> {
    ed: &'a Editor,
    si: usize,
}

impl View<'_> {
    fn origin(&self) -> (f32, f32) {
        self.ed.screens[self.si].pos.unwrap_or((0.0, 0.0))
    }
    fn to_global(&self, bounds: Rectangle, pt: Point) -> P {
        let (ox, oy) = self.origin();
        p(pt.x - bounds.x + ox, pt.y - bounds.y + oy)
    }
}

struct Images<'a> {
    ed: &'a Editor,
    si: usize,
}

impl canvas::Program<Msg, cosmic::Theme, cosmic::Renderer> for Images<'_> {
    type State = ();

    fn draw(&self, _: &(), renderer: &cosmic::Renderer, _: &cosmic::Theme, bounds: Rectangle,
        _: mouse::Cursor) -> Vec<Geometry<cosmic::Renderer>> {
        let ed = self.ed;
        let s = &ed.screens[self.si];
        let (ox, oy) = s.pos.unwrap_or((0.0, 0.0));
        let mut frame = Frame::new(renderer, bounds.size());
        for (r, h) in &s.dim {
            frame.draw_image(*r, h);
        }
        if let (Some(r), Some(view)) = (ed.region, &ed.view) {
            let (x, y, _, _) = Editor::region_px(r);
            let (lx, ly) = (x as f32 - ox, y as f32 - oy);
            for (t, h) in view {
                frame.draw_image(Rectangle::new(Point::new(t.x + lx, t.y + ly), t.size()), h);
            }
        }
        vec![frame.into_geometry()]
    }
}

fn handle_dot(frame: &mut Frame<cosmic::Renderer>, at: Point, r: f32, accent: Color) {
    let c = Path::circle(at, r);
    frame.fill(&c, Color::WHITE);
    frame.stroke(&c, Stroke::default().with_color(accent).with_width(2.0));
}

impl canvas::Program<Msg, cosmic::Theme, cosmic::Renderer> for View<'_> {
    /// The arrow currently showing hover anchors.
    type State = Option<usize>;

    fn update(&self, state: &mut Option<usize>, event: &Event, bounds: Rectangle, cursor: mouse::Cursor)
        -> Option<canvas::Action<Msg>> {
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(b)) => {
                let pos = cursor.position_over(bounds)?;
                let right = match b {
                    mouse::Button::Left => false,
                    mouse::Button::Right => true,
                    _ => return None,
                };
                Some(canvas::Action::publish(Msg::Press { q: self.to_global(bounds, pos), right }).and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if matches!(self.ed.drag, Drag::None) {
                    // Hover feedback (anchor dots) is drawn here: redraw only when the
                    // hovered arrow changes.
                    let q = self.to_global(bounds, *position);
                    let h = self.ed.hovered_arrow(q);
                    if h != *state {
                        *state = h;
                        return Some(canvas::Action::request_redraw());
                    }
                    return None;
                }
                Some(canvas::Action::publish(Msg::Move { q: self.to_global(bounds, *position) }).and_capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(_)) => {
                if matches!(self.ed.drag, Drag::None) {
                    return None;
                }
                Some(canvas::Action::publish(Msg::Release).and_capture())
            }
            Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => Some(canvas::Action::publish(Msg::Mods(*m))),
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, text, .. }) => {
                Some(canvas::Action::publish(Msg::Key {
                    key: key.clone(),
                    mods: *modifiers,
                    text: text.as_ref().map(|t| t.to_string()),
                }).and_capture())
            }
            _ => None,
        }
    }

    fn draw(&self, _: &Option<usize>, renderer: &cosmic::Renderer, theme: &cosmic::Theme, bounds: Rectangle,
        cursor: mouse::Cursor) -> Vec<Geometry<cosmic::Renderer>> {
        let ed = self.ed;
        let (ox, oy) = self.origin();
        let mut frame = Frame::new(renderer, bounds.size());
        let accent: Color = theme.cosmic().accent_color().into();
        let to_l = |q: P| Point::new(q.x - ox, q.y - oy);

        if let Some(r) = ed.region {
            let (x, y, w, h) = Editor::region_px(r);
            let tl = to_l(p(x as f32, y as f32));
            frame.stroke(
                &Path::rectangle(tl, Size::new(w as f32, h as f32)),
                Stroke::default().with_color(accent).with_width(1.5),
            );
            for (_, hp) in r.handles() {
                let c = to_l(hp);
                let sq = Path::rectangle(Point::new(c.x - 4.5, c.y - 4.5), Size::new(9.0, 9.0));
                frame.fill(&sq, Color::WHITE);
                frame.stroke(&sq, Stroke::default().with_color(accent).with_width(1.5));
            }
            frame.fill_text(canvas::Text {
                content: format!("{w} × {h}"),
                position: Point::new(tl.x, tl.y - 22.0),
                color: Color::WHITE,
                size: 13.0.into(),
                ..Default::default()
            });
        }

        // Anchor dots on the arrow/line under the pointer (screen-only, never exported).
        if let Some(pos) = cursor.position_over(bounds) {
            let q = self.to_global(bounds, pos);
            if let Some(oi) = ed.hovered_arrow(q).filter(|&oi| Some(oi) != ed.selected) {
                if let Obj::Arrow { pts, .. } = &ed.objs[oi] {
                    for a in pts {
                        handle_dot(&mut frame, to_l(*a), 4.5, accent);
                    }
                }
            }
        }

        if let Some(si) = ed.selected {
            let o = &ed.objs[si];
            if let Some((c, m, r)) = doc::box_of(o) {
                let k = doc::box_corners(c, m, r);
                let outline = Path::new(|b| {
                    b.move_to(to_l(k[0]));
                    for q in &k[1..] {
                        b.line_to(to_l(*q));
                    }
                    b.close();
                });
                frame.stroke(&outline, Stroke::default().with_color(accent).with_width(1.0));
                let top = k[0].add(k[1]).mul(0.5);
                let rh = doc::rotate_handle_pos(c, m, r, ROT_GAP);
                frame.stroke(&Path::line(to_l(top), to_l(rh)), Stroke::default().with_color(accent).with_width(1.0));
            }
            for (hk, q) in o.handles(ROT_GAP) {
                let bend = matches!((hk, o), (Handle::Point(i), Obj::Arrow { pts, .. }) if i > 0 && i + 1 < pts.len());
                handle_dot(&mut frame, to_l(q), if bend { 5.0 } else { 6.5 }, accent);
                if hk == Handle::Rotate {
                    frame.fill(&Path::circle(to_l(q), 2.0), accent);
                }
            }
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(&self, _: &Option<usize>, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        let Some(pos) = cursor.position_over(bounds) else { return mouse::Interaction::default() };
        let ed = self.ed;
        if !matches!(ed.drag, Drag::None) {
            return mouse::Interaction::Grabbing;
        }
        let q = self.to_global(bounds, pos);
        if let Some(si) = ed.selected {
            if ed.objs[si].handles(ROT_GAP).iter().any(|(_, hp)| hp.dist(q) <= GRAB) {
                return mouse::Interaction::Grab;
            }
        }
        if ed.arrow_point_at(q).is_some() {
            return mouse::Interaction::Grab;
        }
        if let Some(r) = ed.region {
            if let Some((mask, _)) = r.handles().iter().find(|(_, hp)| hp.dist(q) <= GRAB) {
                return match *mask {
                    5 | 10 => mouse::Interaction::ResizingDiagonallyDown,
                    6 | 9 => mouse::Interaction::ResizingDiagonallyUp,
                    1 | 2 => mouse::Interaction::ResizingHorizontally,
                    _ => mouse::Interaction::ResizingVertically,
                };
            }
        }
        if ed.hit_obj(q).is_some() {
            return mouse::Interaction::Pointer;
        }
        match ed.region {
            Some(r) if r.on_border(q, 5.0) => mouse::Interaction::Move,
            Some(r) if r.contains(q) => match ed.tool {
                Tool::Select => mouse::Interaction::default(),
                Tool::Text => mouse::Interaction::Text,
                _ => mouse::Interaction::Crosshair,
            },
            _ => mouse::Interaction::Crosshair,
        }
    }
}
