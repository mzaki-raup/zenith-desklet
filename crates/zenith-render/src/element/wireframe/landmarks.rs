//! Landmarks of Malaysia, two aerials and an eagle
//! (docs/specs/elements.md §4.22), simplified until they are known at a
//! small size.

use std::f32::consts::{PI, TAU};

use super::models::Model;
use super::{Drawing, Point, curve, ring};
use crate::theme::Ink;

/// A dome like an onion's: how high and how far out, as parts of its own.
const ONION: [(f32, f32); 7] = [
    (0.0, 0.86),
    (0.14, 0.98),
    (0.32, 1.0),
    (0.55, 0.84),
    (0.76, 0.52),
    (0.9, 0.2),
    (1.0, 0.0),
];
/// Half a ball.
const ROUND: [(f32, f32); 6] = [
    (0.0, 1.0),
    (0.31, 0.95),
    (0.59, 0.81),
    (0.81, 0.59),
    (0.95, 0.31),
    (1.0, 0.0),
];
/// A dome so small that two rings of it are enough.
const SMALL: [(f32, f32); 3] = [(0.0, 0.95), (0.6, 0.8), (1.0, 0.0)];

/// A body turned round an upright axis through `at`.
fn turned(m: &mut Model, at: Point, profile: &[(f32, f32)], sides: usize, pieces: usize) {
    let from = m.0.len();
    m.lathe(profile, sides, pieces);
    m.shift(from, at);
}

/// A dome `out` wide and `high` with a spike on it.
fn dome(m: &mut Model, at: Point, (out, high): (f32, f32), form: &[(f32, f32)], sides: usize) {
    let profile: Vec<(f32, f32)> = form.iter().map(|&(y, r)| (y * high, r * out)).collect();
    turned(m, at, &profile, sides, (sides * 2).min(28));
    let [x, y, z] = at;
    m.path(&[[x, y + high, z], [x, y + high * 1.2 + out * 0.1, z]]);
}

/// An arch in a wall that faces the viewer: the middle of its foot, half its
/// width, how high it is, and how pointed (1 is round).
fn arch(m: &mut Model, [x, y, z]: Point, w: f32, high: f32, pointed: f32) {
    let spring = y + high - w * pointed;
    // One in a row is too small for more to show.
    let pieces = if w < 0.06 { 4 } else { 10 };
    let mut line = vec![[x - w, y, z]];
    line.extend((0..=pieces).map(|n| {
        let (up, side) = (PI * (1.0 - n as f32 / pieces as f32)).sin_cos();
        [x + w * side, spring + w * pointed * up, z]
    }));
    line.push([x + w, y, z]);
    m.path(&line);
}

/// A row of `count` arches from `x` on, each `step` after the last.
fn arcade(m: &mut Model, [x, y, z]: Point, step: f32, count: usize, high: f32) {
    for n in 0..count {
        arch(
            m,
            [x + step * n as f32, y, z],
            step.abs() * 0.36,
            high,
            1.25,
        );
    }
}

/// A dish `out` wide at `at`, facing the viewer and `up` radians above
/// level, on whose axis something stands at its focus.
fn dish(m: &mut Model, at: Point, up: f32, out: f32, (rings, ribs): (usize, usize)) {
    let (sin, cos) = up.sin_cos();
    let point = |part: f32, t: f32| -> Point {
        let (v, u) = (t * TAU).sin_cos();
        let (r, deep) = (part * out, part * part * out * 0.42);
        [
            at[0] + r * u,
            at[1] + r * v * cos + deep * sin,
            at[2] - r * v * sin + deep * cos,
        ]
    };
    for n in 1..=rings {
        m.0.push(curve(32, |t| point(n as f32 / rings as f32, t)));
    }
    for n in 0..ribs {
        m.0.push(curve(5, |t| point(t, n as f32 / ribs as f32)));
    }
    let far = out * 0.85;
    let focus = [at[0], at[1] + far * sin, at[2] + far * cos];
    m.joint(focus, out * 0.07);
    for n in 0..4 {
        m.path(&[point(0.8, n as f32 / 4.0 + 0.125), focus]);
    }
}

/// The KLCC towers: an eight-pointed star of a plan that steps in as it
/// rises, and the bridge between them.
pub(super) fn twin_towers() -> Drawing {
    let mut m = Model::of(Ink::Silver);
    let star = |y: f32, out: f32| -> Vec<Point> {
        (0..16)
            .map(|n| {
                let out = if n % 2 == 0 { out } else { out * 0.84 };
                ring(n as f32 / 16.0, out, y)
            })
            .collect()
    };
    let mut floors: Vec<Vec<Point>> = (0..=9).map(|n| star(n as f32 * 0.12, 0.15)).collect();
    for (y, out) in [
        (1.08, 0.128),
        (1.2, 0.128),
        (1.32, 0.128),
        (1.32, 0.104),
        (1.41, 0.104),
        (1.5, 0.104),
        (1.5, 0.076),
        (1.6, 0.076),
        (1.6, 0.05),
        (1.68, 0.044),
    ] {
        floors.push(star(y, out));
    }
    m.loft(&floors);
    // The pinnacle: a cone, a ball and a mast.
    m.lathe(&[(1.68, 0.034), (1.8, 0.014)], 6, 12);
    m.joint([0.0, 1.83, 0.0], 0.024);
    m.path(&[[0.0, 1.8, 0.0], [0.0, 2.02, 0.0]]);
    // The round annexe behind it.
    turned(
        &mut m,
        [0.05, 0.0, -0.2],
        &[(0.0, 0.075), (0.24, 0.075), (0.48, 0.075), (0.72, 0.075)],
        8,
        16,
    );
    m.shift(0, [0.28, 0.0, 0.0]);
    m.mirror(0);
    m.ink(Ink::Sky);
    // The bridge of two decks, on legs that lean together.
    for y in [0.72, 0.755, 0.79] {
        for z in [-0.025, 0.025] {
            m.path(&[[-0.14, y, z], [0.14, y, z]]);
        }
    }
    for n in 0..=6 {
        let x = n as f32 * 0.046 - 0.138;
        for z in [-0.025, 0.025] {
            m.path(&[[x, 0.72, z], [x, 0.79, z]]);
        }
    }
    m.ink(Ink::Silver);
    for x in [-0.135, 0.135] {
        for z in [-0.02, 0.02] {
            m.path(&[[x, 0.5, z], [x * 0.06, 0.72, z]]);
        }
    }
    m.ink(Ink::Stone);
    m.boxed([0.0, -0.03, 0.0], [0.56, 0.03, 0.34]);
    m.fitted()
}

