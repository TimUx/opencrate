// SPDX-License-Identifier: GPL-3.0-or-later
//! Tauri commands. Keep these thin: parse arguments, call the core, map errors to strings.
//!
//! Short operations use the shared library connection in [`AppState`]. Long jobs (import,
//! export, analysis) run on a blocking thread with their own connection to the same database
//! (SQLite WAL), report progress as events and can be cancelled with [`cancel_job`].

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use opencrate_core::Library;
use opencrate_core::analysis::{self, AnalysisOptions, BackendChoice, StoreOptions};
use opencrate_core::autocue::{self, AutoCueReport};
use opencrate_core::backup::{self, BackupInfo};
use opencrate_core::compute::{self, DeviceInfo};
use opencrate_core::db::{History, HistoryInfo};
use opencrate_core::duplicates::{self, DuplicateGroup, Merge};
use opencrate_core::energy::{self, EnergyReport};
use opencrate_core::export::{self, ExportOptions, ExportSummary};
use opencrate_core::gigcues::{self, GigCueReport};
use opencrate_core::import::{self, ImportOptions, ImportSummary, ImportedLibrary, Warning};
use opencrate_core::key::{Key, KeyNotation};
use opencrate_core::model::{
    BeatMarker, Cue, LibraryStats, Node, NodeId, NodeKind, Track, TrackChange, TrackId,
};
use opencrate_core::planner::{self, PlanOptions, Suggestion};
use opencrate_core::quality::{self, QualityReport};
use opencrate_core::relocate::{self, Move, Relocation};
use opencrate_core::smart::{self, SmartRules};
use opencrate_core::tagging::covers::CoverReport;
use opencrate_core::tagging::{self, LookupOptions, TagUpdate, TrackMatches};
use opencrate_core::tagwrite::{self, FileChanges, WriteReport};
use opencrate_core::watch::{self, WatchReport};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

type CmdResult<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub struct AppState {
    pub path: PathBuf,
    lib: Mutex<Library>,
    /// Cancel flag of the running job, if any.
    job: Mutex<Option<Arc<AtomicBool>>>,
    /// Last import preview, applied by `import_apply`.
    pending_import: Mutex<Option<ImportedLibrary>>,
    /// Undo/redo of edits made through `lib`. Lock order: `lib`, then `history`.
    history: Mutex<History>,
}

