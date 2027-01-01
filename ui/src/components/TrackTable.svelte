<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { api } from '../lib/api';
  import { COVER_SMALL, cover } from '../lib/covers.svelte';
  import { ROWS_MIME, TRACKS_MIME } from '../lib/dnd';
  import {
    formatBpm,
    formatDuration,
    formatKey,
    harmonicMatches,
    keyColor,
    rgbToCss,
  } from '../lib/format';
  import { t, type MessageKey } from '../lib/i18n.svelte';
  import { ALL_COLUMNS, app, type ColumnId } from '../lib/state.svelte';
  import type { Track } from '../lib/types';
  import ContextMenu, { type MenuItem } from './ContextMenu.svelte';

  const ROW_H = 30;
  const OVERSCAN = 10;

  /** Narrowest width a column can be dragged to. */
  const MIN_W = 18;

  const COLS: Record<ColumnId, { label: MessageKey; width: string; align?: 'right' | 'center' }> = {
    index: { label: 'col.index', width: '46px', align: 'right' },
    cover: { label: 'col.cover', width: '26px', align: 'center' },
    color: { label: 'col.color', width: '20px' },
    title: { label: 'col.title', width: 'minmax(160px, 3fr)' },
    artist: { label: 'col.artist', width: 'minmax(120px, 2fr)' },
    album: { label: 'col.album', width: 'minmax(100px, 1.5fr)' },
    genre: { label: 'col.genre', width: 'minmax(80px, 1fr)' },
    bpm: { label: 'col.bpm', width: '72px', align: 'right' },
    key: { label: 'col.key', width: '58px', align: 'center' },
    duration: { label: 'col.duration', width: '62px', align: 'right' },
    rating: { label: 'col.rating', width: '84px' },
    energy: { label: 'col.energy', width: '58px', align: 'center' },
    year: { label: 'col.year', width: '52px', align: 'right' },
    date_added: { label: 'col.dateAdded', width: '92px' },
    status: { label: 'col.status', width: '40px', align: 'center' },
  };

  let viewport = $state<HTMLDivElement>();
  let scrollTop = $state(0);
  let height = $state(400);
  let anchor = $state<number | null>(null);
  let menu = $state<{ x: number; y: number; items: MenuItem[] } | null>(null);
  let dropRow = $state<number | null>(null);

  const columns = $derived(app.settings.columns);
  const widths = $derived(app.settings.columnWidths ?? {});
  const template = $derived(
    columns.map((c) => (widths[c] ? `${widths[c]}px` : COLS[c].width)).join(' '),
  );
  let thead = $state<HTMLDivElement>();
  let headWidth = $state(0);
  let resizing = $state<ColumnId | null>(null);

  /** Drag on a header's right edge sets that column to a fixed width. */
  function startResize(e: PointerEvent, c: ColumnId) {
    e.preventDefault();
    e.stopPropagation();
    const handle = e.currentTarget as HTMLElement;
    const startX = e.clientX;
    const startW = handle.parentElement!.getBoundingClientRect().width;
    handle.setPointerCapture(e.pointerId);
    resizing = c;
    const move = (ev: PointerEvent) => {
      const w = Math.max(MIN_W, Math.round(startW + ev.clientX - startX));
      app.settings.columnWidths = { ...widths, [c]: w };
    };
    const up = () => {
      handle.removeEventListener('pointermove', move);
      handle.removeEventListener('pointerup', up);
      handle.removeEventListener('pointercancel', up);
      resizing = null;
      app.saveSettings();
    };
    handle.addEventListener('pointermove', move);
    handle.addEventListener('pointerup', up);
    handle.addEventListener('pointercancel', up);
  }

  function resetWidth(c: ColumnId | null) {
    const next = { ...widths };
    if (c) delete next[c];
    app.settings.columnWidths = c ? next : {};
    app.saveSettings();
  }
  const rows = $derived(app.rows);
  const first = $derived(Math.max(0, Math.floor(scrollTop / ROW_H) - OVERSCAN));
  const last = $derived(Math.min(rows.length, Math.ceil((scrollTop + height) / ROW_H) + OVERSCAN));
  const visible = $derived(rows.slice(first, last).map((r, i) => ({ ...r, index: first + i })));
  const selected = $derived(new Set(app.selection));
  const inPlaylist = $derived(
    !app.plan && app.currentNode?.kind === 'playlist' && !app.currentNode.smart,
  );
  /** Tracks of the current list can be removed by hand (not in smart playlists). */
  const editableList = $derived(
    !app.plan && !!app.currentNode && app.currentNode.kind !== 'folder' && !app.currentNode.smart,
  );
  const harmonicKeys = $derived(
    app.current?.track.key != null ? new Set(harmonicMatches(app.current.track.key)) : null,
  );

  function sortBy(c: ColumnId) {
    if (c === 'color' && !app.sort) return;
    const s = app.sort;
    app.sort =
      s?.column === c ? (s.dir === 1 ? { column: c, dir: -1 } : null) : { column: c, dir: 1 };
  }

  function select(e: MouseEvent | KeyboardEvent, index: number) {
    const pos = rows[index].pos;
    if (e.shiftKey && anchor !== null) {
      const [a, b] = [Math.min(anchor, index), Math.max(anchor, index)];
      app.selection = rows.slice(a, b + 1).map((r) => r.pos);
      return;
    }
    if (e.ctrlKey || e.metaKey) {
      app.selection = selected.has(pos)
        ? app.selection.filter((p) => p !== pos)
        : [...app.selection, pos];
      anchor = index;
      return;
    }
    app.selection = [pos];
    anchor = index;
    app.loadTrack(rows[index].t.id);
  }

  function scrollTo(index: number) {
    if (!viewport) return;
    const top = index * ROW_H;
    if (top < viewport.scrollTop) viewport.scrollTop = top;
    else if (top + ROW_H > viewport.scrollTop + height) viewport.scrollTop = top + ROW_H - height;
  }

  function onKey(e: KeyboardEvent) {
    if (!rows.length) return;
    const cur = anchor ?? -1;
    let next: number;
    if (e.key === 'ArrowDown') next = Math.min(rows.length - 1, cur + 1);
    else if (e.key === 'ArrowUp') next = Math.max(0, cur - 1);
    else if (e.key === 'PageDown')
      next = Math.min(rows.length - 1, cur + Math.floor(height / ROW_H));
    else if (e.key === 'PageUp') next = Math.max(0, cur - Math.floor(height / ROW_H));
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = rows.length - 1;
    else if (e.key === 'Enter' && cur >= 0) {
      app.playRequest++;
      return;
    } else if (e.key === 'Delete' && editableList) {
      app.removeFromCurrent(app.selection);
      return;
    } else if ((e.ctrlKey || e.metaKey) && e.key === 'a') {
      app.selection = rows.map((r) => r.pos);
      e.preventDefault();
      return;
    } else return;
    e.preventDefault();
    if (e.shiftKey && anchor !== null) {
      const [a, b] = [Math.min(anchor, next), Math.max(anchor, next)];
      app.selection = rows.slice(a, b + 1).map((r) => r.pos);
    } else {
      select(new MouseEvent('click'), next);
    }
    anchor = next;
    scrollTo(next);
  }

  function onDragStart(e: DragEvent, index: number) {
    const pos = rows[index].pos;
    if (!selected.has(pos)) {
      app.selection = [pos];
      anchor = index;
    }
    const ids = app.selectedIds;
    e.dataTransfer!.setData(TRACKS_MIME, JSON.stringify(ids));
    e.dataTransfer!.setData('text/plain', ids.map((id) => app.trackIndex.get(id)?.path).join('\n'));
    if (inPlaylist && !app.sort) e.dataTransfer!.setData(ROWS_MIME, JSON.stringify(app.selection));
    e.dataTransfer!.effectAllowed = 'copyMove';
  }

  function onRowDragOver(e: DragEvent, index: number) {
    if (!inPlaylist || app.sort || !e.dataTransfer?.types.includes(ROWS_MIME)) return;
    e.preventDefault();
    dropRow = index;
  }

  async function onRowDrop(e: DragEvent, index: number) {
    const raw = e.dataTransfer?.getData(ROWS_MIME);
    dropRow = null;
    if (!raw) return;
    e.preventDefault();
    await app.reorderCurrent(JSON.parse(raw), rows[index]?.pos ?? app.nodeTrackIds.length);
    app.selection = [];
  }

  async function setRating(track: Track, rating: number) {
    await app.saveTrack({ ...track, rating: track.rating === rating ? 0 : rating });
  }

  function rowMenu(e: MouseEvent, index: number) {
    e.preventDefault();
    if (!selected.has(rows[index].pos)) select(e, index);
    const ids = app.selectedIds;
    const lists = app.nodes.filter(
      (n) => n.kind !== 'folder' && !n.smart && n.id !== app.selectedNode,
    );
    const items: MenuItem[] = [
      { label: t('table.play'), action: () => app.playRequest++ },
      { label: t('table.edit'), action: () => (app.metaOpen = true) },
      { label: t('table.analyze', { n: ids.length }), action: () => analyze(ids, false) },
      { label: t('table.reanalyze'), action: () => analyze(ids, true) },
      { label: t('table.autoCues', { n: ids.length }), action: () => app.autoCues(ids, false) },
      { label: t('table.autoCuesReplace'), action: () => app.autoCues(ids, true) },
      { label: t('table.energy', { n: ids.length }), action: () => app.estimateEnergy(ids, true) },
      {
        label: t('table.tags', { n: ids.length }),
        action: () => {
          app.tagsQueue = ids;
          app.view = 'tags';
        },
      },
      { label: t('table.writeTags', { n: ids.length }), action: () => app.writeTags(ids) },
      { separator: true },
      ...lists.slice(0, 15).map((n) => ({
        label: `${t('table.addTo')} ${n.name}`,
        action: () => app.addToNode(n.id, ids),
      })),
    ];
    if (editableList) {
      items.push(
        { separator: true },
        { label: t('table.removeFromList'), action: () => app.removeFromCurrent(app.selection) },
      );
    }
    items.push(
      { separator: true },
      { label: t('table.deleteFromLibrary'), danger: true, action: () => deleteTracks(ids) },
    );
    menu = { x: e.clientX, y: e.clientY, items };
  }

  function headerMenu(e: MouseEvent) {
    e.preventDefault();
    menu = {
      x: e.clientX,
      y: e.clientY,
      items: [
        ...ALL_COLUMNS.map((c) => ({
          label: `${columns.includes(c) ? '✓' : '  '} ${t(COLS[c].label)}`,
          action: () => {
            app.settings.columns = columns.includes(c)
              ? columns.filter((x) => x !== c)
              : ALL_COLUMNS.filter((x) => x === c || columns.includes(x));
            app.saveSettings();
          },
        })),
        { separator: true },
        { label: t('table.resetWidths'), action: () => resetWidth(null) },
      ],
    };
  }

  async function analyze(ids: number[], overwrite: boolean) {
    app.analyzeQueue = { ids, overwrite };
    app.view = 'analyze';
  }

  async function deleteTracks(ids: number[]) {
    if (!confirm(t('table.confirmDelete', { n: ids.length }))) return;
    await app.guard(() => api.deleteTracks(ids));
    app.selection = [];
    await app.loadAll();
  }

  function matchCurrent() {
    const cur = app.current?.track;
    if (!cur) return;
    app.keyFilter = cur.key;
    app.harmonic = cur.key !== null;
    if (cur.bpm) app.bpmFilter = [Math.round(cur.bpm * 0.94), Math.round(cur.bpm * 1.06)];
  }

  function clearFilters() {
    app.keyFilter = null;
    app.harmonic = false;
    app.bpmFilter = [null, null];
    app.search = '';
  }

  const filtered = $derived(
    app.keyFilter !== null ||
      app.bpmFilter[0] !== null ||
      app.bpmFilter[1] !== null ||
      app.search !== '',
  );

  const date = (unix: number) => (unix ? new Date(unix * 1000).toISOString().slice(0, 10) : '');
  const num = (v: string) => (v.trim() === '' || isNaN(Number(v)) ? null : Number(v));

  // The planner follows the loaded track.
  $effect(() => {
    const id = app.current?.track.id;
    if (id !== undefined && app.plan) void app.planFollow(id);
  });

  // Keep the view at the top when the list changes.
  $effect(() => {
    void app.selectedNode;
    if (viewport) viewport.scrollTop = 0;
    anchor = null;
  });

  export function focusSearch() {
    document.getElementById('track-search')?.focus();
  }
