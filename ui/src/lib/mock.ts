// SPDX-License-Identifier: GPL-3.0-or-later
// In-memory demo backend for running the UI in a plain browser (no Tauri). Generates a
// deterministic library so the interface can be developed and tested without real data.
import type { Backend } from './api';
import { camelotNumber } from './format';
import type {
  AnalysisProgress,
  BackupInfo,
  BeatMarker,
  Condition,
  CopyProgress,
  CoverProgress,
  Cue,
  EnergyReport,
  GigCueReport,
  KeyMatch,
  Node,
  NodeId,
  QualityIssue,
  QualityProgress,
  RelocateProgress,
  Relocation,
  SmartRules,
  Suggestion,
  TagCandidate,
  TagField,
  TagsProgress,
  Track,
  TrackId,
  TrackMatches,
  WaveformData,
} from './types';

function rng(seed: number) {
  let s = seed >>> 0 || 1;
  return () => {
    s ^= s << 13;
    s ^= s >>> 17;
    s ^= s << 5;
    return (s >>> 0) / 4294967296;
  };
}

const ARTISTS = [
  'Nora Vale',
  'Kalt & Klar',
  'Moonwake',
  'Dexter Rhine',
  'Sublevel',
  'Ana Ferro',
  'Lumen 7',
  'The Night Shift',
  'Ostkreuz',
  'Marlo Kent',
  'Pulsewidth',
  'Vienna Drift',
];
const WORDS = [
  'Midnight',
  'Signal',
  'Echoes',
  'Warehouse',
  'Drift',
  'Neon',
  'Afterglow',
  'Pressure',
  'Gravity',
  'Velvet',
  'Static',
  'Horizon',
  'Tidal',
  'Circuit',
  'Ember',
  'Low End',
];
const GENRES = ['House', 'Tech House', 'Techno', 'Deep House', 'Drum & Bass', 'Disco'];

function buildLibrary() {
  const r = rng(42);
  const pick = <T>(a: T[]) => a[Math.floor(r() * a.length)];
  const tracks: Track[] = [];
  const cues = new Map<TrackId, Cue[]>();
  const grids = new Map<TrackId, BeatMarker[]>();
  for (let i = 1; i <= 240; i++) {
    const genre = pick(GENRES);
    const bpm =
      genre === 'Drum & Bass' ? 172 + Math.round(r() * 4) : 118 + Math.round(r() * 14 * 2) / 2;
    const analyzed = r() > 0.15;
    const duration = 240 + Math.round(r() * 240);
    const t: Track = {
      id: i,
      path: `/home/dj/Music/${genre}/${pick(ARTISTS)} - ${pick(WORDS)} ${pick(WORDS)}.mp3`,
      title: `${pick(WORDS)} ${pick(WORDS)}${r() > 0.7 ? ' (Extended Mix)' : ''}`,
      artist: pick(ARTISTS),
      album: r() > 0.5 ? `${pick(WORDS)} EP` : '',
      genre,
      comment: '',
      year: 2015 + Math.floor(r() * 11),
      track_no: null,
      duration_sec: duration,
      bitrate: 320,
      samplerate: 44100,
      file_size: duration * 40000,
      file_mtime: null,
      bpm: analyzed ? bpm : null,
      bpm_locked: r() > 0.9,
      key: analyzed ? Math.floor(r() * 24) : null,
      rating: Math.floor(r() * 6),
      energy: analyzed ? Math.max(1, Math.min(10, Math.round((bpm - 95) / 5 + r() * 3))) : null,
      color: r() > 0.8 ? pick([0xe03c3c, 0x32be44, 0x3c78e0, 0xf2d21b]) : null,
      date_added: 1_700_000_000 + Math.floor(r() * 60_000_000),
      analyzed_at: analyzed ? 1_730_000_000 : null,
      missing: r() > 0.97,
    };
    tracks.push(t);
    if (analyzed) {
      const first = r() * (60 / bpm);
      grids.set(i, [{ position_sec: first, bpm, beat_in_bar: 1 }]);
      const beat = 60 / bpm;
      const list: Cue[] = [
        {
          id: i * 100,
          track_id: i,
          kind: 'load',
          slot: null,
          start_sec: first,
          length_sec: 0,
          label: '',
          color: null,
        },
      ];
      const pads = Math.floor(r() * 6);
      for (let p = 0; p < pads; p++) {
        list.push({
          id: i * 100 + p + 1,
          track_id: i,
          kind: 'hot_cue',
          slot: p,
          start_sec: first + beat * 32 * (p * 2 + 1),
          length_sec: 0,
          label: p === 0 ? 'Intro' : p === 2 ? 'Drop' : '',
          color: null,
        });
      }
      if (r() > 0.5) {
        list.push({
          id: i * 100 + 20,
          track_id: i,
          kind: 'loop',
          slot: null,
          start_sec: first + beat * 64,
          length_sec: beat * 16,
          label: 'Loop 16',
          color: null,
        });
      }
      cues.set(i, list);
    }
  }
  // A few songs imported twice (a download next to the purchased file).
  for (const [n, src] of [17, 42, 88, 150].entries()) {
    const o = tracks[src - 1];
    tracks.push({
      ...o,
      id: 241 + n,
      path: `/home/dj/Downloads/${o.artist} - ${o.title}.mp3`,
      title: n === 1 ? o.title.toUpperCase() : o.title,
      duration_sec: (o.duration_sec ?? 0) + (n % 2 ? 1 : 0),
      bitrate: 192,
      bpm: null,
      key: null,
      rating: n === 2 ? 5 : 0,
      energy: null,
      analyzed_at: null,
      missing: false,
    });
  }
  const nodes: Node[] = [
    { id: 1, parent_id: null, name: 'Gigs', kind: 'folder', position: 0 },
    { id: 2, parent_id: 1, name: 'Friday Set', kind: 'playlist', position: 0 },
    { id: 3, parent_id: 1, name: 'Warm Up', kind: 'playlist', position: 1 },
    { id: 4, parent_id: null, name: 'Peak Time', kind: 'crate', position: 1 },
    { id: 5, parent_id: null, name: 'Mixxx', kind: 'folder', position: 2 },
    { id: 6, parent_id: 5, name: 'Late Night', kind: 'playlist', position: 0 },
    { id: 7, parent_id: null, name: 'House 120–126', kind: 'playlist', position: 3, smart: true },
  ];
  const smart = new Map<NodeId, SmartRules>([
    [
      7,
      {
        match_all: true,
        conditions: [
          { type: 'text', field: 'genre', op: 'contains', value: 'house' },
          { type: 'bpm', min: 120, max: 126 },
          { type: 'rating', min: 3 },
        ],
        sort: 'bpm',
        descending: false,
        limit: null,
      },
    ],
  ]);
  const members = new Map<NodeId, TrackId[]>([
    [2, [12, 5, 77, 31, 8, 140, 91, 23]],
    [3, [3, 4, 18, 66, 102]],
    [4, [5, 8, 40, 41, 42, 120, 130]],
    [6, [200, 201, 7, 242]],
  ]);
  return { tracks, cues, grids, nodes, members, smart };
}