impl AppState {
    pub fn open(path: PathBuf) -> opencrate_core::Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        opencrate_core::cover::set_cache_dir(opencrate_core::cover::cache_dir_for(&path));
        let lib = Library::open(&path)?;
        // Rules such as "added in the last 30 days" change with time.
        if let Err(e) = smart::refresh_all(&lib) {
            tracing::warn!("refreshing smart playlists failed: {e}");
        }
        Ok(Self {
            lib: Mutex::new(lib),
            path,
            job: Mutex::new(None),
            pending_import: Mutex::new(None),
            history: Mutex::new(History::new()),
        })
    }

    /// Automatic backup before a large change. A failure is logged, not fatal: the change itself
    /// should not be blocked by a full disk in the backup folder.
    fn backup(&self, lib: &Library, reason: &str) {
        if let Err(e) = backup::automatic(lib, &backup::dir_for(&self.path), reason) {
            tracing::warn!("automatic backup ({reason}) failed: {e}");
        }
    }

    /// The daily backup, made at start-up.
    pub fn daily_backup(&self) {
        let lib = self.lib();
        match backup::daily(&lib, &backup::dir_for(&self.path)) {
            Ok(Some(b)) => tracing::info!(path = %b.path.display(), "daily backup"),
            Ok(None) => {}
            Err(e) => tracing::warn!("daily backup failed: {e}"),
        }
    }

    fn lib(&self) -> MutexGuard<'_, Library> {
        self.lib.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn history(&self) -> MutexGuard<'_, History> {
        self.history.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Runs an undoable edit (see `History::record`).
    fn edit<T>(
        &self,
        action: &str,
        key: Option<i64>,
        f: impl FnOnce(&Library) -> opencrate_core::Result<T>,
    ) -> CmdResult<T> {
        let lib = self.lib();
        // Smart playlists follow in the same undo step.
        self.history()
            .record(&lib, action, key, |lib| {
                let out = f(lib)?;
                smart::refresh_all(lib)?;
                Ok(out)
            })
            .map_err(err)
    }

    /// Forgets the undo history after changes that are not undoable (imports, analysis).
    /// Smart playlists are brought up to date first.
    fn clear_history(&self) {
        let lib = self.lib();
        if let Err(e) = smart::refresh_all(&lib) {
            tracing::warn!("refreshing smart playlists failed: {e}");
        }
        if let Err(e) = self.history().clear(&lib) {
            tracing::warn!("clearing the undo history failed: {e}");
        }
    }

    /// Registers a new job; fails if one is already running.
    fn start_job(&self) -> CmdResult<Arc<AtomicBool>> {
        let mut job = self.job.lock().unwrap_or_else(|e| e.into_inner());
        if job.is_some() {
            return Err("another job is running".into());
        }
        let flag = Arc::new(AtomicBool::new(false));
        *job = Some(flag.clone());
        Ok(flag)
    }

    fn end_job(&self) {
        *self.job.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

// ---------------------------------------------------------------------------------------------
// App

#[derive(Serialize)]
pub struct AppInfo {
    version: &'static str,
    os: &'static str,
    arch: &'static str,
    library_path: PathBuf,
}

#[tauri::command]
pub fn app_info(state: State<'_, AppState>) -> AppInfo {
    AppInfo {
        version: opencrate_core::VERSION,
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        library_path: state.path.clone(),
    }
}

/// Enumerating GPUs can take a moment, so it runs off the main thread.
#[tauri::command]
pub async fn compute_devices() -> Vec<DeviceInfo> {
    compute::available_devices()
}

#[tauri::command]
pub fn format_key(key: u8, notation: KeyNotation) -> CmdResult<String> {
    Key::new(key)
        .map(|k| k.format(notation))
        .ok_or_else(|| format!("invalid key {key}"))
}

#[tauri::command]
pub fn parse_key(text: String) -> CmdResult<u8> {
    text.parse::<Key>().map(|k| k.value()).map_err(err)
}

#[tauri::command]
pub fn cancel_job(state: State<'_, AppState>) {
    if let Some(flag) = state.job.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        flag.store(true, Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------------------------------------
// Library

#[tauri::command]
pub fn library_stats(state: State<'_, AppState>) -> CmdResult<LibraryStats> {
    state.lib().stats().map_err(err)
}

/// All tracks (the table filters and sorts on the client; 50k rows are fine).
#[tauri::command]
pub fn list_tracks(state: State<'_, AppState>) -> CmdResult<Vec<Track>> {
    state.lib().tracks().map_err(err)
}

#[tauri::command]
pub fn list_nodes(state: State<'_, AppState>) -> CmdResult<Vec<Node>> {
    state.lib().all_nodes().map_err(err)
}

#[tauri::command]
pub fn node_tracks(state: State<'_, AppState>, id: NodeId) -> CmdResult<Vec<TrackId>> {
    state.lib().node_tracks(id).map_err(err)
}

#[tauri::command]
pub fn create_node(
    state: State<'_, AppState>,
    parent: Option<NodeId>,
    name: String,
    kind: NodeKind,
) -> CmdResult<NodeId> {
    state.edit("create_node", None, |lib| {
        lib.create_node(parent, &name, kind)
    })
}

#[tauri::command]
pub fn rename_node(state: State<'_, AppState>, id: NodeId, name: String) -> CmdResult<()> {
    state.edit("rename_node", Some(id), |lib| lib.rename_node(id, &name))
}

#[tauri::command]
pub fn move_node(
    state: State<'_, AppState>,
    id: NodeId,
    parent: Option<NodeId>,
    index: usize,
) -> CmdResult<()> {
    state.edit("move_node", None, |lib| lib.move_node(id, parent, index))
}

#[tauri::command]
pub fn delete_node(state: State<'_, AppState>, id: NodeId) -> CmdResult<()> {
    state.edit("delete_node", None, |lib| lib.delete_node(id))
}

#[tauri::command]
pub fn add_tracks_to_node(
    state: State<'_, AppState>,
    id: NodeId,
    tracks: Vec<TrackId>,
) -> CmdResult<()> {
    state.edit("add_tracks_to_node", None, |lib| {
        by_hand(lib, id)?;
        lib.add_tracks_to_node(id, &tracks)
    })
}

#[tauri::command]
pub fn remove_tracks_from_node(
    state: State<'_, AppState>,
    id: NodeId,
    tracks: Vec<TrackId>,
) -> CmdResult<()> {
    state.edit("remove_tracks_from_node", None, |lib| {
        by_hand(lib, id)?;
        lib.remove_tracks_from_node(id, &tracks)
    })
}

#[tauri::command]
pub fn set_node_tracks(
    state: State<'_, AppState>,
    id: NodeId,
    tracks: Vec<TrackId>,
) -> CmdResult<()> {
    state.edit("set_node_tracks", None, |lib| {
        by_hand(lib, id)?;
        lib.set_node_tracks(id, &tracks)
    })
}

/// Smart playlists get their tracks from their rules only.
fn by_hand(lib: &Library, id: NodeId) -> opencrate_core::Result<()> {
    if lib.smart_rules_json(id)?.is_some() {
        return Err(opencrate_core::Error::Invalid(
            "this is a smart playlist: change its rules instead".into(),
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Smart playlists

#[tauri::command]
pub fn smart_rules(state: State<'_, AppState>, id: NodeId) -> CmdResult<Option<SmartRules>> {
    smart::rules(&state.lib(), id).map_err(err)
}

/// Number of tracks the rules select now.
#[tauri::command]
pub fn smart_preview(state: State<'_, AppState>, rules: SmartRules) -> CmdResult<usize> {
    smart::preview(&state.lib(), &rules)
        .map(|l| l.len())
        .map_err(err)
}

#[tauri::command]
pub fn smart_create(
    state: State<'_, AppState>,
    parent: Option<NodeId>,
    name: String,
    rules: SmartRules,
) -> CmdResult<NodeId> {
    state.edit("create_smart_playlist", None, |lib| {
        smart::create(lib, parent, &name, &rules)
    })
}

#[tauri::command]
pub fn smart_update(state: State<'_, AppState>, id: NodeId, rules: SmartRules) -> CmdResult<()> {
    state.edit("edit_smart_playlist", Some(id), |lib| {
        smart::set_rules(lib, id, &rules)
    })
}

/// Turns a smart playlist into a normal playlist with its current tracks.
#[tauri::command]
pub fn smart_detach(state: State<'_, AppState>, id: NodeId) -> CmdResult<()> {
    state.edit("detach_smart_playlist", None, |lib| {
        lib.remove_smart_rules(id)
    })
}

// ---------------------------------------------------------------------------------------------
// Tracks

#[derive(Serialize)]
pub struct TrackDetail {
    track: Track,
    cues: Vec<Cue>,
    beat_markers: Vec<BeatMarker>,
    /// URL for the `<audio>` element is built on the client with `convertFileSrc(path)`.
    file_exists: bool,
}

#[tauri::command]
pub fn track_detail<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    id: TrackId,
) -> CmdResult<TrackDetail> {
    let lib = state.lib();
    let track = lib.track(id).map_err(err)?.ok_or("track not found")?;
    let file_exists = Path::new(&track.path).is_file();
    if file_exists {
        // Playback via the asset protocol is limited to files the user selected.
        let _ = app.asset_protocol_scope().allow_file(&track.path);
    }
    Ok(TrackDetail {
        cues: lib.cues(id).map_err(err)?,
        beat_markers: lib.beat_markers(id).map_err(err)?,
        track,
        file_exists,
    })
}

/// Waveform as raw bytes: `[version u32 LE][overview length u32 LE][overview][detail]`, empty
/// when the track has not been analysed.
#[tauri::command]
pub fn track_waveform(state: State<'_, AppState>, id: TrackId) -> CmdResult<tauri::ipc::Response> {
    let w = state.lib().waveform(id).map_err(err)?;
    let mut out = Vec::new();
    if let Some(w) = w {
        out.extend(w.version.to_le_bytes());
        out.extend((w.overview.len() as u32).to_le_bytes());
        out.extend(&w.overview);
        out.extend(&w.detail);
    }
    Ok(tauri::ipc::Response::new(out))
}

/// Saves editable metadata (title … color, key, BPM, BPM lock). Path and analysis fields are
/// kept from the database.
#[tauri::command]
pub fn update_track(state: State<'_, AppState>, track: Track) -> CmdResult<Track> {
    state.edit("update_track", Some(track.id), |lib| {
        let mut t = lib
            .track(track.id)?
            .ok_or(opencrate_core::Error::NotFound("track", track.id))?;
        t.title = track.title;
        t.artist = track.artist;
        t.album = track.album;
        t.genre = track.genre;
        t.comment = track.comment;
        t.year = track.year;
        t.track_no = track.track_no;
        t.rating = track.rating.min(5);
        t.energy = track.energy.map(|e| e.clamp(1, 10));
        t.color = track.color;
        t.key = track.key;
        t.bpm = track.bpm;
        t.bpm_locked = track.bpm_locked;
        lib.update_track(&t)?;
        Ok(t)
    })
}

/// Sets the same fields on several tracks, as one undo step.
#[tauri::command]
pub fn update_tracks(
    state: State<'_, AppState>,
    ids: Vec<TrackId>,
    changes: Vec<TrackChange>,
) -> CmdResult<Vec<Track>> {
    state.edit("update_tracks", None, |lib| {
        lib.change_tracks(&ids, &changes)
    })
}

#[tauri::command]
pub fn set_cues(
    state: State<'_, AppState>,
    track_id: TrackId,
    cues: Vec<Cue>,
) -> CmdResult<Vec<Cue>> {
    state.edit("set_cues", None, |lib| {
        lib.set_cues(track_id, &cues)?;
        lib.cues(track_id)
    })
}

/// Replaces the beat grid and sets the track's BPM to `bpm`, as one undo step.
#[tauri::command]
pub fn set_beat_markers(
    state: State<'_, AppState>,
    track_id: TrackId,
    markers: Vec<BeatMarker>,
    bpm: Option<f64>,
) -> CmdResult<Track> {
    state.edit("set_beat_markers", Some(track_id), |lib| {
        lib.set_beat_markers(track_id, &markers)?;
        let mut t = lib
            .track(track_id)?
            .ok_or(opencrate_core::Error::NotFound("track", track_id))?;
        if t.bpm != bpm {
            t.bpm = bpm;
            lib.update_track(&t)?;
        }
        Ok(t)
    })
}

#[tauri::command]
pub fn delete_tracks(state: State<'_, AppState>, ids: Vec<TrackId>) -> CmdResult<()> {
    state.edit("delete_tracks", None, |lib| {
        for id in &ids {
            lib.delete_track(*id)?;
        }
        Ok(())
    })
}

/// The track's cover scaled to at most `size` × `size` pixels, as JPEG bytes; empty when the
/// track has none.
#[tauri::command]
pub async fn track_cover(
    state: State<'_, AppState>,
    id: TrackId,
    size: u32,
) -> CmdResult<tauri::ipc::Response> {
    let path = state
        .lib()
        .track(id)
        .map_err(err)?
        .ok_or("track not found")?
        .path;
    let size = size.clamp(16, 1024);
    let jpeg = tauri::async_runtime::spawn_blocking(move || {
        opencrate_core::cover::thumbnail(Path::new(&path), size)
    })
    .await
    .map_err(err)?;
    Ok(tauri::ipc::Response::new(jpeg.unwrap_or_default()))
}

// ---------------------------------------------------------------------------------------------
// Undo

#[derive(Serialize)]
pub struct UndoResult {
    /// The action that was undone/redone, `None` if there was nothing to do.
    action: Option<String>,
    history: HistoryInfo,
}

#[tauri::command]
pub fn history_info(state: State<'_, AppState>) -> HistoryInfo {
    state.history().info()
}

#[tauri::command]
pub fn undo(state: State<'_, AppState>) -> CmdResult<UndoResult> {
    let lib = state.lib();
    let mut h = state.history();
    let action = h.undo(&lib).map_err(err)?;
    Ok(UndoResult {
        action,
        history: h.info(),
    })
}

#[tauri::command]
pub fn redo(state: State<'_, AppState>) -> CmdResult<UndoResult> {
    let lib = state.lib();
    let mut h = state.history();
    let action = h.redo(&lib).map_err(err)?;
    Ok(UndoResult {
        action,
        history: h.info(),
    })
}

// ---------------------------------------------------------------------------------------------
// Import

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportFormat {
    Mixxx,
    Traktor,
    Rekordbox,
    M3u,
    Folder,
}

#[derive(Serialize)]
pub struct ImportPreview {
    source: PathBuf,
    summary: ImportSummary,
    warnings: Vec<Warning>,
}

#[tauri::command]
pub fn default_mixxx_path() -> Option<PathBuf> {
    import::mixxx::default_paths()
        .into_iter()
        .find(|p| p.is_file())
}

#[tauri::command]
pub async fn import_preview(
    state: State<'_, AppState>,
    format: ImportFormat,
    path: PathBuf,
    lists: Option<import::folder::FolderLists>,
) -> CmdResult<ImportPreview> {
    let p = path.clone();
    let imported = tauri::async_runtime::spawn_blocking(move || match format {
        ImportFormat::Mixxx => import::mixxx::read(&p),
        ImportFormat::Traktor => import::traktor::read(&p),
        ImportFormat::Rekordbox => import::rekordbox::read(&p),
        ImportFormat::M3u => import::m3u::read(&p),
        ImportFormat::Folder => import::folder::read(&p, lists.unwrap_or_default()),
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    let preview = ImportPreview {
        source: path,
        summary: imported.summary(),
        warnings: imported.warnings.clone(),
    };
    *state
        .pending_import
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(imported);
    Ok(preview)
}

#[tauri::command]
pub fn import_apply(
    state: State<'_, AppState>,
    into_folder: Option<String>,
    replace_cues: bool,
) -> CmdResult<import::ImportReport> {
    let imported = state
        .pending_import
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .ok_or("no import preview")?;
    let opts = ImportOptions {
        into_folder: into_folder.filter(|s| !s.trim().is_empty()),
        replace_cues,
        ..Default::default()
    };
    let lib = state.lib();
    state.backup(&lib, "import");
    let report = import::apply(&lib, &imported, &opts).map_err(err);
    drop(lib);
    state.clear_history();
    report
}

// ---------------------------------------------------------------------------------------------
// Export

#[derive(Serialize)]
pub struct ExportPreview {
    summary: ExportSummary,
    warnings: Vec<Warning>,
    outputs: Vec<PathBuf>,
}

#[tauri::command]
pub fn export_preview(
    state: State<'_, AppState>,
    options: ExportOptions,
) -> CmdResult<ExportPreview> {
    let plan = export::plan(&state.lib(), &options).map_err(err)?;
    Ok(ExportPreview {
        summary: plan.summary,
        warnings: plan.warnings,
        outputs: plan.outputs,
    })
}

#[tauri::command]
pub async fn export_run<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    options: ExportOptions,
) -> CmdResult<export::ExportReport> {
    let plan = export::plan(&state.lib(), &options).map_err(err)?;
    let cancel = state.start_job()?;
    let path = state.path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        // Own connection: formats like Rekordbox USB read stored waveforms while writing.
        let lib = Library::open(&path)?;
        export::execute_with_library(&plan, Some(&lib), &mut |p| {
            let _ = app.emit("export-progress", p);
            !cancel.load(Ordering::Relaxed)
        })
    })
    .await;
    state.end_job();
    result.map_err(err)?.map_err(err)
}

// ---------------------------------------------------------------------------------------------
// Analysis

#[derive(Debug, Clone, Deserialize)]
pub struct AnalyzeRequest {
    tracks: Vec<TrackId>,
    overwrite: bool,
    bpm_min: f64,
    bpm_max: f64,
    backend: BackendChoice,
}

#[tauri::command]
pub async fn analyze_tracks<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    request: AnalyzeRequest,
) -> CmdResult<analysis::AnalysisReport> {
    let cancel = state.start_job()?;
    if request.overwrite {
        state.backup(&state.lib(), "analysis");
    }
    let path = state.path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let lib = Library::open(&path)?;
        let backend = analysis::backend(request.backend)?;
        let opts = AnalysisOptions {
            bpm_min: request.bpm_min,
            bpm_max: request.bpm_max,
            ..Default::default()
        };
        analysis::analyze_tracks(
            &lib,
            &request.tracks,
            &opts,
            &StoreOptions {
                overwrite: request.overwrite,
            },
            backend.as_ref(),
            &cancel,
            &mut |p| {
                let _ = app.emit("analysis-progress", p);
            },
        )
    })
    .await;
    state.end_job();
    // Analysis wrote through its own connection; older undo steps could conflict with it.
    state.clear_history();
    result.map_err(err)?.map_err(err)
}

// ---------------------------------------------------------------------------------------------
// Tags from MusicBrainz / AcoustID

#[derive(Debug, Clone, Deserialize)]
pub struct TagsRequest {
    tracks: Vec<TrackId>,
    /// The user's own key from the settings; without it there is no fingerprint lookup.
    acoustid_key: Option<String>,
    always_fingerprint: bool,
}

/// Looks the tracks up online (background job, `tags-progress` events, cancellable). Changes
/// nothing; the user picks what to keep and calls `tags_apply`.
#[tauri::command]
pub async fn tags_lookup<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    request: TagsRequest,
) -> CmdResult<Vec<TrackMatches>> {
    let cancel = state.start_job()?;
    let path = state.path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let lib = Library::open(&path)?;
        let opts = LookupOptions {
            acoustid_key: request.acoustid_key.filter(|k| !k.trim().is_empty()),
            always_fingerprint: request.always_fingerprint,
            max_candidates: 3,
        };
        tagging::lookup(&lib, &request.tracks, &opts, &cancel, &mut |p| {
            let _ = app.emit("tags-progress", p);
        })
    })
    .await;
    state.end_job();
    result.map_err(err)?.map_err(err)
}

