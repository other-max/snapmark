//! The in-place editor: a frozen, dimmed full-screen overlay on every monitor (one
//! layer-shell surface each on Wayland, one borderless top-level window each on macOS
//! and Windows).
//! Drag a region, then annotate inside it; the region stays resizable.
//!
//! Coordinates are global desktop logical units throughout (points on macOS). Each
//! monitor's image has its own pixels-per-unit `scale`; the region is cropped and the
//! annotations drawn at the highest scale it touches, so a Retina or 200% monitor
//! exports at its native resolution.
//!
//! - `mod.rs`: state, messages, rendering the region, the app lifecycle.
//! - `input.rs`: mouse and keyboard: what a press, drag, release or key does.
//! - `view.rs`: the toolbar and the canvases that draw the overlay.
//! - `image.rs`: tiles and cropping.

mod image;
mod input;
mod view;

use std::time::{Duration, Instant};

use cosmic::app::{Settings, Task};
#[cfg(target_os = "linux")]
use cosmic::cctk::sctk::output::OutputInfo;
#[cfg(target_os = "linux")]
use cosmic::cctk::wayland_client::protocol::wl_output::WlOutput;
#[cfg(target_os = "linux")]
use cosmic::iced::Limits;
#[cfg(target_os = "linux")]
use cosmic::iced::event::{PlatformSpecific, wayland};
#[cfg(target_os = "linux")]
use cosmic::iced::platform_specific::runtime::wayland::layer_surface::{IcedOutput, SctkLayerSurfaceSettings};
#[cfg(target_os = "linux")]
use cosmic::iced::platform_specific::shell::commands::layer_surface::{
    Anchor, KeyboardInteractivity, Layer, get_layer_surface,
};
#[cfg(not(target_os = "linux"))]
use cosmic::iced::{Point, Size};
use cosmic::iced::{Subscription, keyboard, window};
use cosmic::widget;
use cosmic::{Core, Element};
use tiny_skia::Pixmap;

use self::image::{Placed, Tiles};
use crate::config::{State, ToolPref};
use crate::export;
use crate::keys::{Keymap, PhysicalFix};
use crate::model::{self, Obj, P, PALETTE, Rgb, p};
use crate::platform::OutputImage;
use crate::platform::layout::{PhysicalMonitor, pixel_to_logical};
use crate::render::{self, Renderer};
use crate::tools::{EMOJI_PX, STEP_R, STROKE, TEXT_PX, TOOLS, Tool, size_index};

const EMOJI: &[&str] = &[
    "✅", "❌", "⚠️", "❗", "❓", "⭐", "🔥", "💡", "👀", "🎯", "📌", "🚫", "👉", "👈", "👆", "👇", "➡️", "⬅️", "⬆️",
    "⬇️", "👍", "👎", "👏", "🙏", "🎉", "💯", "😀", "😂", "😅", "😬", "🤔", "😮", "😍", "🙈", "🐛", "🛠️", "⚙️", "🔒",
    "🔑", "💰", "🧾", "🏦", "📈", "📉", "📅", "⏰", "📝", "📎", "📁", "📧", "💬", "📣", "🔗", "🗑️", "🔴", "🟡", "🟢",
    "🔵", "✔️", "✏️",
];

