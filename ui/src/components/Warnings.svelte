<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { t, type MessageKey } from '../lib/i18n.svelte';
  import type { Warning } from '../lib/types';

  let { warnings }: { warnings: Warning[] } = $props();
  let open = $state(false);

  const groups = $derived.by(() => {
    const m: Record<string, string[]> = {};
    for (const w of warnings) (m[w.kind] ??= []).push(w.detail);
    return Object.entries(m);
  });
</script>

{#if warnings.length}
  <details class="warnings" bind:open>
    <summary>⚠ {t('warnings.count', { n: warnings.length })}</summary>
    {#each groups as [kind, details] (kind)}
      <h3>{t(`warnings.${kind}` as MessageKey)} ({details.length})</h3>
      <ul>
        {#each details.slice(0, 200) as d, i (i)}<li>{d}</li>{/each}
        {#if details.length > 200}<li>… {details.length - 200}</li>{/if}
      </ul>
    {/each}
  </details>
{/if}

<style>
  .warnings {
    background: #ffb3470f;
    border: 1px solid #ffb34740;
    border-radius: var(--radius);
    padding: 8px 12px;
    font-size: 12px;
  }
  summary {
    cursor: pointer;
    color: #ffb347;
  }
  h3 {
    font-size: 12px;
    margin: 10px 0 4px;
  }
  ul {
    margin: 0;
    padding-left: 18px;
    max-height: 180px;
    overflow-y: auto;
    color: var(--text-dim);
    word-break: break-all;
  }
</style>
