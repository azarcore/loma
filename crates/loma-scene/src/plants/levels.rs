//! Which plants get how many leaves.

use super::look::PlantLook;
use super::shapes::{Level, most_bloom_triangles, most_triangles};

/// A plant keeps its level until it is this much past the border.
const SLACK: f32 = 1.15;

/// Plants this tall in the picture, as a share of its height, get half of
/// their leaves, and all of them.
const HALF_FROM: f32 = 0.03;
const FULL_FROM: f32 = 0.12;

/// The most triangles a plant takes at a level.
fn cost(look: &PlantLook, level: Level) -> u32 {
    let bloom = look.bloom.map_or(0, |_| most_bloom_triangles(level));
    most_triangles(look.foliage, level) + bloom
}

/// The level for a plant that looks this tall, budget aside.
fn wanted(size: f32) -> Level {
    match size {
        s if s >= FULL_FROM => Level::Full,
        s if s >= HALF_FROM => Level::Half,
        _ => Level::Low,
    }
}

/// One level per plant. `sizes` is how tall each looks, as a share of the
/// picture's height; `before` is what is on show, or empty. The plants that
/// look largest get their leaves first, and those alike get alike, while all together stay within
/// `budget` triangles. None is left out, even if that takes more.
pub fn choose_levels(
    looks: &[PlantLook],
    sizes: &[f32],
    before: &[Level],
    budget: u32,
) -> Vec<Level> {
    let before = Some(before).filter(|b| b.len() == looks.len());
    let mut levels = vec![Level::Low; looks.len()];
    let mut left = i64::from(budget);
    let mut wishes = vec![];
    for (i, (look, size)) in looks.iter().zip(sizes).enumerate() {
        left -= i64::from(cost(look, Level::Low));
        let size = size.max(0.0); // not a number counts as 0
        let now = before.map(|b| b[i]);
        let want = now.map_or(wanted(size), |now| {
            now.clamp(wanted(size / SLACK), wanted(size * SLACK))
        });
        // all leaves count as much as half of them on a plant a quarter as
        // large, so plants alike get half before any gets all
        for (level, share) in [(Level::Half, 1.0), (Level::Full, HALF_FROM / FULL_FROM)] {
            if want >= level {
                // whoever has them keeps them against one about as large
                let has = now.is_some_and(|now| now >= level);
                let slack = if has { SLACK } else { 1.0 };
                wishes.push((size * share * slack, i, level));
            }
        }
    }
    wishes.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    for (_, i, level) in wishes {
        let more = i64::from(cost(&looks[i], level)) - i64::from(cost(&looks[i], levels[i]));
        if more <= left {
            left -= more;
            levels[i] = level;
        }
    }
    levels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plants::{Bloom, Foliage};
    use Level::{Full, Half, Low};

    fn many(foliage: Foliage, n: usize) -> Vec<PlantLook> {
        let look = PlantLook {
            foliage,
            leaf: [1.0; 4],
            bloom: None,
        };
        vec![look; n]
    }

    fn total(looks: &[PlantLook], levels: &[Level]) -> u32 {
        looks.iter().zip(levels).map(|(l, at)| cost(l, *at)).sum()
    }

    #[test]
    fn near_plants_get_the_leaves() {
        let trees = many(Foliage::Tree, 3);
        let got = choose_levels(&trees, &[0.06, 0.5, 0.01], &[], 1_500_000);
        assert_eq!(got, [Half, Full, Low]);
    }

    #[test]
    fn the_budget_holds() {
        let mut trees = many(Foliage::Tree, 500);
        for budget in [1_500_000, 300_000] {
            let got = choose_levels(&trees, &[0.5; 500], &[], budget);
            assert!(total(&trees, &got) <= budget);
            assert!(got.contains(&Half));
            // the larger ones come first
            let mut sizes = vec![0.2; 500];
            sizes[321] = 0.9;
            assert_eq!(choose_levels(&trees, &sizes, &[], budget)[321], Full);
        }
        // where Full doesn't fit, Half may
        trees.truncate(1);
        assert_eq!(choose_levels(&trees, &[0.5], &[], 6_000), [Half]);
    }

    #[test]
    fn flowers_count() {
        let mut look = many(Foliage::Shrub, 1);
        let bare = cost(&look[0], Full);
        look[0].bloom = Some((Bloom::Heads, [1.0; 4]));
        assert!(cost(&look[0], Full) > bare);
    }

    #[test]
    fn no_plant_is_left_out() {
        let shrubs = many(Foliage::Shrub, 2_000);
        let got = choose_levels(&shrubs, &[0.5; 2_000], &[], 300_000);
        assert_eq!(got, vec![Low; 2_000]);
        assert!(choose_levels(&[], &[], &[], 300_000).is_empty());
    }

    #[test]
    fn levels_dont_flicker() {
        let tree = many(Foliage::Tree, 1);
        for border in [0.12, 0.03] {
            let mut at = choose_levels(&tree, &[border * 1.1], &[], 1_500_000);
            let mut changes = 0;
            for k in 0..50 {
                let size = border * if k % 2 == 0 { 0.9 } else { 1.1 };
                let next = choose_levels(&tree, &[size], &at, 1_500_000);
                changes += i32::from(next != at);
                at = next;
            }
            assert!(changes <= 1, "{changes}");
        }
        // far past the border it does change
        let next = choose_levels(&tree, &[0.01], &[Full], 1_500_000);
        assert_eq!(next, [Low]);
    }

    #[test]
    fn plants_dont_take_turns_at_the_budgets_edge() {
        // two alike, with all leaves for one: whoever has them keeps them
        let trees = many(Foliage::Tree, 2);
        let budget = 21_000;
        let first = choose_levels(&trees, &[0.50, 0.49], &[], budget);
        assert_eq!(first, [Full, Half]);
        let then = choose_levels(&trees, &[0.49, 0.50], &first, budget);
        assert_eq!(then, first);
        let later = choose_levels(&trees, &[0.49, 0.80], &first, budget);
        assert_eq!(later, [Half, Full]);
    }

    #[test]
    fn plants_alike_look_alike() {
        // none is nearly bare beside a full one if all could have half
        let trees = many(Foliage::Tree, 40);
        let sizes: Vec<f32> = (0..40).map(|i| 0.15 + 0.01 * i as f32).collect();
        for budget in [200_000, 300_000] {
            let got = choose_levels(&trees, &sizes, &[], budget);
            assert!(total(&trees, &got) <= budget);
            assert!(!got.contains(&Low), "{budget} {got:?}");
        }
        assert!(choose_levels(&trees, &sizes, &[], 300_000).contains(&Full));
    }

    #[test]
    fn odd_sizes_are_fine() {
        let trees = many(Foliage::Tree, 3);
        let sizes = [f32::NAN, f32::INFINITY, 0.0];
        assert_eq!(
            choose_levels(&trees, &sizes, &[], 1_500_000),
            [Low, Full, Low]
        );
        // levels of another design don't matter
        assert_eq!(choose_levels(&trees, &sizes, &[Full], 1_500_000)[0], Low);
    }
}
