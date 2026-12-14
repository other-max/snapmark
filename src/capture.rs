//! Direct screen capture through ext-image-copy-capture-v1 (no portal).
//!
//! Uses its own Wayland connection so it stays independent of the overlay UI.
//! Each output is captured into an RGBA image tagged with the output's name.

use std::os::fd::AsFd;

use memmap2::MmapMut;
use wayland_client::{
    globals::{registry_queue_init, GlobalListContents},
    protocol::{wl_buffer, wl_output, wl_registry, wl_shm, wl_shm_pool},
    Connection, Dispatch, QueueHandle, WEnum,
};
use wayland_protocols::ext::{
    image_capture_source::v1::client::{
        ext_image_capture_source_v1::ExtImageCaptureSourceV1,
        ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1,
    },
    image_copy_capture::v1::client::{
        ext_image_copy_capture_frame_v1::{self, ExtImageCopyCaptureFrameV1},
        ext_image_copy_capture_manager_v1::{ExtImageCopyCaptureManagerV1, Options},
        ext_image_copy_capture_session_v1::{self, ExtImageCopyCaptureSessionV1},
    },
};

/// One captured output: tightly packed RGBA8, `width * height * 4` bytes.
pub struct OutputImage {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Top-left corner in global desktop coordinates, when the capture knows it.
    /// On Wayland it arrives later with the output's info, so this stays None.
    pub pos: Option<(f32, f32)>,
}

#[derive(Default)]
struct OutputSlot {
    output: Option<wl_output::WlOutput>,
    name: Option<String>,
    // Session constraints.
    size: Option<(u32, u32)>,
    formats: Vec<wl_shm::Format>,
    constraints_done: bool,
    stopped: bool,
    // Frame result.
    ready: bool,
    failed: Option<String>,
}

#[derive(Default)]
struct State {
    slots: Vec<OutputSlot>,
}

pub fn capture_all() -> Result<Vec<OutputImage>, String> {
    let conn = Connection::connect_to_env().map_err(|e| format!("wayland connect: {e}"))?;
    let (globals, mut queue) =
        registry_queue_init::<State>(&conn).map_err(|e| format!("registry: {e}"))?;
    let qh = queue.handle();
    let mut state = State::default();

    let shm: wl_shm::WlShm = globals.bind(&qh, 1..=1, ()).map_err(|e| format!("wl_shm: {e}"))?;
    let source_mgr: ExtOutputImageCaptureSourceManagerV1 = globals
        .bind(&qh, 1..=1, ())
        .map_err(|e| format!("ext_output_image_capture_source_manager_v1 missing: {e}"))?;
    let copy_mgr: ExtImageCopyCaptureManagerV1 = globals
        .bind(&qh, 1..=1, ())
        .map_err(|e| format!("ext_image_copy_capture_manager_v1 missing: {e}"))?;

    // Bind every wl_output (v4 for the name event).
    for g in globals.contents().clone_list() {
        if g.interface == "wl_output" {
            let idx = state.slots.len();
            let out: wl_output::WlOutput =
                globals.registry().bind(g.name, g.version.min(4), &qh, idx);
            state.slots.push(OutputSlot { output: Some(out), ..Default::default() });
        }
    }
    queue.roundtrip(&mut state).map_err(|e| e.to_string())?;

    // One capture session per output.
    let mut sessions = Vec::new();
    for (idx, slot) in state.slots.iter().enumerate() {
        let src: ExtImageCaptureSourceV1 =
            source_mgr.create_source(slot.output.as_ref().unwrap(), &qh, ());
        let session = copy_mgr.create_session(&src, Options::empty(), &qh, idx);
        sessions.push((src, session));
    }
    while !state.slots.iter().all(|s| s.constraints_done || s.stopped) {
        queue.blocking_dispatch(&mut state).map_err(|e| e.to_string())?;
    }

    // Allocate shm buffers and request one frame from each session.
    struct Pending {
        idx: usize,
        map: MmapMut,
        stride: u32,
        format: wl_shm::Format,
        _buf: wl_buffer::WlBuffer,
        _frame: ExtImageCopyCaptureFrameV1,
    }
    let mut pending = Vec::new();
    for (idx, slot) in state.slots.iter().enumerate() {
        if slot.stopped {
            continue;
        }
        let (w, h) = slot.size.ok_or("no buffer size from compositor")?;
        let format = pick_format(&slot.formats)
            .ok_or_else(|| format!("no usable shm format, offered {:?}", slot.formats))?;
        let stride = w * 4;
        let len = (stride * h) as usize;
        let fd = rustix::fs::memfd_create("snapmark-capture", rustix::fs::MemfdFlags::CLOEXEC)
            .map_err(|e| e.to_string())?;
        rustix::fs::ftruncate(&fd, len as u64).map_err(|e| e.to_string())?;
        let file = std::fs::File::from(fd);
        let map = unsafe { MmapMut::map_mut(&file) }.map_err(|e| e.to_string())?;
        let pool = shm.create_pool(file.as_fd(), len as i32, &qh, ());
        let buf = pool.create_buffer(0, w as i32, h as i32, stride as i32, format, &qh, ());
        pool.destroy();

        let frame = sessions[idx].1.create_frame(&qh, idx);
        frame.attach_buffer(&buf);
        frame.damage_buffer(0, 0, w as i32, h as i32);
        frame.capture();
        pending.push(Pending { idx, map, stride, format, _buf: buf, _frame: frame });
    }
    while !pending
        .iter()
        .all(|p| state.slots[p.idx].ready || state.slots[p.idx].failed.is_some())
    {
        queue.blocking_dispatch(&mut state).map_err(|e| e.to_string())?;
    }

    let mut images = Vec::new();
    for p in pending {
        let slot = &state.slots[p.idx];
        if let Some(reason) = &slot.failed {
            return Err(format!("capture of {:?} failed: {reason}", slot.name));
        }
        let (w, h) = slot.size.unwrap();
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h as usize {
            let src = &p.map[y * p.stride as usize..][..w as usize * 4];
            let dst = &mut rgba[y * w as usize * 4..][..w as usize * 4];
            for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
                // wl_shm formats are little-endian: [AX]RGB8888 = B,G,R,A in memory;
                // [AX]BGR8888 = R,G,B,A in memory.
                match p.format {
                    wl_shm::Format::Xrgb8888 | wl_shm::Format::Argb8888 => {
                        d.copy_from_slice(&[s[2], s[1], s[0], 255])
                    }
                    _ => d.copy_from_slice(&[s[0], s[1], s[2], 255]),
                }
            }
        }
        images.push(OutputImage {
            name: slot.name.clone().unwrap_or_else(|| format!("output{}", p.idx)),
            width: w,
            height: h,
            rgba,
            pos: None,
        });
    }
    for (src, session) in sessions {
        session.destroy();
        src.destroy();
    }
    Ok(images)
}

