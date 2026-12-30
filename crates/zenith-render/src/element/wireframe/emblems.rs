//! The Malayan tiger, the flag of Malaysia and three emblems
//! (docs/specs/elements.md §4.22). The emblems are simplified: their parts
//! and where each stands are the real ones', without the words.

use std::f32::consts::{PI, TAU};

use super::models::Model;
use super::{Drawing, Point, curve};
use crate::theme::Ink;

/// A place in a picture, 400 to one of the shape's own lengths, y down.
type Dot = (i16, i16);

/// Half how thick an emblem's animals and bands are.
const THICK: f32 = 0.035;

fn at((x, y): Dot, z: f32) -> Point {
    [f32::from(x) / 400.0, f32::from(y) / -400.0, z]
}

fn line(m: &mut Model, dots: &[Dot], z: f32) {
    let points: Vec<Point> = dots.iter().map(|&dot| at(dot, z)).collect();
    m.path(&points);
}

fn closed(m: &mut Model, dots: &[Dot], z: f32) {
    let points: Vec<Point> = dots.iter().map(|&dot| at(dot, z)).collect();
    m.closed(&points);
}

/// An outline cut out of a board, its front `z` forward.
fn plate(m: &mut Model, dots: &[Dot], z: f32) {
    closed(m, dots, z);
    closed(m, dots, z - THICK * 2.0);
    for &dot in dots.iter().step_by(3) {
        m.path(&[at(dot, z), at(dot, z - THICK * 2.0)]);
    }
}

/// The corners of a line cut off, so that it bends.
fn bent(points: &[Point], round: bool) -> Vec<Point> {
    let mix =
        |a: Point, b: Point, t: f32| -> Point { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t) };
    let count = points.len();
    let last = if round { count } else { count - 1 };
    let mut out = Vec::with_capacity(count * 2);
    if !round {
        out.push(points[0]);
    }
    for n in 0..last {
        let (a, b) = (points[n], points[(n + 1) % count]);
        out.extend([mix(a, b, 0.25), mix(a, b, 0.75)]);
    }
    if !round {
        out.push(points[count - 1]);
    }
    out
}

/// As [`plate`], of something that has no corners.
fn soft_plate(m: &mut Model, dots: &[Dot], z: f32) {
    let points = |z: f32| -> Vec<Point> {
        let points: Vec<Point> = dots.iter().map(|&dot| at(dot, z)).collect();
        bent(&points, true)
    };
    let (front, back) = (points(z), points(z - THICK * 2.0));
    for (front, back) in front.iter().zip(&back).step_by(6) {
        m.path(&[*front, *back]);
    }
    m.closed(&front);
    m.closed(&back);
}

fn soft_line(m: &mut Model, dots: &[Dot], z: f32) {
    let points: Vec<Point> = dots.iter().map(|&dot| at(dot, z)).collect();
    m.path(&bent(&points, false));
}

/// A star of `points` points, one of them straight up or, `between`, two
/// beside that.
fn star(m: &mut Model, middle: Point, (out, inner): (f32, f32), points: usize, between: bool) {
    let shift = if between { 0.5 } else { 0.0 };
    let dots: Vec<Point> = (0..points * 2)
        .map(|n| {
            let out = if n % 2 == 0 { out } else { inner };
            let (x, y) = ((n as f32 / 2.0 + shift) / points as f32 * TAU).sin_cos();
            [middle[0] + x * out, middle[1] + y * out, middle[2]]
        })
        .collect();
    m.closed(&dots);
}

/// A crescent between two circles, each a middle and a radius, whose horns
/// are where they cross; `turn` says which way they point, 0 being up.
fn crescent(outer: (Dot, f32), inner: (Dot, f32), horn: Dot, turn: f32) -> Vec<[f32; 2]> {
    let arc = |((cx, cy), r): (Dot, f32), back: bool| {
        let (dx, dy) = (f32::from(horn.0 - cx), f32::from(cy - horn.1));
        // From one horn round the far side to the other.
        let half = PI - (dx.atan2(dy) - turn).abs();
        (0..=16).map(move |n| {
            let t = n as f32 / 8.0 - 1.0;
            let t = if back { -t } else { t };
            let (x, y) = (turn + PI + t * half).sin_cos();
            [
                (f32::from(cx) + x * r) / 400.0,
                (y * r - f32::from(cy)) / 400.0,
            ]
        })
    };
    arc(outer, false).chain(arc(inner, true)).collect()
}

