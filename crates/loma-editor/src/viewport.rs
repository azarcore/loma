//! Mapping between world millimetres and screen pixels.

use kurbo::{Point, Rect, Vec2};

/// What part of the garden is on screen. `scale` is screen px per mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub center: Point,
    pub scale: f64,
    pub width: f64,
    pub height: f64,
}

impl Viewport {
    pub const MIN_SCALE: f64 = 0.005;
    pub const MAX_SCALE: f64 = 5.0;
    pub const DEFAULT_SCALE: f64 = 0.05;

    pub fn new(width: f64, height: f64) -> Viewport {
        Viewport {
            center: Point::ZERO,
            scale: Self::DEFAULT_SCALE,
            width,
            height,
        }
    }

    pub fn resize(&mut self, width: f64, height: f64) {
        if width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0 {
            self.width = width;
            self.height = height;
        }
    }

    fn half(&self) -> Vec2 {
        Vec2::new(self.width / 2.0, self.height / 2.0)
    }

    pub fn world_to_screen(&self, p: Point) -> Point {
        ((p - self.center) * self.scale + self.half()).to_point()
    }

    pub fn screen_to_world(&self, s: Point) -> Point {
        self.center + (s.to_vec2() - self.half()) / self.scale
    }

    /// Zoom by `factor`, keeping the world point under `screen` in place.
    pub fn zoom_at(&mut self, screen: Point, factor: f64) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let anchor = self.screen_to_world(screen);
        self.scale = (self.scale * factor).clamp(Self::MIN_SCALE, Self::MAX_SCALE);
        // keep `anchor` under `screen`
        self.center = anchor - (screen.to_vec2() - self.half()) / self.scale;
    }

    /// Move the view so content follows a pointer drag of `screen_delta` px.
    pub fn pan_by(&mut self, screen_delta: Vec2) {
        self.center -= screen_delta / self.scale;
    }

    /// The whole canvas, px.
    pub fn area(&self) -> Rect {
        Rect::new(0.0, 0.0, self.width, self.height)
    }

    /// Show the whole of `world` with `margin_px` around it.
    /// A zero-area rect only recentres.
    pub fn fit(&mut self, world: Rect, margin_px: f64) {
        self.fit_in(world, self.area(), margin_px);
    }

    /// Show the whole of `world` in the `free` part of the canvas (px), with
    /// `margin_px` around it, or less where there is little room.
    pub fn fit_in(&mut self, world: Rect, free: Rect, margin_px: f64) {
        let (w, h) = (world.width(), world.height());
        if w > 0.0 && h > 0.0 {
            let margin_px = margin_px.min(free.width().min(free.height()) / 10.0);
            let avail_w = (free.width() - 2.0 * margin_px).max(1.0);
            let avail_h = (free.height() - 2.0 * margin_px).max(1.0);
            self.scale = (avail_w / w)
                .min(avail_h / h)
                .clamp(Self::MIN_SCALE, Self::MAX_SCALE);
        }
        self.center = world.center() - (free.center().to_vec2() - self.half()) / self.scale;
    }

    pub fn px_to_mm(&self, px: f64) -> f64 {
        px / self.scale
    }

    /// SVG transform taking world mm to screen px.
    pub fn svg_transform(&self) -> String {
        let t = self.half() - self.center.to_vec2() * self.scale;
        format!("matrix({} 0 0 {} {} {})", self.scale, self.scale, t.x, t.y)
    }
}

/// The least room worth fitting a plan into, px: beside panels, and above a
/// sheet on a small phone, where that is all there is.
const MIN_FREE_WIDTH_PX: f64 = 160.0;
const MIN_FREE_HEIGHT_PX: f64 = 80.0;

/// The part of `plan` that `panels` leave free: beside a panel at a side, above
/// a sheet across the bottom. When that is hardly anything, the biggest panel
/// is looked past.
pub fn free_area(plan: Rect, panels: &[Rect]) -> Rect {
    let mut panels: Vec<Rect> = panels
        .iter()
        .map(|p| p.intersect(plan))
        .filter(|p| p.width() > 0.0 && p.height() > 0.0)
        .collect();
    panels.sort_by(|a, b| a.area().total_cmp(&b.area()));
    loop {
        let mut free = plan;
        for panel in &panels {
            if panel.width() >= 0.9 * plan.width() {
                free.y1 = free.y1.min(panel.y0);
            } else if panel.center().x > plan.center().x {
                free.x1 = free.x1.min(panel.x0);
            } else {
                free.x0 = free.x0.max(panel.x1);
            }
        }
        let room =
            free.x1 - free.x0 >= MIN_FREE_WIDTH_PX && free.y1 - free.y0 >= MIN_FREE_HEIGHT_PX;
        if room || panels.pop().is_none() {
            return free;
        }
    }
}

