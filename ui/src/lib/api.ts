// SPDX-License-Identifier: GPL-3.0-or-later
// Backend access. In the Tauri app the calls go to src-tauri/src/commands.rs; in a plain browser
// (vite dev server, UI development) an in-memory demo backend is used instead (mock.ts).
import { convertFileSrc, invoke, isTauri } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { createMockBackend } from './mock';
import type {
  AnalysisProgress,
  AnalysisReport,
  AnalyzeRequest,
  AppInfo,
  AutoCueReport,
  BackupInfo,
  Backups,
  BeatMarker,
  CopyProgress,
  CoverProgress,
  CoverReport,
  Cue,
  DeviceInfo,
  DuplicateGroup,
  EnergyReport,
  ExportOptions,
  ExportPreview,
  ExportReport,
  FileChanges,
  FolderLists,
  GigCueReport,
  HistoryInfo,
  ImportFormat,
  ImportPreview,
  ImportReport,
  LibraryStats,
  Merge,
  Move,
  Node,
  NodeId,
  NodeKind,
  PlanOptions,
  QualityProgress,
  QualityReport,
  RelocateProgress,
  Relocation,
  SmartRules,
  Suggestion,
  TagsProgress,
  TagsRequest,
  TagUpdate,
  Track,
  TrackChange,
  TrackDetail,
  TrackId,
  TrackMatches,
  UndoResult,
  WatchReport,
  WaveformData,
  WriteReport,
} from './types';

export interface Backend {
  demo: boolean;
  appInfo(): Promise<AppInfo>;
  computeDevices(): Promise<DeviceInfo[]>;
  libraryStats(): Promise<LibraryStats>;
  listTracks(): Promise<Track[]>;
  listNodes(): Promise<Node[]>;
  nodeTracks(id: NodeId): Promise<TrackId[]>;
  createNode(parent: NodeId | null, name: string, kind: NodeKind): Promise<NodeId>;
  renameNode(id: NodeId, name: string): Promise<void>;
  moveNode(id: NodeId, parent: NodeId | null, index: number): Promise<void>;
  deleteNode(id: NodeId): Promise<void>;
  smartRules(id: NodeId): Promise<SmartRules | null>;
  smartPreview(rules: SmartRules): Promise<number>;
  smartCreate(parent: NodeId | null, name: string, rules: SmartRules): Promise<NodeId>;
  smartUpdate(id: NodeId, rules: SmartRules): Promise<void>;
  smartDetach(id: NodeId): Promise<void>;
  addTracksToNode(id: NodeId, tracks: TrackId[]): Promise<void>;
  removeTracksFromNode(id: NodeId, tracks: TrackId[]): Promise<void>;
  setNodeTracks(id: NodeId, tracks: TrackId[]): Promise<void>;
  trackDetail(id: TrackId): Promise<TrackDetail>;
  trackWaveform(id: TrackId): Promise<WaveformData | null>;
  updateTrack(track: Track): Promise<Track>;
  updateTracks(ids: TrackId[], changes: TrackChange[]): Promise<Track[]>;
  setCues(trackId: TrackId, cues: Cue[]): Promise<Cue[]>;
  /** Replaces the grid and sets the track's BPM (one undo step); returns the track. */
  setBeatMarkers(trackId: TrackId, markers: BeatMarker[], bpm: number | null): Promise<Track>;
  deleteTracks(ids: TrackId[]): Promise<void>;
  /** Object/data URL of the track's cover (at most `size` px), or null if it has none. */
  trackCover(id: TrackId, size: number): Promise<string | null>;
  historyInfo(): Promise<HistoryInfo>;
  undo(): Promise<UndoResult>;
  redo(): Promise<UndoResult>;
  defaultMixxxPath(): Promise<string | null>;
  importPreview(format: ImportFormat, path: string, lists?: FolderLists): Promise<ImportPreview>;
  importApply(intoFolder: string | null, replaceCues: boolean): Promise<ImportReport>;
  exportPreview(options: ExportOptions): Promise<ExportPreview>;
  exportRun(options: ExportOptions): Promise<ExportReport>;
  analyzeTracks(request: AnalyzeRequest): Promise<AnalysisReport>;
  cancelJob(): Promise<void>;
  tagsLookup(request: TagsRequest): Promise<TrackMatches[]>;
  tagsApply(updates: TagUpdate[]): Promise<number>;
  onTagsProgress(cb: (p: TagsProgress) => void): Promise<UnlistenFn>;
  /** Hot cues at intro/drops/breakdowns/outro; free pads only unless `replace`. */
  autoCues(tracks: TrackId[], replace: boolean): Promise<AutoCueReport>;
  energyEstimate(tracks: TrackId[], overwrite: boolean): Promise<EnergyReport>;
  planNext(from: TrackId, options: PlanOptions): Promise<Suggestion[]>;
  /** Re-checks all files; returns the number of missing tracks. */
  missingRefresh(): Promise<number>;
  tagsWritePlan(tracks: TrackId[]): Promise<FileChanges[]>;
  tagsWrite(tracks: TrackId[]): Promise<WriteReport>;
  watchScan(folders: string[], lists: FolderLists): Promise<WatchReport>;
  coversFetch(tracks: TrackId[], acoustidKey: string | null): Promise<CoverReport>;
  onCoversProgress(cb: (p: CoverProgress) => void): Promise<UnlistenFn>;
  qualityCheck(tracks: TrackId[]): Promise<QualityReport>;
  onQualityProgress(cb: (p: QualityProgress) => void): Promise<UnlistenFn>;
  backupList(): Promise<Backups>;
  backupCreate(): Promise<BackupInfo>;
  backupRestore(path: string): Promise<void>;
  backupDelete(path: string): Promise<void>;
  duplicatesFind(): Promise<DuplicateGroup[]>;
  duplicatesMerge(merges: Merge[]): Promise<number>;
  gigCuesScan(root: string): Promise<GigCueReport>;
  gigCuesApply(tracks: { track_id: TrackId; cues: Cue[] }[]): Promise<number>;
  relocateSearch(folder: string, tracks: TrackId[]): Promise<Relocation[]>;
  relocateApply(moves: Move[]): Promise<number>;
  onRelocateProgress(cb: (p: RelocateProgress) => void): Promise<UnlistenFn>;
  onAnalysisProgress(cb: (p: AnalysisProgress) => void): Promise<UnlistenFn>;
  onExportProgress(cb: (p: CopyProgress) => void): Promise<UnlistenFn>;
  /** URL the `<audio>` element can play, or null. */
  audioUrl(path: string): string | null;
  pickFile(filters: { name: string; extensions: string[] }[]): Promise<string | null>;
  pickFolder(): Promise<string | null>;
}

