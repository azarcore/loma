//! How the plan is drawn: a landscape architect's plan in soft colours and
//! fine lines. Plants are symbols by type, grounds are pale and quiet, the
//! plot boundary is a property line. Everything here is world-space SVG (millimetres).

use std::f64::consts::TAU;
use std::fmt::Write as _;

use leptos::prelude::*;
use loma_core::geometry::Point;
use loma_core::model::{Color, PlantCategory, PlantSymbol};
use loma_editor::render::{RenderItem, RenderShape, color_css};
use loma_editor::symbols::{PlantArt, plant_art};
use loma_editor::tools::Preview;

const HAIRLINE_PX: f64 = 1.25;
const LABEL_PX: f64 = 12.0;
/// Plants narrower than this on screen are drawn without their inner marks.
const DETAIL_PX: f64 = 12.0;

fn css(c: Option<Color>) -> String {
    c.map(color_css).unwrap_or_else(|| "none".to_string())
}

fn polar(c: Point, r: f64, a: f64) -> Point {
    Point::new(c.x + r * a.cos(), c.y + r * a.sin())
}

/// A deterministic small wobble so symbols look hand-drawn but stay stable.
fn wobble(seed: f64, i: usize) -> f64 {
    let x = ((seed * 0.000_37 + i as f64 * 12.9898).sin() * 43_758.545_3).fract();
    x.abs()
}

/// Outline path of a plant canopy symbol.
pub fn canopy_path(center: Point, r: f64, symbol: PlantSymbol) -> String {
    let seed = center.x * 3.1 + center.y * 1.7;
    let mut d = String::new();
    match symbol {
        PlantSymbol::Round | PlantSymbol::Leafy => {
            // scalloped outline: lobes bulge outwards
            let lobes = if symbol == PlantSymbol::Leafy { 7 } else { 11 };
            let inner = if symbol == PlantSymbol::Leafy {
                0.8
            } else {
                0.88
            };
            let start = wobble(seed, 0) * TAU;
            for i in 0..=lobes {
                let a = start + i as f64 / lobes as f64 * TAU;
                let p = polar(center, r * inner, a);
                if i == 0 {
                    let _ = write!(d, "M{:.1} {:.1}", p.x, p.y);
                } else {
                    let mid = a - TAU / lobes as f64 / 2.0;
                    let bulge = r * (1.06 + 0.06 * wobble(seed, i));
                    let c = polar(center, bulge, mid);
                    let _ = write!(d, " Q{:.1} {:.1} {:.1} {:.1}", c.x, c.y, p.x, p.y);
                }
            }
            d.push('Z');
        }
        PlantSymbol::Spiky | PlantSymbol::Star => {
            let points = if symbol == PlantSymbol::Star { 5 } else { 13 };
            let inner = if symbol == PlantSymbol::Star {
                0.45
            } else {
                0.55
            };
            let start = wobble(seed, 0) * TAU;
            for i in 0..points * 2 {
                let a = start + i as f64 / (points * 2) as f64 * TAU;
                let rr = if i % 2 == 0 { r } else { r * inner };
                let p = polar(center, rr, a);
                let _ = write!(
                    d,
                    "{}{:.1} {:.1} ",
                    if i == 0 { "M" } else { "L" },
                    p.x,
                    p.y
                );
            }
            d.push('Z');
        }
        PlantSymbol::Conifer => {
            let _ = write!(
                d,
                "M{:.1} {:.1} A{r:.1} {r:.1} 0 1 0 {:.1} {:.1} A{r:.1} {r:.1} 0 1 0 {:.1} {:.1}Z",
                center.x + r,
                center.y,
                center.x - r,
                center.y,
                center.x + r,
                center.y
            );
        }
    }
    d
}

