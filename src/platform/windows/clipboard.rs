//! The Windows clipboard. Data is handed over when copied (not rendered on request), so
//! it stays pasteable after snapmark exits.

use std::io;

use clipboard_win::{Clipboard, formats, raw};

/// How many times to try opening the clipboard; another app may hold it for a moment.
const ATTEMPTS: usize = 10;

fn err(e: clipboard_win::ErrorCode) -> io::Error {
    io::Error::other(e.to_string())
}

/// Puts the image on the clipboard twice: as "PNG" with its transparent shadow (browsers,
/// Office, Slack and most chat apps read this), and as a plain bitmap for apps that
/// only read bitmaps (Paint), with the shadow laid on white so its margin isn't black.
pub fn copy_png(png: &[u8]) -> io::Result<()> {
    let dib = dib_on_white(png)?;
    let png_format = raw::register_format("PNG").ok_or_else(|| io::Error::other("can't register the PNG format"))?;
    let _open = Clipboard::new_attempts(ATTEMPTS).map_err(err)?;
    raw::empty().map_err(err)?;
    raw::set_without_clear(png_format.get(), png).map_err(err)?;
    raw::set_without_clear(formats::CF_DIB, &dib).map_err(err)
}

/// Puts plain text on the clipboard.
pub fn copy_text(text: &str) -> io::Result<()> {
    let _open = Clipboard::new_attempts(ATTEMPTS).map_err(err)?;
    raw::set_string(text).map_err(err)
}

/// The clipboard's text, if any.
pub fn paste_text() -> Option<String> {
    clipboard_win::get_clipboard_string().ok()
}

/// A CF_DIB (a BITMAPINFOHEADER, then bottom-up 32-bit BGR rows) of `png`, its alpha
/// blended onto white.
fn dib_on_white(png: &[u8]) -> io::Result<Vec<u8>> {
    let mut reader = png::Decoder::new(io::Cursor::new(png)).read_info().map_err(io::Error::other)?;
    let mut rgba = vec![0; reader.output_buffer_size().ok_or_else(|| io::Error::other("image too large"))?];
    let info = reader.next_frame(&mut rgba).map_err(io::Error::other)?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return Err(io::Error::other("expected an 8-bit RGBA image"));
    }
    Ok(dib_from_rgba(&rgba[..info.buffer_size()], info.width, info.height))
}

fn dib_from_rgba(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    const HEADER: u32 = 40;
    let size = width * height * 4;
    let mut out = Vec::with_capacity((HEADER + size) as usize);
    // BITMAPINFOHEADER, little-endian: size, width, height (positive: bottom-up), planes,
    // bits per pixel, compression (BI_RGB), image size, resolution x/y, colours used/important.
    out.extend_from_slice(&HEADER.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(height as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    let on_white = |c: u8, a: u8| ((c as u32 * a as u32 + 255 * (255 - a as u32) + 127) / 255) as u8;
    for row in rgba.chunks_exact(width as usize * 4).rev() {
        for p in row.chunks_exact(4) {
            out.extend_from_slice(&[on_white(p[2], p[3]), on_white(p[1], p[3]), on_white(p[0], p[3]), 255]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dib_is_bottom_up_bgr_on_white() {
        // 1 × 2: an opaque red pixel on top, a transparent one below.
        let dib = dib_from_rgba(&[255, 0, 0, 255, 0, 0, 0, 0], 1, 2);
        assert_eq!(dib.len(), 40 + 8);
        assert_eq!(&dib[4..12], &[1, 0, 0, 0, 2, 0, 0, 0]);
        // First row in the file is the bottom one: transparent → white.
        assert_eq!(&dib[40..44], &[255, 255, 255, 255]);
        assert_eq!(&dib[44..48], &[0, 0, 255, 255]);
    }
}
