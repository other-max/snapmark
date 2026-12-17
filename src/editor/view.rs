//! What the overlay shows: the frozen screen, the region and its handles, and the
//! floating toolbar.

use cosmic::Element;
use cosmic::iced::widget::canvas::{self, Event, Frame, Geometry, Path, Stroke};
use cosmic::iced::widget::container as icontainer;
use cosmic::iced::{Border, Color, Length, Point, Rectangle, Size, keyboard, mouse, window};
use cosmic::widget;

use super::image::region_px;
use super::{Drag, EMOJI, Editor, GRAB, Msg, ROT_GAP, Region, Screen};
use crate::keys::{Action, CtrlAction};
use crate::model::{self, Handle, Obj, P, PALETTE, p};
use crate::tools::{TOOLS, Tool};

/// Estimated toolbar footprint, for centring it next to the region.
const BAR_W: f32 = 790.0;
/// Extra width of the step-number controls, shown only while they apply.
const STEP_W: f32 = 150.0;
const BAR_H: f32 = 52.0;
const EMOJI_ROWS_H: f32 = 96.0;
/// Space kept between the toolbar and the screen edge.
const MARGIN: f32 = 8.0;

/// An icon button with a tooltip below it.
fn icon_btn<'a>(icon: cosmic::widget::icon::Handle, tip: String, msg: Msg, on: bool) -> Element<'a, Msg> {
    let b = widget::button::icon(icon).on_press(msg);
    let b = if on { b.class(cosmic::theme::Button::Suggested) } else { b };
    widget::tooltip(b, widget::text::body(tip), widget::tooltip::Position::Bottom).into()
}

