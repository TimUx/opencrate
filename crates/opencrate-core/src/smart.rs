// SPDX-License-Identifier: GPL-3.0-or-later
//! Smart playlists: playlists whose tracks follow rules ("genre contains House, BPM 120–126,
//! rating at least 4"). The result is stored as the playlist's tracks, so every export sees a
//! normal playlist; [`refresh_all`] brings the results up to date after changes.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::db::Library;
use crate::key::Key;
use crate::model::{NodeId, NodeKind, Rgb, Track, TrackId};
use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SmartRules {
    /// `true`: every condition must hold; `false`: at least one.
    #[serde(default = "yes")]
    pub match_all: bool,
    /// No conditions = all tracks.
    #[serde(default)]
    pub conditions: Vec<Condition>,
    #[serde(default)]
    pub sort: SortBy,
    #[serde(default)]
    pub descending: bool,
    /// At most this many tracks (after sorting).
    #[serde(default)]
    pub limit: Option<u32>,
}

fn yes() -> bool {
    true
}

impl Default for SmartRules {
    fn default() -> Self {
        Self {
            match_all: true,
            conditions: Vec::new(),
            sort: SortBy::default(),
            descending: false,
            limit: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextField {
    Artist,
    Title,
    Album,
    Genre,
    Comment,
    /// File path (folder names included).
    Path,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextOp {
    Contains,
    NotContains,
    Is,
    IsNot,
}

/// One rule. Ranges are inclusive; a missing bound is open. Tracks without the value (no BPM,
/// no key …) never match a range or set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Condition {
    Text {
        field: TextField,
        op: TextOp,
        value: String,
    },
    Bpm {
        min: Option<f64>,
        max: Option<f64>,
    },
    /// Key is one of these (`0..=23`).
    Key {
        keys: Vec<u8>,
    },
    /// At least this many stars.
    Rating {
        min: u8,
    },
    Year {
        min: Option<i32>,
        max: Option<i32>,
    },
    /// Seconds.
    Duration {
        min: Option<f64>,
        max: Option<f64>,
    },
    /// Added to the library within the last `days` days.
    Added {
        days: u32,
    },
    /// Track colour; `None` = no colour.
    Color {
        color: Option<Rgb>,
    },
    /// In (or with `not`, not in) another playlist or crate.
    List {
        node: NodeId,
        #[serde(default)]
        not: bool,
    },
    Analyzed {
        value: bool,
    },
    /// Energy level 1–10.
    Energy {
        min: Option<u8>,
        max: Option<u8>,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortBy {
    #[default]
    Artist,
    Title,
    Bpm,
    Key,
    Rating,
    Year,
    DateAdded,
    Duration,
    Energy,
}

/// What a condition needs besides the track itself.
struct Context {
    now: i64,
    lists: HashMap<NodeId, HashSet<TrackId>>,
}

fn range<T: PartialOrd + Copy>(v: Option<T>, min: Option<T>, max: Option<T>) -> bool {
    match v {
        Some(v) => min.is_none_or(|m| v >= m) && max.is_none_or(|m| v <= m),
        None => false,
    }
}

impl Condition {
    fn matches(&self, t: &Track, cx: &Context) -> bool {
        match self {
            Condition::Text { field, op, value } => {
                let have = match field {
                    TextField::Artist => &t.artist,
                    TextField::Title => &t.title,
                    TextField::Album => &t.album,
                    TextField::Genre => &t.genre,
                    TextField::Comment => &t.comment,
                    TextField::Path => &t.path,
                }
                .to_lowercase();
                let want = value.trim().to_lowercase();
                match op {
                    TextOp::Contains => have.contains(&want),
                    TextOp::NotContains => !have.contains(&want),
                    TextOp::Is => have.trim() == want,
                    TextOp::IsNot => have.trim() != want,
                }
            }
            Condition::Bpm { min, max } => range(t.bpm, *min, *max),
            Condition::Key { keys } => t.key.is_some_and(|k| keys.contains(&k.value())),
            Condition::Rating { min } => t.rating >= *min,
            Condition::Year { min, max } => range(t.year, *min, *max),
            Condition::Duration { min, max } => range(t.duration_sec, *min, *max),
            Condition::Added { days } => t.date_added >= cx.now - i64::from(*days) * 86_400,
            Condition::Color { color } => t.color == *color,
            Condition::List { node, not } => {
                cx.lists.get(node).is_some_and(|l| l.contains(&t.id)) != *not
            }
            Condition::Analyzed { value } => t.analyzed_at.is_some() == *value,
            Condition::Energy { min, max } => range(t.energy, *min, *max),
        }
    }
}

fn key_order(k: Option<Key>) -> (u8, u8) {
    // Camelot order: 1A, 1B, 2A … ; tracks without key last.
    k.map_or((u8::MAX, 0), |k| {
        (k.camelot_number(), u8::from(!k.is_minor()))
    })
}

fn compare(a: &Track, b: &Track, by: SortBy) -> std::cmp::Ordering {
    let text = |x: &str, y: &str| x.to_lowercase().cmp(&y.to_lowercase());
    let num = |x: Option<f64>, y: Option<f64>| match (x, y) {
        (Some(x), Some(y)) => x.total_cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    };
    match by {
        SortBy::Artist => text(&a.artist, &b.artist).then_with(|| text(&a.title, &b.title)),
        SortBy::Title => text(&a.title, &b.title),
        SortBy::Bpm => num(a.bpm, b.bpm),
        SortBy::Key => key_order(a.key).cmp(&key_order(b.key)),
        SortBy::Rating => a.rating.cmp(&b.rating),
        SortBy::Year => num(a.year.map(f64::from), b.year.map(f64::from)),
        SortBy::DateAdded => a.date_added.cmp(&b.date_added),
        SortBy::Duration => num(a.duration_sec, b.duration_sec),
        SortBy::Energy => num(a.energy.map(f64::from), b.energy.map(f64::from)),
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn context(lib: &Library, rules: &SmartRules) -> Result<Context> {
    let mut lists = HashMap::new();
    for c in &rules.conditions {
        if let Condition::List { node, .. } = c {
            lists.insert(*node, lib.node_tracks(*node)?.into_iter().collect());
        }
    }
    Ok(Context { now: now(), lists })
}

/// The tracks the rules select, in their order.
pub fn select(lib: &Library, rules: &SmartRules, tracks: &[Track]) -> Result<Vec<TrackId>> {
    let cx = context(lib, rules)?;
    let mut found: Vec<&Track> = tracks
        .iter()
        .filter(|t| {
            let mut each = rules.conditions.iter().map(|c| c.matches(t, &cx));
            if rules.conditions.is_empty() {
                true
            } else if rules.match_all {
                each.all(|m| m)
            } else {
                each.any(|m| m)
            }
        })
        .collect();
    found.sort_by(|a, b| {
        let o = compare(a, b, rules.sort);
        if rules.descending { o.reverse() } else { o }
    });
    if let Some(n) = rules.limit {
        found.truncate(n as usize);
    }
    Ok(found.into_iter().map(|t| t.id).collect())
}

/// Number of tracks (and the first few ids) the rules would select now.
pub fn preview(lib: &Library, rules: &SmartRules) -> Result<Vec<TrackId>> {
    select(lib, rules, &lib.tracks()?)
}

/// Rules of a smart playlist, `None` for other nodes.
pub fn rules(lib: &Library, id: NodeId) -> Result<Option<SmartRules>> {
    lib.smart_rules_json(id)?
        .map(|j| {
            serde_json::from_str(&j)
                .map_err(|e| Error::Invalid(format!("smart playlist {id}: {e}")))
        })
        .transpose()
}

/// Creates a smart playlist as last child of `parent` and fills it.
pub fn create(
    lib: &Library,
    parent: Option<NodeId>,
    name: &str,
    rules: &SmartRules,
) -> Result<NodeId> {
    lib.transaction(|lib| {
        let id = lib.create_node(parent, name, NodeKind::Playlist)?;
        set_rules(lib, id, rules)?;
        Ok(id)
    })
}

/// Changes the rules of a smart playlist (or makes a playlist smart) and fills it.
pub fn set_rules(lib: &Library, id: NodeId, rules: &SmartRules) -> Result<()> {
    let json = serde_json::to_string(rules).map_err(|e| Error::Invalid(e.to_string()))?;
    lib.transaction(|lib| {
        lib.set_smart_rules_json(id, &json)?;
        let list = select(lib, rules, &lib.tracks()?)?;
        lib.set_node_tracks(id, &list)
    })
}

/// Brings every smart playlist up to date; returns how many changed. Lists are evaluated in
/// creation order, so a rule on another smart playlist sees its fresh result if that one is
/// older.
pub fn refresh_all(lib: &Library) -> Result<usize> {
    let all = lib.all_smart_rules_json()?;
    if all.is_empty() {
        return Ok(0);
    }
    let tracks = lib.tracks()?;
    let mut changed = 0;
    for (id, json) in all {
        // A broken rule set leaves its list as it is.
        let Ok(rules) = serde_json::from_str::<SmartRules>(&json) else {
            tracing::warn!(id, "smart playlist with unreadable rules");
            continue;
        };
        let list = select(lib, &rules, &tracks)?;
        if lib.node_tracks(id)? != list {
            lib.set_node_tracks(id, &list)?;
            changed += 1;
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> (Library, Vec<TrackId>) {
        let lib = Library::open_in_memory().unwrap();
        let mut ids = Vec::new();
        for (i, (genre, bpm, rating, key)) in [
            ("Deep House", 122.0, 4, 21),
            ("Techno", 132.0, 5, 9),
            ("House", 125.0, 2, 21),
            ("Disco", 118.0, 4, 0),
        ]
        .into_iter()
        .enumerate()
        {
            let mut t = Track::new(format!("/m/{i}.mp3"));
            t.title = format!("T{i}");
            t.artist = format!("A{}", 3 - i);
            t.genre = genre.into();
            t.bpm = Some(bpm);
            t.rating = rating;
            t.key = Key::new(key);
            t.date_added = now() - i as i64 * 40 * 86_400;
            ids.push(lib.insert_track(&t).unwrap());
        }
        (lib, ids)
    }

    #[test]
    fn rules_select_sort_and_limit() {
        let (lib, ids) = library();
        let rules = SmartRules {
            conditions: vec![
                Condition::Text {
                    field: TextField::Genre,
                    op: TextOp::Contains,
                    value: "house".into(),
                },
                Condition::Bpm {
                    min: Some(120.0),
                    max: Some(126.0),
                },
            ],
            sort: SortBy::Bpm,
            descending: true,
            ..Default::default()
        };
        assert_eq!(preview(&lib, &rules).unwrap(), [ids[2], ids[0]]);

        let any = SmartRules {
            match_all: false,
            conditions: vec![
                Condition::Rating { min: 5 },
                Condition::Key { keys: vec![0] },
            ],
            ..Default::default()
        };
        // Sorted by artist: A0 (track 3), A2 (track 1).
        assert_eq!(preview(&lib, &any).unwrap(), [ids[3], ids[1]]);

        let recent = SmartRules {
            conditions: vec![Condition::Added { days: 50 }],
            sort: SortBy::DateAdded,
            limit: Some(1),
            ..Default::default()
        };
        assert_eq!(preview(&lib, &recent).unwrap(), [ids[1]]);
    }

    #[test]
    fn smart_lists_refresh_and_stay_out_of_imports() {
        let (lib, ids) = library();
        let top = SmartRules {
            conditions: vec![Condition::Rating { min: 4 }],
            sort: SortBy::Title,
            ..Default::default()
        };
        let id = create(&lib, None, "Top", &top).unwrap();
        assert!(lib.node(id).unwrap().unwrap().smart);
        assert_eq!(lib.node_tracks(id).unwrap(), [ids[0], ids[1], ids[3]]);
        assert_eq!(rules(&lib, id).unwrap(), Some(top));

        // A list on a list.
        let not_top = create(
            &lib,
            None,
            "Rest",
            &SmartRules {
                conditions: vec![Condition::List {
                    node: id,
                    not: true,
                }],
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(lib.node_tracks(not_top).unwrap(), [ids[2]]);

        let mut t = lib.track(ids[2]).unwrap().unwrap();
        t.rating = 5;
        lib.update_track(&t).unwrap();
        assert_eq!(refresh_all(&lib).unwrap(), 2);
        assert_eq!(lib.node_tracks(id).unwrap().len(), 4);
        assert!(lib.node_tracks(not_top).unwrap().is_empty());
        assert_eq!(refresh_all(&lib).unwrap(), 0);

        // Importers merging by name do not see smart playlists.
        assert!(
            lib.find_child_node(None, "Top", NodeKind::Playlist)
                .unwrap()
                .is_none()
        );
        lib.remove_smart_rules(id).unwrap();
        assert!(!lib.node(id).unwrap().unwrap().smart);
        assert_eq!(lib.node_tracks(id).unwrap().len(), 4);
    }

    #[test]
    fn rules_json_is_stable() {
        let json = r#"{"conditions":[{"type":"text","field":"genre","op":"is","value":"House"},
            {"type":"bpm","min":120,"max":null},{"type":"list","node":3}]}"#;
        let r: SmartRules = serde_json::from_str(json).unwrap();
        assert!(r.match_all);
        assert_eq!(r.sort, SortBy::Artist);
        assert_eq!(
            r.conditions[2],
            Condition::List {
                node: 3,
                not: false
            }
        );
    }
}
