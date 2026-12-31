//! Which shape, leaves and flowers a plant has.

use loma_core::model::{Color, PlantCategory, PlantSymbol};

use crate::{Rgba, rgba};

/// How a plant grows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Foliage {
    /// Trunk, branches and a round crown.
    Tree,
    /// Tiers of needles round a straight trunk.
    Conifer,
    Shrub,
    /// Tall, and narrow at the top.
    Climber,
    /// Long arching grass.
    Blades,
    /// A low cushion of narrow leaves.
    Tuft,
    /// Wide leaves from the middle, like a hosta's.
    Broad,
}

impl Foliage {
    pub const ALL: [Foliage; 7] = [
        Foliage::Tree,
        Foliage::Conifer,
        Foliage::Shrub,
        Foliage::Climber,
        Foliage::Blades,
        Foliage::Tuft,
        Foliage::Broad,
    ];
}

/// What stands out from the leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bloom {
    /// Upright spikes, like lavender's.
    Spikes,
    /// Round heads.
    Heads,
    /// Petals round a yellow middle.
    Daisies,
    Fruit,
}

impl Bloom {
    pub const ALL: [Bloom; 4] = [Bloom::Spikes, Bloom::Heads, Bloom::Daisies, Bloom::Fruit];
}

/// What a plant looks like, whatever its size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlantLook {
    pub foliage: Foliage,
    pub leaf: Rgba,
    pub bloom: Option<(Bloom, Rgba)>,
}

/// The look of a plant. `flower` is its flowers' (or fruit's) colour on the
/// plan; `own` is the colour the person chose for it: that goes on the
/// flowers if it has any, else on the leaves.
pub fn plant_look(
    category: PlantCategory,
    symbol: PlantSymbol,
    flower: Option<Color>,
    own: Option<Color>,
) -> PlantLook {
    use PlantCategory as C;
    let conifer = symbol == PlantSymbol::Conifer;
    let foliage = match category {
        C::Tree | C::FruitTree | C::Shrub if conifer => Foliage::Conifer,
        C::Tree | C::FruitTree => Foliage::Tree,
        C::Shrub | C::Other => Foliage::Shrub,
        C::Climber => Foliage::Climber,
        C::Grass => Foliage::Blades,
        C::Vegetable => Foliage::Broad,
        C::Perennial | C::Annual if symbol == PlantSymbol::Leafy => Foliage::Broad,
        C::Perennial | C::Annual | C::Herb => Foliage::Tuft,
    };
    let bloom = match (category, symbol) {
        (C::FruitTree, _) => Bloom::Fruit,
        (_, PlantSymbol::Spiky) => Bloom::Spikes,
        (_, PlantSymbol::Star) => Bloom::Daisies,
        _ => Bloom::Heads,
    };
    let own = own.map(solid);
    let on_flowers = own.filter(|_| bloom != Bloom::Fruit);
    PlantLook {
        foliage,
        leaf: (own.filter(|_| flower.is_none() || bloom == Bloom::Fruit))
            .unwrap_or(natural_leaf(foliage)),
        bloom: flower.map(|c| {
            let stronger = if bloom == Bloom::Fruit { 1.2 } else { 1.6 };
            (bloom, on_flowers.unwrap_or(petal(c, stronger)))
        }),
    }
}

fn solid(c: Color) -> Rgba {
    let [r, g, b, _] = rgba(c);
    [r, g, b, 1.0]
}

/// The plan's pale ink as petals: the same colour, stronger.
fn petal(c: Color, stronger: f32) -> Rgba {
    let [r, g, b, _] = rgba(c);
    let most = r.max(g).max(b);
    let strong = |v: f32| (most - (most - v) * stronger).max(0.0);
    [strong(r), strong(g), strong(b), 1.0]
}

/// The colour of leaves nobody chose a colour for.
pub(crate) fn natural_leaf(foliage: Foliage) -> Rgba {
    let [r, g, b] = match foliage {
        Foliage::Tree => [0.46, 0.54, 0.31],
        Foliage::Conifer => [0.36, 0.45, 0.35],
        Foliage::Shrub => [0.50, 0.59, 0.36],
        Foliage::Climber => [0.50, 0.62, 0.32],
        Foliage::Blades => [0.74, 0.72, 0.42],
        Foliage::Tuft => [0.48, 0.59, 0.36],
        Foliage::Broad => [0.42, 0.57, 0.28],
    };
    [r, g, b, 1.0]
}

/// A plant's height for its width, rounded to one that shapes are made in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Proportion(u8);

const TALL: [f32; 7] = [0.25, 0.4, 0.63, 1.0, 1.6, 2.5, 4.0];

impl Proportion {
    pub const ALL: [Proportion; 7] = [
        Proportion(0),
        Proportion(1),
        Proportion(2),
        Proportion(3),
        Proportion(4),
        Proportion(5),
        Proportion(6),
    ];

    /// How many times taller than wide.
    pub fn tall(self) -> f32 {
        TALL[self.0 as usize]
    }
}

/// The nearest proportion for a plant `spread` wide and `height` high.
pub fn proportion(spread: f32, height: f32) -> Proportion {
    let ratio = height.max(1e-3) / spread.max(1e-3);
    let off = |p: &Proportion| (ratio / p.tall()).ln().abs();
    let nearest = (Proportion::ALL.into_iter()).min_by(|a, b| off(a).total_cmp(&off(b)));
    nearest.unwrap_or(Proportion(3))
}