/// Stores the accepted tags (one undo step). Returns the number of changed tracks.
#[tauri::command]
pub fn tags_apply(state: State<'_, AppState>, updates: Vec<TagUpdate>) -> CmdResult<usize> {
    state.edit("tags_apply", None, |lib| tagging::apply(lib, &updates))
}

// ---------------------------------------------------------------------------------------------
// Auto cues

/// Sets hot cues at intro, drops, breakdowns and outro (one undo step). Existing pads stay unless
/// `replace`.
#[tauri::command]
pub fn auto_cues(
    state: State<'_, AppState>,
    tracks: Vec<TrackId>,
    replace: bool,
) -> CmdResult<AutoCueReport> {
    state.edit("auto_cues", None, |lib| {
        autocue::apply(lib, &tracks, replace)
    })
}

/// Set planner: tracks that fit after `from`, best first.
#[tauri::command]
pub fn plan_next(
    state: State<'_, AppState>,
    from: TrackId,
    options: PlanOptions,
) -> CmdResult<Vec<Suggestion>> {
    planner::suggest(&state.lib(), from, &options).map_err(err)
}

/// Estimates the energy level of `tracks` from their stored analysis (one undo step).
#[tauri::command]
pub fn energy_estimate(
    state: State<'_, AppState>,
    tracks: Vec<TrackId>,
    overwrite: bool,
) -> CmdResult<EnergyReport> {
    state.edit("estimate_energy", None, |lib| {
        energy::fill(lib, &tracks, overwrite)
    })
}