fn pick_format(offered: &[wl_shm::Format]) -> Option<wl_shm::Format> {
    use wl_shm::Format::*;
    [Xrgb8888, Argb8888, Xbgr8888, Abgr8888].into_iter().find(|f| offered.contains(f))
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event,
        _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<wl_output::WlOutput, usize> for State {
    fn event(state: &mut Self, _: &wl_output::WlOutput, event: wl_output::Event, idx: &usize,
        _: &Connection, _: &QueueHandle<Self>) {
        if let wl_output::Event::Name { name } = event {
            state.slots[*idx].name = Some(name);
        }
    }
}

impl Dispatch<ExtImageCopyCaptureSessionV1, usize> for State {
    fn event(state: &mut Self, _: &ExtImageCopyCaptureSessionV1,
        event: ext_image_copy_capture_session_v1::Event, idx: &usize,
        _: &Connection, _: &QueueHandle<Self>) {
        use ext_image_copy_capture_session_v1::Event;
        let slot = &mut state.slots[*idx];
        match event {
            Event::BufferSize { width, height } => slot.size = Some((width, height)),
            Event::ShmFormat { format: WEnum::Value(f) } => slot.formats.push(f),
            Event::Done => slot.constraints_done = true,
            Event::Stopped => slot.stopped = true,
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureFrameV1, usize> for State {
    fn event(state: &mut Self, _: &ExtImageCopyCaptureFrameV1,
        event: ext_image_copy_capture_frame_v1::Event, idx: &usize,
        _: &Connection, _: &QueueHandle<Self>) {
        use ext_image_copy_capture_frame_v1::Event;
        let slot = &mut state.slots[*idx];
        match event {
            Event::Ready => slot.ready = true,
            Event::Failed { reason } => slot.failed = Some(format!("{reason:?}")),
            _ => {}
        }
    }
}

wayland_client::delegate_noop!(State: ignore wl_shm::WlShm);
wayland_client::delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
wayland_client::delegate_noop!(State: ignore wl_buffer::WlBuffer);
wayland_client::delegate_noop!(State: ExtOutputImageCaptureSourceManagerV1);
wayland_client::delegate_noop!(State: ExtImageCaptureSourceV1);
wayland_client::delegate_noop!(State: ExtImageCopyCaptureManagerV1);
