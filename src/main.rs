//! snapmark capture spike: capture all outputs, freeze them in a layer-shell
//! overlay, drag a region (across monitors too), then save + copy with a drop shadow.
//!
//! Esc or right-click cancels. There is deliberately no full-screen capture.

mod capture;
mod export;

use std::time::Instant;

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, FrameCallbackData},
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        pointer::{CursorIcon, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec, ThemedPointer},
        Capability, SeatHandler, SeatState,
    },
    shell::{
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
        WaylandSurface,
    },
    shm::{slot::SlotPool, Shm, ShmHandler},
};
use wayland_client::{
    globals::registry_queue_init,
    protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface},
    Connection, QueueHandle,
};

const BTN_LEFT: u32 = 0x110;

/// A monitor: its frozen image and its place in the global (logical) layout.
struct Screen {
    name: String,
    pos: (i32, i32),
    image: capture::OutputImage,
    /// Pre-dimmed copy in wl_shm Argb8888 byte order (B,G,R,A).
    dim_bgra: Vec<u8>,
    /// Undimmed copy in B,G,R,A.
    bright_bgra: Vec<u8>,
    layer: LayerSurface,
    configured: bool,
    frame_pending: bool,
    dirty: bool,
}

enum Outcome {
    Cancel,
    Region { x: i32, y: i32, w: i32, h: i32 },
}

struct App {
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    compositor: CompositorState,
    shm: Shm,
    pool: SlotPool,
    screens: Vec<Screen>,
    pointer: Option<ThemedPointer>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    /// Global coords.
    cursor: (f64, f64),
    drag_start: Option<(f64, f64)>,
    outcome: Option<Outcome>,
}

fn main() {
    let t0 = Instant::now();
    let images = match capture::capture_all() {
        Ok(i) => i,
        Err(e) => {
            eprintln!("snapmark: capture failed: {e}");
            std::process::exit(1);
        }
    };
    let t_capture = t0.elapsed();

    let conn = Connection::connect_to_env().expect("wayland connect");
    let (globals, mut queue) = registry_queue_init(&conn).expect("registry");
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).expect("wl_compositor");
    let layer_shell = LayerShell::bind(&globals, &qh).expect("layer shell");
    let shm = Shm::bind(&globals, &qh).expect("wl_shm");

    let mut app = App {
        registry_state: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        compositor,
        pool: SlotPool::new(2560 * 1440 * 4, &shm).expect("pool"),
        shm,
        screens: Vec::new(),
        pointer: None,
        keyboard: None,
        cursor: (0.0, 0.0),
        drag_start: None,
        outcome: None,
    };
    // Learn output names and positions.
    queue.roundtrip(&mut app).expect("roundtrip");

    let mut images = images;
    for output in app.output_state.outputs() {
        let Some(info) = app.output_state.info(&output) else { continue };
        let Some(name) = info.name.clone() else { continue };
        let Some(i) = images.iter().position(|im| im.name == name) else {
            eprintln!("snapmark: no capture for output {name}");
            continue;
        };
        let image = images.swap_remove(i);
        let pos = info.logical_position.unwrap_or((0, 0));
        if let Some((lw, lh)) = info.logical_size {
            if lw as u32 != image.width || lh as u32 != image.height {
                eprintln!(
                    "snapmark: {name} is scaled (logical {lw}x{lh}, buffer {}x{}); spike assumes 100%",
                    image.width, image.height
                );
            }
        }
        let mut bright = Vec::with_capacity(image.rgba.len());
        let mut dim = Vec::with_capacity(image.rgba.len());
        for px in image.rgba.chunks_exact(4) {
            bright.extend_from_slice(&[px[2], px[1], px[0], 255]);
            dim.extend_from_slice(&[px[2] / 2, px[1] / 2, px[0] / 2, 255]);
        }
        let surface = app.compositor.create_surface(&qh);
        let layer = layer_shell.create_layer_surface(
            &qh, surface, Layer::Overlay, Some("snapmark"), Some(&output));
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        layer.commit();
        app.screens.push(Screen {
            name, pos, image, dim_bgra: dim, bright_bgra: bright, layer,
            configured: false, frame_pending: false, dirty: true,
        });
    }
    if app.screens.is_empty() {
        eprintln!("snapmark: no screens matched");
        std::process::exit(1);
    }
    let t_overlay_setup = t0.elapsed();
    let mut first_shown: Option<std::time::Duration> = None;

    while app.outcome.is_none() {
        queue.blocking_dispatch(&mut app).expect("dispatch");
        app.redraw(&qh);
        if first_shown.is_none() && app.screens.iter().all(|s| s.configured) {
            first_shown = Some(t0.elapsed());
        }
    }

    // Tear down the overlay before exporting so the desktop comes back at once.
    let outcome = app.outcome.take().unwrap();
    app.screens.iter().for_each(|s| s.layer.wl_surface().attach(None, 0, 0));
    let screens: Vec<_> = app.screens.drain(..).collect();
    for s in &screens {
        s.layer.wl_surface().commit();
    }
    let _ = queue.roundtrip(&mut app);

    eprintln!(
        "snapmark timings: capture {:?}, overlay ready {:?}, first frame {:?}",
        t_capture, t_overlay_setup, first_shown.unwrap_or_default()
    );

    let Outcome::Region { x, y, w, h } = outcome else {
        eprintln!("snapmark: cancelled");
        return;
    };
    let t1 = Instant::now();
    let region = crop(&screens, x, y, w, h);
    let shadowed = export::with_drop_shadow(&region, &export::Shadow::default());
    let png = export::encode_png(&shadowed);
    let t_encode = t1.elapsed();
    match export::save(&png) {
        Ok(p) => println!("{}", p.display()),
        Err(e) => eprintln!("snapmark: save failed: {e}"),
    }
    if let Err(e) = export::copy_to_clipboard(&png) {
        eprintln!("snapmark: clipboard failed: {e}");
    }
    eprintln!(
        "snapmark: region {w}x{h}+{x}+{y}, shadow+encode {:?}, total after release {:?}",
        t_encode, t1.elapsed()
    );
}

