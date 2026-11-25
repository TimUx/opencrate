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
use opencrate_core::compute::{self, DeviceInfo};
use opencrate_core::export::{self, ExportOptions, ExportSummary};
use opencrate_core::import::{self, ImportOptions, ImportSummary, ImportedLibrary, Warning};
use opencrate_core::key::{Key, KeyNotation};
use opencrate_core::model::{
    BeatMarker, Cue, LibraryStats, Node, NodeId, NodeKind, Track, TrackId,
};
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
}

impl AppState {
    pub fn open(path: PathBuf) -> opencrate_core::Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        Ok(Self {
            lib: Mutex::new(Library::open(&path)?),
            path,
            job: Mutex::new(None),
            pending_import: Mutex::new(None),
        })
    }

    fn lib(&self) -> MutexGuard<'_, Library> {
        self.lib.lock().unwrap_or_else(|e| e.into_inner())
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
    state.lib().create_node(parent, &name, kind).map_err(err)
}

#[tauri::command]
pub fn rename_node(state: State<'_, AppState>, id: NodeId, name: String) -> CmdResult<()> {
    state.lib().rename_node(id, &name).map_err(err)
}

#[tauri::command]
pub fn move_node(
    state: State<'_, AppState>,
    id: NodeId,
    parent: Option<NodeId>,
    index: usize,
) -> CmdResult<()> {
    state.lib().move_node(id, parent, index).map_err(err)
}

#[tauri::command]
pub fn delete_node(state: State<'_, AppState>, id: NodeId) -> CmdResult<()> {
    state.lib().delete_node(id).map_err(err)
}

#[tauri::command]
pub fn add_tracks_to_node(
    state: State<'_, AppState>,
    id: NodeId,
    tracks: Vec<TrackId>,
) -> CmdResult<()> {
    state.lib().add_tracks_to_node(id, &tracks).map_err(err)
}

#[tauri::command]
pub fn remove_tracks_from_node(
    state: State<'_, AppState>,
    id: NodeId,
    tracks: Vec<TrackId>,
) -> CmdResult<()> {
    state
        .lib()
        .remove_tracks_from_node(id, &tracks)
        .map_err(err)
}

#[tauri::command]
pub fn set_node_tracks(
    state: State<'_, AppState>,
    id: NodeId,
    tracks: Vec<TrackId>,
) -> CmdResult<()> {
    state.lib().set_node_tracks(id, &tracks).map_err(err)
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
    let lib = state.lib();
    let mut t = lib.track(track.id).map_err(err)?.ok_or("track not found")?;
    t.title = track.title;
    t.artist = track.artist;
    t.album = track.album;
    t.genre = track.genre;
    t.comment = track.comment;
    t.year = track.year;
    t.track_no = track.track_no;
    t.rating = track.rating.min(5);
    t.color = track.color;
    t.key = track.key;
    t.bpm = track.bpm;
    t.bpm_locked = track.bpm_locked;
    lib.update_track(&t).map_err(err)?;
    Ok(t)
}

#[tauri::command]
pub fn set_cues(
    state: State<'_, AppState>,
    track_id: TrackId,
    cues: Vec<Cue>,
) -> CmdResult<Vec<Cue>> {
    let lib = state.lib();
    lib.set_cues(track_id, &cues).map_err(err)?;
    lib.cues(track_id).map_err(err)
}

#[tauri::command]
pub fn set_beat_markers(
    state: State<'_, AppState>,
    track_id: TrackId,
    markers: Vec<BeatMarker>,
) -> CmdResult<()> {
    state
        .lib()
        .set_beat_markers(track_id, &markers)
        .map_err(err)
}

#[tauri::command]
pub fn delete_tracks(state: State<'_, AppState>, ids: Vec<TrackId>) -> CmdResult<()> {
    let lib = state.lib();
    lib.transaction(|lib| {
        for id in &ids {
            lib.delete_track(*id)?;
        }
        Ok(())
    })
    .map_err(err)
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
) -> CmdResult<ImportPreview> {
    let p = path.clone();
    let imported = tauri::async_runtime::spawn_blocking(move || match format {
        ImportFormat::Mixxx => import::mixxx::read(&p),
        ImportFormat::Traktor => import::traktor::read(&p),
        ImportFormat::Rekordbox => import::rekordbox::read(&p),
        ImportFormat::M3u => import::m3u::read(&p),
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
    };
    import::apply(&state.lib(), &imported, &opts).map_err(err)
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
    result.map_err(err)?.map_err(err)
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