impl Editor {
    fn btn<'a>(label: &'a str, msg: Msg, on: bool) -> Element<'a, Msg> {
        let b = widget::button::text(label).on_press(msg);
        if on { b.class(cosmic::theme::Button::Suggested).into() } else { b.into() }
    }

    fn toolbar(&self) -> Element<'_, Msg> {
        let mut row = widget::Row::new().spacing(4).align_y(cosmic::iced::Alignment::Center);
        let km = &self.keys;
        let (shown_color, shown_size) = self.shown();
        for spec in &TOOLS {
            let tip = format!("{}  ({})", spec.label, km.label(Action::Tool(spec.tool)));
            row = row.push(icon_btn((spec.icon)(), tip, Msg::Tool(spec.tool), self.tool == spec.tool));
        }
        row = row.push(widget::Space::new().width(8));
        for c in PALETTE {
            let sel = Some(c) == shown_color;
            let swatch = widget::container(widget::Space::new().width(18).height(18)).class(
                cosmic::theme::Container::custom(move |theme| icontainer::Style {
                    background: Some(Color::from_rgb8(c.0, c.1, c.2).into()),
                    border: Border {
                        radius: 9.0.into(),
                        width: if sel { 3.0 } else { 1.0 },
                        color: if sel {
                            theme.cosmic().accent_color().into()
                        } else {
                            Color::from_rgba8(128, 128, 128, 0.7)
                        },
                    },
                    ..Default::default()
                }),
            );
            let n = PALETTE.iter().position(|x| *x == c).unwrap_or(0) + 1;
            row = row.push(widget::tooltip(
                widget::button::custom(swatch).padding(3).class(cosmic::theme::Button::Text).on_press(Msg::Color(c)),
                widget::text::body(format!(
                    "Colour  ({n}; {} / {} cycles)",
                    km.label(Action::NextColor),
                    km.label(Action::PrevColor)
                )),
                widget::tooltip::Position::Bottom,
            ));
        }
        row = row.push(widget::Space::new().width(8));
        let (smaller, bigger) = (km.label(Action::Smaller), km.label(Action::Bigger));
        for (i, l) in ["S", "M", "L"].into_iter().enumerate() {
            let b = Self::btn(l, Msg::Size(i), shown_size == Some(i));
            let tip = format!("Size  ({smaller} smaller, {bigger} bigger)");
            row = row.push(widget::tooltip(b, widget::text::body(tip), widget::tooltip::Position::Bottom));
        }
        row = row.push(widget::Space::new().width(8));
        // Step numbering only matters while placing or editing step markers.
        if self.show_step_controls() {
            let step_label = match self.selected.map(|i| &self.objs[i]) {
                Some(Obj::Step { n, .. }) => format!("Step {n}"),
                _ => format!("Next {}", self.step_next),
            };
            let down = format!("Lower step number  ({} or [)", km.label(Action::StepDown));
            let up = format!("Raise step number  ({} or ])", km.label(Action::StepUp));
            row = row
                .push(icon_btn(crate::icons::minus(), down, Msg::StepDelta(-1), false))
                .push(widget::text::body(step_label))
                .push(icon_btn(crate::icons::plus(), up, Msg::StepDelta(1), false))
                .push(widget::Space::new().width(8));
        }
        let save = format!("{}, {} or Enter", km.label(Action::CopySave), km.ctrl_label(CtrlAction::Save));
        row = row
            .push(icon_btn(
                crate::icons::undo(),
                format!("Undo  ({})", km.ctrl_label(CtrlAction::Undo)),
                Msg::Undo,
                false,
            ))
            .push(icon_btn(
                crate::icons::redo(),
                format!("Redo  ({})", km.ctrl_label(CtrlAction::Redo)),
                Msg::Redo,
                false,
            ))
            .push(widget::Space::new().width(8))
            .push(icon_btn(crate::icons::close(), "Discard  (Esc)".into(), Msg::Discard, false))
            .push(icon_btn(
                crate::icons::copy(),
                format!("Copy to clipboard  ({} or {})", km.label(Action::Copy), km.ctrl_label(CtrlAction::Copy)),
                Msg::Copy,
                false,
            ))
            .push(icon_btn(crate::icons::copy_save(), format!("Copy and save  ({save})"), Msg::Done, true));

        let mut col = widget::Column::new().spacing(6).push(row);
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
            col =
                col.push(widget::container(widget::flex_row(em).spacing(2)).width(Length::Fixed(self.bar_w() - 24.0)));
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
            s.pos
                .is_some_and(|(sx, sy)| a.x >= sx && a.x < sx + s.size().0 && a.y >= sy - 1.0 && a.y <= sy + s.size().1)
        };
        if let Some(i) = self.screens.iter().position(inside) {
            return Some(i);
        }
        let overlap = |s: &Screen| -> f32 {
            let Some((sx, sy)) = s.pos else { return 0.0 };
            let w = (r.x + r.w).min(sx + s.size().0) - r.x.max(sx);
            let h = (r.y + r.h).min(sy + s.size().1) - r.y.max(sy);
            w.max(0.0) * h.max(0.0)
        };
        (0..self.screens.len()).max_by(|&i, &j| overlap(&self.screens[i]).total_cmp(&overlap(&self.screens[j])))
    }

    /// Where the toolbar goes on screen `si`, if on this screen at all: its horizontal
    /// position as a fraction of the free width (0 = left edge, 1 = right edge), and its
    /// top in local coordinates. The width is only an estimate, used to centre the bar
    /// under the region; the layout itself keeps the whole bar on screen.
    fn toolbar_place(&self, si: usize) -> Option<(f32, f32)> {
        let r = self.region?;
        if matches!(self.drag, Drag::NewRegion { .. }) || self.toolbar_screen(r) != Some(si) {
            return None;
        }
        let s = &self.screens[si];
        let (sx, sy) = s.pos?;
        let (sw, sh) = s.size();
        let h = BAR_H + if self.tool == Tool::Emoji { EMOJI_ROWS_H } else { 0.0 };
        let bw = self.bar_w().min(sw - 2.0 * MARGIN);
        let frac = ((r.x + r.w / 2.0 - sx - bw / 2.0 - MARGIN) / (sw - bw - 2.0 * MARGIN).max(1.0)).clamp(0.0, 1.0);
        let mut y = r.y + r.h - sy + 12.0;
        if y + h > sh - MARGIN {
            y = r.y - sy - h - 12.0;
        }
        if y < MARGIN {
            y = (r.y + r.h - sy - h - 12.0).clamp(MARGIN, (sh - h - MARGIN).max(MARGIN));
        }
        Some((frac, y))
    }

    fn show_step_controls(&self) -> bool {
        self.tool == Tool::Step || self.selected.is_some_and(|i| matches!(self.objs[i], Obj::Step { .. }))
    }

    /// Estimated toolbar width, for centring it under the region.
    fn bar_w(&self) -> f32 {
        BAR_W + if self.show_step_controls() { STEP_W } else { 0.0 }
    }

    /// The overlay on one monitor.
    pub(super) fn view_screen(&self, id: window::Id) -> Element<'_, Msg> {
        let Some(si) = self.screens.iter().position(|s| s.surface == Some(id)) else {
            return widget::Space::new().into();
        };
        // Images and shapes on separate layers: within one layer the renderer paints
        // shapes before images, which would hide every handle under the screenshot.
        let images = widget::canvas(Images { ed: self, si }).width(Length::Fill).height(Length::Fill);
        let overlay = widget::canvas(View { ed: self, si }).width(Length::Fill).height(Length::Fill);
        let mut layers: Vec<Element<Msg>> = vec![images.into(), overlay.into()];
        if let Some((frac, y)) = self.toolbar_place(si) {
            let left = (frac * 1000.0).round() as u16;
            let bar = widget::Row::new()
                .push(widget::Space::new().width(Length::FillPortion(left.max(1))))
                .push(self.toolbar())
                .push(widget::Space::new().width(Length::FillPortion((1000 - left).max(1))))
                .padding([0, MARGIN as u16]);
            layers.push(widget::Column::new().push(widget::Space::new().height(y)).push(bar).into());
        } else if self.region.is_none() {
            let hint = widget::mouse_area(
                widget::container(widget::text::body("Drag to select a region  ·  Esc to cancel"))
                    .padding([8, 14])
                    .class(Self::card_style()),
            )
            .on_press(Msg::Noop);
            layers.push(
                widget::container(hint)
                    .width(Length::Fill)
                    .align_x(cosmic::iced::alignment::Horizontal::Center)
                    .padding([24, 0])
                    .into(),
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
        let (lx, ly) = (pt.x - bounds.x, pt.y - bounds.y);
        if let Some(q) = self.ed.pixel_to_global(self.si, lx, ly) {
            return q;
        }
        let (ox, oy) = self.origin();
        p(lx + ox, ly + oy)
    }
}

