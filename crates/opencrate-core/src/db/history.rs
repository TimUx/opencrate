// SPDX-License-Identifier: GPL-3.0-or-later
//! Undo/redo for edits made through one [`Library`] connection.
//!
//! Temporary triggers (they live only in this connection and never change the library file)
//! record, for every row an edit inserts, updates or deletes, the SQL statement that reverts it.
//! An undo step runs these statements in reverse order; the triggers record that replay too,
//! which becomes the redo step. Updates record only the columns that changed, so undoing a
//! rating change does not touch BPM or analysis results written in the meantime.
//!
//! Only changes made inside [`History::record`] are recorded. Imports and analysis are not
//! undoable; callers clear the history after them ([`History::clear`]).

use std::time::{Duration, Instant};

use serde::Serialize;

use super::Library;
use crate::Result;

/// Undo steps kept; older ones are dropped.
const LIMIT: usize = 100;
/// Repeated edits of the same kind on the same object within this time merge into one step
/// (e.g. nudging the beat grid with several clicks).
const MERGE_WINDOW: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone)]
struct Step {
    action: String,
    key: Option<i64>,
    /// Range of `undo_log.seq` holding the reverting statements.
    first: i64,
    last: i64,
    at: Instant,
}

/// What can be undone/redone next (the action names given to [`History::record`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct HistoryInfo {
    pub undo: Option<String>,
    pub redo: Option<String>,
}

#[derive(Debug, Default)]
pub struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// Whether the triggers exist on the connection.
    ready: bool,
}

impl History {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn info(&self) -> HistoryInfo {
        HistoryInfo {
            undo: self.undo.last().map(|s| s.action.clone()),
            redo: self.redo.last().map(|s| s.action.clone()),
        }
    }

    /// Runs the edit `f` atomically and records it as one undo step named `action`. `key`
    /// identifies the edited object for merging repeated edits ([`MERGE_WINDOW`]); `None`
    /// never merges. Clears the redo steps if anything changed.
    pub fn record<T>(
        &mut self,
        lib: &Library,
        action: &str,
        key: Option<i64>,
        f: impl FnOnce(&Library) -> Result<T>,
    ) -> Result<T> {
        self.prepare(lib)?;
        let before = last_seq(lib)?;
        let value = lib.transaction(|lib| {
            set_active(lib, true)?;
            let r = f(lib);
            set_active(lib, false)?;
            r
        })?;
        let last = last_seq(lib)?;
        if last == before {
            return Ok(value);
        }
        self.drop_steps(lib, Which::Redo)?;
        let now = Instant::now();
        match self.undo.last_mut() {
            Some(top)
                if key.is_some()
                    && top.key == key
                    && top.action == action
                    && now.duration_since(top.at) < MERGE_WINDOW =>
            {
                top.last = last;
                top.at = now;
            }
            _ => {
                self.undo.push(Step {
                    action: action.to_string(),
                    key,
                    first: before + 1,
                    last,
                    at: now,
                });
                if self.undo.len() > LIMIT {
                    let old = self.undo.remove(0);
                    delete_range(lib, old.first, old.last)?;
                }
            }
        }
        Ok(value)
    }

    /// Reverts the last step; returns its action name, or `None` if there is nothing to undo.
    pub fn undo(&mut self, lib: &Library) -> Result<Option<String>> {
        self.replay(lib, Which::Undo)
    }

    /// Repeats the last undone step.
    pub fn redo(&mut self, lib: &Library) -> Result<Option<String>> {
        self.replay(lib, Which::Redo)
    }

    /// Forgets all steps (after imports, analysis or other changes not made through `record`).
    pub fn clear(&mut self, lib: &Library) -> Result<()> {
        self.undo.clear();
        self.redo.clear();
        if self.ready {
            lib.conn.execute("DELETE FROM temp.undo_log", [])?;
        }
        Ok(())
    }

