//! What the present-path spikes share: arguments, the test drawing and the
//! pixel-order conversion. Spike code: it ends in an ADR, not in the app.

use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

/// `--seconds N` (exit after N ticks), `--x`, `--y` (top-left, physical
/// pixels).
pub struct Options {
    pub seconds: Option<u64>,
    pub x: i32,
    pub y: i32,
}

impl Options {
    pub fn from_args() -> Self {
        let mut o = Options {
            seconds: None,
            x: 200,
            y: 200,
        };
        let args: Vec<String> = std::env::args().skip(1).collect();
        for pair in args.chunks(2) {
            let value = pair.get(1).and_then(|v| v.parse::<i64>().ok());
            match (pair[0].as_str(), value) {
                ("--seconds", Some(v)) => o.seconds = u64::try_from(v).ok(),
                ("--x", Some(v)) => o.x = v as i32,
                ("--y", Some(v)) => o.y = v as i32,
                (other, _) => panic!("unknown spike argument {other}"),
            }
        }
        o
    }
}

/// A translucent disc, a ring with soft edges and a seconds hand: enough
/// alpha gradation to judge the present path's edges.
pub fn draw_gauge(pixmap: &mut Pixmap, ticks: u64) {
    pixmap.fill(Color::TRANSPARENT);
    let size = pixmap.width() as f32;
    let c = size / 2.0;
    let r = size * 0.45;

    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    // Disc at 55 % alpha.
    paint.set_color_rgba8(16, 20, 32, 140);
    let disc = PathBuilder::from_circle(c, c, r).expect("a circle");
    pixmap.fill_path(
        &disc,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );

    // Ring.
    paint.set_color_rgba8(64, 200, 255, 230);
    let ring = PathBuilder::from_circle(c, c, r * 0.9).expect("a circle");
    let stroke = Stroke {
        width: size * 0.04,
        ..Stroke::default()
    };
    pixmap.stroke_path(&ring, &paint, &stroke, Transform::identity(), None);

    // Seconds hand.
    let angle = (ticks % 60) as f32 / 60.0 * std::f32::consts::TAU;
    let mut hand = PathBuilder::new();
    hand.move_to(c, c);
    hand.line_to(c + angle.sin() * r * 0.8, c - angle.cos() * r * 0.8);
    let hand = hand.finish().expect("a line");
    paint.set_color_rgba8(255, 90, 140, 255);
    let stroke = Stroke {
        width: size * 0.02,
        line_cap: tiny_skia::LineCap::Round,
        ..Stroke::default()
    };
    pixmap.stroke_path(&hand, &paint, &stroke, Transform::identity(), None);
}

/// tiny-skia stores premultiplied RGBA; Windows wants premultiplied BGRA.
pub fn rgba_to_bgra_premul(src: &[u8], dst: &mut [u8]) {
    for (s, d) in src
        .as_chunks::<4>()
        .0
        .iter()
        .zip(dst.as_chunks_mut::<4>().0)
    {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = s[3];
    }
}