</script>

<div class="toolbar">
  <div class="title">
    <h1>
      {#if app.plan}
        {t('plan.title', { title: app.trackIndex.get(app.plan.from)?.title ?? '' })}
      {:else}
        {app.currentNode?.name ?? t('nav.library')}
      {/if}
    </h1>
    <span class="dim">{t('table.count', { n: rows.length, total: app.baseRows.length })}</span>
  </div>
  <input
    id="track-search"
    type="search"
    placeholder={t('library.search')}
    bind:value={app.search}
  />
  <label class="bpm">
    BPM
    <input
      type="number"
      placeholder="min"
      value={app.bpmFilter[0] ?? ''}
      oninput={(e) => (app.bpmFilter = [num(e.currentTarget.value), app.bpmFilter[1]])}
    />–<input
      type="number"
      placeholder="max"
      value={app.bpmFilter[1] ?? ''}
      oninput={(e) => (app.bpmFilter = [app.bpmFilter[0], num(e.currentTarget.value)])}
    />
  </label>
  <select
    value={app.keyFilter ?? ''}
    onchange={(e) =>
      (app.keyFilter = e.currentTarget.value === '' ? null : Number(e.currentTarget.value))}
    aria-label={t('col.key')}
  >
    <option value="">{t('table.anyKey')}</option>
    {#each Array.from({ length: 24 }, (_, i) => i).sort( (a, b) => formatKey(a, 'camelot').localeCompare( formatKey(b, 'camelot'), undefined, { numeric: true } ) ) as k (k)}
      <option value={k}>{formatKey(k, app.settings.keyNotation)}</option>
    {/each}
  </select>
  <label class="check">
    <input type="checkbox" bind:checked={app.harmonic} />{t('table.harmonic')}
  </label>
  <button disabled={!app.current} onclick={matchCurrent} title={t('table.matchHint')}>
    {t('table.match')}
  </button>
  {#if app.plan}
    <span class="seg plan" title={t('plan.directionHint')}>
      {#each [['up', '↗'], ['hold', '↔'], ['down', '↘']] as const as [d, arrow] (d)}
        <button
          class:on={app.plan.direction === d}
          title={t(`plan.${d}`)}
          onclick={() => {
            app.plan!.direction = d;
            void app.refreshPlan();
          }}
        >
          {arrow}
        </button>
      {/each}
    </span>
    <button onclick={() => (app.plan = null)}>{t('plan.close')}</button>
  {:else}
    <button disabled={!app.current} onclick={() => app.startPlan()} title={t('plan.hint')}>
      {t('plan.start')}
    </button>
  {/if}
  {#if filtered}
    <button class="link" onclick={clearFilters}>{t('table.clear')}</button>
  {/if}
</div>

<div class="table" style:--cols={template}>
  <div class="thead-wrap" bind:this={thead}>
    <div
      class="thead"
      class:resizing={resizing !== null}
      bind:offsetWidth={headWidth}
      role="row"
      tabindex="-1"
      oncontextmenu={headerMenu}
    >
      {#each columns as c (c)}
        <div class="th-cell">
          <button
            class="th"
            class:right={COLS[c].align === 'right'}
            class:center={COLS[c].align === 'center'}
            onclick={() => sortBy(c)}
            title={t(COLS[c].label)}
          >
            {c === 'color' || c === 'status' || c === 'cover' ? '' : t(COLS[c].label)}
            {#if app.sort?.column === c}<span class="arrow">
                {app.sort.dir === 1 ? '▲' : '▼'}
              </span>{/if}
          </button>
          <!-- Pointer-only affordance; widths can also be reset from the header menu. -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <span
            class="grip"
            class:active={resizing === c}
            title={t('table.resizeHint')}
            onpointerdown={(e) => startResize(e, c)}
            ondblclick={() => resetWidth(c)}
          ></span>
        </div>
      {/each}
    </div>
  </div>

  <div
    class="viewport"
    bind:this={viewport}
    bind:clientHeight={height}
    onscroll={(e) => {
      scrollTop = e.currentTarget.scrollTop;
      if (thead) thead.scrollLeft = e.currentTarget.scrollLeft;
    }}
    onkeydown={onKey}
    role="grid"
    tabindex="0"
    aria-rowcount={rows.length}
  >
    {#if rows.length === 0}
      <div class="empty">
        {#if app.tracks.length === 0}
          <h2>{t('library.empty.title')}</h2>
          <p>{t('library.empty.text')}</p>
          <button class="primary" onclick={() => (app.view = 'import')}>{t('nav.import')}</button>
        {:else if filtered}
          <p>{t('table.noMatch')}</p>
        {:else}
          <p>{t('table.emptyList')}</p>
        {/if}
      </div>
    {/if}
    <!-- As wide as the header, so fixed column widths can scroll sideways. -->
    <div class="spacer" style:height="{rows.length * ROW_H}px" style:min-width="{headWidth}px">
      {#each visible as r (r.pos)}
        {@const tr = r.t}
        <!-- Keyboard navigation is handled by the grid container (onKey). -->
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div
          class="row"
          class:sel={selected.has(r.pos)}
          class:current={app.current?.track.id === tr.id}
          class:missing={tr.missing}
          class:drop={dropRow === r.index}
          style:top="{r.index * ROW_H}px"
          role="row"
          tabindex="-1"
          aria-selected={selected.has(r.pos)}
          draggable="true"
          onclick={(e) => select(e, r.index)}
          ondblclick={() => app.playRequest++}
          oncontextmenu={(e) => rowMenu(e, r.index)}
          ondragstart={(e) => onDragStart(e, r.index)}
          ondragover={(e) => onRowDragOver(e, r.index)}
          ondragleave={() => (dropRow = null)}
          ondrop={(e) => onRowDrop(e, r.index)}
        >
          {#each columns as c (c)}
            <div
              class="td"
              class:right={COLS[c].align === 'right'}
              class:center={COLS[c].align === 'center'}
            >
              {#if c === 'index'}
                <span class="dim">{r.pos + 1}</span>
              {:else if c === 'cover'}
                {@const url = cover(tr.id, COVER_SMALL)}
                {#if url}<img class="thumb" src={url} alt="" />{/if}
              {:else if c === 'color'}
                <span class="dot" style:background={rgbToCss(tr.color)}></span>
              {:else if c === 'bpm'}
                {formatBpm(tr.bpm)}{#if tr.bpm_locked}<span
                    class="lock"
                    title={t('meta.bpmLocked')}
                  >
                    🔒
                  </span>{/if}
              {:else if c === 'energy'}
                {#if tr.energy !== null}
                  <span class="energy" style:--e={tr.energy}>{tr.energy}</span>
                {/if}
              {:else if c === 'key'}
                {#if tr.key !== null}
                  <span
                    class="key"
                    class:match={harmonicKeys?.has(tr.key)}
                    style:background={keyColor(tr.key)}
                  >
                    {formatKey(tr.key, app.settings.keyNotation)}
                  </span>
                {/if}
              {:else if c === 'duration'}
                {formatDuration(tr.duration_sec)}
              {:else if c === 'rating'}
                <span class="stars">
                  {#each [1, 2, 3, 4, 5] as s (s)}
                    <button
                      class:on={tr.rating >= s}
                      onclick={(e) => {
                        e.stopPropagation();
                        setRating(tr, s);
                      }}
                      tabindex="-1"
                      aria-label={String(s)}
                    >
                      ★
                    </button>
                  {/each}
                </span>
              {:else if c === 'year'}
                {tr.year ?? ''}
              {:else if c === 'date_added'}
                {date(tr.date_added)}
              {:else if c === 'status'}
                {#if tr.missing}
                  <span class="warn" title={t('status.missing')}>⚠</span>
                {:else if !tr.analyzed_at}
                  <span class="dim" title={t('status.notAnalyzed')}>○</span>
                {:else}
                  <span class="ok" title={t('status.analyzed')}>●</span>
                {/if}
              {:else if c === 'title'}
                {tr.title || tr.path.split(/[\\/]/).pop()}
              {:else}
                {tr[c]}
              {/if}
            </div>
          {/each}
        </div>
      {/each}
    </div>
  </div>
</div>

{#if menu}
  <ContextMenu {...menu} onclose={() => (menu = null)} />
{/if}

<style>
  .energy {
    display: inline-block;
    min-width: 24px;
    padding: 0 5px;
    border-radius: 4px;
    font-size: 11px;
    font-weight: 600;
    color: #000;
    /* 1 = blue … 10 = red */
    background: hsl(calc(220 - (var(--e) - 1) * 24) 75% 58%);
  }
  .plan button {
    padding: 4px 9px;
  }
  .toolbar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 14px;
    border-bottom: 1px solid var(--border);
    flex-wrap: wrap;
  }
  .title {
    display: flex;
    align-items: baseline;
    gap: 10px;
    margin-right: auto;
    min-width: 0;
  }
  h1 {
    font-size: 17px;
    font-weight: 600;
    margin: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .dim {
    color: var(--text-dim);
    font-size: 12px;
  }
  input[type='search'] {
    width: 240px;
  }
  .bpm {
    display: flex;
    align-items: center;
    gap: 4px;
    color: var(--text-dim);
    font-size: 12px;
  }
  .bpm input {
    width: 58px;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 4px;
    font-size: 12px;
    color: var(--text-dim);
  }
  .link {
    background: none;
    border: none;
    color: var(--accent);
    cursor: pointer;
  }
  .table {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .thead,
  .row {
    display: grid;
    grid-template-columns: var(--cols);
    column-gap: 10px;
    padding: 0 14px;
  }
  .thead-wrap {
    overflow: hidden;
    border-bottom: 1px solid var(--border);
    /* Same width as the rows, which lose the vertical scrollbar's width. */
    scrollbar-gutter: stable;
  }
  .thead {
    min-width: max-content;
  }
  .thead.resizing {
    cursor: col-resize;
    user-select: none;
  }
  .th-cell {
    position: relative;
    display: flex;
    min-width: 0;
  }
  .th-cell .th {
    flex: 1;
    min-width: 0;
  }
  .grip {
    position: absolute;
    top: 4px;
    bottom: 4px;
    right: -6px;
    width: 3px;
    border-left: 1px solid transparent;
    border-right: 1px solid transparent;
    cursor: col-resize;
    z-index: 1;
  }
  .th-cell:hover .grip,
  .grip.active {
    border-left-color: var(--border);
    border-right-color: var(--border);
  }
  .grip.active {
    border-color: var(--accent);
  }
  .thumb {
    width: 24px;
    height: 24px;
    border-radius: 3px;
    object-fit: cover;
    vertical-align: middle;
  }
  .th {
    background: none;
    border: none;
    text-align: left;
    padding: 8px 0;
    font-size: 12px;
    color: var(--text-dim);
    cursor: pointer;
    white-space: nowrap;
    overflow: hidden;
  }
  .th:hover {
    color: var(--text);
  }
  .arrow {
    font-size: 9px;
    color: var(--accent);
  }
  .viewport {
    flex: 1;
    overflow: auto;
    scrollbar-gutter: stable;
    position: relative;
    outline: none;
  }
  .spacer {
    position: relative;
  }
  .row {
    position: absolute;
    left: 0;
    right: 0;
    height: 30px;
    align-items: center;
    cursor: default;
    border-bottom: 1px solid #ffffff06;
  }
  .row:hover {
    background: var(--bg-elev);
  }
  .row.sel {
    background: var(--accent-dim);
  }
  .row.current .td:nth-child(3) {
    color: var(--accent);
  }
  .row.missing {
    opacity: 0.55;
  }
  .row.drop {
    box-shadow: inset 0 2px 0 var(--accent);
  }
  .td {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: 13px;
  }
  .right {
    text-align: right;
  }
  .center {
    text-align: center;
  }
  .dot {
    display: inline-block;
    width: 8px;
    height: 8px;
    border-radius: 50%;
  }
  .lock {
    font-size: 9px;
    margin-left: 3px;
  }
  .key {
    display: inline-block;
    min-width: 34px;
    padding: 1px 5px;
    border-radius: 4px;
    font-size: 12px;
    font-weight: 600;
    text-align: center;
  }
  .key.match {
    box-shadow: 0 0 0 1px var(--accent);
  }
  .stars button {
    background: none;
    border: none;
    padding: 0 1px;
    color: #ffffff1c;
    cursor: pointer;
    font-size: 12px;
  }
  .stars button.on {
    color: #f2c21b;
  }
  .warn {
    color: #ffb347;
  }
  .ok {
    color: #32be44;
    font-size: 9px;
  }
  .empty {
    position: absolute;
    inset: 0;
    display: grid;
    place-content: center;
    text-align: center;
    color: var(--text-dim);
    gap: 6px;
    z-index: 1;
  }
  .empty h2 {
    color: var(--text);
    margin: 0;
  }
  .empty .primary {
    justify-self: center;
  }
</style>