/// The first Penang Bridge: a long road on piers, and in its middle four
/// slender towers that hold it by fans of cables.
pub(super) fn penang_bridge() -> Drawing {
    const TOWER: f32 = 0.3;
    const WIDE: f32 = 0.075;
    let mut m = Model::of(Ink::Grey);
    let road = |x: f32| 0.05 * (1.0 - x * x);
    for (y, z) in [(0.0, WIDE), (-0.035, WIDE), (0.02, WIDE)] {
        m.0.push(curve(24, |t| {
            let x = t * 2.0 - 1.0;
            [x, road(x) + y, z]
        }));
    }
    for x in [-TOWER, TOWER] {
        m.ink(Ink::Silver);
        // A tower: a leg, thinner above each of its shoulders, and a spike.
        for (low, high, thick) in [(-0.3, 0.1, 0.022), (0.1, 0.42, 0.017), (0.42, 0.56, 0.008)] {
            m.rod(
                ([x, low, WIDE + 0.02], thick),
                ([x, high, WIDE + 0.02], thick),
                4,
            );
        }
        m.path(&[[x, 0.56, WIDE + 0.02], [x, 0.66, WIDE + 0.02]]);
        m.ink(Ink::White);
        for n in 1..=7 {
            let off = n as f32 * 0.04;
            for side in [-1.0, 1.0] {
                let foot = x + side * off;
                m.path(&[
                    [x, 0.24 + n as f32 * 0.025, WIDE + 0.02],
                    [foot, road(foot), WIDE],
                ]);
            }
        }
    }
    m.ink(Ink::Stone);
    let piers = [0.62, 0.71, 0.8, 0.89, 0.98];
    for x in piers.into_iter().flat_map(|x| [-x, x]) {
        m.rod(
            ([x, -0.3, WIDE * 0.6], 0.016),
            ([x, road(x) - 0.06, WIDE * 0.6], 0.016),
            4,
        );
        m.path(&[
            [x, road(x) - 0.06, 0.0],
            [x, road(x) - 0.06, WIDE * 1.1],
            [x, road(x) - 0.035, WIDE],
        ]);
    }
    m.across(0, 2);
    m.ink(Ink::Grey);
    for n in 0..=24 {
        let x = n as f32 / 12.0 - 1.0;
        m.path(&[[x, road(x), -WIDE], [x, road(x), WIDE]]);
    }
    for x in [-TOWER, TOWER] {
        m.ink(Ink::Silver);
        for y in [-0.08, 0.1] {
            m.path(&[[x, y, -WIDE - 0.02], [x, y, WIDE + 0.02]]);
        }
        m.ink(Ink::Stone);
        m.boxed([x, -0.32, 0.0], [0.07, 0.025, 0.15]);
    }
    m.fitted()
}

