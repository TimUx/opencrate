// SPDX-License-Identifier: GPL-3.0-or-later
// Mirrors of the Rust types (crates/opencrate-core/src/model.rs and src-tauri/src/commands.rs).

export type TrackId = number;
export type NodeId = number;

export interface Track {
  id: TrackId;
  path: string;
  title: string;
  artist: string;
  album: string;
  genre: string;
  comment: string;
  year: number | null;
  track_no: number | null;
  duration_sec: number | null;
  bitrate: number | null;
  samplerate: number | null;
  file_size: number | null;
  file_mtime: number | null;
  bpm: number | null;
  bpm_locked: boolean;
  /** 0–11 major C…B, 12–23 minor c…b */
  key: number | null;
  rating: number;
  /** 1 (calm) … 10 (peak), null = unknown. */
  energy: number | null;
  /** 0xRRGGBB */
  color: number | null;
  date_added: number;
  analyzed_at: number | null;
  missing: boolean;
}

export type CueKind = 'hot_cue' | 'memory' | 'loop' | 'load' | 'fade_in' | 'fade_out';

export interface Cue {
  id: number;
  track_id: TrackId;
  kind: CueKind;
  slot: number | null;
  start_sec: number;
  length_sec: number;
  label: string;
  color: number | null;
}

export interface BeatMarker {
  position_sec: number;
  bpm: number;
  beat_in_bar: number;
}

export type NodeKind = 'folder' | 'playlist' | 'crate';

export interface Node {
  id: NodeId;
  parent_id: NodeId | null;
  name: string;
  kind: NodeKind;
  position: number;
  /** Smart playlist: tracks follow rules, not edited by hand. */
  smart?: boolean;
}

export type TextField = 'artist' | 'title' | 'album' | 'genre' | 'comment' | 'path';
export type TextOp = 'contains' | 'not_contains' | 'is' | 'is_not';
export type SortBy =
  'artist' | 'title' | 'bpm' | 'key' | 'rating' | 'year' | 'date_added' | 'duration' | 'energy';

/** One rule of a smart playlist. Ranges are inclusive, `null` = open. */
export type Condition =
  | { type: 'text'; field: TextField; op: TextOp; value: string }
  | { type: 'bpm'; min: number | null; max: number | null }
  | { type: 'key'; keys: number[] }
  | { type: 'rating'; min: number }
  | { type: 'year'; min: number | null; max: number | null }
  | { type: 'duration'; min: number | null; max: number | null }
  | { type: 'added'; days: number }
  | { type: 'color'; color: number | null }
  | { type: 'list'; node: NodeId; not: boolean }
  | { type: 'analyzed'; value: boolean }
  | { type: 'energy'; min: number | null; max: number | null };

export interface SmartRules {
  /** true: every condition must hold; false: at least one. */
  match_all: boolean;
  conditions: Condition[];
  sort: SortBy;
  descending: boolean;
  limit: number | null;
}

export interface LibraryStats {
  tracks: number;
  missing: number;
  analyzed: number;
  hot_cues: number;
  cues: number;
  playlists: number;
  crates: number;
  folders: number;
}

export interface TrackDetail {
  track: Track;
  cues: Cue[];
  beat_markers: BeatMarker[];
  file_exists: boolean;
}

/** Waveform v1: 4 bytes per point `[peak, low, mid, high]`. */
export interface WaveformData {
  overview: Uint8Array;
  detail: Uint8Array;
  /** detail points per second */
  detailRate: number;
}

export interface AppInfo {
  version: string;
  os: string;
  arch: string;
  library_path: string;
}

export interface DeviceInfo {
  name: string;
  backend: string;
  kind: string;
  driver: string;
}

export type WarningKind =
  | 'missing_file'
  | 'skipped'
  | 'unsupported_cue'
  | 'invalid_value'
  | 'unmappable_path'
  | 'renamed'
  | 'copy_failed';

export interface Warning {
  kind: WarningKind;
  detail: string;
}

export type ImportFormat = 'folder' | 'mixxx' | 'traktor' | 'rekordbox' | 'm3u';
/** Folder import: one crate per folder, one crate for everything, or tracks only. */
export type FolderLists = 'tree' | 'single' | 'none';