function demoWaveform(id: TrackId, duration: number): WaveformData {
  const r = rng(id * 7919);
  const rate = 150;
  const n = Math.round(duration * rate);
  const detail = new Uint8Array(n * 4);
  const beat = 60 / 124;
  for (let i = 0; i < n; i++) {
    const t = i / rate;
    const phase = (t % beat) / beat;
    const section = Math.sin((t / duration) * Math.PI * 6) * 0.3 + 0.7;
    const breakdown = t > duration * 0.45 && t < duration * 0.55 ? 0.25 : 1;
    const kick = Math.exp(-phase * 9) * breakdown;
    const low = Math.min(1, kick * 0.9 * section);
    const mid = Math.min(1, 0.12 + 0.22 * section * r() + kick * 0.15);
    const high = Math.min(1, 0.05 + 0.2 * r() * (phase > 0.45 && phase < 0.6 ? 1.8 : 0.5));
    const peak = Math.min(1, Math.max(low, mid, high) * 1.1);
    detail.set([peak * 255, low * 255, mid * 255, high * 255], i * 4);
  }
  const overview = new Uint8Array(1000 * 4);
  for (let o = 0; o < 1000; o++) {
    const a = Math.floor((o * n) / 1000);
    const b = Math.max(a + 1, Math.floor(((o + 1) * n) / 1000));
    const acc = [0, 0, 0, 0];
    for (let i = a; i < b; i++) {
      acc[0] = Math.max(acc[0], detail[i * 4]);
      for (let k = 1; k < 4; k++) acc[k] += detail[i * 4 + k] / (b - a);
    }
    overview.set(acc, o * 4);
  }
  return { overview, detail, detailRate: rate };
}

