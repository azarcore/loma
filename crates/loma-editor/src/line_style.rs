//! The black-line plan for printing: grounds told apart by pattern alone, in
//! one ink on white paper. World millimetres.

use std::fmt::Write as _;

pub const INK: &str = "#1c241e";
pub const PAPER: &str = "#ffffff";

/// (id, width, height, lines, filled dots) of each pattern.
const PATTERNS: [(&str, u32, u32, &str, &str); 7] = [
    // soil: sparse dots
    (
        "l-soil",
        700,
        700,
        "",
        "M110 150h1M430 80h1M610 340h1M250 460h1M510 620h1M60 600h1",
    ),
    // lawn: small tufts of grass
    (
        "l-lawn",
        900,
        800,
        "M116 200l-20 -52M150 200v-78M184 200l20 -52\
         M566 320l-20 -52M600 320v-78M634 320l20 -52\
         M296 600l-20 -52M330 600v-78M364 600l20 -52\
         M746 730l-20 -52M780 730v-78M814 730l20 -52",
        "",
    ),
    // paving: joints
    (
        "l-paving",
        1200,
        800,
        "M0 0H1200M0 400H1200M0 800H1200M0 0V400M600 0V400M1200 0V400M300 400V800M900 400V800",
        "",
    ),
    // gravel: small open stones of two sizes
    (
        "l-gravel",
        500,
        500,
        "M52 90a28 28 0 1 0 56 0a28 28 0 1 0 -56 0M272 60a18 18 0 1 0 36 0a18 18 0 1 0 -36 0\
         M392 210a28 28 0 1 0 56 0a28 28 0 1 0 -56 0M172 260a18 18 0 1 0 36 0a18 18 0 1 0 -36 0\
         M62 410a18 18 0 1 0 36 0a18 18 0 1 0 -36 0M292 400a28 28 0 1 0 56 0a28 28 0 1 0 -56 0",
        "",
    ),
    // water: broken waves
    (
        "l-water",
        1600,
        600,
        "M100 150q75 -60 150 0t150 0t150 0M900 150q75 -60 150 0t150 0M500 450q75 -60 150 0t150 0t150 0t150 0",
        "",
    ),
    // structures: boards
    ("l-shed", 400, 200, "M0 100H400", ""),
    // other ground: wide slanting lines
    (
        "l-other",
        600,
        600,
        "M-50 50L50 -50M0 600L600 0M550 650L650 550",
        "",
    ),
];

/// The smallest scale (1:100) at which the patterns are drawn in their true
/// size: smaller ones would fade away on paper.
const TRUE_TO: f64 = 100.0;

/// The patterns, as SVG `<pattern>` elements, for a copy where one mm of paper
/// stands for `world_per_paper` mm.
pub fn line_defs(world_per_paper: f64) -> String {
    let mut out = String::new();
    let grow = world_per_paper / TRUE_TO;
    let grow = if grow.is_finite() && grow > 1.0 {
        format!(r#" patternTransform="scale({grow})""#)
    } else {
        String::new()
    };
    for (id, w, h, lines, dots) in PATTERNS {
        let _ = write!(
            out,
            r#"<pattern id="{id}" width="{w}" height="{h}" patternUnits="userSpaceOnUse"{grow}><rect width="{w}" height="{h}" fill="{PAPER}"/>"#
        );
        for (d, width) in [(lines, 7), (dots, 22)] {
            if !d.is_empty() {
                let _ = write!(
                    out,
                    r#"<path d="{d}" fill="none" stroke="{INK}" stroke-width="{width}" stroke-linecap="round"/>"#
                );
            }
        }
        out.push_str("</pattern>");
    }
    out
}

/// The fill of a ground; `None` for what is left paper white.
pub fn line_material(class: &str) -> Option<&'static str> {
    Some(match class {
        "bed" => "url(#l-soil)",
        "lawn" => "url(#l-lawn)",
        "paving" => "url(#l-paving)",
        "gravel" => "url(#l-gravel)",
        "water" => "url(#l-water)",
        "structure" => "url(#l-shed)",
        "area" => "url(#l-other)",
        "stairs-treads" | "stairs-above" | "stairs-break" | "stairs-arrow" => "none",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLASSES: [&str; 7] = [
        "bed",
        "lawn",
        "paving",
        "gravel",
        "water",
        "structure",
        "area",
    ];

    /// The id a material's fill points to, and that pattern's text.
    fn pattern(class: &str) -> (String, String) {
        let fill = line_material(class).unwrap();
        let id = fill.trim_start_matches("url(#").trim_end_matches(')');
        let defs = line_defs(100.0);
        let at = defs.find(&format!("id=\"{id}\"")).expect(id);
        let end = at + defs[at..].find("</pattern>").unwrap();
        (id.to_string(), defs[at..end].to_string())
    }

    #[test]
    fn every_ground_has_its_own_pattern() {
        let mut bodies = std::collections::BTreeSet::new();
        for class in CLASSES {
            let (id, text) = pattern(class);
            let body = text.split_once('>').unwrap().1;
            assert!(body.starts_with("<rect "), "{id} starts with paper");
            assert!(body.contains(INK), "{id} is drawn");
            bodies.insert(text.replace(&id, ""));
        }
        assert_eq!(bodies.len(), CLASSES.len());
        assert_eq!(line_material("furniture"), None);
        // an arrow that turns must not cover the steps inside its turn
        for class in ["treads", "above", "break", "arrow"] {
            assert_eq!(line_material(&format!("stairs-{class}")), Some("none"));
        }
    }

    #[test]
    fn patterns_use_only_ink_and_paper() {
        let defs = line_defs(100.0);
        let mut rest = defs.as_str();
        while let Some(at) = rest.find("\"#") {
            let colour = &rest[at + 1..at + 8];
            assert!([INK, PAPER].contains(&colour), "{colour}");
            rest = &rest[at + 8..];
        }
        assert!(!defs.contains("var("));
    }

    #[test]
    fn copies_do_not_share_patterns() {
        let uses: String = CLASSES
            .iter()
            .map(|c| format!("<path fill=\"{}\"/>", line_material(c).unwrap()))
            .collect();
        let copy = crate::render::scope_ids(&format!("{}{uses}", line_defs(100.0)), "-out");
        for part in copy.split("url(#").skip(1) {
            let id = part.split(')').next().unwrap();
            assert!(id.ends_with("-out"));
            assert!(copy.contains(&format!("id=\"{id}\"")), "{id}");
        }
    }

    #[test]
    fn patterns_stay_visible_at_small_scales() {
        assert!(!line_defs(50.0).contains("patternTransform"));
        assert!(!line_defs(f64::NAN).contains("patternTransform"));
        // at 1:500 a line is as wide on paper as at 1:100
        let defs = line_defs(500.0);
        assert_eq!(defs.matches(r#"patternTransform="scale(5)""#).count(), 7);
    }
}