export interface ImportSummary {
  tracks: number;
  missing_files: number;
  hot_cues: number;
  cues: number;
  beatgrids: number;
  playlists: number;
  crates: number;
  folders: number;
}

export interface ImportPreview {
  source: string;
  summary: ImportSummary;
  warnings: Warning[];
}

export interface ImportReport {
  summary: ImportSummary;
  tracks_added: number;
  tracks_updated: number;
  nodes_created: number;
  nodes_updated: number;
}

export type ExportFormat =
  'traktor' | 'rekordbox' | 'rekordbox_usb' | 'm3u' | 'mixxx' | 'serato' | 'engine_dj';
export type TargetOs = 'windows' | 'mac_os' | 'linux';
export type CopyLayout = 'artist' | 'playlist' | 'flat';

export interface ExportOptions {
  format: ExportFormat;
  out_dir: string;
  export_dir: string;
  target_os: TargetOs;
  volume: string | null;
  copy_files: CopyLayout | null;
  music_dir: string;
  path_maps: { from: string; to: string }[];
  selection: NodeId[];
  root_folder: string | null;
  analysis_lock: boolean;
  volume_id: string | null;
  m3u_relative: boolean | null;
  mp3_offset_ms: number;
  serato_tag_originals: boolean;
  /** Engine DJ database schema (`3.0.2`, `2.21.0` …); null = newest */
  engine_schema?: string | null;
}

export interface ExportSummary {
  tracks: number;
  playlists: number;
  folders: number;
  cues: number;
  hot_cues: number;
  beatgrids: number;
  missing_files: number;
  files_to_copy: number;
  files_up_to_date: number;
  bytes_to_copy: number;
}

export interface ExportPreview {
  summary: ExportSummary;
  warnings: Warning[];
  outputs: string[];
}

export interface ExportReport {
  files_copied: number;
  files_up_to_date: number;
  bytes_copied: number;
  files_written: string[];
  warnings: Warning[];
  cancelled: boolean;
}

export interface CopyProgress {
  file_index: number;
  file_count: number;
  bytes_done: number;
  bytes_total: number;
  current: string;
}

export type BackendChoice = 'auto' | 'cpu' | 'gpu';

export interface AnalyzeRequest {
  tracks: TrackId[];
  overwrite: boolean;
  bpm_min: number;
  bpm_max: number;
  backend: BackendChoice;
}

export interface AnalysisProgress {
  done: number;
  total: number;
  path: string;
  error: string | null;
}

export interface AnalysisReport {
  analyzed: number;
  bpm_set: number;
  key_set: number;
  skipped_locked: number;
  failed: [string, string][];
  cancelled: boolean;
}

/** What Ctrl+Z / Ctrl+Shift+Z would undo/redo (backend action names, see `undo.*` messages). */
export interface HistoryInfo {
  undo: string | null;
  redo: string | null;
}

export interface UndoResult {
  /** The action that was undone/redone, null if there was nothing to do. */
  action: string | null;
  history: HistoryInfo;
}

// ---- Tags from MusicBrainz / AcoustID

export type TagField = 'title' | 'artist' | 'album' | 'genre' | 'year' | 'track_no';
export type MatchKind = 'known' | 'fingerprint' | 'search';

export interface TagCandidate {
  recording_id: string;
  release_id: string | null;
  release_group_id: string | null;
  compilation: boolean;
  title: string;
  artist: string;
  album: string;
  year: number | null;
  track_no: number | null;
  genre: string;
  duration_sec: number | null;
  /** 0…1 */
  score: number;
  via: MatchKind;
  /** Fields suggested by default (empty ones, names guessed from the file name). */
  fill: TagField[];
}

export interface TrackMatches {
  track_id: TrackId;
  candidates: TagCandidate[];
  error: string | null;
}

export interface TagsRequest {
  tracks: TrackId[];
  acoustid_key: string | null;
  always_fingerprint: boolean;
}

export interface TagsProgress {
  done: number;
  total: number;
  track_id: TrackId;
  path: string;
}

/** Accepted values for one track; null leaves a field unchanged. */
export interface TagUpdate {
  track_id: TrackId;
  recording_id: string | null;
  title: string | null;
  artist: string | null;
  album: string | null;
  genre: string | null;
  year: number | null;
  track_no: number | null;
}

// ---- Missing files

export type MatchReason = 'name_and_size' | 'name' | 'size' | 'tags';

