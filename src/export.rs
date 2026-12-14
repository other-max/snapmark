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

/// Clipboard and notifications on Linux, built in (no wl-copy or notify-send needed).
///
/// A Wayland clipboard entry lives only as long as some process serves it, so each copy
/// starts a copy of snapmark (`--serve-clipboard MIME`) that offers the data until
/// something else is copied, like wl-copy does. If the compositor lacks the
/// data-control protocol that this needs, wl-copy is used instead when it is installed.
#[cfg(target_os = "linux")]
fn serve(mime: &str, data: &[u8]) -> std::io::Result<()> {
    let spawn = |cmd: &mut Command| -> std::io::Result<()> {
        let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn()?;
        child.stdin.take().unwrap().write_all(data)?;
        // The server reports "ready" (or an error) on stderr once it owns the clipboard.
        let mut err = child.stderr.take().unwrap();
        let mut line = Vec::new();
        let mut byte = [0u8; 1];
        while let Ok(1) = std::io::Read::read(&mut err, &mut byte) {
            if byte[0] == b'\n' {
                break;
            }
            line.push(byte[0]);
        }
        let line = String::from_utf8_lossy(&line).into_owned();
        if line == "ready" {
            return Ok(());
        }
        let _ = child.wait();
        Err(std::io::Error::other(if line.is_empty() { "clipboard server exited".into() } else { line }))
    };
    let exe = std::env::current_exe()?;
    let mut server = Command::new(exe);
    server.args(["--serve-clipboard", mime]);
    // Own session and process group: the server must outlive snapmark and whatever
    // launched it (a shortcut daemon or terminal that closes or kills its group).
    // SAFETY: setsid is async-signal-safe and touches nothing in the parent.
    unsafe {
        use std::os::unix::process::CommandExt;
        server.pre_exec(|| rustix::process::setsid().map(|_| ()).map_err(std::io::Error::from));
    }
    match spawn(&mut server) {
        Ok(()) => Ok(()),
        Err(e) => {
            let mut wl = Command::new("wl-copy");
            if mime.starts_with("text/") { wl.arg("-n") } else { wl.args(["--type", mime]) };
            let mut child = wl.stdin(Stdio::piped()).spawn().map_err(|_| e)?;
            child.stdin.take().unwrap().write_all(data)?;
            let status = child.wait()?;
            if status.success() { Ok(()) } else { Err(std::io::Error::other(format!("wl-copy exited with {status}"))) }
        }
    }
}

/// `snapmark --serve-clipboard MIME`: reads the data on stdin and serves it as the
/// clipboard until another app takes it over. Prints "ready" or an error on stderr.
#[cfg(target_os = "linux")]
pub fn serve_clipboard(mime: &str) {
    use std::io::Read;
    use wl_clipboard_rs::copy::{MimeType, Options, ServeRequests, Source};
    let mut data = Vec::new();
    if let Err(e) = std::io::stdin().read_to_end(&mut data) {
        eprintln!("{e}");
        return;
    }
    let mime = if mime.starts_with("text/") { MimeType::Text } else { MimeType::Specific(mime.to_string()) };
    let mut opts = Options::new();
    opts.serve_requests(ServeRequests::Unlimited).foreground(true);
    let prepared = match opts.prepare_copy(Source::Bytes(data.into_boxed_slice()), mime) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return;
        }
    };
    eprintln!("ready");
    // snapmark stops reading stderr after "ready"; later writes would just fail quietly.
    let _ = prepared.serve();
}

#[cfg(target_os = "linux")]
pub fn copy_to_clipboard(png: &[u8]) -> std::io::Result<()> {
    serve("image/png", png)
}

#[cfg(target_os = "linux")]
pub fn copy_text(text: &str) {
    if let Err(e) = serve("text/plain;charset=utf-8", text.as_bytes()) {
        eprintln!("snapmark: clipboard failed: {e}");
    }
}

#[cfg(target_os = "linux")]
fn show_notification(icon: &str, body: &str) {
    let _ = notify_rust::Notification::new()
        .appname("Snapmark")
        .summary("Screenshot copied")
        .body(body)
        .icon(icon)
        .show();
}

#[cfg(target_os = "linux")]
pub fn notify(path: &std::path::Path) {
    let p = path.display().to_string();
    show_notification(&p, &p);
}

#[cfg(target_os = "linux")]
pub fn notify_copied() {
    show_notification("edit-copy", "On the clipboard (not saved)");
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
