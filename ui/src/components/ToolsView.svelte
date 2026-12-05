<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { t, type MessageKey } from '../lib/i18n.svelte';
  import { app, type ToolsTab } from '../lib/state.svelte';
  import Backups from './Backups.svelte';
  import Duplicates from './Duplicates.svelte';
  import GigCues from './GigCues.svelte';
  import MissingFiles from './MissingFiles.svelte';
  import Quality from './Quality.svelte';

  const TABS: { id: ToolsTab; label: MessageKey }[] = [
    { id: 'missing', label: 'tools.missing' },
    { id: 'duplicates', label: 'tools.duplicates' },
    { id: 'gigcues', label: 'tools.gigcues' },
    { id: 'quality', label: 'tools.quality' },
    { id: 'backups', label: 'tools.backups' },
  ];
</script>

<div class="view">
  <h1>{t('tools.title')}</h1>
  <div class="seg tabs">
    {#each TABS as tab (tab.id)}
      <button class:on={app.toolsTab === tab.id} onclick={() => (app.toolsTab = tab.id)}
        >{t(tab.label)}</button
      >
    {/each}
  </div>
  {#if app.toolsTab === 'missing'}
    <MissingFiles />
  {:else if app.toolsTab === 'duplicates'}
    <Duplicates />
  {:else if app.toolsTab === 'gigcues'}
    <GigCues />
  {:else if app.toolsTab === 'quality'}
    <Quality />
  {:else if app.toolsTab === 'backups'}
    <Backups />
  {/if}
</div>

<style>
  .tabs {
    margin-bottom: 8px;
  }
</style>
