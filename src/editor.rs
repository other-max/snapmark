//! The annotation editor window (libcosmic).

use std::time::{Duration, Instant};

use cosmic::app::{Settings, Task};
use cosmic::iced::widget::canvas::{self, Event, Frame, Geometry, Path, Stroke};
use cosmic::iced::widget::image::Handle as ImageHandle;
use cosmic::iced::{keyboard, mouse, Border, Color, Length, Point, Rectangle, Size};
use cosmic::iced::keyboard::key::Named;
use cosmic::iced::widget::container as icontainer;
use cosmic::widget;
use cosmic::{Core, Element};
use tiny_skia::Pixmap;

use crate::config::Config;
use crate::doc::{self, p, Handle, Obj, Rgb, P, PALETTE};
use crate::export;
use crate::render::{self, Renderer};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tool { Select, Arrow, Line, Rect, XBox, Step, Text, Emoji }

const TOOLS: [(Tool, &str, &str); 8] = [
    (Tool::Select, "↖ Select", "v"),
    (Tool::Arrow, "➚ Arrow", "a"),
    (Tool::Line, "╱ Line", "l"),
    (Tool::Rect, "▭ Box", "b"),
    (Tool::XBox, "☒ X-box", "x"),
    (Tool::Step, "① Step", "s"),
    (Tool::Text, "T Text", "t"),
    (Tool::Emoji, "☺ Emoji", "e"),
];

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

#[derive(Clone, Debug)]
pub enum Msg {
    Tool(Tool),
    Color(Rgb),
    Size(usize),
    StepDelta(i32),
    Emoji(&'static str),
    Press { q: P, right: bool, inv: f32 },
    Move { q: P },
    Release,
    Mods(keyboard::Modifiers),
    Key { key: keyboard::Key, mods: keyboard::Modifiers, text: Option<String> },
    Undo,
    Redo,
    Delete,
    Done,
    Discard,
}

enum Drag {
    None,
    /// New arrow/line/box being drawn, or a step's pointer being pulled.
    Create { idx: usize, start: P, broken: bool },
    Point { idx: usize, i: usize },
    Corner { idx: usize, i: usize },
    StepTip { idx: usize, broken: bool },
    Resize { idx: usize, d0: f32, s0: f32 },
    Rotate { idx: usize },
    Move { idx: usize, last: P },
}

pub struct Flags {
    pub image: export::Rgba,
    pub config: Config,
}

pub struct Editor {
    core: Core,
    cfg: Config,
    base: Pixmap,
    objs: Vec<Obj>,
    rend: Renderer,
    view: ImageHandle,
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
    finished: bool,
}

pub fn run(image: export::Rgba, config: Config) {
    let w = (image.width as f32 + 80.0).clamp(960.0, 1800.0);
    let h = (image.height as f32 + 190.0).clamp(560.0, 1150.0);
    let settings = Settings::default().size(Size::new(w, h));
    if let Err(e) = cosmic::app::run::<Editor>(settings, Flags { image, config }) {
        eprintln!("snapmark: editor failed: {e}");
    }
}

/// Image placement inside the canvas: (scale, offset x, offset y). Never upscales.
fn fit(bounds: Size, iw: f32, ih: f32) -> (f32, f32, f32) {
    let m = 24.0;
    let s = ((bounds.width - 2.0 * m) / iw).min((bounds.height - 2.0 * m) / ih).clamp(0.05, 1.0);
    ((s), (bounds.width - iw * s) / 2.0, (bounds.height - ih * s) / 2.0)
}

impl Editor {
    fn iw(&self) -> f32 { self.base.width() as f32 }
    fn ih(&self) -> f32 { self.base.height() as f32 }

    fn refresh(&mut self) {
        let before = self.editing.and_then(|i| match &self.objs[i] {
            Obj::Text { measured, .. } => Some(*measured),
            _ => None,
        });
        let mut pm = self.rend.render(&self.base, &mut self.objs, self.editing);
        // Text being typed keeps its top-left corner still and grows right/down.
        if let (Some(i), Some(m0)) = (self.editing, before) {
            if let Obj::Text { center, measured, rot, .. } = &mut self.objs[i] {
                let d = p(measured.0 - m0.0, measured.1 - m0.1).mul(0.5);
                if d.len() > 0.01 {
                    *center = center.add(d.rot(*rot));
                    pm = self.rend.render(&self.base, &mut self.objs, self.editing);
                }
            }
        }
        // The composite is fully opaque, so premultiplied bytes are already straight RGBA.
        self.view = ImageHandle::from_rgba(pm.width(), pm.height(), pm.data().to_vec());
    }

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

