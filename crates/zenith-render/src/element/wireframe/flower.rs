//! The hibiscus, Malaysia's bunga raya (docs/specs/elements.md §4.22).

use std::f32::consts::{PI, TAU};

use super::models::Model;
use super::{Drawing, Point, curve};
use crate::theme::Ink;

/// The flower, facing +z and a little up, on its stem with two leaves; a
/// petal is about 1 long.
pub(super) fn hibiscus() -> Drawing {
    let mut m = Model::of(Ink::Red);
    for n in 0..5 {
        petal(&mut m, n as f32 / 5.0 * TAU);
    }
    // Dark in the throat.
    m.shade(0, |[x, y, _]| {
        if x.hypot(y) < 0.27 {
            Ink::Rust
        } else {
            Ink::Red
        }
    });

    // The column out of the middle, bent up, with the anthers on its outer
    // half and five stigmas at its end.
    let along = |t: f32| -> Point { [0.0, 0.3 * t * t, 1.25 * t - 0.12] };
    m.ink(Ink::Rose);
    for side in [-1.0, 1.0] {
        m.0.push(curve(10, |t| {
            let [_, y, z] = along(t);
            [side * (0.045 - 0.025 * t), y, z]
        }));
    }
    for n in 0..20 {
        let [x, y, z] = along(0.52 + n as f32 * 0.021);
        // A golden turn apart, so they stand all round it.
        let (sin, cos) = (n as f32 * 2.4).sin_cos();
        let tip = [x + 0.12 * cos, y + 0.12 * sin, z + 0.03];
        m.ink(Ink::Rose);
        m.path(&[[x, y, z], tip]);
        m.ink(Ink::Yellow);
        m.hoop(tip, [0.028, 0.0, 0.0], [0.0, 0.028, 0.0], 6);
    }
    let [x, y, z] = along(1.0);
    for n in 0..5 {
        let (sin, cos) = (n as f32 / 5.0 * TAU).sin_cos();
        let tip = [x + 0.09 * cos, y + 0.09 * sin, z + 0.09];
        m.ink(Ink::Rose);
        m.path(&[[x, y, z], tip]);
        m.ink(Ink::Red);
        m.hoop(tip, [0.03, 0.0, 0.0], [0.0, 0.03, 0.0], 6);
    }

    // The cup behind it.
    m.ink(Ink::Leaf);
    m.hoop([0.0, 0.0, -0.3], [0.07, 0.0, 0.0], [0.0, 0.07, 0.0], 10);
    for n in 0..5 {
        let at = |turn: f32, out: f32, z: f32| {
            let (sin, cos) = (turn / 5.0 * TAU).sin_cos();
            [out * sin, out * cos, z]
        };
        let n = n as f32;
        m.path(&[
            at(n, 0.07, -0.3),
            at(n + 0.1, 0.17, -0.16),
            at(n + 0.5, 0.26, 0.06),
            at(n + 0.9, 0.17, -0.16),
            at(n + 1.0, 0.07, -0.3),
        ]);
    }

    // Up to here it looks straight ahead: lift its face.
    let (sin, cos) = 0.3_f32.sin_cos();
    for [_, y, z] in m.0.iter_mut().flatten() {
        (*y, *z) = (*y * cos + *z * sin, *z * cos - *y * sin);
    }

    let stem = |t: f32| -> Point { [0.0, -0.1 - 1.55 * t * t, -0.3 - 0.35 * (t * PI / 2.0).sin()] };
    for side in [-1.0, 1.0] {
        m.0.push(curve(10, |t| {
            let [_, y, z] = stem(t);
            [side * 0.03, y, z]
        }));
    }
    leaf(&mut m, stem(0.72), (1.0, 0.95));
    leaf(&mut m, stem(0.86), (-1.0, 0.8));
    m.fitted()
}

/// The petal at `turn` from the top: broad towards its end, waved at the
/// edge, bent back there, and one side over the next petal.
fn petal(m: &mut Model, turn: f32) {
    let (sin, cos) = turn.sin_cos();
    // `s` from its foot (0) to its end (1), `side` from edge to edge.
    let at = |s: f32, side: f32| -> Point {
        let half = 0.08 + 0.41 * (s.powf(1.5) * PI * 0.86).sin().max(0.0).powf(0.8);
        let wave = (side * 10.0).sin() * s.powi(3);
        // Its end is round: the edges stop short of the middle.
        let out = 0.08 + s * (1.02 - 0.24 * side * side) + 0.02 * wave;
        let x = side * half;
        let z = 0.36 * (s * 1.9).sin().max(-1.0) - 0.12 + 0.09 * side * s + 0.045 * wave;
        [x * cos + out * sin, out * cos - x * sin, z]
    };
    // Up one side, over the end and down the other.
    m.0.push(
        curve(10, |t| at(t, -1.0))
            .into_iter()
            .chain(curve(14, |t| at(1.0, 2.0 * t - 1.0)).into_iter().skip(1))
            .chain(curve(10, |t| at(1.0 - t, 1.0)).into_iter().skip(1))
            .collect(),
    );
    for (side, end) in [
        (-0.6, 0.9),
        (-0.3, 0.95),
        (0.0, 0.97),
        (0.3, 0.95),
        (0.6, 0.9),
    ] {
        m.0.push(curve(8, |t| at(0.04 + (end - 0.04) * t, side)));
    }
    for s in [0.45, 0.75] {
        m.0.push(curve(10, |t| at(s, 2.0 * t - 1.0)));
    }
}

/// A leaf from `foot` out to one `side`, `long`, with teeth, a rib and
/// veins.
fn leaf(m: &mut Model, foot: Point, (side, long): (f32, f32)) {
    let at = |t: f32, across: f32| -> Point {
        let half = 0.27 * long * (t.powf(0.75) * PI).sin().max(0.0) * (1.0 - 0.25 * t);
        [
            foot[0] + side * long * (0.1 + 0.9 * t),
            foot[1] + 0.25 * t - 0.3 * t * t + across * half * 0.55,
            foot[2] + 0.25 * t + across * half * 0.85,
        ]
    };
    m.ink(Ink::Leaf);
    for edge in [-1.0, 1.0] {
        // Every other point is a tooth.
        let line = (0..=14).map(|n| {
            let tooth = if n % 2 == 1 && n > 3 { 1.12 } else { 1.0 };
            at(n as f32 / 14.0, edge * tooth)
        });
        m.0.push(line.collect());
    }
    m.ink(Ink::Forest);
    m.path(&[
        foot,
        at(0.0, 0.0),
        at(0.35, 0.0),
        at(0.7, 0.0),
        at(1.0, 0.0),
    ]);
    for t in [0.15, 0.35, 0.55] {
        for edge in [-0.85, 0.85] {
            m.path(&[at(t, 0.0), at(t + 0.17, edge)]);
        }
    }
}
