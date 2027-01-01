<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '../lib/api';
  import { formatKey, PAD_COLORS } from '../lib/format';
  import { t } from '../lib/i18n.svelte';
  import { app } from '../lib/state.svelte';
  import type { Condition, NodeId, SmartRules, SortBy, TextField, TextOp } from '../lib/types';

  let { id, parent, onclose }: { id: NodeId | null; parent: NodeId | null; onclose: () => void } =
    $props();

  type Kind = Condition['type'];
  const KINDS: Kind[] = [
    'text',
    'bpm',
    'key',
    'rating',
    'year',
    'duration',
    'added',
    'color',
    'list',
    'analyzed',
    'energy',
  ];
  const FIELDS: TextField[] = ['genre', 'artist', 'title', 'album', 'comment', 'path'];
  const OPS: TextOp[] = ['contains', 'not_contains', 'is', 'is_not'];
  const SORTS: SortBy[] = [
    'artist',
    'title',
    'bpm',
    'key',
    'rating',
    'year',
    'date_added',
    'duration',
    'energy',
  ];
  const KEYS = Array.from({ length: 24 }, (_, i) => i).sort((a, b) =>
    formatKey(a, 'camelot').localeCompare(formatKey(b, 'camelot'), undefined, { numeric: true }),
  );

  let name = $state('');
  let rules = $state<SmartRules>({
    match_all: true,
    conditions: [{ type: 'text', field: 'genre', op: 'contains', value: '' }],
    sort: 'artist',
    descending: false,
    limit: null,
  });
  let count = $state<number | null>(null);
  let saving = $state(false);

  onMount(async () => {
    name = id === null ? t('smart.newName') : (app.nodes.find((n) => n.id === id)?.name ?? '');
    if (id === null) return;
    const r = await app.guard(() => api.smartRules(id));
    if (r) rules = r;
  });

  // Live count of matching tracks (debounced).
  $effect(() => {
    const snapshot = $state.snapshot(rules) as SmartRules;
    const timer = setTimeout(async () => {
      count = await api.smartPreview(snapshot).catch(() => null);
    }, 250);
    return () => clearTimeout(timer);
  });

  function fresh(kind: Kind): Condition {
    switch (kind) {
      case 'text':
        return { type: 'text', field: 'genre', op: 'contains', value: '' };
      case 'bpm':
        return { type: 'bpm', min: 120, max: 128 };
      case 'key':
        return { type: 'key', keys: [] };
      case 'rating':
        return { type: 'rating', min: 4 };
      case 'year':
        return { type: 'year', min: null, max: null };
      case 'duration':
        return { type: 'duration', min: null, max: null };
      case 'added':
        return { type: 'added', days: 30 };
      case 'color':
        return { type: 'color', color: PAD_COLORS[0] };
      case 'list':
        return { type: 'list', node: lists[0]?.id ?? 0, not: false };
      case 'analyzed':
        return { type: 'analyzed', value: true };
      case 'energy':
        return { type: 'energy', min: 6, max: 10 };
    }
  }

  const lists = $derived(app.nodes.filter((n) => n.kind !== 'folder' && n.id !== id));
  const num = (v: string) => (v.trim() === '' || isNaN(Number(v)) ? null : Number(v));
  const hex = (c: number) => `#${c.toString(16).padStart(6, '0')}`;

  function toggleKey(c: Condition & { type: 'key' }, k: number) {
    c.keys = c.keys.includes(k) ? c.keys.filter((x) => x !== k) : [...c.keys, k];
  }

  async function save() {
    const n = name.trim();
    if (!n) return;
    saving = true;
    const r = $state.snapshot(rules) as SmartRules;
    const ok = await app.guard(async () => {
      if (id === null) {
        const created = await api.smartCreate(parent, n, r);
        await app.refreshNodes();
        await app.selectNode(created);
      } else {
        await api.smartUpdate(id, r);
        const node = app.nodes.find((x) => x.id === id);
        if (node && node.name !== n) await api.renameNode(id, n);
        await app.refreshNodes();
        if (app.selectedNode === id) await app.loadNodeTracks();
      }
      return true;
    });
    saving = false;
    if (ok) onclose();
  }
</script>

<div
  class="backdrop"
  role="presentation"
  onclick={(e) => e.target === e.currentTarget && onclose()}
  onkeydown={(e) => e.key === 'Escape' && onclose()}