/// Pick tolerance and handle grab radius, logical units.
const TOL: f32 = 6.0;
const GRAB: f32 = 9.0;
const ROT_GAP: f32 = 28.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Region {
    fn from_pts(a: P, b: P) -> Region {
        Region { x: a.x.min(b.x), y: a.y.min(b.y), w: (a.x - b.x).abs(), h: (a.y - b.y).abs() }
    }
    fn contains(&self, q: P) -> bool {
        q.x >= self.x && q.y >= self.y && q.x <= self.x + self.w && q.y <= self.y + self.h
    }
    fn intersects(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        self.x < x + w && x < self.x + self.w && self.y < y + h && y < self.y + self.h
    }
    /// 8 resize handles: (edge mask, position). Mask bits: 1=left 2=right 4=top 8=bottom.
    fn handles(&self) -> [(u8, P); 8] {
        let (l, t, r, b) = (self.x, self.y, self.x + self.w, self.y + self.h);
        let (cx, cy) = ((l + r) / 2.0, (t + b) / 2.0);
        [
            (1 | 4, p(l, t)),
            (4, p(cx, t)),
            (2 | 4, p(r, t)),
            (2, p(r, cy)),
            (2 | 8, p(r, b)),
            (8, p(cx, b)),
            (1 | 8, p(l, b)),
            (1, p(l, cy)),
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
    #[cfg(target_os = "linux")]
    Output(OutputInfo, WlOutput),
    Tool(Tool),
    Color(Rgb),
    Size(usize),
    StepDelta(i32),
    Emoji(&'static str),
    Press {
        q: P,
        right: bool,
    },
    Move {
        q: P,
    },
    Release,
    Mods(keyboard::Modifiers),
    Key {
        key: keyboard::Key,
        physical: keyboard::key::Physical,
        mods: keyboard::Modifiers,
        text: Option<String>,
    },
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
    NewRegion {
        start: P,
        prev: Option<Region>,
    },
    RegionResize {
        mask: u8,
        orig: Region,
    },
    RegionMove {
        last: P,
    },
    /// New arrow/line/box being drawn, or a new step's pointer being pulled.
    Create {
        idx: usize,
        start: P,
        broken: bool,
    },
    Point {
        idx: usize,
        i: usize,
    },
    Corner {
        idx: usize,
        fixed: P,
    },
    StepTip {
        idx: usize,
        broken: bool,
    },
    Resize {
        idx: usize,
        d0: f32,
        s0: f32,
    },
    Rotate {
        idx: usize,
    },
    /// Shift-press on a text box: becomes an attached arrow once it moves.
    PullFrom {
        text: usize,
        start: P,
    },
    /// `click_adds`: a click (no movement) on an already-selected arrow adds an anchor.
    /// `click_edits`: a click (no movement) on a text box starts typing in it.
    Move {
        idx: usize,
        start: P,
        last: P,
        click_adds: bool,
        click_edits: bool,
    },
}

struct Screen {
    image: OutputImage,
    dim: Tiles,
    /// The monitor at full brightness, shown inside the region while it is being
    /// dragged out (see `Editor::live_region`).
    full: Tiles,
    /// Top-left corner, logical units. Wayland fills it in when the output is announced.
    pos: Option<(f32, f32)>,
    /// Image pixels per logical unit.
    scale: f32,
    surface: Option<window::Id>,
}

impl Screen {
    fn new(image: OutputImage) -> Screen {
        Screen {
            dim: image::dim_tiles(&image),
            full: image::full_tiles(&image),
            pos: image.pos,
            scale: image.scale.unwrap_or(1.0),
            image,
            surface: None,
        }
    }

    /// Size in logical units.
    fn size(&self) -> (f32, f32) {
        (self.image.width as f32 / self.scale, self.image.height as f32 / self.scale)
    }

    /// Its place in physical desktop pixels, where the capture gave one (Windows).
    fn physical(&self) -> Option<PhysicalMonitor> {
        let (x, y) = self.image.pixel_pos?;
        Some(PhysicalMonitor { x, y, w: self.image.width as i32, h: self.image.height as i32, scale: self.scale })
    }

    fn placed(&self) -> Option<Placed<'_>> {
        Some(Placed { image: &self.image, pos: self.pos?, scale: self.scale })
    }
}

pub struct Editor {
    core: Core,
    outcome: Outcome,
    screens: Vec<Screen>,
    region: Option<Region>,
    /// Region crop of the desktop, the region and scale it was cut for.
    base: Option<(Pixmap, Region, f32)>,
    objs: Vec<Obj>,
    rend: Renderer,
    /// The composite, as tiles in its own pixels, and the scale it was drawn at.
    view: Option<(Tiles, f32)>,
    /// The composite the current `view` tiles were cut from.
    last_pm: Option<Pixmap>,
    tool: Tool,
    /// The tool before the current one; right-click on empty space switches back to it.
    prev_tool: Tool,
    /// Colour and size per tool, indexed like TOOLS; saved between captures.
    prefs: [(Rgb, usize); 8],
    keys: Keymap,
    keyfix: PhysicalFix,
    emoji: &'static str,
    step_next: u32,
    step_base: u32,
    selected: Option<usize>,
    /// The text object being typed in, and the caret's byte offset in its text.
    editing: Option<usize>,
    caret: usize,
    drag: Drag,
    undo: Vec<Vec<Obj>>,
    redo: Vec<Vec<Obj>>,
    last_press: (Instant, P),
    mods: keyboard::Modifiers,
    next_tid: u32,
    finished: bool,
}

/// The finished composite, handed back to `run`'s caller so saving and copying happen
/// after the overlay is gone (no frozen screen, and the clipboard isn't fighting our
/// keyboard grab). The image, and whether to also save it to a file (false = clipboard
/// only).
type Outcome = std::sync::Arc<std::sync::Mutex<Option<Finished>>>;

/// What the editor hands back when the user copies or saves.
pub struct Finished {
    pub image: export::Rgba,
    /// Also save a file (false: clipboard only).
    pub save: bool,
    /// Image pixels per logical unit, so the shadow can match the on-screen size.
    pub scale: f32,
}

pub struct Flags {
    images: Vec<OutputImage>,
    outcome: Outcome,
    keys: Keymap,
}

/// Runs the overlay; returns the annotated region and whether to save it, or None if
/// cancelled.
pub fn run(images: Vec<OutputImage>, keys: Keymap) -> Option<Finished> {
    let outcome: Outcome = Default::default();
    let settings = Settings::default().no_main_window(true).exit_on_close(false);
    if let Err(e) = cosmic::app::run::<Editor>(settings, Flags { images, outcome: outcome.clone(), keys }) {
        crate::platform::report_error("The editor failed", &e);
    }
    outcome.lock().ok()?.take()
}

impl Editor {
    fn new(core: Core, flags: Flags) -> Editor {
        Editor {
            core,
            outcome: flags.outcome,
            screens: flags.images.into_iter().map(Screen::new).collect(),
            region: None,
            base: None,
            objs: Vec::new(),
            rend: Renderer::new(),
            view: None,
            last_pm: None,
            tool: Tool::Arrow,
            prev_tool: Tool::Select,
            prefs: [(PALETTE[0], 1); 8],
            keys: flags.keys,
            keyfix: PhysicalFix::default(),
            emoji: EMOJI[0],
            step_next: 1,
            step_base: 1,
            selected: None,
            editing: None,
            caret: 0,
            drag: Drag::None,
            undo: Vec::new(),
            redo: Vec::new(),
            last_press: (Instant::now() - Duration::from_secs(10), p(-99.0, -99.0)),
            mods: keyboard::Modifiers::default(),
            next_tid: 0,
            finished: false,
        }
    }

    fn pref(&self, t: Tool) -> (Rgb, usize) {
        self.prefs[t.index()]
    }

    /// The tool whose colour and size the toolbar edits: the selected object's, else the
    /// current tool's.
    fn pref_tool(&self) -> Tool {
        self.selected.map_or(self.tool, |i| Tool::of(&self.objs[i]))
    }

    /// Colour and size the toolbar highlights. A selected object shows its own; a freely
    /// resized one highlights no size.
    fn shown(&self) -> (Option<Rgb>, Option<usize>) {
        match self.selected.map(|i| &self.objs[i]) {
            Some(o) => (o.color(), size_index(o)),
            None => {
                let (c, s) = self.pref(self.tool);
                (Some(c), Some(s))
            }
        }
    }

    fn load_prefs(&mut self) {
        let st = State::load();
        for (i, spec) in TOOLS.iter().enumerate() {
            if let Some(tp) = st.tools.get(spec.name) {
                self.prefs[i] = (PALETTE[tp.color.min(PALETTE.len() - 1)], tp.size.min(2));
            }
        }
    }

    fn save_prefs(&self) {
        if cfg!(test) {
            return; // never touch the real state file from tests
        }
        let mut st = State::default();
        for (i, spec) in TOOLS.iter().enumerate() {
            let (c, size) = self.prefs[i];
            let color = PALETTE.iter().position(|x| *x == c).unwrap_or(0);
            st.tools.insert(spec.name.to_string(), ToolPref { color, size });
        }
        st.save();
    }

    fn snapshot(&mut self) {
        self.undo.push(self.objs.clone());
        if self.undo.len() > 300 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn sync_step_counter(&mut self) {
        let max = self
            .objs
            .iter()
            .filter_map(|o| match o {
                Obj::Step { n, .. } => Some(*n),
                _ => None,
            })
            .max();
        self.step_next = max.map_or(self.step_base, |m| m + 1);
    }

    /// Pixels per logical unit for the region: the highest of the monitors it touches,
    /// so nothing is exported below its native resolution.
    /// The region is being drawn, moved or resized and holds no annotations: the
    /// screen shows it straight from the monitors' tiles, with no composite.
    pub(super) fn live_region(&self) -> bool {
        self.objs.is_empty()
            && matches!(self.drag, Drag::NewRegion { .. } | Drag::RegionResize { .. } | Drag::RegionMove { .. })
    }

    pub(super) fn export_scale(&self, r: Region) -> f32 {
        self.screens
            .iter()
            .filter_map(|s| {
                let (x, y) = s.pos?;
                let (w, h) = s.size();
                r.intersects(x, y, w, h).then_some(s.scale)
            })
            .fold(1.0, f32::max)
    }

    /// Lays out text and emoji (their box sizes) and snaps attached arrow tails onto
    /// their text boxes.
    fn measure(&mut self) {
        let scale = self.region.map_or(1.0, |r| self.export_scale(r));
        self.rend.measure(&mut self.objs, scale);
        model::resolve_attachments(&mut self.objs);
    }

    /// Renders the region with its annotations at the export scale. Objects are in
    /// global logical units; they are moved and scaled into the crop's pixels.
    fn compose(&mut self, editing: Option<(usize, usize)>) -> Option<(Pixmap, f32)> {
        let r = self.region?;
        if r.w < 1.0 || r.h < 1.0 {
            return None;
        }
        let scale = self.export_scale(r);
        if self.base.as_ref().is_none_or(|(_, br, bs)| (*br, *bs) != (r, scale)) {
            let placed: Vec<Placed> = self.screens.iter().filter_map(Screen::placed).collect();
            self.base = Some((image::crop(&placed, r, scale), r, scale));
        }
        let (x, y, _, _) = image::region_px(r, scale);
        let off = p(-x as f32 / scale, -y as f32 / scale);
        let local: Vec<Obj> = self
            .objs
            .iter()
            .cloned()
            .map(|mut o| {
                o.translate(off);
                o.scale(scale);
                o
            })
            .collect();
        let base = &self.base.as_ref()?.0;
        Some((self.rend.render(base, &local, editing, scale), scale))
    }

    fn refresh(&mut self) {
        let before = self.editing.and_then(|i| match &self.objs[i] {
            Obj::Text { measured, .. } => Some(*measured),
            _ => None,
        });
        self.measure();
        // Text being typed keeps its top-left corner still and grows right/down.
        let resizing = matches!(self.drag, Drag::Resize { .. });
        if let (Some(i), Some(m0), false) = (self.editing, before, resizing) {
            if let Obj::Text { center, measured, rot, .. } = &mut self.objs[i] {
                let d = p(measured.0 - m0.0, measured.1 - m0.1).mul(0.5);
                if d.len() > 0.01 {
                    *center = center.add(d.rot(*rot));
                    model::resolve_attachments(&mut self.objs);
                }
            }
        }
        // While the region itself is being dragged with nothing drawn yet, the overlay
        // shows the monitors' own tiles clipped to it instead of a fresh composite.
        // Cropping, rendering and re-uploading the whole region on every pointer move
        // grows with its area and made the outline lag behind large drags.
        let composite = if self.live_region() { None } else { self.compose(self.editing.map(|i| (i, self.caret))) };
        match composite {
            Some((pm, scale)) => {
                let prev = self.last_pm.as_ref().zip(self.view.as_ref().map(|v| &v.0));
                self.view = Some((image::tiles(&pm, prev), scale));
                self.last_pm = Some(pm);
            }
            None => {
                self.view = None;
                self.last_pm = None;
            }
        }
    }

    /// Windows: a point local to screen `si`'s window, in global units, mapped through
    /// physical pixels (see `platform::layout`). None where monitors have no pixel
    /// positions (Linux and macOS, whose desktops are already in one logical space).
    fn pixel_to_global(&self, si: usize, lx: f32, ly: f32) -> Option<P> {
        let src = self.screens[si].physical()?;
        let mons: Option<Vec<_>> = self.screens.iter().map(Screen::physical).collect();
        let pos: Option<Vec<_>> = self.screens.iter().map(|s| s.pos).collect();
        let (mons, pos) = (mons?, pos?);
        let (px, py) = (src.x as f32 + lx * src.scale, src.y as f32 + ly * src.scale);
        // Off every monitor (a drag past the desktop's edge): extend the source window.
        let (x, y) = pixel_to_logical(&mons, &pos, px, py).unwrap_or((pos[si].0 + lx, pos[si].1 + ly));
        Some(p(x, y))
    }

    fn finish(&mut self, save: bool) {
        if self.finished {
            return;
        }
        self.finished = true;
        self.finish_editing();
        self.measure();
        let Some((pm, scale)) = self.compose(None) else { return };
        let image = export::Rgba { width: pm.width(), height: pm.height(), data: render::rgba_from_pixmap(&pm) };
        if let Ok(mut slot) = self.outcome.lock() {
            *slot = Some(Finished { image, save, scale });
        }
    }

    /// Wayland: an output was announced. Its position and scale place the matching
    /// capture on the desktop, and it gets its overlay surface.
    #[cfg(target_os = "linux")]
    fn add_surface(&mut self, info: OutputInfo, output: WlOutput) -> Task<Msg> {
        let Some(name) = info.name.clone() else { return Task::none() };
        let Some(s) = self.screens.iter_mut().find(|s| s.image.name == name) else {
            return Task::none();
        };
        let (lx, ly) = info.logical_position.unwrap_or((0, 0));
        s.pos = Some((lx as f32, ly as f32));
        // max/max: right for rotated outputs too, whose logical size is swapped.
        if let Some((lw, lh)) = info.logical_size.filter(|(w, h)| *w > 0 && *h > 0) {
            s.scale = s.image.width.max(s.image.height) as f32 / lw.max(lh) as f32;
        }
        let new_surface = s.surface.is_none().then(window::Id::unique);
        if new_surface.is_some() {
            s.surface = new_surface;
        }
        self.base = None;
        self.refresh();
        let Some(id) = new_surface else { return Task::none() };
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

    /// macOS and Windows: one borderless window per display, raised over the menu bar
    /// and Dock or the taskbar. The display positions came with the capture, so the
    /// region can start right away.
    #[cfg(not(target_os = "linux"))]
    fn open_windows(&mut self) -> Task<Msg> {
        self.base = None;
        self.refresh();
        // The first display listed takes the keyboard: the main display on macOS (we
        // can't ask for the pointer before a window exists), the one under the pointer
        // on Windows.
        let mut tasks = Vec::new();
        for (i, s) in self.screens.iter_mut().enumerate() {
            let (x, y) = s.pos.unwrap_or((0.0, 0.0));
            let (w, h) = s.size();
            let (id, open) = window::open(window::Settings {
                size: Size::new(w, h),
                position: window::Position::Specific(Point::new(x, y)),
                decorations: false,
                resizable: false,
                transparent: false,
                level: window::Level::AlwaysOnTop,
                exit_on_close_request: false,
                #[cfg(target_os = "windows")]
                platform_specific: window::settings::PlatformSpecific {
                    skip_taskbar: true,
                    corner_preference: window::settings::platform::CornerPreference::DoNotRound,
                    ..Default::default()
                },
                ..Default::default()
            });
            s.surface = Some(id);
            let key = i == 0;
            #[cfg(target_os = "windows")]
            let ((px, py), (pw, ph)) = (s.image.pixel_pos.unwrap_or_default(), (s.image.width, s.image.height));
            // Only once the window exists: a handle request for a window still being
            // created is silently dropped.
            tasks.push(
                open.then(move |_| {
                    window::run_with_handle(id, move |handle| {
                        #[cfg(target_os = "macos")]
                        crate::platform::macos::overlay::cover(handle.as_raw(), x, y, w, h, key);
                        #[cfg(target_os = "windows")]
                        crate::platform::windows::overlay::cover(handle.as_raw(), px, py, pw, ph, key);
                    })
                })
                .discard(),
            );
        }
        Task::batch(tasks)
    }

    fn update_msg(&mut self, msg: Msg) -> Task<Msg> {
        let mut changed = true;
        match msg {
            #[cfg(target_os = "linux")]
            Msg::Output(info, output) => return self.add_surface(info, output),
            Msg::Noop => changed = false,
            Msg::Tool(t) => {
                self.finish_editing();
                if t != self.tool {
                    self.prev_tool = self.tool;
                }
                self.tool = t;
                // Picking a drawing tool lets go of the last object, so the colour and
                // size buttons now set what this tool draws next.
                if t != Tool::Select {
                    self.selected = None;
                }
            }
            Msg::Color(c) => {
                let i = self.pref_tool().index();
                self.prefs[i].0 = c;
                self.apply_to_selected(|o| o.set_color(c));
            }
            Msg::Size(s) => {
                // Also snaps a freely resized text or emoji back to the preset.
                let i = self.pref_tool().index();
                self.prefs[i].1 = s;
                self.apply_to_selected(|o| match o {
                    Obj::Arrow { width, .. } | Obj::Rect { width, .. } => *width = STROKE[s],
                    Obj::Step { r, center, tip, .. } => {
                        let d = tip.sub(*center);
                        let stuck = (d.len() - model::step_default_len(*r)).abs() < 1.0;
                        *r = STEP_R[s];
                        if stuck {
                            *tip = center.add(d.norm().mul(model::step_default_len(*r)));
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
                if self.tool != Tool::Emoji {
                    self.prev_tool = self.tool;
                }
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
            Msg::Key { key, physical, mods, text } => {
                let t = self.key(key, physical, mods, text);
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
                self.save_prefs();
                return cosmic::iced::exit();
            }
            Msg::Discard => {
                self.finished = true;
                self.save_prefs();
                return cosmic::iced::exit();
            }
        }
        if changed {
            self.refresh();
        }
        Task::none()
    }

    /// Development aid (debug builds only): `SNAPMARK_DEBUG_REGION="x,y,w,h"` opens with
    /// that region and a few sample annotations, so a change can be looked at without
    /// drawing everything by hand.
    #[cfg(debug_assertions)]
    fn debug_region(&mut self) {
        let Ok(v) = std::env::var("SNAPMARK_DEBUG_REGION") else { return };
        let n: Vec<f32> = v.split(',').filter_map(|t| t.trim().parse().ok()).collect();
        let [x, y, w, h] = n[..] else { return };
        self.region = Some(Region { x, y, w, h });
        self.objs.push(Obj::Arrow {
            pts: vec![p(x + 40.0, y + 60.0), p(x + 180.0, y + 20.0), p(x + 320.0, y + 120.0)],
            color: PALETTE[0],
            width: 5.0,
            head: true,
            from: None,
        });
        self.objs.push(Obj::Rect {
            center: p(x + w - 140.0, y + 90.0),
            size: (180.0, 90.0),
            rot: 0.2,
            color: PALETTE[4],
            width: 5.0,
            cross: false,
        });
        self.objs.push(Obj::Text {
            center: p(x + 160.0, y + h - 60.0),
            text: "Rotated text".into(),
            size: 22.0,
            rot: -0.15,
            color: PALETTE[2],
            measured: (0.0, 0.0),
            tid: 0,
        });
        self.next_tid = 1;
        self.selected = Some(2);
    }
}

impl cosmic::Application for Editor {
    type Executor = cosmic::executor::Default;
    type Flags = Flags;
    type Message = Msg;
    const APP_ID: &'static str = "dev.snapmark.Snapmark";

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, flags: Flags) -> (Self, Task<Msg>) {
        let mut ed = Editor::new(core, flags);
        ed.load_prefs();
        #[cfg(debug_assertions)]
        ed.debug_region();
        #[cfg(not(target_os = "linux"))]
        let task = ed.open_windows();
        #[cfg(target_os = "linux")]
        let task = Task::none();
        (ed, task)
    }

    #[cfg(not(target_os = "linux"))]
    fn subscription(&self) -> Subscription<Msg> {
        Subscription::none()
    }

    #[cfg(target_os = "linux")]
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
        self.view_screen(id)
    }
}

#[cfg(test)]
mod tests;
