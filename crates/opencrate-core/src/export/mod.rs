// SPDX-License-Identifier: GPL-3.0-or-later
//! Exporters for other DJ applications, including path rewriting for a USB stick and copying
//! the audio files.
//!
//! Exporting is a two-step process, like importing:
//! 1. [`plan`] reads the selection from the library, works out every path on the target computer
//!    and which files must be copied. The plan is the preview shown in the export wizard
//!    ("142 tracks, 12 playlists, 3.1 GB to copy") together with its warnings.
//! 2. [`execute`] copies the files (only new or changed ones) and writes the export file plus a
//!    short `LIESMICH.txt` / `README.txt` with import instructions.
//!
//! OpenCrate never writes into another application's library: the export is always a new file
//! in `<out>/<export_dir>/`.

pub(crate) mod anlz;
mod copy;
pub mod engine;
pub mod m3u;
pub mod mixxx;
mod pads;
pub mod paths;
mod readme;
pub mod rekordbox;
pub mod rekordbox_usb;
pub mod serato;
pub mod traktor;
mod xml;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::db::Library;
use crate::import::{ImportedNode, Warning, WarningKind};
use crate::model::{BeatMarker, Cue, NodeId, NodeKind, Track, TrackId};
use crate::{Error, Result};

pub use copy::{FileCopy, Progress};
pub use paths::{TargetOs, TargetPath, sanitize_component};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    Traktor,
    Rekordbox,
    M3u,
    /// A new Mixxx library (`mixxxdb.sqlite`) for a separate Mixxx profile.
    Mixxx,
    /// Rekordbox device export for CDJ/XDJ players (`PIONEER/` + `Contents/` on the stick).
    RekordboxUsb,
    /// Serato DJ: tags in the (copied) audio files plus `_Serato_/` crates on the drive.
    Serato,
    /// Engine DJ (Denon DJ, Numark, Rane): `Engine Library/Database2/m.db` on the drive.
    EngineDj,
}

impl ExportFormat {
    /// Formats whose paths are relative to the root of the drive in `out_dir`.
    fn is_device(self) -> bool {
        matches!(
            self,
            ExportFormat::RekordboxUsb | ExportFormat::Serato | ExportFormat::EngineDj
        )
    }

    /// Human-readable program name.
    pub fn program(self) -> &'static str {
        match self {
            ExportFormat::Traktor => "Traktor",
            ExportFormat::Rekordbox => "Rekordbox",
            ExportFormat::M3u => "M3U",
            ExportFormat::Mixxx => "Mixxx",
            ExportFormat::RekordboxUsb => "Rekordbox USB (CDJ/XDJ)",
            ExportFormat::Serato => "Serato DJ",
            ExportFormat::EngineDj => "Engine DJ",
        }
    }
}

/// Folder structure for copied audio files below `<music_dir>/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CopyLayout {
    /// `Music/<Artist>/<file>`
    #[default]
    Artist,
    /// `Music/<first exported playlist containing the track>/<file>`
    Playlist,
    /// `Music/<file>`
    Flat,
}

/// Rewrites paths that start with `from` (on this computer) to start with `to` (on the target),
/// e.g. `/media/dj/STICK` → `E:/`. Used when the files are not copied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathMap {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportOptions {
    pub format: ExportFormat,
    /// Output folder on this computer, usually the mount point of the USB stick.
    pub out_dir: PathBuf,
    /// Sub-folder of `out_dir` for the export file and the instructions.
    pub export_dir: String,
    pub target_os: TargetOs,
    /// Drive letter (`E:`), macOS volume name (`STICK`) or Linux mount point of `out_dir` on the
    /// target computer. Required when copying files.
    pub volume: Option<String>,
    /// Copy the audio files to `<out_dir>/<music_dir>/` with this layout.
    pub copy_files: Option<CopyLayout>,
    pub music_dir: String,
    /// Prefix rewrites for files that are not copied (first match wins).
    pub path_maps: Vec<PathMap>,
    /// Nodes to export (with their sub-nodes); empty = the whole library.
    pub selection: Vec<NodeId>,
    /// Put all exported playlists into this top-level folder.
    pub root_folder: Option<String>,
    /// Traktor: set the analysis lock on tracks with BPM/grid so Traktor keeps them.
    pub analysis_lock: bool,
    /// Traktor: `LOCATION VOLUMEID` of the target volume, if known.
    pub volume_id: Option<String>,
    /// M3U: write paths relative to the playlist file (default: when files are copied).
    pub m3u_relative: Option<bool>,
    /// Added to every cue and beat position of MP3 files (milliseconds). MP3 decoders differ
    /// in how they handle encoder delay, so programs may disagree by a few dozen ms.
    pub mp3_offset_ms: f64,
    /// Serato: also write cues/beatgrid into files that are not copied (the originals on the
    /// drive). Off by default: OpenCrate only changes copies.
    #[serde(default)]
    pub serato_tag_originals: bool,
    /// Engine DJ: database schema version (`3.0.2`, `2.21.0` …, see `engine::SCHEMAS`);
    /// `None` = the newest.
    #[serde(default)]
    pub engine_schema: Option<String>,
}

