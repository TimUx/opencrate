<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { SvelteSet } from 'svelte/reactivity';
  import { api } from '../lib/api';
  import CoverFetch from './CoverFetch.svelte';
  import { t } from '../lib/i18n.svelte';
  import { app } from '../lib/state.svelte';
  import type {
    TagCandidate,
    TagField,
    TagsProgress,
    TagUpdate,
    Track,
    TrackId,
    TrackMatches,
  } from '../lib/types';

  type Scope = 'incomplete' | 'all' | 'list' | 'queue';
  const FIELDS: TagField[] = ['title', 'artist', 'album', 'genre', 'year', 'track_no'];
  /** Matches below this score are shown, but nothing is preselected. */
  const SURE = 0.8;

  const queue = app.tagsQueue ?? [];
  let scope = $state<Scope>(queue.length ? 'queue' : 'incomplete');
  let fingerprint = $state(false);
  let running = $state(false);
  let progress = $state<TagsProgress | null>(null);
  let results = $state<TrackMatches[] | null>(null);
  /** Chosen candidate per track. */
  let chosen = $state<Record<TrackId, number>>({});
  /** Accepted fields, as `${trackId}:${field}`. */
  const accepted = new SvelteSet<string>();
  let onlyChanges = $state(true);
  let unlisten: (() => void) | null = null;

  const incomplete = (tr: Track) => !tr.artist || !tr.album || !tr.genre || tr.year === null;
  const ids = $derived.by((): TrackId[] => {
    switch (scope) {
      case 'incomplete':
        return app.tracks.filter((x) => incomplete(x) && !x.missing).map((x) => x.id);
      case 'all':
        return app.tracks.filter((x) => !x.missing).map((x) => x.id);
      case 'list':
        return [...new Set(app.baseRows.map((r) => r.t.id))];
      case 'queue':
        return queue;
    }
  });
  /** Covers: "incomplete tags" says nothing about covers, so it means all tracks there. */
  const coverIds = $derived(
    scope === 'incomplete' ? app.tracks.filter((x) => !x.missing).map((x) => x.id) : ids,
  );
  const hasKey = $derived(app.settings.acoustidKey.trim() !== '');

  onMount(async () => {
    unlisten = await api.onTagsProgress((p) => (progress = p));
    app.tagsQueue = null;
  });
  onDestroy(() => unlisten?.());

  async function run() {
    running = true;
    results = null;
    progress = null;
    accepted.clear();
    const r = await app.guard(() =>
      api.tagsLookup({
        tracks: ids,
        acoustid_key: app.settings.acoustidKey.trim() || null,
        always_fingerprint: fingerprint,
      }),
    );
    running = false;
    if (!r) return;
    chosen = Object.fromEntries(r.map((m) => [m.track_id, 0]));
    results = r;
    for (const m of r) preselect(m.track_id, m.candidates[0]);
  }

  function preselect(id: TrackId, c: TagCandidate | undefined) {
    for (const f of FIELDS) accepted.delete(`${id}:${f}`);
    if (!c || c.score < SURE) return;
    for (const f of c.fill) accepted.add(`${id}:${f}`);
  }

  function choose(id: TrackId, index: number) {
    chosen[id] = index;
    const m = results?.find((x) => x.track_id === id);
    preselect(id, m?.candidates[index]);
  }

  const show = (v: string | number | null) => (v === null || v === '' ? '–' : String(v));
  const current = (tr: Track, f: TagField) => tr[f] as string | number | null;
  const proposed = (c: TagCandidate, f: TagField) => c[f] as string | number | null;

  /** Fields where the candidate has a value that differs from the track's. */
  function changes(tr: Track, c: TagCandidate): TagField[] {
    return FIELDS.filter((f) => {
      const v = proposed(c, f);
      return v !== null && v !== '' && v !== current(tr, f);
    });
  }

  function candidateLabel(c: TagCandidate) {
    const parts = [c.album, c.year].filter((x) => x !== null && x !== '').join(', ');
    return `${Math.round(c.score * 100)} % · ${t(`tags.via.${c.via}`)} · ${c.artist} – ${c.title}${
      parts ? ` (${parts})` : ''
    }${c.compilation ? ` · ${t('tags.compilation')}` : ''}`;
  }

  const rows = $derived(
    (results ?? [])
      .map((m) => {
        const tr = app.trackIndex.get(m.track_id);
        const c = m.candidates[chosen[m.track_id] ?? 0];
        return { m, tr, c, fields: tr && c ? changes(tr, c) : [] };
      })
      .filter((r) => r.tr && (!onlyChanges || r.fields.length > 0)),
  );
  const found = $derived((results ?? []).filter((m) => m.candidates.length).length);

  function setAll(on: boolean) {
    accepted.clear();
    if (!on) return;
    for (const r of rows) for (const f of r.fields) accepted.add(`${r.m.track_id}:${f}`);
  }

  async function apply() {
    if (!results) return;
    const updates: TagUpdate[] = [];
    for (const m of results) {
      const c = m.candidates[chosen[m.track_id] ?? 0];
      if (!c) continue;
      const take = (f: TagField) => accepted.has(`${m.track_id}:${f}`);
      if (!FIELDS.some(take)) continue;
      updates.push({
        track_id: m.track_id,
        recording_id: c.recording_id,
        title: take('title') ? c.title : null,
        artist: take('artist') ? c.artist : null,
        album: take('album') ? c.album : null,
        genre: take('genre') ? c.genre : null,
        year: take('year') ? c.year : null,
        track_no: take('track_no') ? c.track_no : null,
      });
    }
    const n = await app.guard(() => api.tagsApply(updates));
    if (n === undefined) return;
    app.toast(t('tags.applied', { n }));
    results = null;
    accepted.clear();
    await app.loadAll();
    if (app.current) await app.loadTrack(app.current.track.id);
  }
