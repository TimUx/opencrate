<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { SvelteSet } from 'svelte/reactivity';
  import { api } from '../lib/api';
  import { formatTime } from '../lib/format';
  import { t } from '../lib/i18n.svelte';
  import { app } from '../lib/state.svelte';
  import type { Cue, GigCueReport, TrackId } from '../lib/types';

  let root = $state<string | null>(null);
  let scanning = $state(false);
  let report = $state<GigCueReport | null>(null);
  const selected = new SvelteSet<TrackId>();

  async function choose() {
    const dir = await api.pickFolder();
    if (!dir) return;
    root = dir;
    await scan();
  }

  async function scan() {
    if (!root) return;
    scanning = true;
    report = null;
    const r = await app.guard(() => api.gigCuesScan(root!));
    scanning = false;
    if (!r) return;
    report = r;
    selected.clear();
    for (const x of r.tracks) selected.add(x.track_id);
  }

  async function apply() {
    if (!report) return;
    const tracks = report.tracks
      .filter((x) => selected.has(x.track_id))
      .map((x) => ({ track_id: x.track_id, cues: x.cues }));
    const n = await app.guard(() => api.gigCuesApply(tracks));
    if (n === undefined) return;
    app.toast(t('gig.applied', { n }));
    if (app.current && selected.has(app.current.track.id))
      await app.loadTrack(app.current.track.id);
    await scan();
  }

  const newCues = $derived(
    (report?.tracks ?? [])
      .filter((x) => selected.has(x.track_id))
      .reduce((n, x) => n + x.added.length, 0),
  );

  function describe(c: Cue) {
    const pad = c.slot !== null ? ` ${String.fromCharCode(65 + c.slot)}` : '';
    const len = c.kind === 'loop' && c.length_sec > 0 ? ` (${c.length_sec.toFixed(2)} s)` : '';
    return `${t(`cue.${c.kind}`)}${pad} · ${formatTime(c.start_sec)}${len}`;
  }
  const hex = (c: number | null) => (c === null ? null : `#${c.toString(16).padStart(6, '0')}`);
</script>

<p class="lead">{t('gig.lead')}</p>
<div class="actions">
  <button class:primary={!report} disabled={scanning} onclick={choose}>{t('gig.choose')}</button>
  {#if root}
    <button disabled={scanning} onclick={scan}>{t('gig.rescan')}</button>
    <span class="dim stick" title={root}>{root}</span>
  {/if}
  {#if scanning}<span class="spinner"></span>{/if}
</div>

{#if report}
  <div class="result-head">
    <strong
      >{t('gig.summary', {
        sources: report.sources.map((s) => t(`gig.source.${s}`)).join(' + '),
        tracks: report.stick_tracks,
        matched: report.matched,
      })}</strong
    >
  </div>
  {#if report.tracks.length === 0}
    <p class="dim">{t('gig.nothing')}</p>
  {:else}
    <div class="actions">
      <button class="primary" disabled={selected.size === 0} onclick={apply}
        >{t('gig.apply', { n: newCues, tracks: selected.size })}</button
      >
      <button onclick={() => report!.tracks.forEach((x) => selected.add(x.track_id))}
        >{t('tags.selectAll')}</button
      >
      <button onclick={() => selected.clear()}>{t('tags.selectNone')}</button>
    </div>
    <ul class="gig">
      {#each report.tracks as x (x.track_id)}
        {@const tr = app.trackIndex.get(x.track_id)}
        <li class:off={!selected.has(x.track_id)}>
          <label class="check head">
            <input
              type="checkbox"
              checked={selected.has(x.track_id)}
              onchange={(e) =>
                e.currentTarget.checked ? selected.add(x.track_id) : selected.delete(x.track_id)}
            />
            <strong>{tr ? `${tr.artist || '–'} – ${tr.title}` : `#${x.track_id}`}</strong>
            <span class="dim file" title={x.stick_path}>{x.stick_path}</span>
            {#if x.matched_by === 'artist_title'}
              <span class="badge" title={t('gig.byTitleHint')}>{t('gig.byTitle')}</span>
            {/if}
          </label>
          <ul class="cues">
            {#each x.added as c, i (i)}
              <li class="add">
                <span class="sign">+</span>
                {#if c.color !== null}<span class="dot" style:background={hex(c.color)}></span>{/if}
                {describe(c)}
                {#if c.label}<span class="label">{c.label}</span>{/if}
              </li>
            {/each}
            {#each x.replaced as c, i (i)}
              <li class="del">
                <span class="sign">−</span>
                {describe(c)}
                {#if c.label}<span class="label">{c.label}</span>{/if}
              </li>
            {/each}
          </ul>
        </li>
      {/each}
    </ul>
  {/if}
  {#if report.unmatched.length}
    <details class="unmatched">
      <summary>{t('gig.unmatched', { n: report.unmatched.length })}</summary>
      <ul>
        {#each report.unmatched as p (p)}<li>{p}</li>{/each}
      </ul>
    </details>
  {/if}
{/if}

<style>
  .stick {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 420px;
  }
  .result-head {
    margin: 12px 0 8px;
  }
  .gig {
    list-style: none;
    padding: 0;
    margin: 12px 0 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-width: 1000px;
  }
  .gig > li {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 8px 12px;
  }
  .gig > li.off {
    opacity: 0.55;
  }
  .head {
    gap: 8px;
  }
  .file {
    font-size: 12px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  .cues {
    list-style: none;
    margin: 4px 0 0;
    padding: 0 0 0 26px;
    font-size: 12px;
  }
  .cues li {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 1px 0;
  }
  .sign {
    width: 10px;
    font-weight: 700;
  }
  .add .sign {
    color: var(--accent);
  }
  .del {
    color: var(--text-dim);
    text-decoration: line-through;
  }
  .dot {
    width: 9px;
    height: 9px;
    border-radius: 2px;
  }
  .label {
    color: var(--text-dim);
    font-style: italic;
  }
  .badge {
    font-size: 11px;
    padding: 1px 6px;
    border-radius: 4px;
    background: var(--bg-elev-2);
    color: var(--text-dim);
  }
  .unmatched {
    margin-top: 12px;
    font-size: 12px;
    color: var(--text-dim);
  }
  .unmatched ul {
    margin: 4px 0 0;
    padding-left: 18px;
  }
</style>