impl ExportOptions {
    pub fn new(format: ExportFormat, out_dir: impl Into<PathBuf>) -> Self {
        Self {
            format,
            out_dir: out_dir.into(),
            export_dir: "OpenCrate".into(),
            target_os: TargetOs::host(),
            volume: None,
            copy_files: None,
            music_dir: "Music".into(),
            path_maps: Vec::new(),
            selection: Vec::new(),
            root_folder: None,
            analysis_lock: true,
            volume_id: None,
            m3u_relative: None,
            mp3_offset_ms: 0.0,
            serato_tag_originals: false,
            engine_schema: None,
        }
    }
}

/// A track ready to be written: library data plus its path on the target computer.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportTrack {
    pub track: Track,
    pub cues: Vec<Cue>,
    pub beat_markers: Vec<BeatMarker>,
    pub target: TargetPath,
}

/// What a writer needs: tracks and the playlist tree (`tracks` of the nodes index into `tracks`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExportSet {
    pub tracks: Vec<ExportTrack>,
    pub nodes: Vec<ImportedNode>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct ExportSummary {
    pub tracks: usize,
    pub playlists: usize,
    pub folders: usize,
    pub cues: usize,
    pub hot_cues: usize,
    pub beatgrids: usize,
    pub missing_files: usize,
    pub files_to_copy: usize,
    pub files_up_to_date: usize,
    pub bytes_to_copy: u64,
}

