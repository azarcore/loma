//! The shapes of plants, in three levels of detail. Each is 1 wide and as
//! tall as its proportion, standing at height 0. It has as many leaves as its
//! level allows; the fewer they are the larger, so all levels look alike.

use std::f32::consts::TAU;

use super::leaves::{Chance, Growing, PlantShape, UP, V};
use super::look::{Bloom, Foliage, PlantLook, Proportion};
use crate::Rgba;

/// The colour of trunks and branches.
pub const BARK: Rgba = [0.40, 0.33, 0.26, 1.0];

/// One piece of a plant, drawn in one colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// The leaves; true if flowers stand above them.
    Leaves(Foliage, bool),
    Wood(Foliage),
    Bloom(Bloom, Foliage),
}

/// How many leaves a shape has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    Low,
    Half,
    Full,
}

impl Level {
    pub const ALL: [Level; 3] = [Level::Low, Level::Half, Level::Full];

    fn pick<T>(self, [low, half, full]: [T; 3]) -> T {
        match self {
            Level::Low => low,
            Level::Half => half,
            Level::Full => full,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ShapeKey {
    pub part: Part,
    pub tall: Proportion,
    pub variant: u8,
    pub level: Level,
}

/// The most triangles a plant without its flowers takes.
pub(crate) fn most_triangles(foliage: Foliage, level: Level) -> u32 {
    level.pick(match foliage {
        Foliage::Tree => [500, 5_000, 16_000],
        Foliage::Conifer => [400, 3_000, 9_000],
        Foliage::Shrub | Foliage::Climber => [400, 2_000, 6_000],
        Foliage::Blades | Foliage::Tuft | Foliage::Broad => [200, 900, 2_500],
    })
}

/// The most triangles a plant's flowers or fruit take.
pub(crate) fn most_bloom_triangles(level: Level) -> u32 {
    level.pick([250, 1_100, 3_500])
}

/// Whether these flowers stand on stalks above these leaves.
fn on_stalks(foliage: Foliage, bloom: Bloom) -> bool {
    match foliage {
        Foliage::Blades | Foliage::Tuft | Foliage::Broad => bloom != Bloom::Fruit,
        Foliage::Shrub => bloom == Bloom::Spikes,
        Foliage::Tree | Foliage::Conifer | Foliage::Climber => false,
    }
}

/// What a plant is put together from.
pub fn parts(look: &PlantLook) -> impl Iterator<Item = Part> + use<> {
    let f = look.foliage;
    let bloom = look.bloom.map(|(b, _)| b);
    let wood = matches!(f, Foliage::Tree | Foliage::Conifer | Foliage::Climber);
    let leaves = Part::Leaves(f, bloom.is_some_and(|b| on_stalks(f, b)));
    [
        Some(leaves),
        wood.then_some(Part::Wood(f)),
        bloom.map(|b| Part::Bloom(b, f)),
    ]
    .into_iter()
    .flatten()
}

pub fn plant_shape(key: ShapeKey) -> PlantShape {
    grown(key).shape
}

fn grown(key: ShapeKey) -> Growing {
    let ShapeKey {
        part,
        tall,
        variant,
        level,
    } = key;
    let tall = tall.tall();
    let seed = u32::from(variant) + 1;
    let mut g = Growing::default();
    match part {
        Part::Leaves(foliage, topped) => {
            let high = if topped { 0.7 * tall } else { tall };
            let mut r = Chance::new(seed + 10);
            match foliage {
                Foliage::Tree | Foliage::Shrub | Foliage::Climber => {
                    let count = level.pick(leaf_count(foliage));
                    let crown = Crown::new(foliage, high, seed, count);
                    crown.leaves(&mut g, &mut r, level, count, foliage != Foliage::Tree);
                }
                Foliage::Conifer => needles(&mut g, &mut r, high, level),
                Foliage::Blades => blades(&mut g, &mut r, high, level),
                Foliage::Tuft => cushion(&mut g, &mut r, high, level),
                Foliage::Broad => broad(&mut g, &mut r, high, level),
            }
            fill(&mut g, high);
            if topped {
                for (foot, tip) in stalks(tall, seed, level.pick(STALKS)) {
                    stalk(&mut g, foot, tip);
                }
            }
        }
        Part::Wood(foliage) => wood(&mut g, foliage, tall, seed, level),
        Part::Bloom(bloom, foliage) => {
            blooms(&mut g, bloom, foliage, tall, seed, level);
            keep_within(&mut g, tall, on_stalks(foliage, bloom));
        }
    }
    g
}

/// How far the shape reaches sideways (x and z) and up.
fn extent(g: &Growing) -> V {
    let mut most = V(1e-3, 1e-3, 1e-3);
    for p in &g.shape.positions {
        most = V(
            most.0.max(p[0].abs()),
            most.1.max(p[1]),
            most.2.max(p[2].abs()),
        );
    }
    most
}

/// Touch every side of a box 1 wide and `high` tall.
fn fill(g: &mut Growing, high: f32) {
    let now = extent(g);
    g.stretch(V(0.5 / now.0, high / now.1, 0.5 / now.2));
}

/// Shrink what sticks out of the box; flowers on stalks reach its top.
fn keep_within(g: &mut Growing, high: f32, to_top: bool) {
    let now = extent(g);
    let up = high / now.1;
    g.stretch(V(
        (0.5 / now.0).min(1.0),
        if to_top { up } else { up.min(1.0) },
        (0.5 / now.2).min(1.0),
    ));
}

/// Leaves by level: low, half, full.
fn leaf_count(foliage: Foliage) -> [usize; 3] {
    match foliage {
        Foliage::Tree => [145, 2_200, 7_200],
        Foliage::Conifer => [165, 1_400, 4_200],
        _ => [92, 795, 2_600],
    }
}

/// How much longer leaves are when there are fewer. Not as much as would
/// cover all, or they'd be larger than the plant's own shape.
fn longer([_, _, full]: [usize; 3], count: usize) -> f32 {
    (full as f32 / count as f32).powf(0.36)
}

/// A taller plant has more surface to cover with as many leaves.
fn more_surface(tall: f32) -> f32 {
    ((1.0 + 2.0 * tall) / 3.0).sqrt()
}

/// The `i`th of many numbers 0..1 spread evenly.
fn spread(i: usize, start: f32) -> f32 {
    (start + i as f32 * 0.754_877_7).fract()
}

/// The `i`th of many angles that together with `spread` fill a circle: from
/// the same steps they'd lie along one curve.
fn spread_angle(i: usize) -> f32 {
    (i as f32 * 0.569_840_3).fract() * TAU
}

/// A round crown: lumps that the leaves cover.
struct Crown {
    lumps: Vec<(V, V)>,
    middle: V,
    tall: f32,
    /// Size of a tuft of leaves.
    tuft: f32,
}

impl Crown {
    fn new(foliage: Foliage, tall: f32, seed: u32, count: usize) -> Crown {
        let mut r = Chance::new(seed);
        let turn = r.between(0.0, TAU);
        let mut lumps;
        let (middle, tuft) = match foliage {
            Foliage::Tree => {
                lumps = vec![(V(0.0, 0.70, 0.0), V(0.27, 0.25, 0.27))];
                for i in 0..7 {
                    let a = turn + i as f32 / 7.0 * TAU + r.between(-0.25, 0.25);
                    let (out, s) = (r.between(0.20, 0.27), r.between(0.16, 0.22));
                    let at = V::around(a) * out + UP * r.between(0.44, 0.68);
                    lumps.push((at, V(s, s * 0.85, s)));
                }
                (0.60, 0.075)
            }
            Foliage::Climber => {
                lumps = vec![];
                for i in 0..7 {
                    let up = i as f32 / 6.0;
                    let s = 0.34 - 0.13 * up;
                    let out = V::around(turn + i as f32 * 2.4) * (0.15 - 0.06 * up);
                    lumps.push((out + UP * (0.13 + 0.73 * up), V(s, 0.15, s)));
                }
                (0.45, 0.12)
            }
            _ => {
                lumps = vec![(V(0.0, 0.52, 0.0), V(0.32, 0.42, 0.32))];
                for i in 0..6 {
                    let a = turn + i as f32 / 6.0 * TAU + r.between(-0.4, 0.4);
                    let s = r.between(0.17, 0.24);
                    let at = V::around(a) * 0.25 + UP * r.between(0.24, 0.62);
                    lumps.push((at, V(s, s * 1.25, s)));
                }
                (0.40, 0.12)
            }
        };
        if foliage != Foliage::Tree {
            // leaves down to the ground
            lumps.push((V(0.0, 0.17, 0.0), V(0.33, 0.2, 0.33)));
        }
        // few leaves on a tall or flat plant would hide its shape
        let few = longer(leaf_count(foliage), count);
        let surface = more_surface(if few > 2.0 { tall.min(1.3) } else { tall });
        let tuft = (tuft * surface * few).min(0.6 * tall);
        // room for the leaves to stick out
        let room = (0.3 * tuft).min(0.1);
        let reach = |f: &dyn Fn(&(V, V)) -> f32| lumps.iter().map(f).fold(0.0, f32::max);
        let by = V(
            (0.5 - room) / reach(&|(at, s)| at.0.abs() + s.0),
            (tall - room.min(0.3 * tall)) / reach(&|(at, s)| at.1 + s.1),
            (0.5 - room) / reach(&|(at, s)| at.2.abs() + s.2),
        );
        for (at, size) in &mut lumps {
            (*at, *size) = (at.times(by), size.times(by));
        }
        Crown {
            lumps,
            middle: UP * (middle * tall),
            tall,
            tuft,
        }
    }

    /// The next place on the crown's outside, all spread evenly, and the way
    /// it faces there. `i` counts the places tried.
    fn place(&self, i: &mut usize) -> (V, V) {
        let sizes = self.lumps.iter().map(|(_, s)| s.0 * (s.0 + s.1));
        let total: f32 = sizes.clone().sum();
        for _ in 0..200 {
            *i += 1;
            // three numbers that together fill space evenly
            let [u, v, w] = [0.819_172_5, 0.671_043_6, 0.549_700_5]
                .map(|step: f64| (0.5 + step * *i as f64).fract() as f32);
            let mut left = u * total;
            let mut lump = self.lumps[0];
            for (l, s) in self.lumps.iter().zip(sizes.clone()) {
                lump = *l;
                left -= s;
                if left <= 0.0 {
                    break;
                }
            }
            let d = V::towards(v, w);
            let p = lump.0 + d.times(lump.1);
            let buried = |(at, s): &(V, V)| {
                let q = p - *at;
                V(q.0 / s.0, q.1 / s.1, q.2 / s.2).length() < 0.8
            };
            if p.1 > 0.0 && !self.lumps.iter().any(buried) {
                return (p, d);
            }
        }
        (self.lumps[0].0 + UP * self.lumps[0].1.1, UP)
    }

    fn leaves(&self, g: &mut Growing, r: &mut Chance, level: Level, count: usize, to_ground: bool) {
        let faces = level.pick([(5, 3), (6, 4), (8, 5)]);
        // from afar the lumps show between the few leaves: not too dark then
        // a flat plant is lighter: more of its top shows
        let flat = self.tall.recip().clamp(1.0, 4.0).powf(0.2);
        let lighter = if to_ground { 1.95 * flat } else { 2.05 };
        let dark = V(0.24, 0.27, 0.20) * level.pick([lighter, 1.0, 1.0]);
        let inner = level.pick([1.15, 0.76, 0.74]);
        for (at, size) in &self.lumps {
            g.lump(*at, *size * inner, faces, dark);
        }
        let sunk = level.pick([0.35, 0.05, 0.0]);
        let each = level.pick([1, 2, 5]);
        let mut place = 0;
        for first in (0..count).step_by(each) {
            let (p, d) = self.place(&mut place);
            let q = p - self.middle;
            let p = p - d * (self.tuft * (sunk + r.between(-0.3, 0.5)));
            let out = q.unit() * 0.6 + d * 0.7 + UP * 0.15;
            let face = d + r.direction() * 0.55;
            let deep = (V(q.0, q.1 / self.tall, q.2).length() / 0.5).clamp(0.4, 1.0);
            let b = (0.55 + 0.45 * deep) * (0.82 + 0.18 * d.1) * r.between(0.78, 1.08);
            let paint = V(b * r.between(0.88, 1.12), b, b * r.between(0.8, 1.0));
            let size = self.tuft * r.between(0.8, 1.15);
            let these = each.min(count - first);
            g.tuft(r, (p, face, size), these, 0.52, out.unit(), paint);
        }
    }
}

/// A conifer's needles, on drooping branches in tiers.
fn needles(g: &mut Growing, r: &mut Chance, tall: f32, level: Level) {
    let counts = leaf_count(Foliage::Conifer);
    let count = level.pick(counts);
    let tiers = level.pick([9, 12, 17]);
    let (more_arms, more_steps) = level.pick([(0.55, 0.45), (0.8, 0.6), (1.0, 1.0)]);
    let droop = 0.09 * tall.min(1.5);
    let mut sprigs = vec![];
    for t in 0..tiers {
        let k = t as f32 / tiers as f32;
        let (y, reach) = (tall * (0.10 + 0.88 * k) + droop, 0.5 * (1.0 - k).powf(0.85));
        let arms = ((6.0 + 9.0 * (1.0 - k)) * more_arms).round() as i32;
        let steps = ((2.0 + 4.0 * (1.0 - k)) * more_steps).round().max(1.0) as i32;
        let turn = r.between(0.0, TAU);
        for i in 0..arms {
            let a = turn + i as f32 / arms as f32 * TAU + r.between(-0.15, 0.15);
            for s in 1..=steps {
                let f = s as f32 / steps as f32;
                let out = V::around(a) * (reach * f * r.between(0.9, 1.0));
                let down = droop * f * f * (1.0 - k) + r.between(0.0, 0.01);
                sprigs.push((out + UP * (y - down), V::around(a), f, k));
            }
        }
    }
    // the shade inside narrows to the top as the tree does
    let lumps = level.pick([2, 4, 5]);
    for i in 0..lumps {
        let k = (i as f32 + 0.35) / lumps as f32;
        let thick = 0.22 * (1.0 - k).powf(0.85) * level.pick([1.75, 1.1, 1.0]);
        let long = 0.75 * tall / lumps as f32;
        g.lump(
            UP * (tall * (0.10 + 0.82 * k)),
            V(thick, long, thick),
            level.pick([(5, 3), (6, 4), (8, 5)]),
            V(0.24, 0.29, 0.24) * level.pick([1.1, 1.0, 1.0]),
        );
    }
    // a flat one has little else to be seen
    let fewer = if tall < 0.3 { 0.82 } else { 0.55 };
    let bigger = more_surface(tall) * (counts[2] as f32 / count as f32).powf(fewer);
    let (n, mut done) = (sprigs.len(), 0);
    for (i, (p, d, f, k)) in sprigs.into_iter().enumerate() {
        let upto = count * (i + 1) / n;
        let c = (0.42 + 0.58 * f) * r.between(0.8, 1.08);
        let size = (0.075 + 0.08 * (1.0 - k)) * bigger;
        let face = UP + d * 0.5 + r.direction() * 0.35;
        let paint = V(c * 0.92, c, c);
        g.tuft(r, (p, face, size), upto - done, 0.4, d + UP * 0.7, paint);
        done = upto;
    }
}

/// Long arching grass from one foot.
fn blades(g: &mut Growing, r: &mut Chance, tall: f32, level: Level) {
    let counts = [45, 250, 440];
    let count = level.pick(counts);
    let wide = 0.013 * (counts[2] as f32 / count as f32).powf(0.82);
    for i in 0..count {
        let d = V::around(spread_angle(i) + r.between(-0.3, 0.3));
        let out = spread(i, 0.5).sqrt();
        let c = r.between(0.7, 1.1);
        g.blade(
            d * (0.12 * out),
            tall * (1.0 - 0.45 * out * spread(i, 0.1)) * r.between(0.85, 1.0),
            d * ((0.10 + 0.28 * out) * r.between(0.8, 1.2)),
            wide,
            level.pick([2, 2, 3]),
            V(0.32, 0.42, 0.22) * c,
            V(1.0, 0.98, 0.85) * c,
        );
    }
}

/// A cushion of narrow leaves.
fn cushion(g: &mut Growing, r: &mut Chance, tall: f32, level: Level) {
    let counts = [42, 245, 430];
    let count = level.pick(counts);
    let wide = 0.024 * (counts[2] as f32 / count as f32).powf(0.85);
    let faces = level.pick([(5, 3), (6, 4), (8, 5)]);
    let dark = V(0.18, 0.2, 0.15) * level.pick([1.2, 1.1, 1.0]);
    g.lump(UP * 0.0, V(0.18, 0.28 * tall, 0.18), faces, dark);
    for i in 0..count {
        let d = V::around(spread_angle(i) + r.between(-0.3, 0.3));
        let out = spread(i, 0.5).sqrt();
        let c = r.between(0.65, 1.05);
        g.blade(
            d * (0.26 * out),
            tall * (1.0 - 0.6 * out * out) * r.between(0.75, 1.0),
            d * (0.20 * (0.3 + out) * r.between(0.7, 1.1)),
            wide,
            level.pick([2, 2, 3]),
            V(0.4, 0.4, 0.4) * c,
            V(0.95, 1.0, 0.9) * c,
        );
    }
}

/// Wide leaves arching from the middle; from a stem if the plant is tall.
fn broad(g: &mut Growing, r: &mut Chance, tall: f32, level: Level) {
    let counts = [14, 26, 40];
    let count = level.pick(counts);
    let rise = tall.min(1.0);
    let wide = 0.15
        * more_surface(tall)
        * (counts[2] as f32 / count as f32).powf(if tall > 1.3 { 0.56 } else { 0.8 });
    let faces = level.pick([(5, 3), (6, 4), (8, 5)]);
    let dark = V(0.2, 0.22, 0.16) * level.pick([1.2, 1.1, 1.0]);
    g.lump(UP * 0.0, V(0.12, 0.10 * rise, 0.12), faces, dark);
    let stem = (UP * 0.0, UP * (tall - 0.4 * rise));
    g.limb((stem.0, 0.022), (stem.1, 0.012), 4);
    for i in 0..count {
        let d = V::around(spread_angle(i) + r.between(-0.2, 0.2));
        // the outer ones lie lower
        let k = spread(i, 0.5);
        let c = r.between(0.75, 1.08);
        g.arch(
            d * 0.03 + UP * ((tall - rise) * spread(i, 0.2)),
            rise * (0.45 + 0.6 * (1.0 - k)),
            d * (0.30 + 0.17 * k),
            wide.min(0.5) * r.between(0.85, 1.1),
            level.pick([3, 4, 5]),
            V(0.95, 1.0, 0.9) * (c * level.pick([0.97, 0.98, 1.0])),
        );
    }
}

/// Flower stalks by level.
const STALKS: [usize; 3] = [26, 60, 100];

/// The first `count` flower stalks above a plant's leaves: foot and tip.
fn stalks(tall: f32, seed: u32, count: usize) -> impl Iterator<Item = (V, V)> {
    let mut r = Chance::new(seed + 50);
    let turn = r.between(0.0, TAU);
    (0..count).map(move |i| {
        let d = V::around(turn + spread_angle(i) + r.between(-0.3, 0.3));
        let out = spread(i, 0.05).sqrt();
        let high = tall * (1.0 - 0.26 * out * out - r.between(0.0, 0.10));
        (
            d * (0.2 * out) + UP * (0.2 * tall),
            d * (0.43 * out) + UP * high,
        )
    })
}

fn stalk(g: &mut Growing, foot: V, tip: V) {
    let along = tip - foot;
    let paint = V(0.62, 0.7, 0.5);
    let side = along.aside() * 0.004;
    let a = g.corner(foot - side, UP, paint * 0.6);
    let b = g.corner(foot + side, UP, paint * 0.6);
    let c = g.corner(tip + side, UP, paint);
    let d = g.corner(tip - side, UP, paint);
    g.shape.indices.extend([a, b, c, a, c, d]);
}

/// Flowers or fruit where this kind of plant has them.
fn blooms(g: &mut Growing, bloom: Bloom, foliage: Foliage, tall: f32, seed: u32, level: Level) {
    let mut r = Chance::new(seed + 70);
    let count = level.pick(match bloom {
        Bloom::Fruit => [28, 50, 90],
        _ => STALKS,
    });
    let bigger = (100.0 / count.min(100) as f32).sqrt();
    // small on a tree, large on a flower bed's plants
    let size = bigger
        * match foliage {
            Foliage::Tree | Foliage::Conifer => 0.0125,
            Foliage::Climber | Foliage::Shrub => 0.042,
            _ => 0.052,
        };
    if on_stalks(foliage, bloom) {
        for (foot, tip) in stalks(tall, seed, count) {
            let d = (V(tip.0, 0.0, tip.2) * 1.5 + UP).unit();
            match bloom {
                Bloom::Spikes => {
                    let long = (tip - foot).unit() * (0.3 * tall);
                    spike(g, &mut r, tip - long, long, 0.55 * size, level);
                }
                Bloom::Heads => head(g, &mut r, tip, d, size, level),
                _ => daisy(g, &mut r, tip, d, 1.15 * size, level),
            }
        }
        return;
    }
    if foliage == Foliage::Conifer {
        // as cones among the outer needles
        for i in 0..count {
            let up = 0.15 + 0.7 * spread(i, 0.4);
            let d = V::around(spread_angle(i));
            let at = d * (0.42 * (1.0 - up).powf(0.85)) + UP * (up * tall);
            on_surface(g, &mut r, bloom, at, d, size, level);
        }
        return;
    }
    let whole = match foliage {
        Foliage::Tree | Foliage::Climber => foliage,
        _ => Foliage::Shrub,
    };
    let crown = Crown::new(whole, tall, seed, level.pick(leaf_count(whole)));
    let mut place = 7;
    for _ in 0..count {
        let (mut at, mut d) = crown.place(&mut place);
        // flowers look for the light
        for _ in 0..8 {
            if d.1 > -0.2 || bloom == Bloom::Fruit {
                break;
            }
            (at, d) = crown.place(&mut place);
        }
        on_surface(g, &mut r, bloom, at, d, size, level);
    }
}

fn on_surface(g: &mut Growing, r: &mut Chance, bloom: Bloom, at: V, d: V, size: f32, level: Level) {
    let out = at + d * (0.6 * size);
    match bloom {
        Bloom::Spikes => {
            // hanging, like wisteria
            let long = (d * 0.5 - UP).unit() * (5.0 * size).min(at.1);
            spike(g, r, out - long * 0.2, long, size, level);
        }
        Bloom::Heads => head(g, r, out, d, size, level),
        Bloom::Daisies => daisy(g, r, out, d, size, level),
        Bloom::Fruit => {
            let faces = level.pick([(4, 2), (5, 3), (6, 4)]);
            let paint = V(1.0, 1.0, 1.0) * r.between(0.8, 1.1);
            g.lump(out, V(size, size, size), faces, paint);
        }
    }
}

/// Small flowers one above the other from `foot`, `along` in all.
fn spike(g: &mut Growing, r: &mut Chance, foot: V, along: V, wide: f32, level: Level) {
    let count = level.pick([1, 2, 4]);
    let c = r.between(0.78, 1.1);
    let step = along.length() / count as f32;
    for k in 0..count {
        let t = (k as f32 + 0.5) / count as f32;
        let w = wide * (1.15 - 0.6 * t);
        let paint = V(1.0, 1.0, 1.0) * (c * (0.75 + 0.35 * t));
        g.lump(foot + along * t, V(w, 0.58 * step, w), (4, 2), paint);
    }
}

/// A round head of petals.
fn head(g: &mut Growing, r: &mut Chance, at: V, d: V, size: f32, level: Level) {
    let c = V(1.0, 1.0, 1.0) * r.between(0.8, 1.1);
    let core = size * level.pick([0.9, 0.6, 0.5]);
    g.lump(at, V(core, core, core), (4, 2), c * 0.75);
    let petals = level.pick([0, 5, 13]);
    if petals > 0 {
        g.tuft(r, (at, d, 1.2 * size), petals, 0.75, d, c);
    }
}

/// Petals round a yellow middle.
fn daisy(g: &mut Growing, r: &mut Chance, at: V, d: V, size: f32, level: Level) {
    let c = V(1.0, 1.0, 1.0) * r.between(0.85, 1.1);
    let petals = level.pick([4, 5, 6]);
    let (a, turn) = (d.aside(), r.between(0.0, TAU));
    let b = d.cross(a);
    for i in 0..petals {
        let t = turn + i as f32 / petals as f32 * TAU;
        let along = (a * t.cos() + b * t.sin() + d * 0.15) * size;
        g.leaf(at, along, d, level.pick([0.9, 0.7, 0.7]), d, c);
    }
    if level != Level::Low {
        let core = size * 0.26;
        let yellow = V(1.3, 1.05, 0.15);
        g.lump(at + d * core * 0.5, V(core, core, core), (4, 2), yellow);
    }
}

fn wood(g: &mut Growing, foliage: Foliage, tall: f32, seed: u32, level: Level) {
    let sides = level.pick([4, 5, 8]);
    let thick = tall.clamp(0.5, 2.0).sqrt();
    let count = level.pick(leaf_count(foliage));
    match foliage {
        Foliage::Conifer => {
            let foot = (UP * 0.0, 0.03 * thick);
            g.limb(foot, (UP * (0.9 * tall), 0.004), sides);
        }
        Foliage::Climber => {
            let crown = Crown::new(foliage, tall, seed, count);
            let mut from = (UP * 0.0, 0.03);
            for i in level.pick([[3, 5], [3, 5], [3, 5]]) {
                let to = (crown.lumps[i].0, 0.02);
                g.limb(from, to, sides);
                from = to;
            }
        }
        _ => {
            let crown = Crown::new(foliage, tall, seed, count);
            let mut r = Chance::new(seed + 30);
            let lean = V(r.between(-0.03, 0.03), 0.36 * tall, r.between(-0.03, 0.03));
            let low = UP * (0.05 * tall);
            g.limb((UP * 0.0, 0.050 * thick), (low, 0.034 * thick), sides);
            g.limb((low, 0.034 * thick), (lean, 0.024 * thick), sides);
            let branches = level.pick([3, 8, 8]);
            for (at, _) in crown.lumps.iter().take(branches) {
                let from = lean - UP * (r.between(0.0, 0.1) * tall);
                let sides = level.pick([3, 5, 8]);
                g.limb((from, 0.017 * thick), (*at, 0.006 * thick), sides);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn looks() -> Vec<PlantLook> {
        let blooms = Bloom::ALL.map(|b| Some((b, [1.0; 4])));
        let blooms = blooms.into_iter().chain([None]);
        let look = |foliage, bloom| PlantLook {
            foliage,
            leaf: [1.0; 4],
            bloom,
        };
        blooms
            .flat_map(|b| Foliage::ALL.map(|f| look(f, b)))
            .collect()
    }

    fn keys(look: &PlantLook) -> Vec<Vec<ShapeKey>> {
        let mut all = vec![];
        for tall in Proportion::ALL {
            for variant in 0..3 {
                for level in Level::ALL {
                    let key = |part| ShapeKey {
                        part,
                        tall,
                        variant,
                        level,
                    };
                    all.push(parts(look).map(key).collect());
                }
            }
        }
        all
    }

    fn every_part() -> Vec<ShapeKey> {
        let all = looks().iter().flat_map(keys).flatten().collect::<Vec<_>>();
        let once: std::collections::HashSet<ShapeKey> = all.into_iter().collect();
        once.into_iter().collect()
    }

    fn v(p: [f32; 3]) -> V {
        V(p[0], p[1], p[2])
    }

    const CELLS: usize = 48;

    /// Seen from the side: the covered part of its box, and how light it is
    /// painted there.
    fn seen(shape: &PlantShape, tall: f32) -> (f32, f32) {
        let mut near = vec![(f32::MIN, 0.0); CELLS * CELLS];
        let n = CELLS as f32;
        for t in shape.indices.chunks(3) {
            let at = |k: usize| {
                let p = shape.positions[t[k] as usize];
                V((p[0] + 0.5) * n, p[1] / tall * n, p[2])
            };
            let paint: f32 = (t.iter())
                .map(|i| shape.paint[*i as usize].iter().sum::<f32>() / 9.0)
                .sum();
            let (a, b, c) = (at(0), at(1), at(2));
            let whole = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
            if whole.abs() < 1e-9 {
                continue;
            }
            let span = |f: fn(V) -> f32| {
                let (lo, hi) = (f(a).min(f(b)).min(f(c)), f(a).max(f(b)).max(f(c)));
                lo.max(0.0) as usize..(hi.max(0.0) as usize + 1).min(CELLS)
            };
            for y in span(|p| p.1) {
                for x in span(|p| p.0) {
                    let q = (x as f32 + 0.5, y as f32 + 0.5);
                    let v = ((q.0 - a.0) * (c.1 - a.1) - (q.1 - a.1) * (c.0 - a.0)) / whole;
                    let w = ((b.0 - a.0) * (q.1 - a.1) - (b.1 - a.1) * (q.0 - a.0)) / whole;
                    let z = a.2 + (b.2 - a.2) * v + (c.2 - a.2) * w;
                    let cell = &mut near[y * CELLS + x];
                    if v >= 0.0 && w >= 0.0 && v + w <= 1.0 && z > cell.0 {
                        *cell = (z, paint);
                    }
                }
            }
        }
        let covered: Vec<f32> = (near.iter().filter(|c| c.0 > f32::MIN))
            .map(|c| c.1)
            .collect();
        let count = covered.len() as f32;
        (count / (n * n), covered.iter().sum::<f32>() / count)
    }

    /// `seen` for a level, on average over the three variants.
    fn seen_at(part: Part, tall: Proportion, level: Level) -> (f32, f32) {
        let all = (0..3).map(|variant| {
            let key = ShapeKey {
                part,
                tall,
                variant,
                level,
            };
            seen(&plant_shape(key), tall.tall())
        });
        let sum = all.fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
        (sum.0 / 3.0, sum.1 / 3.0)
    }

    #[test]
    fn shapes_fill_their_box() {
        for look in looks() {
            for whole in keys(&look) {
                let tall = whole[0].tall.tall();
                let all: Vec<[f32; 3]> = (whole.iter())
                    .flat_map(|k| plant_shape(*k).positions)
                    .collect();
                let most = |f: &dyn Fn(&[f32; 3]) -> f32| all.iter().map(f).fold(-9.0, f32::max);
                let (x, z) = (most(&|p| p[0].abs()), most(&|p| p[2].abs()));
                let (top, bottom) = (most(&|p| p[1]) / tall, -most(&|p| -p[1]));
                assert!((0.45..=0.515).contains(&x), "x {x} {whole:?}");
                assert!((0.45..=0.515).contains(&z), "z {z} {whole:?}");
                assert!((0.97..=1.03).contains(&top), "top {top} {whole:?}");
                assert!(
                    (-0.03..=0.02).contains(&bottom),
                    "bottom {bottom} {whole:?}"
                );
            }
        }
    }

    #[test]
    fn shapes_keep_to_their_size() {
        for look in looks() {
            for whole in keys(&look) {
                let (mut leaves, mut bloom) = (0, 0);
                for k in &whole {
                    let s = plant_shape(*k);
                    assert_eq!(s.positions.len(), s.normals.len());
                    assert_eq!(s.positions.len(), s.paint.len());
                    assert!(s.indices.iter().all(|i| (*i as usize) < s.positions.len()));
                    assert!(s.positions.iter().flatten().all(|v| v.is_finite()));
                    match k.part {
                        Part::Bloom(..) => bloom += s.triangles(),
                        _ => leaves += s.triangles(),
                    }
                }
                let level = whole[0].level;
                let most = most_triangles(look.foliage, level);
                assert!((40..=most).contains(&leaves), "{leaves} {whole:?}");
                if look.bloom.is_some() {
                    let most = most_bloom_triangles(level);
                    assert!((40..=most).contains(&bloom), "{bloom} {whole:?}");
                }
            }
        }
    }

    #[test]
    fn levels_look_alike() {
        let mut wrong = vec![];
        for foliage in Foliage::ALL {
            for tall in Proportion::ALL {
                let part = Part::Leaves(foliage, false);
                let full = seen_at(part, tall, Level::Full);
                for level in [Level::Low, Level::Half] {
                    let this = seen_at(part, tall, level);
                    let (cover, light) = (this.0 / full.0, this.1 / full.1);
                    let fine = 0.85..=1.15;
                    if !(fine.contains(&cover) && fine.contains(&light)) {
                        wrong.push(format!(
                            "{foliage:?} {} {level:?}: covers {:.2} x {cover:.2}, light {:.2} x {light:.2}",
                            tall.tall(),
                            full.0,
                            full.1
                        ));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    }

    #[test]
    fn every_corner_can_be_lit() {
        for key in every_part() {
            let s = plant_shape(key);
            for n in &s.normals {
                assert!((v(*n).length() - 1.0).abs() < 0.01, "{n:?} {key:?}");
            }
            let paint = s.paint.iter().flatten();
            assert!(paint.into_iter().all(|c| (0.1..=1.3).contains(c)));
        }
    }

    #[test]
    fn flowers_stand_all_over_a_plant() {
        // in each quarter, both near the middle and further out
        let mut seen = [0; 8];
        for (_, tip) in stalks(1.0, 1, 60) {
            let quarter = usize::from(tip.0 > 0.0) + 2 * usize::from(tip.2 > 0.0);
            let outer = tip.0.hypot(tip.2) > 0.43 * 0.5_f32.sqrt();
            seen[quarter + 4 * usize::from(outer)] += 1;
        }
        assert!(seen.iter().all(|n| *n >= 4), "{seen:?}");
    }

    #[test]
    fn leaves_are_not_streaks() {
        for key in every_part() {
            let g = grown(key);
            for l in g.leaves.iter().filter(|l| l.len() == 6) {
                let i = g.shape.indices[l.start] as usize;
                let c = [0, 1, 2, 3].map(|k| v(g.shape.positions[i + k]));
                let edges = (0..4).map(|k| (c[(k + 1) % 4] - c[k]).length());
                let (longest, wide) = (edges.fold(0.0, f32::max), (c[3] - c[1]).length());
                assert!(longest <= 5.0 * wide, "{longest} {wide} {key:?}");
            }
        }
    }

    #[test]
    fn a_trunk_reaches_the_crown() {
        for key in every_part() {
            let Part::Wood(foliage) = key.part else {
                continue;
            };
            let heights = |s: &PlantShape| {
                let ys = s.positions.iter().map(|p| p[1]);
                (ys.clone().fold(9.0, f32::min), ys.fold(-9.0, f32::max))
            };
            let (foot, top) = heights(&plant_shape(key));
            let leaves = plant_shape(ShapeKey {
                part: Part::Leaves(foliage, false),
                ..key
            });
            assert!(foot <= 0.0 && top > heights(&leaves).0, "{key:?}");
        }
    }

    #[test]
    fn the_same_shape_every_time() {
        for key in every_part() {
            assert_eq!(plant_shape(key), plant_shape(key));
        }
        // and three different ones of each kind
        for foliage in Foliage::ALL {
            let of = |variant| {
                plant_shape(ShapeKey {
                    part: Part::Leaves(foliage, false),
                    tall: Proportion::ALL[3],
                    variant,
                    level: Level::Full,
                })
            };
            assert!(of(0) != of(1) && of(1) != of(2), "{foliage:?}");
        }
    }
}
