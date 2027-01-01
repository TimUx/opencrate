<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { api } from '../lib/api';
  import { COVER_LARGE, cover } from '../lib/covers.svelte';
  import {
    PAD_COLORS,
    cssToRgb,
    formatBpm,
    formatKey,
    formatTime,
    keyColor,
    rgbToCss,
  } from '../lib/format';
  import { t } from '../lib/i18n.svelte';
  import { player } from '../lib/player.svelte';
  import { app } from '../lib/state.svelte';
  import type { BeatMarker, Cue, CueKind } from '../lib/types';
  import ContextMenu, { type MenuItem } from './ContextMenu.svelte';
  import Waveform from './Waveform.svelte';

  let zoom = $state(12);
  let loopBeats = $state(8);
  let quantize = $state(true);
  let taps = $state<number[]>([]);
  let menu = $state<{ x: number; y: number; items: MenuItem[] } | null>(null);
  let editingLabel = $state<number | null>(null);

  const cur = $derived(app.current);
  const track = $derived(cur?.track ?? null);
  const cues = $derived(cur?.cues ?? []);
  const markers = $derived(cur?.beat_markers ?? []);
  const locked = $derived(track?.bpm_locked ?? false);
  const gridBpm = $derived(markers[0]?.bpm ?? track?.bpm ?? null);
  const pads = $derived(
    Array.from({ length: 8 }, (_, i) => cues.find((c) => c.slot === i) ?? null),
  );
  const sortedCues = $derived([...cues].sort((a, b) => a.start_sec - b.start_sec));
  const tapBpm = $derived.by(() => {
    if (taps.length < 4) return null;
    const d = taps.slice(-9);
    return (60 * (d.length - 1)) / ((d[d.length - 1] - d[0]) / 1000);
  });

  // Load the selected track into the player.
  let loadedId: number | null = null;
  $effect(() => {
    const c = app.current;
    if (!c || c.track.id === loadedId) return;
    loadedId = c.track.id;
    const url = c.file_exists ? api.audioUrl(c.track.path) : null;
    player.load(url, c.track.duration_sec ?? 0);
    const load = c.cues.find((x) => x.kind === 'load');
    if (load) player.seek(load.start_sec);
  });

  // Double-click / Enter in the table starts playback.
  let lastPlay = 0;
  $effect(() => {
    const req = app.playRequest;
    if (req !== lastPlay) {
      lastPlay = req;
      if (app.current) void player.play();
    }
  });

  /** Nearest beat (if quantising and a grid exists). */
  function snap(t: number): number {
    if (!quantize || !markers.length) return t;
    let m = markers[0];
    for (const x of markers) if (x.position_sec <= t) m = x;
    const step = 60 / m.bpm;
    return m.position_sec + Math.round((t - m.position_sec) / step) * step;
  }

  async function save(next: Cue[]) {
    await app.saveCues(next);
  }

  function newCue(kind: CueKind, slot: number | null, start: number, length = 0): Cue {
    return {
      id: 0,
      track_id: track!.id,
      kind,
      slot,
      start_sec: Math.max(0, start),
      length_sec: length,
      label: '',
      color: slot !== null ? PAD_COLORS[slot] : null,
    };
  }

  export async function triggerPad(i: number) {
    if (!track) return;
    const c = pads[i];
    if (c) {
      player.seek(c.start_sec);
      if (!player.playing) void player.play();
    } else {
      await save([...cues, newCue('hot_cue', i, snap(player.position))]);
    }
  }

  export async function deletePad(i: number) {
    const c = pads[i];
    if (c) await save(cues.filter((x) => x !== c));
  }

  function padMenu(e: MouseEvent, i: number) {
    e.preventDefault();
    const c = pads[i];
    if (!c) return;
    menu = {
      x: e.clientX,
      y: e.clientY,
      items: [
        { label: t('panel.rename'), action: () => (editingLabel = cues.indexOf(c)) },
        {
          label: t('panel.moveHere'),
          action: () => updateCue(c, { start_sec: snap(player.position) }),
        },
        ...PAD_COLORS.map((col, k) => ({
          label: `● ${t('panel.color')} ${k + 1}`,
          action: () => updateCue(c, { color: col }),
        })),
        { separator: true },
        { label: t('panel.delete'), danger: true, action: () => deletePad(i) },
      ],
    };
  }

  async function updateCue(c: Cue, patch: Partial<Cue>) {
    await save(cues.map((x) => (x === c ? { ...x, ...patch } : x)));
  }

  export async function addMemoryCue() {
    if (track) await save([...cues, newCue('memory', null, snap(player.position))]);
  }

  async function addLoop() {
    if (!track || !gridBpm) return;
    await save([...cues, newCue('loop', null, snap(player.position), (loopBeats * 60) / gridBpm)]);
  }

  async function setLoad() {
    if (!track) return;
    await save([
      ...cues.filter((c) => c.kind !== 'load'),
      newCue('load', null, snap(player.position)),
    ]);
  }

  // ---- Beatgrid editing -------------------------------------------------------------------

  async function saveGrid(next: BeatMarker[]) {
    if (locked) return;
    await app.saveGrid(next, next[0]?.bpm ?? track?.bpm ?? null);
  }

  function shiftGrid(ms: number) {
    void saveGrid(markers.map((m) => ({ ...m, position_sec: m.position_sec + ms / 1000 })));
  }

  function setBpm(bpm: number) {
    if (!bpm || bpm < 30 || bpm > 300) return;
    const first = markers[0]?.position_sec ?? 0;
    // A single marker keeps the first beat and changes the tempo.
    void saveGrid([
      {
        position_sec: first,
        bpm: Math.round(bpm * 100) / 100,
        beat_in_bar: markers[0]?.beat_in_bar ?? 1,
      },
    ]);
  }

  function downbeatHere() {
    const bpm = gridBpm;
    if (!bpm) return;
    void saveGrid([{ position_sec: player.position, bpm, beat_in_bar: 1 }]);
  }

  function tap() {
    const now = performance.now();
    taps = taps.length && now - taps[taps.length - 1] > 2000 ? [now] : [...taps, now];
  }

  async function toggleLock() {
    if (track) await app.saveTrack({ ...track, bpm_locked: !track.bpm_locked });
  }

  const kindLabel = (c: Cue) =>
    c.slot !== null ? String.fromCharCode(65 + c.slot) : t(`cue.${c.kind}` as 'cue.memory');
