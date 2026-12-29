//! The app's look keeps to a few sizes and stays readable. These tests read
//! the web app's stylesheet.

use std::collections::BTreeMap;

const SHEET: &str = include_str!("../../loma-web/style.css");

/// The stylesheet without comments and without the print rules (paper has
/// its own sizes).
fn screen_rules() -> String {
    let mut css = String::new();
    let mut rest = SHEET;
    while let Some(at) = rest.find("/*") {
        css.push_str(&rest[..at]);
        rest = rest[at..].split_once("*/").map_or("", |(_, after)| after);
    }
    css.push_str(rest);
    while let Some(start) = css.find("@media print") {
        let mut depth = 0;
        let end = css[start..]
            .char_indices()
            .find_map(|(i, c)| {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(start + i + 1);
                        }
                    }
                    _ => {}
                }
                None
            })
            .expect("the print block ends");
        css.replace_range(start..end, "");
    }
    css
}

/// Every `selector { declarations }`, those inside media blocks too.
fn rules() -> Vec<(String, Vec<(String, String)>)> {
    screen_rules()
        .split('}')
        .filter_map(|part| {
            let (before, body) = part.rsplit_once('{')?;
            let selector = before.rsplit('{').next()?.trim().to_string();
            let declarations = body
                .split(';')
                .filter_map(|d| d.split_once(':'))
                .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
                .collect();
            Some((selector, declarations))
        })
        .collect()
}

#[test]
fn four_text_sizes() {
    let mut odd = Vec::new();
    for (selector, declarations) in rules() {
        if selector == ".compass-n" {
            continue; // drawn on the compass, in its own units
        }
        for (name, value) in declarations {
            let size = match name.as_str() {
                "font-size" => value.clone(),
                "font" => match value.split(' ').find(|w| w.contains("px")) {
                    Some(w) => w.split('/').next().unwrap().to_string(),
                    None => continue,
                },
                _ => continue,
            };
            if !["0", "11px", "12px", "13px", "15px"].contains(&size.as_str()) {
                odd.push(format!("{selector}: {size}"));
            }
        }
    }
    assert!(odd.is_empty(), "{odd:#?}");
}

#[test]
fn two_corner_sizes() {
    let mut odd = Vec::new();
    for (selector, declarations) in rules() {
        for (name, value) in declarations {
            let known = value
                .split(' ')
                .all(|v| ["0", "4px", "8px", "50%"].contains(&v));
            if name.contains("radius") && !known {
                odd.push(format!("{selector}: {value}"));
            }
        }
    }
    assert!(odd.is_empty(), "{odd:#?}");
}

fn colours(selector: &str) -> BTreeMap<String, String> {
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

fn themes() -> [(&'static str, BTreeMap<String, String>); 3] {
    [
        ("light", colours(":root,\nsvg.plan[data-theme=\"light\"]")),
        (
            "dark, chosen by the device",
            colours(":root:not([data-theme=\"light\"])"),
        ),
        ("dark, chosen here", colours(":root[data-theme=\"dark\"]")),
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

fn assert_contrast(pairs: &[(&str, &str)], least: f64) {
    let mut low = Vec::new();
    for (theme, set) in themes() {
        for (ink, ground) in pairs {
            let of = |name: &str| {
                luminance(
                    set.get(name)
                        .unwrap_or_else(|| panic!("no {name} in {theme}")),
                )
            };
            let (a, b) = (of(ink), of(ground));
            let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            if contrast < least {
                low.push(format!("{theme}: {ink} on {ground} is {contrast:.2}"));
            }
        }
    }
    assert!(low.is_empty(), "{low:#?}");
}

#[test]
fn panel_text_reads() {
    assert_contrast(
        &[
            ("--text", "--card"),
            ("--text", "--tile"),
            ("--text", "--desk"),
            ("--muted", "--card"),
            ("--muted", "--tile"),
            ("--muted", "--desk"),
            ("--accent-strong", "--accent-tint"),
            ("--accent-strong", "--card"),
            ("--on-accent", "--accent"),
            ("--error", "--card"),
        ],
        4.5,
    );
}

#[test]
fn edges_show() {
    assert_contrast(
        &[
            ("--plot-edge", "--desk"),
            ("--plot-edge", "--plot"),
            ("--field", "--card"),
            ("--field", "--tile"),
        ],
        3.0,
    );
}
