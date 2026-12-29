//! The plant key of a print or picture: every kind of plant on the plan, with
//! the short code that stands for it there.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::ops::Range;

use loma_core::geometry::Point;
use loma_core::model::{Color, Document, ObjectId, ObjectKind, PlantCategory, PlantSymbol};
use loma_core::units::{UnitSystem, format_length};

use crate::list::escape;
use crate::render::color_css;
use crate::strings::{EN, category_label};
use crate::symbols::{plant_art, plant_class};

/// One kind of plant on the plan: a name and a type.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyRow {
    pub code: String,
    pub name: String,
    pub category: PlantCategory,
    /// How the first plant of the kind is drawn.
    pub symbol: PlantSymbol,
    pub flower: Option<Color>,
    /// Its plants; their number is the quantity.
    pub ids: Vec<ObjectId>,
    /// Smallest and largest full-grown width (mm).
    pub widths: (f64, f64),
}

/// The letters a code starts with: the first two of the name.
fn stem(name: &str) -> String {
    let mut letters = name.chars().filter(|c| c.is_alphabetic());
    let mut out = String::new();
    out.extend(letters.next().into_iter().flat_map(char::to_uppercase));
    out.extend(letters.next().into_iter().flat_map(char::to_lowercase));
    if out.is_empty() { "P".into() } else { out }
}

/// Every kind of plant on a visible layer, by name, then type.
pub fn key_rows(doc: &Document) -> Vec<KeyRow> {
    let mut rows: Vec<KeyRow> = Vec::new();
    let mut row_of: HashMap<(&str, u8), usize> = HashMap::new();
    for o in &doc.objects {
        let ObjectKind::Plant {
            position,
            spread,
            symbol,
            category,
            catalog_id,
            ..
        } = &o.kind
        else {
            continue;
        };
        let shown = doc.layer(o.layer).is_some_and(|l| l.visible);
        if !shown || !position.is_finite() || !spread.is_finite() {
            continue;
        }
        let name = match o.name.trim() {
            "" => category_label(&EN, *category),
            name => name,
        };
        let at = *row_of.entry((name, *category as u8)).or_insert_with(|| {
            rows.push(KeyRow {
                code: String::new(),
                name: name.to_string(),
                category: *category,
                symbol: *symbol,
                flower: crate::catalog::flower_colour(catalog_id.as_deref(), *category),
                ids: Vec::new(),
                widths: (*spread, *spread),
            });
            rows.len() - 1
        });
        let row = &mut rows[at];
        row.ids.push(o.id);
        row.widths = (row.widths.0.min(*spread), row.widths.1.max(*spread));
    }
    rows.sort_by_cached_key(|r| (r.name.to_lowercase(), r.name.clone(), r.category as u8));
    let mut used: HashMap<String, usize> = HashMap::new();
    for r in &mut rows {
        let stem = stem(&r.name);
        let n = used.entry(stem.clone()).or_default();
        *n += 1;
        r.code = if *n == 1 { stem } else { format!("{stem}{n}") };
    }
    rows
}

/// A kind's full-grown width, or the range when its plants differ.
pub fn width_text(row: &KeyRow, units: UnitSystem) -> String {
    let (least, most) = (
        format_length(row.widths.0, units),
        format_length(row.widths.1, units),
    );
    if least == most {
        least
    } else {
        format!("{least} – {most}")
    }
}

// the key on paper (mm)
const COLUMN: f64 = 62.0;
const ROW: f64 = 7.0;
const HEADING: f64 = 8.0;
const NAME_TEXT: f64 = 2.8;
const DETAIL_TEXT: f64 = 2.2;
/// Where a row's symbol is centred, and where its name starts.
const SYMBOL_X: f64 = 14.0;
const NAME_X: f64 = 19.0;
const SYMBOL_SIZE: f64 = 5.4;

/// One block of the key: which rows, in how many columns.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyLayout {
    pub cols: usize,
    pub col_width: f64,
    pub height: f64,
    pub rows: Range<usize>,
}

fn block(rows: Range<usize>, width: f64) -> KeyLayout {
    let most = ((width / COLUMN) as usize).max(1);
    let cols = most.min(rows.len()).max(1);
    KeyLayout {
        cols,
        col_width: width / most as f64,
        height: HEADING + ROW * rows.len().div_ceil(cols) as f64,
        rows,
    }
}

