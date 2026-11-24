// SPDX-License-Identifier: GPL-3.0-or-later
// Display helpers. Key notation logic mirrors crates/opencrate-core/src/key.rs (tested there).

export type KeyNotation = 'classic' | 'camelot' | 'open_key';

const NAMES = ['C', 'C#', 'D', 'Eb', 'E', 'F', 'F#', 'G', 'Ab', 'A', 'Bb', 'B'];

const pitchClass = (k: number) => k % 12;
const isMinor = (k: number) => k >= 12;

/** Camelot wheel number 1–12 (C major = 8B, A minor = 8A). */
export function camelotNumber(k: number): number {
  const major = isMinor(k) ? (pitchClass(k) + 3) % 12 : pitchClass(k);
  return ((((major * 7) % 12) + 7) % 12) + 1;
}

export function formatKey(k: number | null | undefined, notation: KeyNotation): string {
  if (k === null || k === undefined) return '';
  const minor = isMinor(k);
  switch (notation) {
    case 'classic':
      return NAMES[pitchClass(k)] + (minor ? 'm' : '');
    case 'camelot':
      return `${camelotNumber(k)}${minor ? 'A' : 'B'}`;
    case 'open_key':
      return `${((camelotNumber(k) + 4) % 12) + 1}${minor ? 'm' : 'd'}`;
  }
}

/** Key with Camelot number `n` (1–12) and mode. */
function fromCamelot(n: number, minor: boolean): number {
  for (let k = minor ? 12 : 0; k < (minor ? 24 : 12); k++) {
    if (camelotNumber(k) === n) return k;
  }
  return 0;
}

/** Same key, relative key and the two neighbours on the wheel. */
export function harmonicMatches(k: number): number[] {
  const n = camelotNumber(k);
  const minor = isMinor(k);
  const wrap = (x: number) => ((x + 11) % 12) + 1;
  return [
    k,
    fromCamelot(n, !minor),
    fromCamelot(wrap(n - 1), minor),
    fromCamelot(wrap(n + 1), minor),
  ];
}

/** Background colour for a key cell (Camelot wheel hue). */
export function keyColor(k: number | null): string {
  if (k === null) return 'transparent';
  const hue = ((camelotNumber(k) - 1) * 30 + 200) % 360;
  return `hsl(${hue} 55% ${isMinor(k) ? 30 : 38}%)`;
}

export function formatDuration(sec: number | null | undefined): string {
  if (sec === null || sec === undefined || !isFinite(sec)) return '';
  const s = Math.max(0, Math.round(sec));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}

/** `m:ss.mmm` for cue positions. */
export function formatTime(sec: number): string {
  const sign = sec < 0 ? '-' : '';
  const ms = Math.round(Math.abs(sec) * 1000);
  const m = Math.floor(ms / 60000);
  const s = Math.floor((ms % 60000) / 1000);
  return `${sign}${m}:${String(s).padStart(2, '0')}.${String(ms % 1000).padStart(3, '0')}`;
}

export function formatBpm(bpm: number | null | undefined): string {
  return bpm ? String(Math.round(bpm * 100) / 100) : '';
}

export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(v < 10 ? 1 : 0)} ${units[i]}`;
}

export const rgbToCss = (c: number | null | undefined, fallback = 'transparent') =>
  c === null || c === undefined ? fallback : `#${c.toString(16).padStart(6, '0')}`;

export const cssToRgb = (s: string) => parseInt(s.replace('#', ''), 16);

/** Default hot cue colours (pad A–H). */
export const PAD_COLORS = [
  0xe03c3c, 0xff8c1a, 0xf2d21b, 0x32be44, 0x1fb5c9, 0x3c78e0, 0x9a4ce0, 0xe04cb4,
];

export const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;
