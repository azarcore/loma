//! The plant key of a print or picture: every kind of plant on the plan, with
//! the short code that stands for it there.

use std::collections::HashMap;

use loma_core::model::{Color, Document, ObjectId, ObjectKind, PlantCategory, PlantSymbol};
use loma_core::units::{UnitSystem, format_length};

use crate::strings::{EN, category_label};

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
}
