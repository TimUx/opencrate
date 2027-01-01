<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<script lang="ts">
  import { cssToRgb, rgbToCss } from '../lib/format';
  import { t } from '../lib/i18n.svelte';
  import { app } from '../lib/state.svelte';
  import type { Track, TrackChange } from '../lib/types';

  const SWATCHES = [null, 0xe03c3c, 0xff8c1a, 0xf2d21b, 0x32be44, 0x1fb5c9, 0x3c78e0, 0x9a4ce0];

  const ids = $derived([...new Set(app.selectedIds)]);
  const tracks = $derived(
    ids.map((id) => app.trackIndex.get(id)).filter((x): x is Track => x !== undefined),
  );

  /** The value all selected tracks share, or `undefined` when they differ. */
  function common<K extends keyof Track>(key: K): Track[K] | undefined {
    const first = tracks[0]?.[key];
    return tracks.every((x) => x[key] === first) ? first : undefined;
  }

  const genres = $derived(
    [...new Set(app.tracks.map((x) => x.genre).filter(Boolean))].sort((a, b) => a.localeCompare(b)),
  );

  function save(change: TrackChange) {
    void app.saveTracks(ids, [change]);
  }

  const text = (key: 'artist' | 'album' | 'genre' | 'comment', value: string) => {
    if (value === (common(key) ?? '')) return;
    save({ [key]: value } as TrackChange);
  };
  const int = (v: string) => (v.trim() === '' || isNaN(Number(v)) ? null : Math.round(Number(v)));
  const rating = $derived(common('rating'));
  const color = $derived(common('color'));
</script>

<p class="note">{t('meta.multi', { n: ids.length })}</p>
{#each ['artist', 'album', 'genre'] as const as key (key)}
  <label>
    {t(`col.${key}`)}<input
      value={common(key) ?? ''}
      placeholder={common(key) === undefined ? t('meta.mixed') : ''}
      list={key === 'genre' ? 'multi-genres' : undefined}
      onchange={(e) => text(key, e.currentTarget.value)}
    />
  </label>
{/each}
<datalist id="multi-genres">
  {#each genres as g (g)}<option value={g}></option>{/each}
</datalist>
<label>
  {t('col.year')}<input
    value={common('year') ?? ''}
    placeholder={common('year') === undefined ? t('meta.mixed') : ''}
    onchange={(e) => save({ year: int(e.currentTarget.value) })}
  />
</label>
<div class="field">
  {t('col.rating')}
  <span class="stars" class:mixed={rating === undefined}>
    {#each [1, 2, 3, 4, 5] as s (s)}
      <button class:on={(rating ?? 0) >= s} onclick={() => save({ rating: rating === s ? 0 : s })}>
        ★
      </button>
    {/each}
  </span>
</div>
<label class="field">
  {t('col.energy')}
  <select
    value={common('energy') === undefined ? 'mixed' : (common('energy') ?? '')}
    onchange={(e) =>
      e.currentTarget.value !== 'mixed' &&
      save({ energy: e.currentTarget.value === '' ? null : Number(e.currentTarget.value) })}
  >
    {#if common('energy') === undefined}<option value="mixed">{t('meta.mixed')}</option>{/if}
    <option value="">–</option>
    {#each [1, 2, 3, 4, 5, 6, 7, 8, 9, 10] as n (n)}<option value={n}>{n}</option>{/each}
  </select>
</label>
<div class="field">
  {t('col.color')}
  <span class="swatches">
    {#each SWATCHES as c (c)}
      <button
        class="swatch"
        class:on={color === c}
        style:background={rgbToCss(c, 'var(--bg-elev-2)')}
        onclick={() => save({ color: c })}
        aria-label={c === null ? t('meta.noColor') : rgbToCss(c)}
      >
        {c === null ? '∅' : ''}
      </button>
    {/each}
    <input
      type="color"
      value={rgbToCss(color ?? null, '#ff7a1a')}
      onchange={(e) => save({ color: cssToRgb(e.currentTarget.value) })}
    />
  </span>
</div>
<label>
  {t('meta.comment')}<textarea
    rows="3"
    value={common('comment') ?? ''}
    placeholder={common('comment') === undefined ? t('meta.mixed') : ''}
    onchange={(e) => text('comment', e.currentTarget.value)}></textarea>
</label>