/// The whole key as one block `width` wide, if there is one and it is no
/// higher than `under`.
pub fn key_under(rows: usize, width: f64, under: f64) -> Option<KeyLayout> {
    let all = block(0..rows, width);
    (rows > 0 && all.height <= under + 1e-9).then_some(all)
}

/// The key on pages of its own, each `page` (width, height) at most.
pub fn key_pages(rows: usize, page: (f64, f64)) -> Vec<KeyLayout> {
    let cols = ((page.0 / COLUMN) as usize).max(1);
    let down = (((page.1 - HEADING) / ROW).max(1.0)) as usize;
    let each = cols * down;
    (0..rows)
        .step_by(each)
        .map(|from| block(from..rows.min(from + each), page.0))
        .collect()
}

/// The widest a letter gets in the fonts a key may be shown in, in ems.
/// Cautious: a name that is cut early still reads, one that runs into the
/// next column hides another plant's code.
fn letter_width(c: char) -> f64 {
    match c {
        'W' | 'M' | 'm' | '…' | '@' | '%' | '—' => 1.05,
        'w' => 0.85,
        // emoji, then the wide scripts of East Asia
        '\u{1f000}'.. | '\u{2600}'..='\u{27bf}' => 1.4,
        '\u{1100}'.. => 1.05,
        c if c.is_uppercase() => 0.8,
        _ => 0.6,
    }
}

/// `text`, cut to `width` with "…" if it is longer.
fn fitted(text: &str, size: f64, width: f64) -> String {
    let ems = width / size;
    if text.chars().map(letter_width).sum::<f64>() <= ems {
        return text.to_string();
    }
    let mut used = letter_width('…');
    let cut: String = text
        .chars()
        .take_while(|&c| {
            used += letter_width(c);
            used <= ems
        })
        .collect();
    format!("{}…", cut.trim_end())
}

