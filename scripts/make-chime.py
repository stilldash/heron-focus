#!/usr/bin/env python3
"""Generate public/done.wav: ~0.4 s soft two-partial chime, 44.1 kHz mono 16-bit."""
import math
import struct
import wave
from pathlib import Path

RATE = 44100
DUR = 0.4
PEAK = 0.5  # about -6 dBFS
ATTACK = 0.008
out = Path(__file__).resolve().parent.parent / "public" / "done.wav"

n = int(RATE * DUR)
samples = []
for i in range(n):
    t = i / RATE
    env = min(1.0, t / ATTACK) * math.exp(-t * 9.0)
    v = math.sin(2 * math.pi * 880 * t) + 0.5 * math.sin(2 * math.pi * 1320 * t)
    samples.append(v / 1.5 * env)
top = max(abs(s) for s in samples)
out.parent.mkdir(exist_ok=True)
with wave.open(str(out), "wb") as w:
    w.setnchannels(1)
    w.setsampwidth(2)
    w.setframerate(RATE)
    w.writeframes(b"".join(struct.pack("<h", int(s / top * PEAK * 32767)) for s in samples))
print(f"wrote {out}")
