<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { api } from '../lib/api';
  import { t } from '../lib/i18n.svelte';
  import { app } from '../lib/state.svelte';
  import type { AnalysisProgress, AnalysisReport, TrackId } from '../lib/types';

  type Scope = 'new' | 'all' | 'list' | 'queue';

  let scope = $state<Scope>(app.analyzeQueue ? 'queue' : 'new');
  let overwrite = $state(app.analyzeQueue?.overwrite ?? false);
  const queue = app.analyzeQueue?.ids ?? [];
  let progress = $state<AnalysisProgress | null>(null);
  let report = $state<AnalysisReport | null>(null);
  let running = $state(false);
  let errors = $state<string[]>([]);
  let unlisten: (() => void) | null = null;

  const ids = $derived.by((): TrackId[] => {
    switch (scope) {
      case 'new':
        return app.tracks.filter((t) => !t.analyzed_at && !t.missing).map((t) => t.id);
      case 'all':
        return app.tracks.filter((t) => !t.missing).map((t) => t.id);
      case 'list':
        return [...new Set(app.baseRows.map((r) => r.t.id))];
      case 'queue':
        return queue;
    }
  });

  onMount(async () => {
    unlisten = await api.onAnalysisProgress((p) => {
      progress = p;
      if (p.error) errors = [...errors, `${p.path}: ${p.error}`];
    });
    app.analyzeQueue = null;
    if (queue.length) void run();
  });
  onDestroy(() => unlisten?.());

  async function run() {
    running = true;
    report = null;
    progress = null;
    errors = [];
    const s = app.settings;
    report =
      (await app.guard(() =>
        api.analyzeTracks({
          tracks: ids,
          overwrite,
          bpm_min: s.bpmMin,
          bpm_max: s.bpmMax,
          backend: s.backend,
        }),
      )) ?? null;
    running = false;
    if (report && app.settings.autoCuesAfterAnalysis && ids.length) await app.autoCues(ids, false);
    await app.loadAll();
    if (app.current) await app.loadTrack(app.current.track.id);
  }
</script>

<div class="view">
  <h1>{t('analyze.title')}</h1>
  <p class="lead">{t('analyze.lead')}</p>

  <div class="field">
    <span>{t('analyze.which')}</span>
    <div class="seg">
      <button class:on={scope === 'new'} onclick={() => (scope = 'new')}
        >{t('analyze.scopeNew')}</button
      >
      <button class:on={scope === 'all'} onclick={() => (scope = 'all')}
        >{t('analyze.scopeAll')}</button
      >
      <button
        class:on={scope === 'list'}
        disabled={app.selectedNode === null}
        onclick={() => (scope = 'list')}
      >
        {app.currentNode?.name ?? t('analyze.scopeList')}
      </button>
      {#if queue.length}
        <button class:on={scope === 'queue'} onclick={() => (scope = 'queue')}
          >{t('analyze.scopeQueue', { n: queue.length })}</button
        >
      {/if}
    </div>
  </div>
  <label class="check"
    ><input type="checkbox" bind:checked={overwrite} />{t('analyze.overwrite')}</label
  >
  <label class="check"
    ><input
      type="checkbox"
      bind:checked={app.settings.autoCuesAfterAnalysis}
      onchange={() => app.saveSettings()}
    />{t('analyze.autoCues')}</label
  >
  <p class="note">
    {t('analyze.settingsNote', {
      min: app.settings.bpmMin,
      max: app.settings.bpmMax,
      backend: app.settings.backend,
    })}
  </p>

  <div class="actions">
    <button class="primary" disabled={running || ids.length === 0} onclick={run}>
      {t('analyze.run', { n: ids.length })}
    </button>
    {#if running}<button onclick={() => api.cancelJob()}>{t('common.cancel')}</button>{/if}
  </div>

  {#if running && progress}
    <div class="progress">
      <div class="bar" style:width="{(100 * progress.done) / Math.max(1, progress.total)}%"></div>
    </div>
    <p class="dim">{progress.done} / {progress.total} · {progress.path}</p>
  {/if}
  {#if report}
    <div class="summary ok">
      <strong>{report.cancelled ? t('analyze.cancelled') : `✓ ${t('analyze.done')}`}</strong>
      <span
        >{t('analyze.report', {
          n: report.analyzed,
          bpm: report.bpm_set,
          key: report.key_set,
          locked: report.skipped_locked,
          failed: report.failed.length,
        })}</span
      >
    </div>
  {/if}
  {#if errors.length}
    <details class="errors">
      <summary>{t('analyze.errors', { n: errors.length })}</summary>
      <ul>
        {#each errors as e, i (i)}<li>{e}</li>{/each}
      </ul>
    </details>
  {/if}
</div>