/// The Porta de Santiago: the gate that is left of A Famosa.
pub(super) fn a_famosa() -> Drawing {
    let mut m = Model::of(Ink::Stone);
    let (w, top, front, back) = (0.46, 0.8, 0.34, -0.46);
    // The walls, worn along their top.
    let worn = [0.0, 0.03, -0.02, 0.02, -0.05, -0.02, -0.09, -0.05, -0.14];
    for x in [-w, w] {
        let crest: Vec<Point> = (0..9)
            .map(|n| {
                [
                    x,
                    top - 0.06 + worn[n],
                    front + (back - front) * n as f32 / 8.0,
                ]
            })
            .collect();
        m.path(&crest);
        m.path(&[[x, 0.0, front], [x, 0.0, back]]);
        for z in [front, back] {
            m.path(&[[x, 0.0, z], [x, top - if z < 0.0 { 0.2 } else { 0.06 }, z]]);
        }
        // Its courses of stone, each laid over the joints of the last.
        for row in 1..7 {
            let y = row as f32 * 0.1;
            m.path(&[[x, y, front], [x, y, back]]);
            for n in 0..5 {
                let z = front - 0.08 - n as f32 * 0.16 - if row % 2 == 0 { 0.08 } else { 0.0 };
                m.path(&[[x, y - 0.1, z], [x, y, z]]);
            }
        }
    }
    m.path(&[[-w, 0.0, back], [w, 0.0, back]]);
    m.path(&[
        [-w, top - 0.2, back],
        [-0.2, top - 0.12, back],
        [0.1, top - 0.18, back],
        [w, top - 0.2, back],
    ]);
    m.ink(Ink::Sand);
    // The way through: the arch in front, with its band, and the one behind.
    for (w, high, z) in [
        (0.2, 0.5, front),
        (0.24, 0.54, front),
        (0.2, 0.5, -0.06),
        (0.2, 0.5, back),
    ] {
        arch(&mut m, [0.0, 0.0, z], w, high, 1.0);
    }
    m.ink(Ink::Stone);
    for (x, y) in [(-0.2, 0.0), (0.2, 0.0), (-0.2, 0.3), (0.2, 0.3), (0.0, 0.5)] {
        m.path(&[[x, y, front], [x, y, back]]);
    }
    m.ink(Ink::Sand);
    // The front: pilasters, a ledge, the coat of arms between two scrolls.
    let from = m.0.len();
    for x in [0.27, 0.35] {
        m.path(&[[x, 0.0, front + 0.03], [x, 0.56, front + 0.03]]);
    }
    m.path(&[[0.25, 0.05, front + 0.03], [0.37, 0.05, front + 0.03]]);
    m.path(&[[0.25, 0.52, front + 0.03], [0.37, 0.52, front + 0.03]]);
    m.path(&[
        [0.0, 0.62, front + 0.02],
        [0.12, 0.63, front + 0.02],
        [0.17, 0.68, front + 0.02],
        [0.12, 0.76, front + 0.02],
        [0.0, 0.77, front + 0.02],
    ]);
    m.path(&[
        [0.2, 0.62, front],
        [0.3, 0.64, front],
        [0.31, 0.74, front],
        [0.2, 0.76, front],
    ]);
    m.mirror(from);
    m.hoop(
        [0.0, 0.695, front + 0.02],
        [0.055, 0.0, 0.0],
        [0.0, 0.055, 0.0],
        12,
    );
    m.ink(Ink::Stone);
    for (y, out) in [(0.57, 0.05), (0.6, 0.05), (0.8, 0.04), (0.83, 0.04)] {
        m.path(&[
            [-w, y, front],
            [-w, y, front + out],
            [w, y, front + out],
            [w, y, front],
        ]);
    }
    // The bell-cote over it.
    for z in [front, front - 0.1] {
        m.path(&[
            [-0.2, 0.83, z],
            [-0.12, 0.9, z],
            [-0.1, 1.12, z],
            [-0.04, 1.2, z],
            [0.05, 1.18, z],
            [0.1, 1.1, z],
            [0.12, 0.9, z],
            [0.2, 0.83, z],
        ]);
        arch(&mut m, [0.0, 0.88, z], 0.05, 0.2, 1.0);
    }
    // The watchman's turret on the corner.
    turned(
        &mut m,
        [w, 0.0, front],
        &[
            (0.58, 0.03),
            (0.68, 0.09),
            (0.92, 0.09),
            (0.93, 0.11),
            (1.0, 0.08),
            (1.05, 0.0),
        ],
        8,
        16,
    );
    m.ink(Ink::Grey);
    // The cannon on its carriage.
    m.rod(([-0.42, 0.13, 0.52], 0.045), ([-0.36, 0.19, 0.9], 0.028), 8);
    m.ink(Ink::Brown);
    m.boxed([-0.41, 0.07, 0.6], [0.07, 0.03, 0.13]);
    for z in [0.52, 0.68] {
        for x in [-0.49, -0.33] {
            m.hoop([x, 0.04, z], [0.0, 0.04, 0.0], [0.0, 0.0, 0.04], 10);
        }
    }
    m.fitted()
}

/// Mount Kinabalu: a broad block with steep sides, and a row of teeth along
/// its top.
pub(super) fn kinabalu() -> Drawing {
    /// The peaks, west to east: where, how high over the top and how wide.
    const PEAKS: [(f32, f32, f32, f32); 11] = [
        (-0.5, 0.08, 0.05, 0.13),
        (-0.36, 0.02, 0.11, 0.1),
        (-0.24, 0.1, 0.13, 0.08),
        (-0.12, -0.04, 0.17, 0.09),
        (0.0, 0.03, 0.2, 0.1),
        (0.1, -0.07, 0.13, 0.07),
        (0.22, 0.02, 0.16, 0.06),
        (0.3, 0.05, 0.19, 0.05),
        (0.37, 0.05, 0.17, 0.05),
        (0.47, -0.02, 0.1, 0.07),
        (0.58, 0.03, 0.05, 0.08),
    ];
    let high = |x: f32, z: f32| {
        // The block, spreading into its foothills.
        let off = ((x / 0.74).powi(4) + (z / 0.36).powi(4)).powf(0.25);
        let block = 0.46 / (1.0 + (off * 1.02).powi(6));
        let foot = 0.17 * (1.0 - (x * x + z * z) / 1.9).max(0.0);
        let gullies = 0.03 * (x * 17.0 + (z * 9.0).sin()).sin() * (off * 1.6).min(1.0);
        let hills = 0.025 * (x * 9.0 + 1.0).sin() * (z * 11.0).cos();
        let teeth = PEAKS
            .iter()
            .map(|&(px, pz, up, wide)| {
                let off = ((x - px).powi(2) + ((z - pz) * 0.7).powi(2)).sqrt();
                up * (1.0 - off / wide).max(0.0)
            })
            .fold(0.0, f32::max);
        block + foot + gullies + hills + teeth
    };
    let deep = 0.72;
    let mut m = Model::of(Ink::Grey);
    // Closer together over the ridge, where the teeth are.
    for n in 0..=16 {
        let t = n as f32 / 8.0 - 1.0;
        let z = deep * t.signum() * t.abs().powf(1.6);
        m.0.push(curve(56, |t| {
            let x = t * 2.0 - 1.0;
            [x, high(x, z), z]
        }));
    }
    for n in 0..=22 {
        let x = n as f32 / 11.0 - 1.0;
        m.0.push(curve(32, |t| {
            let z = (t * 2.0 - 1.0) * deep;
            [x, high(x, z), z]
        }));
    }
    // Forest at its foot, bare granite above the trees.
    m.shade(0, |[_, y, _]| match y {
        y if y > 0.52 => Ink::Silver,
        y if y > 0.42 => Ink::Grey,
        y if y > 0.2 => Ink::Forest,
        _ => Ink::Leaf,
    });
    m.fitted()
}