export interface Relocation {
  track_id: TrackId;
  old_path: string;
  new_path: string;
  reason: MatchReason;
  alternatives: string[];
}

export interface Move {
  track_id: TrackId;
  path: string;
}

export interface RelocateProgress {
  files: number;
  done: number;
  total: number;
}

export interface EnergyReport {
  set: number;
  not_analyzed: number;
  kept: number;
}

export type Direction = 'up' | 'hold' | 'down';
export type KeyMatch = 'same' | 'adjacent' | 'relative' | 'boost' | 'clash' | 'unknown';

export interface PlanOptions {
  direction: Direction;
  /** Tracks already in the set. */
  exclude: TrackId[];
  limit: number;
  /** Percent. */
  max_bpm_diff: number;
}

export interface Suggestion {
  track_id: TrackId;
  /** 0…1 */
  score: number;
  key_match: KeyMatch;
  bpm_diff: number | null;
  energy_diff: number | null;
}

export interface AutoCueReport {
  tracks: number;
  cues_set: number;
  not_analyzed: number;
}

export type DuplicateReason = 'same_file' | 'same_tags';

export interface DuplicateGroup {
  reason: DuplicateReason;
  /** Proposed track to keep first. */
  tracks: TrackId[];
}

export interface Merge {
  keep: TrackId;
  remove: TrackId[];
}

/** Cue changes from a played stick for one library track. */
export interface GigCueTrack {
  track_id: TrackId;
  stick_path: string;
  matched_by: 'file_name' | 'artist_title';
  /** Stick cues the library does not have. */
  added: Cue[];
  /** Library cues that are replaced (their pad holds another cue on the stick). */
  replaced: Cue[];
  /** The track's cues after applying. */
  cues: Cue[];
}

export interface GigCueReport {
  sources: ('rekordbox' | 'engine')[];
  stick_tracks: number;
  matched: number;
  unmatched: string[];
  tracks: GigCueTrack[];
}

/** One field set to the same value on several tracks. */
export type TrackChange =
  | { artist: string }
  | { album: string }
  | { genre: string }
  | { comment: string }
  | { year: number | null }
  | { rating: number }
  | { energy: number | null }
  | { color: number | null };

export interface BackupInfo {
  path: string;
  /** Unix seconds */
  created: number;
  size: number;
  reason: string;
}

export interface Backups {
  dir: string;
  backups: BackupInfo[];
  keep_automatic: number;
}

export type QualityIssue =
  | { kind: 'unreadable'; error: string }
  | { kind: 'decode_errors'; packets: number; stopped: boolean }
  | { kind: 'truncated'; expected_sec: number; decoded_sec: number }
  | { kind: 'clipping'; runs: number; per_minute: number }
  | { kind: 'transcoded'; cutoff_hz: number; claimed: string };

export interface TrackQuality {
  track_id: TrackId;
  cutoff_hz: number | null;
  peak_db: number | null;
  issues: QualityIssue[];
}

export interface QualityReport {
  checked: number;
  missing: number;
  tracks: TrackQuality[];
  cancelled: boolean;
}

export interface QualityProgress {
  done: number;
  total: number;
}

export interface CoverProgress {
  done: number;
  total: number;
  found: number;
}

export interface CoverReport {
  checked: number;
  had_cover: number;
  found: number;
  not_found: number;
  failed: [TrackId, string][];
  cancelled: boolean;
}

export interface WatchReport {
  folders: number;
  tracks_added: number;
  unavailable: string[];
}

/** A saved export setup ("stick for Traktor at Max"): the export view's fields. */
export interface ExportProfile {
  name: string;
  format: ExportFormat;
  outDir: string;
  targetOs: TargetOs;
  volume: string;
  copy: boolean;
  layout: CopyLayout;
  rootFolder: string;
  analysisLock: boolean;
  mp3Offset: number;
  tagOriginals: boolean;
  engineSchema: string;
  /** Exported lists; empty = whole library. */
  selection: NodeId[];
}

export interface FieldChange {
  field: string;
  old: string;
  new: string;
}

export interface FileChanges {
  track_id: TrackId;
  path: string;
  changes: FieldChange[];
}

export interface WriteReport {
  files_written: number;
  unchanged: number;
  failed: [TrackId, string][];
}