/// A sheathed kris standing up, its handle bent, at `x` between two heights.
fn kris(m: &mut Model, x: i16, (top, foot): (i16, i16), z: f32) {
    let tall = foot - top;
    let guard = top + tall / 4;
    let (w, half) = ((tall / 5).max(5), (tall / 16).max(2));
    line(
        m,
        &[(x - w * 2 / 3, top + 3), (x + half, top), (x + half, guard)],
        z,
    );
    line(m, &[(x - w, guard), (x + w, guard)], z);
    line(
        m,
        &[
            (x - half, guard),
            (x - half, foot),
            (x + half, foot),
            (x + half, guard),
        ],
        z,
    );
}

/// A tree: its crown in lobes, its trunk down to `foot`.
fn tree(m: &mut Model, (x, y): Dot, (w, h): (f32, f32), foot: i16, z: f32) {
    m.ink(Ink::Leaf);
    let [cx, cy, _] = at((x, y), z);
    m.0.push(curve(40, |t| {
        let out = 1.0 + 0.09 * (t * TAU * 7.0).cos();
        let (up, side) = (t * TAU).sin_cos();
        [cx + side * out * w / 400.0, cy + up * out * h / 400.0, z]
    }));
    m.ink(Ink::Brown);
    let half = (w / 8.0).max(2.0) as i16;
    let low = y + (h * 0.95) as i16;
    line(
        m,
        &[(x - half, low), (x - half, foot - 4), (x - half * 2, foot)],
        z,
    );
    line(
        m,
        &[(x + half, low), (x + half, foot - 4), (x + half * 2, foot)],
        z,
    );
}

/// The Jalur Gemilang on its pole, waving.
pub(super) fn flag() -> Drawing {
    let mut m = Model::of(Ink::Red);
    // Where a part of the cloth is: across and down, 0 to 1.
    let cloth = |u: f32, v: f32| -> Point {
        let wave = 0.11 * u.powf(0.6) * (u * 8.2 + v * 0.7).sin();
        [u * 2.0 - 1.0, 0.5 - v - 0.03 * (u * 5.0).sin(), wave]
    };
    // Fourteen stripes; the first eight are beside the canton.
    for n in 0..=14 {
        let v = n as f32 / 14.0;
        let from = if (1..8).contains(&n) { 0.5 } else { 0.0 };
        m.0.push(curve(28, |t| cloth(from + t * (1.0 - from), v)));
    }
    for (u, v) in [(0.0, 1.0), (0.5, 8.0 / 14.0), (1.0, 1.0)] {
        m.0.push(curve(12, |t| cloth(u, t * v)));
    }
    m.shade(0, |[x, y, _]| {
        let u = (x + 1.0) / 2.0;
        let v = (0.5 - y - 0.03 * (u * 5.0).sin()) * 14.0;
        if u < 0.501 && v < 8.2 {
            Ink::Blue
        } else if v < 13.7 && (v + 0.3) as u32 % 2 == 0 {
            Ink::Red
        } else {
            Ink::White
        }
    });
    m.ink(Ink::Yellow);
    // The crescent and the star of fourteen points, from a flag 800 wide.
    let on = |x: f32, y: f32| cloth(x / 800.0, y / 400.0);
    let moon = crescent(((164, 114), 86.0), ((183, 114), 76.4), (214, 44), PI / 2.0);
    let moon: Vec<Point> = moon
        .iter()
        .map(|&[x, y]| on(x * 400.0, y * -400.0))
        .collect();
    m.closed(&moon);
    let star: Vec<Point> = (0..28)
        .map(|n| {
            let out = if n % 2 == 0 { 70.0 } else { 37.0 };
            let (x, y) = (n as f32 / 28.0 * TAU).sin_cos();
            on(250.0 + x * out, 114.0 - y * out)
        })
        .collect();
    m.closed(&star);
    m.ink(Ink::Silver);
    // The pole, its ball and the two cords.
    m.rod(([-1.04, -1.25, 0.0], 0.022), ([-1.04, 0.6, 0.0], 0.018), 6);
    m.joint([-1.04, 0.64, 0.0], 0.04);
    for y in [0.5, -0.5] {
        m.path(&[[-1.0, y, 0.0], [-1.04, y, 0.0]]);
    }
    m.fitted()
}