/// Result of [`plan`]: the preview of an export.
#[derive(Debug, Clone)]
pub struct ExportPlan {
    pub options: ExportOptions,
    pub set: ExportSet,
    pub copies: Vec<FileCopy>,
    /// Files [`execute`] will write (export file(s) and instructions).
    pub outputs: Vec<PathBuf>,
    pub warnings: Vec<Warning>,
    pub summary: ExportSummary,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ExportReport {
    pub files_copied: usize,
    pub files_up_to_date: usize,
    pub bytes_copied: u64,
    pub files_written: Vec<PathBuf>,
    /// Problems during execution (copy failures).
    pub warnings: Vec<Warning>,
    pub cancelled: bool,
}

/// Normalises a drive letter (`e`, `E:`, `E:\` → `E:`) or checks a volume name.
pub fn normalize_volume(os: TargetOs, volume: &str) -> Result<String> {
    let v = volume.trim();
    match os {
        TargetOs::Windows => {
            let v = v.trim_end_matches(['\\', '/']);
            let b = v.as_bytes();
            let ok = (b.len() == 1 || (b.len() == 2 && b[1] == b':')) && b[0].is_ascii_alphabetic();
            if !ok {
                return Err(Error::Invalid(format!(
                    "'{volume}' is not a drive letter (expected e.g. E:)"
                )));
            }
            Ok(format!("{}:", (b[0] as char).to_ascii_uppercase()))
        }
        TargetOs::MacOs => {
            let v = v.trim_start_matches("/Volumes/").trim_matches('/');
            if v.is_empty() || v.contains('/') {
                return Err(Error::Invalid(format!("'{volume}' is not a volume name")));
            }
            Ok(v.to_string())
        }
        TargetOs::Linux => {
            if !v.starts_with('/') {
                return Err(Error::Invalid(format!(
                    "'{volume}' is not an absolute mount point"
                )));
            }
            Ok(v.trim_end_matches('/').to_string())
        }
    }
}

/// Builds the export plan (reads only; nothing is written).
pub fn plan(lib: &Library, opts: &ExportOptions) -> Result<ExportPlan> {
    let mut opts = opts.clone();
    if opts.format == ExportFormat::RekordboxUsb {
        // The players address files relative to the stick root (`/Contents/…`), independent of
        // any computer's OS.
        rekordbox_usb::check_target(&opts.out_dir)?;
        opts.target_os = TargetOs::Linux;
        opts.volume = Some(String::new());
        opts.music_dir = rekordbox_usb::CONTENTS_DIR.into();
    }
    if opts.format == ExportFormat::EngineDj {
        // Engine stores paths relative to `Engine Library/` on the drive.
        engine::check_target(&opts.out_dir)?;
        engine::schema(opts.engine_schema.as_deref())?;
        opts.target_os = TargetOs::Linux;
        opts.volume = Some(String::new());
    }
    if opts.format == ExportFormat::Serato {
        // Serato stores paths relative to the root of the drive that holds `_Serato_`.
        serato::check_target(&opts.out_dir)?;
        opts.target_os = TargetOs::Linux;
        opts.volume = Some(String::new());
    }
    let os = opts.target_os;
    opts.volume = match (&opts.volume, os) {
        (Some(v), TargetOs::Linux) if v.is_empty() && opts.format.is_device() => {
            Some(String::new())
        }
        (Some(v), _) => Some(normalize_volume(os, v)?),
        // macOS: the stick's mount folder name is normally its volume name.
        (None, TargetOs::MacOs) if opts.copy_files.is_some() => opts
            .out_dir
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| normalize_volume(os, n))
            .transpose()?,
        (None, TargetOs::Linux) if opts.copy_files.is_some() => Some(
            opts.out_dir
                .to_string_lossy()
                .trim_end_matches('/')
                .to_string(),
        ),
        (None, _) => None,
    };
    if opts.copy_files.is_some() && opts.volume.is_none() {
        return Err(Error::Invalid(
            "copying files needs the target volume (drive letter or volume name)".into(),
        ));
    }

    let (rows, nodes) = gather(lib, &opts)?;
    let mut warnings = Vec::new();
    let mut copies = Vec::new();
    let mut tracks = Vec::with_capacity(rows.len());
    let mut index = Vec::with_capacity(rows.len());
    let mut taken: HashSet<String> = HashSet::new();
    let first_list = first_list_names(&nodes, rows.len());
    let maps = effective_maps(&opts);

    for (i, (track, mut cues, mut beat_markers)) in rows.into_iter().enumerate() {
        if opts.mp3_offset_ms != 0.0 && is_mp3(&track.path) {
            let d = opts.mp3_offset_ms / 1000.0;
            cues.iter_mut()
                .for_each(|c| c.start_sec = (c.start_sec + d).max(0.0));
            beat_markers.iter_mut().for_each(|m| m.position_sec += d);
        }
        let target = match opts.copy_files {
            Some(layout) => {
                let sub = match layout {
                    CopyLayout::Artist => Some(if track.artist.trim().is_empty() {
                        "Unknown Artist".to_string()
                    } else {
                        track.artist.clone()
                    }),
                    CopyLayout::Playlist => {
                        Some(first_list[i].clone().unwrap_or_else(|| "Unsorted".into()))
                    }
                    CopyLayout::Flat => None,
                };
                let mut dirs = vec![sanitize_component(&opts.music_dir)];
                dirs.extend(sub.map(|s| sanitize_component(&s)));
                let wanted = sanitize_component(track.file_name());
                let mut file = wanted.clone();
                let mut n = 1;
                // FAT/exFAT/NTFS and macOS are case-insensitive.
                while !taken.insert(format!("{}/{}", dirs.join("/"), file).to_lowercase()) {
                    n += 1;
                    file = paths::numbered(&wanted, n);
                }
                if n > 1 {
                    warnings.push(Warning::new(
                        WarningKind::Renamed,
                        format!("{} → {}", track.path, file),
                    ));
                }
                let mut dest = opts.out_dir.clone();
                dest.extend(&dirs);
                dest.push(&file);
                copies.push(FileCopy::new(PathBuf::from(&track.path), dest));
                TargetPath::new(os, opts.volume.clone().unwrap_or_default(), dirs, file)
            }
            None => match map_path(os, &track.path, &maps, !opts.format.is_device()) {
                Some(t) => t,
                None => {
                    warnings.push(Warning::new(
                        WarningKind::UnmappablePath,
                        format!("{} cannot be expressed on {os:?} – skipped", track.path),
                    ));
                    index.push(None);
                    continue;
                }
            },
        };
        if track.missing || !Path::new(&track.path).is_file() {
            warnings.push(Warning::new(WarningKind::MissingFile, track.path.clone()));
        }
        index.push(Some(tracks.len()));
        tracks.push(ExportTrack {
            track,
            cues,
            beat_markers,
            target,
        });
    }

