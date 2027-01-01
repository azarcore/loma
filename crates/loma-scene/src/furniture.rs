//! Furniture from simple parts. Every measure is a share of the piece's own
//! size, with a real-life limit, so any size a person types gives a whole piece.

use loma_core::model::{Object, ObjectKind};
use loma_editor::catalog::{FurnitureSymbol, furniture_def};

use crate::house::{FLOOR_M, FURNITURE_COLOR};
use crate::parts::{Parts, Stuff};
use crate::{MeshData, Rgba, rgba};
use Stuff::{Fabric, Metal, Painted, Timber};

pub(crate) const fn grey(r: u8, g: u8, b: u8) -> Rgba {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
}
pub(crate) const OAK: Rgba = grey(176, 128, 84);
const WALNUT: Rgba = grey(112, 80, 56);
pub(crate) const PAINT: Rgba = grey(238, 236, 230);
const CLOTH: Rgba = grey(112, 126, 134);
const LINEN: Rgba = grey(238, 235, 228);
const BLANKET: Rgba = grey(146, 164, 172);
pub(crate) const STEEL: Rgba = grey(188, 192, 194);
const DARK: Rgba = grey(40, 42, 44);
const WORKTOP: Rgba = grey(84, 84, 82);
const CHINA: Rgba = grey(246, 247, 247);
const BOOKS: [Rgba; 5] = [
    grey(150, 70, 54),
    grey(58, 84, 106),
    grey(196, 178, 140),
    grey(86, 104, 78),
    grey(60, 56, 60),
];

/// How many of something fit: one for about every `each` metres.
pub(crate) fn about(length: f64, each: f64, most: usize) -> usize {
    (length / each).round().clamp(1.0, most as f64) as usize
}

/// A colour a little darker.
pub(crate) fn darker([r, g, b, a]: Rgba) -> Rgba {
    [r * 0.86, g * 0.86, b * 0.86, a]
}

/// One piece being built: its parts, its size, and half its width and depth.
struct Piece {
    p: Parts,
    w: f64,
    d: f64,
    h: f64,
    x: f64,
    z: f64,
}

/// Where the fronts of a cupboard are and what they look like.
struct Fronts {
    stuff: Stuff,
    color: Rgba,
    columns: usize,
    rows: usize,
    /// Handles stand upright, as on a wardrobe.
    upright: bool,
}

impl Piece {
    fn block(&mut self, s: Stuff, c: Rgba, x: [f64; 2], y: [f64; 2], z: [f64; 2], round: f64) {
        self.p.block(s, c, x, y, z, round);
    }

    /// The smaller of its width and depth.
    fn small(&self) -> f64 {
        self.w.min(self.d)
    }

    fn legs(&mut self, s: Stuff, c: Rgba, top: f64, thick: f64, inset: f64) {
        for sx in [-1.0, 1.0] {
            for sz in [-1.0, 1.0] {
                let (x, z) = (sx * (self.x - inset), sz * (self.z - inset));
                let (x, z) = ([x, x - sx * thick], [z, z - sz * thick]);
                self.block(s, c, x, [0.0, top], z, 0.006);
            }
        }
    }

    fn sofa(&mut self, main: Rgba, seats: Option<usize>) {
        let (w, d, h, x, z) = (self.w, self.d, self.h, self.x, self.z);
        let foot = (0.16 * h).min(0.13);
        let arm = (0.12 * w).min(0.22);
        let back = (0.25 * d).min(0.24);
        let soft = 0.06;
        self.legs(Timber, WALNUT, foot, (0.1 * self.small()).min(0.05), 0.0);
        self.block(Fabric, main, [-x, x], [foot * 0.9, 0.38 * h], [-z, z], 0.03);
        self.block(
            Fabric,
            main,
            [-x, x],
            [foot, 0.94 * h],
            [-z, back - z],
            soft,
        );
        for s in [-1.0, 1.0] {
            let side = [s * x, s * (x - arm)];
            self.block(Fabric, main, side, [foot, 0.74 * h], [-z, z], soft);
        }
        let inner = w - 2.0 * arm;
        let n = seats.unwrap_or_else(|| about(inner, 0.65, 30));
        let each = inner / n as f64;
        for i in 0..n {
            let a = arm - x + each * i as f64;
            let seat = [a + 0.01 * each, a + 0.99 * each];
            let pillow = [a + 0.04 * each, a + 0.96 * each];
            self.block(
                Fabric,
                main,
                seat,
                [0.36 * h, 0.56 * h],
                [back - z, z],
                soft,
            );
            let leans = [0.85 * back - z, 1.7 * back - z];
            self.block(Fabric, darker(main), pillow, [0.55 * h, h], leans, 0.07);
        }
    }