</script>

<section class="panel" class:empty={!track}>
  {#if track}
    <div class="head">
      <button class="play" onclick={() => player.toggle()} title={t('panel.playHint')}>
        {player.playing ? '❚❚' : '▶'}
      </button>
      {#if cover(track.id, COVER_LARGE)}
        <img class="cover" src={cover(track.id, COVER_LARGE)} alt={t('col.cover')} />
      {/if}
      <div class="info">
        <div class="title">{track.title || track.path}</div>
        <div class="sub">{track.artist}</div>
      </div>
      <div class="time">
        {formatTime(player.position)} <span class="dim">/ {formatTime(player.duration)}</span>
        {#if !player.audible}
          <span class="dim silent" title={t('panel.silentHint')}>{t('panel.silent')}</span>
        {/if}
      </div>
      <div class="facts">
        <span class="bpm">{formatBpm(gridBpm)} <small>BPM</small></span>
        {#if track.key !== null}
          <span class="key" style:background={keyColor(track.key)}>
            {formatKey(track.key, app.settings.keyNotation)}
          </span>
        {/if}
      </div>
    </div>

    <Waveform
      waveform={app.waveform}
      duration={player.duration || track.duration_sec || 0}
      position={player.position}
      {markers}
      {cues}
      bind:zoom
      onseek={(t) => player.seek(t)}
    />

    <div class="bottom">
      <div class="pads">
        {#each pads as c, i (i)}
          <button
            class="pad"
            class:set={c !== null}
            style:--pad={rgbToCss(c?.color ?? PAD_COLORS[i])}
            onclick={() => triggerPad(i)}
            oncontextmenu={(e) => padMenu(e, i)}
            title={c ? `${formatTime(c.start_sec)} ${c.label}` : t('panel.setPad')}
          >
            <b>{String.fromCharCode(65 + i)}</b>
            <span>{c ? c.label || formatTime(c.start_sec) : ''}</span>
          </button>
        {/each}
      </div>

      <div class="tools">
        <div class="group">
          <button onclick={setLoad} title={t('panel.loadHint')}>{t('panel.load')}</button>
          <button onclick={addMemoryCue}>{t('panel.addMemory')}</button>
          <select bind:value={loopBeats} aria-label={t('panel.loopBeats')}>
            {#each [1, 2, 4, 8, 16, 32] as b (b)}<option value={b}>{b}</option>{/each}
          </select>
          <button onclick={addLoop} disabled={!gridBpm}>{t('panel.addLoop')}</button>
          <label class="check">
            <input type="checkbox" bind:checked={quantize} />{t('panel.quantize')}
          </label>
        </div>
        <div class="group">
          <button
            class="lockbtn"
            class:on={locked}
            onclick={toggleLock}
            title={t('meta.bpmLocked')}
          >
            {locked ? '🔒' : '🔓'}
          </button>
          <input
            class="bpm-input"
            type="number"
            step="0.01"
            value={gridBpm ?? ''}
            disabled={locked}
            onchange={(e) => setBpm(Number(e.currentTarget.value))}
            aria-label="BPM"
          />
          <button disabled={locked || !gridBpm} onclick={() => setBpm(gridBpm! / 2)}>½</button>
          <button disabled={locked || !gridBpm} onclick={() => setBpm(gridBpm! * 2)}>×2</button>
          <button
            disabled={locked || !markers.length}
            onclick={() => shiftGrid(-10)}
            title="-10 ms"
          >
            «
          </button>
          <button disabled={locked || !markers.length} onclick={() => shiftGrid(-1)} title="-1 ms">
            ‹
          </button>
          <button disabled={locked || !markers.length} onclick={() => shiftGrid(1)} title="+1 ms">
            ›
          </button>
          <button disabled={locked || !markers.length} onclick={() => shiftGrid(10)} title="+10 ms">
            »
          </button>
          <button
            disabled={locked || !gridBpm}
            onclick={downbeatHere}
            title={t('panel.downbeatHint')}
          >
            {t('panel.downbeat')}
          </button>
          <button class="tap" onclick={tap}>TAP {tapBpm ? tapBpm.toFixed(1) : ''}</button>
          {#if tapBpm}
            <button disabled={locked} onclick={() => setBpm(Math.round(tapBpm! * 10) / 10)}>
              {t('panel.useTap')}
            </button>
          {/if}
        </div>
      </div>

      <div class="cuelist">
        {#each sortedCues as c (c)}
          <div class="cue">
            <span
              class="badge"
              style:background={rgbToCss(
                c.color ?? (c.slot !== null ? PAD_COLORS[c.slot] : null),
                '#2a2f38',
              )}
            >
              {kindLabel(c)}
            </span>
            <button class="time-btn" onclick={() => player.seek(c.start_sec)}>
              {formatTime(c.start_sec)}
            </button>
            {#if editingLabel === cues.indexOf(c)}
              <!-- svelte-ignore a11y_autofocus -->
              <input
                class="label-input"
                value={c.label}
                autofocus
                onblur={(e) => {
                  editingLabel = null;
                  updateCue(c, { label: e.currentTarget.value });
                }}
                onkeydown={(e) => {
                  e.stopPropagation();
                  if (e.key === 'Enter') e.currentTarget.blur();
                  if (e.key === 'Escape') editingLabel = null;
                }}
              />
            {:else}
              <button class="label" ondblclick={() => (editingLabel = cues.indexOf(c))}>
                {c.label ||
                  (c.kind === 'loop'
                    ? `${((c.length_sec * (gridBpm ?? 120)) / 60).toFixed(0)} ${t('panel.beats')}`
                    : '')}
              </button>
            {/if}
            {#if c.slot === null && c.kind !== 'load'}
              <input
                type="color"
                value={rgbToCss(c.color, '#ff4040')}
                onchange={(e) => updateCue(c, { color: cssToRgb(e.currentTarget.value) })}
                aria-label={t('panel.color')}
              />
            {/if}
            <button
              class="x"
              onclick={() => save(cues.filter((x) => x !== c))}
              aria-label={t('panel.delete')}
            >
              ✕
            </button>
          </div>
        {:else}
          <p class="dim">{t('panel.noCues')}</p>
        {/each}
      </div>
    </div>
  {:else}
    <div class="placeholder">{t('panel.noTrack')}</div>
  {/if}
</section>

{#if menu}
  <ContextMenu {...menu} onclose={() => (menu = null)} />
{/if}

<style>
  .panel {
    grid-area: panel;
    background: var(--bg-elev);
    border-top: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 14px;
    min-height: 0;
    overflow: hidden;
  }
  .placeholder {
    margin: auto;
    color: var(--text-dim);
  }
  .head {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .cover {
    width: 42px;
    height: 42px;
    border-radius: 4px;
    object-fit: cover;
    flex: none;
  }
  .play {
    width: 38px;
    height: 38px;
    border-radius: 50%;
    border: none;
    background: var(--accent);
    color: #111;
    font-size: 14px;
    cursor: pointer;
    flex: none;
  }
  .info {
    min-width: 0;
    flex: 1;
  }
  .title {
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sub,
  .dim {
    color: var(--text-dim);
    font-size: 12px;
  }
  .time {
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .silent {
    margin-left: 6px;
    padding: 1px 5px;
    border: 1px solid var(--border);
    border-radius: 4px;
  }
  .facts {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .bpm {
    font-size: 18px;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }
  .bpm small {
    font-size: 10px;
    color: var(--text-dim);
  }
  .key {
    padding: 2px 8px;
    border-radius: 5px;
    font-weight: 700;
  }
  .bottom {
    display: grid;
    grid-template-columns: minmax(380px, 1.2fr) minmax(260px, 1fr);
    grid-template-rows: auto 1fr;
    gap: 8px 14px;
    min-height: 0;
    flex: 1;
  }
  .pads {
    display: grid;
    grid-template-columns: repeat(8, 1fr);
    gap: 6px;
  }
  .pad {
    height: 44px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--bg-elev-2);
    color: var(--text-dim);
    cursor: pointer;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 1px;
    padding: 2px;
    overflow: hidden;
  }
  .pad b {
    font-size: 13px;
  }
  .pad span {
    font-size: 10px;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .pad.set {
    background: color-mix(in srgb, var(--pad) 70%, #000);
    border-color: var(--pad);
    color: #fff;
  }
  .pad:hover {
    border-color: var(--pad);
  }
  .tools {
    grid-column: 1;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .group {
    display: flex;
    gap: 4px;
    align-items: center;
    flex-wrap: wrap;
  }
  .group button,
  .group select {
    padding: 4px 8px;
    font-size: 12px;
  }
  .bpm-input {
    width: 76px;
  }
  .lockbtn.on {
    border-color: var(--accent);
  }
  .tap {
    min-width: 70px;
  }
  .check {
    display: flex;
    gap: 4px;
    align-items: center;
    font-size: 12px;
    color: var(--text-dim);
  }
  .cuelist {
    grid-column: 2;
    grid-row: 1 / 3;
    overflow-y: auto;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .cue {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
  }
  .badge {
    min-width: 54px;
    text-align: center;
    padding: 1px 4px;
    border-radius: 4px;
    font-size: 11px;
    font-weight: 600;
  }
  .time-btn,
  .label,
  .x {
    background: none;
    border: none;
    cursor: pointer;
    padding: 2px;
    font-size: 12px;
  }
  .time-btn {
    font-variant-numeric: tabular-nums;
    color: var(--text-dim);
  }
  .label {
    flex: 1;
    text-align: left;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .label-input {
    flex: 1;
    min-width: 0;
    padding: 2px 4px;
  }
  .x {
    color: var(--text-dim);
  }
  .x:hover {
    color: #ff6b6b;
  }
  input[type='color'] {
    width: 18px;
    height: 18px;
    padding: 0;
    border: none;
    background: none;
  }
</style>