/// One block of the key as an SVG group, in paper mm from its top left
/// corner. The colours come from the plan's classes around it.
pub fn key_svg(rows: &[KeyRow], layout: &KeyLayout, units: UnitSystem, line: bool) -> String {
    let mut out = format!(
        r#"<g class="key"><text class="key-title" x="0" y="4" font-size="3.6">{}</text>"#,
        EN.plant_key
    );
    let shown = rows.get(layout.rows.clone()).unwrap_or_default();
    let down = shown.len().div_ceil(layout.cols).max(1);
    for (i, r) in shown.iter().enumerate() {
        let x = (i / down) as f64 * layout.col_width;
        let y = HEADING + (i % down) as f64 * ROW;
        let middle = y + ROW / 2.0;
        let room = layout.col_width - NAME_X - 3.0;
        let _ = write!(
            out,
            r#"<text class="key-code" x="{x:.2}" y="{:.2}" font-size="{NAME_TEXT}">{}</text>"#,
            middle + NAME_TEXT * 0.35,
            escape(&r.code),
        );
        // drawn as a plant 400 mm across, as in the catalog
        let art = plant_art(Point::ZERO, 200.0, r.symbol, r.category);
        let _ = write!(
            out,
            r#"<g class="{}" transform="translate({:.2} {middle:.2}) scale({})">"#,
            plant_class(r.symbol, r.category),
            x + SYMBOL_X,
            SYMBOL_SIZE / 400.0,
        );
        for (d, class) in [(&art.outline, "canopy"), (&art.marks, "marks")] {
            if !d.is_empty() {
                let _ = write!(
                    out,
                    r#"<path d="{d}" class="{class}" vector-effect="non-scaling-stroke" stroke-linejoin="round" stroke-linecap="round"/>"#
                );
            }
        }
        if let Some(c) = r.flower {
            let paint = if line {
                r#"class="bloom" vector-effect="non-scaling-stroke""#.to_string()
            } else {
                format!(r#"fill="{}""#, color_css(c))
            };
            for p in &art.flowers {
                let _ = write!(
                    out,
                    r#"<circle cx="{:.1}" cy="{:.1}" r="{:.1}" {paint}/>"#,
                    p.x, p.y, art.flower_r
                );
            }
        }
        out.push_str("</g>");
        let plants = match r.ids.len() {
            1 => format!("1 {}", EN.key_plant),
            n => format!("{n} {}", EN.key_plants),
        };
        let detail = format!("{plants} · {} {}", width_text(r, units), EN.key_wide);
        for (class, text, size, below) in [
            ("key-name", &r.name, NAME_TEXT, 3.0),
            ("key-detail", &detail, DETAIL_TEXT, 6.0),
        ] {
            let _ = write!(
                out,
                r#"<text class="{class}" x="{:.2}" y="{:.2}" font-size="{size}">{}</text>"#,
                x + NAME_X,
                y + below,
                escape(&fitted(text, size, room)),
            );
        }
    }
    out.push_str("</g>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{doc_with, plant_at};

    fn kind(category: PlantCategory, spread: f64) -> ObjectKind {
        let ObjectKind::Plant {
            position,
            height,
            symbol,
            ..
        } = plant_at(0., 0., spread)
        else {
            unreachable!()
        };
        ObjectKind::Plant {
            position,
            spread,
            height,
            symbol,
            category,
            catalog_id: None,
        }
    }

    fn doc(plants: &[(&str, PlantCategory, f64)]) -> Document {
        let mut d = doc_with(plants.iter().map(|p| kind(p.1, p.2)).collect());
        for (o, p) in d.objects.iter_mut().zip(plants) {
            o.name = p.0.to_string();
        }
        d
    }

    fn shrubs(names: &[&str]) -> Document {
        let plants: Vec<_> = names
            .iter()
            .map(|n| (*n, PlantCategory::Shrub, 600.))
            .collect();
        doc(&plants)
    }

    fn codes(d: &Document) -> Vec<(String, String)> {
        key_rows(d).into_iter().map(|r| (r.name, r.code)).collect()
    }

    fn pairs(want: &[(&str, &str)]) -> Vec<(String, String)> {
        want.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn plants_of_one_kind_share_a_row_and_are_counted() {
        let rows = key_rows(&shrubs(&["Lavender", "Hosta", "Lavender", " Lavender "]));
        let got: Vec<_> = rows
            .iter()
            .map(|r| (r.code.as_str(), r.ids.len()))
            .collect();
        assert_eq!(got, [("Ho", 1), ("La", 3)]);
    }

    #[test]
    fn a_taken_code_gets_a_number() {
        assert_eq!(
            codes(&shrubs(&["Lavender", "Laurel", "Lamium"])),
            pairs(&[("Lamium", "La"), ("Laurel", "La2"), ("Lavender", "La3")])
        );
    }

    #[test]
    fn codes_do_not_depend_on_the_order_things_were_drawn() {
        let names = ["Lavender", "laurel", "Lamium", "Hosta", "Holly"];
        let mut back = names;
        back.reverse();
        assert_eq!(codes(&shrubs(&names)), codes(&shrubs(&back)));
    }

    #[test]
    fn one_name_with_two_types_is_two_rows() {
        let d = doc(&[
            ("Rose", PlantCategory::Climber, 600.),
            ("Rose", PlantCategory::Shrub, 600.),
        ]);
        let got: Vec<_> = key_rows(&d)
            .into_iter()
            .map(|r| (r.code, r.category))
            .collect();
        assert_eq!(
            got,
            [
                ("Ro".to_string(), PlantCategory::Shrub),
                ("Ro2".to_string(), PlantCategory::Climber)
            ]
        );
    }

    #[test]
    fn odd_names_still_get_a_code() {
        for (name, shown, code) in [
            ("", "Shrubs", "Sh"),
            ("  fern ", "fern", "Fe"),
            ("7", "7", "P"),
            ("🌹 rose", "🌹 rose", "Ro"),
            ("Ярослава", "Ярослава", "Яр"),
            ("O", "O", "O"),
            ("O'Hara", "O'Hara", "Oh"),
        ] {
            assert_eq!(codes(&shrubs(&[name])), pairs(&[(shown, code)]), "{name}");
        }
    }

    #[test]
    fn hidden_layers_are_not_in_the_key() {
        let mut d = shrubs(&["Lavender"]);
        d.layers[0].visible = false;
        assert!(key_rows(&d).is_empty());
    }

    #[test]
    fn different_widths_show_as_a_range() {
        let text = |widths: &[f64], units| {
            let plants: Vec<_> = widths
                .iter()
                .map(|w| ("Rose", PlantCategory::Shrub, *w))
                .collect();
            width_text(&key_rows(&doc(&plants))[0], units)
        };
        let metric = UnitSystem::Metric;
        assert_eq!(text(&[900., 600.], metric), "60 cm – 90 cm");
        assert_eq!(text(&[600., 600.], metric), "60 cm");
        assert_eq!(text(&[600., 600.3], metric), "60 cm");
        assert_eq!(
            text(&[304.8, 609.6], UnitSystem::Imperial),
            "1' 0\" – 2' 0\""
        );
    }

    #[test]
    fn a_design_without_plants_has_no_rows() {
        assert!(key_rows(&doc_with(vec![crate::test_util::lawn_rect()])).is_empty());
    }

    #[test]
    fn a_short_key_goes_under_the_plan() {
        let l = key_under(7, 273., 72.).unwrap();
        assert_eq!((l.cols, l.rows.clone(), l.height), (4, 0..7, 8. + 2. * 7.));
        assert_eq!(l.col_width, 273. / 4.);
    }

    #[test]
    fn a_key_that_does_not_fit_gets_its_own_page() {
        assert_eq!(key_under(7, 273., 10.), None);
        assert_eq!(key_under(0, 273., 100.), None);
        assert_eq!(key_pages(7, (273., 166.)).len(), 1);
    }

    #[test]
    fn a_long_key_takes_several_pages() {
        let page = (273., 166.);
        let pages = key_pages(200, page);
        let mut next = 0;
        for p in &pages {
            assert_eq!(p.rows.start, next);
            assert!(!p.rows.is_empty() && p.height <= page.1);
            next = p.rows.end;
        }
        assert_eq!((next, pages.len()), (200, 3));
        assert!(key_pages(0, page).is_empty());
        // paper too small for one row still ends
        assert_eq!(key_pages(3, (10., 5.)).len(), 3);
    }

    fn svg_of(rows: &[KeyRow], line: bool) -> String {
        let layout = key_under(rows.len(), 273., 1e6).unwrap();
        key_svg(rows, &layout, UnitSystem::Metric, line)
    }

    #[test]
    fn the_key_is_safe_and_complete() {
        let rows = key_rows(&shrubs(&["<b>&\"", "Hosta", "Hosta"]));
        let svg = svg_of(&rows, false);
        assert!(!svg.contains("<b>") && svg.contains("&lt;b&gt;&amp;"));
        for part in [
            EN.plant_key,
            ">Ho<",
            ">Hosta<",
            "2 plants",
            "1 plant ",
            "60 cm",
        ] {
            assert!(svg.contains(part), "{part}");
        }
        assert_eq!(svg.matches("cat-shrub").count(), rows.len());
    }

    #[test]
    fn long_names_stay_in_their_column() {
        let svg = svg_of(&key_rows(&shrubs(&[&"Wisteria".repeat(10)])), false);
        assert!(svg.contains('…'));
        assert!(!svg.contains(&"Wisteria".repeat(5)));
    }

    #[test]
    fn a_black_line_key_has_no_colour() {
        let mut rows = key_rows(&shrubs(&["Rose"]));
        rows[0].flower = Some(Color(200, 40, 90, 255));
        assert!(svg_of(&rows, false).contains("rgba("));
        let line = svg_of(&rows, true);
        assert!(!line.contains("rgb") && !line.contains('#') && line.contains("bloom"));
    }

    #[test]
    fn wide_letters_are_cut_sooner() {
        let room = 40.0;
        // the widest each may be in a bold system font, in ems
        for (letter, em) in [
            ('W', 1.0),
            ('H', 0.76),
            ('m', 0.9),
            ('花', 1.0),
            ('🌷', 1.3),
        ] {
            let cut = fitted(&letter.to_string().repeat(60), NAME_TEXT, room);
            let letters = cut.chars().count() - 1;
            assert!(cut.ends_with('…') && letters > 5, "{cut}");
            assert!((letters as f64 * em + 1.0) * NAME_TEXT <= room, "{cut}");
        }
        assert_eq!(fitted("Hardy Geranium", NAME_TEXT, room), "Hardy Geranium");
        assert_eq!(fitted("あじさい", NAME_TEXT, room), "あじさい");
    }
}
