"""Makes the round's new sounds (the options marked "new"): soft bell notes, one timbre for
all of them, so a set of them sounds like one family. Writes WAVs to the folder given.

    python3 design/sounds-2/synth.py /tmp/synth
"""

import sys
import wave
from pathlib import Path

import numpy as np

RATE = 48000


def note(frequency, start, length, decay, brightness=0.25):
    """A bell-like note: a fundamental with quickly fading overtones and a soft attack."""
    t = np.arange(int(length * RATE)) / RATE
    attack = np.minimum(1.0, t / 0.008)
    tone = np.sin(2 * np.pi * frequency * t) * np.exp(-decay * t)
    tone += brightness * np.sin(2 * np.pi * 2 * frequency * t) * np.exp(-2.5 * decay * t)
    tone += brightness * 0.3 * np.sin(2 * np.pi * 3 * frequency * t) * np.exp(-4 * decay * t)
    return start, tone * attack


def tap(frequency, start, length=0.5):
    """A muted wooden tap: a marimba's low note, gone at once."""
    t = np.arange(int(length * RATE)) / RATE
    attack = np.minimum(1.0, t / 0.006)
    tone = np.sin(2 * np.pi * frequency * t) * np.exp(-9 * t)
    tone += 0.35 * np.sin(2 * np.pi * 3 * frequency * t) * np.exp(-30 * t)
    tone += 0.15 * np.sin(2 * np.pi * 2 * frequency * t) * np.exp(-12 * t)
    return start, tone * attack


def mix(notes, length, peak_db):
    out = np.zeros(int(length * RATE))
    for start, tone in notes:
        at = int(start * RATE)
        end = min(len(out), at + len(tone))
        out[at:end] += tone[: end - at]
    fade = int(0.15 * RATE)
    out[-fade:] *= np.linspace(1, 0, fade)
    return out / np.max(np.abs(out)) * 10 ** (peak_db / 20)


def write(path, samples):
    data = (np.repeat(samples[:, None], 2, axis=1) * 32767).astype("<i2")
    with wave.open(str(path), "wb") as file:
        file.setnchannels(2)
        file.setsampwidth(2)
        file.setframerate(RATE)
        file.writeframes(data.tobytes())


G5, A5, C6, D5, E5, C5 = 783.99, 880.0, 1046.5, 587.33, 659.25, 523.25
SOUNDS = {
    # Finished: up, a fourth (G to C), as something settling.
    "finished-rising": mix([note(G5, 0, 1.3, 4.5), note(C6, 0.13, 1.3, 4)], 1.45, -8),
    # Finished: a quick major arpeggio.
    "finished-arpeggio": mix(
        [note(C5, 0, 1.2, 5), note(E5, 0.08, 1.2, 5), note(G5, 0.16, 1.2, 4.5)], 1.4, -8
    ),
    # Needs input: two taps on one note, as a knock.
    "input-knock": mix([note(A5, 0, 0.9, 7, 0.4), note(A5, 0.16, 0.9, 6, 0.4)], 1.0, -8),
    # Needs input: up and held, as a question.
    "input-question": mix([note(E5, 0, 0.5, 8), note(A5, 0.12, 1.4, 3)], 1.5, -8),
    # Waiting: down, a fifth (A to D), as "not yet".
    "waiting-falling": mix([note(A5, 0, 1.0, 5), note(D5, 0.14, 1.0, 4.5)], 1.1, -10),
    # Waiting: one low tap.
    "waiting-tap": mix([tap(392.0, 0)], 0.6, -10),
}

if __name__ == "__main__":
    folder = Path(sys.argv[1])
    folder.mkdir(parents=True, exist_ok=True)
    for name, samples in SOUNDS.items():
        write(folder / f"{name}.wav", samples)
