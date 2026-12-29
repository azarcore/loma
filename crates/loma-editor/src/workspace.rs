//! What the tool panel remembers between visits.

use crate::tool_list::GroupId;

/// Windows narrower than this (px) start with the panel shrunk.
const ROOMY_PX: f64 = 1280.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelSize {
    Full,
    Shrunk,
    Hidden,
}

impl PanelSize {
    /// The word it is remembered by.
    pub fn saved(self) -> &'static str {
        match self {
            PanelSize::Full => "full",
            PanelSize::Shrunk => "shrunk",
            PanelSize::Hidden => "hidden",
        }
    }
}

/// How the panel starts: as it was left, or by the window's width.
pub fn starting_panel(saved: Option<&str>, window_width: f64) -> PanelSize {
    [PanelSize::Full, PanelSize::Shrunk, PanelSize::Hidden]
        .into_iter()
        .find(|size| saved == Some(size.saved()))
        .unwrap_or(if window_width < ROOMY_PX {
            PanelSize::Shrunk
        } else {
            PanelSize::Full
        })
}

const GROUPS: [(GroupId, &str); 6] = [
    (GroupId::Ground, "ground"),
    (GroupId::Lines, "lines"),
    (GroupId::Things, "things"),
    (GroupId::Notes, "notes"),
    (GroupId::Openings, "openings"),
    (GroupId::Rooms, "rooms"),
];

/// The folded groups, from their saved words; unknown words are left out.
pub fn read_folds(saved: Option<&str>) -> Vec<GroupId> {
    saved
        .unwrap_or_default()
        .split(',')
        .filter_map(|word| GROUPS.iter().find(|g| g.1 == word).map(|g| g.0))
        .collect()
}

pub fn write_folds(folds: &[GroupId]) -> String {
    let words: Vec<&str> = GROUPS
        .iter()
        .filter(|g| folds.contains(&g.0))
        .map(|g| g.1)
        .collect();
    words.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_starts_shrunk_on_small_windows() {
        assert_eq!(starting_panel(None, 1279.0), PanelSize::Shrunk);
        assert_eq!(starting_panel(None, 1280.0), PanelSize::Full);
        assert_eq!(starting_panel(Some("hidden"), 1600.0), PanelSize::Hidden);
        assert_eq!(starting_panel(Some("rubbish"), 1600.0), PanelSize::Full);
        for size in [PanelSize::Full, PanelSize::Shrunk, PanelSize::Hidden] {
            assert_eq!(starting_panel(Some(size.saved()), 500.0), size);
        }
    }

    #[test]
    fn folds_survive_a_round_trip() {
        let folds = vec![GroupId::Ground, GroupId::Lines];
        assert_eq!(write_folds(&folds), "ground,lines");
        assert_eq!(read_folds(Some("ground,lines")), folds);
        assert_eq!(
            read_folds(Some("ground,moon,,notes")),
            vec![GroupId::Ground, GroupId::Notes]
        );
        assert!(read_folds(None).is_empty());
        assert!(read_folds(Some("")).is_empty());
    }
}
