<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { api } from '../lib/api';
  import { forgetMissingCovers } from '../lib/covers.svelte';
  import { t } from '../lib/i18n.svelte';
  import { app } from '../lib/state.svelte';
  import type { CoverProgress, CoverReport, TrackId } from '../lib/types';

  let { ids, disabled = false }: { ids: TrackId[]; disabled?: boolean } = $props();

  let running = $state(false);
  let progress = $state<CoverProgress | null>(null);
  let report = $state<CoverReport | null>(null);
  let unlisten: (() => void) | null = null;

  onMount(async () => {
    unlisten = await api.onCoversProgress((p) => (progress = p));
  });
  onDestroy(() => unlisten?.());

  async function run() {
    running = true;
    progress = null;
    report = null;
    const key = app.settings.acoustidKey.trim() || null;
    report = (await app.guard(() => api.coversFetch(ids, key))) ?? null;
    running = false;
    if (report?.found) forgetMissingCovers();
  }
</script>

<h2>{t('covers.title')}</h2>
<p class="lead">{t('covers.lead')}</p>
<div class="actions">
  <button disabled={disabled || running || ids.length === 0} onclick={run}
    >{t('covers.run', { n: ids.length })}</button
  >
  {#if running}<button onclick={() => api.cancelJob()}>{t('common.cancel')}</button>{/if}
</div>
{#if running && progress}
  <div class="progress">
    <div class="bar" style:width="{(100 * progress.done) / Math.max(1, progress.total)}%"></div>
  </div>
  <p class="dim">
    {t('covers.progress', { done: progress.done, total: progress.total, found: progress.found })}
  </p>
{/if}
{#if report && !running}
  <p>
    {t('covers.done', {
      found: report.found,
      had: report.had_cover,
      missing: report.not_found,
    })}
    {#if report.failed.length}<span class="err"
        >· {t('covers.failed', { n: report.failed.length })}</span
      >{/if}
  </p>
{/if}

<style>
  h2 {
    font-size: 16px;
    margin: 24px 0 0;
  }
  .err {
    color: #ff6b6b;
  }
</style>