/// Inner marks of a symbol: branch spokes for conifers and trees, veins for leafy plants.
fn canopy_marks(center: Point, r: f64, symbol: PlantSymbol, category: PlantCategory) -> String {
    let seed = center.x * 1.3 + center.y * 2.9;
    let mut d = String::new();
    let spokes = match (symbol, category) {
        (PlantSymbol::Conifer, _) => 16,
        (_, PlantCategory::Tree | PlantCategory::FruitTree) => 6,
        (PlantSymbol::Leafy, _) => 3,
        _ => 0,
    };
    let reach = if symbol == PlantSymbol::Conifer {
        0.95
    } else {
        0.55
    };
    let start = wobble(seed, 1) * TAU;
    for i in 0..spokes {
        let a = start + i as f64 / spokes as f64 * TAU;
        let p = polar(center, r * reach, a);
        let _ = write!(d, "M{:.1} {:.1}L{:.1} {:.1}", center.x, center.y, p.x, p.y);
    }
    d
}

/// The ground patterns shared by the plan (world millimetres).
pub fn defs() -> impl IntoView {
    view! {
        <defs>
            // grounds, in the plan's own colours (see style.css)
            <pattern id="m-soil" width="600" height="600" patternUnits="userSpaceOnUse">
                <rect width="600" height="600" fill="var(--g-soil)" />
                <circle cx="90" cy="130" r="10" fill="var(--g-soil-dot)" />
                <circle cx="350" cy="60" r="10" fill="var(--g-soil-dot)" />
                <circle cx="500" cy="310" r="10" fill="var(--g-soil-dot)" />
                <circle cx="210" cy="390" r="10" fill="var(--g-soil-dot)" />
                <circle cx="420" cy="530" r="10" fill="var(--g-soil-dot)" />
            </pattern>
            <pattern id="m-paving" width="1200" height="800" patternUnits="userSpaceOnUse">
                <rect width="1200" height="800" fill="var(--g-paving)" />
                <path d="M0 0H1200M0 400H1200M0 800H1200M0 0V400M600 0V400M1200 0V400M300 400V800M900 400V800"
                    fill="none" stroke="var(--g-joint)" stroke-width="12" />
            </pattern>
            <pattern id="m-gravel" width="500" height="500" patternUnits="userSpaceOnUse">
                <rect width="500" height="500" fill="var(--g-gravel)" />
                <circle cx="60" cy="80" r="16" fill="var(--g-gravel-dot)" />
                <circle cx="280" cy="50" r="16" fill="var(--g-gravel-dot)" />
                <circle cx="430" cy="200" r="16" fill="var(--g-gravel-dot)" />
                <circle cx="170" cy="250" r="16" fill="var(--g-gravel-dot)" />
                <circle cx="80" cy="420" r="16" fill="var(--g-gravel-dot)" />
                <circle cx="340" cy="400" r="16" fill="var(--g-gravel-dot)" />
            </pattern>
            <pattern id="m-shed" width="400" height="200" patternUnits="userSpaceOnUse">
                <rect width="400" height="200" fill="var(--g-shed)" />
                <path d="M0 100H400" stroke="var(--g-joint)" stroke-width="12" />
            </pattern>
        </defs>
    }
}

fn material(class: &str) -> Option<&'static str> {
    Some(match class {
        "lawn" => "var(--g-lawn)",
        "bed" => "url(#m-soil)",
        "paving" => "url(#m-paving)",
        "gravel" => "url(#m-gravel)",
        "water" => "var(--g-water)",
        "structure" => "url(#m-shed)",
        "area" => "var(--g-other)",
        _ => return None,
    })
}

