// SPDX-License-Identifier: GPL-3.0-or-later
//! Extended M3U writer: one UTF-8 `.m3u8` file per playlist/crate, folders become sub-folders.

use std::collections::HashSet;

use super::ExportSet;
use super::paths::{TargetOs, numbered, sanitize_component};
use crate::import::ImportedNode;
use crate::model::NodeKind;

/// Sub-folder of the export folder that holds the playlists.
pub const DIR_NAME: &str = "Playlists";

#[derive(Debug, Clone)]
pub struct M3uOptions {
    pub os: TargetOs,
    /// Paths relative to the playlist file where possible (same volume), otherwise absolute.
    pub relative: bool,
    /// Volume the playlists are written to on the target (for relative paths).
    pub volume: String,
    /// Directories (on that volume) of the top-level playlist folder.
    pub base_dirs: Vec<String>,
}

/// A playlist file: `path` relative to the playlists folder, `content` the file text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct M3uFile {
    pub path: Vec<String>,
    pub content: String,
}

pub fn playlist_files(set: &ExportSet, opts: &M3uOptions) -> Vec<M3uFile> {
    let mut out = Vec::new();
    walk(set, opts, &set.nodes, &[], &mut out);
    out
}

fn walk(
    set: &ExportSet,
    opts: &M3uOptions,
    nodes: &[ImportedNode],
    dirs: &[String],
    out: &mut Vec<M3uFile>,
) {
    let mut taken = HashSet::new();
    for n in nodes {
        let base = sanitize_component(if n.name.trim().is_empty() {
            "Unnamed"
        } else {
            &n.name
        });
        let ext = if n.kind == NodeKind::Folder {
            ""
        } else {
            ".m3u8"
        };
        let mut name = format!("{base}{ext}");
        let mut i = 1;
        while !taken.insert(name.to_lowercase()) {
            i += 1;
            name = numbered(&format!("{base}{ext}"), i);
        }
        let mut path = dirs.to_vec();
        path.push(name);
        if n.kind == NodeKind::Folder {
            walk(set, opts, &n.children, &path, out);
            continue;
        }
        let content = render(set, opts, n, &path[..path.len() - 1]);
        out.push(M3uFile { path, content });
    }
}

fn render(set: &ExportSet, opts: &M3uOptions, node: &ImportedNode, dirs: &[String]) -> String {
    let nl = if opts.os == TargetOs::Windows {
        "\r\n"
    } else {
        "\n"
    };
    let mut base = opts.base_dirs.clone();
    base.extend(dirs.iter().cloned());
    let mut s = format!("#EXTM3U{nl}#PLAYLIST:{}{nl}", one_line(&node.name));
    for &i in &node.tracks {
        let et = &set.tracks[i];
        let t = &et.track;
        let secs = t.duration_sec.map_or(-1, |d| d.round() as i64);
        let label = match (t.artist.is_empty(), t.title.is_empty()) {
            (false, false) => format!("{} - {}", t.artist, t.title),
            (true, false) => t.title.clone(),
            _ => t.file_name().to_string(),
        };
        let path = if opts.relative {
            et.target
                .relative_to(&opts.volume, &base)
                .unwrap_or_else(|| et.target.native())
        } else {
            et.target.native()
        };
        s.push_str(&format!(
            "#EXTINF:{secs},{}{nl}{path}{nl}",
            one_line(&label)
        ));
    }
    s
}

fn one_line(s: &str) -> String {
    s.replace(['\r', '\n'], " ")
}