    fn chair(&mut self, cover: Rgba) {
        let (h, x, z) = (self.h, self.x, self.z);
        let leg = (0.1 * self.small()).min(0.04);
        self.legs(Timber, OAK, 0.5 * h, leg, 0.0);
        // a little in from the wood at its corners
        let (sx, sz) = (0.98 * x, 0.98 * z);
        let high = [0.47 * h, 0.55 * h];
        self.block(Fabric, cover, [-sx, sx], high, [-sz, sz], 0.02);
        for s in [-1.0, 1.0] {
            let post = [s * x, s * (x - leg)];
            self.block(Timber, OAK, post, [0.48 * h, h], [-z, leg - z], 0.006);
        }
        let between = [leg * 0.5 - x, x - leg * 0.5];
        let boards = [0.15 * leg - z, 0.85 * leg - z];
        self.block(Fabric, cover, between, [0.66 * h, 0.96 * h], boards, 0.01);
    }

    fn office_chair(&mut self, cover: Rgba) {
        let (w, d, h, x, z) = (self.w, self.d, self.h, self.x, self.z);
        let bar = (0.05 * self.small()).min(0.03);
        let foot = [0.01 * h, 0.07 * h];
        self.block(Metal, DARK, [-x, x], foot, [-bar, bar], 0.01);
        self.block(Metal, DARK, [-bar, bar], foot, [-z, z], 0.01);
        self.p
            .post(Metal, DARK, [0.0; 2], [0.05 * h, 0.44 * h], [bar; 2]);
        let seat = ([-0.42 * w, 0.42 * w], [-0.36 * d, 0.42 * d]);
        self.block(Fabric, cover, seat.0, [0.43 * h, 0.53 * h], seat.1, 0.04);
        let back = [-0.47 * d, -0.37 * d];
        self.block(
            Fabric,
            cover,
            [-0.38 * w, 0.38 * w],
            [0.6 * h, h],
            back,
            0.035,
        );
        // up inside the back
        let inside = [-0.45 * d, -0.39 * d];
        self.block(Metal, DARK, [-bar, bar], [0.45 * h, 0.7 * h], inside, 0.0);
    }

    fn table(&mut self, wood: Rgba) {
        let (h, x, z) = (self.h, self.x, self.z);
        let top = (0.08 * h).min(0.035);
        let inset = 0.05 * self.small();
        let leg = (0.14 * self.small()).min(0.065);
        self.block(Timber, wood, [-x, x], [h - top, h], [-z, z], 0.008);
        self.legs(Timber, wood, h - top, leg, inset);
        let rail = [0.84 * h, h - 0.5 * top];
        let i = inset + 0.2 * leg;
        self.block(
            Timber,
            darker(wood),
            [i - x, x - i],
            rail,
            [i - z, z - i],
            0.0,
        );
    }

    fn round_table(&mut self, wood: Rgba) {
        let (h, x, z) = (self.h, self.x, self.z);
        let top = (0.08 * h).min(0.035);
        let post = (0.09 * self.small()).min(0.06);
        self.p.post(Timber, wood, [0.0; 2], [h - top, h], [x, z]);
        self.p
            .post(Timber, wood, [0.0; 2], [0.5 * top, h - top], [post; 2]);
        let foot = [0.45 * x, 0.45 * z];
        self.p
            .post(Timber, darker(wood), [0.0; 2], [0.0, top], foot);
    }

    fn bed(&mut self, blanket: Rgba) {
        let (w, d, h, x, z) = (self.w, self.d, self.h, self.x, self.z);
        self.legs(
            Timber,
            WALNUT,
            0.25 * h,
            (0.08 * self.small()).min(0.06),
            0.0,
        );
        self.block(Timber, OAK, [-x, x], [0.24 * h, 0.52 * h], [-z, z], 0.015);
        let board = (0.03 * d).min(0.05);
        let head = h + (0.8 * h).min(0.42);
        self.block(
            Timber,
            OAK,
            [-x, x],
            [0.24 * h, head],
            [-z, board - z],
            0.015,
        );
        let inset = 0.02 * self.small();
        let (from, soft) = (board - z, 0.06);
        let inside = [inset - x, x - inset];
        self.block(
            Fabric,
            LINEN,
            inside,
            [0.48 * h, 0.92 * h],
            [from, z - inset],
            soft,
        );
        let over = [0.004 * w - x, x - 0.004 * w];
        self.block(
            Fabric,
            blanket,
            over,
            [0.56 * h, 0.985 * h],
            [0.34 * d - z, z],
            soft,
        );
        let fold = [0.28 * d - z, 0.38 * d - z];
        self.block(Fabric, LINEN, [-x, x], [0.6 * h, h], fold, soft);
        // as many pillows as on the plan
        let n = if w >= 1.2 { 2 } else { 1 };
        let each = (w - 2.0 * inset) / f64::from(n);
        for i in 0..n {
            let a = inset - x + each * f64::from(i);
            let pillow = [a + 0.06 * each, a + 0.94 * each];
            let top = h + (0.2 * h).min(0.1);
            let lies = [from + 0.01 * d, 0.25 * d - z];
            self.block(Fabric, LINEN, pillow, [0.84 * h, top], lies, 0.07);
        }
    }

