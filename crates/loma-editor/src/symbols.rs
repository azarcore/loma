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
            PlantSymbol::Leafy => self.lobes = self.lobes.saturating_sub(3).max(5),
            PlantSymbol::Spiky => self.edge = Edge::Pointed,
            PlantSymbol::Star => self.inner *= 0.85,
            PlantSymbol::Round | PlantSymbol::Conifer => {}
        }
        self
    }

    fn path(self, center: Point, r: f64, seed: f64, start: f64) -> String {
        let step = TAU / self.lobes as f64;
        let notch = |i: usize| {
            let i = i % self.lobes;
            let depth = self.inner - self.uneven * wobble(seed, 40 + i);
            polar(center, r * depth, start + i as f64 * step)
        };
        let mut d = String::new();
        let p = notch(0);
        let _ = write!(d, "M{:.1} {:.1}", p.x, p.y);
        for i in 0..self.lobes {
            let mid = start + (i as f64 + 0.5) * step;
            let reach = 0.96 + 0.08 * wobble(seed, 70 + i);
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

/// Straight strokes from the centre, one through the middle of each lobe.
fn spokes(center: Point, r: f64, n: usize, reach: f64, start: f64) -> String {
    let mut d = String::new();
    for i in 0..n {
        let a = start + (i as f64 + 0.5) / n as f64 * TAU;
        line(&mut d, center, polar(center, r * reach, a));
    }
    d
}

/// A tree's branches, each forking once.
fn branches(center: Point, r: f64, seed: f64, start: f64) -> String {
    let n = 7;
    let mut d = String::new();
    for i in 0..n {
        let a = start + (i as f64 + 0.35 * wobble(seed, 10 + i)) / n as f64 * TAU;
        let len = r * (0.45 + 0.25 * wobble(seed, 20 + i));
        let fork = polar(center, len * 0.55, a);
        line(&mut d, center, polar(center, len, a));
        let side = if i % 2 == 0 { 0.7 } else { -0.7 };
        line(&mut d, fork, polar(fork, len * 0.38, a + side));
    }
    d
}

/// A grass seen from above: curved blades from the centre.
fn blades(center: Point, r: f64, seed: f64, start: f64) -> String {
    let n = 18;
    let mut d = String::new();
    for i in 0..n {
        let a = start + (i as f64 + 0.5 * wobble(seed, 10 + i)) / n as f64 * TAU;
        let len = if i % 3 == 0 {
            1.0
        } else {
            0.7 + 0.25 * wobble(seed, 30 + i)
        };
        let bend = if i % 2 == 0 { 0.28 } else { -0.28 };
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
                let share = (i as f64 + 0.5) / n as f64;
                // the golden angle spreads any number of them evenly
                let a = start + i as f64 * 2.4;
                polar(center, r * (from + (to - from) * share), a)
            })
            .collect()
    };
    let crown = |c: Crown| c.varied(symbol).path(center, r, seed, start);
    let art = |outline, marks, flowers, flower_r: f64, centre_r: f64| PlantArt {
        outline,
        marks,
        flowers,
        flower_r: r * flower_r,
        centre: center,
        centre_r: r * centre_r,
    };
    let none = String::new;
    if symbol == PlantSymbol::Conifer {
        let c = Crown::new(20, 0.86, Edge::Pointed).path(center, r, seed, start);
        return art(c, spokes(center, r, 20, 0.8, start), vec![], 0.0, 0.05);
    }
    match category {
        C::Tree | C::FruitTree => {
            let fruit = if category == C::FruitTree {
                touches(5, 0.4, 0.75)
            } else {
                vec![]
            };
            art(
                crown(Crown::new(16, 0.92, Edge::Round)),
                branches(center, r, seed, start),
                fruit,
                0.055,
                0.05,
            )
        }
        C::Shrub => art(
            crown(Crown::new(8, 0.84, Edge::Round)),
            none(),
            touches(4, 0.25, 0.7),
            0.1,
            0.05,
        ),
        C::Perennial => art(
            crown(Crown::new(6, 0.8, Edge::Round)),
            none(),
            touches(5, 0.3, 0.7),
            0.12,
            0.06,
        ),
        C::Annual => art(
            crown(Crown::new(5, 0.55, Edge::Round)),
            none(),
            touches(3, 0.3, 0.55),
            0.14,
            0.06,
        ),
        C::Grass => art(none(), blades(center, r, seed, start), vec![], 0.0, 0.0),
        C::Climber => {
            let c = Crown {
                uneven: 0.25,
                ..Crown::new(9, 0.85, Edge::Round)
            };
            art(
                crown(c),
                stem(center, r, start),
                touches(4, 0.35, 0.7),
                0.09,
                0.0,
            )
        }
        C::Vegetable => art(
            crown(Crown::new(6, 0.4, Edge::Leaf)),
            spokes(center, r, 6, 0.7, start),
            vec![],
            0.0,
            0.06,
        ),
        C::Herb => art(
            crown(Crown::new(9, 0.5, Edge::Leaf)),
            spokes(center, r, 9, 0.6, start),
            vec![],
            0.0,
            0.06,
        ),
        C::Other => art(
            crown(Crown::new(7, 0.85, Edge::Round)),
            none(),
            vec![],
            0.0,
            0.05,
        ),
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