</script>

<div class="view">
  <h1>{t('tags.title')}</h1>
  <p class="lead">{t('tags.lead')}</p>

  {#if !results}
    <div class="field">
      <span>{t('tags.which')}</span>
      <div class="seg">
        <button class:on={scope === 'incomplete'} onclick={() => (scope = 'incomplete')}
          >{t('tags.scopeIncomplete')}</button
        >
        <button class:on={scope === 'all'} onclick={() => (scope = 'all')}
          >{t('tags.scopeAll')}</button
        >
        <button
          class:on={scope === 'list'}
          disabled={app.selectedNode === null}
          onclick={() => (scope = 'list')}
        >
          {app.currentNode?.name ?? t('tags.scopeList')}
        </button>
        {#if queue.length}
          <button class:on={scope === 'queue'} onclick={() => (scope = 'queue')}
            >{t('tags.scopeQueue', { n: queue.length })}</button
          >
        {/if}
      </div>
    </div>
    <label class="check"
      ><input type="checkbox" bind:checked={fingerprint} disabled={!hasKey} />{t(
        'tags.fingerprint',
      )}</label
    >
    {#if !hasKey}<p class="hint">{t('tags.noKey')}</p>{/if}
    <p class="note">{t('tags.privacy')}</p>

    <div class="actions">
      <button class="primary" disabled={running || ids.length === 0} onclick={run}>
        {t('tags.run', { n: ids.length })}
      </button>
      {#if running}<button onclick={() => api.cancelJob()}>{t('common.cancel')}</button>{/if}
      {#if !running && ids.length > 30}
        <span class="dim">{t('tags.time', { min: Math.ceil((ids.length * 2) / 60) })}</span>
      {/if}
    </div>

    {#if running && progress}
      <div class="progress">
        <div class="bar" style:width="{(100 * progress.done) / Math.max(1, progress.total)}%"></div>
      </div>
      <p class="dim">{progress.done} / {progress.total} · {progress.path}</p>
    {/if}

    <CoverFetch ids={coverIds} disabled={running} />
  {:else}
    <div class="summary">
      <strong>{t('tags.found', { found, total: results.length })}</strong>
    </div>
    <div class="actions">
      <button class="primary" disabled={accepted.size === 0} onclick={apply}
        >{t('tags.apply', { n: accepted.size })}</button
      >
      <button onclick={() => setAll(true)}>{t('tags.selectAll')}</button>
      <button onclick={() => setAll(false)}>{t('tags.selectNone')}</button>
      <label class="check"
        ><input type="checkbox" bind:checked={onlyChanges} />{t('tags.onlyChanges')}</label
      >
      <button onclick={() => (results = null)}>{t('common.cancel')}</button>
    </div>

    {#if rows.length === 0}<p class="dim">{t('tags.nothing')}</p>{/if}
    <div class="results">
      {#each rows as r (r.m.track_id)}
        {@const tr = r.tr!}
        <section class="match">
          <header>
            <strong>{tr.artist || '–'} – {tr.title}</strong>
            <span class="dim file">{tr.path.split(/[\\/]/).pop()}</span>
          </header>
          {#if r.m.error}
            <p class="err">{r.m.error}</p>
          {:else if !r.c}
            <p class="dim">{t('tags.noMatch')}</p>
          {:else}
            {#if r.m.candidates.length > 1}
              <select
                value={chosen[r.m.track_id] ?? 0}
                onchange={(e) => choose(r.m.track_id, Number(e.currentTarget.value))}
              >
                {#each r.m.candidates as c, i (c.recording_id)}
                  <option value={i}>{candidateLabel(c)}</option>
                {/each}
              </select>
            {:else}
              <p class="dim">{candidateLabel(r.c)}</p>
            {/if}
            {#if r.c.score < SURE}<p class="hint">{t('tags.lowScore')}</p>{/if}
            <table>
              <tbody>
                {#each r.fields as f (f)}
                  {@const key = `${r.m.track_id}:${f}`}
                  <tr>
                    <td class="cb"
                      ><input
                        type="checkbox"
                        checked={accepted.has(key)}
                        onchange={(e) =>
                          e.currentTarget.checked ? accepted.add(key) : accepted.delete(key)}
                      /></td
                    >
                    <td class="name">{t(`tags.field.${f}`)}</td>
                    <td class="old">{show(current(tr, f))}</td>
                    <td class="arrow">→</td>
                    <td class="new" class:on={accepted.has(key)}>{show(proposed(r.c, f))}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          {/if}
        </section>
      {/each}
    </div>
  {/if}
</div>

<style>
  .results {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin-top: 12px;
    max-width: 900px;
  }
  .match {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 10px 12px;
  }
  .match header {
    display: flex;
    gap: 12px;
    align-items: baseline;
    margin-bottom: 6px;
  }
  .file {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  select {
    max-width: 100%;
    margin-bottom: 6px;
  }
  table {
    border-collapse: collapse;
    /* .view section is a stretching flex column */
    align-self: flex-start;
  }
  td {
    padding: 2px 8px 2px 0;
  }
  .cb {
    width: 24px;
  }
  .name {
    color: var(--text-dim);
    width: 90px;
  }
  .old {
    color: var(--text-dim);
    min-width: 120px;
  }
  .arrow {
    color: var(--text-dim);
  }
  .new.on {
    color: var(--accent);
    font-weight: 600;
  }
  .err {
    color: #e05050;
  }
</style>
