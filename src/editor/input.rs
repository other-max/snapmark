//! Mouse and keyboard: what a press, drag, release or key does to the editor's state.

use std::time::{Duration, Instant};

use cosmic::app::Task;
use cosmic::iced::keyboard::{
    self, Key,
    key::{Code, Named, Physical},
};
use unicode_segmentation::UnicodeSegmentation;

use super::{Drag, Editor, GRAB, Msg, ROT_GAP, Region, TOL};
use crate::keys::{Action, CtrlAction};
use crate::model::{self, Handle, Obj, P, PALETTE, p};
use crate::tools::{EMOJI_PX, STEP_R, STROKE, TEXT_PX, Tool};

/// The colour keys 1-8, by position, on the main row and the keypad.
const DIGITS: [[Code; 2]; 8] = [
    [Code::Digit1, Code::Numpad1],
    [Code::Digit2, Code::Numpad2],
    [Code::Digit3, Code::Numpad3],
    [Code::Digit4, Code::Numpad4],
    [Code::Digit5, Code::Numpad5],
    [Code::Digit6, Code::Numpad6],
    [Code::Digit7, Code::Numpad7],
    [Code::Digit8, Code::Numpad8],
];

impl Editor {
    pub(super) fn finish_editing(&mut self) {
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
    pub(super) fn drop_noop_undo(&mut self) {
        if self.undo.last() == Some(&self.objs) {
            self.undo.pop();
        }
    }

    pub(super) fn new_obj(&mut self, o: Obj) -> usize {
        self.objs.push(o);
        let i = self.objs.len() - 1;
        self.selected = Some(i);
        i
    }

    /// Topmost arrow/line with a control point near `q`: (object, point index).
    pub(super) fn arrow_point_at(&self, q: P) -> Option<(usize, usize)> {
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
    pub(super) fn near_region(&self, q: P) -> bool {
        self.region.is_some_and(|r| {
            q.x >= r.x - GRAB && q.y >= r.y - GRAB && q.x <= r.x + r.w + GRAB && q.y <= r.y + r.h + GRAB
        })
    }

    /// Bounding box of all monitors: (left, top, right, bottom).
    pub(super) fn desktop(&self) -> (f32, f32, f32, f32) {
        let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for s in &self.screens {
            if let Some((x, y)) = s.pos {
                let (w, h) = s.size();
                b = (b.0.min(x), b.1.min(y), b.2.max(x + w), b.3.max(y + h));
            }
        }
        b
    }

    pub(super) fn hovered_arrow(&self, q: P) -> Option<usize> {
        self.arrow_point_at(q)
            .map(|(oi, _)| oi)
            .or_else(|| self.hit_obj(q))
            .filter(|&oi| matches!(self.objs[oi], Obj::Arrow { .. }))
    }

    pub(super) fn hit_obj(&self, q: P) -> Option<usize> {
        if !self.near_region(q) {
            return None;
        }
        (0..self.objs.len()).rev().find(|&i| self.objs[i].hit(q, TOL))
    }

    pub(super) fn press(&mut self, q: P, right: bool) {
        let now = Instant::now();
        let double =
            now.duration_since(self.last_press.0) < Duration::from_millis(400) && q.dist(self.last_press.1) < 6.0;
        self.last_press = (now, q);

        if let Some(ei) = self.editing {
            // The box's corner and rotate handles work while typing; the edit's undo
            // step already covers them.
            if !right {
                if let Some(d) = self.handle_drag(ei, q) {
                    self.drag = d;
                    return;
                }
            }
            if !right && self.objs[ei].hit(q, TOL) {
                self.drag = Drag::Move { idx: ei, start: q, last: q, click_adds: false, click_edits: false };
                return;
            }
            self.finish_editing();
            return;
        }

        if right {
            // Right-click an arrow/line: on a bend anchor removes it, on the shaft adds one.
            if let Some((oi, i)) = self.arrow_point_at(q) {
                let n = match &self.objs[oi] {
                    Obj::Arrow { pts, .. } => pts.len(),
                    _ => 0,
                };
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
                return;
            }
            // Empty space in the region: back to the previous tool, so two tools are a
            // right-click apart. Not mid-drag, and not over other objects.
            if matches!(self.drag, Drag::None)
                && self.hit_obj(q).is_none()
                && self.region.is_some_and(|r| r.contains(q))
            {
                let _ = self.update_msg(Msg::Tool(self.prev_tool));
            }
            return;
        }

        // Handles of the selected object.
        if let Some(si) = self.selected {
            if let Some(d) = self.handle_drag(si, q) {
                self.snapshot();
                self.drag = d;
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
            if matches!(self.objs[i], Obj::Text { .. }) && self.mods.shift() {
                // Shift-drag pulls an arrow out of the box.
                self.drag = Drag::PullFrom { text: i, start: q };
                return;
            }
            if matches!(self.objs[i], Obj::Text { .. }) && double {
                // Double-click edits the text.
                self.snapshot();
                self.start_editing(i);
                return;
            }
            self.snapshot();
            let click_adds = was_selected && matches!(self.objs[i], Obj::Arrow { .. });
            // With the text tool, a click types into a text box; a drag still moves it.
            let click_edits = matches!(self.objs[i], Obj::Text { .. }) && self.tool == Tool::Text;
            self.drag = Drag::Move { idx: i, start: q, last: q, click_adds, click_edits };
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
        let (color, size) = self.pref(self.tool);
        match self.tool {
            Tool::Select => self.selected = None,
            Tool::Arrow | Tool::Line => {
                self.snapshot();
                let idx = self.new_obj(Obj::Arrow {
                    pts: vec![q, q],
                    color,
                    width: STROKE[size],
                    head: self.tool == Tool::Arrow,
                    from: None,
                });
                self.drag = Drag::Create { idx, start: q, broken: false };
            }
            Tool::Rect | Tool::XBox => {
                self.snapshot();
                let idx = self.new_obj(Obj::Rect {
                    center: q,
                    size: (0.0, 0.0),
                    rot: 0.0,
                    color,
                    width: STROKE[size],
                    cross: self.tool == Tool::XBox,
                });
                self.drag = Drag::Create { idx, start: q, broken: false };
            }
            Tool::Step => {
                self.snapshot();
                let r = STEP_R[size];
                let (tip, _) = model::step_tip(q, q, r, false);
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
                    center: q,
                    text: String::new(),
                    size: TEXT_PX[size],
                    rot: 0.0,
                    color,
                    measured: (0.0, 0.0),
                    tid,
                });
                self.start_editing(i);
            }
            Tool::Emoji => {
                self.snapshot();
                self.new_obj(Obj::Emoji {
                    center: q,
                    ch: self.emoji.to_string(),
                    size: EMOJI_PX[size],
                    rot: 0.0,
                    measured: (0.0, 0.0),
                });
                self.prev_tool = Tool::Emoji;
                self.tool = Tool::Select;
            }
        }
    }

    /// The drag that grabbing a handle of object `si` at `q` would start, if any.
    pub(super) fn handle_drag(&self, si: usize, q: P) -> Option<Drag> {
        let handles = self.objs[si].handles(ROT_GAP);
        let (h, hp) = handles.iter().rev().find(|(_, hp)| hp.dist(q) <= GRAB).copied()?;
        let d = match h {
            Handle::Point(i) => Drag::Point { idx: si, i },
            Handle::Corner(i) => match &self.objs[si] {
                Obj::Rect { center, size, rot, .. } => {
                    Drag::Corner { idx: si, fixed: model::opposite_corner(*center, *size, *rot, i) }
                }
                _ => Drag::None,
            },
            Handle::StepTip => {
                let broken = match &self.objs[si] {
                    Obj::Step { center, tip, r, .. } => tip.dist(*center) > model::step_default_len(*r) + 1.0,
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
        Some(d)
    }

    pub(super) fn add_anchor(&mut self, oi: usize, q: P) {
        self.snapshot();
        let mut new_i = None;
        if let Obj::Arrow { pts, .. } = &mut self.objs[oi] {
            let i = model::bend_insert_index(pts, q);
            pts.insert(i, q);
            new_i = Some(i);
        }
        self.selected = Some(oi);
        if let Some(i) = new_i {
            self.drag = Drag::Point { idx: oi, i };
        }
    }

    pub(super) fn drag_to(&mut self, q: P) {
        match self.drag {
            Drag::None => {}
            Drag::NewRegion { start, .. } => self.region = Some(Region::from_pts(start, q)),
            Drag::PullFrom { text, start } => {
                if q.dist(start) < 4.0 {
                    return;
                }
                let Obj::Text { tid, center, measured, rot, color, .. } = &self.objs[text] else { return };
                let tail = model::text_edge_anchor(*center, *measured, *rot, q);
                let (tid, color) = (*tid, *color);
                self.snapshot();
                let idx = self.new_obj(Obj::Arrow {
                    pts: vec![tail, q],
                    color,
                    width: STROKE[self.pref(Tool::Arrow).1],
                    head: true,
                    from: Some(tid),
                });
                self.drag = Drag::Create { idx, start: q, broken: false };
            }
            Drag::RegionResize { mask, orig } => {
                let (mut l, mut t, mut r, mut b) = (orig.x, orig.y, orig.x + orig.w, orig.y + orig.h);
                if mask & 1 != 0 {
                    l = q.x;
                }
                if mask & 2 != 0 {
                    r = q.x;
                }
                if mask & 4 != 0 {
                    t = q.y;
                }
                if mask & 8 != 0 {
                    b = q.y;
                }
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
                Obj::Rect { center, size, .. } => (*center, *size) = model::rect_from(start, q),
                Obj::Step { center, tip, r, .. } => {
                    let (t, b) = model::step_tip(*center, q, *r, broken);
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
                    (*center, *size) = model::box_from_corners(fixed, q, *rot);
                }
            }
            Drag::StepTip { idx, broken } => {
                if let Obj::Step { center, tip, r, .. } = &mut self.objs[idx] {
                    let (t, b) = model::step_tip(*center, q, *r, broken);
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
                if let Obj::Text { center, rot, .. } | Obj::Emoji { center, rot, .. } | Obj::Rect { center, rot, .. } =
                    &mut self.objs[idx]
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
            Drag::Move { idx, start, last, click_adds, click_edits } => {
                self.objs[idx].translate(q.sub(last));
                self.drag = Drag::Move { idx, start, last: q, click_adds, click_edits };
            }
        }
    }

    pub(super) fn release(&mut self) {
        match self.drag {
            Drag::PullFrom { .. } => {
                // Shift-click without a pull: the box is just selected.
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
            Drag::Move { idx, start, last, click_adds, click_edits } => {
                if click_edits && start.dist(last) < 3.0 {
                    // Put back the sub-pixel wiggle; the press's undo step covers the edit.
                    if let Some(prev) = self.undo.last() {
                        self.objs = prev.clone();
                    }
                    self.start_editing(idx);
                    self.drag = Drag::None;
                    return;
                }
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

    pub(super) fn apply_to_selected(&mut self, f: impl FnOnce(&mut Obj)) {
        if let Some(i) = self.selected {
            self.snapshot();
            f(&mut self.objs[i]);
        }
    }

    pub(super) fn key(
        &mut self,
        key: keyboard::Key,
        physical: Physical,
        mods: keyboard::Modifiers,
        text: Option<String>,
    ) -> Task<Msg> {
        let physical = self.keyfix.apply(&key, physical);
        // Cmd on macOS, Ctrl elsewhere.
        let ctrl = mods.command();
        if self.editing.is_some() {
            return self.type_key(key, &physical, mods, text);
        }
        if ctrl {
            if let Some(a) = self.keys.ctrl_action(&physical, mods.shift()) {
                return self.update_msg(match a {
                    CtrlAction::Undo => Msg::Undo,
                    CtrlAction::Redo => Msg::Redo,
                    CtrlAction::Copy => Msg::Copy,
                    CtrlAction::Save => Msg::Done,
                });
            }
        } else if !mods.alt() && !mods.logo() {
            if let Some(a) = self.keys.action(&physical, mods.shift()) {
                return self.action(a);
            }
            // Colours 1-8 and the step number's [ and ], by key position like the
            // letter shortcuts, so they need no Shift on layouts such as AZERTY.
            if let Physical::Code(c) = physical {
                if let Some(i) = DIGITS.iter().position(|d| d.contains(&c)) {
                    return self.update_msg(Msg::Color(PALETTE[i]));
                }
                match c {
                    Code::BracketLeft => return self.update_msg(Msg::StepDelta(-1)),
                    Code::BracketRight => return self.update_msg(Msg::StepDelta(1)),
                    _ => {}
                }
            }
        }
        // The usual Ctrl shortcuts follow the layout's letters, as in every other app.
        match key.as_ref() {
            Key::Character("z") if ctrl && mods.shift() => self.update_msg(Msg::Redo),
            Key::Character("Z") if ctrl => self.update_msg(Msg::Redo),
            Key::Character("z") if ctrl => self.update_msg(Msg::Undo),
            Key::Character("y") if ctrl => self.update_msg(Msg::Redo),
            Key::Character("c") if ctrl => self.update_msg(Msg::Copy),
            Key::Character("s") if ctrl => self.update_msg(Msg::Done),
            Key::Named(Named::Enter) => self.update_msg(Msg::Done),
            Key::Named(Named::Delete | Named::Backspace) => self.update_msg(Msg::Delete),
            Key::Named(Named::Escape) => {
                // Esc backs out one level: selection, then the whole capture.
                if self.selected.take().is_some() { Task::none() } else { self.update_msg(Msg::Discard) }
            }
            _ => Task::none(),
        }
    }

    pub(super) fn start_editing(&mut self, i: usize) {
        self.editing = Some(i);
        self.caret = match &self.objs[i] {
            Obj::Text { text, .. } => text.len(),
            _ => 0,
        };
    }

    /// A key while typing in a text box: the caret moves by whole characters (grapheme
    /// clusters, so an emoji with modifiers counts as one).
    pub(super) fn type_key(
        &mut self,
        key: keyboard::Key,
        physical: &Physical,
        mods: keyboard::Modifiers,
        text: Option<String>,
    ) -> Task<Msg> {
        let ctrl = mods.command();
        if ctrl && matches!(key, Key::Named(Named::Enter)) {
            return self.update_msg(Msg::Done);
        }
        if matches!(key, Key::Named(Named::Escape)) {
            self.finish_editing();
            return Task::none();
        }
        // Ctrl+V by the layout's letter or by position, so it works on non-Latin layouts too.
        let is_v = matches!(key.as_ref(), Key::Character("v")) || *physical == Physical::Code(Code::KeyV);
        let paste = if ctrl && is_v { crate::platform::paste_text() } else { None };
        let Some(ei) = self.editing else { return Task::none() };
        let Obj::Text { text: t, .. } = &mut self.objs[ei] else { return Task::none() };
        let at = self.caret.min(t.len());
        let prev = t[..at].grapheme_indices(true).next_back().map_or(0, |(i, _)| i);
        let next = t[at..].grapheme_indices(true).nth(1).map_or(t.len(), |(i, _)| at + i);
        let line_start = t[..at].rfind('\n').map_or(0, |i| i + 1);
        let line_end = t[at..].find('\n').map_or(t.len(), |i| at + i);
        // A text box holds at most MAX_PASTE characters, so a huge paste can't stall rendering.
        let insert = |t: &mut String, s: &str| {
            let room = crate::MAX_PASTE.saturating_sub(t.chars().count());
            let s: String = s.chars().take(room).collect();
            t.insert_str(at, &s);
            at + s.len()
        };
        self.caret = match key {
            Key::Named(Named::Enter) => insert(t, "\n"),
            Key::Named(Named::Backspace) => {
                t.replace_range(prev..at, "");
                prev
            }
            Key::Named(Named::Delete) => {
                t.replace_range(at..next, "");
                at
            }
            Key::Named(Named::ArrowLeft) => prev,
            Key::Named(Named::ArrowRight) => next,
            Key::Named(Named::Home) => line_start,
            Key::Named(Named::End) => line_end,
            _ if paste.is_some() => {
                let clean: String =
                    paste.unwrap_or_default().chars().filter(|c| *c == '\n' || !c.is_control()).collect();
                insert(t, &clean)
            }
            _ if !ctrl => {
                let typed: String = text.unwrap_or_default().chars().filter(|c| !c.is_control()).collect();
                insert(t, &typed)
            }
            _ => at,
        };
        Task::none()
    }

    pub(super) fn action(&mut self, a: Action) -> Task<Msg> {
        let (color, size) = self.shown();
        let size = size.unwrap_or(self.pref(self.pref_tool()).1);
        let ci = color.and_then(|c| PALETTE.iter().position(|x| *x == c)).unwrap_or(0);
        let n = PALETTE.len();
        let msg = match a {
            Action::Tool(t) => Msg::Tool(t),
            Action::Smaller => Msg::Size(size.saturating_sub(1)),
            Action::Bigger => Msg::Size((size + 1).min(2)),
            Action::NextColor => Msg::Color(PALETTE[(ci + 1) % n]),
            Action::PrevColor => Msg::Color(PALETTE[(ci + n - 1) % n]),
            Action::StepDown => Msg::StepDelta(-1),
            Action::StepUp => Msg::StepDelta(1),
            Action::Delete => Msg::Delete,
            Action::Copy => Msg::Copy,
            Action::CopySave => Msg::Done,
        };
        self.update_msg(msg)
    }
}
