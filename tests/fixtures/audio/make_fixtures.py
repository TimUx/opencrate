#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Builds the audio fixtures: a 12 s loop at 124 BPM (first beat = downbeat at 0.500 s,
kick on every beat, hi-hat off-beats) over an A minor chord progression (Am–Dm–Em–Am),
44.1 kHz stereo. Encoded with ffmpeg to MP3, FLAC, M4A (AAC) and OGG (Vorbis).

Run from this folder: python3 -I make_fixtures.py  (needs ffmpeg on PATH)
"""
import math
import random
import struct
import subprocess
import wave

RATE = 44100
SECS = 12.0
BPM = 124.0
FIRST = 0.5
N = int(RATE * SECS)
out = [0.0] * N
rng = random.Random(1)


def kick(t, gain):
    start = round(t * RATE)
    phase = 0.0
    for i in range(int(0.25 * RATE)):
        if start + i >= N:
            break
        s = i / RATE
        f = 55.0 + 120.0 * math.exp(-s * 40.0)
        phase += 2 * math.pi * f / RATE
        click = 0.6 * (1 - i / 40) if i < 40 else 0.0
        out[start + i] += gain * (math.exp(-s * 12.0) * math.sin(phase) + click)


def hat(t, gain):
    start = round(t * RATE)
    prev = 0.0
    for i in range(int(0.05 * RATE)):
        if start + i >= N:
            break
        n = rng.uniform(-1, 1)
        out[start + i] += gain * (n - prev) * math.exp(-i / (0.01 * RATE))
        prev = n


def tone(start, dur, freq, gain):
    a = int(start * RATE)
    for i in range(int(dur * RATE)):
        if a + i >= N:
            break
        s = i / RATE
        env = min(s / 0.02, 1.0) * max(0.0, min((dur - s) / 0.05, 1.0))
        v = sum(math.sin(2 * math.pi * freq * h * s) / h for h in range(1, 7) if freq * h < RATE / 2)
        out[a + i] += gain * env * v


def midi(m):
    return 440.0 * 2 ** ((m - 69) / 12)


period = 60.0 / BPM
k = 0
while FIRST + k * period < SECS:
    t = FIRST + k * period
    kick(t, 0.5 if k % 4 == 0 else 0.35)
    hat(t + period / 2, 0.15)
    k += 1

tonic = 57  # A3
for i, deg in enumerate([0, 5, 7, 0, 0, 5, 7, 0]):
    t = i * 1.5
    root = tonic + deg
    for n in (root, root + 3, root + 7, root + 12):
        tone(t, 1.5, midi(n), 0.06)
    tone(t, 1.5, midi(root - 12), 0.1)

peak = max(abs(v) for v in out)
scale = 0.9 / peak
with wave.open("loop_124_am.wav", "wb") as w:
    w.setnchannels(2)
    w.setsampwidth(2)
    w.setframerate(RATE)
    frames = bytearray()
    for v in out:
        s = int(max(-1.0, min(1.0, v * scale)) * 32767)
        frames += struct.pack("<hh", s, s)
    w.writeframes(bytes(frames))

for args, name in [
    (["-c:a", "libmp3lame", "-b:a", "128k"], "loop_124_am.mp3"),
    (["-c:a", "flac"], "loop_124_am.flac"),
    (["-c:a", "aac", "-b:a", "128k"], "loop_124_am.m4a"),
    (["-c:a", "libvorbis", "-q:a", "3"], "loop_124_am.ogg"),
]:
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", "loop_124_am.wav", *args, name], check=True)

# The WAV is only an intermediate (tests write their own WAV files).
import os  # noqa: E402

os.remove("loop_124_am.wav")