    let mut nodes = remap_nodes(nodes, &index);
    if let Some(name) = &opts.root_folder {
        nodes = vec![ImportedNode::folder(name.clone(), nodes)];
    }
    let set = ExportSet { tracks, nodes };

    let outputs = output_files(&opts, &set);
    let mut summary = summarize(&set);
    summary.missing_files = warnings
        .iter()
        .filter(|w| w.kind == WarningKind::MissingFile)
        .count();
    if opts.format == ExportFormat::Serato {
        if opts.copy_files.is_none() && !opts.serato_tag_originals && !set.tracks.is_empty() {
            warnings.push(Warning::new(
                WarningKind::Skipped,
                "Serato keeps cues and beatgrids inside the audio files: without copying (or \
                 explicitly allowing changes to the originals) only crates are written"
                    .to_string(),
            ));
        }
        if opts.copy_files.is_none() && opts.serato_tag_originals && !set.tracks.is_empty() {
            warnings.push(Warning::new(
                WarningKind::Skipped,
                format!(
                    "Serato: cues and beatgrid will be written into the {} original files",
                    set.tracks.len()
                ),
            ));
        }
    }
    for c in &mut copies {
        // Serato tags change the size of the copies; compare the modification time only.
        c.check(opts.format != ExportFormat::Serato);
        if c.needed {
            summary.files_to_copy += 1;
            summary.bytes_to_copy += c.size;
        } else if c.size > 0 {
            summary.files_up_to_date += 1;
        }
    }
    Ok(ExportPlan {
        options: opts,
        set,
        copies,
        outputs,
        warnings,
        summary,
    })
}

/// Copies the files and writes the export. `progress` is called for every file; returning
/// `false` cancels the export before the next file (nothing is written then).
pub fn execute(
    plan: &ExportPlan,
    progress: &mut dyn FnMut(&Progress) -> bool,
) -> Result<ExportReport> {
    execute_with_library(plan, None, progress)
}