/// The courts at Putrajaya: a long block of tall arches, and in its middle a
/// great dome between two smaller ones.
pub(super) fn palace_of_justice() -> Drawing {
    let mut m = Model::of(Ink::Silver);
    // The wings, under a roof that stands out.
    m.boxed([0.0, 0.19, -0.05], [1.0, 0.19, 0.2]);
    m.boxed([0.0, 0.4, -0.05], [1.05, 0.02, 0.25]);
    let from = m.0.len();
    m.ink(Ink::Grey);
    arcade(&mut m, [0.4, 0.2, 0.15], 0.115, 6, 0.16);
    arcade(&mut m, [0.4, 0.0, 0.15], 0.115, 6, 0.14);
    m.path(&[[0.34, 0.18, 0.15], [1.0, 0.18, 0.15]]);
    m.again(from, |[x, y, _]| [x, y, -0.25]);
    m.ink(Ink::Silver);
    // A tower beside the middle, and its dome.
    m.boxed([0.26, 0.28, 0.1], [0.075, 0.28, 0.1]);
    m.ink(Ink::Grey);
    for y in [0.1, 0.25, 0.4] {
        arch(&mut m, [0.26, y, 0.2], 0.03, 0.1, 1.25);
    }
    m.ink(Ink::Silver);
    turned(
        &mut m,
        [0.26, 0.0, 0.1],
        &[(0.56, 0.075), (0.61, 0.075)],
        8,
        16,
    );
    m.ink(Ink::Sand);
    dome(&mut m, [0.26, 0.61, 0.1], (0.095, 0.15), &ONION, 8);
    m.mirror(from);
    m.ink(Ink::Silver);
    // The middle: its great arch, the porch of five in front, the steps.
    m.boxed([0.0, 0.26, 0.06], [0.185, 0.26, 0.13]);
    m.ink(Ink::Grey);
    arch(&mut m, [0.0, 0.2, 0.19], 0.11, 0.26, 1.2);
    arch(&mut m, [0.0, 0.2, 0.19], 0.14, 0.3, 1.2);
    m.ink(Ink::Silver);
    m.boxed([0.0, 0.1, 0.27], [0.21, 0.1, 0.08]);
    arcade(&mut m, [-0.164, 0.0, 0.35], 0.082, 5, 0.15);
    for n in 0..3 {
        let out = n as f32 * 0.035;
        m.path(&[
            [-0.24, -0.015 * n as f32, 0.35],
            [-0.24, -0.015 * n as f32, 0.39 + out],
            [0.24, -0.015 * n as f32, 0.39 + out],
            [0.24, -0.015 * n as f32, 0.35],
        ]);
    }
    turned(
        &mut m,
        [0.0, 0.0, -0.05],
        &[(0.52, 0.2), (0.57, 0.2), (0.62, 0.19)],
        16,
        32,
    );
    m.ink(Ink::Sand);
    dome(&mut m, [0.0, 0.62, -0.05], (0.225, 0.34), &ONION, 16);
    m.fitted()
}

/// The palace off Jalan Tuanku Abdul Halim: round tiers with a great ribbed
/// dome, a lower one in front of it, and small domes along the wings.
pub(super) fn istana_negara() -> Drawing {
    let mut m = Model::of(Ink::White);
    // The round heart of it, stepping in to the dome.
    let heart = [0.0, 0.0, -0.08];
    turned(
        &mut m,
        heart,
        &[
            (0.0, 0.42),
            (0.24, 0.42),
            (0.27, 0.44),
            (0.27, 0.32),
            (0.38, 0.32),
            (0.41, 0.33),
            (0.41, 0.23),
            (0.5, 0.21),
            (0.55, 0.21),
        ],
        14,
        28,
    );
    m.ink(Ink::Gold);
    dome(&mut m, [0.0, 0.55, -0.08], (0.225, 0.3), &ONION, 16);
    m.ink(Ink::White);
    // The hall in front and the porch before it, each under its own.
    turned(
        &mut m,
        [0.0, 0.0, 0.3],
        &[(0.0, 0.19), (0.22, 0.19), (0.25, 0.2)],
        12,
        28,
    );
    m.ink(Ink::Gold);
    dome(&mut m, [0.0, 0.25, 0.3], (0.175, 0.21), &ONION, 12);
    m.ink(Ink::White);
    m.boxed([0.0, 0.07, 0.55], [0.11, 0.07, 0.07]);
    arch(&mut m, [0.0, 0.0, 0.62], 0.05, 0.12, 1.2);
    m.ink(Ink::Gold);
    dome(&mut m, [0.0, 0.14, 0.55], (0.075, 0.09), &ONION, 8);
    let from = m.0.len();
    // The small domes round the heart, and a wing with its hipped roof.
    for (x, z) in [(0.27, 0.19), (0.38, -0.06), (0.27, -0.33)] {
        dome(&mut m, [x, 0.27, z], (0.05, 0.07), &SMALL, 6);
    }
    let block = |m: &mut Model, x: f32, w: f32, high: f32, d: f32| {
        m.ink(Ink::White);
        m.boxed([x, high / 2.0, -0.08], [w, high / 2.0, d]);
        m.ink(Ink::Sand);
        let (y, top) = (high, high + 0.08);
        for z in [-d - 0.03, d + 0.03] {
            let z = z - 0.08;
            m.closed(&[
                [x - w - 0.02, y, z],
                [x + w + 0.02, y, z],
                [x + w * 0.6, top, -0.08],
                [x - w * 0.6, top, -0.08],
            ]);
        }
    };
    block(&mut m, 0.62, 0.2, 0.17, 0.12);
    block(&mut m, 0.94, 0.12, 0.21, 0.2);
    m.ink(Ink::Gold);
    dome(&mut m, [0.62, 0.25, -0.08], (0.055, 0.075), &SMALL, 6);
    dome(&mut m, [0.94, 0.29, -0.08], (0.085, 0.11), &SMALL, 8);
    m.ink(Ink::White);
    arcade(&mut m, [0.47, 0.0, 0.04], 0.085, 5, 0.13);
    arcade(&mut m, [0.87, 0.0, 0.12], 0.07, 3, 0.15);
    m.mirror(from);
    m.ink(Ink::Grey);
    // The round drive.
    m.hoop([0.0, 0.0, 0.8], [0.22, 0.0, 0.0], [0.0, 0.0, 0.12], 28);
    m.hoop([0.0, 0.0, 0.8], [0.13, 0.0, 0.0], [0.0, 0.0, 0.065], 20);
    m.fitted()
}