#[cfg(test)]
mod tests {
    use super::*;
    use loma_core::model::PlantCategory as C;
    use loma_core::model::PlantSymbol as S;

    const LAVENDER: Color = Color(148, 134, 196, 255);
    const RED: Color = Color(200, 20, 30, 255);
    const APPLE: Color = Color(201, 105, 90, 255);

    /// Degrees round the colour circle.
    fn hue([r, g, b, _]: Rgba) -> f32 {
        let (x, y) = (r - 0.5 * (g + b), 0.75f32.sqrt() * (g - b));
        y.atan2(x).to_degrees().rem_euclid(360.0)
    }

    fn close(a: Rgba, b: Color) -> bool {
        (a.iter().zip(crate::rgba(b))).all(|(a, b)| (a - b).abs() < 0.01)
    }

    #[test]
    fn every_kind_of_plant_has_its_shape() {
        use Foliage::*;
        // round, star, spiky, leafy, conifer
        for (category, want) in [
            (C::Tree, [Tree, Tree, Tree, Tree, Conifer]),
            (C::FruitTree, [Tree, Tree, Tree, Tree, Conifer]),
            (C::Shrub, [Shrub, Shrub, Shrub, Shrub, Conifer]),
            (C::Perennial, [Tuft, Tuft, Tuft, Broad, Tuft]),
            (C::Annual, [Tuft, Tuft, Tuft, Broad, Tuft]),
            (C::Grass, [Blades; 5]),
            (C::Climber, [Climber; 5]),
            (C::Vegetable, [Broad; 5]),
            (C::Herb, [Tuft; 5]),
            (C::Other, [Shrub; 5]),
        ] {
            let symbols = [S::Round, S::Star, S::Spiky, S::Leafy, S::Conifer];
            for (symbol, want) in symbols.into_iter().zip(want) {
                let got = plant_look(category, symbol, None, None);
                assert_eq!(got.foliage, want, "{category:?} {symbol:?}");
                assert_eq!(got.bloom, None);
            }
        }
    }

    #[test]
    fn flowers_take_the_catalogs_colour() {
        let look = plant_look(C::Shrub, S::Spiky, Some(LAVENDER), None);
        let (bloom, color) = look.bloom.unwrap();
        assert_eq!(bloom, Bloom::Spikes);
        let off = (hue(color) - hue(crate::rgba(LAVENDER))).abs();
        assert!(off < 10.0, "{off}");
        let spread = |c: Rgba| c[..3].iter().fold(0f32, |a, v| a.max(*v)) - c[1];
        assert!(spread(color) > spread(crate::rgba(LAVENDER)), "no paler");
        for (symbol, want) in [(S::Star, Bloom::Daisies), (S::Round, Bloom::Heads)] {
            let look = plant_look(C::Annual, symbol, Some(LAVENDER), None);
            assert_eq!(look.bloom.unwrap().0, want);
        }
        let fruit = plant_look(C::FruitTree, S::Round, Some(APPLE), None);
        assert_eq!(fruit.bloom.unwrap().0, Bloom::Fruit);
        // white flowers stay white
        let white = plant_look(C::Shrub, S::Round, Some(Color(255, 255, 255, 255)), None);
        assert!(close(white.bloom.unwrap().1, Color(255, 255, 255, 255)));
    }

    #[test]
    fn a_colour_the_person_chose_shows() {
        let green = |c: Rgba| c[1] > c[0] && c[1] > c[2];
        let annual = plant_look(C::Annual, S::Round, Some(LAVENDER), Some(RED));
        assert!(close(annual.bloom.unwrap().1, RED) && green(annual.leaf));
        let tree = plant_look(C::Tree, S::Round, None, Some(RED));
        assert!(close(tree.leaf, RED));
        let fruit = plant_look(C::FruitTree, S::Round, Some(APPLE), Some(RED));
        let plain = plant_look(C::FruitTree, S::Round, Some(APPLE), None);
        assert!(close(fruit.leaf, RED));
        assert_eq!(fruit.bloom, plain.bloom);
        // a see-through colour is drawn solid
        let faint = plant_look(C::Tree, S::Round, None, Some(Color(200, 20, 30, 60)));
        assert!(close(faint.leaf, RED));
    }

    #[test]
    fn leaves_are_green_unless_chosen() {
        for foliage in Foliage::ALL {
            let [r, g, b, a] = natural_leaf(foliage);
            assert!(
                foliage == Foliage::Blades || (g > r && g > b),
                "{foliage:?}"
            );
            assert_eq!(a, 1.0);
        }
    }

    #[test]
    fn proportions_stay_close() {
        for k in 0..=100 {
            let ratio = 0.25 * 16f32.powf(k as f32 / 100.0);
            let tall = proportion(2.0, 2.0 * ratio).tall();
            let off = (ratio / tall).max(tall / ratio);
            assert!(off < 1.27, "{ratio} {tall}");
        }
        assert_eq!(proportion(6.0, 0.1).tall(), 0.25);
        assert_eq!(proportion(0.1, 6.0).tall(), 4.0);
        assert_eq!(proportion(0.0, 0.0).tall(), proportion(1.0, 1.0).tall());
    }
}
