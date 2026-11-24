// SPDX-License-Identifier: GPL-3.0-or-later
// Audio playback through an <audio> element (Tauri asset protocol). Without a playable file
// (demo mode, missing file) a silent clock stands in, so cue and grid editing still works.

class Player {
  position = $state(0);
  duration = $state(0);
  playing = $state(false);
  /** True when real audio is attached. */
  audible = $state(false);
  error = $state<string | null>(null);

  private audio: HTMLAudioElement | null = null;
  private raf = 0;
  private clockStart = 0;
  private clockPos = 0;

  load(url: string | null, duration: number) {
    this.stop();
    this.position = 0;
    this.duration = duration;
    this.error = null;
    this.audio?.removeAttribute('src');
    this.audio = null;
    this.audible = false;
    if (!url) return;
    const a = new Audio();
    a.preload = 'auto';
    a.src = url;
    a.onloadedmetadata = () => {
      if (isFinite(a.duration)) this.duration = a.duration;
    };
    a.onerror = () => {
      this.error = 'playback';
      this.audible = false;
      this.audio = null;
    };
    a.onended = () => this.pause();
    this.audio = a;
    this.audible = true;
  }

  private tick = () => {
    if (this.audio) {
      this.position = this.audio.currentTime;
    } else {
      this.position = Math.min(
        this.duration,
        this.clockPos + (performance.now() - this.clockStart) / 1000,
      );
      if (this.position >= this.duration) this.pause();
    }
    if (this.playing) this.raf = requestAnimationFrame(this.tick);
  };

  async play() {
    if (this.playing) return;
    if (this.audio) {
      try {
        await this.audio.play();
      } catch {
        this.error = 'playback';
        return;
      }
    } else {
      this.clockStart = performance.now();
      this.clockPos = this.position;
    }
    this.playing = true;
    this.raf = requestAnimationFrame(this.tick);
  }

  pause() {
    this.audio?.pause();
    this.playing = false;
    cancelAnimationFrame(this.raf);
  }

  stop() {
    this.pause();
  }

  toggle() {
    if (this.playing) this.pause();
    else void this.play();
  }

  seek(t: number) {
    const pos = Math.max(0, Math.min(this.duration || Infinity, t));
    this.position = pos;
    if (this.audio) this.audio.currentTime = pos;
    this.clockStart = performance.now();
    this.clockPos = pos;
  }
}

export const player = new Player();
