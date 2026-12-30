//! Stairs from their foot, direction and a few numbers: every step, the
//! outline round them and the line people walk.

use kurbo::Vec2;

use super::Point;
use crate::model::{ObjectKind, StairStyle, TurnSide, normalize_degrees};

/// What new stairs start with (mm).
pub const STAIR_WIDTH: f64 = 900.0;
pub const STAIR_GOING: f64 = 250.0;
pub const STAIR_WIDTH_MIN: f64 = 600.0;
pub const STAIR_WIDTH_MAX: f64 = 2000.0;
pub const GOING_MIN: f64 = 150.0;
pub const GOING_MAX: f64 = 400.0;
pub const STEPS_MAX: u32 = 40;
/// Left alone, there are as many steps as keeps each this high or less.
const RISE_MAX: f64 = 190.0;
/// Between the two flights of a U.
const GAP: f64 = 100.0;
/// Above, below and over these a step is called steep.
const STEEP_RISE: f64 = 220.0;
const STEEP_GOING: f64 = 220.0;
const STEEP_DEGREES: f64 = 42.0;

/// One step to stand on, or a landing.
#[derive(Clone, Debug, PartialEq)]
pub struct Tread {
    /// Its four corners, from its front edge.
    pub outline: Vec<Point>,
    /// How far it is above the floor the stairs stand on (mm).
    pub top: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StairPlan {
    /// Steps up, the last one onto the floor above.
    pub steps: u32,
    /// How high one step is (mm).
    pub rise: f64,
    /// What there is to stand on between the floors, lowest first.
    pub treads: Vec<Tread>,
    /// Round all of it, with the gap between the flights of a U.
    pub outline: Vec<Point>,
    /// Up the middle, from the foot.
    pub walk: Vec<Point>,
}

impl StairPlan {
    /// True when they are steeper than stairs in a home usually are.
    pub fn steep(&self, going: f64) -> bool {
        const HAIR: f64 = 1e-6;
        self.rise > STEEP_RISE + HAIR
            || going < STEEP_GOING - HAIR
            || self.rise.atan2(going).to_degrees() > STEEP_DEGREES + HAIR
    }
}

/// Stairs with a landing need a step on both sides of it.
pub fn fewest_steps(style: StairStyle) -> u32 {
    match style {
        StairStyle::Straight => 3,
        StairStyle::L | StairStyle::U => 4,
    }
}

/// The stairs `kind` describes, going up `climb` mm; None for anything else.
pub fn stair_plan(kind: &ObjectKind, climb: f64) -> Option<StairPlan> {
    let mut kind = kind.clone();
    mend_stairs(&mut kind);
    let ObjectKind::Stairs {
        foot,
        rotation,
        style,
        turn,
        width: w,
        going: g,
        steps,
        turn_after,
    } = kind
    else {
        return None;
    };
    // a float past u32 stops at its end, and is held to STEPS_MAX with the rest
    let steps = steps
        .unwrap_or((climb / RISE_MAX - 1e-9).ceil() as u32)
        .clamp(fewest_steps(style), STEPS_MAX);
    let rise = climb / f64::from(steps);

    // `side` is across the stairs towards their turn, `up` along the first flight
    let (sn, cs) = rotation.to_radians().sin_cos();
    let across = if turn == TurnSide::Left { -1.0 } else { 1.0 };
    let at =
        |side: f64, up: f64| foot + Vec2::new(cs, sn) * (side * across) + Vec2::new(sn, -cs) * up;
    let ring = |corners: &[(f64, f64)]| corners.iter().map(|&(s, u)| at(s, u)).collect::<Vec<_>>();
    let half = w / 2.0;
    let flight = |i: u32| {
        let u = f64::from(i) * g;
        ring(&[(-half, u), (half, u), (half, u + g), (-half, u + g)])
    };

    let flat = steps - 2; // steps beside the landing
    let before = match style {
        StairStyle::Straight => steps - 1,
        StairStyle::L => turn_after.unwrap_or(flat.div_ceil(2)).clamp(1, flat - 1),
        StairStyle::U => flat.div_ceil(2),
    };
    let after = if style == StairStyle::Straight {
        0
    } else {
        flat - before
    };
    let (near, far) = (f64::from(before) * g, f64::from(before) * g + w);
    let mid = near + half;

    let mut treads: Vec<Vec<Point>> = (0..before).map(flight).collect();
    let (outline, walk) = match style {
        StairStyle::Straight => (
            ring(&[(-half, 0.0), (half, 0.0), (half, near), (-half, near)]),
            ring(&[(0.0, 0.0), (0.0, near)]),
        ),
        StairStyle::L => {
            treads.push(ring(&[
                (-half, near),
                (half, near),
                (half, far),
                (-half, far),
            ]));
            treads.extend((0..after).map(|i| {
                let s = half + f64::from(i) * g;
                ring(&[(s, far), (s, near), (s + g, near), (s + g, far)])
            }));
            let end = half + f64::from(after) * g;
            (
                ring(&[
                    (-half, 0.0),
                    (half, 0.0),
                    (half, near),
                    (end, near),
                    (end, far),
                    (-half, far),
                ]),
                ring(&[(0.0, 0.0), (0.0, mid), (end, mid)]),
            )
        }
        StairStyle::U => {
            let (inner, outer) = (half + GAP, half + GAP + w);
            treads.push(ring(&[
                (-half, near),
                (outer, near),
                (outer, far),
                (-half, far),
            ]));
            treads.extend((0..after).map(|i| {
                let u = near - f64::from(i) * g;
                ring(&[(outer, u), (inner, u), (inner, u - g), (outer, u - g)])
            }));
            let end = f64::from(before - after) * g;
            let outline = if after == before {
                ring(&[(-half, 0.0), (outer, 0.0), (outer, far), (-half, far)])
            } else {
                ring(&[
                    (-half, 0.0),
                    (half, 0.0),
                    (half, end),
                    (outer, end),
                    (outer, far),
                    (-half, far),
                ])
            };
            let back = w + GAP;
            (
                outline,
                ring(&[(0.0, 0.0), (0.0, mid), (back, mid), (back, end)]),
            )
        }
    };
    let treads = (1..)
        .zip(treads)
        .map(|(n, outline)| Tread {
            outline,
            top: f64::from(n) * rise,
        })
        .collect();
    Some(StairPlan {
        steps,
        rise,
        treads,
        outline,
        walk,
    })
}

/// Bring the numbers of stairs from outside (a file, a person) into range. True if any
/// changed.
pub fn mend_stairs(kind: &mut ObjectKind) -> bool {
    let before = kind.clone();
    if let ObjectKind::Stairs {
        rotation,
        style,
        width,
        going,
        steps,
        turn_after,
        ..
    } = kind
    {
        *rotation = normalize_degrees(*rotation);
        *width = width.clamp(STAIR_WIDTH_MIN, STAIR_WIDTH_MAX);
        *going = going.clamp(GOING_MIN, GOING_MAX);
        *steps = steps.map(|n| n.clamp(fewest_steps(*style), STEPS_MAX));
        *turn_after = turn_after.map(|n| n.clamp(1, STEPS_MAX - 3));
        // (numbers that aren't finite can't be saved, nor put in a design)
        return *kind != before && kind.is_finite();
    }
    false
}
