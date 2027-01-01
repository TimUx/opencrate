<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { COVER_LARGE, cover } from '../lib/covers.svelte';
  import { cssToRgb, formatDuration, formatKey, rgbToCss } from '../lib/format';
  import { t } from '../lib/i18n.svelte';
  import { app } from '../lib/state.svelte';
  import type { Track } from '../lib/types';
  import MultiMetaEditor from './MultiMetaEditor.svelte';

  // Edit a deep, reactive copy (bound inputs mutate it); save on blur/change.
  // eslint-disable-next-line svelte/prefer-writable-derived
  let draft = $state<Track | null>(null);
  $effect(() => {
    draft = app.current ? { ...$state.snapshot(app.current.track) } : null;
  });

  const keys = Array.from({ length: 24 }, (_, i) => i);
  const SWATCHES = [null, 0xe03c3c, 0xff8c1a, 0xf2d21b, 0x32be44, 0x1fb5c9, 0x3c78e0, 0x9a4ce0];

  async function commit(patch: Partial<Track> = {}) {
    if (!draft) return;
    Object.assign(draft, patch);
    await app.saveTrack(draft);
  }

  const int = (v: string) => (v.trim() === '' || isNaN(Number(v)) ? null : Math.round(Number(v)));
</script>

<aside class="meta">
  <header>
    <h2>{t('meta.title')}</h2>
    <button class="close" onclick={() => (app.metaOpen = false)} aria-label={t('meta.close')}>
      ✕
    </button>
  </header>
  {#if new Set(app.selectedIds).size > 1}
    <MultiMetaEditor />
  {:else if draft}
    {@const art = cover(draft.id, COVER_LARGE)}
    <div class="art" class:none={!art}>
      {#if art}<img src={art} alt={t('col.cover')} />{:else}<span>{t('meta.noCover')}</span>{/if}
    </div>
    <label>{t('col.title')}<input bind:value={draft.title} onchange={() => commit()} /></label>
    <label>{t('col.artist')}<input bind:value={draft.artist} onchange={() => commit()} /></label>
    <label>{t('col.album')}<input bind:value={draft.album} onchange={() => commit()} /></label>
    <label>{t('col.genre')}<input bind:value={draft.genre} onchange={() => commit()} /></label>
    <div class="row">
      <label>
        {t('col.year')}<input
          value={draft.year ?? ''}
          onchange={(e) => commit({ year: int(e.currentTarget.value) })}
        />
      </label>
      <label>
        {t('meta.trackNo')}<input
          value={draft.track_no ?? ''}
          onchange={(e) => commit({ track_no: int(e.currentTarget.value) })}
        />
      </label>
    </div>
    <div class="row">
      <label>
        BPM
        <input
          type="number"
          step="0.01"
          value={draft.bpm ?? ''}
          disabled={draft.bpm_locked}
          onchange={(e) =>
            commit({ bpm: e.currentTarget.value === '' ? null : Number(e.currentTarget.value) })}
        />
      </label>
      <label>
        {t('col.key')}
        <select
          value={draft.key ?? ''}
          onchange={(e) =>
            commit({ key: e.currentTarget.value === '' ? null : Number(e.currentTarget.value) })}
        >
          <option value="">–</option>
          {#each keys as k (k)}
            <option value={k}>
              {formatKey(k, app.settings.keyNotation)} · {formatKey(k, 'classic')}
            </option>
          {/each}
        </select>
      </label>
    </div>
    <label class="check">
      <input
        type="checkbox"
        checked={draft.bpm_locked}
        onchange={(e) => commit({ bpm_locked: e.currentTarget.checked })}
      />
      {t('meta.bpmLocked')}
    </label>
    <div class="field">
      {t('col.rating')}
      <span class="stars">
        {#each [1, 2, 3, 4, 5] as s (s)}
          <button
            class:on={draft.rating >= s}
            onclick={() => commit({ rating: draft!.rating === s ? 0 : s })}
          >
            ★
          </button>
        {/each}
      </span>
    </div>
    <label class="field">
      {t('col.energy')}
      <select
        value={draft.energy ?? ''}
        onchange={(e) =>
          commit({
            energy: e.currentTarget.value === '' ? null : Number(e.currentTarget.value),
          })}
      >
        <option value="">–</option>
        {#each [1, 2, 3, 4, 5, 6, 7, 8, 9, 10] as n (n)}<option value={n}>{n}</option>{/each}
      </select>
    </label>
    <div class="field">
      {t('col.color')}
      <span class="swatches">
        {#each SWATCHES as c (c)}
          <button
            class="swatch"
            class:on={draft.color === c}
            style:background={rgbToCss(c, 'var(--bg-elev-2)')}
            onclick={() => commit({ color: c })}
            aria-label={c === null ? t('meta.noColor') : rgbToCss(c)}
          >
            {c === null ? '∅' : ''}
          </button>
        {/each}
        <input
          type="color"
          value={rgbToCss(draft.color, '#ff7a1a')}
          onchange={(e) => commit({ color: cssToRgb(e.currentTarget.value) })}
        />
      </span>
    </div>
    <label>
      {t('meta.comment')}<textarea rows="3" bind:value={draft.comment} onchange={() => commit()}
      ></textarea>
    </label>
    <dl>
      <dt>{t('meta.file')}</dt>
      <dd class="path">{draft.path}</dd>
      <dt>{t('col.duration')}</dt>
      <dd>{formatDuration(draft.duration_sec)}</dd>
      <dt>{t('meta.format')}</dt>
      <dd>
        {[
          draft.bitrate ? `${draft.bitrate} kbit/s` : '',
          draft.samplerate ? `${draft.samplerate} Hz` : '',
        ]
          .filter(Boolean)
          .join(' · ')}
      </dd>
      <dt>{t('meta.analyzed')}</dt>
      <dd>{draft.analyzed_at ? new Date(draft.analyzed_at * 1000).toLocaleString() : '–'}</dd>
    </dl>
    {#if draft.missing}<p class="warn">⚠ {t('status.missing')}</p>{/if}
  {:else}
    <p class="note">{t('panel.noTrack')}</p>
  {/if}
</aside>

<style>
  .meta {
    grid-area: meta;
    background: var(--bg-elev);
    border-left: 1px solid var(--border);
    padding: 12px 14px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 9px;
  }
  header {
    display: flex;
    align-items: center;
  }
  h2 {
    font-size: 15px;
    margin: 0;
    flex: 1;
  }
  .close {
    background: none;
    border: none;
    color: var(--text-dim);
    cursor: pointer;
  }
  .art {
    width: 100%;
    aspect-ratio: 1;
    max-height: 272px;
    border-radius: var(--radius);
    overflow: hidden;
    background: var(--bg-elev-2);
    display: grid;
    place-items: center;
    flex: none;
  }
  .art img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .art.none {
    aspect-ratio: auto;
    height: 64px;
    color: var(--text-dim);
    font-size: 12px;
  }
  .meta :global(label),
  .meta :global(.field) {
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 11px;
    color: var(--text-dim);
  }
  .meta :global(label.check) {
    flex-direction: row;
    align-items: center;
    gap: 6px;
  }
  .row {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }
  .meta :global(input:not([type='checkbox']):not([type='color'])),
  .meta :global(select),
  .meta :global(textarea) {
    width: 100%;
  }
  .meta :global(textarea) {
    resize: vertical;
    font: inherit;
  }
  .meta :global(.stars button) {
    background: none;
    border: none;
    font-size: 18px;
    color: #ffffff22;
    cursor: pointer;
    padding: 0 2px;
  }
  .meta :global(.stars button.on) {
    color: #f2c21b;
  }
  .meta :global(.stars.mixed button.on) {
    color: #f2c21b88;
  }
  .meta :global(.swatches) {
    display: flex;
    gap: 4px;
    align-items: center;
  }
  .meta :global(.swatch) {
    width: 20px;
    height: 20px;
    border-radius: 50%;
    border: 1px solid var(--border);
    cursor: pointer;
    font-size: 10px;
    color: var(--text-dim);
    padding: 0;
  }
  .meta :global(.swatch.on) {
    box-shadow: 0 0 0 2px var(--accent);
  }
  .meta :global(input[type='color']) {
    width: 22px;
    height: 22px;
    border: none;
    padding: 0;
    background: none;
  }
  dl {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 4px 10px;
    font-size: 12px;
    margin: 6px 0 0;
  }
  dt {
    color: var(--text-dim);
  }
  dd {
    margin: 0;
  }
  .path {
    word-break: break-all;
  }
  .meta :global(.note) {
    color: var(--text-dim);
    font-size: 12px;
  }
  .warn {
    color: #ffb347;
  }
</style>
