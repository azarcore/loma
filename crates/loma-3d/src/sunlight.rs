//! How the 3D garden is lit for a sun position: the light's direction, colour
//! and strength, the sky, the haze, and the soft light from all around. Plain
//! numbers (no Bevy), so it can be tested anywhere.
//!
//! Axes as in the scene: plan x is 3D x, plan y is 3D z, so the top of the
//! plan is −z and up is +y.

type Rgb = [f32; 3];

/// Direct sunlight in full day (lux), as the viewer has always used.
pub const DAY_SUN: f32 = 9_900.0;

/// How the scene is lit. Colours are sRGB.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    /// Unit vector from the garden toward the sun.
    pub dir_to_sun: [f32; 3],
    /// Direct sunlight (lux); 0 when the sun is down.
    pub sun: f32,
    pub sun_color: Rgb,
    /// Whether the sun casts shadows (only when it's up).
    pub shadows: bool,
    /// The sky overhead, and where it meets the land.
    pub zenith: Rgb,
    pub haze: Rgb,
    /// Soft light from above, from the sides and back from the ground.
    pub fill_top: Rgb,
    pub fill_side: Rgb,
    pub fill_ground: Rgb,
    /// How strong the soft light is.
    pub fill: f32,
}

/// Sky and soft light at one height of the sun.
#[derive(Clone, Copy)]
struct Look {
    sun_color: Rgb,
    zenith: Rgb,
    haze: Rgb,
    fill: [Rgb; 3],
    strength: f32,
}

/// From this height up it is full day; at `LOW` the light is at its warmest;
/// from `NIGHT` down it is night. Degrees above the horizon.
const HIGH: f32 = 25.0;
const LOW: f32 = 4.0;
const NIGHT: f32 = -8.0;

const LOW_SUN: Rgb = [1.0, 0.72, 0.45];
const DAY: Look = Look {
    sun_color: [1.0, 0.955, 0.87],
    zenith: [0.27, 0.55, 0.92],
    haze: [0.80, 0.88, 0.95],
    fill: [[0.80, 0.85, 0.92], [0.84, 0.85, 0.85], [0.52, 0.50, 0.44]],
    strength: 1_450.0,
};
/// Morning and evening: the day's soft light, coloured by the warm haze.
const DUSK: Look = Look {
    sun_color: LOW_SUN,
    zenith: [0.34, 0.47, 0.72],
    haze: [0.88, 0.72, 0.60],
    fill: [[0.74, 0.71, 0.74], [0.80, 0.71, 0.65], [0.50, 0.44, 0.37]],
    strength: 1_900.0,
};
const DARK: Look = Look {
    sun_color: LOW_SUN,
    zenith: [0.05, 0.08, 0.16],
    haze: [0.13, 0.17, 0.25],
    fill: [[0.48, 0.54, 0.68], [0.40, 0.45, 0.55], [0.24, 0.26, 0.30]],
    strength: 1_300.0,
};

/// Eases 0..1.
fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 0 at night, 1 in full day, easing in from just below the horizon to 10°.
fn daylight(altitude: f32) -> f32 {
    ease((altitude + 1.0) / 11.0)
}

/// `a` at t = 0, exactly `b` at t = 1.
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a * (1.0 - t) + b * t
}

fn blend(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [0, 1, 2].map(|c| mix(a[c], b[c], t))
}

fn look(altitude: f32) -> Look {
    let (from, to, t) = if altitude < LOW {
        (DARK, DUSK, (altitude - NIGHT) / (LOW - NIGHT))
    } else {
        (DUSK, DAY, (altitude - LOW) / (HIGH - LOW))
    };
    let t = ease(t);
    Look {
        sun_color: blend(from.sun_color, to.sun_color, t),
        zenith: blend(from.zenith, to.zenith, t),
        haze: blend(from.haze, to.haze, t),
        fill: [0, 1, 2].map(|i| blend(from.fill[i], to.fill[i], t)),
        strength: mix(from.strength, to.strength, t),
    }
}

/// The light for a sun at `bearing` (degrees clockwise from the top of the
/// plan) and `altitude` (degrees above the horizon).
pub fn light_for(bearing: f32, altitude: f32) -> Light {
    let (b, a) = (bearing.to_radians(), altitude.to_radians());
    let look = look(altitude);
    let [fill_top, fill_side, fill_ground] = look.fill;
    Light {
        dir_to_sun: [b.sin() * a.cos(), a.sin(), -b.cos() * a.cos()],
        sun: DAY_SUN * daylight(altitude),
        sun_color: look.sun_color,
        shadows: altitude > 0.0,
        zenith: look.zenith,
        haze: look.haze,
        fill_top,
        fill_side,
        fill_ground,
        fill: look.strength,
    }
}

/// The light for a garden with no location: full day, with the sun in the
/// south-west, as before there was a real sun.
pub fn default_light() -> Light {
    let len = (30.0f32 * 30.0 + 36.0 * 36.0 + 30.0 * 30.0).sqrt();
    Light {
        dir_to_sun: [-30.0 / len, 36.0 / len, 30.0 / len],
        ..light_for(0.0, 90.0)
    }
}

/// How far from the camera shadows are drawn (metres), for a camera `radius`
/// from what it looks at in a design reaching `reach` from its middle. There
/// is one shadow picture for all of it, so no further than needed.
pub fn shadow_reach(radius: f32, reach: f32) -> f32 {
    (radius + reach).min(4.0 * radius + 10.0)
}

