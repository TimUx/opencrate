// SPDX-License-Identifier: GPL-3.0-or-later
// Application state (Svelte 5 runes). Components read from `app` and call its methods; all
// backend access goes through `api`.
import { api, onLibraryEdit } from './api';
import { harmonicMatches, type KeyNotation } from './format';
import { t, type MessageKey } from './i18n.svelte';
import type {
  BackendChoice,
  BeatMarker,
  Cue,
  Direction,
  ExportProfile,
  FolderLists,
  HistoryInfo,
  LibraryStats,
  Node,
  NodeId,
  NodeKind,
  Suggestion,
  Track,
  TrackChange,
  TrackDetail,
  TrackId,
  UndoResult,
  WaveformData,
} from './types';

export type View = 'library' | 'import' | 'export' | 'analyze' | 'tags' | 'tools' | 'settings';
export type ToolsTab = 'missing' | 'duplicates' | 'gigcues' | 'quality' | 'backups';

export type ColumnId =
  | 'index'
  | 'cover'
  | 'color'
  | 'title'
  | 'artist'
  | 'album'
  | 'genre'
  | 'bpm'
  | 'key'
  | 'duration'
  | 'rating'
  | 'energy'
  | 'year'
  | 'date_added'
  | 'status';

export const ALL_COLUMNS: ColumnId[] = [
  'index',
  'cover',
  'color',
  'title',
  'artist',
  'album',
  'genre',
  'bpm',
  'key',
  'duration',
  'rating',
  'energy',
  'year',
  'date_added',
  'status',
];

export interface Settings {
  keyNotation: KeyNotation;
  bpmMin: number;
  bpmMax: number;
  backend: BackendChoice;
  columns: ColumnId[];
  /** Widths (px) the user dragged; other columns use their default width. */
  columnWidths: Partial<Record<ColumnId, number>>;
  /** Set auto cues (free pads only) after an analysis. */
  autoCuesAfterAnalysis: boolean;
  /** The user's own AcoustID application key (acoustid.org/new-application); empty = none. */
  acoustidKey: string;
  /** Music folders whose new files are imported at start-up and every 15 minutes. */
  watchFolders: string[];
  watchLists: FolderLists;
  exportProfiles: ExportProfile[];
}

const SETTINGS_KEY = 'opencrate.settings';

function loadSettings(): Settings {
  const defaults: Settings = {
    keyNotation: 'camelot',
    bpmMin: 85,
    bpmMax: 175,
    backend: 'auto',
    columns: [
      'index',
      'color',
      'title',
      'artist',
      'bpm',
      'key',
      'energy',
      'duration',
      'rating',
      'status',
    ],
    columnWidths: {},
    acoustidKey: '',
    autoCuesAfterAnalysis: false,
    watchFolders: [],
    watchLists: 'tree',
    exportProfiles: [],
  };
  try {
    const raw = localStorage.getItem(SETTINGS_KEY);
    if (raw) return { ...defaults, ...JSON.parse(raw) };
  } catch {
    // storage unavailable – defaults
  }
  return defaults;
}

export interface Toast {
  id: number;
  text: string;
  kind: 'info' | 'error';
}

class AppState {
  view = $state<View>('library');
  tracks = $state<Track[]>([]);
  nodes = $state<Node[]>([]);
  stats = $state<LibraryStats | null>(null);
  /** `null` = whole collection */
  selectedNode = $state<NodeId | null>(null);
  nodeTrackIds = $state<TrackId[]>([]);
  /** Selected rows as positions in `baseRows` (unique also for duplicates in a playlist). */
  selection = $state<number[]>([]);
  /** Bumped to ask the player to start playback of `current` (double-click, Enter). */
  playRequest = $state(0);
  /** Track loaded into the panel. */
  current = $state<TrackDetail | null>(null);
  waveform = $state<WaveformData | null>(null);
  search = $state('');
  bpmFilter = $state<[number | null, number | null]>([null, null]);
  keyFilter = $state<number | null>(null);
  harmonic = $state(false);
  sort = $state<{ column: ColumnId; dir: 1 | -1 } | null>(null);
  settings = $state<Settings>(loadSettings());
  metaOpen = $state(false);
  toasts = $state<Toast[]>([]);
  busy = $state(false);
  /** Tracks handed to the analysis view from the table's context menu. */
  analyzeQueue = $state<{ ids: TrackId[]; overwrite: boolean } | null>(null);
  /** Imports new files from the watch folders. `manual` also reports when nothing was new;
   *  automatic looks stay silent when another job is running. */
  async watchScan(manual = false) {
    const folders = this.settings.watchFolders;
    if (!folders.length) return;
    let r;
    try {
      r = await api.watchScan(folders, this.settings.watchLists);
    } catch (e) {
      if (manual) this.toast(String(e), 'error');
      return;
    }
    if (r.tracks_added) {
      await this.loadAll();
      this.toast(t('watch.added', { n: r.tracks_added }));
    } else if (manual) {
      this.toast(t('watch.nothing'));
    }
    if (manual && r.unavailable.length)
      this.toast(t('watch.unavailable', { dirs: r.unavailable.join(', ') }), 'error');
  }