/// The Jata Negara: tigers beside the shield, the crescent and the star of
/// fourteen points over it, the motto's scroll below.
pub(super) fn malaysia_emblem() -> Drawing {
    let mut m = Model::of(Ink::Orange);
    let front = 0.03;
    let shield = 0.1;
    // All to the left of the middle, then once more to the right.
    soft_plate(
        &mut m,
        &[
            (-243, 262),
            (-228, 252),
            (-202, 246),
            (-176, 252),
            (-152, 262),
            (-155, 280),
            (-184, 290),
            (-188, 302),
            (-168, 312),
            (-176, 326),
            (-200, 330),
            (-162, 338),
            (-124, 348),
            (-96, 370),
            (-102, 380),
            (-158, 378),
            (-184, 378),
            (-160, 402),
            (-160, 422),
            (-212, 404),
            (-229, 442),
            (-226, 468),
            (-216, 500),
            (-224, 545),
            (-189, 550),
            (-158, 526),
            (-156, 546),
            (-190, 576),
            (-236, 578),
            (-264, 556),
            (-274, 515),
            (-312, 565),
            (-306, 600),
            (-289, 620),
            (-260, 640),
            (-264, 656),
            (-320, 656),
            (-338, 640),
            (-344, 610),
            (-362, 580),
            (-358, 545),
            (-346, 500),
            (-329, 460),
            (-304, 420),
            (-296, 360),
            (-294, 330),
            (-268, 295),
            (-240, 276),
        ],
        front,
    );
    // The tail.
    soft_line(
        &mut m,
        &[
            (-344, 505),
            (-378, 500),
            (-394, 470),
            (-384, 440),
            (-362, 410),
            (-354, 380),
            (-364, 355),
            (-376, 338),
            (-366, 328),
            (-349, 342),
            (-336, 370),
            (-338, 400),
            (-354, 435),
            (-369, 465),
            (-362, 485),
            (-338, 488),
        ],
        0.0,
    );
    m.ink(Ink::Dark);
    // Stripes, the eye and the teeth.
    for stripe in [
        &[(-268, 298), (-250, 312), (-232, 302)][..],
        &[(-292, 340), (-264, 352), (-236, 344)],
        &[(-296, 372), (-266, 384), (-234, 374)],
        &[(-302, 408), (-272, 420), (-240, 410)],
        &[(-316, 440), (-286, 452), (-252, 442)],
        &[(-332, 470), (-304, 482), (-270, 474)],
        &[(-344, 502), (-320, 514), (-290, 508)],
        &[(-354, 536), (-332, 548), (-310, 542)],
        &[(-358, 572), (-336, 582), (-314, 576)],
        &[(-344, 610), (-326, 614), (-306, 604)],
        &[(-172, 340), (-178, 360), (-172, 376)],
        &[(-142, 346), (-148, 362), (-140, 378)],
        &[(-226, 490), (-240, 500), (-250, 494)],
        &[(-222, 520), (-240, 530), (-256, 522)],
        &[(-392, 455), (-378, 452), (-370, 460)],
        &[(-376, 428), (-364, 432), (-354, 432)],
        &[(-358, 396), (-346, 402), (-338, 398)],
        &[(-360, 366), (-348, 364), (-338, 364)],
        &[(-196, 264), (-184, 270), (-174, 266)],
        &[(-222, 262), (-214, 274), (-222, 288)],
    ] {
        line(&mut m, stripe, front);
    }
    m.ink(Ink::Yellow);
    // The outer bands of the scroll.
    soft_plate(
        &mut m,
        &[
            (-399, 632),
            (-324, 664),
            (-234, 648),
            (-159, 632),
            (-128, 658),
            (-124, 704),
            (-162, 690),
            (-244, 695),
            (-319, 711),
            (-364, 682),
        ],
        front,
    );
    m.mirror(0);
    // The middle band.
    soft_plate(
        &mut m,
        &[
            (-190, 684),
            (-124, 716),
            (0, 732),
            (124, 716),
            (190, 684),
            (184, 728),
            (174, 770),
            (134, 786),
            (0, 802),
            (-134, 786),
            (-174, 770),
            (-184, 728),
        ],
        front + 0.02,
    );
    // Its chief is red; the fields under it are of the states.
    let edge = m.0.len();
    // The shield and its fields.
    plate(
        &mut m,
        &[
            (-158, 380),
            (0, 380),
            (158, 380),
            (158, 530),
            (152, 575),
            (134, 612),
            (105, 645),
            (69, 670),
            (36, 683),
            (0, 692),
            (-36, 683),
            (-69, 670),
            (-105, 645),
            (-134, 612),
            (-152, 575),
            (-158, 530),
        ],
        shield,
    );
    m.shade(
        edge,
        |[_, y, _]| if y > -1.15 { Ink::Red } else { Ink::White },
    );
    for (ink, field) in [
        (Ink::Red, [(-158, 461), (158, 461)]),
        (Ink::Red, [(-105, 461), (-105, 645)]),
        (Ink::Yellow, [(105, 461), (105, 645)]),
        (Ink::White, [(-105, 570), (105, 570)]),
        (Ink::Dark, [(-53, 461), (-53, 570)]),
        (Ink::White, [(0, 461), (0, 570)]),
        (Ink::Yellow, [(53, 461), (53, 570)]),
        (Ink::White, [(-36, 570), (-36, 683)]),
        (Ink::White, [(36, 570), (36, 683)]),
        (Ink::Leaf, [(-158, 528), (-105, 528)]),
        (Ink::Leaf, [(105, 528), (158, 528)]),
    ] {
        m.ink(ink);
        line(&mut m, &field, shield);
    }
    m.ink(Ink::Yellow);
    for x in [-101, -50, 0, 50, 101] {
        kris(&mut m, x, (386, 456), shield);
    }
    m.ink(Ink::Leaf);
    // Penang's palm and bridge over the sea, Malacca's tree.
    line(&mut m, &[(-131, 516), (-132, 486)], shield);
    for (x, y) in [(-148, 492), (-143, 478), (-121, 478), (-116, 492)] {
        line(&mut m, &[(-132, 486), ((x - 132) / 2, 477), (x, y)], shield);
    }
    m.ink(Ink::Yellow);
    line(
        &mut m,
        &[
            (-157, 552),
            (-144, 538),
            (-131, 552),
            (-118, 538),
            (-105, 552),
        ],
        shield,
    );
    m.ink(Ink::Sea);
    for (y, from) in [(566, -153), (588, -146), (610, -135)] {
        let wave: Vec<Dot> = (0..=6)
            .map(|n| (from + (-105 - from) * n / 6, y + [0, 5][n as usize % 2]))
            .collect();
        line(&mut m, &wave, shield);
    }
    tree(&mut m, (131, 492), (20.0, 18.0), 526, shield);
    m.ink(Ink::Sky);
    // Sabah's arms, the hibiscus and Sarawak's bird.
    closed(
        &mut m,
        &[(-86, 598), (-56, 598), (-56, 622), (-71, 638), (-86, 622)],
        shield,
    );
    line(&mut m, &[(-71, 598), (-71, 580)], shield);
    m.ink(Ink::Red);
    let [x, y, _] = at((0, 626), shield);
    m.0.push(curve(40, |t| {
        let out = 0.075 * (0.5 + 0.5 * (t * TAU * 2.5).sin().abs());
        let (up, side) = (t * TAU).sin_cos();
        [x + side * out, y + up * out, shield]
    }));
    m.ink(Ink::Yellow);
    line(&mut m, &[(0, 626), (12, 602), (18, 586)], shield);
    m.ink(Ink::Dark);
    line(
        &mut m,
        &[
            (69, 596),
            (52, 588),
            (46, 604),
            (56, 616),
            (66, 614),
            (69, 634),
            (72, 614),
            (82, 616),
            (92, 604),
            (86, 588),
            (69, 596),
        ],
        shield,
    );
    m.ink(Ink::Yellow);
    let moon = crescent(((0, 279), 89.0), ((0, 265), 79.4), (74, 236), 0.0);
    moon_plate(&mut m, &moon, front);
    let [x, y, _] = at((0, 252), front);
    for z in [front, front - THICK * 2.0] {
        star(&mut m, [x, y, z], (67.0 / 400.0, 36.0 / 400.0), 14, true);
    }
    m.fitted()
}

