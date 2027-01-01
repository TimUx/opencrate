<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { api } from '../lib/api';
  import { formatBytes } from '../lib/format';
  import { t } from '../lib/i18n.svelte';
  import { app } from '../lib/state.svelte';
  import type {
    CopyLayout,
    CopyProgress,
    ExportFormat,
    ExportProfile,
    ExportOptions,
    ExportPreview,
    ExportReport,
    NodeId,
    TargetOs,
  } from '../lib/types';
  import Warnings from './Warnings.svelte';

  const FORMATS: { id: ExportFormat; label: string }[] = [
    { id: 'traktor', label: 'Traktor' },
    { id: 'rekordbox', label: 'Rekordbox XML' },
    { id: 'm3u', label: 'M3U8' },
    { id: 'mixxx', label: 'Mixxx' },
    { id: 'rekordbox_usb', label: 'Rekordbox USB (CDJ)' },
    { id: 'serato', label: 'Serato DJ' },
    { id: 'engine_dj', label: 'Engine DJ' },
  ];
  const OS: { id: TargetOs; label: string }[] = [
    { id: 'windows', label: 'Windows' },
    { id: 'mac_os', label: 'macOS' },
    { id: 'linux', label: 'Linux' },
  ];

  let format = $state<ExportFormat>('traktor');
  let outDir = $state('');
  let targetOs = $state<TargetOs>('windows');
  let volume = $state('E:');
  let copy = $state(true);
  let layout = $state<CopyLayout>('artist');
  let rootFolder = $state('');
  let analysisLock = $state(true);
  let mp3Offset = $state(0);
  let tagOriginals = $state(false);
  // Mirrors opencrate_core::export::engine::SCHEMAS (newest first).
  const ENGINE_SCHEMAS: { id: string; label: string }[] = [
    { id: '3.0.2', label: 'Engine DJ 4.5 / 5.x' },
    { id: '3.0.1', label: 'Engine DJ 4.3' },
    { id: '3.0.0', label: 'Engine DJ 4.1 – 4.2' },
    { id: '2.21.2', label: 'Engine DJ 4.0.1' },
    { id: '2.21.1', label: 'Engine DJ 4.0.0' },
    { id: '2.21.0', label: 'Engine DJ 3.1 – 3.4' },
    { id: '2.20.3', label: 'Engine DJ 3.0' },
    { id: '2.20.2', label: 'Engine DJ 2.4' },
    { id: '2.20.1', label: 'Engine DJ 2.2 – 2.3' },
    { id: '2.18.0', label: 'Engine DJ 2.0 – 2.1' },
  ];
  let engineSchema = $state('3.0.2');
  let selection = $state<NodeId[]>(app.exportSelection);
  let preview = $state<ExportPreview | null>(null);
  let report = $state<ExportReport | null>(null);
  let progress = $state<CopyProgress | null>(null);
  let running = $state(false);
  let unlisten: (() => void) | null = null;

  // CDJs expect the audio under /Contents (the backend enforces it).
  const musicDir = $derived(format === 'rekordbox_usb' ? 'Contents' : 'Music');

  const options = $derived<ExportOptions>({
    format,
    out_dir: outDir,
    export_dir: 'OpenCrate',
    target_os: targetOs,
    volume: volume.trim() || null,
    copy_files: copy ? layout : null,
    music_dir: musicDir,
    path_maps: [],
    selection,
    root_folder: rootFolder.trim() || null,
    analysis_lock: analysisLock,
    volume_id: null,
    m3u_relative: null,
    mp3_offset_ms: mp3Offset,
    serato_tag_originals: format === 'serato' && !copy && tagOriginals,
    engine_schema: format === 'engine_dj' ? engineSchema : null,
  });

  // Refresh the preview shortly after every change.
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const o = $state.snapshot(options);
    report = null;
    clearTimeout(timer);
    if (!o.out_dir) {
      preview = null;
      return;
    }
    timer = setTimeout(async () => {
      try {
        preview = await api.exportPreview(o);
      } catch (e) {
        preview = null;
        app.toast(String(e), 'error');
      }
    }, 250);
  });

  onMount(async () => {
    unlisten = await api.onExportProgress((p) => (progress = p));
    app.exportSelection = [];
  });
  onDestroy(() => unlisten?.());

  async function browse() {
    const p = await api.pickFolder();
    if (p) {
      outDir = p;
      // macOS: the mount folder name is the volume name.
      if (targetOs === 'mac_os') volume = p.split(/[\\/]/).filter(Boolean).pop() ?? volume;
    }
  }

  function setOs(os: TargetOs) {
    targetOs = os;
    if (os === 'windows' && !/^[a-z]:?$/i.test(volume)) volume = 'E:';
    if (os === 'mac_os') volume = outDir.split(/[\\/]/).filter(Boolean).pop() ?? '';
    if (os === 'linux') volume = '';
  }

  function toggle(id: NodeId) {
    selection = selection.includes(id) ? selection.filter((x) => x !== id) : [...selection, id];
  }

  async function run() {
    running = true;
    progress = null;
    report = (await app.guard(() => api.exportRun($state.snapshot(options)))) ?? null;
    running = false;
    if (report && !report.cancelled) app.toast(t('export.doneToast'));
  }

  // ---- Profiles ------------------------------------------------------------------------------
  let profileName = $state('');
  let activeProfile = $state<string | null>(null);

  function currentProfile(name: string): ExportProfile {
    return {
      name,
      format,
      outDir,
      targetOs,
      volume,
      copy,
      layout,
      rootFolder,
      analysisLock,
      mp3Offset,
      tagOriginals,
      engineSchema,
      selection: [...selection],
    };
  }

  function saveProfile() {
    const name = profileName.trim();
    if (!name) return;
    const others = app.settings.exportProfiles.filter((p) => p.name !== name);
    app.settings.exportProfiles = [...others, currentProfile(name)].sort((a, b) =>
      a.name.localeCompare(b.name),
    );
    app.saveSettings();
    activeProfile = name;
    profileName = '';
    app.toast(t('export.profileSaved', { name }));
  }

  function loadProfile(p: ExportProfile) {
    format = p.format;
    outDir = p.outDir;
    targetOs = p.targetOs;
    volume = p.volume;
    copy = p.copy;
    layout = p.layout;
    rootFolder = p.rootFolder;
    analysisLock = p.analysisLock;
    mp3Offset = p.mp3Offset;
    tagOriginals = p.tagOriginals;
    engineSchema = p.engineSchema;
    // Lists deleted since then are dropped.
    selection = p.selection.filter((id) => app.nodes.some((n) => n.id === id));
    activeProfile = p.name;
  }

  function deleteProfile(p: ExportProfile) {
    if (!confirm(t('export.profileConfirmDelete', { name: p.name }))) return;
    app.settings.exportProfiles = app.settings.exportProfiles.filter((x) => x.name !== p.name);
    app.saveSettings();
    if (activeProfile === p.name) activeProfile = null;
  }

  async function runProfile(p: ExportProfile) {
    loadProfile(p);
    await run();
  }

  const depth = (id: NodeId | null): number => {
    let d = 0;
    for (
      let n = app.nodes.find((x) => x.id === id);
      n?.parent_id != null;
      n = app.nodes.find((x) => x.id === n!.parent_id)
    )
      d++;
    return d;
  };