/** A generated cover for most demo tracks (same album → same cover). */
function demoCover(t: Track): string | null {
  const seed = [...(t.album || t.artist)].reduce((h, c) => (h * 31 + c.charCodeAt(0)) >>> 0, 7);
  if (seed % 5 === 0) return null;
  const r = rng(seed);
  const hue = Math.floor(r() * 360);
  const hue2 = (hue + 40 + Math.floor(r() * 120)) % 360;
  const rings = Array.from(
    { length: 4 },
    (_, i) =>
      `<circle cx="${30 + r() * 40}" cy="${30 + r() * 40}" r="${8 + i * 9}" fill="none" stroke="hsl(${hue2} 80% 70% / ${0.5 - i * 0.1})" stroke-width="${2 + r() * 4}"/>`,
  ).join('');
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><defs><linearGradient id="g" x2="1" y2="1"><stop offset="0" stop-color="hsl(${hue} 70% 45%)"/><stop offset="1" stop-color="hsl(${hue2} 60% 18%)"/></linearGradient></defs><rect width="100" height="100" fill="url(#g)"/>${rings}</svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

export function createMockBackend(): Backend {
  const db = buildLibrary();
  let nextNode = 100;
  let nextCue = 100_000;
  const analysisListeners = new Set<(p: AnalysisProgress) => void>();
  const tagsListeners = new Set<(p: TagsProgress) => void>();
  const relocateListeners = new Set<(p: RelocateProgress) => void>();
  /** Like the core: suggest fields that are empty and would get a value. */
  const fill = (t: Track, c: TagCandidate): TagField[] => {
    const f: TagField[] = [];
    if (!t.album && c.album) f.push('album');
    if (!t.genre && c.genre) f.push('genre');
    if (t.year === null && c.year !== null) f.push('year');
    if (t.track_no === null && c.track_no !== null) f.push('track_no');
    return f;
  };
  const exportListeners = new Set<(p: CopyProgress) => void>();
  const qualityListeners = new Set<(p: QualityProgress) => void>();
  const coverListeners = new Set<(p: CoverProgress) => void>();
  /** Tracks that got a cover from the (pretend) Cover Art Archive. */
  const downloaded = new Set<TrackId>();
  let cancelled = false;

  // Undo: a snapshot of the whole demo library before each edit.
  type Snapshot = { action: string; data: ReturnType<typeof buildLibrary> };
  const undoStack: Snapshot[] = [];
  let redoStack: Snapshot[] = [];
  let lastImport = '';
  const copy = () => structuredClone({ ...db });
  const edit = (action: string) => {
    undoStack.push({ action, data: copy() });
    if (undoStack.length > 100) undoStack.shift();
    redoStack = [];
  };
  // Backups: snapshots with a fake file name.
  const backups: { info: BackupInfo; data: ReturnType<typeof buildLibrary> }[] = [];
  const backupDir = '/home/dj/.local/share/OpenCrate/backups';
  const backup = (reason: string, created = Math.floor(Date.now() / 1000)) => {
    const stamp = new Date(created * 1000).toISOString().slice(0, 19).replace('T', '_');
    const info: BackupInfo = {
      path: `${backupDir}/library-${stamp.replaceAll(':', '-')}-${reason}.sqlite`,
      created,
      size: 3_400_000 + db.tracks.length * 2100,
      reason,
    };
    backups.unshift({ info, data: copy() });
    return info;
  };
  {
    const now = Math.floor(Date.now() / 1000);
    backup('manual', now - 9 * 86400);
    backup('import', now - 3 * 86400 - 5000);
    backup('daily', now - 86400 - 300);
    backup('daily', now - 600);
  }
  const history = () => ({
    undo: undoStack.at(-1)?.action ?? null,
    redo: redoStack.at(-1)?.action ?? null,
  });
  const replay = (from: Snapshot[], to: Snapshot[]) => {
    const s = from.pop();
    if (!s) return { action: null, history: history() };
    to.push({ action: s.action, data: copy() });
    Object.assign(db, s.data);
    return { action: s.action, history: history() };
  };

  /** Mirror of `smart.rs`: the tracks the rules select, in their order. */
  const select = (rules: SmartRules): TrackId[] => {
    const now = Date.now() / 1000;
    const range = (v: number | null, min: number | null, max: number | null) =>
      v !== null && (min === null || v >= min) && (max === null || v <= max);
    const ok = (t: Track, c: Condition): boolean => {
      switch (c.type) {
        case 'text': {
          const have = String(t[c.field] ?? '').toLowerCase();
          const want = c.value.trim().toLowerCase();
          return c.op === 'contains'
            ? have.includes(want)
            : c.op === 'not_contains'
              ? !have.includes(want)
              : c.op === 'is'
                ? have.trim() === want
                : have.trim() !== want;
        }
        case 'bpm':
          return range(t.bpm, c.min, c.max);
        case 'key':
          return t.key !== null && c.keys.includes(t.key);
        case 'rating':
          return t.rating >= c.min;
        case 'year':
          return range(t.year, c.min, c.max);
        case 'duration':
          return range(t.duration_sec, c.min, c.max);
        case 'added':
          return t.date_added >= now - c.days * 86400;
        case 'color':
          return t.color === c.color;
        case 'list':
          return (db.members.get(c.node) ?? []).includes(t.id) !== c.not;
        case 'analyzed':
          return (t.analyzed_at !== null) === c.value;
        case 'energy':
          return range(t.energy, c.min, c.max);
      }
    };
    const found = db.tracks.filter((t) =>
      rules.conditions.length === 0
        ? true
        : rules.match_all
          ? rules.conditions.every((c) => ok(t, c))
          : rules.conditions.some((c) => ok(t, c)),
    );
    const val = (t: Track): string | number => {
      switch (rules.sort) {
        case 'artist':
          return `${t.artist}\u0000${t.title}`.toLowerCase();
        case 'title':
          return t.title.toLowerCase();
        case 'duration':
          return t.duration_sec ?? Infinity;
        default:
          return t[rules.sort] ?? Infinity;
      }
    };
    found.sort((a, b) => {
      const [x, y] = [val(a), val(b)];
      const o = x < y ? -1 : x > y ? 1 : 0;
      return rules.descending ? -o : o;
    });
    return found.slice(0, rules.limit ?? undefined).map((t) => t.id);
  };

  const track = (id: TrackId) => {
    const t = db.tracks.find((x) => x.id === id);
    if (!t) throw new Error(`track ${id} not found`);
    return t;
  };
  const reindex = (parent: NodeId | null) =>
    db.nodes
      .filter((n) => n.parent_id === parent)
      .sort((a, b) => a.position - b.position)
      .forEach((n, i) => (n.position = i));

  return {
    demo: true,
    appInfo: async () => ({ version: 'demo', os: 'browser', arch: '', library_path: '(demo)' }),
    computeDevices: async () => [{ name: 'Demo CPU', backend: 'cpu', kind: 'cpu', driver: '' }],
    libraryStats: async () => ({
      tracks: db.tracks.length,
      missing: db.tracks.filter((t) => t.missing).length,
      analyzed: db.tracks.filter((t) => t.analyzed_at).length,
      hot_cues: [...db.cues.values()].flat().filter((c) => c.slot !== null).length,
      cues: [...db.cues.values()].flat().length,
      playlists: db.nodes.filter((n) => n.kind === 'playlist').length,
      crates: db.nodes.filter((n) => n.kind === 'crate').length,
      folders: db.nodes.filter((n) => n.kind === 'folder').length,
    }),
    listTracks: async () => structuredClone(db.tracks),
    listNodes: async () => {
      const out: Node[] = [];
      const walk = (parent: NodeId | null) =>
        db.nodes
          .filter((n) => n.parent_id === parent)
          .sort((a, b) => a.position - b.position)
          .forEach((n) => {
            out.push({ ...n });
            walk(n.id);
          });
      walk(null);
      return out;
    },
    nodeTracks: async (id) => {
      const rules = db.smart.get(id);
      return rules ? select(rules) : [...(db.members.get(id) ?? [])];
    },
    smartRules: async (id) => structuredClone(db.smart.get(id) ?? null),
    smartPreview: async (rules) => select(rules).length,
    smartCreate: async (parent, name, rules) => {
      edit('create_smart_playlist');
      const id = nextNode++;
      const position = db.nodes.filter((n) => n.parent_id === parent).length;
      db.nodes.push({ id, parent_id: parent, name, kind: 'playlist', position, smart: true });
      db.smart.set(id, structuredClone(rules));
      return id;
    },
    smartUpdate: async (id, rules) => {
      edit('edit_smart_playlist');
      db.smart.set(id, structuredClone(rules));
    },
    smartDetach: async (id) => {
      edit('detach_smart_playlist');
      const rules = db.smart.get(id);
      if (rules) db.members.set(id, select(rules));
      db.smart.delete(id);
      const n = db.nodes.find((x) => x.id === id);
      if (n) n.smart = false;
    },
    createNode: async (parent, name, kind) => {
      edit('create_node');
      const id = nextNode++;
      const position = db.nodes.filter((n) => n.parent_id === parent).length;
      db.nodes.push({ id, parent_id: parent, name, kind, position });
      return id;
    },
    renameNode: async (id, name) => {
      edit('rename_node');
      const n = db.nodes.find((x) => x.id === id);
      if (n) n.name = name;
    },
    moveNode: async (id, parent, index) => {
      const n = db.nodes.find((x) => x.id === id);
      if (!n) return;
      edit('move_node');
      for (let p = parent; p !== null; p = db.nodes.find((x) => x.id === p)?.parent_id ?? null) {
        if (p === id) throw new Error('cannot move a folder into itself');
      }
      const old = n.parent_id;
      n.parent_id = parent;
      const siblings = db.nodes
        .filter((x) => x.parent_id === parent && x.id !== id)
        .sort((a, b) => a.position - b.position);
      siblings.splice(Math.min(index, siblings.length), 0, n);
      siblings.forEach((x, i) => (x.position = i));
      reindex(old);
    },
    deleteNode: async (id) => {
      edit('delete_node');
      const doomed = new Set([id]);
      let grew = true;
      while (grew) {
        grew = false;
        for (const n of db.nodes) {
          if (n.parent_id !== null && doomed.has(n.parent_id) && !doomed.has(n.id)) {
            doomed.add(n.id);
            grew = true;
          }
        }
      }
      const parent = db.nodes.find((n) => n.id === id)?.parent_id ?? null;
      db.nodes = db.nodes.filter((n) => !doomed.has(n.id));
      reindex(parent);
    },
    addTracksToNode: async (id, tracks) => {
      edit('add_tracks_to_node');
      const list = db.members.get(id) ?? [];
      const kind = db.nodes.find((n) => n.id === id)?.kind;
      for (const t of tracks) if (kind !== 'crate' || !list.includes(t)) list.push(t);
      db.members.set(id, list);
    },
    removeTracksFromNode: async (id, tracks) => {
      edit('remove_tracks_from_node');
      db.members.set(
        id,
        (db.members.get(id) ?? []).filter((t) => !tracks.includes(t)),
      );
    },
    setNodeTracks: async (id, tracks) => {
      edit('set_node_tracks');
      db.members.set(id, [...tracks]);
    },
    trackDetail: async (id) => ({
      track: structuredClone(track(id)),
      cues: structuredClone(db.cues.get(id) ?? []),
      beat_markers: structuredClone(db.grids.get(id) ?? []),
      file_exists: false,
    }),
    trackWaveform: async (id) => {
      const t = track(id);
      return t.analyzed_at ? demoWaveform(id, t.duration_sec ?? 300) : null;
    },
    updateTrack: async (t) => {
      edit('update_track');
      const i = db.tracks.findIndex((x) => x.id === t.id);
      db.tracks[i] = { ...db.tracks[i], ...t, path: db.tracks[i].path };
      return structuredClone(db.tracks[i]);
    },
    updateTracks: async (ids, changes) => {
      edit('update_tracks');
      return ids.map((id) => {
        const t = track(id);
        for (const c of changes) Object.assign(t, c);
        t.rating = Math.min(5, t.rating);
        if (t.energy !== null) t.energy = Math.max(1, Math.min(10, t.energy));
        return structuredClone(t);
      });
    },
    setCues: async (trackId, cues) => {
      edit('set_cues');
      const stored = cues.map((c) => ({ ...c, track_id: trackId, id: c.id || nextCue++ }));
      db.cues.set(trackId, stored);
      return structuredClone(stored);
    },
    setBeatMarkers: async (trackId, markers, bpm) => {
      edit('set_beat_markers');
      db.grids.set(trackId, structuredClone(markers));
      const t = track(trackId);
      t.bpm = bpm;
      return structuredClone(t);
    },
    deleteTracks: async (ids) => {
      edit('delete_tracks');
      db.tracks = db.tracks.filter((t) => !ids.includes(t.id));
      for (const [k, v] of db.members)
        db.members.set(
          k,
          v.filter((t) => !ids.includes(t)),
        );
    },
    trackCover: async (id) =>
      demoCover(track(id)) ?? (downloaded.has(id) ? demoCover({ ...track(id), album: 'x' }) : null),
    historyInfo: async () => history(),
    undo: async () => replay(undoStack, redoStack),
    redo: async () => replay(redoStack, undoStack),
    defaultMixxxPath: async () => '/home/dj/.mixxx/mixxxdb.sqlite',
    importPreview: async (format, path, lists) => {
      await sleep(400);
      lastImport = format;
      if (format === 'folder')
        return {
          source: path,
          summary: {
            tracks: 86,
            missing_files: 0,
            hot_cues: 0,
            cues: 0,
            beatgrids: 0,
            playlists: 0,
            crates: lists === 'none' ? 0 : lists === 'single' ? 1 : 7,
            folders: lists === 'tree' || !lists ? 2 : 0,
          },
          warnings: [
            {
              kind: 'skipped',
              detail: `tags not readable, imported without: ${path}/Edits/broken.mp3`,
            },
          ],
        };
      return {
        source: path,
        summary: {
          tracks: 142,
          missing_files: 3,
          hot_cues: 380,
          cues: 512,
          beatgrids: 139,
          playlists: 12,
          crates: 4,
          folders: 0,
        },
        warnings: [
          { kind: 'missing_file', detail: '/home/dj/Music/old/Gone.mp3' },
          { kind: 'unsupported_cue', detail: 'Track One: hot cue 13 stored as memory cue' },
        ],
      };
    },
    importApply: async () => {
      undoStack.length = 0;
      redoStack = [];
      await sleep(400);
      return {
        summary: {
          tracks: 142,
          missing_files: 3,
          hot_cues: 380,
          cues: 512,
          beatgrids: 139,
          playlists: 12,
          crates: 4,
          folders: 0,
        },
        tracks_added: lastImport === 'folder' ? 86 : 0,
        tracks_updated: 0,
        nodes_created: 0,
        nodes_updated: 0,
      };
    },
    exportPreview: async (o) => {
      await sleep(200);
      const n = o.selection.length ? 24 : db.tracks.length;
      return {
        summary: {
          tracks: n,
          playlists: Math.max(1, o.selection.length),
          folders: 0,
          cues: n * 4,
          hot_cues: n * 3,
          beatgrids: n,
          missing_files: 0,
          files_to_copy: o.copy_files ? n : 0,
          files_up_to_date: 0,
          bytes_to_copy: o.copy_files ? n * 12_000_000 : 0,
        },
        warnings: o.volume
          ? []
          : [
              {
                kind: 'unmappable_path',
                detail: '/home/dj/Music/a.mp3 cannot be expressed on Windows – skipped',
              },
            ],
        outputs: [`${o.out_dir}/OpenCrate/traktor.nml`, `${o.out_dir}/OpenCrate/LIESMICH.txt`],
      };
    },
    exportRun: async (o) => {
      cancelled = false;
      const total = o.copy_files ? 24 : 0;
      for (let i = 0; i < total && !cancelled; i++) {
        exportListeners.forEach((cb) =>
          cb({
            file_index: i,
            file_count: total,
            bytes_done: i * 12e6,
            bytes_total: total * 12e6,
            current: db.tracks[i].path,
          }),
        );
        await sleep(120);
      }
      return {
        files_copied: cancelled ? 0 : total,
        files_up_to_date: 0,
        bytes_copied: total * 12e6,
        files_written: [`${o.out_dir}/OpenCrate/traktor.nml`],
        warnings: [],
        cancelled,
      };
    },
    analyzeTracks: async (req) => {
      undoStack.length = 0;
      redoStack = [];
      cancelled = false;
      let done = 0;
      for (const id of req.tracks) {
        if (cancelled) break;
        await sleep(150);
        const t = track(id);
        t.analyzed_at = 1_732_000_000;
        if (!t.bpm_locked && (req.overwrite || t.bpm === null)) t.bpm = 124;
        if (req.overwrite || t.key === null) t.key = 21;
        done++;
        analysisListeners.forEach((cb) =>
          cb({ done, total: req.tracks.length, path: t.path, error: null }),
        );
      }
      return {
        analyzed: done,
        bpm_set: done,
        key_set: done,
        skipped_locked: 0,
        failed: [],
        cancelled,
      };
    },
    cancelJob: async () => {
      cancelled = true;
    },
    tagsLookup: async (req) => {
      cancelled = false;
      const out: TrackMatches[] = [];
      for (const [i, id] of req.tracks.entries()) {
        if (cancelled) break;
        const t = track(id);
        tagsListeners.forEach((cb) =>
          cb({ done: i, total: req.tracks.length, track_id: id, path: t.path }),
        );
        await sleep(120);
        if (id % 7 === 0) {
          out.push({ track_id: id, candidates: [], error: null });
          continue;
        }
        const base: TagCandidate = {
          recording_id: `demo-${id}`,
          release_id: null,
          release_group_id: null,
          compilation: false,
          title: t.title.replace(' (Extended Mix)', ''),
          artist: t.artist,
          album: t.album || `${t.title.split(' ')[0]} EP`,
          year: t.year ?? 2019,
          track_no: 1 + (id % 4),
          genre: t.genre || 'House',
          duration_sec: t.duration_sec,
          score: id % 4 === 0 ? 0.72 : 0.96,
          via: id % 3 === 0 ? 'fingerprint' : 'search',
          fill: [],
        };
        const other: TagCandidate = {
          ...base,
          recording_id: `demo-${id}-b`,
          album: 'Club Classics, Volume 3',
          compilation: true,
          year: (base.year ?? 2019) + 3,
          track_no: 12,
          score: base.score - 0.1,
        };
        const candidates = id % 4 === 0 ? [base, other] : [base];
        for (const c of candidates) c.fill = fill(t, c);
        out.push({ track_id: id, candidates, error: null });
      }
      tagsListeners.forEach((cb) =>
        cb({ done: out.length, total: req.tracks.length, track_id: 0, path: '' }),
      );
      return out;
    },
    tagsApply: async (updates) => {
      edit('tags_apply');
      let n = 0;
      for (const u of updates) {
        const t = track(u.track_id);
        const before = JSON.stringify(t);
        if (u.title) t.title = u.title;
        if (u.artist) t.artist = u.artist;
        if (u.album) t.album = u.album;
        if (u.genre) t.genre = u.genre;
        if (u.year !== null) t.year = u.year;
        if (u.track_no !== null) t.track_no = u.track_no;
        if (JSON.stringify(t) !== before) n++;
      }
      return n;
    },
    energyEstimate: async (ids, overwrite) => {
      edit('estimate_energy');
      const report: EnergyReport = { set: 0, not_analyzed: 0, kept: 0 };
      for (const id of ids) {
        const t = track(id);
        if (t.energy !== null && !overwrite) report.kept++;
        else if (!t.analyzed_at || !t.bpm) report.not_analyzed++;
        else {
          t.energy = Math.max(1, Math.min(10, Math.round((t.bpm - 95) / 5 + (id % 3))));
          report.set++;
        }
      }
      return report;
    },
    planNext: async (from, options) => {
      const cur = track(from);
      const keyMatch = (a: number | null, b: number | null): KeyMatch => {
        if (a === null || b === null) return 'unknown';
        const same = a >= 12 === b >= 12;
        const step = (((camelotNumber(b) - camelotNumber(a)) % 12) + 12) % 12;
        if (same && step === 0) return 'same';
        if (same && (step === 1 || step === 11)) return 'adjacent';
        if (!same && step === 0) return 'relative';
        if (same && step === 2) return 'boost';
        return 'clash';
      };
      const keyScore: Record<KeyMatch, number> = {
        same: 1,
        adjacent: 0.9,
        relative: 0.9,
        boost: 0.5,
        clash: 0,
        unknown: 0.3,
      };
      const out: Suggestion[] = [];
      for (const t of db.tracks) {
        if (t.id === from || t.missing || options.exclude.includes(t.id)) continue;
        const km = keyMatch(cur.key, t.key);
        let diff: number | null = null;
        if (cur.bpm && t.bpm) {
          const base = cur.bpm;
          diff = [t.bpm, t.bpm * 2, t.bpm / 2]
            .map((b) => ((b - base) / base) * 100)
            .reduce((a, b) => (Math.abs(b) < Math.abs(a) ? b : a));
          if (Math.abs(diff) > options.max_bpm_diff) continue;
        }
        const bpm = diff === null ? 0.3 : 1 - Math.abs(diff) / options.max_bpm_diff;
        const ed = cur.energy !== null && t.energy !== null ? t.energy - cur.energy : null;
        let energy = 0.5;
        if (ed !== null) {
          if (options.direction === 'hold') energy = [1, 0.7, 0.3][Math.min(2, Math.abs(ed))];
          else {
            const d = options.direction === 'up' ? ed : -ed;
            energy = d === 1 || d === 2 ? 1 : d === 0 ? 0.6 : d === 3 ? 0.5 : d > 3 ? 0.2 : 0.1;
          }
        }
        out.push({
          track_id: t.id,
          score: 0.45 * keyScore[km] + 0.3 * bpm + 0.25 * energy,
          key_match: km,
          bpm_diff: diff,
          energy_diff: ed,
        });
      }
      return out.sort((a, b) => b.score - a.score).slice(0, options.limit);
    },
    autoCues: async (ids, replace) => {
      edit('auto_cues');
      let set = 0;
      let tracks = 0;
      let notAnalyzed = 0;
      for (const id of ids) {
        const t = track(id);
        if (!t.analyzed_at || !t.bpm || !t.duration_sec) {
          notAnalyzed++;
          continue;
        }
        tracks++;
        const bar = (4 * 60) / t.bpm;
        const found: [string, number, number][] = [
          ['Intro', 0, 0x32be44],
          ['Drop', 16 * bar, 0xe03c3c],
          ['Breakdown', 48 * bar, 0x3c78e0],
          ['Drop 2', 64 * bar, 0xe03c3c],
          ['Outro', t.duration_sec - 16 * bar, 0xf2d21b],
        ];
        const cues = (db.cues.get(id) ?? []).filter((c) => !(replace && c.kind === 'hot_cue'));
        const free = [0, 1, 2, 3, 4, 5, 6, 7].filter((s) => !cues.some((c) => c.slot === s));
        for (const [label, start, color] of found) {
          if (start >= t.duration_sec || cues.some((c) => Math.abs(c.start_sec - start) < 0.5))
            continue;
          const slot = free.shift();
          if (slot === undefined) break;
          cues.push({
            id: id * 100 + 50 + slot,
            track_id: id,
            kind: 'hot_cue',
            slot,
            start_sec: start,
            length_sec: 0,
            label,
            color,
          });
          set++;
        }
        db.cues.set(id, cues);
      }
      return { tracks, cues_set: set, not_analyzed: notAnalyzed };
    },
    missingRefresh: async () => {
      await sleep(300);
      return db.tracks.filter((t) => t.missing).length;
    },
    relocateSearch: async (folder, ids) => {
      cancelled = false;
      const missing = db.tracks.filter((t) => t.missing && (!ids.length || ids.includes(t.id)));
      const out: Relocation[] = [];
      for (const [i, t] of missing.entries()) {
        if (cancelled) break;
        relocateListeners.forEach((cb) => cb({ files: 1840, done: i, total: missing.length }));
        await sleep(150);
        if (i === missing.length - 1) continue; // one stays missing
        const name = t.path.split('/').pop()!;
        const reasons = ['name_and_size', 'name', 'size', 'tags'] as const;
        const reason = reasons[i % reasons.length];
        out.push({
          track_id: t.id,
          old_path: t.path,
          new_path:
            reason === 'size' || reason === 'tags'
              ? `${folder}/${t.genre}/${String(i + 1).padStart(2, '0')} ${name}`
              : `${folder}/${t.genre}/${name}`,
          reason,
          alternatives: i === 1 ? [`${folder}/Old/${name}`] : [],
        });
      }
      return out;
    },
    tagsWritePlan: async (ids) =>
      ids
        .map((id) => track(id))
        .filter((t) => !t.missing && t.id % 2 === 0)
        .map((t) => ({
          track_id: t.id,
          path: t.path,
          changes: [
            { field: 'genre', old: '', new: t.genre },
            ...(t.bpm ? [{ field: 'bpm', old: '', new: String(t.bpm) }] : []),
          ],
        })),
    tagsWrite: async (ids) => {
      await sleep(400);
      const n = ids.filter((id) => !track(id).missing && id % 2 === 0).length;
      backup('write_tags');
      return { files_written: n, unchanged: ids.length - n, failed: [] };
    },
    watchScan: async (folders) => {
      await sleep(200);
      return { folders: folders.length, tracks_added: 0, unavailable: [] };
    },
    coversFetch: async (ids) => {
      cancelled = false;
      const list = db.tracks.filter((t) => !t.missing && (!ids.length || ids.includes(t.id)));
      const report = { checked: 0, had_cover: 0, found: 0, not_found: 0, failed: [], cancelled };
      for (const [i, t] of list.entries()) {
        if (cancelled) break;
        coverListeners.forEach((cb) => cb({ done: i, total: list.length, found: report.found }));
        report.checked++;
        if (demoCover(t) || downloaded.has(t.id)) {
          report.had_cover++;
          continue;
        }
        await sleep(120);
        if (t.id % 3) {
          downloaded.add(t.id);
          report.found++;
        } else report.not_found++;
      }
      return { ...report, cancelled };
    },
    onCoversProgress: async (cb) => {
      coverListeners.add(cb);
      return () => coverListeners.delete(cb);
    },
    qualityCheck: async (ids) => {
      cancelled = false;
      const list = db.tracks.filter((t) => !ids.length || ids.includes(t.id));
      const present = list.filter((t) => !t.missing);
      const out = [];
      for (const [i, t] of present.entries()) {
        if (cancelled) break;
        if (i % 12 === 0) {
          qualityListeners.forEach((cb) => cb({ done: i, total: present.length }));
          await sleep(60);
        }
        const issues: QualityIssue[] = [];
        let cutoff: number | null = t.bitrate === 192 ? 19000 : 20000;
        if (t.id % 37 === 5) {
          cutoff = 16000;
          issues.push({ kind: 'transcoded', cutoff_hz: 16000, claimed: `${t.bitrate} kbit/s` });
        }
        if (t.id % 53 === 11)
          issues.push({
            kind: 'clipping',
            runs: 2210,
            per_minute: 2210 / ((t.duration_sec ?? 300) / 60),
          });
        if (t.id % 97 === 40)
          issues.push({
            kind: 'truncated',
            expected_sec: t.duration_sec ?? 300,
            decoded_sec: 94.2,
          });
        if (t.id === 133) issues.push({ kind: 'decode_errors', packets: 14, stopped: false });
        if (issues.length) out.push({ track_id: t.id, cutoff_hz: cutoff, peak_db: -0.1, issues });
      }
      return {
        checked: present.length,
        missing: list.length - present.length,
        tracks: out,
        cancelled,
      };
    },
    onQualityProgress: async (cb) => {
      qualityListeners.add(cb);
      return () => qualityListeners.delete(cb);
    },
    backupList: async () => ({
      dir: backupDir,
      backups: backups.map((b) => b.info),
      keep_automatic: 10,
    }),
    backupCreate: async () => {
      await sleep(300);
      return backup('manual');
    },
    backupRestore: async (path) => {
      const b = backups.find((x) => x.info.path === path);
      if (!b) throw new Error('backup not found');
      backup('before_restore');
      Object.assign(db, structuredClone(b.data));
      undoStack.length = 0;
      redoStack = [];
    },
    backupDelete: async (path) => {
      const i = backups.findIndex((x) => x.info.path === path);
      if (i >= 0) backups.splice(i, 1);
    },
    duplicatesFind: async () => {
      const norm = (x: string) =>
        x
          .toLowerCase()
          .replace(/[^\p{L}\p{N}]+/gu, ' ')
          .trim();
      const groups = new Map<string, Track[]>();
      for (const t of db.tracks) {
        const k = `${norm(t.artist)}|${norm(t.title)}`;
        if (!t.artist || !t.title) continue;
        groups.set(k, [...(groups.get(k) ?? []), t]);
      }
      const rich = (t: Track) => [
        t.missing ? 0 : 1,
        db.cues.get(t.id)?.length ?? 0,
        t.analyzed_at ? 1 : 0,
        t.rating,
        t.bitrate ?? 0,
      ];
      const cmp = (a: Track, b: Track) => {
        const [x, y] = [rich(a), rich(b)];
        for (let i = 0; i < x.length; i++) if (x[i] !== y[i]) return y[i] - x[i];
        return a.id - b.id;
      };
      return [...groups.values()]
        .filter(
          (g) =>
            g.length > 1 &&
            g.every((t) => Math.abs((t.duration_sec ?? 0) - (g[0].duration_sec ?? 0)) <= 2),
        )
        .map((g) => ({ reason: 'same_tags' as const, tracks: g.sort(cmp).map((t) => t.id) }));
    },
    gigCuesScan: async (root) => {
      await new Promise((r) => setTimeout(r, 400));
      if (!root) throw new Error('no stick');
      // Demo: the stick has an extra hot cue on a free pad and a moved first pad.
      const played = db.tracks.filter((t) => !t.missing).slice(0, 6);
      const tracks = played.flatMap((t) => {
        const own = db.cues.get(t.id) ?? [];
        const used = new Set(own.map((c) => c.slot));
        const free = [0, 1, 2, 3, 4, 5, 6, 7].find((s) => !used.has(s));
        if (free === undefined) return [];
        const dur = t.duration_sec ?? 240;
        const added: Cue[] = [
          {
            id: 0,
            track_id: 0,
            kind: 'hot_cue',
            slot: free,
            start_sec: Math.round(dur * 0.62 * 1000) / 1000,
            length_sec: 0,
            label: 'Gig',
            color: 0xe62828,
          },
        ];
        const first = own.find((c) => c.slot === 0);
        const replaced = first && t.id % 2 === 0 ? [first] : [];
        if (first && replaced.length)
          added.push({ ...first, id: 0, start_sec: first.start_sec + 3.871 });
        const cues = [...own.filter((c) => !replaced.includes(c)), ...added].sort(
          (a, b) => a.start_sec - b.start_sec,
        );
        return [
          {
            track_id: t.id,
            stick_path: `Contents/${t.artist}/${t.path.split('/').pop()}`,
            matched_by: 'file_name' as const,
            added,
            replaced,
            cues,
          },
        ];
      });
      return {
        sources: ['rekordbox'],
        stick_tracks: played.length + 2,
        matched: played.length,
        unmatched: ['Contents/Unknown/b2b_with_friend.mp3', 'Contents/Unknown/intro_edit.wav'],
        tracks,
      } satisfies GigCueReport;
    },
    gigCuesApply: async (tracks) => {
      backup('gig_cues');
      edit('gig_cues');
      for (const t of tracks)
        db.cues.set(
          t.track_id,
          t.cues.map((c) => ({ ...c, track_id: t.track_id, id: c.id || nextCue++ })),
        );
      return tracks.length;
    },
    duplicatesMerge: async (merges) => {
      backup('merge_duplicates');
      edit('merge_duplicates');
      let removed = 0;
      for (const m of merges) {
        const k = track(m.keep);
        for (const id of m.remove) {
          const o = track(id);
          k.album ||= o.album;
          k.genre ||= o.genre;
          k.comment ||= o.comment;
          k.rating = Math.max(k.rating, o.rating);
          if (!db.cues.get(k.id)?.length && db.cues.get(id)?.length)
            db.cues.set(k.id, db.cues.get(id)!);
          for (const [n, v] of db.members) {
            const list = v.map((t) => (t === id ? k.id : t));
            const kind = db.nodes.find((x) => x.id === n)?.kind;
            db.members.set(n, kind === 'crate' ? [...new Set(list)] : list);
          }
          db.tracks = db.tracks.filter((t) => t.id !== id);
          removed++;
        }
      }
      return removed;
    },
    relocateApply: async (moves) => {
      edit('relocate');
      for (const m of moves) {
        const t = track(m.track_id);
        t.path = m.path;
        t.missing = false;
      }
      return moves.length;
    },
    onRelocateProgress: async (cb) => {
      relocateListeners.add(cb);
      return () => relocateListeners.delete(cb);
    },
    onTagsProgress: async (cb) => {
      tagsListeners.add(cb);
      return () => tagsListeners.delete(cb);
    },
    onAnalysisProgress: async (cb) => {
      analysisListeners.add(cb);
      return () => analysisListeners.delete(cb);
    },
    onExportProgress: async (cb) => {
      exportListeners.add(cb);
      return () => exportListeners.delete(cb);
    },
    audioUrl: () => null,
    pickFile: async () => '/home/dj/.mixxx/mixxxdb.sqlite',
    pickFolder: async () => '/media/dj/STICK',
  };
}