>
  <div class="dialog" role="dialog" aria-modal="true" aria-label={t('smart.title')}>
    <h2>{id === null ? t('smart.newName') : t('smart.title')}</h2>
    <label class="field name">
      <span>{t('smart.name')}</span>
      <input bind:value={name} />
    </label>

    <div class="match">
      <select
        value={rules.match_all ? 'all' : 'any'}
        onchange={(e) => (rules.match_all = e.currentTarget.value === 'all')}
      >
        <option value="all">{t('smart.matchAll')}</option>
        <option value="any">{t('smart.matchAny')}</option>
      </select>
    </div>

    <ul class="conds">
      {#each rules.conditions as c, i (i)}
        <li>
          <select
            value={c.type}
            onchange={(e) => (rules.conditions[i] = fresh(e.currentTarget.value as Kind))}
          >
            {#each KINDS as k (k)}<option value={k}>{t(`smart.kind.${k}`)}</option>{/each}
          </select>

          {#if c.type === 'text'}
            <select bind:value={c.field}>
              {#each FIELDS as f (f)}<option value={f}>{t(`smart.field.${f}`)}</option>{/each}
            </select>
            <select bind:value={c.op}>
              {#each OPS as o (o)}<option value={o}>{t(`smart.op.${o}`)}</option>{/each}
            </select>
            <input class="grow" bind:value={c.value} />
          {:else if c.type === 'bpm' || c.type === 'year' || c.type === 'duration' || c.type === 'energy'}
            <span class="dim">{t('smart.from')}</span>
            <input
              class="n"
              type="number"
              value={c.type === 'duration' && c.min !== null ? c.min / 60 : c.min}
              oninput={(e) => {
                const v = num(e.currentTarget.value);
                c.min = c.type === 'duration' && v !== null ? v * 60 : v;
              }}
            />
            <span class="dim">{t('smart.to')}</span>
            <input
              class="n"
              type="number"
              value={c.type === 'duration' && c.max !== null ? c.max / 60 : c.max}
              oninput={(e) => {
                const v = num(e.currentTarget.value);
                c.max = c.type === 'duration' && v !== null ? v * 60 : v;
              }}
            />
            {#if c.type === 'duration'}<span class="dim">{t('smart.minutes')}</span>{/if}
          {:else if c.type === 'key'}
            <div class="keys">
              {#each KEYS as k (k)}
                <button class:on={c.keys.includes(k)} onclick={() => toggleKey(c, k)}>
                  {formatKey(k, app.settings.keyNotation)}
                </button>
              {/each}
            </div>
          {:else if c.type === 'rating'}
            <span class="dim">{t('smart.atLeast')}</span>
            <select bind:value={c.min}>
              {#each [1, 2, 3, 4, 5] as s (s)}<option value={s}>{'★'.repeat(s)}</option>{/each}
            </select>
          {:else if c.type === 'added'}
            <span class="dim">{t('smart.lastDays')}</span>
            <input class="n" type="number" min="1" bind:value={c.days} />
            <span class="dim">{t('smart.days')}</span>
          {:else if c.type === 'color'}
            <div class="colors">
              <button
                class="swatch none"
                class:on={c.color === null}
                onclick={() => (c.color = null)}
              >
                –
              </button>
              {#each PAD_COLORS as col (col)}
                <button
                  class="swatch"
                  class:on={c.color === col}
                  style:background={hex(col)}
                  aria-label={hex(col)}
                  onclick={() => (c.color = col)}
                ></button>
              {/each}
            </div>
          {:else if c.type === 'list'}
            <select
              value={c.not ? 'not' : 'in'}
              onchange={(e) => (c.not = e.currentTarget.value === 'not')}
            >
              <option value="in">{t('smart.inList')}</option>
              <option value="not">{t('smart.notInList')}</option>
            </select>
            <select bind:value={c.node}>
              {#each lists as l (l.id)}<option value={l.id}>{l.name}</option>{/each}
            </select>
          {:else if c.type === 'analyzed'}
            <select
              value={c.value ? 'yes' : 'no'}
              onchange={(e) => (c.value = e.currentTarget.value === 'yes')}
            >
              <option value="yes">{t('smart.yes')}</option>
              <option value="no">{t('smart.no')}</option>
            </select>
          {/if}
          <button
            class="remove"
            title={t('smart.removeRule')}
            onclick={() => rules.conditions.splice(i, 1)}
          >
            ✕
          </button>
        </li>
      {/each}
    </ul>
    <button class="add" onclick={() => rules.conditions.push(fresh('text'))}>
      {t('smart.addRule')}
    </button>

    <div class="order">
      <span>{t('smart.sort')}</span>
      <select bind:value={rules.sort}>
        {#each SORTS as s (s)}<option value={s}>{t(`smart.sortBy.${s}`)}</option>{/each}
      </select>
      <label class="check">
        <input type="checkbox" bind:checked={rules.descending} />{t('smart.descending')}
      </label>
      <span>{t('smart.limit')}</span>
      <input
        class="n"
        type="number"
        min="1"
        placeholder="–"
        value={rules.limit}
        oninput={(e) => (rules.limit = num(e.currentTarget.value))}
      />
    </div>

    <div class="foot">
      <span class="dim">{count === null ? '…' : t('smart.count', { n: count })}</span>
      <span class="spacer"></span>
      <button onclick={onclose}>{t('common.cancel')}</button>
      <button class="primary" disabled={saving || !name.trim()} onclick={save}>
        {t('smart.save')}
      </button>
    </div>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.5);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 50;
  }
  .dialog {
    background: var(--bg-elev);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 16px 18px;
    width: min(760px, 92vw);
    max-height: 88vh;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .dialog button:not(.swatch) {
    background: var(--bg-elev-2);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 5px 10px;
    color: var(--text);
  }
  .dialog button:not(.swatch):hover:not(:disabled) {
    border-color: var(--accent);
  }
  .dialog button.primary {
    background: var(--accent);
    border-color: var(--accent);
    color: #000;
    font-weight: 600;
  }
  h2 {
    margin: 0;
    font-size: 16px;
  }
  .name {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .name input {
    flex: 1;
  }
  .conds {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .conds li {
    display: flex;
    gap: 6px;
    align-items: center;
    flex-wrap: wrap;
  }
  .grow {
    flex: 1;
    min-width: 120px;
  }
  .n {
    width: 70px;
  }
  .keys,
  .colors {
    display: flex;
    flex-wrap: wrap;
    gap: 3px;
    flex: 1;
  }
  .keys button {
    padding: 2px 6px;
    font-size: 11px;
    min-width: 34px;
  }
  .dialog .keys button.on {
    background: var(--accent);
    color: #000;
  }
  .swatch {
    width: 22px;
    height: 22px;
    padding: 0;
    border-radius: 4px;
    border: 2px solid transparent;
  }
  .swatch.on {
    border-color: var(--text);
  }
  .add {
    align-self: flex-start;
  }
  .remove {
    margin-left: auto;
  }
  .order,
  .foot {
    display: flex;
    gap: 8px;
    align-items: center;
    flex-wrap: wrap;
  }
  .spacer {
    flex: 1;
  }
</style>
