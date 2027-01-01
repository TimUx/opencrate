<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { SvelteSet } from 'svelte/reactivity';
  import { api } from '../lib/api';
  import { t } from '../lib/i18n.svelte';
  import { app } from '../lib/state.svelte';
  import type { Move, RelocateProgress, Relocation, TrackId } from '../lib/types';

  let checking = $state(false);
  let folder = $state('');
  let running = $state(false);
  let progress = $state<RelocateProgress | null>(null);
  let found = $state<Relocation[] | null>(null);
  /** Chosen path per track (the proposal or one of its alternatives). */
  let chosen = $state<Record<TrackId, string>>({});
  const accepted = new SvelteSet<TrackId>();
  let unlisten: (() => void) | null = null;

  onMount(async () => {
    unlisten = await api.onRelocateProgress((p) => (progress = p));
  });
  onDestroy(() => unlisten?.());

  async function check() {
    checking = true;
    const n = await app.guard(() => api.missingRefresh());
    checking = false;
    if (n === undefined) return;
    await app.loadAll();
    app.toast(t('missing.checked', { n }));
  }

  async function browse() {
    const p = await api.pickFolder();
    if (p) folder = p;
  }

  async function search() {
    running = true;
    found = null;
    progress = null;
    const r = await app.guard(() => api.relocateSearch(folder, []));
    running = false;
    if (!r) return;
    found = r;
    chosen = Object.fromEntries(r.map((x) => [x.track_id, x.new_path]));
    accepted.clear();
    for (const x of r) accepted.add(x.track_id);
  }

  async function apply() {
    if (!found) return;
    const moves: Move[] = found
      .filter((r) => accepted.has(r.track_id))
      .map((r) => ({ track_id: r.track_id, path: chosen[r.track_id] ?? r.new_path }));
    const n = await app.guard(() => api.relocateApply(moves));
    if (n === undefined) return;
    app.toast(t('missing.applied', { n }));
    found = null;
    await app.loadAll();
  }

  const missingTracks = $derived(app.tracks.filter((x) => x.missing));
  const notFound = $derived(found ? missingTracks.length - found.length : null);
</script>

<p class="lead">{t('missing.lead')}</p>
<div class="actions">
  <button disabled={checking} onclick={check}>{t('missing.check')}</button>
  {#if checking}<span class="spinner"></span>{/if}
  <span class="dim">{t('missing.count', { n: missingTracks.length })}</span>
</div>

<div class="field">
  <span>{t('missing.folder')}</span>
  <div class="line">
    <input bind:value={folder} placeholder={t('missing.folderPlaceholder')} />
    <button onclick={browse}>{t('common.browse')}</button>
  </div>
</div>
<div class="actions">
  <button
    class="primary"
    disabled={running || !folder || missingTracks.length === 0}
    onclick={search}
  >
    {t('missing.search')}
  </button>
  {#if running}<button onclick={() => api.cancelJob()}>{t('common.cancel')}</button>{/if}
</div>
{#if running && progress}
  <div class="progress">
    <div class="bar" style:width="{(100 * progress.done) / Math.max(1, progress.total)}%"></div>
  </div>
  <p class="dim">
    {t('missing.progress', { done: progress.done, total: progress.total, files: progress.files })}
  </p>
{/if}

{#if found}
  <div class="summary">
    <strong>{t('missing.found', { found: found.length, total: missingTracks.length })}</strong>
    {#if notFound}<span>{t('missing.notFound', { n: notFound })}</span>{/if}
  </div>
  {#if found.length}
    <div class="actions">
      <button class="primary" disabled={accepted.size === 0} onclick={apply}>
        {t('missing.apply', { n: accepted.size })}
      </button>
    </div>
    <ul class="moves">
      {#each found as r (r.track_id)}
        {@const tr = app.trackIndex.get(r.track_id)}
        <li>
          <label class="check">
            <input
              type="checkbox"
              checked={accepted.has(r.track_id)}
              onchange={(e) =>
                e.currentTarget.checked ? accepted.add(r.track_id) : accepted.delete(r.track_id)}
            />
            <strong>{tr ? `${tr.artist || '–'} – ${tr.title}` : r.old_path}</strong>
            <span class="badge" class:weak={r.reason === 'size' || r.reason === 'tags'}>
              {t(`missing.reason.${r.reason}`)}
            </span>
          </label>
          <div class="path old">{r.old_path}</div>
          {#if r.alternatives.length}
            <select bind:value={chosen[r.track_id]}>
              {#each [r.new_path, ...r.alternatives] as p (p)}<option value={p}>
                  → {p}
                </option>{/each}
            </select>
          {:else}
            <div class="path new">→ {r.new_path}</div>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
{/if}

<style>
  .moves {
    list-style: none;
    padding: 0;
    margin: 12px 0 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-width: 1000px;
  }
  .moves li {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 8px 12px;
  }
  .path {
    font-size: 12px;
    padding-left: 26px;
    overflow-wrap: anywhere;
  }
  .old {
    color: var(--text-dim);
    text-decoration: line-through;
  }
  .new {
    color: var(--accent);
  }
  select {
    margin-left: 26px;
    max-width: calc(100% - 26px);
    font-size: 12px;
  }
  .badge {
    font-size: 11px;
    padding: 1px 6px;
    border-radius: 4px;
    background: var(--accent-dim);
    margin-left: 8px;
  }
  .badge.weak {
    background: var(--bg-elev-2);
    color: var(--text-dim);
  }
</style>
