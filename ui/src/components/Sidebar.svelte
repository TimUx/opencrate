<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { api } from '../lib/api';
  import { app, type View } from '../lib/state.svelte';
  import { i18n, setLocale, t, type MessageKey } from '../lib/i18n.svelte';
  import type { Node, NodeId, NodeKind } from '../lib/types';
  import ContextMenu, { type MenuItem } from './ContextMenu.svelte';
  import SmartEditor from './SmartEditor.svelte';
  import { NODE_MIME, TRACKS_MIME } from '../lib/dnd';

  const nav: { id: View; label: MessageKey; icon: string }[] = [
    { id: 'import', label: 'nav.import', icon: '⇣' },
    { id: 'export', label: 'nav.export', icon: '⇡' },
    { id: 'analyze', label: 'nav.analyze', icon: '∿' },
    { id: 'tags', label: 'nav.tags', icon: '✎' },
    { id: 'tools', label: 'nav.tools', icon: '⚒' },
    { id: 'settings', label: 'nav.settings', icon: '⚙' },
  ];

  let collapsed = $state<Record<NodeId, boolean>>({});
  let renaming = $state<NodeId | null>(null);
  let renameText = $state('');
  let menu = $state<{ x: number; y: number; items: MenuItem[] } | null>(null);
  let dropTarget = $state<NodeId | 'root' | null>(null);
  /** Open smart playlist editor: `id` null = new list below `parent`. */
  let smartEdit = $state<{ id: NodeId | null; parent: NodeId | null } | null>(null);

  const children = (parent: NodeId | null) =>
    app.nodes.filter((n) => n.parent_id === parent).sort((a, b) => a.position - b.position);

  const icon = (n: Node) =>
    n.kind === 'folder' ? '▸' : n.kind === 'crate' ? '▣' : n.smart ? '✦' : '≡';

  function startRename(n: Node) {
    renaming = n.id;
    renameText = n.name;
  }

  async function commitRename() {
    const id = renaming;
    renaming = null;
    const name = renameText.trim();
    const node = app.nodes.find((n) => n.id === id);
    if (id === null || !node || !name || name === node.name) return;
    await app.guard(() => api.renameNode(id, name));
    await app.refreshNodes();
  }

  async function create(parent: NodeId | null, kind: NodeKind) {
    const base = t(
      kind === 'folder'
        ? 'tree.newFolder'
        : kind === 'crate'
          ? 'tree.newCrate'
          : 'tree.newPlaylist',
    );
    const id = await app.createNode(parent, base, kind);
    if (parent !== null) collapsed[parent] = false;
    const node = app.nodes.find((n) => n.id === id);
    if (node) startRename(node);
  }

  async function remove(n: Node) {
    if (!confirm(t('tree.confirmDelete', { name: n.name }))) return;
    await app.guard(() => api.deleteNode(n.id));
    if (app.selectedNode === n.id) await app.selectNode(null);
    await app.refreshNodes();
  }

  function openMenu(e: MouseEvent, n: Node | null) {
    e.preventDefault();
    const parent = n === null ? null : n.kind === 'folder' ? n.id : n.parent_id;
    const items: MenuItem[] = [
      { label: t('tree.newPlaylist'), action: () => create(parent, 'playlist') },
      { label: t('tree.newCrate'), action: () => create(parent, 'crate') },
      { label: t('tree.newFolder'), action: () => create(parent, 'folder') },
      { label: t('smart.create'), action: () => (smartEdit = { id: null, parent }) },
    ];
    if (n) {
      items.push(
        { separator: true },
        { label: t('tree.rename'), action: () => startRename(n) },
        ...(n.smart
          ? [
              { label: t('smart.edit'), action: () => (smartEdit = { id: n.id, parent: null }) },
              { label: t('smart.detach'), action: () => detach(n) },
            ]
          : []),
        { label: t('tree.exportThis'), action: () => exportNode(n) },
        { label: t('tree.delete'), action: () => remove(n), danger: true },
      );
    }
    menu = { x: e.clientX, y: e.clientY, items };
  }

  async function detach(n: Node) {
    await app.guard(() => api.smartDetach(n.id));
    await app.refreshNodes();
  }

  function exportNode(n: Node) {
    app.exportSelection = [n.id];
    app.view = 'export';
  }

  // Dragging nodes and dropping tracks/nodes.
  function onDragStart(e: DragEvent, n: Node) {
    e.dataTransfer?.setData(NODE_MIME, String(n.id));
    e.dataTransfer!.effectAllowed = 'move';
  }

  function accepts(e: DragEvent, target: Node | null): boolean {
    const types = e.dataTransfer?.types ?? [];
    if (types.includes(NODE_MIME)) return true;
    return (
      types.includes(TRACKS_MIME) && target !== null && target.kind !== 'folder' && !target.smart
    );
  }

  function onDragOver(e: DragEvent, target: Node | null) {
    if (!accepts(e, target)) return;
    e.preventDefault();
    e.stopPropagation();
    dropTarget = target?.id ?? 'root';
  }

  async function onDrop(e: DragEvent, target: Node | null) {
    e.preventDefault();
    e.stopPropagation();
    dropTarget = null;
    const dt = e.dataTransfer;
    if (!dt) return;
    const tracks = dt.getData(TRACKS_MIME);
    if (tracks && target && target.kind !== 'folder') {
      await app.addToNode(target.id, JSON.parse(tracks));
      return;
    }
    const nodeId = Number(dt.getData(NODE_MIME));
    if (!nodeId || nodeId === target?.id) return;
    // Onto a folder: move inside (end). Onto a list: move before it. Onto the root: top level.
    const [parent, index] =
      target === null
        ? [null, children(null).length]
        : target.kind === 'folder'
          ? [target.id, children(target.id).length]
          : [target.parent_id, children(target.parent_id).findIndex((c) => c.id === target.id)];
    await app.guard(() => api.moveNode(nodeId, parent, Math.max(0, index)));
    await app.refreshNodes();
  }

  function onKey(e: KeyboardEvent, n: Node) {
    if (e.key === 'F2') startRename(n);
    if (e.key === 'Delete') remove(n);
  }