  /** Writes the library's metadata into the audio files of `ids`, after showing what changes. */
  async writeTags(ids: TrackId[]) {
    const plan = await this.guard(() => api.tagsWritePlan(ids));
    if (!plan) return;
    if (!plan.length) {
      this.toast(t('tagwrite.nothing'));
      return;
    }
    // Local bookkeeping, never rendered.
    // eslint-disable-next-line svelte/prefer-svelte-reactivity
    const counts = new Map<string, number>();
    for (const f of plan)
      for (const c of f.changes) counts.set(c.field, (counts.get(c.field) ?? 0) + 1);
    const fields = [...counts]
      .map(([f, n]) => `${t(`tagwrite.field.${f}` as MessageKey)} ${n}`)
      .join(', ');
    if (!confirm(t('tagwrite.confirm', { n: plan.length, fields }))) return;
    const r = await this.guard(() => api.tagsWrite(plan.map((f) => f.track_id)));
    if (!r) return;
    this.toast(
      t('tagwrite.done', { n: r.files_written }) +
        (r.failed.length
          ? ` · ${t('tagwrite.failed', { n: r.failed.length, first: r.failed[0][1] })}`
          : ''),
      r.failed.length ? 'error' : 'info',
    );
  }

  /** Sets auto cues on `ids` and reports the result. */
  async autoCues(ids: TrackId[], replace: boolean) {
    const r = await this.guard(() => api.autoCues(ids, replace));
    if (!r) return;
    this.toast(t('autocue.done', { cues: r.cues_set, tracks: r.tracks, skipped: r.not_analyzed }));
    if (this.current) await this.loadTrack(this.current.track.id);
    await this.loadAll();
  }

  /** Open section of the tools view. */
  toolsTab = $state<ToolsTab>('missing');
  /** Tracks handed to the tag view from the table's context menu. */
  tagsQueue = $state<TrackId[] | null>(null);
  /** Preselected lists for the export view ("Export this playlist"). */
  exportSelection = $state<NodeId[]>([]);
  /** What undo/redo would revert next. */
  history = $state<HistoryInfo>({ undo: null, redo: null });

  trackIndex = $derived(new Map(this.tracks.map((t) => [t.id, t])));

  selectedIds = $derived(
    this.selection
      .map((p) => this.baseRows[p]?.t.id)
      .filter((id): id is TrackId => id !== undefined),
  );

  currentNode = $derived(this.nodes.find((n) => n.id === this.selectedNode) ?? null);

  /** Base rows: collection or the selected list, in list order. Duplicates in playlists are
   *  kept; `pos` is the position within the list. */
  baseRows = $derived.by(() => {
    if (this.plan)
      return this.plan.list
        .map((s, pos) => ({ t: this.trackIndex.get(s.track_id), pos }))
        .filter((r): r is { t: Track; pos: number } => r.t !== undefined);
    if (this.selectedNode === null) return this.tracks.map((t, pos) => ({ t, pos }));
    return this.nodeTrackIds
      .map((id, pos) => ({ t: this.trackIndex.get(id), pos }))
      .filter((r): r is { t: Track; pos: number } => r.t !== undefined);
  });

  rows = $derived.by(() => {
    const words = this.search.toLowerCase().split(/\s+/).filter(Boolean);
    const [lo, hi] = this.bpmFilter;
    const keys =
      this.keyFilter === null
        ? null
        : new Set(this.harmonic ? harmonicMatches(this.keyFilter) : [this.keyFilter]);
    let rows = this.baseRows.filter(({ t }) => {
      if (lo !== null && (t.bpm ?? 0) < lo) return false;
      if (hi !== null && (t.bpm ?? Infinity) > hi) return false;
      if (keys && (t.key === null || !keys.has(t.key))) return false;
      if (!words.length) return true;
      const hay =
        `${t.title} ${t.artist} ${t.album} ${t.genre} ${t.comment} ${t.path}`.toLowerCase();
      return words.every((w) => hay.includes(w));
    });
    if (this.sort) {
      const { column, dir } = this.sort;
      const val = (r: { t: Track; pos: number }): string | number => {
        const t = r.t;
        switch (column) {
          case 'index':
            return r.pos;
          case 'bpm':
            return t.bpm ?? -1;
          case 'key':
            return t.key ?? -1;
          case 'duration':
            return t.duration_sec ?? -1;
          case 'rating':
            return t.rating;
          case 'energy':
            return t.energy ?? -1;
          case 'year':
            return t.year ?? -1;
          case 'date_added':
            return t.date_added;
          case 'color':
            return t.color ?? -1;
          case 'cover':
            // Tracks of one album share a cover.
            return t.album.toLowerCase();
          case 'status':
            return (t.missing ? 2 : 0) + (t.analyzed_at ? 0 : 1);
          default:
            return (t[column] ?? '').toString().toLowerCase();
        }
      };
      rows = [...rows].sort((a, b) => {
        const x = val(a);
        const y = val(b);
        return (x < y ? -1 : x > y ? 1 : 0) * dir;
      });
    }
    return rows;
  });