/// Copies a global-coordinate rectangle out of the frozen screens (may span several).
fn crop(screens: &[Screen], x: i32, y: i32, w: i32, h: i32) -> export::Rgba {
    let mut data = vec![0u8; (w * h * 4) as usize];
    for s in screens {
        let (sw, sh) = (s.image.width as i32, s.image.height as i32);
        let ix0 = x.max(s.pos.0);
        let iy0 = y.max(s.pos.1);
        let ix1 = (x + w).min(s.pos.0 + sw);
        let iy1 = (y + h).min(s.pos.1 + sh);
        if ix0 >= ix1 || iy0 >= iy1 {
            continue;
        }
        let n = ((ix1 - ix0) * 4) as usize;
        for gy in iy0..iy1 {
            let src = (((gy - s.pos.1) * sw + (ix0 - s.pos.0)) * 4) as usize;
            let dst = (((gy - y) * w + (ix0 - x)) * 4) as usize;
            data[dst..dst + n].copy_from_slice(&s.image.rgba[src..src + n]);
        }
    }
    export::Rgba { width: w as u32, height: h as u32, data }
}

impl App {
    fn selection(&self) -> Option<(i32, i32, i32, i32)> {
        let (sx, sy) = self.drag_start?;
        let (cx, cy) = self.cursor;
        let x0 = sx.min(cx).floor() as i32;
        let y0 = sy.min(cy).floor() as i32;
        let x1 = sx.max(cx).ceil() as i32;
        let y1 = sy.max(cy).ceil() as i32;
        Some((x0, y0, x1 - x0, y1 - y0))
    }

    fn mark_all_dirty(&mut self) {
        self.screens.iter_mut().for_each(|s| s.dirty = true);
    }

    fn redraw(&mut self, qh: &QueueHandle<Self>) {
        let sel = self.selection();
        for s in &mut self.screens {
            if !s.configured || !s.dirty || s.frame_pending {
                continue;
            }
            let (w, h) = (s.image.width as i32, s.image.height as i32);
            let stride = w * 4;
            let (buffer, canvas) = self
                .pool
                .create_buffer(w, h, stride, wl_shm::Format::Argb8888)
                .expect("create buffer");
            canvas.copy_from_slice(&s.dim_bgra);

            if let Some((gx, gy, gw, gh)) = sel {
                // Selection in this screen's local coords, clipped.
                let lx0 = (gx - s.pos.0).clamp(0, w);
                let ly0 = (gy - s.pos.1).clamp(0, h);
                let lx1 = (gx + gw - s.pos.0).clamp(0, w);
                let ly1 = (gy + gh - s.pos.1).clamp(0, h);
                if lx0 < lx1 && ly0 < ly1 {
                    let a = (lx0 * 4) as usize;
                    let b = (lx1 * 4) as usize;
                    for y in ly0..ly1 {
                        let row = (y * stride) as usize;
                        canvas[row + a..row + b].copy_from_slice(&s.bright_bgra[row + a..row + b]);
                    }
                }
                // 2px accent border around the (unclipped) selection.
                let accent = [0xF5, 0xA6, 0x2B, 0xFF]; // #2BA6F5 in B,G,R,A
                let mut put = |x: i32, y: i32| {
                    if x >= 0 && y >= 0 && x < w && y < h {
                        let o = ((y * w + x) * 4) as usize;
                        canvas[o..o + 4].copy_from_slice(&accent);
                    }
                };
                let (x0, y0) = (gx - s.pos.0, gy - s.pos.1);
                let (x1, y1) = (x0 + gw - 1, y0 + gh - 1);
                for t in 0..2 {
                    for x in x0.max(0)..=x1.min(w - 1) {
                        put(x, y0 - t);
                        put(x, y1 + t);
                    }
                    for y in y0.max(0)..=y1.min(h - 1) {
                        put(x0 - t, y);
                        put(x1 + t, y);
                    }
                }
            }

            let surface = s.layer.wl_surface();
            surface.damage_buffer(0, 0, w, h);
            surface.frame(qh, FrameCallbackData(surface.clone()));
            buffer.attach_to(surface).expect("attach");
            s.layer.commit();
            s.frame_pending = true;
            s.dirty = false;
        }
    }