/// Like [`execute`]; formats that need more data from the library (Rekordbox USB: stored
/// waveforms) read it from `lib`.
pub fn execute_with_library(
    plan: &ExportPlan,
    lib: Option<&Library>,
    progress: &mut dyn FnMut(&Progress) -> bool,
) -> Result<ExportReport> {
    let opts = &plan.options;
    if !opts.out_dir.is_dir() {
        return Err(Error::Invalid(format!(
            "output folder {} does not exist",
            opts.out_dir.display()
        )));
    }
    let mut report = ExportReport::default();
    copy::copy_all(&plan.copies, &mut report, progress)?;
    if report.cancelled {
        return Ok(report);
    }

    let now = crate::db::now();
    let dir = opts.out_dir.join(&opts.export_dir);
    fs::create_dir_all(&dir)?;
    match opts.format {
        ExportFormat::Traktor => {
            let t = traktor::TraktorOptions {
                analysis_lock: opts.analysis_lock,
                volume_id: opts.volume_id.clone(),
                now,
            };
            let path = dir.join(traktor::FILE_NAME);
            write_atomic(&path, |w| traktor::write(&plan.set, &t, w))?;
            report.files_written.push(path);
        }
        ExportFormat::Rekordbox => {
            let path = dir.join(rekordbox::FILE_NAME);
            write_atomic(&path, |w| rekordbox::write(&plan.set, w))?;
            report.files_written.push(path);
        }
        ExportFormat::M3u => {
            for f in m3u::playlist_files(&plan.set, &m3u_options(opts)) {
                let mut path = dir.join(m3u::DIR_NAME);
                path.extend(&f.path);
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                write_atomic(&path, |w| w.write_all(f.content.as_bytes()))?;
                report.files_written.push(path);
            }
        }
        ExportFormat::Mixxx => {
            let mdir = dir.join(mixxx::DIR_NAME);
            fs::create_dir_all(&mdir)?;
            let music_dir = match (opts.copy_files, &opts.volume) {
                (Some(_), Some(v)) => Some(
                    TargetPath::new(opts.target_os, v.clone(), vec![], opts.music_dir.clone())
                        .slashed(),
                ),
                _ => None,
            };
            let tmp = tempfile::NamedTempFile::new_in(&mdir)?;
            let warnings = mixxx::write(
                &plan.set,
                &mixxx::MixxxOptions { now, music_dir },
                tmp.path(),
            )?;
            report.warnings.extend(warnings);
            let path = mdir.join(mixxx::FILE_NAME);
            tmp.persist(&path).map_err(|e| Error::Io(e.error))?;
            report.files_written.push(path);
        }
        ExportFormat::RekordboxUsb => {
            let warnings = rekordbox_usb::write(&plan.set, lib, &opts.out_dir, now)?;
            report.warnings.extend(warnings);
            report
                .files_written
                .push(opts.out_dir.join("PIONEER/rekordbox/export.pdb"));
        }
        ExportFormat::Serato => {
            let copying = opts.copy_files.is_some();
            let restore = if copying {
                plan.copies.iter().map(|c| Some(c.source.clone())).collect()
            } else {
                Vec::new()
            };
            let so = serato::SeratoOptions {
                bpm_lock: opts.analysis_lock,
                write_tags: copying || opts.serato_tag_originals,
                restore_mtime_from: restore,
                now,
            };
            let warnings = serato::write(&plan.set, &opts.out_dir, &so)?;
            report.warnings.extend(warnings);
            report
                .files_written
                .push(opts.out_dir.join(serato::DATABASE));
            report
                .files_written
                .push(opts.out_dir.join(serato::CRATES_DIR));
        }
        ExportFormat::EngineDj => {
            let eo = engine::EngineOptions {
                grid_lock: opts.analysis_lock,
                schema: engine::schema(opts.engine_schema.as_deref())?,
                now,
            };
            let warnings = engine::write(&plan.set, lib, &opts.out_dir, &eo)?;
            report.warnings.extend(warnings);
            report
                .files_written
                .push(opts.out_dir.join(engine::DATABASE));
        }
    }
    for (name, text) in readme::texts(plan, now) {
        let path = dir.join(name);
        write_atomic(&path, |w| w.write_all(text.as_bytes()))?;
        report.files_written.push(path);
    }
    Ok(report)
}

fn m3u_options(opts: &ExportOptions) -> m3u::M3uOptions {
    m3u::M3uOptions {
        os: opts.target_os,
        relative: opts.m3u_relative.unwrap_or(opts.copy_files.is_some()),
        volume: opts.volume.clone().unwrap_or_default(),
        base_dirs: vec![opts.export_dir.clone(), m3u::DIR_NAME.to_string()],
    }
}

fn output_files(opts: &ExportOptions, set: &ExportSet) -> Vec<PathBuf> {
    let dir = opts.out_dir.join(&opts.export_dir);
    let mut out = match opts.format {
        ExportFormat::Traktor => vec![dir.join(traktor::FILE_NAME)],
        ExportFormat::Rekordbox => vec![dir.join(rekordbox::FILE_NAME)],
        ExportFormat::Mixxx => vec![dir.join(mixxx::DIR_NAME).join(mixxx::FILE_NAME)],
        ExportFormat::RekordboxUsb => vec![
            opts.out_dir.join("PIONEER/rekordbox/export.pdb"),
            opts.out_dir.join("PIONEER/USBANLZ"),
        ],
        ExportFormat::EngineDj => vec![opts.out_dir.join(engine::DATABASE)],
        ExportFormat::Serato => vec![
            opts.out_dir.join(serato::DATABASE),
            opts.out_dir.join(serato::CRATES_DIR),
        ],
        ExportFormat::M3u => m3u::playlist_files(set, &m3u_options(opts))
            .into_iter()
            .map(|f| {
                let mut p = dir.join(m3u::DIR_NAME);
                p.extend(&f.path);
                p
            })
            .collect(),
    };
    out.extend(readme::NAMES.iter().map(|n| dir.join(n)));
    out
}

