//! The plan's colours live in the web app's stylesheet. These tests keep the
//! light and dark sets complete, in step, and readable.

use std::collections::BTreeMap;

const SHEET: &str = include_str!("../../loma-web/style.css");
const GROUNDS: [&str; 9] = [
    "--plot",
    "--g-soil",
    "--g-lawn",
    "--g-paving",
    "--g-gravel",
    "--g-water",
    "--g-other",
    "--g-shed",
    "--g-path",
];

/// The custom properties declared in the first block after `selector`.
fn block(selector: &str) -> BTreeMap<String, String> {
    let start = SHEET
        .find(selector)
        .unwrap_or_else(|| panic!("no {selector}"));
    let open = start + SHEET[start..].find('{').unwrap() + 1;
    let close = open + SHEET[open..].find('}').unwrap();
    SHEET[open..close]
        .split(';')
        .filter_map(|line| {
            let at = line.find("--")?;
            let (name, value) = line[at..].split_once(':')?;
            Some((name.trim().to_string(), value.trim().to_lowercase()))
        })
        .collect()
}

fn light() -> BTreeMap<String, String> {
    block(":root,\nsvg.plan[data-theme=\"light\"]")
}

fn dark_blocks() -> [BTreeMap<String, String>; 2] {
    [
        block(":root:not([data-theme=\"light\"])"),
        block(":root[data-theme=\"dark\"]"),
    ]
}

fn luminance(hex: &str) -> f64 {
    let channel = |i: usize| {
        let c = f64::from(u8::from_str_radix(&hex[i..i + 2], 16).unwrap()) / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5)
}

fn contrast(a: &str, b: &str) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
fn both_dark_blocks_agree() {
    let plan = |b: &BTreeMap<String, String>| -> BTreeMap<String, String> {
        b.iter()
            .filter(|(k, _)| {
                k.starts_with("--g-")
                    || k.starts_with("--p-")
                    || k.starts_with("--plan-")
                    || *k == "--plot"
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    };
    let light = plan(&light());
    let [a, b] = dark_blocks().map(|b| plan(&b));
    assert!(light.len() > 20, "only {} plan colours", light.len());
    assert_eq!(a, b);
    assert!(
        light.keys().eq(a.keys()),
        "light and dark name the same colours"
    );
}

#[test]
fn ink_reads_on_every_ground() {
    let [dark, _] = dark_blocks();
    for set in [light(), dark] {
        for g in GROUNDS {
            let c = contrast(&set["--plan-ink"], &set[g]);
            assert!(c >= 3.0, "ink on {g}: {c:.1}");
        }
    }
}

#[test]
fn labels_read_on_every_ground() {
    let [dark, _] = dark_blocks();
    for set in [light(), dark] {
        for g in GROUNDS {
            let c = contrast(&set["--text"], &set[g]);
            assert!(c >= 4.5, "text on {g}: {c:.1}");
        }
    }
}

#[test]
fn black_line_replaces_every_plan_colour_with_ink_or_paper() {
    let line = block("svg.plan[data-style=\"line\"]");
    for name in light().keys().filter(|k| {
        k.starts_with("--g-")
            || k.starts_with("--p-")
            || k.starts_with("--plot")
            || ["--plan-ink", "--text", "--accent", "--accent-strong"].contains(&k.as_str())
    }) {
        let colour = line
            .get(name)
            .unwrap_or_else(|| panic!("{name} keeps its colour"));
        assert!(
            ["#1c241e", "#ffffff"].contains(&colour.as_str()),
            "{name}: {colour}"
        );
    }
    // it has to come after the light colours, which are just as specific
    let last_light = SHEET.rfind("svg.plan[data-theme=\"light\"]").unwrap();
    assert!(SHEET.find("svg.plan[data-style=\"line\"]").unwrap() > last_light);
}
