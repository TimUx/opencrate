// SPDX-License-Identifier: GPL-3.0-or-later
//! Library tree: folders, playlists and crates.

use rusqlite::{OptionalExtension, Row, params};

use super::Library;
use crate::model::{Node, NodeId, NodeKind, TrackId};
use crate::{Error, Result};

/// Columns read by `node_from_row` (table alias `n`).
const COLUMNS: &str = "n.id, n.parent_id, n.name, n.kind, n.position, \
     EXISTS (SELECT 1 FROM smart_rules s WHERE s.node_id = n.id)";

fn node_from_row(r: &Row<'_>) -> rusqlite::Result<Node> {
    let kind: String = r.get(3)?;
    Ok(Node {
        id: r.get(0)?,
        parent_id: r.get(1)?,
        name: r.get(2)?,
        kind: NodeKind::parse(&kind).ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(
                3,
                rusqlite::types::Type::Text,
                format!("unknown node kind {kind}").into(),
            )
        })?,
        position: r.get(4)?,
        smart: r.get(5)?,
    })
}

impl Library {
    pub fn node(&self, id: NodeId) -> Result<Option<Node>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM nodes n WHERE n.id = ?1"),
                [id],
                node_from_row,
            )
            .optional()?)
    }

    fn require_node(&self, id: NodeId) -> Result<Node> {
        self.node(id)?.ok_or(Error::NotFound("node", id))
    }

    /// Children of `parent` (`None` = top level) in display order.
    pub fn child_nodes(&self, parent: Option<NodeId>) -> Result<Vec<Node>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM nodes n WHERE n.parent_id IS ?1 ORDER BY n.position, n.id"
        ))?;
        let rows = stmt.query_map([parent], node_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// All nodes, parents before children, siblings in display order (depth-first).
    pub fn all_nodes(&self) -> Result<Vec<Node>> {
        let mut out = Vec::new();
        let mut stack: Vec<Node> = self.child_nodes(None)?.into_iter().rev().collect();
        while let Some(node) = stack.pop() {
            stack.extend(self.child_nodes(Some(node.id))?.into_iter().rev());
            out.push(node);
        }
        Ok(out)
    }

    /// Finds a direct child of `parent` by name and kind (used by importers to merge). Smart
    /// playlists are left out: their tracks come from their rules.
    pub fn find_child_node(
        &self,
        parent: Option<NodeId>,
        name: &str,
        kind: NodeKind,
    ) -> Result<Option<Node>> {
        Ok(self
            .conn
            .query_row(
                &format!(
                    "SELECT {COLUMNS} FROM nodes n
                     WHERE n.parent_id IS ?1 AND n.name = ?2 AND n.kind = ?3
                       AND n.id NOT IN (SELECT node_id FROM smart_rules)
                     ORDER BY n.position LIMIT 1"
                ),
                params![parent, name, kind.as_str()],
                node_from_row,
            )
            .optional()?)
    }

    /// Creates a node as last child of `parent`. Only folders can have children.
    pub fn create_node(
        &self,
        parent: Option<NodeId>,
        name: &str,
        kind: NodeKind,
    ) -> Result<NodeId> {
        if name.trim().is_empty() {
            return Err(Error::Invalid("node name is empty".into()));
        }
        if let Some(p) = parent {
            if self.require_node(p)?.kind != NodeKind::Folder {
                return Err(Error::Invalid(format!("node {p} is not a folder")));
            }
        }
        self.conn.execute(
            "INSERT INTO nodes (parent_id, name, kind, position)
             VALUES (?1, ?2, ?3, (SELECT coalesce(max(position) + 1, 0) FROM nodes
                                  WHERE parent_id IS ?1))",
            params![parent, name, kind.as_str()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn rename_node(&self, id: NodeId, name: &str) -> Result<()> {
        if name.trim().is_empty() {
            return Err(Error::Invalid("node name is empty".into()));
        }
        if self.conn.execute(
            "UPDATE nodes SET name = ?2 WHERE id = ?1",
            params![id, name],
        )? == 0
        {
            return Err(Error::NotFound("node", id));
        }
        Ok(())
    }

    /// Moves a node to `new_parent` at `index` among its new siblings (clamped to the end).
    pub fn move_node(&self, id: NodeId, new_parent: Option<NodeId>, index: usize) -> Result<()> {
        self.require_node(id)?;
        // Walk up from the target: moving a folder into itself or a descendant would detach it.
        let mut cursor = new_parent;
        while let Some(p) = cursor {
            if p == id {
                return Err(Error::Invalid("cannot move a node into itself".into()));
            }
            let node = self.require_node(p)?;
            if cursor == new_parent && node.kind != NodeKind::Folder {
                return Err(Error::Invalid(format!("node {p} is not a folder")));
            }
            cursor = node.parent_id;
        }
        self.transaction(|lib| {
            let mut siblings: Vec<NodeId> = lib
                .child_nodes(new_parent)?
                .into_iter()
                .map(|n| n.id)
                .filter(|&n| n != id)
                .collect();
            siblings.insert(index.min(siblings.len()), id);
            let mut stmt = lib
                .conn
                .prepare_cached("UPDATE nodes SET parent_id = ?2, position = ?3 WHERE id = ?1")?;
            for (pos, sibling) in siblings.iter().enumerate() {
                stmt.execute(params![sibling, new_parent, pos as i64])?;
            }
            Ok(())
        })
    }

    /// Deletes a node, its descendants and their track lists (the tracks themselves stay).
    pub fn delete_node(&self, id: NodeId) -> Result<()> {
        if self.conn.execute("DELETE FROM nodes WHERE id = ?1", [id])? == 0 {
            return Err(Error::NotFound("node", id));
        }
        Ok(())
    }

    /// Track ids of a playlist (in order, may repeat) or crate.
    pub fn node_tracks(&self, id: NodeId) -> Result<Vec<TrackId>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT track_id FROM node_tracks WHERE node_id = ?1 ORDER BY position",
        )?;
        let rows = stmt.query_map([id], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Replaces the track list. Crates keep each track only once.
    pub fn set_node_tracks(&self, id: NodeId, tracks: &[TrackId]) -> Result<()> {
        let node = self.require_node(id)?;
        if !node.kind.holds_tracks() {
            return Err(Error::Invalid(format!("folder {id} cannot hold tracks")));
        }
        let mut list = tracks.to_vec();
        if node.kind == NodeKind::Crate {
            let mut seen = std::collections::HashSet::new();
            list.retain(|t| seen.insert(*t));
        }
        self.transaction(|lib| {
            lib.conn
                .execute("DELETE FROM node_tracks WHERE node_id = ?1", [id])?;
            let mut stmt = lib.conn.prepare_cached(
                "INSERT INTO node_tracks (node_id, position, track_id) VALUES (?1, ?2, ?3)",
            )?;
            for (pos, track) in list.iter().enumerate() {
                stmt.execute(params![id, pos as i64, track])?;
            }
            Ok(())
        })
    }

    /// Appends tracks (crates skip tracks they already contain).
    pub fn add_tracks_to_node(&self, id: NodeId, tracks: &[TrackId]) -> Result<()> {
        let mut list = self.node_tracks(id)?;
        list.extend_from_slice(tracks);
        self.set_node_tracks(id, &list)
    }

    /// Removes every occurrence of the given tracks from the node.
    pub fn remove_tracks_from_node(&self, id: NodeId, tracks: &[TrackId]) -> Result<()> {
        let mut list = self.node_tracks(id)?;
        list.retain(|t| !tracks.contains(t));
        self.set_node_tracks(id, &list)
    }

    /// Rules of a smart playlist (JSON, see `smart.rs`); `None` for other nodes.
    pub fn smart_rules_json(&self, id: NodeId) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT rules FROM smart_rules WHERE node_id = ?1",
                [id],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Makes a playlist smart (or changes its rules).
    pub fn set_smart_rules_json(&self, id: NodeId, rules: &str) -> Result<()> {
        if self.require_node(id)?.kind != NodeKind::Playlist {
            return Err(Error::Invalid(format!("node {id} is not a playlist")));
        }
        self.conn.execute(
            "INSERT INTO smart_rules (node_id, rules) VALUES (?1, ?2)
             ON CONFLICT (node_id) DO UPDATE SET rules = excluded.rules",
            params![id, rules],
        )?;
        Ok(())
    }

    /// Turns a smart playlist into a normal one; its current tracks stay.
    pub fn remove_smart_rules(&self, id: NodeId) -> Result<()> {
        self.conn
            .execute("DELETE FROM smart_rules WHERE node_id = ?1", [id])?;
        Ok(())
    }

    /// All smart playlists with their rules, in creation order.
    pub fn all_smart_rules_json(&self) -> Result<Vec<(NodeId, String)>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT node_id, rules FROM smart_rules ORDER BY node_id")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Playlists and crates that contain the track.
    pub fn nodes_containing(&self, track: TrackId) -> Result<Vec<Node>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT DISTINCT {COLUMNS}
             FROM nodes n JOIN node_tracks nt ON nt.node_id = n.id
             WHERE nt.track_id = ?1 ORDER BY n.name"
        ))?;
        let rows = stmt.query_map([track], node_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Track;

    fn names(lib: &Library, parent: Option<NodeId>) -> Vec<String> {
        lib.child_nodes(parent)
            .unwrap()
            .into_iter()
            .map(|n| n.name)
            .collect()
    }

    #[test]
    fn tree_create_order_and_depth_first_listing() {
        let lib = Library::open_in_memory().unwrap();
        let house = lib.create_node(None, "House", NodeKind::Folder).unwrap();
        let deep = lib
            .create_node(Some(house), "Deep", NodeKind::Playlist)
            .unwrap();
        lib.create_node(Some(house), "Tech", NodeKind::Playlist)
            .unwrap();
        lib.create_node(None, "Warm-up", NodeKind::Crate).unwrap();

        assert_eq!(names(&lib, None), ["House", "Warm-up"]);
        assert_eq!(names(&lib, Some(house)), ["Deep", "Tech"]);
        let all: Vec<String> = lib
            .all_nodes()
            .unwrap()
            .into_iter()
            .map(|n| n.name)
            .collect();
        assert_eq!(all, ["House", "Deep", "Tech", "Warm-up"]);

        assert!(
            lib.create_node(Some(deep), "x", NodeKind::Playlist)
                .is_err()
        );
        assert!(lib.create_node(None, " ", NodeKind::Folder).is_err());
        assert!(lib.create_node(Some(999), "x", NodeKind::Folder).is_err());
        assert_eq!(
            lib.find_child_node(Some(house), "Tech", NodeKind::Playlist)
                .unwrap()
                .unwrap()
                .name,
            "Tech"
        );
        assert!(
            lib.find_child_node(None, "Tech", NodeKind::Playlist)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn rename_and_move() {
        let lib = Library::open_in_memory().unwrap();
        let a = lib.create_node(None, "A", NodeKind::Folder).unwrap();
        let b = lib.create_node(None, "B", NodeKind::Folder).unwrap();
        let p = lib.create_node(Some(a), "P", NodeKind::Playlist).unwrap();
        lib.create_node(Some(b), "Q", NodeKind::Playlist).unwrap();

        lib.rename_node(p, "Peak time").unwrap();
        lib.move_node(p, Some(b), 0).unwrap();
        assert_eq!(names(&lib, Some(b)), ["Peak time", "Q"]);
        assert!(names(&lib, Some(a)).is_empty());

        lib.move_node(p, Some(b), 99).unwrap();
        assert_eq!(names(&lib, Some(b)), ["Q", "Peak time"]);

        lib.move_node(b, None, 0).unwrap();
        assert_eq!(names(&lib, None), ["B", "A"]);

        // Cycles and non-folder parents are refused.
        lib.move_node(b, Some(a), 0).unwrap();
        assert!(lib.move_node(a, Some(b), 0).is_err());
        assert!(lib.move_node(a, Some(a), 0).is_err());
        assert!(lib.move_node(b, Some(p), 0).is_err());
    }

    #[test]
    fn playlist_and_crate_track_lists() {
        let lib = Library::open_in_memory().unwrap();
        let t: Vec<TrackId> = (0..3)
            .map(|i| lib.insert_track(&Track::new(format!("/{i}.mp3"))).unwrap())
            .collect();
        let pl = lib.create_node(None, "Set", NodeKind::Playlist).unwrap();
        let cr = lib.create_node(None, "Box", NodeKind::Crate).unwrap();
        let folder = lib.create_node(None, "F", NodeKind::Folder).unwrap();

        lib.set_node_tracks(pl, &[t[2], t[0], t[2]]).unwrap();
        assert_eq!(lib.node_tracks(pl).unwrap(), [t[2], t[0], t[2]]);
        lib.add_tracks_to_node(pl, &[t[1]]).unwrap();
        assert_eq!(lib.node_tracks(pl).unwrap(), [t[2], t[0], t[2], t[1]]);
        lib.remove_tracks_from_node(pl, &[t[2]]).unwrap();
        assert_eq!(lib.node_tracks(pl).unwrap(), [t[0], t[1]]);

        lib.set_node_tracks(cr, &[t[1], t[1], t[0]]).unwrap();
        lib.add_tracks_to_node(cr, &[t[0], t[2]]).unwrap();
        assert_eq!(lib.node_tracks(cr).unwrap(), [t[1], t[0], t[2]]);

        assert!(lib.set_node_tracks(folder, &[t[0]]).is_err());
        assert!(
            lib.set_node_tracks(pl, &[12345]).is_err(),
            "unknown track id"
        );

        let containing: Vec<String> = lib
            .nodes_containing(t[0])
            .unwrap()
            .into_iter()
            .map(|n| n.name)
            .collect();
        assert_eq!(containing, ["Box", "Set"]);

        // Deleting a track removes it from all lists, deleting a folder removes its subtree.
        lib.delete_track(t[0]).unwrap();
        assert_eq!(lib.node_tracks(pl).unwrap(), [t[1]]);
        let sub = lib
            .create_node(Some(folder), "Sub", NodeKind::Playlist)
            .unwrap();
        lib.set_node_tracks(sub, &[t[1]]).unwrap();
        lib.delete_node(folder).unwrap();
        assert!(lib.node(sub).unwrap().is_none());
        assert!(lib.node_tracks(sub).unwrap().is_empty());
        assert!(lib.track(t[1]).unwrap().is_some());
    }
}
