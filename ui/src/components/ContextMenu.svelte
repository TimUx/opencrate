<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts" module>
  export type MenuItem =
    | { label: string; action: () => void; danger?: boolean; disabled?: boolean; separator?: never }
    | { separator: true; label?: never; action?: never };
</script>

<script lang="ts">
  import { onMount } from 'svelte';

  let { x, y, items, onclose }: { x: number; y: number; items: MenuItem[]; onclose: () => void } =
    $props();

  let el = $state<HTMLDivElement>();
  let pos = $state({ left: 0, top: 0 });

  onMount(() => {
    // Keep the menu inside the window.
    const r = el!.getBoundingClientRect();
    pos = {
      left: Math.min(x, window.innerWidth - r.width - 4),
      top: Math.min(y, window.innerHeight - r.height - 4),
    };
    el!.querySelector<HTMLButtonElement>('button:not(:disabled)')?.focus();
  });
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && onclose()} onblur={onclose} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="backdrop"
  onmousedown={onclose}
  oncontextmenu={(e) => {
    e.preventDefault();
    onclose();
  }}
></div>
<div
  class="menu"
  role="menu"
  bind:this={el}
  style:left="{pos.left || x}px"
  style:top="{pos.top || y}px"
>
  {#each items as item, i (i)}
    {#if item.separator}
      <hr />
    {:else}
      <button
        role="menuitem"
        class:danger={item.danger}
        disabled={item.disabled}
        onclick={() => {
          onclose();
          item.action();
        }}
      >
        {item.label}
      </button>
    {/if}
  {/each}
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 50;
  }
  .menu {
    position: fixed;
    z-index: 51;
    min-width: 190px;
    background: var(--bg-elev-2);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    box-shadow: 0 8px 24px #0008;
    padding: 4px;
    display: flex;
    flex-direction: column;
  }
  button {
    background: none;
    border: none;
    text-align: left;
    padding: 6px 10px;
    border-radius: 5px;
    cursor: pointer;
  }
  button:hover:not(:disabled),
  button:focus-visible {
    background: var(--accent-dim);
    outline: none;
  }
  button:disabled {
    color: var(--text-dim);
    cursor: default;
  }
  .danger {
    color: #ff6b6b;
  }
  hr {
    border: none;
    border-top: 1px solid var(--border);
    margin: 4px 0;
  }
</style>