// ---------------------------------------------------------------------------------------------
// Writing tags into the files

/// What writing the tags of `tracks` into their files would change; writes nothing.
#[tauri::command]
pub async fn tags_write_plan(
    state: State<'_, AppState>,
    tracks: Vec<TrackId>,
) -> CmdResult<Vec<FileChanges>> {
    let path = state.path.clone();
    tauri::async_runtime::spawn_blocking(move || tagwrite::plan(&Library::open(&path)?, &tracks))
        .await
        .map_err(err)?
        .map_err(err)
}

/// Writes the library's metadata into the audio files of `tracks` (after a library backup).
#[tauri::command]
pub async fn tags_write(
    state: State<'_, AppState>,
    tracks: Vec<TrackId>,
) -> CmdResult<WriteReport> {
    let _job = state.start_job()?;
    state.backup(&state.lib(), "write_tags");
    let path = state.path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        tagwrite::write(&Library::open(&path)?, &tracks)
    })
    .await;
    state.end_job();
    result.map_err(err)?.map_err(err)
}

// ---------------------------------------------------------------------------------------------
// Watch folders

/// Imports audio files below the watch folders that are not in the library yet.
#[tauri::command]
pub async fn watch_scan(
    state: State<'_, AppState>,
    folders: Vec<PathBuf>,
    lists: import::folder::FolderLists,
) -> CmdResult<WatchReport> {
    let _job = state.start_job()?;
    let path = state.path.clone();
    let scan_folders = folders.clone();
    let found = tauri::async_runtime::spawn_blocking(move || {
        watch::find_new(&Library::open(&path)?, &scan_folders, lists)
    })
    .await
    .map_err(err)
    .and_then(|r| r.map_err(err));
    let result = found.and_then(|found| {
        if found.tracks() == 0 {
            return Ok(WatchReport {
                folders: folders.len(),
                unavailable: found.unavailable,
                ..Default::default()
            });
        }
        let lib = state.lib();
        state.backup(&lib, "import");
        let report = watch::import(&lib, &found, folders.len()).map_err(err);
        drop(lib);
        state.clear_history();
        report
    });
    state.end_job();
    result
}