/// The strokes and fills of a plant's symbol; colours come from the
/// `cat-…` / `sym-conifer` class around it. Without `detailed`, only its shape.
fn plant_body(art: PlantArt, flower: Option<Color>, detailed: bool) -> impl IntoView {
    let blades_only = art.outline.is_empty();
    let outline = (!blades_only).then(|| {
        view! {
            <path d=art.outline class="canopy" vector-effect="non-scaling-stroke" stroke-linejoin="round" />
        }
    });
    let marks = ((detailed || blades_only) && !art.marks.is_empty()).then(|| {
        view! {
            <path d=art.marks class="marks" vector-effect="non-scaling-stroke" stroke-linecap="round" />
        }
    });
    let flowers = flower.filter(|_| detailed).map(|c| {
        art.flowers
            .into_iter()
            .map(|p| view! { <circle cx=p.x cy=p.y r=art.flower_r fill=color_css(c) /> })
            .collect_view()
    });
    let centre = (detailed && art.centre_r > 0.0).then(
        || view! { <circle cx=art.centre.x cy=art.centre.y r=art.centre_r class="centre" /> },
    );
    view! { {outline}{marks}{flowers}{centre} }
}

/// One drawn object. `mm_per_px` converts screen sizes to world sizes.
pub fn item_view(it: RenderItem, mm_per_px: f64) -> AnyView {
    let class = if it.faded {
        format!("obj {} faded", it.class)
    } else {
        format!("obj {}", it.class)
    };
    let main = match it.shape.clone() {
        RenderShape::Pin {
            at,
            device,
            reading,
        } => pin_view(at, device, reading, mm_per_px, class),
        RenderShape::Path { d, closed } => match it.stroke_width {
            // paths, fences, walls, hedges: a darker edge under a lighter body
            Some(w) => {
                let inner = (w - 3.0 * mm_per_px).max(w * 0.5);
                let shadow = (it.class == "hedge").then(|| {
                    view! {
                        <path d=d.clone() transform="translate(80 80)" fill="none" class="plan-shadow-line"
                            stroke-width=w stroke-linecap="round" stroke-linejoin="round" />
                    }
                });
                view! {
                    <g class=class>
                        {shadow}
                        <path d=d.clone() fill="none" class="edge" stroke-width=w stroke-linecap="round"
                            stroke-linejoin="round" />
                        <path d=d.clone() fill="none" class="body" stroke-width=inner stroke-linecap="round"
                            stroke-linejoin="round" />
                        <path d=d fill="none" class="detail" stroke-width=inner * 0.6 stroke-linecap="round"
                            stroke-linejoin="round" />
                    </g>
                }
                .into_any()
            }
            None => {
                let paint = material(it.class)
                    .map(str::to_string)
                    .unwrap_or_else(|| css(it.fill));
                let shadow = (it.class == "structure").then(|| {
                    view! { <path d=d.clone() transform="translate(120 120)" class="plan-shadow" /> }
                });
                // water: one thin line following the edge, drawn as two wide
                // strokes of which only the inside shows
                let shore = (it.class == "water").then(|| {
                    let id = format!("w-{}", it.id.0);
                    let inside = format!("url(#{id})");
                    view! {
                        <clipPath id=id><path d=d.clone() /></clipPath>
                        <g clip-path=inside fill="none" stroke-linejoin="round">
                            <path d=d.clone() stroke="var(--g-water-line)" stroke-width="260" />
                            <path d=d.clone() stroke="var(--g-water)" stroke-width="220" />
                        </g>
                    }
                });
                view! {
                    <g class=class>
                        {shadow}
                        <path d=d.clone() class="surface" fill=paint
                            fill-rule=if closed { "nonzero" } else { "evenodd" } />
                        {shore}
                        <path d=d fill="none" class="rim" stroke-width=HAIRLINE_PX vector-effect="non-scaling-stroke"
                            stroke-linejoin="round" />
                    </g>
                }
                .into_any()
            }
        },
        RenderShape::Plant {
            center,
            r,
            symbol,
            category,
            flower,
        } => {
            let art = plant_art(center, r, symbol, category);
            let conifer = symbol == PlantSymbol::Conifer;
            let tall =
                conifer || matches!(category, PlantCategory::Tree | PlantCategory::FruitTree);
            let shadow = tall.then(|| {
                let shift = format!("translate({:.1} {:.1})", r * 0.10, r * 0.12);
                view! { <path d=art.outline.clone() transform=shift class="plan-shadow" /> }
            });
            let detailed = 2.0 * r / mm_per_px >= DETAIL_PX;
            let class = format!("{class} {}", plant_class(symbol, category));
            view! { <g class=class>{shadow}{plant_body(art, flower, detailed)}</g> }.into_any()
        }
        RenderShape::Line { from, to } => view! {
            <line x1=from.x y1=from.y x2=to.x y2=to.y class=class stroke-width=HAIRLINE_PX
                vector-effect="non-scaling-stroke" />
        }
        .into_any(),
        RenderShape::Text { at, text, size } => {
            let size = if size > 0.0 {
                size
            } else {
                LABEL_PX * mm_per_px
            };
            view! {
                <text x=at.x y=at.y font-size=size class=format!("{class} lettering") text-anchor="middle"
                    dominant-baseline="middle">{text}</text>
            }
            .into_any()
        }
    };
    if !it.selected {
        return main;
    }
    let highlight = highlight_view(&it.shape, mm_per_px, "selection");
    view! { <g>{main}{highlight}</g> }.into_any()
}