/// A crescent cut out of a board.
fn moon_plate(m: &mut Model, moon: &[[f32; 2]], z: f32) {
    let side = |z: f32| -> Vec<Point> { moon.iter().map(|&[x, y]| [x, y, z]).collect() };
    let (front, back) = (side(z), side(z - THICK * 2.0));
    for (front, back) in front.iter().zip(&back).step_by(4) {
        m.path(&[*front, *back]);
    }
    m.closed(&front);
    m.closed(&back);
}

/// Malacca's: mousedeer beside the shield with its five krises and the
/// Malacca tree, the crescent and star over it.
pub(super) fn malacca_emblem() -> Drawing {
    let mut m = Model::of(Ink::Skin);
    let front = 0.03;
    let shield = 0.09;
    soft_plate(
        &mut m,
        &[
            (-195, 300),
            (-177, 288),
            (-159, 280),
            (-131, 279),
            (-131, 290),
            (-149, 304),
            (-155, 314),
            (-146, 338),
            (-112, 338),
            (-93, 345),
            (-94, 354),
            (-127, 352),
            (-92, 376),
            (-82, 388),
            (-90, 393),
            (-102, 380),
            (-129, 368),
            (-146, 366),
            (-142, 400),
            (-149, 440),
            (-158, 456),
            (-148, 471),
            (-136, 490),
            (-133, 518),
            (-143, 518),
            (-150, 496),
            (-172, 472),
            (-187, 470),
            (-204, 492),
            (-201, 540),
            (-213, 546),
            (-216, 500),
            (-217, 480),
            (-211, 456),
            (-227, 461),
            (-229, 432),
            (-217, 395),
            (-192, 350),
            (-175, 320),
            (-178, 306),
        ],
        front,
    );
    m.ink(Ink::Brown);
    // The eye, the shoulder and the haunch.
    line(&mut m, &[(-158, 289), (-152, 287), (-147, 290)], front);
    line(&mut m, &[(-178, 345), (-164, 362), (-146, 366)], front);
    line(
        &mut m,
        &[(-212, 456), (-196, 436), (-172, 440), (-158, 456)],
        front,
    );
    m.ink(Ink::Blue);
    // The outer band of the scroll.
    soft_plate(
        &mut m,
        &[
            (-252, 540),
            (-217, 512),
            (-167, 502),
            (-150, 514),
            (-104, 508),
            (-87, 526),
            (-142, 566),
            (-187, 582),
            (-232, 581),
            (-252, 564),
        ],
        front,
    );
    m.mirror(0);
    soft_plate(
        &mut m,
        &[
            (-105, 535),
            (-72, 572),
            (0, 588),
            (72, 572),
            (105, 535),
            (105, 562),
            (99, 592),
            (62, 610),
            (0, 622),
            (-62, 610),
            (-99, 592),
            (-105, 562),
        ],
        front + 0.02,
    );
    let half = [
        (-37, 334),
        (-65, 344),
        (-95, 345),
        (-91, 375),
        (-97, 405),
        (-103, 420),
        (-94, 440),
        (-100, 475),
        (-92, 505),
        (-72, 525),
        (-42, 540),
        (-15, 556),
    ];
    let mut outline = vec![(0, 327)];
    outline.extend(half);
    outline.push((0, 573));
    outline.extend(half.iter().rev().map(|&(x, y)| (-x, y)));
    let edge = m.0.len();
    plate(&mut m, &outline, shield);
    m.shade(edge, |[x, y, _]| match (x, y) {
        (_, y) if y > -1.02 => Ink::Blue,
        (x, _) if x < 0.0 => Ink::Yellow,
        _ => Ink::Red,
    });
    for (ink, field) in [
        (Ink::Blue, [(-97, 407), (97, 407)]),
        (Ink::Yellow, [(-52, 407), (-52, 535)]),
        (Ink::Red, [(53, 407), (53, 535)]),
        (Ink::Leaf, [(-52, 516), (53, 516)]),
    ] {
        m.ink(ink);
        line(&mut m, &field, shield);
    }
    m.ink(Ink::Yellow);
    for x in [-65, -33, 0, 32, 65] {
        kris(&mut m, x, (353, 397), shield);
    }
    tree(&mut m, (1, 456), (43.0, 39.0), 530, shield);
    m.ink(Ink::Yellow);
    let moon = crescent(((0, 259), 64.0), ((0, 240), 56.0), (53, 222), 0.0);
    moon_plate(&mut m, &moon, front);
    let [x, y, _] = at((0, 231), front);
    for z in [front, front - THICK * 2.0] {
        star(&mut m, [x, y, z], (48.0 / 400.0, 18.5 / 400.0), 5, false);
    }
    m.fitted()
}