  saveSettings() {
    try {
      localStorage.setItem(SETTINGS_KEY, JSON.stringify(this.settings));
    } catch {
      // ignore
    }
  }

  toast(text: string, kind: Toast['kind'] = 'info') {
    const id = Date.now() + Math.random();
    this.toasts.push({ id, text, kind });
    setTimeout(
      () => (this.toasts = this.toasts.filter((t) => t.id !== id)),
      kind === 'error' ? 8000 : 4000,
    );
  }

  /** Runs a backend call and shows errors as toast. */
  async guard<T>(f: () => Promise<T>): Promise<T | undefined> {
    try {
      return await f();
    } catch (e) {
      this.toast(String(e), 'error');
      return undefined;
    }
  }

  async refreshHistory() {
    const h = await api.historyInfo().catch(() => null);
    if (h) this.history = h;
  }

  /** Undo (or redo) the last edit and reload what it may have changed. */
  async undo(redo = false) {
    const r: UndoResult | undefined = await this.guard(() => (redo ? api.redo() : api.undo()));
    if (!r) return;
    this.history = r.history;
    if (!r.action) {
      if (!redo) this.toast(t('undo.nothing'));
      return;
    }
    const action = t(`undo.${r.action}` as 'undo.update_track');
    this.toast(t(redo ? 'undo.redone' : 'undo.undone', { action }));
    await this.loadAll();
    const cur = this.current;
    if (cur) {
      if (this.trackIndex.has(cur.track.id)) {
        const detail = await this.guard(() => api.trackDetail(cur.track.id));
        if (detail) this.current = detail;
      } else {
        this.current = null;
        this.waveform = null;
      }
    }
    const pos = new Set(this.baseRows.map((_, i) => i));
    this.selection = this.selection.filter((p) => pos.has(p));
  }

  async loadAll() {
    await this.guard(async () => {
      const [tracks, nodes, stats] = await Promise.all([
        api.listTracks(),
        api.listNodes(),
        api.libraryStats(),
      ]);
      this.tracks = tracks;
      this.nodes = nodes;
      this.stats = stats;
      if (this.selectedNode !== null && !nodes.some((n) => n.id === this.selectedNode)) {
        this.selectedNode = null;
      }
      await this.loadNodeTracks();
    });
  }

  async refreshNodes() {
    await this.guard(async () => {
      this.nodes = await api.listNodes();
      this.stats = await api.libraryStats();
    });
  }

  async loadNodeTracks() {
    const node = this.currentNode;
    this.nodeTrackIds =
      node && node.kind !== 'folder' ? await api.nodeTracks(node.id) : this.folderTracks(node);
  }

  /** A folder shows the tracks of all lists inside it (loaded lazily). */
  private folderTracks(node: Node | null): TrackId[] {
    if (!node) return [];
    void this.loadFolderTracks(node.id);
    return [];
  }

  private async loadFolderTracks(folder: NodeId) {
    const lists: Node[] = [];
    const walk = (parent: NodeId) =>
      this.nodes
        .filter((n) => n.parent_id === parent)
        .forEach((n) => (n.kind === 'folder' ? walk(n.id) : lists.push(n)));
    walk(folder);
    // Local scratch set, never exposed as state.
    // eslint-disable-next-line svelte/prefer-svelte-reactivity
    const seen = new Set<TrackId>();
    const out: TrackId[] = [];
    for (const l of lists) {
      for (const id of await api.nodeTracks(l.id)) {
        if (!seen.has(id)) {
          seen.add(id);
          out.push(id);
        }
      }
    }
    if (this.selectedNode === folder) this.nodeTrackIds = out;
  }

  /** Set planner: suggestions for the track after `from` replace the table rows. */
  plan = $state<{
    from: TrackId;
    direction: Direction;
    exclude: TrackId[];
    list: Suggestion[];
  } | null>(null);

  /** Starts the planner for the loaded track; the tracks of the open list count as played. */
  async startPlan() {
    const cur = this.current?.track;
    if (!cur) return;
    const exclude =
      this.currentNode && this.currentNode.kind !== 'folder' ? [...this.nodeTrackIds] : [];
    this.selection = [];
    this.plan = { from: cur.id, direction: 'hold', exclude, list: [] };
    await this.refreshPlan();
  }