fn symbol_class(s: PlantSymbol) -> &'static str {
    match s {
        PlantSymbol::Round => "sym-round",
        PlantSymbol::Leafy => "sym-leafy",
        PlantSymbol::Spiky => "sym-spiky",
        PlantSymbol::Star => "sym-star",
        PlantSymbol::Conifer => "sym-conifer",
    }
}

/// The classes that colour a plant's symbol.
fn plant_class(symbol: PlantSymbol, category: PlantCategory) -> String {
    let conifer = if symbol == PlantSymbol::Conifer {
        " sym-conifer"
    } else {
        ""
    };
    format!("cat-{}{conifer}", category_key(category))
}

/// Outline used for selection highlights and drawing previews.
pub fn highlight_view(shape: &RenderShape, mm_per_px: f64, class: &'static str) -> AnyView {
    match shape.clone() {
        RenderShape::Path { d, closed } => {
            // open lines (paths, fences) must not look like filled areas
            let class = if closed { class.to_string() } else { format!("{class} open") };
            view! { <path d=d class=class vector-effect="non-scaling-stroke" /> }.into_any()
        }
        RenderShape::Plant { center, r, .. } => view! {
            <circle cx=center.x cy=center.y r=r + 2.0 * mm_per_px class=class vector-effect="non-scaling-stroke" />
        }
        .into_any(),
        RenderShape::Line { from, to } => view! {
            <line x1=from.x y1=from.y x2=to.x y2=to.y class=class vector-effect="non-scaling-stroke" />
        }
        .into_any(),
        RenderShape::Text { at, .. } => {
            let r = 6.0 * mm_per_px;
            view! { <circle cx=at.x cy=at.y r=r class=class vector-effect="non-scaling-stroke" /> }.into_any()
        }
        RenderShape::Pin { at, .. } => {
            let r = (PIN_PX + 4.0) * mm_per_px;
            view! { <circle cx=at.x cy=at.y r=r class=class vector-effect="non-scaling-stroke" /> }.into_any()
        }
    }
}

/// Radius of a sensor pin on screen (px).
const PIN_PX: f64 = 7.0;

