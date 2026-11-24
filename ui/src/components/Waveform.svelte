<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { PAD_COLORS, rgbToCss } from '../lib/format';
  import type { BeatMarker, Cue, WaveformData } from '../lib/types';

  let {
    waveform,
    duration,
    position,
    markers,
    cues,
    zoom = $bindable(12),
    onseek,
  }: {
    waveform: WaveformData | null;
    duration: number;
    position: number;
    markers: BeatMarker[];
    cues: Cue[];
    zoom?: number;
    onseek: (t: number) => void;
  } = $props();

  let overviewCanvas = $state<HTMLCanvasElement>();
  let detailCanvas = $state<HTMLCanvasElement>();
  let width = $state(600);
  const OVERVIEW_H = 40;
  const DETAIL_H = 84;

  const LOW = [40, 120, 255];
  const MID = [255, 140, 40];
  const HIGH = [235, 240, 255];

  function setup(canvas: HTMLCanvasElement, h: number) {
    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.round(width * dpr);
    canvas.height = Math.round(h * dpr);
    const ctx = canvas.getContext('2d')!;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, h);
    return ctx;
  }

  /** Draws `n` columns; `point(x)` returns [peak, low, mid, high] (0–255) or null. */
  function drawBands(
    ctx: CanvasRenderingContext2D,
    h: number,
    point: (x: number) => [number, number, number, number] | null,
  ) {
    const mid = h / 2;
    const scale = (v: number) => (v / 255) * (h / 2 - 1);
    for (let x = 0; x < width; x++) {
      const p = point(x);
      if (!p) continue;
      const layers: [number[], number][] = [
        [LOW, Math.max(scale(p[1]), scale(p[0]) * 0.35)],
        [MID, scale(p[2])],
        [HIGH, scale(p[3]) * 0.8],
      ];
      for (const [c, v] of layers) {
        if (v < 0.5) continue;
        ctx.fillStyle = `rgb(${c[0]},${c[1]},${c[2]})`;
        ctx.fillRect(x, mid - v, 1, v * 2);
      }
    }
  }

  const point = (data: Uint8Array, i: number): [number, number, number, number] | null =>
    i >= 0 && i * 4 + 3 < data.length
      ? [data[i * 4], data[i * 4 + 1], data[i * 4 + 2], data[i * 4 + 3]]
      : null;

  function cueColor(c: Cue): string {
    if (c.color !== null) return rgbToCss(c.color);
    if (c.slot !== null) return rgbToCss(PAD_COLORS[c.slot % 8]);
    return c.kind === 'memory' ? '#ff4040' : c.kind === 'loop' ? '#32be44' : '#e6e8eb';
  }

  function drawOverview() {
    if (!overviewCanvas) return;
    const ctx = setup(overviewCanvas, OVERVIEW_H);
    ctx.fillStyle = '#1c2027';
    ctx.fillRect(0, 0, width, OVERVIEW_H);
    if (waveform) {
      const n = waveform.overview.length / 4;
      drawBands(ctx, OVERVIEW_H, (x) => point(waveform.overview, Math.floor((x / width) * n)));
    }
    if (duration > 0) {
      // Played part darker.
      ctx.fillStyle = '#0e101380';
      ctx.fillRect(0, 0, (position / duration) * width, OVERVIEW_H);
      for (const c of cues) {
        const x = (c.start_sec / duration) * width;
        ctx.fillStyle = cueColor(c);
        ctx.fillRect(x, 0, 1.5, OVERVIEW_H);
      }
      ctx.fillStyle = '#ffffff';
      ctx.fillRect((position / duration) * width - 1, 0, 2, OVERVIEW_H);
    }
  }

  function beatLines(from: number, to: number): { t: number; down: boolean }[] {
    const out: { t: number; down: boolean }[] = [];
    markers.forEach((m, i) => {
      if (m.bpm <= 0) return;
      const step = 60 / m.bpm;
      const end = markers[i + 1]?.position_sec ?? Infinity;
      // Beats before the first marker continue its grid backwards.
      const start = i === 0 ? -Infinity : m.position_sec;
      let k = Math.ceil((Math.max(from, start) - m.position_sec) / step);
      for (; ; k++) {
        const t = m.position_sec + k * step;
        if (t > to || t >= end) break;
        const bar = (((m.beat_in_bar - 1 + k) % 4) + 4) % 4;
        out.push({ t, down: bar === 0 });
      }
    });
    return out;
  }

  function drawDetail() {
    if (!detailCanvas) return;
    const ctx = setup(detailCanvas, DETAIL_H);
    ctx.fillStyle = '#15181d';
    ctx.fillRect(0, 0, width, DETAIL_H);
    const secPerPx = zoom / width;
    const from = position - zoom / 2;
    const tx = (t: number) => (t - from) / secPerPx;

    // Loops (shaded).
    for (const c of cues) {
      if (c.kind !== 'loop' || c.length_sec <= 0) continue;
      ctx.fillStyle = '#32be4422';
      ctx.fillRect(tx(c.start_sec), 0, c.length_sec / secPerPx, DETAIL_H);
    }
    if (waveform) {
      const rate = waveform.detailRate;
      drawBands(ctx, DETAIL_H, (x) => {
        const t = from + x * secPerPx;
        return t < 0 || t > duration ? null : point(waveform.detail, Math.floor(t * rate));
      });
    }
    for (const b of beatLines(from, from + zoom)) {
      ctx.fillStyle = b.down ? '#ff7a1acc' : '#ffffff40';
      ctx.fillRect(Math.round(tx(b.t)), 0, 1, b.down ? DETAIL_H : 10);
      if (!b.down) ctx.fillRect(Math.round(tx(b.t)), DETAIL_H - 10, 1, 10);
    }
    ctx.font = '600 10px sans-serif';
    for (const c of cues) {
      const x = tx(c.start_sec);
      if (x < -60 || x > width + 4) continue;
      const color = cueColor(c);
      ctx.fillStyle = color;
      ctx.fillRect(Math.round(x), 0, 2, DETAIL_H);
      ctx.beginPath();
      ctx.moveTo(x - 5, 0);
      ctx.lineTo(x + 7, 0);
      ctx.lineTo(x + 1, 8);
      ctx.fill();
      const tag =
        c.slot !== null ? String.fromCharCode(65 + c.slot) : c.kind === 'memory' ? 'M' : '';
      const label = [tag, c.label].filter(Boolean).join(' ');
      if (label) {
        ctx.fillStyle = '#000000b0';
        const w = ctx.measureText(label).width + 6;
        ctx.fillRect(x + 3, DETAIL_H - 15, w, 13);
        ctx.fillStyle = color;
        ctx.fillText(label, x + 6, DETAIL_H - 5);
      }
    }
    // Playhead in the middle.
    ctx.fillStyle = '#ffffff';
    ctx.fillRect(Math.round(width / 2) - 1, 0, 2, DETAIL_H);
  }

  $effect(() => {
    void [waveform, duration, position, markers, cues, width];
    drawOverview();
  });
  $effect(() => {
    void [waveform, duration, position, markers, cues, width, zoom];
    drawDetail();
  });

  // Seeking: click on the overview, drag (scrub) on the detail view.
  let dragFrom: { x: number; pos: number } | null = null;

  function overviewSeek(e: PointerEvent) {
    if (duration <= 0) return;
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    onseek(((e.clientX - r.left) / r.width) * duration);
  }

  function detailDown(e: PointerEvent) {
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    dragFrom = { x: e.clientX, pos: position };
  }

  function detailMove(e: PointerEvent) {
    if (!dragFrom) return;
    onseek(dragFrom.pos - ((e.clientX - dragFrom.x) * zoom) / width);
  }

  function detailWheel(e: WheelEvent) {
    e.preventDefault();
    zoom = Math.min(120, Math.max(2, zoom * (e.deltaY > 0 ? 1.2 : 1 / 1.2)));
  }
</script>

<div class="wave" bind:clientWidth={width}>
  <canvas
    bind:this={detailCanvas}
    style:height="{DETAIL_H}px"
    class="detail"
    onpointerdown={detailDown}
    onpointermove={detailMove}
    onpointerup={() => (dragFrom = null)}
    onwheel={detailWheel}
  ></canvas>
  <canvas
    bind:this={overviewCanvas}
    style:height="{OVERVIEW_H}px"
    class="overview"
    onpointerdown={overviewSeek}
  ></canvas>
</div>

<style>
  .wave {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }
  canvas {
    width: 100%;
    display: block;
    border-radius: 6px;
  }
  .detail {
    cursor: grab;
    touch-action: none;
  }
  .detail:active {
    cursor: grabbing;
  }
  .overview {
    cursor: pointer;
  }
</style>
