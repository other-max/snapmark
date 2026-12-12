//! snapmark: region screenshot → annotate → save + copy (with drop shadow).
//!
//! `snapmark`                 capture a region, then annotate
//! `snapmark --edit FILE.png` annotate an existing image (no capture)
//! `snapmark --render-test OUT.png`  draw one of every annotation onto a test card

mod capture;
mod config;
mod doc;
mod editor;
mod export;
mod render;
mod select;

fn load_png(path: &str) -> Result<export::Rgba, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut dec = png::Decoder::new(std::io::BufReader::new(file));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or("png too big")?];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let px = &buf[..info.buffer_size()];
    let data: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => px.chunks_exact(4).flat_map(|c| {
            // Flatten any transparency onto white; the editor works on opaque images.
            let a = c[3] as u32;
            let f = |v: u8| ((v as u32 * a + 255 * (255 - a)) / 255) as u8;
            [f(c[0]), f(c[1]), f(c[2]), 255]
        }).collect(),
        png::ColorType::Rgb => px.chunks_exact(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        png::ColorType::Grayscale => px.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::GrayscaleAlpha => px.chunks_exact(2).flat_map(|c| [c[0], c[0], c[0], 255]).collect(),
        other => return Err(format!("unsupported png colour type {other:?}")),
    };
    Ok(export::Rgba { width: info.width, height: info.height, data })
}

fn render_test(out: &str) {
    use doc::{p, Obj, PALETTE};
    let (w, h) = (900u32, 520u32);
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let v = if ((x / 40) + (y / 40)) % 2 == 0 { 236 } else { 246 };
            data.extend_from_slice(&[v, v, (v as u32 + 4).min(255) as u8, 255]);
        }
    }
    let base = render::pixmap_from_rgba(w, h, data);
    let mut objs = vec![
        Obj::Arrow { pts: vec![p(60.0, 80.0), p(200.0, 40.0), p(330.0, 140.0)], color: PALETTE[0], width: 5.0, head: true },
        Obj::Arrow { pts: vec![p(60.0, 200.0), p(330.0, 230.0)], color: PALETTE[4], width: 3.0, head: true },
        Obj::Arrow { pts: vec![p(60.0, 300.0), p(160.0, 260.0), p(240.0, 340.0), p(330.0, 290.0)], color: PALETTE[3], width: 5.0, head: false },
        Obj::Rect { center: p(520.0, 110.0), size: (180.0, 100.0), rot: 0.0, color: PALETTE[0], width: 5.0, cross: false },
        Obj::Rect { center: p(760.0, 120.0), size: (150.0, 90.0), rot: 0.3, color: PALETTE[6], width: 5.0, cross: true },
        Obj::Step { n: 1, center: p(470.0, 300.0), tip: p(470.0 - 27.0, 300.0 + 36.0), color: PALETTE[0], r: 17.0 },
        Obj::Step { n: 2, center: p(560.0, 300.0), tip: p(650.0, 380.0), color: PALETTE[4], r: 17.0 },
        Obj::Step { n: 12, center: p(470.0, 430.0), tip: p(520.0, 430.0), color: PALETTE[2], r: 23.0 },
        Obj::Text { center: p(220.0, 430.0), text: "Click here to\nsubmit the form".into(), size: 22.0, rot: 0.0, color: PALETTE[0], measured: (0.0, 0.0) },
        Obj::Text { center: p(760.0, 300.0), text: "Rotated note".into(), size: 18.0, rot: -0.25, color: PALETTE[2], measured: (0.0, 0.0) },
        Obj::Emoji { center: p(640.0, 450.0), ch: "✅".into(), size: 56.0, rot: 0.0, measured: (0.0, 0.0) },
        Obj::Emoji { center: p(760.0, 440.0), ch: "🔥".into(), size: 84.0, rot: 0.4, measured: (0.0, 0.0) },
    ];
    let mut r = render::Renderer::new();
    let pm = r.render(&base, &mut objs, None);
    let img = export::Rgba { width: w, height: h, data: render::rgba_from_pixmap(&pm) };
    let sh = config::ShadowCfg::default();
    let img = export::with_drop_shadow(&img, &export::Shadow { radius: sh.radius, offset: (0, sh.offset_y), opacity: sh.opacity });
    std::fs::write(out, export::encode_png(&img)).expect("write");
    println!("{out}");
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let args: Vec<String> = std::env::args().collect();
    let config = config::Config::load();
    match args.get(1).map(String::as_str) {
        Some("--render-test") => render_test(args.get(2).map_or("render-test.png", |s| s)),
        Some("--edit") => match args.get(2).map(|f| load_png(f)) {
            Some(Ok(img)) => editor::run(img, config),
            Some(Err(e)) => eprintln!("snapmark: {e}"),
            None => eprintln!("usage: snapmark --edit FILE.png"),
        },
        Some(other) => eprintln!("snapmark: unknown argument {other}"),
        None => {
            if let Some(region) = select::run() {
                editor::run(region, config);
            }
        }
    }
}
