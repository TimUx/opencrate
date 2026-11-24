<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '../lib/api';
  import { t, type MessageKey } from '../lib/i18n.svelte';
  import { app } from '../lib/state.svelte';
  import type { ImportFormat, ImportPreview, ImportReport } from '../lib/types';
  import Warnings from './Warnings.svelte';

  const FORMATS: { id: ImportFormat; label: string; hint: MessageKey; ext: string[] }[] = [
    { id: 'mixxx', label: 'Mixxx', hint: 'import.hint.mixxx', ext: ['sqlite'] },
    { id: 'traktor', label: 'Traktor', hint: 'import.hint.traktor', ext: ['nml'] },
    { id: 'rekordbox', label: 'Rekordbox XML', hint: 'import.hint.rekordbox', ext: ['xml'] },
    { id: 'm3u', label: 'M3U / M3U8', hint: 'import.hint.m3u', ext: ['m3u', 'm3u8'] },
  ];

  let format = $state<ImportFormat>('mixxx');
  let path = $state('');
  let intoFolder = $state('');
  let replaceCues = $state(true);
  let preview = $state<ImportPreview | null>(null);
  let report = $state<ImportReport | null>(null);
  let working = $state(false);

  const current = $derived(FORMATS.find((f) => f.id === format)!);

  async function choose(f: ImportFormat) {
    format = f;
    preview = null;
    report = null;
    path = f === 'mixxx' ? ((await api.defaultMixxxPath()) ?? '') : '';
    intoFolder = FORMATS.find((x) => x.id === f)!.label.split(' ')[0];
  }

  async function browse() {
    const p = await api.pickFile([{ name: current.label, extensions: current.ext }]);
    if (p) {
      path = p;
      preview = null;
    }
  }

  async function analyse() {
    working = true;
    report = null;
    preview = (await app.guard(() => api.importPreview(format, path))) ?? null;
    working = false;
  }

  async function apply() {
    working = true;
    report = (await app.guard(() => api.importApply(intoFolder || null, replaceCues))) ?? null;
    preview = null;
    working = false;
    if (report) await app.loadAll();
  }

  onMount(() => choose(format));
</script>

<div class="view">
  <h1>{t('import.title')}</h1>
  <p class="lead">{t('import.lead')}</p>

  <div class="formats">
    {#each FORMATS as f (f.id)}
      <button class="card" class:on={format === f.id} onclick={() => choose(f.id)}>{f.label}</button
      >
    {/each}
  </div>
  <p class="hint">{t(current.hint)}</p>

  <div class="field">
    <span>{t('import.file')}</span>
    <div class="line">
      <input
        bind:value={path}
        placeholder={t('import.filePlaceholder')}
        oninput={() => (preview = null)}
      />
      <button onclick={browse}>{t('common.browse')}</button>
    </div>
  </div>
  <div class="line">
    <label class="field">
      <span>{t('import.intoFolder')}</span>
      <input bind:value={intoFolder} />
    </label>
    <label class="check">
      <input type="checkbox" bind:checked={replaceCues} />{t('import.replaceCues')}
    </label>
  </div>

  <div class="actions">
    <button class="primary" disabled={!path || working} onclick={analyse}
      >{t('import.preview')}</button
    >
    {#if preview}
      <button class="primary" disabled={working} onclick={apply}>{t('import.apply')}</button>
    {/if}
    {#if working}<span class="spinner"></span>{/if}
  </div>

  {#if preview}
    {@const s = preview.summary}
    <div class="summary">
      <strong
        >{t('import.found', {
          tracks: s.tracks,
          lists: s.playlists + s.crates,
          cues: s.hot_cues,
        })}</strong
      >
      <span
        >{t('import.details', {
          cues: s.cues,
          grids: s.beatgrids,
          missing: s.missing_files,
          folders: s.folders,
        })}</span
      >
    </div>
    <Warnings warnings={preview.warnings} />
  {/if}
  {#if report}
    <div class="summary ok">
      <strong>✓ {t('import.done')}</strong>
      <span
        >{t('import.report', {
          added: report.tracks_added,
          updated: report.tracks_updated,
          created: report.nodes_created,
          nodesUpdated: report.nodes_updated,
        })}</span
      >
    </div>
  {/if}
  <p class="note">{t('import.safety')}</p>
</div>
