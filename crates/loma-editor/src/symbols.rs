//! The plan's plant symbols: how each type of plant looks from above. The
//! shape tells the type, so a plan still reads without its colours.

use std::f64::consts::{PI, TAU};
use std::fmt::Write as _;

use loma_core::geometry::Point;
use loma_core::model::{PlantCategory, PlantSymbol};

/// One plant's drawing, in world mm.
#[derive(Clone, Debug, PartialEq)]
pub struct PlantArt {
    /// Closed outline; empty for grasses, which are only blades.
    pub outline: String,
    /// Open strokes: branches, blades, leaf ribs, a climber's stem.
    pub marks: String,
    /// Where touches of flower (or fruit) colour go.
    pub flowers: Vec<Point>,
    pub flower_r: f64,
    pub centre: Point,
    /// Radius of the centre mark; 0 = none.
    pub centre_r: f64,
}

fn polar(c: Point, r: f64, a: f64) -> Point {
    Point::new(c.x + r * a.cos(), c.y + r * a.sin())
}

/// A small variation that depends only on where the plant stands, so repeated
/// plants differ but each stays as it is.
fn wobble(seed: f64, i: usize) -> f64 {
    let x = ((seed * 0.000_37 + i as f64 * 12.9898).sin() * 43_758.545_3).fract();
    x.abs()
}

/// The widest a touch of flower or fruit gets (radius, mm).
const FLOWER_MAX: f64 = 24.0;

/// How the outline runs from one notch to the next.
#[derive(Clone, Copy, PartialEq)]
enum Edge {
    /// a soft bulge
    Round,
    /// straight to a point and back
    Pointed,
    /// a leaf: curved sides meeting at a tip
    Leaf,
}

/// The recipe for an outline: `lobes` bulges or points reaching the plant's
/// width, with notches between them at `inner` (a share of the radius).
#[derive(Clone, Copy)]
struct Crown {
    lobes: usize,
    inner: f64,
    /// how much deeper some notches go
    uneven: f64,
    edge: Edge,
}

impl Crown {
    fn new(lobes: usize, inner: f64, edge: Edge) -> Crown {
        Crown {
            lobes,
            inner,
            uneven: 0.0,
            edge,
        }
    }

    /// The plant's own symbol varies the outline inside its type.
    fn varied(mut self, symbol: PlantSymbol) -> Crown {
        match symbol {
            PlantSymbol::Leafy => {
                self.lobes = (self.lobes * 2 / 3).max(5);
                self.edge = Edge::Leaf;
            }
            PlantSymbol::Spiky => self.edge = Edge::Pointed,
            PlantSymbol::Star => self.inner *= 0.85,
            PlantSymbol::Round | PlantSymbol::Conifer => {}
        }
        self
    }

    fn path(self, center: Point, r: f64, seed: f64, start: f64) -> String {
        let step = TAU / self.lobes as f64;
        // lobes of uneven width and depth: grown, not stamped
        let angle = |i: usize| {
            let shift = (wobble(seed, 100 + i % self.lobes) - 0.5) * 0.45;
            start + (i as f64 + shift) * step
        };
        let notch = |i: usize| {
            let depth = self.inner - self.uneven * wobble(seed, 40 + i % self.lobes);
            polar(center, r * depth, angle(i))
        };
        let mut d = String::new();
        let p = notch(0);
        let _ = write!(d, "M{:.1} {:.1}", p.x, p.y);
        for i in 0..self.lobes {
            let (from, to) = (angle(i), angle(i + 1));
            let (mid, step) = ((from + to) / 2.0, to - from);
            let reach = 1.02 - 0.12 * wobble(seed, 70 + i);
            let p = notch(i + 1);
            match self.edge {
                Edge::Round => {
                    // the bulge's top is half way between its control point and its feet
                    let c = polar(
                        center,
                        r * (2.0 * reach - self.inner * (step / 2.0).cos()),
                        mid,
                    );
                    let _ = write!(d, "Q{:.1} {:.1} {:.1} {:.1}", c.x, c.y, p.x, p.y);
                }
                Edge::Pointed => {
                    let tip = polar(center, r * reach, mid);
                    let _ = write!(d, "L{:.1} {:.1}L{:.1} {:.1}", tip.x, tip.y, p.x, p.y);
                }
                Edge::Leaf => {
                    let tip = polar(center, r * reach, mid);
                    let side = r * (self.inner + reach) * 0.55;
                    let a = polar(center, side, mid - step * 0.42);
                    let b = polar(center, side, mid + step * 0.42);
                    let _ = write!(
                        d,
                        "Q{:.1} {:.1} {:.1} {:.1}Q{:.1} {:.1} {:.1} {:.1}",
                        a.x, a.y, tip.x, tip.y, b.x, b.y, p.x, p.y
                    );
                }
            }
        }
        d.push('Z');
        d
    }
}