/** Parses the raw bytes of `track_waveform`. */
export function parseWaveform(buf: ArrayBuffer): WaveformData | null {
  if (buf.byteLength < 8) return null;
  const view = new DataView(buf);
  const overviewLen = view.getUint32(4, true);
  return {
    overview: new Uint8Array(buf, 8, overviewLen),
    detail: new Uint8Array(buf, 8 + overviewLen),
    detailRate: 150,
  };
}

function createTauriBackend(): Backend {
  const call = <T>(cmd: string, args?: Record<string, unknown>) => invoke<T>(cmd, args);
  return {
    demo: false,
    appInfo: () => call('app_info'),
    computeDevices: () => call('compute_devices'),
    libraryStats: () => call('library_stats'),
    listTracks: () => call('list_tracks'),
    listNodes: () => call('list_nodes'),
    nodeTracks: (id) => call('node_tracks', { id }),
    createNode: (parent, name, kind) => call('create_node', { parent, name, kind }),
    renameNode: (id, name) => call('rename_node', { id, name }),
    moveNode: (id, parent, index) => call('move_node', { id, parent, index }),
    deleteNode: (id) => call('delete_node', { id }),
    smartRules: (id) => call('smart_rules', { id }),
    smartPreview: (rules) => call('smart_preview', { rules }),
    smartCreate: (parent, name, rules) => call('smart_create', { parent, name, rules }),
    smartUpdate: (id, rules) => call('smart_update', { id, rules }),
    smartDetach: (id) => call('smart_detach', { id }),
    addTracksToNode: (id, tracks) => call('add_tracks_to_node', { id, tracks }),
    removeTracksFromNode: (id, tracks) => call('remove_tracks_from_node', { id, tracks }),
    setNodeTracks: (id, tracks) => call('set_node_tracks', { id, tracks }),
    trackDetail: (id) => call('track_detail', { id }),
    trackWaveform: async (id) => parseWaveform(await call<ArrayBuffer>('track_waveform', { id })),
    updateTrack: (track) => call('update_track', { track }),
    updateTracks: (ids, changes) => call('update_tracks', { ids, changes }),
    setCues: (trackId, cues) => call('set_cues', { trackId, cues }),
    setBeatMarkers: (trackId, markers, bpm) => call('set_beat_markers', { trackId, markers, bpm }),
    deleteTracks: (ids) => call('delete_tracks', { ids }),
    trackCover: async (id, size) => {
      const buf = await call<ArrayBuffer>('track_cover', { id, size });
      return buf.byteLength ? URL.createObjectURL(new Blob([buf], { type: 'image/jpeg' })) : null;
    },
    historyInfo: () => call('history_info'),
    undo: () => call('undo'),
    redo: () => call('redo'),
    defaultMixxxPath: () => call('default_mixxx_path'),
    importPreview: (format, path, lists) => call('import_preview', { format, path, lists }),
    importApply: (intoFolder, replaceCues) => call('import_apply', { intoFolder, replaceCues }),
    exportPreview: (options) => call('export_preview', { options }),
    exportRun: (options) => call('export_run', { options }),
    analyzeTracks: (request) => call('analyze_tracks', { request }),
    cancelJob: () => call('cancel_job'),
    tagsLookup: (request) => call('tags_lookup', { request }),
    tagsApply: (updates) => call('tags_apply', { updates }),
    onTagsProgress: (cb) => listen<TagsProgress>('tags-progress', (e) => cb(e.payload)),
    autoCues: (tracks, replace) => call('auto_cues', { tracks, replace }),
    energyEstimate: (tracks, overwrite) => call('energy_estimate', { tracks, overwrite }),
    planNext: (from, options) => call('plan_next', { from, options }),
    missingRefresh: () => call('missing_refresh'),
    tagsWritePlan: (tracks) => call('tags_write_plan', { tracks }),
    tagsWrite: (tracks) => call('tags_write', { tracks }),
    watchScan: (folders, lists) => call('watch_scan', { folders, lists }),
    coversFetch: (tracks, acoustidKey) => call('covers_fetch', { tracks, acoustidKey }),
    onCoversProgress: (cb) => listen<CoverProgress>('covers-progress', (e) => cb(e.payload)),
    qualityCheck: (tracks) => call('quality_check', { tracks }),
    onQualityProgress: (cb) => listen<QualityProgress>('quality-progress', (e) => cb(e.payload)),
    backupList: () => call('backup_list'),
    backupCreate: () => call('backup_create'),
    backupRestore: (path) => call('backup_restore', { path }),
    backupDelete: (path) => call('backup_delete', { path }),
    duplicatesFind: () => call('duplicates_find'),
    duplicatesMerge: (merges) => call('duplicates_merge', { merges }),
    gigCuesScan: (root) => call('gig_cues_scan', { root }),
    gigCuesApply: (tracks) => call('gig_cues_apply', { tracks }),
    relocateSearch: (folder, tracks) => call('relocate_search', { folder, tracks }),
    relocateApply: (moves) => call('relocate_apply', { moves }),
    onRelocateProgress: (cb) => listen<RelocateProgress>('relocate-progress', (e) => cb(e.payload)),
    onAnalysisProgress: (cb) => listen<AnalysisProgress>('analysis-progress', (e) => cb(e.payload)),
    onExportProgress: (cb) => listen<CopyProgress>('export-progress', (e) => cb(e.payload)),
    audioUrl: (path) => convertFileSrc(path),
    pickFile: async (filters) => {
      const { open } = await import('@tauri-apps/plugin-dialog');
      const r = await open({ multiple: false, directory: false, filters });
      return typeof r === 'string' ? r : null;
    },
    pickFolder: async () => {
      const { open } = await import('@tauri-apps/plugin-dialog');
      const r = await open({ multiple: false, directory: true });
      return typeof r === 'string' ? r : null;
    },
  };
}