/// The state mosque of Selangor at Shah Alam: one vast dome covered in a
/// lattice, and a minaret like a pencil at each corner.
pub(super) fn shah_alam_mosque() -> Drawing {
    let mut m = Model::of(Ink::White);
    // A minaret, on one corner and then on all.
    turned(
        &mut m,
        [0.6, 0.0, 0.6],
        &[
            (0.0, 0.055),
            (0.42, 0.05),
            (0.44, 0.068),
            (0.47, 0.068),
            (0.49, 0.046),
            (0.78, 0.042),
            (0.8, 0.058),
            (0.83, 0.058),
            (0.85, 0.036),
            (1.0, 0.034),
            (1.02, 0.044),
            (1.28, 0.0),
        ],
        6,
        8,
    );
    m.shade(0, |[_, y, _]| if y > 1.02 { Ink::Blue } else { Ink::White });
    m.mirror(0);
    m.across(0, 2);
    // The hall: its walls and the roof that leans up to the dome.
    let square = |y: f32, out: f32| -> Vec<Point> {
        [(-out, -out), (out, -out), (out, out), (-out, out)]
            .map(|(x, z)| [x, y, z])
            .to_vec()
    };
    m.loft(&[
        square(0.0, 0.46),
        square(0.2, 0.46),
        square(0.23, 0.48),
        square(0.34, 0.33),
    ]);
    m.loft(&[square(-0.03, 0.72), square(0.0, 0.72)]);
    let from = m.0.len();
    arcade(&mut m, [-0.39, 0.0, 0.46], 0.13, 7, 0.17);
    m.across(from, 2);
    m.again(from, |[x, y, z]| [z, y, x]);
    m.ink(Ink::Blue);
    // The dome: its lattice winds up it both ways.
    let at = |up: f32, turn: f32| -> Point {
        // A little more than half a ball, coming to a point.
        let out = 0.33 * (1.0 - up.powf(2.2)).max(0.0).sqrt() * (1.0 + 0.1 * (up * PI).sin());
        let [x, _, z] = ring(turn, out, 0.0);
        [x, 0.36 + up * 0.42, z]
    };
    for y in [0.34, 0.36] {
        m.0.push(curve(40, |t| ring(t, 0.33, y)));
    }
    for n in 0..18 {
        for way in [-1.0, 1.0] {
            m.ink(if way < 0.0 { Ink::Blue } else { Ink::Sky });
            m.0.push(curve(12, |t| at(t, (n as f32 + way * t * 4.5) / 18.0)));
        }
    }
    m.ink(Ink::Silver);
    m.path(&[[0.0, 0.78, 0.0], [0.0, 0.9, 0.0]]);
    m.fitted()
}

