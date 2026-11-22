<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { onMount } from 'svelte';
  import { appInfo, computeDevices, hasBackend, type AppInfo, type DeviceInfo } from './lib/api';
  import { i18n, setLocale, t, type MessageKey } from './lib/i18n.svelte';

  type View = 'library' | 'import' | 'export' | 'analyze' | 'settings';

  let view = $state<View>('library');
  let info = $state<AppInfo | null>(null);
  let devices = $state<DeviceInfo[]>([]);
  let search = $state('');

  const nav: { id: View; label: MessageKey; icon: string }[] = [
    { id: 'library', label: 'nav.library', icon: '♫' },
    { id: 'import', label: 'nav.import', icon: '⇣' },
    { id: 'export', label: 'nav.export', icon: '⇡' },
    { id: 'analyze', label: 'nav.analyze', icon: '∿' },
    { id: 'settings', label: 'nav.settings', icon: '⚙' },
  ];

  const columns: MessageKey[] = [
    'col.title',
    'col.artist',
    'col.bpm',
    'col.key',
    'col.duration',
    'col.rating',
  ];

  const bestDevice = $derived(devices[0]);

  onMount(async () => {
    if (!hasBackend()) return;
    info = await appInfo();
    devices = await computeDevices();
  });
</script>

<div class="shell">
  <aside class="sidebar">
    <div class="brand">Open<span>Crate</span></div>
    <nav>
      {#each nav as item (item.id)}
        <button class:active={view === item.id} onclick={() => (view = item.id)}>
          <span class="icon" aria-hidden="true">{item.icon}</span>
          {t(item.label)}
        </button>
      {/each}
    </nav>
    <div class="section-title">{t('nav.playlists')}</div>
    <div class="tree-placeholder"></div>
    <div class="lang">
      <button class:active={i18n.locale === 'de'} onclick={() => setLocale('de')}>DE</button>
      <button class:active={i18n.locale === 'en'} onclick={() => setLocale('en')}>EN</button>
    </div>
  </aside>

  <main class="content">
    <header class="toolbar">
      <input type="search" placeholder={t('library.search')} bind:value={search} />
    </header>
    <div class="table">
      <div class="thead">
        {#each columns as col (col)}
          <div>{t(col)}</div>
        {/each}
      </div>
      <div class="empty">
        <h2>{t('library.empty.title')}</h2>
        <p>{t('library.empty.text')}</p>
      </div>
    </div>
  </main>

  <section class="track-panel">
    <div class="waveform-placeholder">{t('panel.noTrack')}</div>
    <div class="pads">
      {#each Array.from({ length: 8 }, (_, i) => i) as i (i)}
        <button class="pad" disabled>{String.fromCharCode(65 + i)}</button>
      {/each}
    </div>
  </section>

  <footer class="statusbar">
    {#if hasBackend()}
      <span>OpenCrate {info?.version ?? ''}</span>
      {#if bestDevice}
        <span title={devices.map((d) => `${d.name} (${d.backend})`).join('\n')}>
          {t('status.compute')}: {bestDevice.name}
          {bestDevice.backend !== 'cpu' ? `· ${bestDevice.backend}` : ''}
        </span>
      {/if}
    {:else}
      <span>{t('status.browser')}</span>
    {/if}
  </footer>
</div>

<style>
  .shell {
    display: grid;
    grid-template-columns: 240px 1fr;
    grid-template-rows: 1fr 200px 26px;
    grid-template-areas:
      'sidebar content'
      'sidebar panel'
      'status status';
    height: 100%;
  }
  .sidebar {
    grid-area: sidebar;
    background: var(--bg-elev);
    border-right: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    padding: 12px 8px;
    gap: 4px;
  }
  .brand {
    font-weight: 700;
    font-size: 18px;
    padding: 4px 10px 14px;
    letter-spacing: 0.02em;
  }
  .brand span {
    color: var(--accent);
  }
  nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  nav button,
  .lang button {
    background: none;
    border: none;
    text-align: left;
    padding: 8px 10px;
    border-radius: var(--radius);
    cursor: pointer;
    color: var(--text-dim);
  }
  nav button:hover {
    background: var(--bg-elev-2);
    color: var(--text);
  }
  nav button.active {
    background: var(--accent-dim);
    color: var(--text);
  }
  .icon {
    display: inline-block;
    width: 1.4em;
    color: var(--accent);
  }
  .section-title {
    margin: 16px 10px 4px;
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--text-dim);
  }
  .tree-placeholder {
    flex: 1;
  }
  .lang {
    display: flex;
    gap: 4px;
  }
  .lang button.active {
    color: var(--accent);
  }
  .content {
    grid-area: content;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .toolbar {
    padding: 10px 14px;
    border-bottom: 1px solid var(--border);
  }
  .toolbar input {
    width: 320px;
    max-width: 100%;
    background: var(--bg-elev-2);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    color: var(--text);
    padding: 7px 10px;
  }
  .table {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .thead {
    display: grid;
    grid-template-columns: 3fr 2fr 70px 70px 70px 90px;
    padding: 8px 14px;
    font-size: 12px;
    color: var(--text-dim);
    border-bottom: 1px solid var(--border);
  }
  .empty {
    margin: auto;
    text-align: center;
    color: var(--text-dim);
    max-width: 420px;
  }
  .empty h2 {
    color: var(--text);
    font-weight: 600;
  }
  .track-panel {
    grid-area: panel;
    background: var(--bg-elev);
    border-top: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 14px;
  }
  .waveform-placeholder {
    flex: 1;
    border-radius: var(--radius);
    background: var(--bg-elev-2);
    display: grid;
    place-items: center;
    color: var(--text-dim);
  }
  .pads {
    display: grid;
    grid-template-columns: repeat(8, 1fr);
    gap: 6px;
  }
  .pad {
    height: 34px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--bg-elev-2);
    color: var(--text-dim);
  }
  .statusbar {
    grid-area: status;
    display: flex;
    gap: 20px;
    align-items: center;
    padding: 0 12px;
    font-size: 12px;
    color: var(--text-dim);
    background: var(--bg-elev);
    border-top: 1px solid var(--border);
  }
</style>