  async refreshPlan() {
    const p = this.plan;
    if (!p) return;
    const list = await this.guard(() =>
      api.planNext(p.from, {
        direction: p.direction,
        exclude: $state.snapshot(p.exclude),
        limit: 50,
        max_bpm_diff: 8,
      }),
    );
    if (list && this.plan === p) {
      this.selection = [];
      p.list = list;
    }
  }

  /** The planner follows the loaded track; the previous one counts as played. */
  async planFollow(id: TrackId) {
    const p = this.plan;
    if (!p || p.from === id) return;
    if (!p.exclude.includes(p.from)) p.exclude.push(p.from);
    p.from = id;
    await this.refreshPlan();
  }

  async estimateEnergy(ids: TrackId[], overwrite: boolean) {
    const r = await this.guard(() => api.energyEstimate(ids, overwrite));
    if (!r) return;
    this.toast(t('energy.done', { set: r.set, kept: r.kept, skipped: r.not_analyzed }));
    await this.loadAll();
  }

  async selectNode(id: NodeId | null) {
    this.plan = null;
    this.selectedNode = id;
    this.view = 'library';
    this.selection = [];
    this.sort = id === null ? this.sort : null;
    await this.guard(() => this.loadNodeTracks());
  }

  async loadTrack(id: TrackId) {
    await this.guard(async () => {
      const [detail, waveform] = await Promise.all([api.trackDetail(id), api.trackWaveform(id)]);
      this.current = detail;
      this.waveform = waveform;
    });
  }

  private replaceTrack(t: Track) {
    const i = this.tracks.findIndex((x) => x.id === t.id);
    if (i >= 0) this.tracks[i] = t;
    if (this.current?.track.id === t.id) this.current.track = t;
  }

  async saveTrack(t: Track) {
    const saved = await this.guard(() => api.updateTrack($state.snapshot(t)));
    if (saved) this.replaceTrack(saved);
  }

  /** Sets the same fields on several tracks (one undo step). */
  async saveTracks(ids: TrackId[], changes: TrackChange[]) {
    const saved = await this.guard(() => api.updateTracks(ids, changes));
    for (const t of saved ?? []) this.replaceTrack(t);
  }

  async saveCues(cues: Cue[]) {
    const cur = this.current;
    if (!cur) return;
    const saved = await this.guard(() => api.setCues(cur.track.id, $state.snapshot(cues)));
    if (saved) cur.cues = saved;
  }

  async saveGrid(markers: BeatMarker[], bpm: number | null) {
    const cur = this.current;
    if (!cur) return;
    await this.guard(async () => {
      const saved = await api.setBeatMarkers(cur.track.id, $state.snapshot(markers), bpm);
      cur.beat_markers = markers;
      this.replaceTrack(saved);
    });
  }

  async createNode(parent: NodeId | null, name: string, kind: NodeKind) {
    const id = await this.guard(() => api.createNode(parent, name, kind));
    await this.refreshNodes();
    return id;
  }

  async addToNode(id: NodeId, tracks: TrackId[]) {
    const node = this.nodes.find((n) => n.id === id);
    if (!node || node.kind === 'folder' || !tracks.length) return;
    await this.guard(() => api.addTracksToNode(id, tracks));
    if (this.selectedNode === id) await this.loadNodeTracks();
    this.toast(`+${tracks.length} → ${node.name}`);
  }

  /** Removes the rows at the given positions from the current playlist/crate. */
  async removeFromCurrent(positions: number[]) {
    const node = this.currentNode;
    if (!node || node.kind === 'folder') return;
    const drop = new Set(positions);
    const next = this.nodeTrackIds.filter((_, i) => !drop.has(i));
    await this.guard(() => api.setNodeTracks(node.id, next));
    this.nodeTrackIds = next;
    this.selection = [];
  }

  /** Moves rows (positions) of the current playlist before position `target`. */
  async reorderCurrent(positions: number[], target: number) {
    const node = this.currentNode;
    if (!node || node.kind !== 'playlist') return;
    const moving = new Set(positions);
    const moved = this.nodeTrackIds.filter((_, i) => moving.has(i));
    const rest: TrackId[] = [];
    let insertAt = 0;
    this.nodeTrackIds.forEach((id, i) => {
      if (i === target) insertAt = rest.length;
      if (!moving.has(i)) rest.push(id);
    });
    if (target >= this.nodeTrackIds.length) insertAt = rest.length;
    rest.splice(insertAt, 0, ...moved);
    this.nodeTrackIds = rest;
    await this.guard(() => api.setNodeTracks(node.id, rest));
  }
}

export const app = new AppState();
onLibraryEdit(() => void app.refreshHistory());
