//! Export: drop shadow on a transparent margin, PNG encode, save. Pure image work;
//! the clipboard and notifications live in `platform`.

use std::io::Write;
use std::path::{Path, PathBuf};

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
        let mut acc: f32 = line[..=r.min(w - 1)].iter().sum();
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

/// Writes `png` to `dir` as `snapmark_<date>_<time>.png`. A second capture in the same
/// second gets `_2`, `_3` and so on: an existing file is never overwritten.
pub fn save(png: &[u8], dir: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let stem = chrono::Local::now().format("snapmark_%Y-%m-%d_%H-%M-%S").to_string();
    for n in 1.. {
        let name = if n == 1 { format!("{stem}.png") } else { format!("{stem}_{n}.png") };
        let path = dir.join(name);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                f.write_all(png)?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("snapmark-test-{}", std::process::id()));
        let a = save(b"one", &dir).unwrap();
        let b = save(b"two", &dir).unwrap();
        assert_ne!(a, b);
        assert_eq!(std::fs::read(&a).unwrap(), b"one");
        assert_eq!(std::fs::read(&b).unwrap(), b"two");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn shadow_pads_and_keeps_the_image() {
        let img = Rgba { width: 4, height: 3, data: vec![200; 4 * 3 * 4] };
        let out = with_drop_shadow(&img, &Shadow { radius: 2, offset: (0, 1), opacity: 0.5 });
        assert_eq!((out.width, out.height), (4 + 8, 3 + 8));
        // Pad: left 4, top 3. The image's first pixel lands there unchanged.
        let i = ((3 * out.width + 4) * 4) as usize;
        assert_eq!(&out.data[i..i + 4], &[200, 200, 200, 200]);
        // A corner stays fully transparent.
        assert_eq!(out.data[3], 0);
    }
}