fn line(d: &mut String, a: Point, b: Point) {
    let _ = write!(d, "M{:.1} {:.1}L{:.1} {:.1}", a.x, a.y, b.x, b.y);
}

/// Straight strokes from the centre, one per leaf.
fn spokes(center: Point, r: f64, n: usize, reach: f64, start: f64) -> String {
    let mut d = String::new();
    for i in 0..n {
        let a = start + (i as f64 + 0.5) / n as f64 * TAU;
        line(&mut d, center, polar(center, r * reach, a));
    }
    d
}

/// Foliage: short curved strokes pointing outwards, in rings, as a pen would
/// hint at leaves.
fn foliage(center: Point, r: f64, seed: f64, start: f64, rings: &[(usize, f64, f64)]) -> String {
    let mut d = String::new();
    let mut k = 200;
    for &(n, from, to) in rings {
        for i in 0..n {
            k += 3;
            let a = start + (i as f64 + 0.7 * wobble(seed, k)) / n as f64 * TAU + from;
            let near = from + 0.10 * wobble(seed, k + 1);
            let far = to - 0.14 * wobble(seed, k + 2);
            let bend = if (i + n) % 2 == 0 { 0.16 } else { -0.16 };
            let (p, q) = (polar(center, r * near, a), polar(center, r * far, a));
            let c = polar(center, r * (near + far) / 2.0, a + bend);
            let _ = write!(
                d,
                "M{:.1} {:.1}Q{:.1} {:.1} {:.1} {:.1}",
                p.x, p.y, c.x, c.y, q.x, q.y
            );
        }
    }
    d
}

/// Clumps inside a shrub: small open bulges, like its edge seen from above.
fn clumps(center: Point, r: f64, seed: f64, start: f64) -> String {
    let mut d = String::new();
    for (n, ring, k) in [(7, 0.62, 300), (4, 0.3, 340)] {
        for i in 0..n {
            let a = start + (i as f64 + 0.6 * wobble(seed, k + i)) / n as f64 * TAU;
            let at = polar(center, r * (ring + 0.08 * wobble(seed, k + 10 + i)), a);
            let size = r * (0.13 + 0.05 * wobble(seed, k + 20 + i));
            let (p, q) = (polar(at, size, a - 1.5), polar(at, size, a + 1.5));
            let c = polar(at, size * 1.7, a);
            let _ = write!(
                d,
                "M{:.1} {:.1}Q{:.1} {:.1} {:.1} {:.1}",
                p.x, p.y, c.x, c.y, q.x, q.y
            );
        }
    }
    d
}

/// A tree's branches: thin limbs from the trunk, each forking twice.
fn branches(center: Point, r: f64, seed: f64, start: f64) -> String {
    let n = 8;
    let mut d = String::new();
    for i in 0..n {
        let a = start + (i as f64 + 0.4 * wobble(seed, 10 + i)) / n as f64 * TAU;
        let len = r * (0.68 + 0.2 * wobble(seed, 20 + i));
        line(&mut d, center, polar(center, len, a));
        let turn = if i % 2 == 0 { 0.6 } else { -0.6 };
        for (at, size, side) in [(0.42, 0.36, turn), (0.66, 0.26, -turn)] {
            let fork = polar(center, len * at, a);
            line(&mut d, fork, polar(fork, len * size, a + side));
        }
    }
    d
}

/// A grass seen from above: curved blades from the centre.
fn blades(center: Point, r: f64, seed: f64, start: f64) -> String {
    let n = 30;
    let mut d = String::new();
    for i in 0..n {
        let a = start + (i as f64 + 0.5 * wobble(seed, 10 + i)) / n as f64 * TAU;
        let len = if i % 3 == 0 {
            1.0
        } else {
            0.6 + 0.35 * wobble(seed, 30 + i)
        };
        let bend = 0.12 + 0.2 * wobble(seed, 80 + i);
        let c = polar(center, r * len * 0.6, a - bend);
        let tip = polar(center, r * len, a);
        let _ = write!(
            d,
            "M{:.1} {:.1}Q{:.1} {:.1} {:.1} {:.1}",
            center.x, center.y, c.x, c.y, tip.x, tip.y
        );
    }
    d
}

/// A climber's stem: one curl, winding out from the centre.
fn stem(center: Point, r: f64, start: f64) -> String {
    let mut d = String::new();
    let _ = write!(d, "M{:.1} {:.1}", center.x, center.y);
    let turns = 7;
    for i in 1..=turns {
        let at = |k: f64| polar(center, r * 0.6 * k / turns as f64, start + k * PI / 3.0);
        let (c, p) = (at(i as f64 - 0.5), at(i as f64));
        let _ = write!(d, "Q{:.1} {:.1} {:.1} {:.1}", c.x, c.y, p.x, p.y);
    }
    d
}