    fn screen_of(&self, surface: &wl_surface::WlSurface) -> Option<usize> {
        self.screens.iter().position(|s| s.layer.wl_surface() == surface)
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: i32) {}
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, qh: &QueueHandle<Self>, surface: &wl_surface::WlSurface, _: u32) {
        if let Some(i) = self.screen_of(surface) {
            self.screens[i].frame_pending = false;
        }
        self.redraw(qh);
    }
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState { &mut self.output_state }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.outcome = Some(Outcome::Cancel);
    }
    fn configure(&mut self, _: &Connection, qh: &QueueHandle<Self>, layer: &LayerSurface,
        cfg: LayerSurfaceConfigure, _: u32) {
        if let Some(s) = self.screens.iter_mut().find(|s| &s.layer == layer) {
            if cfg.new_size != (s.image.width, s.image.height) {
                eprintln!("snapmark: {} configured {:?}, image {}x{}", s.name, cfg.new_size,
                    s.image.width, s.image.height);
            }
            s.configured = true;
            s.dirty = true;
        }
        self.redraw(qh);
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState { &mut self.seat_state }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat, cap: Capability) {
        if cap == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = self.seat_state.get_keyboard(qh, &seat, None).ok();
        }
        if cap == Capability::Pointer && self.pointer.is_none() {
            let surface = self.compositor.create_surface(qh);
            self.pointer = self
                .seat_state
                .get_pointer_with_theme::<Self, ()>(qh, &seat, self.shm.wl_shm(), surface, ThemeSpec::default())
                .ok();
        }
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, _: Capability) {}
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl KeyboardHandler for App {
    fn enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface, _: u32, _: &[u32], _: &[Keysym]) {}
    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface, _: u32) {}
    fn press_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard,
        _: u32, event: KeyEvent) {
        if event.keysym == Keysym::Escape {
            self.outcome = Some(Outcome::Cancel);
        }
    }
    fn repeat_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard,
        _: u32, _: KeyEvent) {}
    fn release_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard,
        _: u32, _: KeyEvent) {}
    fn update_modifiers(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard,
        _: u32, _: Modifiers, _: RawModifiers, _: u32) {}
}

impl PointerHandler for App {
    fn pointer_frame(&mut self, conn: &Connection, _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer, events: &[PointerEvent]) {
        for ev in events {
            let Some(i) = self.screen_of(&ev.surface) else { continue };
            let pos = self.screens[i].pos;
            // During a drag the compositor keeps sending events to the surface the press
            // started on, with coordinates past its edges, so this stays global-correct.
            let g = (ev.position.0 + pos.0 as f64, ev.position.1 + pos.1 as f64);
            match ev.kind {
                PointerEventKind::Enter { .. } => {
                    if let Some(p) = &self.pointer {
                        let _ = p.set_cursor(conn, CursorIcon::Crosshair);
                    }
                    self.cursor = g;
                }
                PointerEventKind::Motion { .. } => {
                    self.cursor = g;
                    if self.drag_start.is_some() {
                        self.mark_all_dirty();
                    }
                }
                PointerEventKind::Press { button: BTN_LEFT, .. } => {
                    self.cursor = g;
                    self.drag_start = Some(g);
                }
                PointerEventKind::Press { .. } => {
                    // Right/middle click cancels.
                    self.outcome = Some(Outcome::Cancel);
                }
                PointerEventKind::Release { button: BTN_LEFT, .. } => {
                    self.cursor = g;
                    match self.selection() {
                        Some((x, y, w, h)) if w > 3 && h > 3 => {
                            self.outcome = Some(Outcome::Region { x, y, w, h });
                        }
                        _ => {
                            // A click without a real drag: no capture, keep selecting.
                            self.drag_start = None;
                            self.mark_all_dirty();
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm { &mut self.shm }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState { &mut self.registry_state }
    registry_handlers![OutputState, SeatState];
}

smithay_client_toolkit::delegate_registry!(App);
smithay_client_toolkit::delegate_dispatch2!(App);