</script>

<aside class="sidebar">
  <div class="brand">
    Open<span>Crate</span>{#if api.demo}<em>{t('status.demo')}</em>{/if}
  </div>

  <button
    class="item collection"
    class:active={app.view === 'library' && app.selectedNode === null}
    onclick={() => app.selectNode(null)}
  >
    <span class="icon">♫</span>{t('nav.library')}
    <span class="count">{app.tracks.length}</span>
  </button>

  <div class="section-title">
    {t('nav.playlists')}
    <button class="add" title={t('tree.newPlaylist')} onclick={() => create(null, 'playlist')}>
      ＋
    </button>
  </div>

  <div
    class="tree"
    class:drop={dropTarget === 'root'}
    role="tree"
    tabindex="-1"
    oncontextmenu={(e) => openMenu(e, null)}
    ondragover={(e) => onDragOver(e, null)}
    ondragleave={() => (dropTarget = null)}
    ondrop={(e) => onDrop(e, null)}
  >
    {#snippet branch(parent: NodeId | null, depth: number)}
      {#each children(parent) as n (n.id)}
        <div
          class="node"
          class:active={app.view === 'library' && app.selectedNode === n.id}
          class:drop={dropTarget === n.id}
          style:padding-left="{8 + depth * 14}px"
          role="treeitem"
          aria-selected={app.selectedNode === n.id}
          aria-expanded={n.kind === 'folder' ? !collapsed[n.id] : undefined}
          tabindex="0"
          draggable={renaming !== n.id}
          ondragstart={(e) => onDragStart(e, n)}
          ondragover={(e) => onDragOver(e, n)}
          ondrop={(e) => onDrop(e, n)}
          onclick={() => app.selectNode(n.id)}
          ondblclick={() => startRename(n)}
          oncontextmenu={(e) => {
            e.stopPropagation();
            openMenu(e, n);
          }}
          onkeydown={(e) => {
            if (e.key === 'Enter') app.selectNode(n.id);
            onKey(e, n);
          }}
        >
          {#if n.kind === 'folder'}
            <button
              class="twisty"
              class:open={!collapsed[n.id]}
              aria-label="toggle"
              onclick={(e) => {
                e.stopPropagation();
                collapsed[n.id] = !collapsed[n.id];
              }}
            >
              ▸
            </button>
          {:else}
            <span class="kind" class:smart={n.smart} title={n.smart ? t('smart.title') : undefined}>
              {icon(n)}
            </span>
          {/if}
          {#if renaming === n.id}
            <!-- svelte-ignore a11y_autofocus -->
            <input
              class="rename"
              bind:value={renameText}
              autofocus
              onclick={(e) => e.stopPropagation()}
              onblur={commitRename}
              onkeydown={(e) => {
                e.stopPropagation();
                if (e.key === 'Enter') commitRename();
                if (e.key === 'Escape') renaming = null;
              }}
            />
          {:else}
            <span class="name">{n.name}</span>
          {/if}
        </div>
        {#if n.kind === 'folder' && !collapsed[n.id]}
          {@render branch(n.id, depth + 1)}
        {/if}
      {/each}
    {/snippet}
    {@render branch(null, 0)}
    {#if app.nodes.length === 0}
      <p class="hint">{t('tree.empty')}</p>
    {/if}
  </div>

  <nav>
    {#each nav as item (item.id)}
      <button class="item" class:active={app.view === item.id} onclick={() => (app.view = item.id)}>
        <span class="icon">{item.icon}</span>{t(item.label)}
      </button>
    {/each}
  </nav>

  <div class="lang">
    <button class:active={i18n.locale === 'de'} onclick={() => setLocale('de')}>DE</button>
    <button class:active={i18n.locale === 'en'} onclick={() => setLocale('en')}>EN</button>
  </div>
</aside>

{#if smartEdit}
  <SmartEditor {...smartEdit} onclose={() => (smartEdit = null)} />
{/if}

{#if menu}
  <ContextMenu {...menu} onclose={() => (menu = null)} />
{/if}

<style>
  .sidebar {
    grid-area: sidebar;
    background: var(--bg-elev);
    border-right: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    padding: 12px 8px;
    gap: 2px;
    min-height: 0;
  }
  .brand {
    font-weight: 700;
    font-size: 18px;
    padding: 4px 10px 12px;
    letter-spacing: 0.02em;
  }
  .brand span {
    color: var(--accent);
  }
  .brand em {
    font-style: normal;
    font-size: 10px;
    font-weight: 600;
    margin-left: 8px;
    padding: 2px 6px;
    border-radius: 4px;
    background: var(--accent-dim);
    color: var(--accent);
    vertical-align: middle;
  }
  .item {
    display: flex;
    align-items: center;
    background: none;
    border: none;
    text-align: left;
    padding: 7px 10px;
    border-radius: var(--radius);
    cursor: pointer;
    color: var(--text-dim);
  }
  .item:hover,
  .node:hover {
    background: var(--bg-elev-2);
    color: var(--text);
  }
  .item.active,
  .node.active {
    background: var(--accent-dim);
    color: var(--text);
  }
  .icon {
    display: inline-block;
    width: 1.5em;
    color: var(--accent);
  }
  .count {
    margin-left: auto;
    font-size: 11px;
    color: var(--text-dim);
  }
  .section-title {
    display: flex;
    align-items: center;
    margin: 14px 10px 4px;
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--text-dim);
  }
  .add {
    margin-left: auto;
    background: none;
    border: none;
    color: var(--text-dim);
    cursor: pointer;
    font-size: 14px;
  }
  .add:hover {
    color: var(--accent);
  }
  .tree {
    flex: 1;
    overflow-y: auto;
    min-height: 60px;
    border-radius: var(--radius);
    outline: none;
  }
  .tree.drop {
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  .node {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 8px;
    border-radius: 6px;
    cursor: pointer;
    color: var(--text-dim);
    white-space: nowrap;
    user-select: none;
  }
  .node.drop {
    box-shadow: inset 0 0 0 1px var(--accent);
    background: var(--accent-dim);
  }
  .twisty,
  .kind {
    width: 14px;
    flex: none;
    text-align: center;
    color: var(--text-dim);
    font-size: 11px;
  }
  .twisty {
    background: none;
    border: none;
    padding: 0;
    cursor: pointer;
    transition: transform 0.1s;
  }
  .twisty.open {
    transform: rotate(90deg);
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .kind.smart {
    color: var(--accent);
  }
  .rename {
    flex: 1;
    min-width: 0;
    background: var(--bg);
    color: var(--text);
    border: 1px solid var(--accent);
    border-radius: 4px;
    padding: 2px 4px;
    font: inherit;
  }
  .hint {
    padding: 4px 10px;
    color: var(--text-dim);
    font-size: 12px;
  }
  nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
    border-top: 1px solid var(--border);
    padding-top: 8px;
    margin-top: 6px;
  }
  .lang {
    display: flex;
    gap: 4px;
    padding: 6px 4px 0;
  }
  .lang button {
    background: none;
    border: none;
    padding: 4px 8px;
    border-radius: 4px;
    cursor: pointer;
    color: var(--text-dim);
  }
  .lang button.active {
    color: var(--accent);
  }
</style>