/// The symbol for a plant of radius `r` (half its spread) at `center`.
pub fn plant_art(center: Point, r: f64, symbol: PlantSymbol, category: PlantCategory) -> PlantArt {
    use PlantCategory as C;
    let r = if r.is_finite() { r.max(0.0) } else { 0.0 };
    let seed = center.x * 3.1 + center.y * 1.7;
    let start = wobble(seed, 0) * TAU;
    let touches = |n: usize, from: f64, to: f64| -> Vec<Point> {
        (0..n)
            .map(|i| {
                // the golden angle spreads any number of them, a nudge loosens them
                let share = ((i as f64 + wobble(seed, 400 + i)) / n as f64).sqrt();
                let a = start + i as f64 * 2.4 + 0.5 * wobble(seed, 430 + i);
                polar(center, r * (from + (to - from) * share), a)
            })
            .collect()
    };
    let crown = |c: Crown| c.varied(symbol).path(center, r, seed, start);
    let art = |outline, marks, flowers, flower_r: f64, centre_r: f64| PlantArt {
        outline,
        marks,
        flowers,
        // blooms don't grow with the plant: a big rose has more, not bigger
        flower_r: (r * flower_r).min(FLOWER_MAX),
        centre: center,
        centre_r: r * centre_r,
    };
    let none = String::new;
    if symbol == PlantSymbol::Conifer {
        let c = Crown::new(20, 0.86, Edge::Pointed).path(center, r, seed, start);
        return art(c, spokes(center, r, 20, 0.8, start), vec![], 0.0, 0.05);
    }
    let leafy = symbol == PlantSymbol::Leafy;
    let leaves = |rings: &[(usize, f64, f64)]| foliage(center, r, seed, start, rings);
    match category {
        C::Tree | C::FruitTree => {
            let fruit = if category == C::FruitTree {
                touches(14, 0.25, 0.88)
            } else {
                vec![]
            };
            let c = Crown {
                uneven: 0.05,
                ..Crown::new(22, 0.93, Edge::Round)
            };
            // a tree's crown stays rounded whatever its symbol
            let edge = if leafy {
                Edge::Round
            } else {
                c.varied(symbol).edge
            };
            let c = Crown {
                edge,
                ..c.varied(symbol)
            };
            art(
                c.path(center, r, seed, start),
                branches(center, r, seed, start),
                fruit,
                0.03,
                0.035,
            )
        }
        C::Shrub => art(
            crown(Crown {
                uneven: 0.07,
                ..Crown::new(14, 0.89, Edge::Round)
            }),
            if symbol == PlantSymbol::Spiky {
                leaves(&[(9, 0.1, 0.5), (15, 0.4, 0.85)])
            } else {
                clumps(center, r, seed, start)
            },
            touches(18, 0.1, 0.88),
            0.05,
            0.03,
        ),
        C::Perennial => art(
            crown(Crown {
                uneven: 0.1,
                ..Crown::new(13, 0.86, Edge::Round)
            }),
            leaves(if leafy {
                &[(9, 0.12, 0.78)]
            } else {
                &[(6, 0.1, 0.45), (11, 0.45, 0.85)]
            }),
            touches(12, 0.1, 0.85),
            0.055,
            0.0,
        ),
        C::Annual => art(
            crown(Crown {
                uneven: 0.08,
                ..Crown::new(9, 0.68, Edge::Leaf)
            }),
            leaves(&[(9, 0.15, 0.65)]),
            touches(8, 0.1, 0.7),
            0.08,
            0.0,
        ),
        C::Grass => art(none(), blades(center, r, seed, start), vec![], 0.0, 0.0),
        C::Climber => art(
            crown(Crown {
                uneven: 0.25,
                ..Crown::new(12, 0.88, Edge::Round)
            }),
            stem(center, r, start),
            touches(9, 0.3, 0.85),
            0.045,
            0.0,
        ),
        C::Vegetable => art(
            crown(Crown::new(6, 0.4, Edge::Leaf)),
            spokes(center, r, 6, 0.7, start),
            vec![],
            0.0,
            0.0,
        ),
        C::Herb => art(
            crown(Crown::new(9, 0.5, Edge::Leaf)),
            spokes(center, r, 9, 0.6, start),
            vec![],
            0.0,
            0.0,
        ),
        C::Other => art(
            crown(Crown {
                uneven: 0.05,
                ..Crown::new(11, 0.9, Edge::Round)
            }),
            none(),
            vec![],
            0.0,
            0.04,
        ),
    }
}