/// The Federal Territory Mosque off Jalan Duta: a round dome over great
/// half-round gables, twenty-one small ones about it, and two tall minarets.
pub(super) fn federal_mosque() -> Drawing {
    let mut m = Model::of(Ink::White);
    let square = |y: f32, w: f32| -> Vec<Point> {
        [(-w, -w), (w, -w), (w, w), (-w, w)]
            .map(|(x, z)| [x, y, z])
            .to_vec()
    };
    m.loft(&[square(0.0, 0.44), square(0.18, 0.44)]);
    m.loft(&[square(0.18, 0.3), square(0.3, 0.3)]);
    m.ink(Ink::Silver);
    // A gable on each side: rings of an arch, one in another.
    let from = m.0.len();
    for (w, z) in [(0.27, 0.3), (0.24, 0.32), (0.18, 0.32)] {
        arch(&mut m, [0.0, 0.18, z], w, w + 0.02, 1.0);
    }
    for n in 1..6 {
        let (up, side) = (n as f32 / 6.0 * PI).sin_cos();
        m.path(&[[0.0, 0.2, 0.32], [0.18 * side, 0.2 + 0.18 * up, 0.32]]);
    }
    arcade(&mut m, [-0.36, 0.0, 0.44], 0.12, 7, 0.15);
    m.across(from, 2);
    m.again(from, |[x, y, z]| [z, y, x]);
    m.ink(Ink::White);
    turned(&mut m, [0.0; 3], &[(0.42, 0.27), (0.49, 0.27)], 16, 36);
    m.ink(Ink::Teal);
    dome(&mut m, [0.0, 0.49, 0.0], (0.265, 0.24), &ROUND, 16);
    // The small domes: four at the corners of the dome, the rest along the
    // edge of the hall and over the way in.
    let small = |m: &mut Model, x: f32, y: f32, z: f32, out: f32| {
        dome(m, [x, y, z], (out, out), &SMALL, 5);
    };
    for x in [-0.27, 0.27] {
        for z in [-0.27, 0.27] {
            small(&mut m, x, 0.3, z, 0.055);
        }
    }
    for n in 0..4 {
        let along = n as f32 * 0.19 - 0.38;
        for (x, z) in [
            (along, 0.38),
            (0.38, -along),
            (-along, -0.38),
            (-0.38, along),
        ] {
            small(&mut m, x, 0.18, z, 0.042);
        }
    }
    m.ink(Ink::White);
    m.boxed([0.0, 0.08, 0.54], [0.1, 0.08, 0.1]);
    arch(&mut m, [0.0, 0.0, 0.64], 0.06, 0.13, 1.2);
    m.ink(Ink::Teal);
    small(&mut m, 0.0, 0.16, 0.54, 0.08);
    m.ink(Ink::White);
    // The minarets, with three balconies each.
    let from = m.0.len();
    turned(
        &mut m,
        [0.56, 0.0, 0.42],
        &[
            (0.0, 0.07),
            (0.3, 0.06),
            (0.5, 0.055),
            (0.53, 0.08),
            (0.56, 0.08),
            (0.57, 0.05),
            (0.75, 0.047),
            (0.78, 0.068),
            (0.81, 0.068),
            (0.82, 0.04),
            (0.96, 0.037),
            (0.99, 0.055),
            (1.01, 0.055),
            (1.02, 0.03),
            (1.1, 0.03),
            (1.24, 0.0),
        ],
        6,
        8,
    );
    m.shade(
        from,
        |[_, y, _]| if y > 1.02 { Ink::Teal } else { Ink::White },
    );
    m.mirror(from);
    m.fitted()
}

/// The state mosque of Malacca: wide roofs one over another, the last one
/// drawn up to a point, an arcade all round and a single minaret.
pub(super) fn al_azim_mosque() -> Drawing {
    let mut m = Model::of(Ink::Forest);
    let square = |y: f32, w: f32| -> Vec<Point> {
        // Points along each side too, so the slopes are lined.
        (0..16)
            .map(|n| {
                let (side, t) = (n / 4, (n % 4) as f32 / 4.0 * 2.0 - 1.0);
                let (x, z) = [(t, 1.0), (1.0, -t), (-t, -1.0), (-1.0, t)][side];
                [x * w, y, z * w]
            })
            .collect()
    };
    m.loft(&[square(0.17, 0.62), square(0.2, 0.62), square(0.29, 0.4)]);
    m.loft(&[square(0.32, 0.38), square(0.34, 0.41), square(0.41, 0.27)]);
    m.loft(&[
        square(0.45, 0.24),
        square(0.47, 0.27),
        square(0.55, 0.16),
        square(0.65, 0.09),
        square(0.77, 0.05),
    ]);
    m.ink(Ink::Gold);
    dome(&mut m, [0.0, 0.77, 0.0], (0.045, 0.06), &ONION, 6);
    m.ink(Ink::White);
    // The floor and the arcade under the first roof.
    m.closed(&square(0.0, 0.55));
    m.loft(&[square(-0.03, 0.6), square(0.0, 0.6)]);
    let from = m.0.len();
    arcade(&mut m, [-0.48, 0.0, 0.55], 0.137, 8, 0.16);
    m.across(from, 2);
    m.again(from, |[x, y, z]| [z, y, x]);
    // The minaret: a shaft of eight sides, its gallery, and a stage above.
    let from = m.0.len();
    turned(
        &mut m,
        [0.82, 0.0, 0.3],
        &[
            (0.0, 0.1),
            (0.08, 0.085),
            (0.66, 0.066),
            (0.76, 0.12),
            (0.82, 0.12),
            (0.88, 0.07),
            (1.0, 0.062),
            (1.04, 0.09),
            (1.07, 0.09),
            (1.12, 0.045),
            (1.18, 0.045),
        ],
        8,
        8,
    );
    m.ink(Ink::Gold);
    dome(&mut m, [0.82, 1.18, 0.3], (0.05, 0.07), &ONION, 6);
    // The small pavilion at its foot.
    let hall = |y: f32, w: f32| -> Vec<Point> {
        (0..8).map(|n| ring((n as f32 + 0.5) / 8.0, w, y)).collect()
    };
    let foot = m.0.len();
    m.ink(Ink::White);
    m.loft(&[hall(0.0, 0.13), hall(0.11, 0.13)]);
    m.ink(Ink::Forest);
    m.loft(&[hall(0.11, 0.18), hall(0.2, 0.07)]);
    m.ink(Ink::Gold);
    m.lathe(&[(0.2, 0.05), (0.25, 0.045), (0.29, 0.0)], 6, 12);
    m.shift(foot, [0.82, 0.0, 0.62]);
    m.shift(from, [0.02, 0.0, 0.0]);
    m.fitted()
}