// ---------------------------------------------------------------------------------------------
// Covers

/// Downloads covers from the Cover Art Archive for tracks without one (all when `tracks` is
/// empty) into the cover cache.
#[tauri::command]
pub async fn covers_fetch<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    tracks: Vec<TrackId>,
    acoustid_key: Option<String>,
) -> CmdResult<CoverReport> {
    let cancel = state.start_job()?;
    let path = state.path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let lib = Library::open(&path)?;
        let ids = if tracks.is_empty() {
            lib.tracks()?
                .into_iter()
                .filter(|t| !t.missing)
                .map(|t| t.id)
                .collect()
        } else {
            tracks
        };
        tagging::covers::fetch(
            &lib,
            &ids,
            &opencrate_core::cover::cache_dir_for(&path),
            acoustid_key,
            &cancel,
            &mut |p| {
                let _ = app.emit("covers-progress", p);
            },
        )
    })
    .await;
    state.end_job();
    result.map_err(err)?.map_err(err)
}

// ---------------------------------------------------------------------------------------------
// Quality check

/// Decodes the files of `tracks` (all when empty) and reports problems; changes nothing.
#[tauri::command]
pub async fn quality_check<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    tracks: Vec<TrackId>,
) -> CmdResult<QualityReport> {
    let cancel = state.start_job()?;
    let path = state.path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let lib = Library::open(&path)?;
        let ids = if tracks.is_empty() {
            lib.tracks()?.into_iter().map(|t| t.id).collect()
        } else {
            tracks
        };
        quality::check(&lib, &ids, &cancel, &mut |p| {
            let _ = app.emit("quality-progress", p);
        })
    })
    .await;
    state.end_job();
    result.map_err(err)?.map_err(err)
}

