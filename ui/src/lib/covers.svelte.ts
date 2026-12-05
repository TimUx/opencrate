// SPDX-License-Identifier: GPL-3.0-or-later
// Cover images, loaded on demand from the backend and kept for the session.
import { SvelteMap } from 'svelte/reactivity';
import { api } from './api';
import type { TrackId } from './types';

/** Requested sizes (pixels, for high-DPI screens twice the displayed size). */
export const COVER_SMALL = 64;
export const COVER_LARGE = 320;

// undefined = not requested yet, null = no cover.
const cache = new SvelteMap<string, string | null>();
// Bookkeeping only, never rendered.
// eslint-disable-next-line svelte/prefer-svelte-reactivity
const pending = new Set<string>();

/** URL of the cover of track `id`, or null while loading / when the track has none. */
export function cover(id: TrackId, size: number): string | null {
  const key = `${id}:${size}`;
  const url = cache.get(key);
  if (url !== undefined) return url;
  if (!pending.has(key)) {
    pending.add(key);
    api
      .trackCover(id, size)
      .catch(() => null)
      .then((u) => {
        pending.delete(key);
        cache.set(key, u);
      });
  }
  return null;
}

/** Asks again for covers that were missing (after covers were downloaded). */
export function forgetMissingCovers() {
  for (const [key, url] of cache) if (url === null) cache.delete(key);
}