</script>

<div class="view">
  <h1>{t('export.title')}</h1>
  <p class="lead">{t('export.lead')}</p>

  <div class="profiles">
    <span class="dim">{t('export.profiles')}</span>
    {#each app.settings.exportProfiles as p (p.name)}
      <span class="profile" class:on={activeProfile === p.name}>
        <button class="name" title={t('export.profileLoad')} onclick={() => loadProfile(p)}>
          {p.name}
        </button>
        <button
          class="icon"
          title={t('export.profileRun')}
          disabled={running || !p.outDir}
          onclick={() => runProfile(p)}
        >
          ▶
        </button>
        <button class="icon" title={t('export.profileDelete')} onclick={() => deleteProfile(p)}>
          ✕
        </button>
      </span>
    {:else}
      <span class="dim">{t('export.profilesNone')}</span>
    {/each}
    <span class="save">
      <input
        bind:value={profileName}
        placeholder={t('export.profileName')}
        onkeydown={(e) => e.key === 'Enter' && saveProfile()}
      />
      <button disabled={!profileName.trim()} onclick={saveProfile}>
        {t('export.profileSave')}
      </button>
    </span>
  </div>

  <div class="formats">
    {#each FORMATS as f (f.id)}
      <button class="card" class:on={format === f.id} onclick={() => (format = f.id)}>
        {f.label}
      </button>
    {/each}
  </div>

  <div class="cols">
    <section>
      <h2>{t('export.what')}</h2>
      <label class="check">
        <input type="checkbox" checked={selection.length === 0} onchange={() => (selection = [])} />
        <b>{t('export.wholeLibrary')}</b>
      </label>
      <div class="lists">
        {#each app.nodes as n (n.id)}
          <label class="check" style:padding-left="{depth(n.id) * 16}px">
            <input
              type="checkbox"
              checked={selection.includes(n.id)}
              onchange={() => toggle(n.id)}
            />
            {n.kind === 'folder' ? '▸' : n.kind === 'crate' ? '▣' : '≡'}
            {n.name}
          </label>
        {/each}
      </div>
      <label class="field">
        <span>{t('export.rootFolder')}</span>
        <input bind:value={rootFolder} placeholder={t('export.rootFolderPlaceholder')} />
      </label>
    </section>

    <section>
      <h2>{t('export.where')}</h2>
      <div class="field">
        <span>{t('export.outDir')}</span>
        <div class="line">
          <input bind:value={outDir} placeholder="/media/…/STICK" />
          <button onclick={browse}>{t('common.browse')}</button>
        </div>
      </div>
      {#if format === 'rekordbox_usb'}
        <p class="note">{t('export.cdjHint')}</p>
      {:else if format === 'serato'}
        <p class="note">{t('export.seratoHint')}</p>
      {:else if format === 'engine_dj'}
        <p class="note">{t('export.engineHint')}</p>
        <label class="field">
          <span>{t('export.engineVersion')}</span>
          <select bind:value={engineSchema}>
            {#each ENGINE_SCHEMAS as e (e.id)}
              <option value={e.id}>{e.label} (Schema {e.id})</option>
            {/each}
          </select>
        </label>
      {:else}
        <div class="field">
          <span>{t('export.targetOs')}</span>
          <div class="seg">
            {#each OS as o (o.id)}
              <button class:on={targetOs === o.id} onclick={() => setOs(o.id)}>{o.label}</button>
            {/each}
          </div>
        </div>
        <label class="field">
          <span>
            {targetOs === 'windows'
              ? t('export.driveLetter')
              : targetOs === 'mac_os'
                ? t('export.volumeName')
                : t('export.mountPoint')}
          </span>
          <input
            bind:value={volume}
            placeholder={targetOs === 'windows'
              ? 'E:'
              : targetOs === 'mac_os'
                ? 'STICK'
                : '/media/…'}
          />
        </label>
      {/if}
      <label class="check">
        <input type="checkbox" bind:checked={copy} />{t('export.copyFiles')}
      </label>
      {#if copy}
        <label class="field">
          <span>{t('export.layout')}</span>
          <select bind:value={layout}>
            <option value="artist">{musicDir}/&lt;Artist&gt;/</option>
            <option value="playlist">{musicDir}/&lt;Playlist&gt;/</option>
            <option value="flat">{musicDir}/</option>
          </select>
        </label>
      {/if}
      {#if format === 'serato' && !copy}
        <label class="check">
          <input type="checkbox" bind:checked={tagOriginals} />{t('export.seratoOriginals')}
        </label>
        {#if tagOriginals}<p class="note warn">{t('export.seratoOriginalsWarn')}</p>{/if}
      {/if}
      {#if format === 'traktor' || format === 'serato' || format === 'engine_dj'}
        <label class="check">
          <input type="checkbox" bind:checked={analysisLock} />{format !== 'traktor'
            ? t('export.gridLock')
            : t('export.analysisLock')}
        </label>
      {/if}
      <label class="field">
        <span>{t('export.mp3Offset')}</span>
        <input type="number" bind:value={mp3Offset} step="1" />
      </label>
    </section>
  </div>

  {#if preview}
    {@const s = preview.summary}
    <div class="summary">
      <strong>
        {t('export.summary', { tracks: s.tracks, lists: s.playlists, cues: s.hot_cues })}
      </strong>
      {#if copy}<span>
          {t('export.copySummary', {
            n: s.files_to_copy,
            size: formatBytes(s.bytes_to_copy),
            upToDate: s.files_up_to_date,
          })}
        </span>{/if}
      <span class="dim">{t('export.writes')}: {preview.outputs.join(', ')}</span>
    </div>
    <Warnings warnings={preview.warnings} />
  {:else if !outDir}
    <p class="note">{t('export.chooseOut')}</p>
  {/if}

  <div class="actions">
    <button
      class="primary"
      disabled={!preview || running || preview.summary.tracks === 0}
      onclick={run}
    >
      {t('export.run')}
    </button>
    {#if running}
      <button onclick={() => api.cancelJob()}>{t('common.cancel')}</button>
    {/if}
  </div>
  {#if running && progress}
    <div class="progress">
      <div
        class="bar"
        style:width="{(100 * progress.bytes_done) / Math.max(1, progress.bytes_total)}%"
      ></div>
    </div>
    <p class="dim">{progress.file_index + 1} / {progress.file_count} · {progress.current}</p>
  {/if}
  {#if report}
    <div class="summary ok">
      <strong>{report.cancelled ? t('export.cancelled') : `✓ ${t('export.done')}`}</strong>
      {#if copy}<span>
          {t('export.copied', {
            n: report.files_copied,
            size: formatBytes(report.bytes_copied),
            upToDate: report.files_up_to_date,
          })}
        </span>{/if}
      {#each report.files_written as f (f)}<span class="dim">{f}</span>{/each}
    </div>
    <Warnings warnings={report.warnings} />
  {/if}
</div>

<style>
  .profiles {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-bottom: 12px;
    font-size: 13px;
  }
  .profile {
    display: inline-flex;
    align-items: center;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .profile.on {
    border-color: var(--accent);
  }
  .profile button {
    border: none;
    border-radius: 0;
    background: none;
    padding: 4px 8px;
  }
  .profile .icon {
    color: var(--text-dim);
    padding: 4px 6px;
  }
  .profile .icon:hover:not(:disabled) {
    color: var(--text);
  }
  .save {
    display: inline-flex;
    gap: 6px;
    margin-left: auto;
  }
  .save input {
    width: 240px;
  }
</style>