// ---------------------------------------------------------------------------------------------
// Backups

#[derive(Serialize)]
pub struct Backups {
    dir: PathBuf,
    backups: Vec<BackupInfo>,
    keep_automatic: usize,
}

#[tauri::command]
pub fn backup_list(state: State<'_, AppState>) -> CmdResult<Backups> {
    let dir = backup::dir_for(&state.path);
    Ok(Backups {
        backups: backup::list(&dir).map_err(err)?,
        dir,
        keep_automatic: backup::KEEP_AUTOMATIC,
    })
}

#[tauri::command]
pub fn backup_create(state: State<'_, AppState>) -> CmdResult<BackupInfo> {
    backup::create(&state.lib(), &backup::dir_for(&state.path), backup::MANUAL).map_err(err)
}

/// Replaces the library with a backup (after backing up the current state).
#[tauri::command]
pub fn backup_restore(state: State<'_, AppState>, path: PathBuf) -> CmdResult<()> {
    let dir = backup::dir_for(&state.path);
    // Only files from the backup folder.
    if path.parent() != Some(dir.as_path()) {
        return Err("not a file from the backup folder".into());
    }
    let job = state.start_job()?;
    let mut lib = state.lib();
    let result = (|| {
        backup::automatic(&lib, &dir, "before_restore")?;
        // Close the file connection while the file is replaced.
        *lib = Library::open_in_memory()?;
        let restored = backup::restore(&path, &state.path);
        *lib = Library::open(&state.path)?;
        restored
    })();
    *state.history() = History::new();
    drop(lib);
    drop(job);
    state.end_job();
    result.map_err(err)
}