/// A sensor pin with its live reading beside it: grey when the reading is
/// old or the Hub can't be reached, a question mark when the Hub doesn't
/// know the device.
fn pin_view(
    at: Point,
    device: String,
    reading: Option<String>,
    mm_per_px: f64,
    class: String,
) -> AnyView {
    use crate::hub::{Hub, HubStatus};
    use loma_editor::sensors::{default_reading, format_reading, stale};
    let hub = use_context::<Hub>();
    let units = use_context::<RwSignal<loma_editor::state::EditorState>>()
        .map(|s| s.with_untracked(|s| s.doc().units))
        .unwrap_or_default();
    // (text, state class), shared by the class and the text
    let label = Memo::new(move |_| {
        let Some(hub) = hub else {
            return (String::new(), "");
        };
        if hub.conn.with(Option::is_none) {
            return (String::new(), "off");
        }
        let reachable = hub.status.get() == HubStatus::Connected;
        hub.devices
            .with(|ds| match ds.iter().find(|d| d.id == device) {
                None if reachable => ("?".to_string(), "missing"),
                None => (String::new(), "off"),
                // a switch: its state (or time left), then its chosen reading if any
                Some(d) if d.switch.is_some() => {
                    let sw = d.switch.as_ref().expect("checked");
                    let waiting = hub.waiting.with(|w| w.get(&device).copied());
                    let (text, class) = match (waiting, sw.state.as_str(), sw.run_ends) {
                        (Some(crate::hub::SwitchWait::NoAnswer), _, _) => {
                            ("!".to_string(), "switch-failed")
                        }
                        (_, "failed", _) => ("!".to_string(), "switch-failed"),
                        (Some(crate::hub::SwitchWait::Switching(_)), _, _) => {
                            ("…".to_string(), "switch-wait")
                        }
                        (_, "on", Some(ends)) => (
                            loma_editor::sensors::countdown(ends, hub.clock.get())
                                .replace(" left", ""),
                            "switch-on",
                        ),
                        (_, "on", None) => {
                            (loma_editor::strings::EN.sw_on.to_string(), "switch-on")
                        }
                        (_, "off", _) => {
                            (loma_editor::strings::EN.sw_off.to_string(), "switch-off")
                        }
                        _ => ("–".to_string(), "switch-off"),
                    };
                    let extra = reading
                        .as_deref()
                        .and_then(|k| d.value(k).map(|(v, _)| format_reading(k, v, units)))
                        .map(|r| format!(" · {r}"))
                        .unwrap_or_default();
                    let class = if reachable { class } else { "stale" };
                    (format!("{text}{extra}"), class)
                }
                Some(d) => {
                    let kind = reading.clone().or_else(|| default_reading(&d.readings));
                    match kind.as_deref().and_then(|k| d.value(k).map(|v| (k, v))) {
                        Some((k, (v, t))) => {
                            let old = stale(t, crate::devices::now_ms()) || !reachable;
                            (
                                format_reading(k, v, units),
                                if old { "stale" } else { "live" },
                            )
                        }
                        None => ("–".to_string(), "stale"),
                    }
                }
            })
    });
    let r = PIN_PX * mm_per_px;
    let size = LABEL_PX * mm_per_px;
    let tx = at.x + r * 1.6;
    view! {
        <g class=move || format!("{class} {}", label.get().1)>
            <circle cx=at.x cy=at.y r=r * 1.9 class="pin-halo" />
            <circle cx=at.x cy=at.y r=r class="pin-dot" stroke-width=2.0 * mm_per_px />
            <text x=tx y=at.y font-size=size dominant-baseline="middle" class="pin-label lettering">
                {move || label.get().0}
            </text>
        </g>
    }
    .into_any()
}

pub fn preview_view(p: Preview, mm_per_px: f64) -> impl IntoView {
    let shapes = p
        .shapes
        .iter()
        .map(|s| highlight_view(s, mm_per_px, "preview"))
        .collect_view();
    let dims = p
        .dims
        .into_iter()
        .map(|(at, text)| {
            view! {
                <text x=at.x y=at.y - 10.0 * mm_per_px font-size=LABEL_PX * mm_per_px text-anchor="middle"
                    dominant-baseline="auto" class="dim">{text}</text>
            }
        })
        .collect_view();
    let snap = p.snap.map(|s| {
        let r = 5.0 * mm_per_px;
        view! {
            <g class="snap">
                <circle cx=s.point.x cy=s.point.y r=r vector-effect="non-scaling-stroke" />
                <path d=format!("M{} {}h{}M{} {}v{}", s.point.x - 2.0 * r, s.point.y, 4.0 * r, s.point.x,
                    s.point.y - 2.0 * r, 4.0 * r) vector-effect="non-scaling-stroke" />
            </g>
        }
    });
    let marquee = p.marquee.map(|r| {
        view! {
            <rect x=r.x0 y=r.y0 width=r.width() height=r.height() class="marquee"
                vector-effect="non-scaling-stroke" />
        }
    });
    let guides = p
        .guides
        .into_iter()
        .map(|g| guide_view(g, mm_per_px))
        .collect_view();
    view! { {shapes}{dims}{snap}{marquee}<g class="guides">{guides}</g> }
}