    /// The box of a cupboard from the floor to `top`, with doors or drawers
    /// in front, and behind too if `both`.
    fn cupboard(&mut self, top: f64, f: &Fronts, both: bool) {
        let (w, d, x, z) = (self.w, self.d, self.x, self.z);
        let plinth = (0.1 * top).min(0.08);
        let (thick, handle) = ((0.06 * d).min(0.02), (0.05 * d).min(0.025));
        let front = z - thick - handle;
        let behind = if both { -front } else { -z };
        let low = [0.02 * w - x, x - 0.02 * w];
        let recess = (0.08 * d).min(0.04);
        let low_z = [if both { behind + recess } else { behind }, front - recess];
        self.block(Painted, DARK, low, [0.0, plinth], low_z, 0.0);
        let body = darker(f.color);
        self.block(f.stuff, body, [-x, x], [plinth, top], [behind, front], 0.0);
        let (cw, rh) = (w / f.columns as f64, (top - plinth) / f.rows as f64);
        let gap = 0.004_f64.min(0.02 * cw).min(0.02 * rh);
        let sides: &[f64] = if both { &[1.0, -1.0] } else { &[1.0] };
        for s in sides {
            for c in 0..f.columns {
                for r in 0..f.rows {
                    let (a, y) = (cw * c as f64 - x, plinth + rh * r as f64);
                    let door = ([a + gap, a + cw - gap], [y + gap, y + rh - gap]);
                    let at = [s * front, s * (front + thick)];
                    self.block(f.stuff, f.color, door.0, door.1, at, 0.004);
                    let at = [s * (front + thick), s * z];
                    let (hx, hy) = if f.upright {
                        // pairs of doors open away from each other
                        let k = if c % 2 == 0 { 0.9 } else { 0.1 };
                        let middle = a + cw * k;
                        let half = (0.02 * cw).min(0.006);
                        (
                            [middle - half, middle + half],
                            [y + 0.42 * rh, y + 0.56 * rh],
                        )
                    } else {
                        let under = y + rh - (0.2 * rh).min(0.08);
                        let high = (0.05 * rh).min(0.014);
                        ([a + 0.3 * cw, a + 0.7 * cw], [under - high, under])
                    };
                    self.block(Metal, STEEL, hx, hy, at, 0.0);
                }
            }
        }
    }

    /// A kitchen cupboard with a worktop.
    fn kitchen(&mut self, f: &Fronts, both: bool) {
        let (h, x, z) = (self.h, self.x, self.z);
        let top = h - (0.08 * h).min(0.04);
        self.cupboard(top, f, both);
        self.block(Painted, WORKTOP, [-x, x], [top, h], [-z, z], 0.004);
    }

    /// A tap `high` above `y`, its spout `reach` long towards (`sx`, `sz`).
    fn tap(&mut self, at: [f64; 2], y: f64, high: f64, reach: [f64; 2]) {
        let r = (0.06 * high).min(0.012).min(0.03 * self.small());
        self.p.post(Metal, STEEL, at, [y, y + high], [r; 2]);
        let over = |i: usize| {
            let end = at[i] + reach[i];
            [at[i].min(end) - r, at[i].max(end) + r]
        };
        let spout = [y + high - 2.0 * r, y + high];
        self.block(Metal, STEEL, over(0), spout, over(1), 0.003);
    }

