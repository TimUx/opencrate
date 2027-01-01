<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { onMount } from 'svelte';
  import AnalyzeView from './components/AnalyzeView.svelte';
  import TagsView from './components/TagsView.svelte';
  import ToolsView from './components/ToolsView.svelte';
  import ExportView from './components/ExportView.svelte';
  import ImportView from './components/ImportView.svelte';
  import MetaEditor from './components/MetaEditor.svelte';
  import SettingsView from './components/SettingsView.svelte';
  import Sidebar from './components/Sidebar.svelte';
  import TrackPanel from './components/TrackPanel.svelte';
  import TrackTable from './components/TrackTable.svelte';
  import { api } from './lib/api';
  import { t } from './lib/i18n.svelte';
  import { player } from './lib/player.svelte';
  import { app } from './lib/state.svelte';
  import type { DeviceInfo } from './lib/types';

  let panel = $state<TrackPanel>();
  let device = $state<DeviceInfo | null>(null);

  onMount(async () => {
    document.documentElement.lang = document.documentElement.lang || 'en';
    await app.loadAll();
    const devices = (await app.guard(() => api.computeDevices())) ?? [];
    device = devices[0] ?? null;
    // Watch folders: shortly after start-up, then every 15 minutes.
    setTimeout(() => app.watchScan(), 3000);
    setInterval(() => app.watchScan(), 15 * 60 * 1000);
  });

  function typing(e: KeyboardEvent): boolean {
    const el = e.target as HTMLElement;
    return el.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(el.tagName);
  }

  function beat(): number {
    const bpm = app.current?.beat_markers[0]?.bpm ?? app.current?.track.bpm;
    return bpm ? 60 / bpm : 0.5;
  }

  function onKey(e: KeyboardEvent) {
    const mod = e.ctrlKey || e.metaKey;
    if (mod && e.key.toLowerCase() === 'f') {
      e.preventDefault();
      app.view = 'library';
      requestAnimationFrame(() => document.getElementById('track-search')?.focus());
      return;
    }
    if (mod && !typing(e) && (e.key.toLowerCase() === 'z' || e.key.toLowerCase() === 'y')) {
      e.preventDefault();
      void app.undo(e.key.toLowerCase() === 'y' || e.shiftKey);
      return;
    }
    if (mod && e.key.toLowerCase() === 'i') {
      e.preventDefault();
      app.metaOpen = !app.metaOpen;
      return;
    }
    if (typing(e) || mod || e.altKey) return;
    const digit = /^Digit([1-8])$/.exec(e.code);
    if (digit && app.current) {
      e.preventDefault();
      const i = Number(digit[1]) - 1;
      if (e.shiftKey) void panel?.deletePad(i);
      else void panel?.triggerPad(i);
      return;
    }
    switch (e.code) {
      case 'Space':
        if (!app.current) return;
        e.preventDefault();
        player.toggle();
        break;
      case 'ArrowLeft':
      case 'ArrowRight': {
        if (!app.current) return;
        e.preventDefault();
        const step = e.shiftKey ? beat() * 16 : beat() * 4;
        player.seek(player.position + (e.code === 'ArrowLeft' ? -step : step));
        break;
      }
      case 'KeyM':
        if (app.current) void panel?.addMemoryCue();
        break;
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="shell" class:meta={app.metaOpen} class:nopanel={app.view !== 'library'}>
  <Sidebar />

  <main class="content">
    {#if app.view === 'library'}
      <TrackTable />
    {:else if app.view === 'import'}
      <ImportView />
    {:else if app.view === 'export'}
      <ExportView />
    {:else if app.view === 'analyze'}
      <AnalyzeView />
    {:else if app.view === 'tags'}
      <TagsView />
    {:else if app.view === 'tools'}
      <ToolsView />
    {:else}
      <SettingsView />
    {/if}
  </main>

  {#if app.metaOpen}
    <MetaEditor />
  {/if}

  {#if app.view === 'library'}
    <TrackPanel bind:this={panel} />
  {/if}

  <footer class="statusbar">
    {#if app.stats}
      <span>
        {t('status.stats', {
          tracks: app.stats.tracks,
          analyzed: app.stats.analyzed,
          cues: app.stats.hot_cues,
          lists: app.stats.playlists + app.stats.crates,
        })}
      </span>
      {#if app.stats.missing}<button
          class="warn unstyled"
          onclick={() => {
            app.toolsTab = 'missing';
            app.view = 'tools';
          }}
        >
          ⚠ {t('status.missingCount', { n: app.stats.missing })}
        </button>{/if}
    {/if}
    <span class="undo">
      <button
        disabled={!app.history.undo}
        onclick={() => app.undo()}
        title={app.history.undo
          ? t('undo.undoHint', { action: t(`undo.${app.history.undo}` as 'undo.update_track') })
          : t('undo.undo')}
        aria-label={t('undo.undo')}
      >
        ↶
      </button>
      <button
        disabled={!app.history.redo}
        onclick={() => app.undo(true)}
        title={app.history.redo
          ? t('undo.redoHint', { action: t(`undo.${app.history.redo}` as 'undo.update_track') })
          : t('undo.redo')}
        aria-label={t('undo.redo')}
      >
        ↷
      </button>
    </span>
    <span class="spacer"></span>
    {#if api.demo}<span>{t('status.browser')}</span>{/if}
    {#if device}<span title={device.driver}>{t('status.compute')}: {device.name}</span>{/if}
    <button class="metabtn" class:on={app.metaOpen} onclick={() => (app.metaOpen = !app.metaOpen)}>
      {t('meta.title')}
    </button>
  </footer>
</div>

<div class="toasts" aria-live="polite">
  {#each app.toasts as toast (toast.id)}
    <div class="toast" class:error={toast.kind === 'error'}>{toast.text}</div>
  {/each}
</div>

<style>
  .shell {
    display: grid;
    grid-template-columns: 240px minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr) 340px 26px;
    grid-template-areas:
      'sidebar content'
      'sidebar panel'
      'status status';
    height: 100%;
  }
  .shell.nopanel {
    grid-template-rows: minmax(0, 1fr) 0 26px;
  }
  .shell.meta {
    grid-template-columns: 240px minmax(0, 1fr) 300px;
    grid-template-areas:
      'sidebar content meta'
      'sidebar panel meta'
      'status status status';
  }
  .content {
    grid-area: content;
    display: flex;
    flex-direction: column;
    min-height: 0;
    min-width: 0;
  }
  .statusbar {
    grid-area: status;
    display: flex;
    gap: 18px;
    align-items: center;
    padding: 0 12px;
    font-size: 12px;
    color: var(--text-dim);
    background: var(--bg-elev);
    border-top: 1px solid var(--border);
    white-space: nowrap;
    overflow: hidden;
  }
  .spacer {
    flex: 1;
  }
  .warn {
    color: #ffb347;
    background: none;
    border: none;
    padding: 0;
    font: inherit;
    cursor: pointer;
  }
  .warn:hover {
    text-decoration: underline;
  }
  .undo button {
    background: none;
    border: none;
    color: var(--text);
    cursor: pointer;
    font-size: 15px;
    padding: 0 4px;
  }
  .undo button:disabled {
    color: var(--text-dim);
    opacity: 0.4;
    cursor: default;
  }
  .metabtn {
    background: none;
    border: none;
    color: var(--text-dim);
    cursor: pointer;
    font-size: 12px;
    padding: 2px 6px;
  }
  .metabtn.on {
    color: var(--accent);
  }
  .toasts {
    position: fixed;
    right: 16px;
    bottom: 40px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    z-index: 100;
  }
  .toast {
    background: var(--bg-elev-2);
    border: 1px solid var(--border);
    border-left: 3px solid var(--accent);
    padding: 8px 12px;
    border-radius: var(--radius);
    max-width: 420px;
    box-shadow: 0 6px 20px #0007;
    font-size: 13px;
  }
  .toast.error {
    border-left-color: #ff6b6b;
  }
</style>