/// Where the haze starts and where it hides everything (metres from the camera).
pub fn haze_range(radius: f32, reach: f32) -> (f32, f32) {
    // a far or very wide view is hazy itself, or the land's end would show
    let start = ((radius + reach) * 1.05 + 5.0).min(800.0);
    (start, (start * 2.5).clamp(350.0, 900.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3)
    }

    #[test]
    fn a_southern_sun_lights_from_plan_down() {
        // bearing 180: the bottom of the plan (+z), 45 degrees up
        let l = light_for(180.0, 45.0);
        assert!(
            close(
                l.dir_to_sun,
                [
                    0.0,
                    std::f32::consts::FRAC_1_SQRT_2,
                    std::f32::consts::FRAC_1_SQRT_2
                ]
            ),
            "{:?}",
            l.dir_to_sun
        );
        assert_eq!(l.sun, DAY_SUN);
        assert!(l.shadows);
    }

    #[test]
    fn a_sun_on_the_horizon_is_weak_and_level() {
        let l = light_for(90.0, 0.0);
        assert!(close(l.dir_to_sun, [1.0, 0.0, 0.0]), "{:?}", l.dir_to_sun);
        assert!(l.sun > 0.0 && l.sun < DAY_SUN / 4.0, "{}", l.sun);
    }

    #[test]
    fn night_is_dark_blue_but_you_can_see() {
        let l = light_for(0.0, -10.0);
        assert_eq!(l.sun, 0.0);
        assert!(!l.shadows);
        assert_eq!(l.fill, 1_300.0);
        assert!(l.zenith[2] > 2.0 * l.zenith[0] && l.zenith[2] > 0.1);
        assert_eq!(
            l,
            Light {
                dir_to_sun: l.dir_to_sun,
                ..light_for(0.0, -40.0)
            }
        );
    }

    #[test]
    fn a_high_sun_is_full_daylight() {
        for altitude in [25.0, 60.0, 90.0] {
            let l = light_for(200.0, altitude);
            assert_eq!(l.sun, DAY_SUN);
            assert_eq!(l.sun_color, [1.0, 0.955, 0.87]);
            assert_eq!(l.zenith, [0.27, 0.55, 0.92]);
            assert_eq!(l.haze, [0.80, 0.88, 0.95]);
            assert_eq!(l.fill_top, [0.80, 0.85, 0.92]);
            assert_eq!(l.fill_side, [0.84, 0.85, 0.85]);
            assert_eq!(l.fill_ground, [0.52, 0.50, 0.44]);
            assert_eq!(l.fill, 1450.0);
        }
    }

    #[test]
    fn a_low_sun_is_warm() {
        let l = light_for(270.0, 4.0);
        let [r, g, b] = l.sun_color;
        assert!(r >= g + 0.2 && g >= b + 0.2, "{:?}", l.sun_color);
        assert!(l.haze[0] > l.haze[2], "{:?}", l.haze);
        assert_eq!(l.fill, 1_900.0);
    }

    #[test]
    fn light_never_jumps() {
        let colours = |l: Light| {
            [
                l.sun_color,
                l.zenith,
                l.haze,
                l.fill_top,
                l.fill_side,
                l.fill_ground,
            ]
            .concat()
        };
        for step in -150..900 {
            let at = |s: i32| light_for(120.0, s as f32 / 10.0);
            let (a, b) = (at(step), at(step + 1));
            let most = (colours(a).iter().zip(colours(b)))
                .map(|(x, y)| (x - y).abs())
                .fold(0.0, f32::max);
            assert!(most <= 0.02, "{step} {most}");
            assert!((a.sun - b.sun).abs() <= 0.03 * DAY_SUN, "{step}");
            assert!((a.fill - b.fill).abs() <= 0.03 * 1450.0, "{step}");
        }
    }

    #[test]
    fn shadows_reach_all_you_look_at() {
        assert_eq!(shadow_reach(30.0, 12.0), 42.0);
        // close up on a corner of a large plot: what is near stays sharp
        assert_eq!(shadow_reach(5.0, 140.0), 30.0);
        assert!(shadow_reach(1.0, 0.0) > 0.0);
    }

    #[test]
    fn haze_always_hides_where_the_land_ends() {
        for (radius, reach) in [(400.0, 700.0), (400.0, 5_000.0), (50.0, 1_000.0)] {
            let (start, end) = haze_range(radius, reach);
            assert!(
                start < end && end <= 900.0,
                "{radius} {reach}: {start} {end}"
            );
        }
    }

    #[test]
    fn haze_starts_behind_the_garden() {
        for radius in [2.0, 10.0, 60.0, 200.0, 400.0] {
            for reach in [2.0, 10.0, 50.0, 150.0] {
                let (start, end) = haze_range(radius, reach);
                assert!(start > radius + reach, "{radius} {reach}: {start}");
                assert!(
                    end >= start + 100.0 && end <= 900.0,
                    "{radius} {reach}: {end}"
                );
            }
        }
    }

    #[test]
    fn the_default_light_is_the_old_south_west_sun() {
        let d = default_light();
        let len = (30.0f32 * 30.0 + 36.0 * 36.0 + 30.0 * 30.0).sqrt();
        assert!(
            close(d.dir_to_sun, [-30.0 / len, 36.0 / len, 30.0 / len]),
            "{:?}",
            d.dir_to_sun
        );
        let noon = light_for(0.0, 60.0);
        assert_eq!(
            d,
            Light {
                dir_to_sun: d.dir_to_sun,
                ..noon
            }
        );
    }
}