/// Selangor's: the royal spear with the crescent and star, a long and a
/// short kris leaning beside it, the writing drawn as its curves, the belt
/// and the banner.
pub(super) fn selangor_emblem() -> Drawing {
    let mut m = Model::of(Ink::Red);
    let front = 0.03;
    // The spear, a body of its own.
    m.0.extend([0.0_f32, 0.25, 0.5, 0.75].map(|turn| {
        let (side, near) = (turn * TAU).sin_cos();
        [
            (0, 183),
            (8, 205),
            (9, 225),
            (13, 240),
            (12, 300),
            (18, 322),
            (10, 323),
            (12, 331),
            (4, 341),
            (4, 578),
        ]
        .map(|(out, y): Dot| {
            let out = f32::from(out) / 400.0;
            [out * side, f32::from(y) / -400.0, out * near * 0.6]
        })
        .to_vec()
    }));
    // The long kris to the left, the short one to the right.
    for (ink, part) in [
        (
            Ink::Yellow,
            &[(-88, 381), (-71, 383), (-69, 412), (-83, 412)][..],
        ),
        (
            Ink::Red,
            &[(-103, 412), (-56, 410), (-61, 432), (-81, 438), (-99, 426)],
        ),
        (Ink::Red, &[(-75, 436), (-63, 434), (-21, 535), (-31, 542)]),
        (
            Ink::Yellow,
            &[
                (71, 386),
                (88, 379),
                (99, 394),
                (92, 420),
                (79, 412),
                (85, 398),
            ],
        ),
        (
            Ink::Red,
            &[(62, 412), (112, 432), (101, 450), (79, 452), (59, 436)],
        ),
        (Ink::Red, &[(69, 446), (83, 452), (45, 530), (29, 536)]),
    ] {
        m.ink(ink);
        plate(&mut m, part, 0.0);
    }
    m.ink(Ink::Yellow);
    // The writing over the belt.
    for part in [
        &[(-53, 390), (-39, 388), (-8, 558), (-21, 564)][..],
        &[(37, 387), (53, 390), (24, 545), (11, 545)],
        &[
            (-33, 464),
            (-34, 486),
            (-66, 520),
            (-78, 545),
            (-66, 560),
            (-30, 568),
            (0, 572),
            (40, 568),
            (76, 560),
            (88, 545),
            (76, 520),
            (44, 486),
            (44, 460),
            (62, 488),
            (92, 516),
            (104, 550),
            (88, 575),
            (40, 580),
            (0, 586),
            (-32, 580),
            (-72, 574),
            (-92, 552),
            (-86, 524),
            (-60, 494),
        ],
    ] {
        let points: Vec<Point> = part.iter().map(|&dot| at(dot, front + 0.03)).collect();
        m.closed(&bent(&points, true));
    }
    for (x, r) in [(-23, 36.0), (-23, 27.0), (28, 35.0), (28, 26.0)] {
        let [x, y, z] = at((x, 541), front + 0.03);
        m.hoop([x, y, z], [r / 400.0, 0.0, 0.0], [0.0, r / 400.0, 0.0], 20);
    }
    soft_line(
        &mut m,
        &[(23, 428), (4, 450), (-18, 462), (0, 470), (23, 462)],
        front,
    );
    m.ink(Ink::Red);
    // The motto, a bow of tall strokes and loops.
    soft_line(
        &mut m,
        &[
            (-96, 566),
            (-122, 590),
            (-112, 628),
            (-76, 640),
            (-82, 600),
            (-58, 636),
            (-44, 588),
            (-34, 646),
            (-16, 584),
            (-14, 654),
            (2, 586),
            (4, 656),
            (16, 586),
            (28, 652),
            (52, 604),
            (40, 640),
            (70, 640),
            (78, 598),
            (96, 634),
            (132, 604),
            (98, 568),
        ],
        front + 0.03,
    );
    m.ink(Ink::Yellow);
    soft_plate(
        &mut m,
        &[
            (-145, 620),
            (-91, 648),
            (0, 662),
            (91, 648),
            (145, 620),
            (155, 645),
            (89, 682),
            (0, 695),
            (-89, 682),
            (-154, 645),
        ],
        front + 0.04,
    );
    m.ink(Ink::Red);
    line(
        &mut m,
        &[(-147, 652), (-108, 692), (0, 711), (108, 692), (149, 652)],
        front,
    );
    m.ink(Ink::Yellow);
    soft_plate(
        &mut m,
        &[
            (-136, 695),
            (-71, 720),
            (0, 728),
            (71, 720),
            (136, 695),
            (146, 750),
            (71, 776),
            (0, 784),
            (-71, 776),
            (-146, 750),
        ],
        front + 0.05,
    );
    let from = m.0.len();
    line(
        &mut m,
        &[
            (-138, 722),
            (-196, 734),
            (-172, 752),
            (-180, 780),
            (-122, 772),
            (-140, 752),
        ],
        front,
    );
    m.mirror(from);
    let moon = crescent(((0, 390), 30.0), ((0, 381), 24.5), (21, 369), 0.0);
    moon_plate(&mut m, &moon, front + 0.02);
    let [x, y, _] = at((0, 364), front);
    star(&mut m, [x, y, front + 0.02], (0.05, 0.02), 5, false);
    m.fitted()
}