/// An eagle circling, its wing tips spread.
pub(super) fn eagle() -> Drawing {
    let mut m = Model::of(Ink::Brown);
    m.hull(
        &[
            (0.5, 0.075, 0.04, 0.042),
            (0.42, 0.075, 0.06, 0.06),
            (0.32, 0.05, 0.062, 0.062),
            (0.18, 0.01, 0.1, 0.095),
            (-0.02, -0.01, 0.115, 0.11),
            (-0.22, 0.0, 0.085, 0.075),
            (-0.4, 0.01, 0.05, 0.03),
        ],
        8,
    );
    m.shade(
        0,
        |[_, _, z]| if z > 0.28 { Ink::White } else { Ink::Brown },
    );
    m.ink(Ink::Yellow);
    // The beak, hooked; the tail, a fan.
    let hook = [0.0, 0.0, 0.64];
    for from in [[0.0, 0.115, 0.5], [0.04, 0.08, 0.5], [-0.04, 0.08, 0.5]] {
        m.path(&[from, [from[0] * 0.5, 0.075, 0.61], hook]);
    }
    m.path(&[hook, [0.0, 0.035, 0.57], [0.0, 0.035, 0.5]]);
    m.ink(Ink::Brown);
    for n in 0..7 {
        let turn = (n as f32 - 3.0) * 0.17;
        let at = |along: f32, aside: f32| -> Point {
            let turn = turn + aside;
            [turn.sin() * along, 0.01, -0.34 - turn.cos() * along]
        };
        m.closed(&[at(0.04, 0.0), at(0.3, -0.08), at(0.42, 0.0), at(0.3, 0.08)]);
    }
    let from = m.0.len();
    m.ink(Ink::Yellow);
    m.hoop(
        [0.056, 0.095, 0.45],
        [0.0, 0.012, 0.0],
        [0.0, 0.0, 0.012],
        8,
    );
    m.ink(Ink::Brown);
    // Along the front of the wing, from the shoulder to the wrist and on.
    let front = |t: f32| -> Point {
        let x = 0.08 + 0.8 * t;
        let lift = 0.05 + 0.24 * (t * PI * 0.62).sin();
        [x, lift, 0.16 + 0.2 * (t * PI).sin() - 0.1 * t]
    };
    m.0.push(curve(14, front));
    for n in 0..17 {
        let t = n as f32 / 16.0;
        let root = front(0.03 + 0.94 * t);
        // Short feathers near the body; the last six are the fingers.
        let finger = ((t - 0.62) / 0.38).max(0.0);
        let long = 0.42 + 0.08 * (t * PI).sin() + 0.14 * finger;
        let turn = 0.12 * t + 1.25 * finger.powf(1.2);
        let (out, back) = turn.sin_cos();
        let thick = if finger > 0.0 { 0.022 } else { 0.028 };
        let at = |along: f32, aside: f32| -> Point {
            [
                root[0] + out * along * long + back * aside,
                root[1] - 0.05 * along + 0.07 * finger * along,
                root[2] - back * along * long + out * aside,
            ]
        };
        m.path(&[
            at(0.35, -thick),
            at(0.85, -thick),
            at(1.0, 0.0),
            at(0.85, thick),
            at(0.35, thick),
        ]);
        m.path(&[root, at(1.0, 0.0)]);
    }
    m.ink(Ink::Sand);
    // The row of short feathers over them.
    m.0.push(curve(16, |t| {
        let [x, y, z] = front(t);
        [x, y + 0.01, z - 0.14 - 0.012 * (t * 16.0 * PI).cos()]
    }));
    m.ink(Ink::Yellow);
    // The claws, drawn up.
    m.rod(
        ([0.05, -0.09, -0.08], 0.022),
        ([0.06, -0.17, -0.14], 0.012),
        5,
    );
    for aside in [-0.03, 0.0, 0.03] {
        m.path(&[
            [0.06, -0.17, -0.14],
            [0.06 + aside, -0.2, -0.08],
            [0.06 + aside * 1.2, -0.24, -0.08],
        ]);
    }
    m.path(&[[0.06, -0.17, -0.14], [0.06, -0.21, -0.18]]);
    m.mirror(from);
    // Banked, as one that circles is: its wings are seen from their flat.
    let (sin, cos) = 0.55_f32.sin_cos();
    for [x, y, _] in m.0.iter_mut().flatten() {
        (*x, *y) = (*x * cos - *y * sin, *x * sin + *y * cos);
    }
    m.fitted()
}