/// How far to move the drawing, px, so that `seen` lies in the `free` part of
/// the canvas with `margin` around it: just enough, and not at all when it
/// does. What is too big for that stays while it fills half the free part.
pub fn reveal(seen: Rect, free: Rect, margin: f64) -> Vec2 {
    let along = |(from, to): (f64, f64), (start, end): (f64, f64)| {
        let (from, to) = (from - margin, to + margin);
        let room = end - start;
        if to - from <= room {
            (start - from).max(0.0) + (end - to).min(0.0)
        } else if to.min(end) - from.max(start) >= room / 2.0 {
            0.0
        } else if from > start {
            start - from
        } else {
            end - to
        }
    };
    Vec2::new(
        along((seen.x0, seen.x1), (free.x0, free.x1)),
        along((seen.y0, seen.y1), (free.y0, free.y1)),
    )
}

/// A "nice" scale-bar length (mm) that is at most `max_px` wide on screen,
/// from 1 mm (¼ inch) when zoomed right in to 100 m (500 ft) when zoomed out.
pub fn scale_bar_length(scale: f64, units: loma_core::units::UnitSystem, max_px: f64) -> f64 {
    use loma_core::units::UnitSystem;
    let steps: &[f64] = match units {
        UnitSystem::Metric => &[
            1., 2., 5., 10., 20., 50., 100., 200., 500., 1000., 2000., 5000., 10_000., 20_000.,
            50_000., 100_000.,
        ],
        UnitSystem::Imperial => &[
            6.35, 12.7, 25.4, 50.8, 152.4, 304.8, 609.6, 1524., 3048., 6096., 15_240., 30_480.,
            60_960., 152_400.,
        ],
    };
    steps
        .iter()
        .rev()
        .copied()
        .find(|mm| mm * scale <= max_px)
        .unwrap_or(steps[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_bar_fits_at_every_zoom() {
        use loma_core::units::UnitSystem::{Imperial, Metric};
        for units in [Metric, Imperial] {
            for scale in [
                Viewport::MIN_SCALE,
                Viewport::DEFAULT_SCALE,
                1.0,
                Viewport::MAX_SCALE,
            ] {
                let mm = scale_bar_length(scale, units, 130.0);
                let px = mm * scale;
                assert!(px <= 130.0, "{units:?} at {scale}: {px} px");
                assert!(px >= 20.0, "{units:?} at {scale}: only {px} px");
            }
        }
        // the usual view is unchanged: 2 m across 100 px
        assert_eq!(
            scale_bar_length(Viewport::DEFAULT_SCALE, Metric, 130.0),
            2000.0
        );
    }

    #[test]
    fn maps_world_to_screen_and_back() {
        let v = Viewport::new(1000., 500.);
        assert_eq!(v.world_to_screen(Point::ZERO), Point::new(500., 250.));
        assert_eq!(
            v.world_to_screen(Point::new(2000., 1000.)),
            Point::new(600., 300.)
        );
        let p = Point::new(1234.5, -678.);
        let back = v.screen_to_world(v.world_to_screen(p));
        assert!((back - p).hypot() < 1e-9);
    }

    #[test]
    fn zoom_keeps_point_under_cursor() {
        let mut v = Viewport::new(1000., 500.);
        v.zoom_at(Point::new(600., 300.), 2.0);
        assert!((v.scale - 0.1).abs() < 1e-12);
        assert!(
            (v.world_to_screen(Point::new(2000., 1000.)) - Point::new(600., 300.)).hypot() < 1e-9
        );
        v.zoom_at(Point::new(0., 0.), 1e9);
        assert_eq!(v.scale, Viewport::MAX_SCALE);
        v.zoom_at(Point::new(0., 0.), 0.0);
        assert_eq!(v.scale, Viewport::MAX_SCALE); // non-positive factor ignored
    }

    #[test]
    fn pan_moves_content_with_pointer() {
        let mut v = Viewport::new(1000., 500.);
        v.pan_by(Vec2::new(100., 0.));
        assert_eq!(v.world_to_screen(Point::ZERO), Point::new(600., 250.));
    }

    #[test]
    fn fit_shows_whole_rect() {
        let mut v = Viewport::new(1000., 500.);
        v.fit(Rect::new(0., 0., 20_000., 10_000.), 50.);
        assert!((v.scale - 0.04).abs() < 1e-12);
        assert_eq!(v.center, Point::new(10_000., 5000.));
        v.fit(Rect::new(7., 7., 7., 7.), 50.);
        assert_eq!(v.center, Point::new(7., 7.));
        assert!((v.scale - 0.04).abs() < 1e-12);
    }

    #[test]
    fn svg_transform_and_px_to_mm() {
        let v = Viewport::new(1000., 500.);
        assert_eq!(v.svg_transform(), "matrix(0.05 0 0 0.05 500 250)");
        assert!((v.px_to_mm(8.) - 160.).abs() < 1e-9);
    }

    #[test]
    fn fits_into_the_free_part() {
        let mut v = Viewport::new(1000., 500.);
        let free = Rect::new(0., 0., 700., 500.);
        v.fit_in(Rect::new(0., 0., 10_000., 4_000.), free, 40.);
        let a = v.world_to_screen(Point::ZERO);
        let b = v.world_to_screen(Point::new(10_000., 4_000.));
        assert!(
            (a.x - 40.).abs() < 1e-6 && (b.x - 660.).abs() < 1e-6,
            "{a} {b}"
        );
        assert!(((a.y + b.y) / 2. - 250.).abs() < 1e-6, "{a} {b}");
    }

    #[test]
    fn panels_leave_the_rest_free() {
        let plan = Rect::new(0., 0., 1000., 700.);
        let right = Rect::new(712., 0., 1000., 500.);
        let left = Rect::new(0., 0., 268., 700.);
        let sheet = Rect::new(0., 350., 1000., 700.);
        assert_eq!(free_area(plan, &[]), plan);
        assert_eq!(
            free_area(plan, &[right, left]),
            Rect::new(268., 0., 712., 700.)
        );
        assert_eq!(free_area(plan, &[sheet]), Rect::new(0., 0., 1000., 350.));
        // the strip a sheet leaves on a small phone is still used
        let phone = Rect::new(0., 0., 320., 367.);
        let sheet = Rect::new(0., 90., 320., 367.);
        assert_eq!(free_area(phone, &[sheet]), Rect::new(0., 0., 320., 90.));
        // hardly anything left: use the whole plan
        assert_eq!(free_area(plan, &[Rect::new(0., 70., 1000., 700.)]), plan);
        let wide = Rect::new(150., 0., 1000., 700.);
        assert_eq!(free_area(plan, &[wide]), plan);
        // two panels leave too little: look past the bigger one only
        let bigger = Rect::new(560., 0., 1000., 700.);
        let smaller = Rect::new(0., 0., 420., 700.);
        assert_eq!(
            free_area(plan, &[bigger, smaller]),
            Rect::new(420., 0., 1000., 700.)
        );
    }

    #[test]
    fn reveal_slides_just_enough() {
        let free = Rect::new(0., 0., 800., 700.);
        let r = |x0, y0, x1, y1| reveal(Rect::new(x0, y0, x1, y1), free, 12.);
        assert_eq!(r(100., 100., 300., 300.), Vec2::ZERO); // in view already
        assert_eq!(r(700., 100., 900., 300.), Vec2::new(-112., 0.)); // under a side panel
        assert_eq!(r(100., 650., 200., 750.), Vec2::new(0., -62.)); // under a sheet
        assert_eq!(r(795., 100., 799., 300.), Vec2::new(-11., 0.)); // the margin counts
        // under a panel at the left
        let right = Rect::new(268., 0., 1000., 700.);
        let under = Rect::new(200., 100., 400., 300.);
        assert_eq!(reveal(under, right, 12.), Vec2::new(80., 0.));
    }

    #[test]
    fn reveal_leaves_big_things_that_show_enough() {
        let free = Rect::new(0., 0., 800., 700.);
        let r = |x0, x1| reveal(Rect::new(x0, 100., x1, 300.), free, 12.).x;
        assert_eq!(r(100., 1100.), 0.); // 700 of the 800 px show it
        assert_eq!(r(600., 1600.), -588.); // only 200 do: its near side comes in
        assert_eq!(r(-900., 100.), 688.); // the same from the other side
    }

    #[test]
    fn a_small_free_part_has_a_small_margin() {
        let mut v = Viewport::new(320., 367.);
        let free = Rect::new(0., 0., 320., 90.);
        v.fit_in(Rect::new(0., 0., 10_000., 6_000.), free, 40.);
        let top = v.world_to_screen(Point::ZERO).y;
        let bottom = v.world_to_screen(Point::new(0., 6_000.)).y;
        assert!(top >= 0. && bottom <= 90., "{top} {bottom}");
        assert!(bottom - top > 70., "{top} {bottom}");
    }
}
