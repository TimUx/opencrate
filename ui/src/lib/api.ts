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
  BeatMarker,
  CopyProgress,
  Cue,
  DeviceInfo,
  ExportOptions,
  ExportPreview,
  ExportReport,
  ImportFormat,
  ImportPreview,
  ImportReport,
  LibraryStats,
  Node,
  NodeId,
  NodeKind,
  Track,
  TrackDetail,
  TrackId,
  WaveformData,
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
  addTracksToNode(id: NodeId, tracks: TrackId[]): Promise<void>;
  removeTracksFromNode(id: NodeId, tracks: TrackId[]): Promise<void>;
  setNodeTracks(id: NodeId, tracks: TrackId[]): Promise<void>;
  trackDetail(id: TrackId): Promise<TrackDetail>;
  trackWaveform(id: TrackId): Promise<WaveformData | null>;
  updateTrack(track: Track): Promise<Track>;
  setCues(trackId: TrackId, cues: Cue[]): Promise<Cue[]>;
  setBeatMarkers(trackId: TrackId, markers: BeatMarker[]): Promise<void>;
  deleteTracks(ids: TrackId[]): Promise<void>;
  defaultMixxxPath(): Promise<string | null>;
  importPreview(format: ImportFormat, path: string): Promise<ImportPreview>;
  importApply(intoFolder: string | null, replaceCues: boolean): Promise<ImportReport>;
  exportPreview(options: ExportOptions): Promise<ExportPreview>;
  exportRun(options: ExportOptions): Promise<ExportReport>;
  analyzeTracks(request: AnalyzeRequest): Promise<AnalysisReport>;
  cancelJob(): Promise<void>;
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
    addTracksToNode: (id, tracks) => call('add_tracks_to_node', { id, tracks }),
    removeTracksFromNode: (id, tracks) => call('remove_tracks_from_node', { id, tracks }),
    setNodeTracks: (id, tracks) => call('set_node_tracks', { id, tracks }),
    trackDetail: (id) => call('track_detail', { id }),
    trackWaveform: async (id) => parseWaveform(await call<ArrayBuffer>('track_waveform', { id })),
    updateTrack: (track) => call('update_track', { track }),
    setCues: (trackId, cues) => call('set_cues', { trackId, cues }),
    setBeatMarkers: (trackId, markers) => call('set_beat_markers', { trackId, markers }),
    deleteTracks: (ids) => call('delete_tracks', { ids }),
    defaultMixxxPath: () => call('default_mixxx_path'),
    importPreview: (format, path) => call('import_preview', { format, path }),
    importApply: (intoFolder, replaceCues) => call('import_apply', { intoFolder, replaceCues }),
    exportPreview: (options) => call('export_preview', { options }),
    exportRun: (options) => call('export_run', { options }),
    analyzeTracks: (request) => call('analyze_tracks', { request }),
    cancelJob: () => call('cancel_job'),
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

export const api: Backend = isTauri() ? createTauriBackend() : createMockBackend();
