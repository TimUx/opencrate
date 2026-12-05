<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '../lib/api';
  import { formatBytes } from '../lib/format';
  import { t, type MessageKey } from '../lib/i18n.svelte';
  import { app } from '../lib/state.svelte';
  import type { BackupInfo, Backups } from '../lib/types';

  let data = $state<Backups | null>(null);
  let busy = $state(false);

  async function load() {
    data = (await app.guard(() => api.backupList())) ?? null;
  }
  onMount(load);

  const date = (b: BackupInfo) => new Date(b.created * 1000).toLocaleString();
  const reason = (r: string) => {
    const key = `backup.reason.${r}` as MessageKey;
    const text = t(key);
    return text === key ? r : text;
  };

  async function create() {
    busy = true;
    const b = await app.guard(() => api.backupCreate());
    busy = false;
    if (b) app.toast(t('backup.created'));
    await load();
  }

  async function restore(b: BackupInfo) {
    if (!confirm(t('backup.confirmRestore', { date: date(b) }))) return;
    busy = true;
    const ok = await app.guard(async () => {
      await api.backupRestore(b.path);
      return true;
    });
    busy = false;
    if (!ok) return;
    await app.loadAll();
    app.toast(t('backup.restored', { date: date(b) }));
    await load();
  }

  async function remove(b: BackupInfo) {
    if (!confirm(t('backup.confirmDelete', { date: date(b) }))) return;
    await app.guard(() => api.backupDelete(b.path));
    await load();
  }
</script>

<p class="lead">{t('backup.lead', { keep: data?.keep_automatic ?? 10 })}</p>
<div class="actions">
  <button class="primary" disabled={busy} onclick={create}>{t('backup.create')}</button>
  {#if busy}<span class="spinner"></span>{/if}
</div>
{#if data}
  <p class="dim folder">{t('backup.folder', { dir: data.dir })}</p>
  {#if data.backups.length === 0}
    <p class="dim">{t('backup.none')}</p>
  {:else}
    <table>
      <tbody>
        {#each data.backups as b (b.path)}
          <tr>
            <td>{date(b)}</td>
            <td><span class="badge" class:own={b.reason === 'manual'}>{reason(b.reason)}</span></td>
            <td class="num">{formatBytes(b.size)}</td>
            <td class="buttons">
              <button disabled={busy} onclick={() => restore(b)}>{t('backup.restore')}</button>
              <button disabled={busy} onclick={() => remove(b)}>{t('backup.delete')}</button>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
{/if}

<style>
  .folder {
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  table {
    align-self: flex-start;
    border-collapse: collapse;
    font-size: 13px;
  }
  td {
    padding: 5px 14px 5px 0;
    border-bottom: 1px solid var(--border);
  }
  .num {
    text-align: right;
    color: var(--text-dim);
  }
  .buttons {
    display: flex;
    gap: 6px;
  }
  .badge {
    font-size: 11px;
    padding: 1px 6px;
    border-radius: 4px;
    background: var(--bg-elev-2);
    color: var(--text-dim);
  }
  .badge.own {
    background: var(--accent-dim);
    color: var(--text);
  }
</style>
