//! Renders one of every annotation onto a test card and saves it as a PNG, with the
//! drop shadow. Checks the renderer without a desktop (CI runs it on macOS).
//!
//!     cargo run --example render_test -- out.png

use snapmark::model::{self, Obj, PALETTE, p};
use snapmark::{config, export, render};

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "render-test.png".into());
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
        Obj::Arrow {
            pts: vec![p(60.0, 80.0), p(200.0, 40.0), p(330.0, 140.0)],
            color: PALETTE[0],
            width: 5.0,
            head: true,
            from: None,
        },
        Obj::Arrow {
            pts: vec![p(60.0, 200.0), p(330.0, 230.0)],
            color: PALETTE[4],
            width: 3.0,
            head: true,
            from: None,
        },
        Obj::Arrow {
            pts: vec![p(60.0, 300.0), p(160.0, 260.0), p(240.0, 340.0), p(330.0, 290.0)],
            color: PALETTE[3],
            width: 5.0,
            head: false,
            from: None,
        },
        Obj::Rect {
            center: p(520.0, 110.0),
            size: (180.0, 100.0),
            rot: 0.0,
            color: PALETTE[0],
            width: 5.0,
            cross: false,
        },
        Obj::Rect {
            center: p(760.0, 120.0),
            size: (150.0, 90.0),
            rot: 0.3,
            color: PALETTE[6],
            width: 5.0,
            cross: true,
        },
        Obj::Step { n: 1, center: p(470.0, 300.0), tip: p(470.0 - 27.0, 300.0 + 36.0), color: PALETTE[0], r: 17.0 },
        Obj::Step { n: 2, center: p(560.0, 300.0), tip: p(650.0, 380.0), color: PALETTE[4], r: 17.0 },
        Obj::Step { n: 12, center: p(470.0, 430.0), tip: p(520.0, 430.0), color: PALETTE[2], r: 23.0 },
        Obj::Text {
            center: p(220.0, 430.0),
            text: "Click here to\nsubmit the form".into(),
            size: 22.0,
            rot: 0.0,
            color: PALETTE[0],
            measured: (0.0, 0.0),
            tid: 1,
        },
        Obj::Text {
            center: p(760.0, 300.0),
            text: "Rotated note".into(),
            size: 18.0,
            rot: -0.25,
            color: PALETTE[2],
            measured: (0.0, 0.0),
            tid: 2,
        },
        Obj::Arrow {
            pts: vec![p(0.0, 0.0), p(330.0, 380.0), p(380.0, 300.0)],
            color: PALETTE[0],
            width: 5.0,
            head: true,
            from: Some(1),
        },
        Obj::Emoji { center: p(640.0, 450.0), ch: "✅".into(), size: 56.0, rot: 0.0, measured: (0.0, 0.0) },
        Obj::Emoji { center: p(760.0, 440.0), ch: "🔥".into(), size: 84.0, rot: 0.4, measured: (0.0, 0.0) },
    ];
    let mut r = render::Renderer::new();
    r.measure(&mut objs, 1.0);
    model::resolve_attachments(&mut objs);
    let pm = r.render(&base, &objs, None, 1.0);
    let img = export::Rgba { width: w, height: h, data: render::rgba_from_pixmap(&pm) };
    let img = config::ShadowCfg::default().apply(img, 1.0);
    std::fs::write(&out, export::encode_png(&img)).expect("write the PNG");
    println!("{out}");
}
