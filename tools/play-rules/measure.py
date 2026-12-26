"""Measures how osu! played the test map.

    python measure.py RECORDING [SECOND] [--json OUT.json]

A recording is a .wav of record.py, or a video or sound file of another recorder such as OBS.

With two recordings of the same game it also says whether they agree.
"""
import argparse
import json
import sys
from pathlib import Path

import numpy as np

import make_map
from make_map import END, PITCH, RING_GAP, RISE_FROM, RISE_PER_S, RISING, START, TONE_MS

# A sound below this part of the hitnormal counts as not played.
HEARD = 0.004


def read_sound(path):
    """The samples as (frames, channels) and the rate. Python's own reader knows no float files."""
    whole, fraction = 1, 3
    with open(path, 'rb') as file:
        is_wav = file.read(4) == b'RIFF'
    data = Path(path).read_bytes() if is_wav else make_map.convert(b'', '-i', str(path), '-vn', '-map', '0:a:0', '-c:a', 'pcm_f32le', '-f', 'wav')
    at, kind = 12, None
    while at + 8 <= len(data):
        name, size = data[at:at + 4], int.from_bytes(data[at + 4:at + 8], 'little')
        body = data[at + 8:at + 8 + size]
        if name == b'fmt ':
            channels, rate, bits = int.from_bytes(body[2:4], 'little'), int.from_bytes(body[4:8], 'little'), int.from_bytes(body[14:16], 'little')
            tag = int.from_bytes(body[24:26] if body[:2] == b'\xfe\xff' else body[:2], 'little')
            kind = {(whole, 16): ('<i2', 1 << 15), (whole, 32): ('<i4', 1 << 31), (fraction, 32): ('<f4', 1)}.get((tag, bits))
        if name == b'data' and kind:
            body = body[:len(body) // (channels * bits // 8) * (channels * bits // 8)]
            return np.frombuffer(body, kind[0]).reshape(-1, channels).astype(float) / kind[1], rate
        at += 8 + size + size % 2
    sys.exit(f'{path} has no sound that this can read.')


def loudness(sound, rate, start, length, pitch):
    """How loud `pitch` is in each channel, `start` and `length` in ms."""
    first, count = round(start * rate / 1000), round(length * rate / 1000)
    part = sound[max(first, 0):first + count]
    if len(part) < count:
        return np.zeros(sound.shape[1])
    t = np.arange(count) / rate
    window = np.hanning(count)
    return 2 * np.abs((part * (window * np.exp(-2j * np.pi * pitch * t))[:, None]).sum(axis=0)) / window.sum()


def marker(sound, rate, pitch):
    """When the tone `pitch` starts, in ms, and how loud it is."""
    step, length = 10, 100
    rough = np.arange(0, len(sound) * 1000 / rate - length, length)
    if not len(rough):
        return None
    best = rough[np.argmax([loudness(sound, rate, start, length, pitch).max() for start in rough])]
    starts = np.arange(max(best - 5 * length, 0), best + 2 * length, step)
    levels = np.array([loudness(sound, rate, start, length, pitch).max() for start in starts])
    if levels.max() < 1e-5:
        return None
    # The window is half full of the tone at the moment it is half as loud.
    first = int(np.argmax(levels > levels.max() / 2))
    before, after = (levels[first - 1] if first else 0), levels[first]
    share = (levels.max() / 2 - before) / (after - before)
    return starts[first] - step + share * step + length / 2


def rings(sound, rate, probe, song):
    """The hits of the rising tone that still sound, counted from the first."""
    count = round(probe.length * rate / 1000)
    first = round(song(probe.at) * rate / 1000)
    t = np.arange(count) / rate
    still = np.exp(-2j * np.pi * RISE_PER_S / 2 * t * t) * np.hanning(count)
    part = sound[first:first + count].max(axis=1) if len(sound[first:first + count]) == count else np.zeros(count)
    size = 1 << 18
    levels = 2 * np.abs(np.fft.fft(part * still, size)) / np.hanning(count).sum()
    found = []
    for hit, volume in enumerate(probe.key):
        ago = 0.1 + (len(probe.key) - 1 - hit) * RING_GAP / 1000
        at = RISE_FROM + RISE_PER_S * ago
        # Up to 40 ms late still is this hit.
        near = levels[int((at - 16) * size / rate):int((at + 16) * size / rate)]
        found.append(float(near.max() / (volume / 100)))
    top = max(found)
    return [hit for hit, level in enumerate(found) if top > 0 and level > top / 2]


def measure(sound, rate):
    m = make_map.schedule()
    start, end = marker(sound, rate, PITCH[START]), marker(sound, rate, PITCH[END])
    if start is None or end is None or end <= start:
        sys.exit("The recording has no start or end tone. Was it the whole map, with the map's own hitsounds on?")
    first, last = m.objects[0][0], m.objects[-1][0]
    speed = (end - start) / (last - first)
    if abs(speed - 1) > 0.002:
        sys.exit(f'The map took {speed:.3f} times as long as it should. Play it without mods other than Auto, in one go.')

    def song(at):
        return start + (at - first) * speed

    def heard(probe):
        return {file: loudness(sound, rate, song(probe.at), probe.length, PITCH[file]) for file in probe.files}

    by = {}
    noise = 0.0
    for probe in m.probes:
        if probe.question.startswith('ring'):
            by.setdefault(probe.question, {})[str(probe.key)] = rings(sound, rate, probe, song)
        elif probe.question == 'noise':
            noise = max(level.max() for level in heard(probe).values())
        else:
            by.setdefault(probe.question, {})[probe.key] = heard(probe)

    normal = 'soft-hitnormal2.wav'
    full = np.mean([by['type'][('normal', turn)][normal].max() for turn in range(2)])
    if full < 1e-5:
        sys.exit("The hitnormal of the map does not play. Turn off 'Ignore beatmap hitsounds'.")
    if noise > full * 0.003:
        sys.exit(f'Something else was playing: {noise / full:.1%} of a hitnormal in a quiet place. Close it and record again.')

    def part(level):
        return round(float(level.max() / full), 4)

    def played(levels):
        return [file for file, level in levels.items() if level.max() > full * HEARD]

    own = {'normal': normal, 'whistle': 'soft-hitwhistle2.wav', 'finish': 'soft-hitfinish2.wav', 'clap': 'soft-hitclap2.wav'}
    table = {
        'loudness of each type, hitnormal = 1': {
            **{name: round(np.mean([by['type'][(name, turn)][file].max() for turn in range(2)]) / full, 3) for name, file in own.items()},
            'slider tick': round(part(by['tick']['at full volume']['soft-slidertick2.wav']), 3),
            'slide': round(part(by['slide']['start']['soft-sliderslide2.wav']), 3),
            'slider whistle': round(part(by['slide whistle']['start']['soft-sliderwhistle2.wav']), 3),
        },
        'hitnormal under an addition': {name: round(part(by['type'][(name, 0)][normal]), 3) for name in ['whistle', 'finish', 'clap']},
    }
    for question, name in [('object volume', 'volume on the object'), ('line volume', 'volume on the line')]:
        for file, what in [(normal, 'hitnormal'), (own['clap'], 'clap')]:
            top = by[question][100][file].max()
            if top < 1e-5:
                sys.exit(f'The {what} of the map does not play at full volume. Record it again.')
            table[f'{name}, {what}: % set -> % heard'] = {volume: round(float(levels[file].max() / top * 100), 1) for volume, levels in by[question].items()}
    table['of 12 hits, these still ring'] = {
        'all as loud': [hit + 1 for hit in next(iter(by['ring'].values()))],
        'each quieter than the last': [hit + 1 for hit in next(iter(by['ring, quieter'].values()))],
    }
    table['circle with a file name plays'] = {key: played(levels) for key, levels in by['file name'].items()}
    table['slide'] = {key: {file: part(level) for file, level in levels.items() if level.max() > full * HEARD} for key, levels in by['slide'].items()}
    table['slider tick under a line at half volume'] = round(
        float(by['tick']['line at half volume']['soft-slidertick2.wav'].max() / max(by['tick']['at full volume']['soft-slidertick2.wav'].max(), 1e-9)), 3)
    sides = {x: levels[normal] / full for x, levels in by['place'].items()}
    table['left and right, by x on the screen'] = {x: [round(float(level), 3) for level in (levels if len(levels) > 1 else [levels[0]] * 2)[:2]] for x, levels in sides.items()}
    for question, name, file in [('late line, hit', 'hit', 'soft-hitnormal5.wav'), ('late line, tick', 'slider tick', 'soft-slidertick5.wav')]:
        table[f'a line this many ms after a {name} still counts'] = [late for late, levels in by[question].items() if file in played(levels)]
    table['same number, plays'] = {key: played(levels) for key, levels in by['same number'].items()}
    table['line without a set plays'] = {key: played(levels) for key, levels in by['line without a set'].items()}
    table['file of this many bytes plays'] = {size: bool(played(levels)) for size, levels in by['small file'].items()}
    return table


def differences(a, b, name=''):
    if isinstance(a, dict) and isinstance(b, dict) and a.keys() == b.keys():
        return [line for key in a for line in differences(a[key], b[key], f'{name} / {key}' if name else str(key))]
    if isinstance(a, float) and isinstance(b, float):
        # 2% of the sound, or half a point of a percentage.
        return [] if abs(a - b) <= max(0.02 * max(abs(a), abs(b)), 0.5 if '%' in name else 0.01) else [f'{name}: {a} and {b}']
    if isinstance(a, list) and isinstance(b, list) and len(a) == len(b) and all(isinstance(v, float) for v in a + b):
        return [line for n, (x, y) in enumerate(zip(a, b)) for line in differences(x, y, f'{name} / {n + 1}')]
    return [] if a == b else [f'{name}: {a} and {b}']


def show(table):
    for name, value in table.items():
        print(f'\n{name}')
        for key, entry in value.items() if isinstance(value, dict) else [('', value)]:
            print(f'  {key!s:>28}  {entry}')


def main():
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument('recordings', nargs='+')
    options.add_argument('--json')
    chosen = options.parse_args()
    tables = [measure(*read_sound(path)) for path in chosen.recordings]
    show(tables[0])
    if chosen.json:
        Path(chosen.json).write_text(json.dumps(tables[0], indent=2) + '\n', encoding='utf-8', newline='\n')
    for path, table in zip(chosen.recordings[1:], tables[1:]):
        different = differences(tables[0], table)
        print(f'\n{path}: ' + ('the same result.' if not different else 'NOT the same:\n  ' + '\n  '.join(different)))
        if different:
            sys.exit(1)


if __name__ == '__main__':
    main()