    /// Ends text editing; an empty text box is removed.
    fn finish_editing(&mut self) {
        if let Some(i) = self.editing.take() {
            if matches!(&self.objs[i], Obj::Text { text, .. } if text.trim().is_empty()) {
                self.objs.remove(i);
                self.selected = None;
            }
        }
    }

    fn new_obj(&mut self, o: Obj) -> usize {
        self.objs.push(o);
        let i = self.objs.len() - 1;
        self.selected = Some(i);
        i
    }

    fn press(&mut self, q: P, right: bool, inv: f32) {
        let tol = 6.0 * inv;
        let grab = 10.0 * inv;
        let now = Instant::now();
        let double = now.duration_since(self.last_press.0) < Duration::from_millis(400)
            && q.dist(self.last_press.1) < 6.0 * inv;
        self.last_press = (now, q);

        if right {
            // Right-click a bend point to remove it.
            if let Some(si) = self.selected {
                if let Obj::Arrow { pts, .. } = &self.objs[si] {
                    if let Some(i) = (1..pts.len().saturating_sub(1)).find(|&i| pts[i].dist(q) <= grab) {
                        self.snapshot();
                        if let Obj::Arrow { pts, .. } = &mut self.objs[si] {
                            pts.remove(i);
                        }
                    }
                }
            }
            return;
        }

        // Clicking away from the text being edited just finishes it.
        if let Some(ei) = self.editing {
            if self.objs[ei].hit(q, tol) {
                self.drag = Drag::Move { idx: ei, last: q };
                return;
            }
            self.finish_editing();
            return;
        }

        // 1. Handles of the selected object.
        if let Some(si) = self.selected {
            let handles = self.objs[si].handles(28.0 * inv);
            if let Some((h, hp)) = handles.iter().rev().find(|(_, hp)| hp.dist(q) <= grab).copied() {
                self.snapshot();
                self.drag = match h {
                    Handle::Point(i) => Drag::Point { idx: si, i },
                    Handle::Corner(i) => Drag::Corner { idx: si, i },
                    Handle::StepTip => {
                        let broken = match &self.objs[si] {
                            Obj::Step { center, tip, r, .. } => tip.dist(*center) > doc::step_default_len(*r) + 1.0,
                            _ => false,
                        };
                        Drag::StepTip { idx: si, broken }
                    }
                    Handle::Resize => {
                        let (c, s0) = match &self.objs[si] {
                            Obj::Text { center, size, .. } | Obj::Emoji { center, size, .. } => (*center, *size),
                            _ => return,
                        };
                        Drag::Resize { idx: si, d0: hp.dist(c).max(1.0), s0 }
                    }
                    Handle::Rotate => Drag::Rotate { idx: si },
                };
                return;
            }
            // 2. Clicking the selected arrow's shaft adds a bend point and grabs it.
            //    Ctrl-drag moves the whole arrow instead.
            if let Obj::Arrow { pts, .. } = &self.objs[si] {
                if !self.mods.control() && self.objs[si].hit(q, tol) {
                    let i = doc::bend_insert_index(pts, q);
                    self.snapshot();
                    if let Obj::Arrow { pts, .. } = &mut self.objs[si] {
                        pts.insert(i, q);
                    }
                    self.drag = Drag::Point { idx: si, i };
                    return;
                }
            }
        }

        // 3. Topmost object under the pointer: select and move it.
        if let Some(i) = (0..self.objs.len()).rev().find(|&i| self.objs[i].hit(q, tol)) {
            self.selected = Some(i);
            let is_text = matches!(self.objs[i], Obj::Text { .. });
            if is_text && (double || self.tool == Tool::Text) {
                self.editing = Some(i);
                return;
            }
            self.snapshot();
            self.drag = Drag::Move { idx: i, last: q };
            return;
        }

        // 4. Empty space: create with the current tool.
        let (color, size) = (self.color, self.size);
        match self.tool {
            Tool::Select => self.selected = None,
            Tool::Arrow | Tool::Line => {
                self.snapshot();
                let idx = self.new_obj(Obj::Arrow {
                    pts: vec![q, q], color, width: STROKE[size], head: self.tool == Tool::Arrow,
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
                let i = self.new_obj(Obj::Text {
                    center: q, text: String::new(), size: TEXT_PX[size], rot: 0.0, color,
                    measured: (0.0, 0.0),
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

    fn drag_to(&mut self, q: P) {
        match self.drag {
            Drag::None => {}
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
            Drag::Corner { idx, i } => {
                if let Obj::Rect { center, size, rot, .. } = &mut self.objs[idx] {
                    (*center, *size) = doc::drag_corner(*center, *size, *rot, i, q);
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
                    // Snap to right angles within 4°.
                    let quarter = std::f32::consts::FRAC_PI_2;
                    let snapped = (a / quarter).round() * quarter;
                    if (a - snapped).abs() < 4f32.to_radians() {
                        a = snapped;
                    }
                    *rot = a;
                }
            }
            Drag::Move { idx, last } => {
                self.objs[idx].translate(q.sub(last));
                self.drag = Drag::Move { idx, last: q };
            }
        }
    }

    fn release(&mut self) {
        // Drop zero-size arrows/lines/boxes from a click without a drag.
        if let Drag::Create { idx, .. } = self.drag {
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
        self.drag = Drag::None;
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
            Key::Character("c") if ctrl => return self.update_msg(Msg::Done),
            Key::Named(Named::Enter) => return self.update_msg(Msg::Done),
            Key::Named(Named::Delete) | Key::Named(Named::Backspace) => return self.update_msg(Msg::Delete),
            Key::Named(Named::Escape) => self.selected = None,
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

    fn finish(&mut self) {
        if self.finished {
            return;
        }
        self.finished = true;
        self.finish_editing();
        let pm = self.rend.render(&self.base, &mut self.objs, None);
        let img = export::Rgba { width: pm.width(), height: pm.height(), data: render::rgba_from_pixmap(&pm) };
        let sh = &self.cfg.shadow;
        let out = if sh.enabled {
            export::with_drop_shadow(&img, &export::Shadow {
                radius: sh.radius, offset: (0, sh.offset_y), opacity: sh.opacity,
            })
        } else {
            img
        };
        let png = export::encode_png(&out);
        let saved = match export::save(&png, &self.cfg.save_dir()) {
            Ok(path) => {
                println!("{}", path.display());
                Some(path)
            }
            Err(e) => {
                eprintln!("snapmark: save failed: {e}");
                None
            }
        };
        // Path first, then the image: Ctrl+V pastes the image and the path sits one
        // entry back in clipboard history (same as the old flameshot-copy "both").
        if let Some(path) = &saved {
            export::copy_text(&path.display().to_string());
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        if let Err(e) = export::copy_to_clipboard(&png) {
            eprintln!("snapmark: clipboard failed: {e}");
        }
        if let Some(path) = &saved {
            export::notify(path);
        }
    }

    fn update_msg(&mut self, msg: Msg) -> Task<Msg> {
        let mut changed = true;
        match msg {
            Msg::Tool(t) => {
                self.finish_editing();
                self.tool = t;
                changed = true;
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
            Msg::Press { q, right, inv } => self.press(q, right, inv),
            Msg::Move { q } => {
                if matches!(self.drag, Drag::None) {
                    changed = false;
                } else {
                    self.drag_to(q);
                }
            }
            Msg::Mods(m) => {
                self.mods = m;
                changed = false;
            }
            Msg::Release => {
                changed = !matches!(self.drag, Drag::None);
                self.release();
            }
            Msg::Key { key, mods, text } => return {
                let t = self.key(key, mods, text);
                self.refresh();
                t
            },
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
            Msg::Done => {
                self.finish();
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

    fn toolbar(&self) -> Element<'_, Msg> {
        let mut items: Vec<Element<Msg>> = Vec::new();
        for (t, label, _) in TOOLS {
            let b = widget::button::text(label).on_press(Msg::Tool(t));
            items.push(if self.tool == t {
                b.class(cosmic::theme::Button::Suggested).into()
            } else {
                b.into()
            });
        }
        items.push(widget::Space::new().width(12).into());
        for c in PALETTE {
            let sel = c == self.color;
            let swatch = widget::container(widget::Space::new().width(20).height(20)).class(
                cosmic::theme::Container::custom(move |theme| icontainer::Style {
                    background: Some(Color::from_rgb8(c.0, c.1, c.2).into()),
                    border: Border {
                        radius: 10.0.into(),
                        width: if sel { 3.0 } else { 1.0 },
                        color: if sel {
                            theme.cosmic().accent_color().into()
                        } else {
                            Color::from_rgba8(128, 128, 128, 0.6)
                        },
                    },
                    ..Default::default()
                }),
            );
            items.push(
                widget::button::custom(swatch)
                    .padding(3)
                    .class(cosmic::theme::Button::Text)
                    .on_press(Msg::Color(c))
                    .into(),
            );
        }
        items.push(widget::Space::new().width(12).into());
        for (i, l) in ["S", "M", "L"].iter().enumerate() {
            let b = widget::button::text(*l).on_press(Msg::Size(i));
            items.push(if self.size == i { b.class(cosmic::theme::Button::Suggested).into() } else { b.into() });
        }
        items.push(widget::Space::new().width(12).into());
        let step_label = match self.selected.map(|i| &self.objs[i]) {
            Some(Obj::Step { n, .. }) => format!("Step {n}"),
            _ => format!("Next step {}", self.step_next),
        };
        items.push(widget::button::text("−").on_press(Msg::StepDelta(-1)).into());
        items.push(widget::text::body(step_label).into());
        items.push(widget::button::text("+").on_press(Msg::StepDelta(1)).into());
        items.push(widget::Space::new().width(12).into());
        items.push(widget::button::text("↶ Undo").on_press(Msg::Undo).into());
        items.push(widget::button::text("↷ Redo").on_press(Msg::Redo).into());

        let mut col = widget::Column::new().spacing(6).push(
            widget::flex_row(items).spacing(6),
        );
        if self.tool == Tool::Emoji {
            let em: Vec<Element<Msg>> = EMOJI
                .iter()
                .map(|e| {
                    let b = widget::button::text(*e).on_press(Msg::Emoji(e));
                    if *e == self.emoji {
                        b.class(cosmic::theme::Button::Suggested).into()
                    } else {
                        b.class(cosmic::theme::Button::Text).into()
                    }
                })
                .collect();
            col = col.push(widget::flex_row(em).spacing(2));
        }
        widget::container(col).padding([6, 12]).into()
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
        let img = flags.image;
        let base = render::pixmap_from_rgba(img.width, img.height, img.data);
        let mut ed = Editor {
            core,
            cfg: flags.config,
            view: ImageHandle::from_rgba(1, 1, vec![0, 0, 0, 0]),
            base,
            objs: Vec::new(),
            rend: Renderer::new(),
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
            finished: false,
        };
        ed.refresh();
        let title = ed.title_task("Snapmark".into());
        (ed, title)
    }

    fn header_end(&self) -> Vec<Element<'_, Msg>> {
        vec![
            widget::button::destructive("Discard").on_press(Msg::Discard).into(),
            widget::button::suggested("Done — save & copy").on_press(Msg::Done).into(),
        ]
    }

    fn on_close_requested(&self, _id: cosmic::iced::window::Id) -> Option<Msg> {
        // Closing the window keeps the screenshot: same as Done.
        Some(Msg::Done)
    }

    fn update(&mut self, msg: Msg) -> Task<Msg> {
        self.update_msg(msg)
    }

    fn view(&self) -> Element<'_, Msg> {
        let canvas = widget::canvas(View { ed: self }).width(Length::Fill).height(Length::Fill);
        widget::Column::new().push(self.toolbar()).push(canvas).into()
    }
}

impl Editor {
    fn title_task(&mut self, title: String) -> Task<Msg> {
        use cosmic::ApplicationExt;
        self.set_header_title(title.clone());
        match self.core.main_window_id() {
            Some(id) => self.set_window_title(title, id),
            None => Task::none(),
        }
    }
}

struct View<'a> {
    ed: &'a Editor,
}

impl View<'_> {
    fn to_img(&self, bounds: Rectangle, pt: Point) -> (P, f32) {
        let (s, ox, oy) = fit(bounds.size(), self.ed.iw(), self.ed.ih());
        (p((pt.x - bounds.x - ox) / s, (pt.y - bounds.y - oy) / s), 1.0 / s)
    }
}

impl canvas::Program<Msg, cosmic::Theme, cosmic::Renderer> for View<'_> {
    type State = ();

    fn update(&self, _: &mut (), event: &Event, bounds: Rectangle, cursor: mouse::Cursor)
        -> Option<canvas::Action<Msg>> {
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(b)) => {
                let pos = cursor.position_over(bounds)?;
                let (q, inv) = self.to_img(bounds, pos);
                let right = match b {
                    mouse::Button::Left => false,
                    mouse::Button::Right => true,
                    _ => return None,
                };
                Some(canvas::Action::publish(Msg::Press { q, right, inv }).and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if matches!(self.ed.drag, Drag::None) {
                    return None;
                }
                let (q, _) = self.to_img(bounds, *position);
                Some(canvas::Action::publish(Msg::Move { q }).and_capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if matches!(self.ed.drag, Drag::None) {
                    return None;
                }
                Some(canvas::Action::publish(Msg::Release).and_capture())
            }
            Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
                Some(canvas::Action::publish(Msg::Mods(*m)))
            }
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

    fn draw(&self, _: &(), renderer: &cosmic::Renderer, theme: &cosmic::Theme, bounds: Rectangle,
        _: mouse::Cursor) -> Vec<Geometry<cosmic::Renderer>> {
        let ed = self.ed;
        let mut frame = Frame::new(renderer, bounds.size());
        let (s, ox, oy) = fit(bounds.size(), ed.iw(), ed.ih());
        let (w, h) = (ed.iw() * s, ed.ih() * s);
        // Soft backdrop shadow so the image edge reads against the window.
        for k in 1..=6 {
            let k = k as f32;
            frame.fill_rectangle(
                Point::new(ox - k + 1.0, oy - k + 3.0),
                Size::new(w + 2.0 * k - 2.0, h + 2.0 * k - 2.0),
                Color::from_rgba(0.0, 0.0, 0.0, 0.05),
            );
        }
        frame.draw_image(Rectangle::new(Point::new(ox, oy), Size::new(w, h)), &ed.view);

        if let Some(si) = ed.selected {
            let accent: Color = theme.cosmic().accent_color().into();
            let to_s = |q: P| Point::new(ox + q.x * s, oy + q.y * s);
            let o = &ed.objs[si];
            if let Some((c, m, r)) = doc::box_of(o) {
                let k = doc::box_corners(c, m, r);
                let outline = Path::new(|b| {
                    b.move_to(to_s(k[0]));
                    for q in &k[1..] {
                        b.line_to(to_s(*q));
                    }
                    b.close();
                });
                frame.stroke(&outline, Stroke::default().with_color(accent).with_width(1.0));
                let top = k[0].add(k[1]).mul(0.5);
                let rh = doc::rotate_handle_pos(c, m, r, 28.0 / s);
                frame.stroke(
                    &Path::line(to_s(top), to_s(rh)),
                    Stroke::default().with_color(accent).with_width(1.0),
                );
            }
            for (hk, q) in o.handles(28.0 / s) {
                let center = to_s(q);
                let rad = if matches!(hk, Handle::Point(i) if i > 0 && matches!(o, Obj::Arrow { pts, .. } if i < pts.len() - 1)) {
                    5.0
                } else {
                    6.5
                };
                let c = Path::circle(center, rad);
                frame.fill(&c, Color::WHITE);
                frame.stroke(&c, Stroke::default().with_color(accent).with_width(2.0));
                if hk == Handle::Rotate {
                    frame.fill(&Path::circle(center, 2.0), accent);
                }
            }
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(&self, _: &(), bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        let Some(pos) = cursor.position_over(bounds) else { return mouse::Interaction::default() };
        let ed = self.ed;
        if !matches!(ed.drag, Drag::None) {
            return mouse::Interaction::Grabbing;
        }
        let (q, inv) = self.to_img(bounds, pos);
        if let Some(si) = ed.selected {
            if ed.objs[si].handles(28.0 * inv).iter().any(|(_, hp)| hp.dist(q) <= 10.0 * inv) {
                return mouse::Interaction::Grab;
            }
        }
        if ed.objs.iter().any(|o| o.hit(q, 6.0 * inv)) {
            return mouse::Interaction::Pointer;
        }
        match ed.tool {
            Tool::Select => mouse::Interaction::default(),
            Tool::Text => mouse::Interaction::Text,
            _ => mouse::Interaction::Crosshair,
        }
    }
}