/// Writes via a temporary file in the same folder, then renames it into place.
pub(crate) fn write_atomic(
    path: &Path,
    f: impl FnOnce(&mut dyn Write) -> std::io::Result<()>,
) -> Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    {
        let mut w = std::io::BufWriter::new(tmp.as_file_mut());
        f(&mut w)?;
        w.flush()?;
    }
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| Error::Io(e.error))?;
    Ok(())
}

type Row = (Track, Vec<Cue>, Vec<BeatMarker>);

/// Reads the selected nodes and their tracks (in order of first appearance).
fn gather(lib: &Library, opts: &ExportOptions) -> Result<(Vec<Row>, Vec<ImportedNode>)> {
    let mut order: Vec<TrackId> = Vec::new();
    let mut pos: HashMap<TrackId, usize> = HashMap::new();

    let roots: Vec<NodeId> = if opts.selection.is_empty() {
        // Whole library: every track, also those in no playlist.
        for t in lib.tracks()? {
            pos.insert(t.id, order.len());
            order.push(t.id);
        }
        lib.child_nodes(None)?.into_iter().map(|n| n.id).collect()
    } else {
        // Drop nodes whose ancestor is selected as well.
        let selected: HashSet<NodeId> = opts.selection.iter().copied().collect();
        let mut roots = Vec::new();
        for &id in &opts.selection {
            let mut parent = lib.node(id)?.ok_or(Error::NotFound("node", id))?.parent_id;
            let mut covered = false;
            while let Some(p) = parent {
                if selected.contains(&p) {
                    covered = true;
                    break;
                }
                parent = lib.node(p)?.and_then(|n| n.parent_id);
            }
            if !covered && !roots.contains(&id) {
                roots.push(id);
            }
        }
        roots
    };

    fn build(
        lib: &Library,
        id: NodeId,
        order: &mut Vec<TrackId>,
        pos: &mut HashMap<TrackId, usize>,
    ) -> Result<ImportedNode> {
        let node = lib.node(id)?.ok_or(Error::NotFound("node", id))?;
        if node.kind == NodeKind::Folder {
            let mut children = Vec::new();
            for c in lib.child_nodes(Some(id))? {
                children.push(build(lib, c.id, order, pos)?);
            }
            return Ok(ImportedNode::folder(node.name, children));
        }
        let tracks = lib
            .node_tracks(id)?
            .into_iter()
            .map(|t| {
                *pos.entry(t).or_insert_with(|| {
                    order.push(t);
                    order.len() - 1
                })
            })
            .collect();
        Ok(ImportedNode::list(node.name, node.kind, tracks))
    }
    let mut nodes = Vec::new();
    for id in roots {
        nodes.push(build(lib, id, &mut order, &mut pos)?);
    }

    let mut rows = Vec::with_capacity(order.len());
    for id in order {
        let track = lib.track(id)?.ok_or(Error::NotFound("track", id))?;
        rows.push((track, lib.cues(id)?, lib.beat_markers(id)?));
    }
    Ok((rows, nodes))
}

/// Name of the first playlist/crate (depth-first) containing each track.
fn first_list_names(nodes: &[ImportedNode], n: usize) -> Vec<Option<String>> {
    fn walk(nodes: &[ImportedNode], out: &mut [Option<String>]) {
        for node in nodes {
            for &t in &node.tracks {
                if out[t].is_none() {
                    out[t] = Some(node.name.clone());
                }
            }
            walk(&node.children, out);
        }
    }
    let mut out = vec![None; n];
    walk(nodes, &mut out);
    out
}

