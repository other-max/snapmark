//! Export: drop shadow on a transparent margin, PNG encode, save, copy to clipboard.

use std::path::PathBuf;
#[cfg(target_os = "linux")]
use std::{io::Write, process::{Command, Stdio}};

/// RGBA8 image.
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

pub struct Shadow {
    /// Blur radius in px (the shadow's softness).
    pub radius: u32,
    pub offset: (i32, i32),
    /// 0.0–1.0 peak opacity of the shadow.
    pub opacity: f32,
}


/// Places `img` on a transparent canvas with a soft black shadow behind it.
pub fn with_drop_shadow(img: &Rgba, s: &Shadow) -> Rgba {
    let r = s.radius as i32;
    // Margin big enough for blur + offset on every side.
    let pad_l = (r * 2 - s.offset.0).max(0) as u32;
    let pad_r = (r * 2 + s.offset.0).max(0) as u32;
    let pad_t = (r * 2 - s.offset.1).max(0) as u32;
    let pad_b = (r * 2 + s.offset.1).max(0) as u32;
    let w = img.width + pad_l + pad_r;
    let h = img.height + pad_t + pad_b;

    // Shadow mask: the image rectangle, offset, then blurred.
    let mut mask = vec![0f32; (w * h) as usize];
    let x0 = (pad_l as i32 + s.offset.0) as u32;
    let y0 = (pad_t as i32 + s.offset.1) as u32;
    for y in y0..y0 + img.height {
        mask[(y * w + x0) as usize..(y * w + x0 + img.width) as usize].fill(1.0);
    }
    // Three box blurs ≈ gaussian.
    let box_r = (s.radius / 2).max(1) as usize;
    for _ in 0..3 {
        box_blur_h(&mut mask, w as usize, h as usize, box_r);
        box_blur_v(&mut mask, w as usize, h as usize, box_r);
    }

    let mut out = vec![0u8; (w * h * 4) as usize];
    for (i, m) in mask.iter().enumerate() {
        out[i * 4 + 3] = (m * s.opacity * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    // Image is opaque; paste it over the shadow.
    for y in 0..img.height {
        let src = &img.data[(y * img.width * 4) as usize..][..(img.width * 4) as usize];
        let dst_off = (((y + pad_t) * w + pad_l) * 4) as usize;
        out[dst_off..dst_off + src.len()].copy_from_slice(src);
    }
    Rgba { width: w, height: h, data: out }
}

fn box_blur_h(buf: &mut [f32], w: usize, h: usize, r: usize) {
    let mut row = vec![0f32; w];
    let norm = 1.0 / (2 * r + 1) as f32;
    for y in 0..h {
        let line = &mut buf[y * w..(y + 1) * w];
        let mut acc = 0f32;
        for i in 0..=r.min(w - 1) {
            acc += line[i];
        }
        for x in 0..w {
            row[x] = acc * norm;
            if x + r + 1 < w {
                acc += line[x + r + 1];
            }
            if x >= r {
                acc -= line[x - r];
            }
        }
        line.copy_from_slice(&row);
    }
}

fn box_blur_v(buf: &mut [f32], w: usize, h: usize, r: usize) {
    let mut col = vec![0f32; h];
    let norm = 1.0 / (2 * r + 1) as f32;
    for x in 0..w {
        let mut acc = 0f32;
        for i in 0..=r.min(h - 1) {
            acc += buf[i * w + x];
        }
        for y in 0..h {
            col[y] = acc * norm;
            if y + r + 1 < h {
                acc += buf[(y + r + 1) * w + x];
            }
            if y >= r {
                acc -= buf[(y - r) * w + x];
            }
        }
        for y in 0..h {
            buf[y * w + x] = col[y];
        }
    }
}

pub fn encode_png(img: &Rgba) -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut bytes, img.width, img.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut writer = enc.write_header().expect("png header");
        writer.write_image_data(&img.data).expect("png data");
    }
    bytes
}

pub fn save(png: &[u8], dir: &std::path::Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let name = chrono::Local::now().format("snapmark_%Y-%m-%d_%H-%M-%S.png").to_string();
    let path = dir.join(name);
    std::fs::write(&path, png)?;
    Ok(path)
}

#[cfg(target_os = "linux")]
/// wl-copy forks into the background and keeps serving the image after we exit.
pub fn copy_to_clipboard(png: &[u8]) -> std::io::Result<()> {
    let mut child = Command::new("wl-copy")
        .args(["--type", "image/png"])
        .stdin(Stdio::piped())
        .spawn()?;
    child.stdin.take().unwrap().write_all(png)?;
    let status = child.wait()?;
    if !status.success() {
        return Err(std::io::Error::other(format!("wl-copy exited with {status}")));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn copy_text(text: &str) {
    let _ = Command::new("wl-copy").arg("-n").arg(text).status();
}

#[cfg(target_os = "linux")]
pub fn notify(path: &std::path::Path) {
    let p = path.display().to_string();
    let _ = Command::new("notify-send")
        .args(["-a", "Snapmark", "-i", &p, "Screenshot copied", &p])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

#[cfg(target_os = "linux")]
pub fn notify_copied() {
    let _ = Command::new("notify-send")
        .args(["-a", "Snapmark", "-i", "edit-copy", "Screenshot copied", "On the clipboard (not saved)"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

#[cfg(target_os = "macos")]
pub fn copy_to_clipboard(png: &[u8]) -> std::io::Result<()> {
    crate::mac::clipboard::copy_png(png)
}

#[cfg(target_os = "macos")]
pub fn notify(path: &std::path::Path) {
    let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    crate::mac::clipboard::notify("Screenshot copied", &format!("Saved as {name}"));
}

#[cfg(target_os = "macos")]
pub fn notify_copied() {
    crate::mac::clipboard::notify("Screenshot copied", "On the clipboard (not saved)");
}