/// A smart guide: a thin coral line; measured gaps get end ticks and a label,
/// equal gaps a tick across the middle.
fn guide_view(g: loma_editor::guides::GuideLine, mm_per_px: f64) -> AnyView {
    use loma_editor::guides::GuideKind;
    let (a, b) = (g.from, g.to);
    let d = b - a;
    let len = d.hypot();
    if len < 1e-9 {
        return ().into_any();
    }
    // unit vector across the line, for ticks
    let n = kurbo::Vec2::new(-d.y / len, d.x / len) * (4.0 * mm_per_px);
    let tick = |p: Point| format!("M{} {}L{} {}", p.x - n.x, p.y - n.y, p.x + n.x, p.y + n.y);
    let class = match g.kind {
        GuideKind::Align => "guide align",
        GuideKind::Distance => "guide distance",
        GuideKind::Equal => "guide equal",
    };
    let mid = a.midpoint(b);
    let ticks = match g.kind {
        GuideKind::Align => String::new(),
        GuideKind::Distance => format!("{}{}", tick(a), tick(b)),
        GuideKind::Equal => format!("{}{}{}", tick(a), tick(b), tick(mid)),
    };
    let label = g.label.map(|text| {
        let h = 16.0 * mm_per_px;
        let w = (text.chars().count() as f64 * 6.6 + 10.0) * mm_per_px;
        view! {
            <g class="guide-label">
                <rect x=mid.x - w / 2.0 y=mid.y - h / 2.0 width=w height=h rx=h / 2.0 />
                <text x=mid.x y=mid.y font-size=11.0 * mm_per_px text-anchor="middle"
                    dominant-baseline="central">{text}</text>
            </g>
        }
    });
    view! {
        <g class=class>
            <line x1=a.x y1=a.y x2=b.x y2=b.y vector-effect="non-scaling-stroke" />
            <path d=ticks vector-effect="non-scaling-stroke" />
            {label}
        </g>
    }
    .into_any()
}

/// Small stand-alone plant symbol for the picker (viewBox centred on 0,0).
pub fn plant_swatch(symbol: PlantSymbol, category: PlantCategory) -> impl IntoView {
    let r = 40.0;
    let c = Point::ZERO;
    let outline = canopy_path(c, r, symbol);
    let marks = canopy_marks(c, r, symbol, category);
    let class = format!(
        "swatch {} cat-{}",
        symbol_class(symbol),
        category_key(category)
    );
    view! {
        <svg viewBox="-48 -48 96 96" class=class aria-hidden="true">
            <path d=outline class="swatch-fill" />
            <path d=marks class="swatch-marks" />
            <circle cx="0" cy="0" r="3" class="swatch-dot" />
        </svg>
    }
}

/// A small plan drawing of a piece of furniture for the catalog.
pub fn furniture_swatch(f: loma_editor::catalog::FurnitureDef) -> impl IntoView {
    let k = 80.0 / f.width.max(f.depth);
    let (w, d) = (f.width * k, f.depth * k);
    let kind = f.kind_at(Point::ZERO);
    let marks = loma_editor::render::furniture_marks(&kind, f.symbol);
    let scale = format!("scale({k})");
    view! {
        <svg viewBox="-48 -48 96 96" class="swatch furniture-swatch" aria-hidden="true">
            <rect x=-w / 2.0 y=-d / 2.0 width=w height=d class="swatch-fill" />
            <path d=marks transform=scale class="swatch-marks" vector-effect="non-scaling-stroke" />
        </svg>
    }
}

pub fn category_key(c: PlantCategory) -> &'static str {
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