/** Calls that change the library (and with it the undo history). */
const EDITS = [
  'createNode',
  'renameNode',
  'moveNode',
  'deleteNode',
  'smartCreate',
  'smartUpdate',
  'smartDetach',
  'addTracksToNode',
  'removeTracksFromNode',
  'setNodeTracks',
  'updateTrack',
  'updateTracks',
  'setCues',
  'setBeatMarkers',
  'deleteTracks',
  'importApply',
  'analyzeTracks',
  'tagsApply',
  'relocateApply',
  'duplicatesMerge',
  'gigCuesApply',
  'autoCues',
  'energyEstimate',
] as const satisfies (keyof Backend)[];

let editListener: (() => void) | null = null;

/** `cb` runs after every call that changes the library (successful or not). */
export function onLibraryEdit(cb: () => void) {
  editListener = cb;
}

function notifyingEdits(b: Backend): Backend {
  const out = { ...b } as unknown as Record<string, unknown>;
  for (const name of EDITS) {
    const f = b[name] as (...args: unknown[]) => Promise<unknown>;
    out[name] = async (...args: unknown[]) => {
      try {
        return await f(...args);
      } finally {
        editListener?.();
      }
    };
  }
  return out as unknown as Backend;
}

export const api: Backend = notifyingEdits(isTauri() ? createTauriBackend() : createMockBackend());
