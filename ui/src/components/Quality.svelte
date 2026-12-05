<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { api } from '../lib/api';
  import { formatDuration } from '../lib/format';
  import { t } from '../lib/i18n.svelte';
  import { app } from '../lib/state.svelte';
  import type { QualityIssue, QualityProgress, QualityReport } from '../lib/types';

  let running = $state(false);
  let progress = $state<QualityProgress | null>(null);
  let report = $state<QualityReport | null>(null);
  let unlisten: (() => void) | null = null;

  onMount(async () => {
    unlisten = await api.onQualityProgress((p) => (progress = p));
  });
  onDestroy(() => unlisten?.());

  const selected = $derived([...new Set(app.selectedIds)]);

  async function run(ids: number[]) {
    running = true;
    progress = null;
    report = null;
    report = (await app.guard(() => api.qualityCheck(ids))) ?? null;
    running = false;
  }

  const khz = (hz: number) => (hz / 1000).toFixed(1);

  function describe(i: QualityIssue): string {
    switch (i.kind) {
      case 'unreadable':
        return t('quality.issue.unreadable', { error: i.error });
      case 'decode_errors':
        return i.stopped
          ? t('quality.issue.decode_stopped')
          : t('quality.issue.decode_errors', { packets: i.packets });
      case 'truncated':
        return t('quality.issue.truncated', {
          decoded: formatDuration(i.decoded_sec),
          expected: formatDuration(i.expected_sec),
        });
      case 'clipping':
        return t('quality.issue.clipping', { n: Math.round(i.per_minute) });
      case 'transcoded':
        return t('quality.issue.transcoded', {
          claimed: i.claimed === 'lossless' ? 'FLAC/WAV' : i.claimed,
          khz: khz(i.cutoff_hz),
        });
    }
  }

  async function toCrate() {
    if (!report?.tracks.length) return;
    const name = t('quality.crateName', { date: new Date().toLocaleDateString() });
    const id = await app.createNode(null, name, 'crate');
    if (id === undefined) return;
    await app.addToNode(
      id,
      report.tracks.map((q) => q.track_id),
    );
  }
</script>

<p class="lead">{t('quality.lead')}</p>
<div class="actions">
  <button class="primary" disabled={running} onclick={() => run([])}>{t('quality.all')}</button>
  {#if selected.length > 1}
    <button disabled={running} onclick={() => run(selected)}
      >{t('quality.selected', { n: selected.length })}</button
    >
  {/if}
  {#if running}<button onclick={() => api.cancelJob()}>{t('common.cancel')}</button>{/if}
</div>
{#if running && progress}
  <div class="progress">
    <div class="bar" style:width="{(100 * progress.done) / Math.max(1, progress.total)}%"></div>
  </div>
  <p class="dim">{t('quality.progress', { done: progress.done, total: progress.total })}</p>
{/if}

{#if report}
  <div class="result-head">
    <strong>{t('quality.summary', { checked: report.checked, n: report.tracks.length })}</strong>
    {#if report.missing}<span class="dim">{t('quality.missing', { n: report.missing })}</span>{/if}
    {#if report.tracks.length}
      <button onclick={toCrate}>{t('quality.crate')}</button>
    {/if}
  </div>
  {#if report.tracks.length === 0}
    <p class="dim">{t('quality.none')}</p>
  {:else}
    <ul class="results">
      {#each report.tracks as q (q.track_id)}
        {@const tr = app.trackIndex.get(q.track_id)}
        <li>
          <strong>{tr ? `${tr.artist || '–'} – ${tr.title}` : `#${q.track_id}`}</strong>
          {#if tr}<span class="dim meta"
              >{tr.bitrate ? `${tr.bitrate} kbit/s` : ''}{q.cutoff_hz
                ? ` · ${t('quality.edge', { khz: khz(q.cutoff_hz) })}`
                : ''}</span
            >{/if}
          <div class="issues">
            {#each q.issues as i, k (k)}
              <span class="issue {i.kind}">{describe(i)}</span>
            {/each}
          </div>
          {#if tr}<div class="path">{tr.path}</div>{/if}
        </li>
      {/each}
    </ul>
    <p class="dim hint">{t('quality.hint')}</p>
  {/if}
{/if}

<style>
  .result-head {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-top: 12px;
  }
  .results {
    list-style: none;
    padding: 0;
    margin: 12px 0 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-width: 1000px;
  }
  .results li {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 8px 12px;
  }
  .meta {
    font-size: 12px;
    margin-left: 8px;
  }
  .issues {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin: 4px 0;
  }
  .issue {
    font-size: 12px;
    padding: 1px 8px;
    border-radius: 4px;
    background: var(--bg-elev-2);
  }
  .issue.transcoded {
    background: #3c78e033;
  }
  .issue.clipping {
    background: #ff8c1a33;
  }
  .issue.unreadable,
  .issue.truncated,
  .issue.decode_errors {
    background: #e03c3c33;
  }
  .path {
    font-size: 12px;
    color: var(--text-dim);
    overflow-wrap: anywhere;
  }
  .hint {
    font-size: 12px;
    max-width: 1000px;
  }
</style>