/// Deletes one backup file.
#[tauri::command]
pub fn backup_delete(state: State<'_, AppState>, path: PathBuf) -> CmdResult<()> {
    if path.parent() != Some(backup::dir_for(&state.path).as_path()) {
        return Err("not a file from the backup folder".into());
    }
    std::fs::remove_file(path).map_err(err)
}

// ---------------------------------------------------------------------------------------------
// Duplicates

/// Groups of tracks that are the same song (proposed track to keep first); changes nothing.
#[tauri::command]
pub fn duplicates_find(state: State<'_, AppState>) -> CmdResult<Vec<DuplicateGroup>> {
    duplicates::find(&state.lib()).map_err(err)
}

/// Merges duplicates into the kept tracks; returns the number of tracks removed.
#[tauri::command]
pub fn duplicates_merge(state: State<'_, AppState>, merges: Vec<Merge>) -> CmdResult<usize> {
    state.edit("merge_duplicates", None, |lib| {
        duplicates::merge(lib, &merges)
    })
}

// ---------------------------------------------------------------------------------------------
// Gig cues

/// Reads the cues from a played stick (rekordbox or Engine DJ export) and compares them with the
/// library. The stick is only read.
#[tauri::command]
pub async fn gig_cues_scan(state: State<'_, AppState>, root: String) -> CmdResult<GigCueReport> {
    let path = state.path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        gigcues::scan(&Library::open(&path)?, Path::new(&root))
    })
    .await
    .map_err(err)?
    .map_err(err)
}