    fn sink(&mut self) {
        let (w, d, h, x, z) = (self.w, self.d, self.h, self.x, self.z);
        let m = self.small();
        // the bowl is where the plan draws it
        let bowl = [0.1 * m - x, 0.1 * w];
        let deep = [0.16 * d - z, z - 0.12 * d];
        let edge = 0.03 * m;
        let rim = (
            [bowl[0] - edge, bowl[1] + edge],
            [deep[0] - edge, deep[1] + edge],
        );
        self.block(Metal, STEEL, rim.0, [h - 0.002, h + 0.005], rim.1, 0.0);
        self.block(
            Metal,
            darker(darker(STEEL)),
            bowl,
            [h, h + 0.007],
            deep,
            0.0,
        );
        let high = (0.35 * h).min(0.3);
        let middle = (bowl[0] + bowl[1]) / 2.0;
        self.tap([middle, 0.06 * d - z], h, high, [0.0, 0.35 * d]);
    }

    fn cooker(&mut self) {
        let (w, d, h) = (self.w, self.d, self.h);
        let plate = ([-0.46 * w, 0.46 * w], [-0.46 * d, 0.46 * d]);
        self.block(Metal, DARK, plate.0, [h - 0.002, h + 0.006], plate.1, 0.0);
        // the rings are where the plan draws them
        let r = 0.17 * self.small();
        for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            let at = [a * w / 4.0, b * d / 4.0];
            self.p.post(Metal, WORKTOP, at, [h, h + 0.009], [r; 2]);
        }
    }

    fn fridge(&mut self, main: Rgba) {
        let (w, d, h, x, z) = (self.w, self.d, self.h, self.x, self.z);
        let (door, handle) = ((0.1 * d).min(0.05), (0.06 * d).min(0.035));
        let front = z - door - handle;
        self.block(
            Metal,
            darker(main),
            [-x, x],
            [0.02 * h, h],
            [-z, front],
            0.01,
        );
        self.block(
            Metal,
            DARK,
            [-0.9 * x, 0.9 * x],
            [0.0, 0.03 * h],
            [-0.9 * z, 0.8 * front],
            0.0,
        );
        for (y, grip) in [([0.03, 0.376], [0.22, 0.35]), ([0.384, 1.0], [0.41, 0.6])] {
            let up = |y: [f64; 2]| y.map(|v| v * h);
            self.block(Metal, main, [-x, x], up(y), [front, front + door], 0.012);
            let bar = [0.08 * w - x, 0.11 * w - x];
            self.block(Metal, DARK, bar, up(grip), [front + door, z], 0.004);
        }
    }

    fn bookcase(&mut self, wood: Rgba) {
        let (w, d, h, x, z) = (self.w, self.d, self.h, self.x, self.z);
        let n = about(h, 0.34, 8);
        let board = (0.03 * w).min(0.025).min(0.1 * h / n as f64);
        for s in [-1.0, 1.0] {
            let side = [s * x, s * (x - board)];
            self.block(Timber, wood, side, [0.0, h], [-z, z], 0.002);
        }
        let inner = [board - x, x - board];
        let back = (0.05 * d).min(0.012);
        self.block(Timber, darker(wood), inner, [0.0, h], [-z, back - z], 0.0);
        let each = (h - board) / n as f64;
        for i in 0..=n {
            let y = each * i as f64;
            let deep = [back - z, z];
            self.block(Timber, wood, inner, [y, y + board], deep, 0.0);
            if i == n {
                break;
            }
            // a wide one has thicker books, not more
            let thick = (w / 1.2).max(1.0);
            let end = x - board - (0.12 + 0.08 * (i % 3) as f64) * w;
            let (mut a, mut k) = (inner[0] + 0.01 * w, i * 7 + 3);
            for _ in 0..30 {
                k = (k * 31 + 17) % 101;
                let b = a + (0.02 + 0.005 * (k % 5) as f64) * thick.min(w / 0.3 + 0.1);
                if b > end {
                    break;
                }
                let high = each * (0.6 + 0.03 * (k % 7) as f64);
                let deep = [back - z, z - (0.12 + 0.02 * (k % 4) as f64) * d];
                self.block(
                    Painted,
                    BOOKS[k % 5],
                    [a, b],
                    [y + board, y + high],
                    deep,
                    0.0,
                );
                a = b + 0.001;
            }
        }
    }

    fn television(&mut self) {
        let (w, d, h) = (self.w, self.d, self.h);
        let wide = (0.75 * w).min(1.25) / 2.0;
        let high = 1.14 * wide;
        let thin = (0.06 * d).min(0.02);
        let back = -0.15 * d;
        let y = h + 0.1 * high;
        self.block(
            Metal,
            DARK,
            [-wide, wide],
            [y, y + high],
            [back - thin, back + thin],
            0.006,
        );
        let foot = [back - 0.18 * d, back + 0.18 * d];
        self.block(
            Metal,
            DARK,
            [-0.3 * wide, 0.3 * wide],
            [h, h + 0.012],
            foot,
            0.0,
        );
        let neck = [-0.06 * wide, 0.06 * wide];
        self.block(
            Metal,
            DARK,
            neck,
            [h, y + 0.1 * high],
            [back - thin, back],
            0.0,
        );
    }

    /// A tub: a rim round a hollow, from `low` to `top`.
    fn tub(&mut self, main: Rgba, low: f64, top: f64, wall: f64) {
        let (x, z) = (self.x, self.z);
        let y = [low, top];
        for s in [-1.0, 1.0] {
            let (a, b) = ([s * x, s * (x - wall)], [s * z, s * (z - wall)]);
            self.block(Painted, main, a, y, [-z, z], 0.02);
            self.block(Painted, main, [-x, x], y, b, 0.02);
        }
        let bottom = [low, low + 0.3 * (top - low)];
        let (ix, iz) = (x - 0.5 * wall, z - 0.5 * wall);
        self.block(Painted, main, [-ix, ix], bottom, [-iz, iz], 0.0);
    }

    fn bath(&mut self, main: Rgba) {
        let (w, h, x) = (self.w, self.h, self.x);
        let wall = (0.12 * self.small()).min(0.08);
        self.tub(main, 0.0, h, wall);
        self.tap(
            [x - 0.5 * wall, 0.0],
            h,
            (0.4 * h).min(0.14),
            [-0.08 * w, 0.0],
        );
    }

    fn basin(&mut self, main: Rgba) {
        let (w, d, h, z) = (self.w, self.d, self.h, self.z);
        let wall = (0.12 * self.small()).min(0.05);
        self.tub(main, 0.8 * h, h, wall);
        let foot = ([-0.17 * w, 0.17 * w], [-z, 0.45 * d - z]);
        self.block(Painted, main, foot.0, [0.0, 0.82 * h], foot.1, 0.03);
        self.tap(
            [0.0, 0.5 * wall - z],
            h,
            (0.2 * h).min(0.14),
            [0.0, 0.3 * d],
        );
    }

    fn shower(&mut self, main: Rgba) {
        let (w, d, h, x, z) = (self.w, self.d, self.h, self.x, self.z);
        let tray = (0.1 * h).min(0.06);
        self.block(Painted, main, [-x, x], [0.0, tray], [-z, z], 0.01);
        let bar = (0.03 * self.small()).min(0.015);
        let (gx, gz) = (x - 0.5 * bar, z - 0.5 * bar);
        self.p.pane([-gx, gx], [tray, h - bar], gz);
        self.p.glass([
            [gx, tray, -gz],
            [gx, tray, gz],
            [gx, h - bar, gz],
            [gx, h - bar, -gz],
        ]);
        self.block(Metal, STEEL, [-x, x], [h - bar, h], [z - bar, z], 0.0);
        self.block(Metal, STEEL, [x - bar, x], [h - bar, h], [-z, z], 0.0);
        self.block(Metal, STEEL, [x - bar, x], [tray, h], [z - bar, z], 0.0);
        // a pipe up the back, and a head over the middle
        let at = [-0.2 * w, bar - z];
        self.tap(at, 0.5 * h, 0.45 * h, [0.0, 0.3 * d]);
        let head = [0.1 * w, 0.1 * d];
        let y = [0.93 * h, 0.945 * h];
        self.p.post(Metal, STEEL, [at[0], at[1] + 0.3 * d], y, head);
    }

    fn toilet(&mut self, main: Rgba) {
        let (w, d, h, x, z) = (self.w, self.d, self.h, self.x, self.z);
        self.block(
            Painted,
            main,
            [-x, x],
            [0.45 * h, h],
            [-z, 0.27 * d - z],
            0.025,
        );
        // the bowl is where the plan draws it
        let r = [0.42 * w, 0.33 * d];
        let at = [0.0, z - r[1] - 0.04 * d];
        let foot = [-0.22 * w, 0.22 * w];
        self.block(
            Painted,
            main,
            foot,
            [0.0, 0.46 * h],
            [0.05 * d - z, at[1] + 0.3 * r[1]],
            0.04,
        );
        self.p.post(Painted, main, at, [0.28 * h, 0.5 * h], r);
        let lid = [0.44 * w, 0.345 * d];
        self.p
            .post(Painted, darker(main), at, [0.5 * h, 0.535 * h], lid);
    }

    fn desk(&mut self, wood: Rgba) {
        self.table(wood);
        // drawers on the right
        let (w, d, h, x, z) = (self.w, self.d, self.h, self.x, self.z);
        let inset = 0.05 * self.small() + (0.14 * self.small()).min(0.065);
        let side = [x - inset - (0.3 * w).min(0.4), x - inset];
        let deep = [inset - z, z - 0.1 * d];
        let (low, high) = (0.3 * h, 0.85 * h);
        for i in 0..3 {
            let each = (high - low) / 3.0;
            let y = low + each * f64::from(i);
            self.block(
                Timber,
                wood,
                side,
                [y + 0.02 * each, y + 0.98 * each],
                deep,
                0.004,
            );
        }
    }
}