/// Where a satellite is followed from: a control building, a large dish and
/// a small one, a radome and a mast.
pub(super) fn ground_station() -> Drawing {
    let mut m = Model::of(Ink::Silver);
    // The large dish on its tower.
    m.lathe(
        &[(0.0, 0.17), (0.05, 0.17), (0.07, 0.1), (0.3, 0.075)],
        8,
        20,
    );
    for x in [-0.09, 0.09] {
        m.path(&[[x, 0.28, 0.0], [x, 0.44, -0.01], [x * 0.4, 0.47, 0.04]]);
    }
    m.ink(Ink::White);
    dish(&mut m, [0.0, 0.46, 0.03], 0.75, 0.38, (4, 14));
    m.shift(0, [-0.38, 0.0, -0.12]);
    // The small one.
    let from = m.0.len();
    m.ink(Ink::Silver);
    m.lathe(&[(0.0, 0.07), (0.16, 0.04)], 6, 12);
    m.ink(Ink::White);
    dish(&mut m, [0.0, 0.2, 0.02], 0.95, 0.17, (3, 10));
    m.shift(from, [0.02, 0.0, 0.52]);
    // The radome: a ball of triangles on a drum.
    let from = m.0.len();
    m.ink(Ink::Grey);
    m.lathe(&[(0.0, 0.15), (0.1, 0.15)], 10, 20);
    m.ink(Ink::White);
    let at = |row: usize, n: usize| -> Point {
        let (y, out) = (-0.62 + row as f32 * 0.51).sin_cos();
        ring(
            (n as f32 + row as f32 * 0.5) / 10.0,
            out * 0.19,
            0.21 + y * 0.19,
        )
    };
    for row in 0..5 {
        m.closed(&(0..10).map(|n| at(row, n)).collect::<Vec<_>>());
        if row < 4 {
            m.closed(
                &(0..10)
                    .flat_map(|n| [at(row, n), at(row + 1, n)])
                    .collect::<Vec<_>>(),
            );
        }
    }
    for n in 0..10 {
        m.path(&[at(4, n), [0.0, 0.4, 0.0]]);
    }
    m.shift(from, [0.5, 0.0, 0.42]);
    m.ink(Ink::Sand);
    // The building: two floors of windows, a lower wing, a door.
    m.boxed([0.42, 0.12, -0.3], [0.34, 0.12, 0.16]);
    m.boxed([0.54, 0.28, -0.32], [0.16, 0.04, 0.11]);
    m.ink(Ink::Sky);
    for y in [0.05, 0.15] {
        for n in 0..6 {
            let x = 0.13 + n as f32 * 0.1;
            m.closed(&[
                [x, y, -0.14],
                [x + 0.07, y, -0.14],
                [x + 0.07, y + 0.055, -0.14],
                [x, y + 0.055, -0.14],
            ]);
        }
    }
    m.ink(Ink::Red);
    // The mast, braced.
    let leg = |y: f32, n: usize| {
        let [x, y, z] = ring(n as f32 / 3.0, 0.05 * (1.0 - y / 1.3), y);
        [x + 0.18, y + 0.24, z - 0.36]
    };
    let stages: Vec<Vec<Point>> = (0..7)
        .map(|s| (0..3).map(|n| leg(s as f32 * 0.11, n)).collect())
        .collect();
    m.loft(&stages);
    for s in 0..6 {
        for n in 0..3 {
            m.path(&[leg(s as f32 * 0.11, n), leg((s + 1) as f32 * 0.11, n + 1)]);
        }
    }
    m.path(&[[0.18, 0.9, -0.36], [0.18, 1.06, -0.36]]);
    m.ink(Ink::Leaf);
    // The ground and its fence.
    let (w, d) = (0.86, 0.72);
    m.boxed([0.0, 0.03, 0.0], [w, 0.03, d]);
    for n in 1..12 {
        let t = n as f32 / 6.0 - 1.0;
        for side in [-1.0, 1.0] {
            m.path(&[[t * w, 0.0, side * d], [t * w, 0.06, side * d]]);
            m.path(&[[side * w, 0.0, t * d], [side * w, 0.06, t * d]]);
        }
    }
    m.fitted()
}

/// One great dish on the ground, on the wheel that turns it.
pub(super) fn satellite_dish() -> Drawing {
    let mut m = Model::of(Ink::White);
    let up: f32 = 0.72;
    let at = [0.0, 0.18, 0.02];
    dish(&mut m, at, up, 0.72, (6, 20));
    m.ink(Ink::Grey);
    // The frame behind it: a ring, held by struts to its middle.
    let (sin, cos) = up.sin_cos();
    let behind = |out: f32, far: f32, t: f32| -> Point {
        let (v, u) = (t * TAU).sin_cos();
        [
            at[0] + out * u,
            at[1] + out * v * cos + far * sin,
            at[2] - out * v * sin + far * cos,
        ]
    };
    m.0.push(curve(24, |t| behind(0.36, -0.06, t)));
    m.0.push(curve(16, |t| behind(0.12, -0.2, t)));
    for n in 0..10 {
        let t = n as f32 / 10.0;
        // The dish itself is 0.42 of its width deep at the rim.
        m.path(&[
            behind(0.12, -0.2, t),
            behind(0.36, -0.06, t),
            behind(0.6, 0.21, t),
        ]);
    }
    m.ink(Ink::Silver);
    // The arms, the weights behind, and the turntable.
    let from = m.0.len();
    m.path(&[[0.2, -0.5, 0.18], [0.16, 0.05, -0.1], [0.2, -0.5, -0.3]]);
    m.path(&[[0.2, -0.28, 0.07], [0.19, -0.28, -0.21]]);
    m.path(&[[0.12, -0.5, 0.18], [0.12, 0.05, -0.1], [0.12, -0.5, -0.3]]);
    m.path(&[[0.12, 0.05, -0.1], [0.16, 0.05, -0.1]]);
    m.ink(Ink::Orange);
    m.boxed([0.16, -0.06, -0.32], [0.04, 0.06, 0.07]);
    m.ink(Ink::Silver);
    m.path(&[[0.16, 0.0, -0.25], [0.16, 0.05, -0.1]]);
    m.mirror(from);
    m.lathe(
        &[(-0.5, 0.36), (-0.56, 0.36), (-0.56, 0.3), (-0.78, 0.33)],
        14,
        32,
    );
    m.ink(Ink::Stone);
    for y in [-0.78, -0.82] {
        m.0.push(curve(40, |t| ring(t, 0.5, y)));
    }
    m.ink(Ink::Sky);
    // The door and the ladder.
    m.closed(&[
        [-0.05, -0.78, 0.335],
        [0.05, -0.78, 0.335],
        [0.05, -0.62, 0.31],
        [-0.05, -0.62, 0.31],
    ]);
    m.ink(Ink::Yellow);
    for x in [0.12, 0.18] {
        m.path(&[[x, -0.8, 0.42], [x, -0.5, 0.33]]);
    }
    for n in 0..6 {
        let t = n as f32 / 6.0;
        m.path(&[
            [0.12, -0.78 + 0.28 * t, 0.414 - 0.084 * t],
            [0.18, -0.78 + 0.28 * t, 0.414 - 0.084 * t],
        ]);
    }
    m.fitted()
}