struct Images<'a> {
    ed: &'a Editor,
    si: usize,
}

impl canvas::Program<Msg, cosmic::Theme, cosmic::Renderer> for Images<'_> {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &cosmic::Renderer,
        _: &cosmic::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry<cosmic::Renderer>> {
        let ed = self.ed;
        let s = &ed.screens[self.si];
        let (ox, oy) = s.pos.unwrap_or((0.0, 0.0));
        let mut frame = Frame::new(renderer, bounds.size());
        // Tiles are in image pixels; the canvas is in logical units.
        let k = 1.0 / s.scale;
        for (r, h) in &s.dim {
            frame.draw_image(Rectangle::new(Point::new(r.x * k, r.y * k), Size::new(r.width * k, r.height * k)), h);
        }
        if let (Some(r), true) = (ed.region, ed.live_region()) {
            // Clip to the same pixels the outline traces.
            let ke = ed.export_scale(r);
            let (x, y, w, h) = region_px(r, ke);
            let clip = Rectangle::new(
                Point::new(x as f32 / ke - ox, y as f32 / ke - oy),
                Size::new(w as f32 / ke, h as f32 / ke),
            );
            frame.with_clip(clip, |f| {
                // Only the tiles under the region, so a small drag uploads little.
                for (t, img) in &s.full {
                    let at = Rectangle::new(Point::new(t.x * k, t.y * k), Size::new(t.width * k, t.height * k));
                    if at.intersects(&clip) {
                        f.draw_image(at, img);
                    }
                }
            });
        } else if let (Some(r), Some((view, scale))) = (ed.region, &ed.view) {
            let (x, y, _, _) = region_px(r, *scale);
            let k = 1.0 / scale;
            for (t, h) in view {
                let at = Point::new((x as f32 + t.x) * k - ox, (y as f32 + t.y) * k - oy);
                frame.draw_image(Rectangle::new(at, Size::new(t.width * k, t.height * k)), h);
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

    fn update(
        &self,
        state: &mut Option<usize>,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Msg>> {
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
            Event::Keyboard(keyboard::Event::KeyPressed { key, physical_key, modifiers, text, .. }) => Some(
                canvas::Action::publish(Msg::Key {
                    key: key.clone(),
                    physical: *physical_key,
                    mods: *modifiers,
                    text: text.as_ref().map(|t| t.to_string()),
                })
                .and_capture(),
            ),
            _ => None,
        }
    }

    fn draw(
        &self,
        _: &Option<usize>,
        renderer: &cosmic::Renderer,
        theme: &cosmic::Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<Geometry<cosmic::Renderer>> {
        let ed = self.ed;
        let (ox, oy) = self.origin();
        let mut frame = Frame::new(renderer, bounds.size());
        let accent: Color = theme.cosmic().accent_color().into();
        let to_l = |q: P| Point::new(q.x - ox, q.y - oy);

        if let Some(r) = ed.region {
            // The outline traces exactly the pixels that will be exported; the label gives
            // the exported size.
            let k = ed.export_scale(r);
            let (x, y, w, h) = region_px(r, k);
            let tl = to_l(p(x as f32 / k, y as f32 / k));
            frame.stroke(
                &Path::rectangle(tl, Size::new(w as f32 / k, h as f32 / k)),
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
            if let Some((c, m, r)) = model::box_of(o) {
                let k = model::box_corners(c, m, r);
                let outline = Path::new(|b| {
                    b.move_to(to_l(k[0]));
                    for q in &k[1..] {
                        b.line_to(to_l(*q));
                    }
                    b.close();
                });
                frame.stroke(&outline, Stroke::default().with_color(accent).with_width(1.0));
                let top = k[0].add(k[1]).mul(0.5);
                let rh = model::rotate_handle_pos(c, m, r, ROT_GAP);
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