/// A Malayan tiger walking, whole, with its stripes.
pub(super) fn tiger() -> Drawing {
    /// The body: where along it, its middle's height, half its width and
    /// height.
    const BODY: [(f32, f32, f32, f32); 8] = [
        (0.56, 0.13, 0.115, 0.135),
        (0.42, 0.07, 0.14, 0.18),
        (0.24, 0.04, 0.15, 0.18),
        (0.02, 0.03, 0.14, 0.155),
        (-0.2, 0.045, 0.135, 0.15),
        (-0.4, 0.05, 0.14, 0.17),
        (-0.54, 0.06, 0.1, 0.13),
        (-0.62, 0.08, 0.04, 0.05),
    ];
    let mut m = Model::of(Ink::Orange);
    m.hull(&BODY, 8);
    // White under it, and round its mouth.
    m.shade(
        0,
        |[_, y, _]| if y < -0.1 { Ink::White } else { Ink::Orange },
    );
    let head = m.0.len();
    // The head, held a little low.
    m.hull(
        &[
            (0.56, 0.13, 0.115, 0.135),
            (0.64, 0.19, 0.13, 0.14),
            (0.73, 0.215, 0.14, 0.14),
            (0.81, 0.2, 0.115, 0.12),
            (0.85, 0.17, 0.08, 0.08),
            (0.905, 0.16, 0.07, 0.065),
        ],
        8,
    );
    m.shade(
        head,
        |[_, _, z]| if z > 0.84 { Ink::White } else { Ink::Orange },
    );
    // The tail, down and up again.
    let tail = [
        [0.0, 0.09, -0.62],
        [0.0, 0.0, -0.74],
        [0.0, -0.14, -0.83],
        [0.0, -0.23, -0.95],
        [0.0, -0.2, -1.07],
        [0.0, -0.09, -1.12],
        [0.0, 0.0, -1.09],
    ];
    for pair in tail.windows(2) {
        m.ink(if pair[0][2] < -0.94 {
            Ink::Dark
        } else {
            Ink::Orange
        });
        m.rod((pair[0], 0.028), (pair[1], 0.026), 5);
    }
    // How wide and high the body is at a place along it.
    let round = |z: f32, turn: f32| -> Point {
        let n = BODY.iter().rposition(|part| part.0 >= z).unwrap_or(0);
        let (a, b) = (BODY[n], BODY[(n + 1).min(BODY.len() - 1)]);
        let t = ((a.0 - z) / (a.0 - b.0).max(1e-6)).clamp(0.0, 1.0);
        let mix = |a: f32, b: f32| a + (b - a) * t;
        let (side, up) = turn.sin_cos();
        [
            mix(a.2, b.2) * 1.02 * side,
            mix(a.1, b.1) + mix(a.3, b.3) * 1.02 * up,
            z,
        ]
    };
    let from = m.0.len();
    // The stripes: from the back down each side, to a point and up again.
    for n in 0..13 {
        let z = 0.46 - n as f32 * 0.08;
        m.ink(Ink::Dark);
        let low = [1.9, 2.3, 1.7][n % 3];
        m.0.push(curve(6, |t| round(z + 0.035 * (t * PI).sin(), t * low)));
        // Its other edge is the coat beside it.
        m.ink(Ink::Orange);
        m.0.push(curve(6, |t| {
            round(z - 0.028 * (1.0 - t) + 0.02 * (t * PI).sin(), t * low)
        }));
    }
    m.ink(Ink::Orange);
    // The near side of the face.
    m.hoop(
        [0.09, 0.335, 0.68],
        [0.035, 0.0, 0.0],
        [0.0, 0.045, 0.0],
        10,
    );
    m.ink(Ink::Yellow);
    m.hoop(
        [0.062, 0.235, 0.835],
        [0.016, 0.0, -0.008],
        [0.0, 0.012, 0.0],
        8,
    );
    m.ink(Ink::Rose);
    m.path(&[
        [0.0, 0.205, 0.91],
        [0.028, 0.205, 0.905],
        [0.0, 0.175, 0.915],
        [0.0, 0.15, 0.91],
        [0.045, 0.13, 0.9],
    ]);
    m.ink(Ink::White);
    for (y, out) in [(0.175, 0.17), (0.16, 0.165), (0.145, 0.15)] {
        m.path(&[[0.05, 0.16, 0.905], [out, y, 0.85]]);
    }
    m.ink(Ink::Dark);
    for (z, low) in [(0.76, 0.14), (0.72, 0.1), (0.68, 0.12)] {
        m.path(&[
            [0.03, 0.352, z],
            [0.1, 0.3, z - 0.01],
            [0.138, low + 0.07, z],
        ]);
    }
    m.mirror(from);
    // The legs as it walks: shoulder, elbow, wrist, paw.
    let mut leg = |x: f32, joints: [(f32, f32, f32); 4]| {
        m.ink(Ink::Orange);
        for pair in joints.windows(2) {
            let end = |(y, z, out): (f32, f32, f32)| ([x, y, z], out);
            m.rod(end(pair[0]), end(pair[1]), 6);
        }
        let (y, z, _) = joints[3];
        m.boxed([x, y - 0.015, z + 0.035], [0.042, 0.022, 0.06]);
        m.ink(Ink::Dark);
        for (n, (y, z, out)) in joints.into_iter().enumerate().skip(1) {
            // Bands round the leg.
            let up = if n == 1 { 0.05 } else { 0.07 };
            m.hoop(
                [x, y + up, z],
                [out * 1.15, 0.0, 0.0],
                [0.0, 0.015, out * 1.15],
                8,
            );
        }
    };
    leg(
        0.09,
        [
            (0.0, 0.42, 0.075),
            (-0.18, 0.44, 0.058),
            (-0.33, 0.55, 0.042),
            (-0.42, 0.57, 0.038),
        ],
    );
    leg(
        -0.09,
        [
            (0.0, 0.4, 0.075),
            (-0.18, 0.34, 0.058),
            (-0.33, 0.27, 0.042),
            (-0.42, 0.24, 0.038),
        ],
    );
    leg(
        0.09,
        [
            (0.02, -0.42, 0.09),
            (-0.16, -0.4, 0.065),
            (-0.29, -0.55, 0.042),
            (-0.42, -0.53, 0.036),
        ],
    );
    leg(
        -0.09,
        [
            (0.02, -0.42, 0.09),
            (-0.16, -0.32, 0.065),
            (-0.29, -0.4, 0.042),
            (-0.42, -0.31, 0.036),
        ],
    );
    m.fitted()
}
