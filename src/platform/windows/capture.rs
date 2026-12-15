//! Screen capture on Windows with GDI: one `BitBlt` from the desktop per monitor.
//!
//! Each monitor is captured at its real pixel size; `OutputImage::scale` is its display
//! scaling (1.5 at 150%). Windows places monitors in pixels, each at its own scale, so
//! their logical positions come from `platform::layout`.

use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, EnumDisplayMonitors, GdiFlush, GetDC, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
    MONITORINFOEXW, ReleaseDC, SRCCOPY, SelectObject,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
use windows_sys::core::BOOL;

use crate::platform::OutputImage;
use crate::platform::layout::{PhysicalMonitor, logical_layout};

struct Monitor {
    name: String,
    rect: RECT,
    scale: f32,
}

unsafe extern "system" fn collect(mon: HMONITOR, _dc: HDC, _rect: *mut RECT, data: LPARAM) -> BOOL {
    // SAFETY: `data` is the `&mut Vec<Monitor>` that `monitors` passed in.
    let list = unsafe { &mut *(data as *mut Vec<Monitor>) };
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if unsafe { GetMonitorInfoW(mon, (&raw mut info).cast::<MONITORINFO>()) } == 0 {
        return 1;
    }
    let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
    let scale = if unsafe { GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) } == 0 {
        dpi_x.max(96) as f32 / 96.0
    } else {
        1.0
    };
    let len = info.szDevice.iter().position(|&c| c == 0).unwrap_or(info.szDevice.len());
    list.push(Monitor {
        name: String::from_utf16_lossy(&info.szDevice[..len]),
        rect: info.monitorInfo.rcMonitor,
        scale,
    });
    1
}

fn monitors() -> Vec<Monitor> {
    let mut list: Vec<Monitor> = Vec::new();
    unsafe { EnumDisplayMonitors(null_mut(), std::ptr::null(), Some(collect), (&raw mut list) as LPARAM) };
    list
}

/// Copies one rectangle of the desktop into tightly packed RGBA.
fn grab(screen: HDC, r: &RECT) -> Result<Vec<u8>, String> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || h <= 0 {
        return Err("a monitor reported no size".into());
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // negative: rows run top to bottom
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        let mem = CreateCompatibleDC(screen);
        let mut bits = null_mut();
        let dib = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if mem.is_null() || dib.is_null() || bits.is_null() {
            if !dib.is_null() {
                DeleteObject(dib);
            }
            if !mem.is_null() {
                DeleteDC(mem);
            }
            return Err("out of memory for a screen capture".into());
        }
        let old = SelectObject(mem, dib);
        // CAPTUREBLT includes layered (translucent) windows.
        let ok = BitBlt(mem, 0, 0, w, h, screen, r.left, r.top, SRCCOPY | CAPTUREBLT) != 0;
        // GDI may batch drawing; the bits must be complete before they are read.
        GdiFlush();
        let len = w as usize * h as usize * 4;
        let rgba = ok.then(|| {
            // BGRX → RGBA. The fourth byte is undefined after BitBlt; screens are opaque.
            let bgrx = std::slice::from_raw_parts(bits.cast::<u8>(), len);
            bgrx.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect::<Vec<u8>>()
        });
        SelectObject(mem, old);
        DeleteObject(dib);
        DeleteDC(mem);
        rgba.ok_or_else(|| format!("BitBlt failed: {}", std::io::Error::last_os_error()))
    }
}

/// Captures every monitor. The one under the pointer comes first: the editor gives it
/// the keyboard.
pub fn capture_all() -> Result<Vec<OutputImage>, String> {
    super::dpi_aware();
    let mut mons = monitors();
    if mons.is_empty() {
        return Err("no monitors found".into());
    }
    let mut cursor = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut cursor) };
    let under = |m: &Monitor| {
        let r = m.rect;
        cursor.x >= r.left && cursor.x < r.right && cursor.y >= r.top && cursor.y < r.bottom
    };
    if let Some(i) = mons.iter().position(under) {
        mons.swap(0, i);
    }
    let phys: Vec<PhysicalMonitor> = mons
        .iter()
        .map(|m| PhysicalMonitor {
            x: m.rect.left,
            y: m.rect.top,
            w: m.rect.right - m.rect.left,
            h: m.rect.bottom - m.rect.top,
            scale: m.scale,
        })
        .collect();
    let pos = logical_layout(&phys);

    let screen = unsafe { GetDC(null_mut()) };
    if screen.is_null() {
        return Err("can't read the screen".into());
    }
    let mut out = Vec::new();
    let mut result = Ok(());
    for ((m, p), at) in mons.iter().zip(&phys).zip(pos) {
        match grab(screen, &m.rect) {
            Ok(rgba) => out.push(OutputImage {
                name: m.name.clone(),
                width: p.w as u32,
                height: p.h as u32,
                rgba,
                pos: Some(at),
                scale: Some(m.scale),
                pixel_pos: Some((p.x, p.y)),
            }),
            Err(e) => {
                result = Err(e);
                break;
            }
        }
    }
    unsafe { ReleaseDC(null_mut(), screen) };
    result.map(|()| out)
}