/// The classes that colour a plant's symbol.
pub fn plant_class(symbol: PlantSymbol, category: PlantCategory) -> String {
    let conifer = if symbol == PlantSymbol::Conifer {
        " sym-conifer"
    } else {
        ""
    };
    format!("cat-{}{conifer}", category_key(category))
}

fn category_key(c: PlantCategory) -> &'static str {
    match c {
        PlantCategory::Tree => "tree",
        PlantCategory::FruitTree => "fruit-tree",
        PlantCategory::Shrub => "shrub",
        PlantCategory::Perennial => "perennial",
        PlantCategory::Annual => "annual",
        PlantCategory::Grass => "grass",
        PlantCategory::Climber => "climber",
        PlantCategory::Vegetable => "vegetable",
        PlantCategory::Herb => "herb",
        PlantCategory::Other => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::{BezPath, Rect, Shape as _};

    const CATEGORIES: [PlantCategory; 10] = [
        PlantCategory::Tree,
        PlantCategory::FruitTree,
        PlantCategory::Shrub,
        PlantCategory::Perennial,
        PlantCategory::Annual,
        PlantCategory::Grass,
        PlantCategory::Climber,
        PlantCategory::Vegetable,
        PlantCategory::Herb,
        PlantCategory::Other,
    ];
    const SYMBOLS: [PlantSymbol; 5] = [
        PlantSymbol::Round,
        PlantSymbol::Star,
        PlantSymbol::Spiky,
        PlantSymbol::Leafy,
        PlantSymbol::Conifer,
    ];

    fn bounds(art: &PlantArt) -> Rect {
        [&art.outline, &art.marks]
            .into_iter()
            .filter(|d| !d.is_empty())
            .map(|d| BezPath::from_svg(d).unwrap().bounding_box())
            .reduce(|a, b| a.union(b))
            .unwrap()
    }

    #[test]
    fn every_type_has_its_own_shape() {
        let arts: Vec<_> = CATEGORIES
            .iter()
            .map(|c| (*c, plant_art(Point::ZERO, 300., PlantSymbol::Round, *c)))
            .collect();
        for (i, (ca, a)) in arts.iter().enumerate() {
            for (cb, b) in &arts[i + 1..] {
                if (*ca, *cb) == (PlantCategory::Tree, PlantCategory::FruitTree) {
                    assert_ne!(a.flowers, b.flowers);
                } else {
                    assert_ne!(
                        (&a.outline, &a.marks),
                        (&b.outline, &b.marks),
                        "{ca:?} {cb:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn symbols_vary_a_shape_within_its_type() {
        let outlines: std::collections::HashSet<String> = SYMBOLS
            .iter()
            .map(|s| plant_art(Point::ZERO, 300., *s, PlantCategory::Perennial).outline)
            .collect();
        assert_eq!(outlines.len(), 5);
    }

    #[test]
    fn art_stays_inside_the_plants_width() {
        let c = Point::new(4_000., 7_000.);
        for cat in CATEGORIES {
            for sym in SYMBOLS {
                let b = bounds(&plant_art(c, 300., sym, cat));
                for reach in [c.x - b.x0, b.x1 - c.x, c.y - b.y0, b.y1 - c.y] {
                    assert!(reach <= 300. * 1.12, "{cat:?} {sym:?} reaches {reach}");
                }
                let widest = (b.width().max(b.height())) / 2.0;
                assert!(widest >= 300. * 0.85, "{cat:?} {sym:?} only {widest}");
            }
        }
    }

    #[test]
    fn art_is_stable_and_not_cloned() {
        let at = |x| {
            plant_art(
                Point::new(x, 0.),
                300.,
                PlantSymbol::Round,
                PlantCategory::Shrub,
            )
        };
        assert_eq!(at(1000.), at(1000.));
        let shape = |x: f64| {
            BezPath::from_svg(&at(x).outline)
                .unwrap()
                .elements()
                .iter()
                .filter_map(|e| e.end_point())
                .map(|p| Point::new(p.x - x, p.y))
                .collect::<Vec<_>>()
        };
        let far = shape(0.)
            .iter()
            .zip(shape(2000.))
            .any(|(a, b)| a.distance(b) > 5.0);
        assert!(far, "two plants look the same");
    }

    #[test]
    fn odd_sizes_never_give_nan() {
        for r in [0.0, 1e-9, 1e7, f64::NAN, f64::INFINITY, -5.0] {
            for cat in CATEGORIES {
                for sym in SYMBOLS {
                    let a = plant_art(Point::new(1., 2.), r, sym, cat);
                    let text = format!("{a:?}").to_lowercase();
                    assert!(!text.contains("nan") && !text.contains("inf"), "{r} {text}");
                }
            }
        }
    }
}
