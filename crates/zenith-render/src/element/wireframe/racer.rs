//! The Formula One car (docs/specs/elements.md §4.22), of no team or year.

use std::f32::consts::TAU;

use super::models::Model;
use super::{Drawing, Point, curve};
use crate::theme::Ink;

/// A tyre's half height, and how high an axle is.
const TYRE: f32 = 0.36;
/// How far the axles are before and behind the middle.
const AXLE: f32 = 1.8;

/// Metres while it is drawn, its nose to +z.
pub(super) fn formula_one() -> Drawing {
    let mut m = Model::of(Ink::Blue);
    // The nose, the cockpit's sides, the engine cover and the tail.
    m.hull(
        &[
            (2.62, 0.2, 0.07, 0.04),
            (2.2, 0.27, 0.12, 0.08),
            (1.7, 0.36, 0.18, 0.15),
            (1.1, 0.42, 0.26, 0.22),
            (0.55, 0.42, 0.32, 0.25),
        ],
        8,
    );
    m.hull(
        &[
            (-0.32, 0.56, 0.24, 0.36),
            (-0.8, 0.52, 0.24, 0.36),
            (-1.4, 0.43, 0.17, 0.27),
            (-2.0, 0.36, 0.09, 0.14),
            (-2.4, 0.34, 0.05, 0.06),
        ],
        8,
    );
    m.ink(Ink::Dark);
    // The air intake over the driver, and the fin behind it.
    m.hoop([0.0, 0.82, -0.3], [0.12, 0.0, 0.0], [0.0, 0.1, 0.0], 12);
    m.ink(Ink::Blue);
    m.path(&[
        [0.0, 0.92, -0.3],
        [0.0, 0.88, -0.9],
        [0.0, 0.8, -1.7],
        [0.0, 0.5, -1.95],
    ]);
    m.ink(Ink::Yellow);
    // The driver's helmet and the wheel before it.
    m.joint([0.0, 0.7, 0.02], 0.13);
    m.ink(Ink::Grey);
    m.hoop([0.0, 0.62, 0.42], [0.13, 0.0, 0.0], [0.0, 0.06, 0.03], 10);
    m.ink(Ink::Dark);
    // The halo: one bar before the driver, a hoop round.
    m.path(&[[0.0, 0.62, 0.72], [0.0, 0.8, 0.52]]);
    m.path(&[[0.035, 0.62, 0.74], [0.02, 0.8, 0.54]]);

    let from = m.0.len();
    for up in [0.0, 0.04] {
        m.0.push(curve(12, |t| {
            let (x, z) = (t * TAU / 4.0).sin_cos();
            [0.27 * x, 0.8 + up - 0.04 * t, -0.28 + 0.8 * z]
        }));
    }
    // The cockpit's edge.
    m.path(&[
        [0.1, 0.65, 0.55],
        [0.25, 0.62, 0.35],
        [0.28, 0.66, -0.05],
        [0.2, 0.74, -0.32],
    ]);
    m.ink(Ink::Blue);
    // A side pod, its mouth in front and drawn in towards the tail.
    let pod = |z: f32, (near, far): (f32, f32), (low, high): (f32, f32)| -> Vec<Point> {
        let round = (high - low) * 0.3;
        vec![
            [near, low, z],
            [far - round, low, z],
            [far, low + round, z],
            [far, high - round, z],
            [far - round, high, z],
            [near, high, z],
        ]
    };
    m.loft(&[
        pod(0.5, (0.3, 0.72), (0.3, 0.6)),
        pod(0.1, (0.3, 0.76), (0.16, 0.62)),
        pod(-0.6, (0.24, 0.68), (0.12, 0.54)),
        pod(-1.2, (0.17, 0.42), (0.1, 0.4)),
        pod(-1.7, (0.1, 0.2), (0.1, 0.26)),
    ]);
    // The mirror.
    m.boxed([0.6, 0.7, 0.5], [0.09, 0.03, 0.02]);
    m.path(&[[0.52, 0.68, 0.5], [0.3, 0.55, 0.5]]);
    m.ink(Ink::Dark);
    // The floor and the diffuser's strakes.
    for y in [0.05, 0.09] {
        m.path(&[
            [0.0, y, 0.95],
            [0.3, y, 0.95],
            [0.74, y, 0.55],
            [0.78, y, -0.9],
            [0.52, y, -1.35],
            [0.5, y, -1.6],
            [0.5, y + 0.17, -2.15],
            [0.0, y + 0.17, -2.15],
        ]);
    }
    for x in [0.16, 0.33] {
        m.path(&[[x, 0.05, -1.6], [x, 0.22, -2.15], [x, 0.05, -2.1]]);
    }
    m.ink(Ink::White);
    // The front wing: four blades, one over the other, and the end plate.
    for n in 0..4 {
        let (back, up) = (n as f32 * 0.13, n as f32 * 0.045);
        let blade = |front: f32| -> Vec<Point> {
            vec![
                [0.0, 0.1 + up * 0.5, 2.78 - back - front],
                [0.35, 0.08 + up, 2.74 - back - front],
                [0.94, 0.1 + up * 1.4, 2.5 - back - front],
            ]
        };
        m.path(&blade(0.0));
        m.path(&blade(0.1));
    }
    for x in [0.35, 0.65] {
        m.path(&[[x, 0.08, 2.72], [x, 0.23, 2.2]]);
    }
    m.ink(Ink::Orange);
    m.closed(&[
        [0.95, 0.05, 2.58],
        [0.95, 0.14, 2.58],
        [0.96, 0.36, 2.2],
        [0.96, 0.36, 1.98],
        [0.96, 0.05, 1.98],
    ]);
    m.ink(Ink::White);
    // The rear wing: two blades, the end plate, the beam and its posts.
    for (y, z, deep) in [(0.78, -2.12, 0.24), (0.9, -2.34, 0.13)] {
        for (y, z) in [(y, z), (y + 0.05, z - deep)] {
            m.path(&[[0.0, y, z], [0.36, y + 0.01, z], [0.5, y + 0.03, z]]);
        }
        for x in [0.0, 0.25] {
            m.path(&[[x, y, z], [x, y + 0.05, z - deep]]);
        }
    }
    m.ink(Ink::Orange);
    m.closed(&[
        [0.5, 0.95, -2.08],
        [0.5, 0.95, -2.5],
        [0.5, 0.6, -2.5],
        [0.44, 0.32, -2.36],
        [0.44, 0.32, -2.12],
        [0.5, 0.6, -2.1],
    ]);
    m.ink(Ink::Dark);
    m.path(&[[0.0, 0.44, -2.2], [0.45, 0.42, -2.2]]);
    m.path(&[[0.0, 0.46, -2.34], [0.45, 0.44, -2.34]]);
    m.path(&[[0.05, 0.36, -2.1], [0.05, 0.78, -2.16]]);
    // Wheels: the tyre, the rim and the spokes on its outer side.
    for (z, near, far) in [(AXLE, 0.68, 0.98), (-AXLE, 0.6, 0.99)] {
        let round = |m: &mut Model, x: f32, out: f32, pieces: usize| {
            m.hoop([x, TYRE, z], [0.0, out, 0.0], [0.0, 0.0, out], pieces);
        };
        m.ink(Ink::Dark);
        round(&mut m, near, TYRE * 0.94, 24);
        round(&mut m, near + 0.05, TYRE, 24);
        round(&mut m, far - 0.05, TYRE, 24);
        round(&mut m, far, TYRE * 0.94, 24);
        m.ink(Ink::Silver);
        round(&mut m, far, 0.235, 20);
        round(&mut m, near, 0.235, 14);
        round(&mut m, far, 0.05, 8);
        for n in 0..12 {
            let (up, on) = (n as f32 / 12.0 * TAU).sin_cos();
            let at = |x: f32, out: f32| [x, TYRE + up * out, z + on * out];
            m.ink(Ink::Dark);
            m.path(&[at(near + 0.05, TYRE), at(far - 0.05, TYRE)]);
            m.ink(Ink::Silver);
            m.path(&[at(far, 0.05), at(far, 0.235)]);
        }
        m.ink(Ink::Dark);
        // The suspension: two arms high, two low, and the rod between.
        let body = if z > 0.0 {
            (0.16, 0.44, 0.3)
        } else {
            (0.12, 0.42, 0.24)
        };
        let (inner, high, low) = body;
        for (y, hub) in [(high, TYRE + 0.12), (low, TYRE - 0.14)] {
            for off in [0.28, -0.24] {
                m.path(&[[inner, y, z + off], [near, hub, z]]);
            }
        }
        m.path(&[[inner, high + 0.04, z + 0.05], [near, TYRE - 0.1, z]]);
    }
    m.mirror(from);
    m.fitted()
}