    fn replay(&mut self, lib: &Library, which: Which) -> Result<Option<String>> {
        let Some(step) = self.stack(which).last().cloned() else {
            return Ok(None);
        };
        self.prepare(lib)?;
        let before = last_seq(lib)?;
        lib.transaction(|lib| {
            // A statement may briefly leave a child row without its parent (cascades are
            // recorded row by row); the constraints are checked when the replay is complete.
            lib.conn.pragma_update(None, "defer_foreign_keys", true)?;
            let sql: Vec<String> = lib
                .conn
                .prepare(
                    "SELECT sql FROM temp.undo_log WHERE seq BETWEEN ?1 AND ?2 ORDER BY seq DESC",
                )?
                .query_map([step.first, step.last], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            set_active(lib, true)?;
            for s in &sql {
                lib.conn.execute(s, [])?;
            }
            set_active(lib, false)?;
            delete_range(lib, step.first, step.last)
        })?;
        self.stack(which).pop();
        let last = last_seq(lib)?;
        let opposite = match which {
            Which::Undo => &mut self.redo,
            Which::Redo => &mut self.undo,
        };
        if last > before {
            opposite.push(Step {
                first: before + 1,
                last,
                // A replayed step never merges with a later edit.
                key: None,
                at: Instant::now(),
                ..step.clone()
            });
        }
        Ok(Some(step.action))
    }

    fn stack(&mut self, which: Which) -> &mut Vec<Step> {
        match which {
            Which::Undo => &mut self.undo,
            Which::Redo => &mut self.redo,
        }
    }

    fn drop_steps(&mut self, lib: &Library, which: Which) -> Result<()> {
        for s in std::mem::take(self.stack(which)) {
            delete_range(lib, s.first, s.last)?;
        }
        Ok(())
    }

    /// Creates the log table and the triggers on this connection (once).
    fn prepare(&mut self, lib: &Library) -> Result<()> {
        if self.ready {
            return Ok(());
        }
        let mut sql = String::from(
            "CREATE TEMP TABLE IF NOT EXISTS undo_log (seq INTEGER PRIMARY KEY, sql TEXT NOT NULL);
             CREATE TEMP TABLE IF NOT EXISTS undo_state (active INTEGER NOT NULL);
             INSERT INTO undo_state SELECT 0 WHERE NOT EXISTS (SELECT 1 FROM undo_state);\n",
        );
        let tables: Vec<String> = lib
            .conn
            .prepare("SELECT name FROM main.sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for table in &tables {
            sql += &triggers(lib, table)?;
        }
        lib.conn.execute_batch(&sql)?;
        self.ready = true;
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Which {
    Undo,
    Redo,
}

fn set_active(lib: &Library, on: bool) -> Result<()> {
    lib.conn
        .execute("UPDATE temp.undo_state SET active = ?1", [on])?;
    Ok(())
}

fn last_seq(lib: &Library) -> Result<i64> {
    Ok(lib
        .conn
        .query_row("SELECT coalesce(max(seq), 0) FROM temp.undo_log", [], |r| {
            r.get(0)
        })?)
}

fn delete_range(lib: &Library, first: i64, last: i64) -> Result<()> {
    lib.conn.execute(
        "DELETE FROM temp.undo_log WHERE seq BETWEEN ?1 AND ?2",
        [first, last],
    )?;
    Ok(())
}

/// SQL literal of `row.col`. Reals are printed with 17 digits, which `quote()` does not
/// guarantee, so positions (part of the beat grid's key) round-trip exactly.
fn literal(row: &str, col: &str) -> String {
    format!(
        "CASE typeof({row}.\"{col}\") WHEN 'real' THEN printf('%!.17g', {row}.\"{col}\") \
         ELSE quote({row}.\"{col}\") END"
    )
}

/// The three recording triggers of `table`.
fn triggers(lib: &Library, table: &str) -> Result<String> {
    let cols: Vec<(String, i64)> = lib
        .conn
        .prepare("SELECT name, pk FROM pragma_table_info(?1) ORDER BY cid")?
        .query_map([table], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut pk: Vec<&(String, i64)> = cols.iter().filter(|c| c.1 > 0).collect();
    pk.sort_by_key(|c| c.1);
    let pk: Vec<&str> = if pk.is_empty() {
        vec!["rowid"]
    } else {
        pk.iter().map(|c| c.0.as_str()).collect()
    };
    let names: Vec<&str> = cols.iter().map(|c| c.0.as_str()).collect();
    let quoted = |s: &str| s.replace('\'', "''");
    let t = quoted(table);
    let where_ = |row: &str| {
        pk.iter()
            .map(|c| format!("'\"{c}\" = ' || {}", literal(row, c)))
            .collect::<Vec<_>>()
            .join(" || ' AND ' || ")
    };
    let col_list = names
        .iter()
        .map(|c| format!("\"{c}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let values = names
        .iter()
        .map(|c| literal("OLD", c))
        .collect::<Vec<_>>()
        .join(" || ', ' || ");
    let changed = names
        .iter()
        .map(|c| format!("OLD.\"{c}\" IS NOT NEW.\"{c}\""))
        .collect::<Vec<_>>()
        .join(" OR ");
    let sets = names
        .iter()
        .map(|c| {
            format!(
                "CASE WHEN OLD.\"{c}\" IS NOT NEW.\"{c}\" THEN '\"{c}\" = ' || {} || ', ' ELSE '' END",
                literal("OLD", c)
            )
        })
        .collect::<Vec<_>>()
        .join(" || ");
    let active = "(SELECT active FROM temp.undo_state)";
    Ok(format!(
        "CREATE TEMP TRIGGER IF NOT EXISTS \"undo_{t}_insert\" AFTER INSERT ON main.\"{t}\" WHEN {active}
         BEGIN INSERT INTO undo_log (sql) VALUES ('DELETE FROM main.\"{t}\" WHERE ' || {w_new}); END;
         CREATE TEMP TRIGGER IF NOT EXISTS \"undo_{t}_update\" AFTER UPDATE ON main.\"{t}\" WHEN {active} AND ({changed})
         BEGIN INSERT INTO undo_log (sql) VALUES ('UPDATE main.\"{t}\" SET ' || rtrim({sets}, ', ') || ' WHERE ' || {w_new}); END;
         CREATE TEMP TRIGGER IF NOT EXISTS \"undo_{t}_delete\" AFTER DELETE ON main.\"{t}\" WHEN {active}
         BEGIN INSERT INTO undo_log (sql) VALUES ('INSERT INTO main.\"{t}\" ({col_list}) VALUES (' || {values} || ')'); END;\n",
        w_new = where_("NEW"),
        col_list = quoted(&col_list),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BeatMarker, Cue, NodeKind, Track};

    fn track(lib: &Library, path: &str) -> i64 {
        lib.insert_track(&Track::new(path)).unwrap()
    }

    #[test]
    fn undo_and_redo_metadata_edit() {
        let lib = Library::open_in_memory().unwrap();
        let id = track(&lib, "/a.mp3");
        let mut h = History::new();
        assert_eq!(h.info(), HistoryInfo::default());
        h.record(&lib, "update_track", Some(id), |lib| {
            let mut t = lib.track(id)?.unwrap();
            t.title = "It's new".into();
            t.rating = 4;
            lib.update_track(&t)
        })
        .unwrap();
        assert_eq!(h.info().undo.as_deref(), Some("update_track"));

        // A change made outside `record` (e.g. analysis) is kept by the undo.
        let mut t = lib.track(id).unwrap().unwrap();
        t.bpm = Some(128.0);
        lib.update_track(&t).unwrap();

        assert_eq!(h.undo(&lib).unwrap().as_deref(), Some("update_track"));
        let t = lib.track(id).unwrap().unwrap();
        assert_eq!((t.title.as_str(), t.rating, t.bpm), ("", 0, Some(128.0)));
        assert_eq!(h.info().redo.as_deref(), Some("update_track"));

        h.redo(&lib).unwrap();
        let t = lib.track(id).unwrap().unwrap();
        assert_eq!((t.title.as_str(), t.rating), ("It's new", 4));
        assert_eq!(h.undo(&lib).unwrap().as_deref(), Some("update_track"));
        assert_eq!(h.undo(&lib).unwrap(), None);
    }

    #[test]
    fn deleting_a_track_restores_cues_grid_and_lists() {
        let lib = Library::open_in_memory().unwrap();
        let id = track(&lib, "/a.mp3");
        let mut c = Cue::memory(1.0);
        c.label = "Drop".into();
        lib.set_cues(id, &[c]).unwrap();
        let grid = [BeatMarker {
            position_sec: 0.123_456_789_012_345_67,
            bpm: 123.456_789_012_345,
            beat_in_bar: 2,
        }];
        lib.set_beat_markers(id, &grid).unwrap();
        let list = lib.create_node(None, "Party", NodeKind::Playlist).unwrap();
        lib.add_tracks_to_node(list, &[id, id]).unwrap();

        let mut h = History::new();
        h.record(&lib, "delete_tracks", None, |lib| lib.delete_track(id))
            .unwrap();
        assert!(lib.track(id).unwrap().is_none());

        h.undo(&lib).unwrap();
        assert!(lib.track(id).unwrap().is_some());
        assert_eq!(lib.cues(id).unwrap()[0].label, "Drop");
        assert_eq!(lib.beat_markers(id).unwrap(), grid);
        assert_eq!(lib.node_tracks(list).unwrap(), vec![id, id]);

        // Redo deletes again, then the grid can be edited and undone by its exact key.
        h.redo(&lib).unwrap();
        assert!(lib.track(id).unwrap().is_none());
        h.undo(&lib).unwrap();
        h.record(&lib, "set_beat_markers", Some(id), |lib| {
            lib.set_beat_markers(id, &[])
        })
        .unwrap();
        h.undo(&lib).unwrap();
        assert_eq!(lib.beat_markers(id).unwrap(), grid);
    }

    #[test]
    fn tree_edits_and_merging() {
        let lib = Library::open_in_memory().unwrap();
        let mut h = History::new();
        let folder = h
            .record(&lib, "create_node", None, |lib| {
                lib.create_node(None, "Sets", NodeKind::Folder)
            })
            .unwrap();
        let list = lib.create_node(Some(folder), "Friday", NodeKind::Playlist);
        let list = list.unwrap();
        h.record(&lib, "delete_node", None, |lib| lib.delete_node(folder))
            .unwrap();
        assert!(lib.all_nodes().unwrap().is_empty());
        h.undo(&lib).unwrap();
        let names: Vec<String> = lib
            .all_nodes()
            .unwrap()
            .into_iter()
            .map(|n| n.name)
            .collect();
        assert_eq!(names, ["Sets", "Friday"]);
        assert!(lib.all_nodes().unwrap().iter().any(|n| n.id == list));

        // Two quick edits of the same kind on the same object are one step.
        for name in ["A", "B"] {
            h.record(&lib, "rename_node", Some(list), |lib| {
                lib.rename_node(list, name)
            })
            .unwrap();
        }
        h.undo(&lib).unwrap();
        assert!(lib.all_nodes().unwrap().iter().any(|n| n.name == "Friday"));
        // A failed edit records nothing.
        assert!(
            h.record(&lib, "rename_node", None, |lib| lib.rename_node(9999, "x"))
                .is_err()
        );
        // A new edit clears redo; nothing-changing edits are not recorded.
        h.record(&lib, "rename_node", None, |lib| lib.rename_node(list, "C"))
            .unwrap();
        assert_eq!(h.info().redo, None);
        h.record(&lib, "rename_node", None, |lib| lib.rename_node(list, "C"))
            .unwrap();
        h.undo(&lib).unwrap();
        assert!(lib.all_nodes().unwrap().iter().any(|n| n.name == "Friday"));

        h.clear(&lib).unwrap();
        assert_eq!(h.info(), HistoryInfo::default());
    }
}
