<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { SvelteSet } from 'svelte/reactivity';
  import { api } from '../lib/api';
  import { formatBpm, formatDuration } from '../lib/format';
  import { t } from '../lib/i18n.svelte';
  import { app } from '../lib/state.svelte';
  import type { DuplicateGroup, Merge, TrackId } from '../lib/types';

  let searching = $state(false);
  let groups = $state<DuplicateGroup[] | null>(null);
  /** Track to keep per group (index → track id). */
  let keep = $state<Record<number, TrackId>>({});
  const selected = new SvelteSet<number>();

  async function find() {
    searching = true;
    const r = await app.guard(() => api.duplicatesFind());
    searching = false;
    if (!r) return;
    groups = r;
    keep = Object.fromEntries(r.map((g, i) => [i, g.tracks[0]]));
    selected.clear();
    r.forEach((_, i) => selected.add(i));
  }

  async function merge() {
    if (!groups) return;
    const merges: Merge[] = groups
      .map((g, i) => ({ g, i }))
      .filter(({ i }) => selected.has(i))
      .map(({ g, i }) => ({ keep: keep[i], remove: g.tracks.filter((x) => x !== keep[i]) }));
    const n = await app.guard(() => api.duplicatesMerge(merges));
    if (n === undefined) return;
    app.toast(t('dup.merged', { n }));
    await app.loadAll();
    await find();
  }
</script>

<p class="lead">{t('dup.lead')}</p>
<div class="actions">
  <button disabled={searching} onclick={find}>{t('dup.find')}</button>
  {#if searching}<span class="spinner"></span>{/if}
  {#if groups?.length}
    <button class="primary" disabled={selected.size === 0} onclick={merge}
      >{t('dup.merge', { n: selected.size })}</button
    >
    <span class="dim">{t('dup.found', { n: groups.length })}</span>
  {/if}
</div>

{#if groups && groups.length === 0}
  <p class="dim">{t('dup.none')}</p>
{:else if groups}
  <ul class="groups">
    {#each groups as g, i (g.tracks.join('-'))}
      <li class:off={!selected.has(i)}>
        <label class="check head">
          <input
            type="checkbox"
            checked={selected.has(i)}
            onchange={(e) => (e.currentTarget.checked ? selected.add(i) : selected.delete(i))}
          />
          {#if app.trackIndex.get(g.tracks[0])}
            {@const first = app.trackIndex.get(g.tracks[0])!}
            <strong>{first.artist || '–'} – {first.title}</strong>
          {/if}
          <span class="badge">{t(`dup.reason.${g.reason}`)}</span>
        </label>
        {#each g.tracks as id (id)}
          {@const tr = app.trackIndex.get(id)}
          {#if tr}
            <label class="row" class:kept={keep[i] === id}>
              <input type="radio" name="keep-{i}" value={id} bind:group={keep[i]} />
              <span class="path" class:missing={tr.missing} title={tr.path}>{tr.path}</span>
              <span class="meta">
                {formatDuration(tr.duration_sec)}
                {#if tr.bitrate}· {tr.bitrate} kbps{/if}
                {#if tr.bpm}· {formatBpm(tr.bpm)} BPM{/if}
                {#if tr.rating}· {'★'.repeat(tr.rating)}{/if}
              </span>
              {#if keep[i] === id}<span class="keep">{t('dup.keep')}</span>{/if}
            </label>
          {/if}
        {/each}
      </li>
    {/each}
  </ul>
{/if}

<style>
  .groups {
    list-style: none;
    padding: 0;
    margin: 12px 0 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-width: 1000px;
  }
  .groups li {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 8px 12px;
  }
  .groups li.off {
    opacity: 0.55;
  }
  .head {
    margin-bottom: 4px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 2px 0 2px 26px;
    font-size: 12px;
    cursor: pointer;
  }
  .path {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-dim);
  }
  .kept .path {
    color: var(--text);
  }
  .path.missing {
    text-decoration: line-through;
  }
  .meta {
    color: var(--text-dim);
    white-space: nowrap;
  }
  .keep {
    font-size: 11px;
    color: var(--accent);
  }
  .badge {
    font-size: 11px;
    padding: 1px 6px;
    border-radius: 4px;
    background: var(--bg-elev-2);
    color: var(--text-dim);
    margin-left: 8px;
  }
</style>