fn remap_nodes(nodes: Vec<ImportedNode>, index: &[Option<usize>]) -> Vec<ImportedNode> {
    nodes
        .into_iter()
        .map(|mut n| {
            n.tracks = n.tracks.iter().filter_map(|&t| index[t]).collect();
            n.children = remap_nodes(n.children, index);
            n
        })
        .collect()
}

fn summarize(set: &ExportSet) -> ExportSummary {
    let mut s = ExportSummary {
        tracks: set.tracks.len(),
        cues: set.tracks.iter().map(|t| t.cues.len()).sum(),
        hot_cues: set
            .tracks
            .iter()
            .flat_map(|t| &t.cues)
            .filter(|c| c.slot.is_some())
            .count(),
        beatgrids: set
            .tracks
            .iter()
            .filter(|t| !t.beat_markers.is_empty())
            .count(),
        ..Default::default()
    };
    fn walk(nodes: &[ImportedNode], s: &mut ExportSummary) {
        for n in nodes {
            match n.kind {
                NodeKind::Folder => s.folders += 1,
                _ => s.playlists += 1,
            }
            walk(&n.children, s);
        }
    }
    walk(&set.nodes, &mut s);
    s
}

fn is_mp3(path: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("mp3"))
}

/// Explicit maps first, then (if a volume is given) `out_dir` → root of that volume, for files
/// that already live on the stick.
fn effective_maps(opts: &ExportOptions) -> Vec<PathMap> {
    let mut maps = opts.path_maps.clone();
    if let Some(v) = &opts.volume {
        let to = match opts.target_os {
            TargetOs::Windows => format!("{v}/"),
            TargetOs::MacOs => format!("/Volumes/{v}/"),
            TargetOs::Linux => format!("{v}/"),
        };
        maps.push(PathMap {
            from: opts.out_dir.to_string_lossy().into_owned(),
            to,
        });
    }
    maps
}

/// `fallback`: paths that match no map are taken as they are (when valid on `os`). Off for
/// device exports, where only files on the stick itself are reachable.
fn map_path(os: TargetOs, path: &str, maps: &[PathMap], fallback: bool) -> Option<TargetPath> {
    let norm = path.replace('\\', "/");
    for m in maps {
        let from = m.from.replace('\\', "/");
        let from = from.trim_end_matches('/');
        let Some(rest) = norm.strip_prefix(from) else {
            continue;
        };
        if !(rest.starts_with('/') || from.is_empty()) {
            continue; // `/media/STICK2/…` must not match `/media/STICK`
        }
        let to = m.to.replace('\\', "/");
        let joined = format!(
            "{}/{}",
            to.trim_end_matches('/'),
            rest.trim_start_matches('/')
        );
        return TargetPath::parse(os, &joined);
    }
    if fallback {
        TargetPath::parse(os, path)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volumes_are_normalized() {
        assert_eq!(normalize_volume(TargetOs::Windows, "e").unwrap(), "E:");
        assert_eq!(normalize_volume(TargetOs::Windows, "E:\\").unwrap(), "E:");
        assert!(normalize_volume(TargetOs::Windows, "STICK").is_err());
        assert_eq!(
            normalize_volume(TargetOs::MacOs, "/Volumes/STICK/").unwrap(),
            "STICK"
        );
        assert!(normalize_volume(TargetOs::Linux, "media").is_err());
    }

    #[test]
    fn paths_are_mapped_by_prefix() {
        let maps = vec![
            PathMap {
                from: "/media/dj/STICK".into(),
                to: "E:/".into(),
            },
            PathMap {
                from: "/home/dj/Music".into(),
                to: "D:/Music".into(),
            },
        ];
        let w = TargetOs::Windows;
        assert_eq!(
            map_path(w, "/media/dj/STICK/House/a.mp3", &maps, true)
                .unwrap()
                .slashed(),
            "E:/House/a.mp3"
        );
        assert_eq!(
            map_path(w, "/home/dj/Music/b.mp3", &maps, true)
                .unwrap()
                .slashed(),
            "D:/Music/b.mp3"
        );
        assert!(map_path(w, "/media/dj/STICK2/a.mp3", &maps, true).is_none());
        assert_eq!(
            map_path(w, "C:/Music/c.mp3", &maps, true)
                .unwrap()
                .slashed(),
            "C:/Music/c.mp3"
        );
    }
}
