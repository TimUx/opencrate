<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '../lib/api';
  import { formatKey, type KeyNotation } from '../lib/format';
  import { i18n, setLocale, t } from '../lib/i18n.svelte';
  import { app } from '../lib/state.svelte';
  import type { AppInfo, BackendChoice, DeviceInfo, FolderLists } from '../lib/types';

  let info = $state<AppInfo | null>(null);
  let devices = $state<DeviceInfo[]>([]);

  onMount(async () => {
    info = (await app.guard(() => api.appInfo())) ?? null;
    devices = (await app.guard(() => api.computeDevices())) ?? [];
  });

  const notations: KeyNotation[] = ['camelot', 'open_key', 'classic'];
  const backends: BackendChoice[] = ['auto', 'cpu', 'gpu'];

  function update() {
    app.saveSettings();
  }

  const lists: FolderLists[] = ['tree', 'single', 'none'];
  async function addWatch() {
    const dir = await api.pickFolder();
    if (!dir || app.settings.watchFolders.includes(dir)) return;
    app.settings.watchFolders = [...app.settings.watchFolders, dir];
    update();
    await app.watchScan(true);
  }

  const shortcuts: [string, Parameters<typeof t>[0]][] = [
    ['Space', 'keys.play'],
    ['1 – 8', 'keys.pad'],
    ['Shift + 1 – 8', 'keys.padDelete'],
    ['M', 'keys.memory'],
    ['← / →', 'keys.seek'],
    ['↑ / ↓', 'keys.select'],
    ['Enter', 'keys.load'],
    ['Ctrl + F', 'keys.search'],
    ['Ctrl + I', 'keys.meta'],
    ['Ctrl + Z', 'keys.undo'],
    ['Ctrl + Shift + Z', 'keys.redo'],
    ['Delete', 'keys.remove'],
    ['F2', 'keys.rename'],
  ];
</script>

<div class="view">
  <h1>{t('nav.settings')}</h1>

  <section>
    <label class="field">
      <span>{t('settings.language')}</span>
      <div class="seg">
        <button class:on={i18n.locale === 'de'} onclick={() => setLocale('de')}>Deutsch</button>
        <button class:on={i18n.locale === 'en'} onclick={() => setLocale('en')}>English</button>
      </div>
    </label>
    <label class="field">
      <span>{t('settings.keyNotation')}</span>
      <div class="seg">
        {#each notations as n (n)}
          <button
            class:on={app.settings.keyNotation === n}
            onclick={() => {
              app.settings.keyNotation = n;
              update();
            }}
          >
            {formatKey(21, n)} · {formatKey(0, n)}
          </button>
        {/each}
      </div>
    </label>
    <div class="field">
      <span>{t('settings.bpmRange')}</span>
      <div class="line short">
        <input
          type="number"
          bind:value={app.settings.bpmMin}
          onchange={update}
          min="30"
          max="150"
        />–
        <input
          type="number"
          bind:value={app.settings.bpmMax}
          onchange={update}
          min="60"
          max="300"
        />
      </div>
      <small class="dim">{t('settings.bpmRangeHint')}</small>
    </div>
    <label class="field">
      <span>{t('settings.backend')}</span>
      <div class="seg">
        {#each backends as b (b)}
          <button
            class:on={app.settings.backend === b}
            onclick={() => {
              app.settings.backend = b;
              update();
            }}
          >
            {t(`settings.backend.${b}` as Parameters<typeof t>[0])}
          </button>
        {/each}
      </div>
      <small class="dim">{t('settings.backendHint')}</small>
    </label>
    <label class="field">
      <span>{t('settings.acoustid')}</span>
      <input
        bind:value={app.settings.acoustidKey}
        onchange={update}
        spellcheck="false"
        autocomplete="off"
      />
      <small class="dim">{t('settings.acoustidHint')}</small>
    </label>
  </section>

  <section>
    <h2>{t('settings.watch')}</h2>
    <small class="dim">{t('settings.watchHint')}</small>
    <ul class="plain watch">
      {#each app.settings.watchFolders as dir (dir)}
        <li>
          <span class="dir">{dir}</span>
          <button
            onclick={() => {
              app.settings.watchFolders = app.settings.watchFolders.filter((d) => d !== dir);
              update();
            }}
          >
            {t('settings.watchRemove')}
          </button>
        </li>
      {/each}
    </ul>
    <div class="actions">
      <button onclick={addWatch}>{t('settings.watchAdd')}</button>
      <div class="seg">
        {#each lists as l (l)}
          <button
            class:on={app.settings.watchLists === l}
            onclick={() => {
              app.settings.watchLists = l;
              update();
            }}
          >
            {t(`import.lists.${l}`)}
          </button>
        {/each}
      </div>
      <button disabled={!app.settings.watchFolders.length} onclick={() => app.watchScan(true)}>
        {t('settings.watchNow')}
      </button>
    </div>
  </section>

  <section>
    <h2>{t('settings.devices')}</h2>
    <ul class="plain">
      {#each devices as d (d.name + d.backend)}<li>
          {d.name} <span class="dim">· {d.backend} {d.driver}</span>
        </li>{/each}
    </ul>
    <h2>{t('settings.shortcuts')}</h2>
    <dl class="keys">
      {#each shortcuts as [k, label] (k)}<dt><kbd>{k}</kbd></dt>
        <dd>{t(label)}</dd>{/each}
    </dl>
    {#if info}
      <p class="dim">
        OpenCrate {info.version} · {info.os}
        {info.arch} · {t('settings.library')}: {info.library_path}
      </p>
    {/if}
    <p class="dim">GPL-3.0-or-later · github.com/TimUx/opencrate</p>
  </section>
</div>

<style>
  .watch li {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .watch .dir {
    overflow-wrap: anywhere;
  }
  .keys {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 4px 14px;
    font-size: 13px;
  }
  dd {
    margin: 0;
  }
  kbd {
    background: var(--bg-elev-2);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 1px 6px;
    font-size: 12px;
  }
  .plain {
    padding-left: 18px;
  }
  .short input {
    width: 80px;
  }
</style>