#[derive(Debug, Deserialize)]
pub struct GigCueApply {
    pub track_id: TrackId,
    pub cues: Vec<Cue>,
}

/// Sets the merged cues of the chosen tracks (undoable).
#[tauri::command]
pub fn gig_cues_apply(state: State<'_, AppState>, tracks: Vec<GigCueApply>) -> CmdResult<usize> {
    let tracks: Vec<_> = tracks.into_iter().map(|t| (t.track_id, t.cues)).collect();
    state.backup(&state.lib(), "gig_cues");
    state.edit("gig_cues", None, |lib| gigcues::apply(lib, &tracks))
}

// ---------------------------------------------------------------------------------------------
// Missing files

/// Checks every track's file and updates the missing flags. Returns the number missing.
#[tauri::command]
pub async fn missing_refresh(state: State<'_, AppState>) -> CmdResult<usize> {
    let path = state.path.clone();
    let n = tauri::async_runtime::spawn_blocking(move || {
        relocate::refresh_missing(&Library::open(&path)?)
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    // The flags were written through another connection.
    state.clear_history();
    Ok(n)
}

/// Looks for the missing tracks (all when `tracks` is empty) below `folder`; changes nothing.
#[tauri::command]
pub async fn relocate_search<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    folder: PathBuf,
    tracks: Vec<TrackId>,
) -> CmdResult<Vec<Relocation>> {
    let cancel = state.start_job()?;
    let path = state.path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let lib = Library::open(&path)?;
        relocate::search(&lib, &tracks, &folder, &cancel, &mut |p| {
            let _ = app.emit("relocate-progress", p);
        })
    })
    .await;
    state.end_job();
    result.map_err(err)?.map_err(err)
}

/// Stores the accepted new paths (one undo step). Returns the number of tracks moved.
#[tauri::command]
pub fn relocate_apply(state: State<'_, AppState>, moves: Vec<Move>) -> CmdResult<usize> {
    state.edit("relocate", None, |lib| relocate::apply(lib, &moves))
}

/// Default library location (same as the CLI), falling back to the app data folder.
pub fn library_path<R: Runtime>(app: &AppHandle<R>) -> PathBuf {
    Library::default_path().unwrap_or_else(|| {
        app.path()
            .app_data_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("library.sqlite")
    })
}