/// A piece of furniture standing at `level` metres (nothing for other
/// objects): a shape of its own, or a `plain` block.
pub(crate) fn furniture(o: &Object, level: f64, plain: bool) -> Vec<MeshData> {
    let ObjectKind::Furniture {
        catalog_id,
        center,
        width,
        depth,
        height,
        rotation,
    } = &o.kind
    else {
        return vec![];
    };
    let at = [center.x / 1000.0, level + FLOOR_M, center.y / 1000.0];
    let (w, d, h) = (width / 1000.0, depth / 1000.0, height.max(1.0) / 1000.0);
    let mut f = Piece {
        p: Parts::new(at, rotation.to_radians()),
        w,
        d,
        h,
        x: w / 2.0,
        z: d / 2.0,
    };
    let own = o.style.fill.map(rgba);
    let main = |usual: Rgba| own.unwrap_or(usual);
    let symbol = furniture_def(catalog_id).map_or(FurnitureSymbol::Other, |f| f.symbol);
    let kitchen = |rows| Fronts {
        stuff: Painted,
        color: main(PAINT),
        columns: about(w, 0.5, 12),
        rows,
        upright: false,
    };
    let chest = |columns, rows| Fronts {
        stuff: Timber,
        color: main(OAK),
        columns,
        rows,
        upright: false,
    };
    use FurnitureSymbol as Y;
    let (x, z) = (f.x, f.z);
    if plain {
        let c = main(rgba(FURNITURE_COLOR));
        if symbol == Y::RoundTable {
            f.p.post(Painted, c, [0.0; 2], [0.0, h], [x, z]);
        } else {
            f.block(Painted, c, [-x, x], [0.0, h], [-z, z], 0.0);
        }
        return f.p.finish();
    }
    match (symbol, catalog_id.as_str()) {
        (Y::Sofa, _) => f.sofa(main(CLOTH), None),
        (Y::Armchair, _) => f.sofa(main(CLOTH), Some(1)),
        (Y::Chair, "office-chair") => f.office_chair(main(darker(CLOTH))),
        (Y::Chair, _) => f.chair(main(CLOTH)),
        (Y::Table, "coffee-table") => f.table(main(WALNUT)),
        (Y::Table, _) => f.table(main(OAK)),
        (Y::Desk, _) => f.desk(main(OAK)),
        (Y::RoundTable, _) => f.round_table(main(OAK)),
        (Y::Bed, _) => f.bed(main(BLANKET)),
        (Y::Wardrobe, _) => {
            let doors = Fronts {
                upright: true,
                ..kitchen(1)
            };
            f.cupboard(h, &doors, false);
        }
        (Y::Unit, "tv-unit") => {
            f.cupboard(h, &chest(about(w, 0.55, 12), 1), false);
            f.television();
        }
        (Y::Unit, "bookcase") => f.bookcase(main(OAK)),
        (Y::Unit, "bedside") => f.cupboard(h, &chest(1, 2), false),
        (Y::Unit, "drawers") => f.cupboard(h, &chest(about(w, 0.9, 6), about(h, 0.2, 6)), false),
        (Y::Unit, "island") => f.kitchen(&kitchen(1), true),
        (Y::Unit, _) => f.kitchen(&kitchen(1), false),
        (Y::Sink, _) => {
            f.kitchen(&kitchen(1), false);
            f.sink();
        }
        (Y::Cooker, _) => {
            let oven = Fronts {
                stuff: Metal,
                color: main(DARK),
                columns: 1,
                ..kitchen(1)
            };
            f.kitchen(&oven, false);
            f.cooker();
        }
        (Y::Fridge, _) => f.fridge(main(STEEL)),
        (Y::Bath, _) => f.bath(main(CHINA)),
        (Y::Basin, _) => f.basin(main(CHINA)),
        (Y::Shower, _) => f.shower(main(CHINA)),
        (Y::Wc, _) => f.toilet(main(CHINA)),
        (Y::Other, _) => {
            let c = main(rgba(FURNITURE_COLOR));
            f.block(Timber, c, [-x, x], [0.0, h], [-z, z], 0.02);
        }
    }
    f.p.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use loma_core::geometry::Point;
    use loma_core::model::{Color, Document};
    use loma_editor::catalog;

    fn piece(kind: ObjectKind) -> Object {
        Object::new("", kind, Document::new("g", 0).layers[0].id)
    }

    /// Catalog piece `id` at (5 m, 3 m), turned, at this size if given.
    fn make(id: &str, turn: f64, size: Option<[f64; 3]>, fill: Option<Color>) -> Object {
        let def = catalog::furniture_def(id).unwrap();
        let mut kind = def.kind_at(Point::new(5000., 3000.));
        if let ObjectKind::Furniture {
            rotation,
            width,
            depth,
            height,
            ..
        } = &mut kind
        {
            *rotation = turn;
            if let Some(s) = size {
                [*width, *depth, *height] = s;
            }
        }
        let mut o = piece(kind);
        o.style.fill = fill;
        o
    }

    /// Bounds (metres) in the piece's own measures, from its middle and the floor.
    fn bounds(o: &Object, meshes: &[MeshData]) -> [(f64, f64); 3] {
        let ObjectKind::Furniture { rotation, .. } = o.kind else {
            unreachable!()
        };
        let (s, c) = rotation.to_radians().sin_cos();
        let mut out = [(f64::MAX, f64::MIN); 3];
        for p in meshes.iter().flat_map(|m| &m.positions) {
            let [x, y, z] = p.map(f64::from);
            assert!(x.is_finite() && y.is_finite() && z.is_finite());
            let (x, z) = (x - 5.0, z - 3.0);
            let q = [x * c + z * s, y - FLOOR_M, z * c - x * s];
            for (b, v) in out.iter_mut().zip(q) {
                *b = (b.0.min(v), b.1.max(v));
            }
        }
        out
    }

    fn triangles(meshes: &[MeshData]) -> usize {
        meshes.iter().map(|m| m.indices.len() / 3).sum()
    }

    fn all_ids() -> Vec<&'static str> {
        catalog::furniture().iter().map(|f| f.id).collect()
    }

    #[test]
    fn every_piece_has_its_own_shape() {
        assert_eq!(all_ids().len(), 28);
        for id in all_ids() {
            let n = triangles(&furniture(&make(id, 0., None, None), 0., false));
            assert!(n > 44 && n <= 4_000, "{id}: {n}");
        }
    }

    #[test]
    fn furniture_stays_on_its_footprint() {
        for f in catalog::furniture() {
            for turn in [0., 37., 90.] {
                let o = make(f.id, turn, None, None);
                let b = bounds(&o, &furniture(&o, 0., false));
                for (got, size) in [(b[0], f.width), (b[2], f.depth)] {
                    let half = size / 2000.;
                    assert!(
                        got.0 > -half - 0.001 && got.1 < half + 0.001,
                        "{} {b:?}",
                        f.id
                    );
                    assert!(got.1 - got.0 > 0.9 * size / 1000., "{} {b:?}", f.id);
                }
                assert!(b[1].0.abs() < 0.02, "{} stands on the floor: {b:?}", f.id);
                let over = b[1].1 - f.height / 1000.;
                let most = match (f.symbol, f.id) {
                    (FurnitureSymbol::Bed, _) => 0.45,
                    (_, "tv-unit") => 0.8,
                    (_, "kitchen-sink" | "bath" | "basin") => 0.32,
                    _ => 0.02 * f.height / 1000.,
                };
                assert!(over > -0.001 && over <= most, "{} {over}", f.id);
            }
        }
    }

    #[test]
    fn any_size_works() {
        let sizes = [50., 300., 1000., 6000.];
        for id in all_ids() {
            for w in sizes {
                for d in sizes {
                    for h in sizes {
                        let o = make(id, 0., Some([w, d, h]), None);
                        let made = furniture(&o, 0., false);
                        let n = triangles(&made);
                        assert!(n > 11 && n <= 4_000, "{id} {w} {d} {h}: {n}");
                        let b = bounds(&o, &made);
                        for (got, size) in [(b[0], w), (b[2], d)] {
                            let half = size / 2000. + 0.001;
                            assert!(got.0 > -half && got.1 < half, "{id} {w} {d} {h} {b:?}");
                        }
                        assert!(b[1].0 > -0.001, "{id} {w} {d} {h} {b:?}");
                    }
                }
            }
        }
    }

    /// Share of the surface (glass left out) painted a strong red.
    fn red_share(meshes: &[MeshData]) -> f64 {
        let (mut red, mut all) = (0.0, 0.0);
        for m in meshes.iter().filter(|m| !m.paint.is_empty()) {
            for t in m.indices.chunks(3) {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| m.positions[i as usize]);
                let (u, v) = (
                    crate::parts::minus(b.map(f64::from), a.map(f64::from)),
                    crate::parts::minus(c.map(f64::from), a.map(f64::from)),
                );
                let n = crate::parts::cross(u, v);
                let area = crate::parts::dot(n, n).sqrt();
                let [r, g, b] = m.paint[t[0] as usize];
                all += area;
                if r > 0.5 && g < 0.1 && b < 0.1 {
                    red += area;
                }
            }
        }
        red / all
    }

    #[test]
    fn a_chosen_colour_shows() {
        for id in all_ids() {
            for plain in [false, true] {
                let made = |fill| furniture(&make(id, 0., None, fill), 0., plain);
                let red = red_share(&made(Some(Color(255, 0, 0, 255))));
                assert!(red > 0.15, "{id} {red}");
                assert_eq!(red_share(&made(None)), 0.0, "{id}");
            }
        }
    }

    #[test]
    fn a_sofa_has_the_plans_seats() {
        for (width, seats) in [(1600., 2), (2100., 3), (4000., 5)] {
            let count = |w: f64| {
                triangles(&furniture(
                    &make("sofa-3", 0., Some([w, 900., 800.]), None),
                    0.,
                    false,
                ))
            };
            // each seat is two cushions of 44 triangles
            let one = count(700.);
            assert_eq!(count(width), one + (seats - 1) * 88, "{width}");
            // the plan's drawing has a line between two seats
            let marks = loma_editor::render::furniture_marks(
                &make("sofa-3", 0., Some([width, 900., 800.]), None).kind,
                FurnitureSymbol::Sofa,
            );
            assert_eq!(marks.matches('M').count(), 3 + seats - 1);
        }
    }

    #[test]
    fn an_unknown_piece_is_a_block() {
        let mut o = make("chair", 0., None, None);
        if let ObjectKind::Furniture { catalog_id, .. } = &mut o.kind {
            *catalog_id = "gone".into();
        }
        let made = furniture(&o, 0., false);
        assert_eq!(triangles(&made), 44);
        let b = bounds(&o, &made);
        assert!((b[1].1 - 0.9).abs() < 1e-5 && (b[0].1 - 0.225).abs() < 1e-5);
    }

    #[test]
    fn plain_pieces_are_blocks() {
        for id in all_ids() {
            let o = make(id, 37., None, None);
            let made = furniture(&o, 0., true);
            let n = if id == "round-table" { 92 } else { 12 };
            assert_eq!(triangles(&made), n, "{id}");
        }
    }

    #[test]
    fn nothing_flickers() {
        let found: Vec<_> = (all_ids().into_iter())
            .filter_map(|id| {
                let made = furniture(&make(id, 0., None, None), 0., false);
                crate::parts::flicker(&made).map(|f| (id, f))
            })
            .collect();
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn furniture_faces_the_way_the_plan_draws_it() {
        // the back is up the plan, where the marks for it are
        let at = |id: &str, which: fn(&MeshData, [f32; 3]) -> bool| {
            let o = make(id, 0., None, None);
            let made = furniture(&o, 0., false);
            let all = (made.iter()).flat_map(|m| m.positions.iter().map(move |p| (m, *p)));
            let z: Vec<f64> = (all.filter(|(m, p)| which(m, *p)))
                .map(|(_, p)| f64::from(p[2]) - 3.)
                .collect();
            assert!(!z.is_empty(), "{id}");
            z.iter().sum::<f64>() / z.len() as f64
        };
        for id in ["sofa-3", "bed-double", "chair", "office-chair", "wc"] {
            let top = at(id, |_, p| p[1] > 0.7);
            assert!(top < -0.1, "{id} {top}");
        }
        for id in ["wardrobe", "drawers", "fridge", "base-unit"] {
            let handles = at(id, |m, _| m.kind == crate::SurfaceKind::Metal);
            assert!(handles > 0.1, "{id} {handles}");
        }
    }
}
