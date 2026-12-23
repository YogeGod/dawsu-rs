"""Makes the test map that shows how osu! plays hitsounds: every sound is a tone of its own pitch.

    python make_map.py OUT_DIR        writes OUT_DIR/dawsu-play-rules.osz

`PROBES` says what to listen for and when; measure.py reads a recording with it.
"""
import io
import shutil
import subprocess
import sys
import wave
import zipfile
from dataclasses import dataclass, field
from pathlib import Path

import numpy as np

RATE = 44100
BEAT = 500
TONE_MS = 300
# A rising tone: each start of it is at another pitch at any moment, so the starts can be counted.
RISE_FROM, RISE_PER_S, RISE_S = 500.0, 400.0, 4.0
RING_HITS, RING_GAP = 12, 150
VOLUMES = [100, 90, 80, 70, 60, 50, 40, 30, 20, 10, 8, 6, 5, 1]
START, END = 'soft-hitnormal90.wav', 'soft-hitnormal91.wav'
NAMED = 'named.wav'

# The pitch of each file in Hz, at least 50 apart where two can sound together.
PITCH = {
    START: 5200, END: 6100,
    'soft-hitnormal2.wav': 600, 'soft-hitwhistle2.wav': 900, 'soft-hitfinish2.wav': 1350, 'soft-hitclap2.wav': 2000,
    'soft-slidertick2.wav': 2700, 'soft-sliderslide2.wav': 430, 'soft-sliderwhistle2.wav': 3300,
    'soft-hitnormal4.wav': 700, 'soft-slidertick4.wav': 2850, 'soft-sliderslide4.wav': 520,
    'soft-hitnormal5.wav': 750, 'soft-slidertick5.wav': 3000, 'soft-sliderslide5.wav': 470,
    'normal-hitnormal2.wav': 1250, 'drum-hitnormal2.wav': 1450, 'normal-hitnormal5.wav': 1000, 'drum-hitnormal5.wav': 1200,
    NAMED: 1100,
    'soft-hitclap6.wav': 1500, 'soft-hitclap6.ogg': 1650, 'soft-hitclap6.mp3': 1800,
    'soft-hitclap7.ogg': 1650, 'soft-hitclap7.mp3': 1800,
    'soft-hitclap9.wav': 1750, 'soft-hitclap10.wav': 1900,
    # The hitnormal under those claps, so no sound of the skin plays.
    'soft-hitnormal6.wav': 600, 'soft-hitnormal7.wav': 600, 'soft-hitnormal9.wav': 600, 'soft-hitnormal10.wav': 600,
}
# Files of an exact size in bytes: just below and just above 1024.
SMALL = {'soft-hitclap9.wav': 1000, 'soft-hitclap10.wav': 1100}
RISING = 'soft-hitnormal3.wav'


@dataclass
class Probe:
    """Listen for `files` from `at` ms of the song, for `length` ms."""
    question: str
    key: object
    at: float
    files: list
    length: float = 200


@dataclass
class Map:
    now: int = 3000
    # The set, number and volume of each timing line, and whether it is a red one.
    lines: dict = field(default_factory=lambda: {0: (2, 2, 100, True)})
    objects: list = field(default_factory=list)
    probes: list = field(default_factory=list)

    def circle(self, hitsound=0, index=2, volume=100, file='', x=256, wait=600):
        at = self.now
        self.objects.append((at, f'{x},192,{at},1,{hitsound},{2 if index else 0}:{2 if index else 0}:{index}:{volume}:{file}'))
        self.now += wait
        return at

    def slider(self, beats, hitsound=0):
        at = self.now
        edge = f'{hitsound}|0,0:0|0:0'
        self.objects.append((at, f'256,32,{at},2,{hitsound},L|256:{32 + 40 * beats},1,{40 * beats},{edge},0:0:0:0:'))
        self.now += beats * BEAT + 600
        return at

    def line(self, at, sample_set=2, index=2, volume=100, red=False):
        self.lines[at] = (sample_set, index, volume, red)

    def listen(self, question, key, hit, *files, after=60, length=200):
        self.probes.append(Probe(question, key, hit + after, list(files), length))


def schedule():
    m = Map()
    normal, clap = 'soft-hitnormal2.wav', 'soft-hitclap2.wav'
    m.circle(index=90, wait=1000)
    m.probes.append(Probe('noise', 'start', 3000 + TONE_MS + 200, sorted(PITCH), 300))

    for turn in range(2):
        for name, bit, file in [('normal', 0, normal), ('whistle', 2, 'soft-hitwhistle2.wav'), ('finish', 4, 'soft-hitfinish2.wav'), ('clap', 8, clap)]:
            m.listen('type', (name, turn), m.circle(bit), file, normal)

    for volume in VOLUMES:
        m.listen('object volume', volume, m.circle(8, volume=volume), normal, clap)
    for volume in [100, 5, 1]:
        m.line(m.now - 50, volume=volume)
        m.listen('line volume', volume, m.circle(8, index=0, volume=0), normal, clap)
    m.line(m.now - 50)

    # The second round gets quieter: does the oldest or the quietest one stop?
    for question, volumes in [('ring', [100] * RING_HITS), ('ring, quieter', [100 - 5 * n for n in range(RING_HITS)])]:
        for volume in volumes:
            last = m.circle(index=3, volume=volume, wait=RING_GAP)
        m.probes.append(Probe(question, volumes, last + 100, [RISING], 400))
        m.now = last + int(RISE_S * 1000) + 500

    m.listen('file name', 'alone', m.circle(file=NAMED), NAMED, normal)
    m.listen('file name', 'with a clap', m.circle(8, file=NAMED), NAMED, normal, clap)

    slides = ['soft-sliderslide2.wav', 'soft-sliderslide4.wav']
    at = m.slider(8)
    m.line(at + 1000, volume=50)
    m.line(at + 2000, index=4)
    m.line(at + 3000)
    for key, after in [('start', 400), ('line at half volume', 1400), ('line with number 4', 2400), ('line as at the start', 3400)]:
        m.listen('slide', key, at + after, *slides, after=0)
    m.listen('tick', 'at full volume', at + BEAT, 'soft-slidertick2.wav')
    m.listen('tick', 'line at half volume', at + 3 * BEAT, 'soft-slidertick2.wav')
    at = m.slider(3, hitsound=2)
    m.listen('slide whistle', 'start', at + 700, 'soft-sliderwhistle2.wav', slides[0], after=0)

    for x in [0, 128, 256, 384, 512]:
        m.listen('place', x, m.circle(x=x), normal)

    for late in range(9):
        at = m.now
        m.line(at + late, index=5)
        m.line(at + 300)
        m.listen('late line, hit', late, m.circle(index=0, volume=0), normal, 'soft-hitnormal5.wav')
    at = m.slider(7)
    for late in range(6):
        tick = at + BEAT * (late + 1)
        m.line(tick + late, index=5)
        m.line(tick + 250)
        m.listen('late line, tick', late, tick, 'soft-slidertick2.wav', 'soft-slidertick5.wav')

    m.listen('same number', 'wav, ogg and mp3', m.circle(8, index=6), *[f'soft-hitclap6.{end}' for end in ['wav', 'ogg', 'mp3']])
    m.listen('same number', 'ogg and mp3', m.circle(8, index=7), *[f'soft-hitclap7.{end}' for end in ['ogg', 'mp3']])
    # Does the set come from the line before, from [General], which says Drum, or from neither?
    for red in [False, True]:
        for index in [2, 5]:
            for before, name in [(1, 'Normal'), (2, 'Soft'), (3, 'Drum')]:
                m.line(m.now - 250, sample_set=before, index=index)
                m.line(m.now - 50, sample_set=0, index=index, red=red)
                key = f"{'red' if red else 'green'}, number {index}, after {name}"
                m.listen('line without a set', key, m.circle(index=0, volume=0), *[f'{set}-hitnormal{index}.wav' for set in ['normal', 'soft', 'drum']])
    m.line(m.now - 50)
    m.listen('small file', 1000, m.circle(8, index=9), 'soft-hitclap9.wav', after=20, length=80)
    m.listen('small file', 1100, m.circle(8, index=10), 'soft-hitclap10.wav', after=20, length=80)

    m.now += 400
    m.circle(index=91, wait=0)
    return m


def osu_text(m):
    lines = '\n'.join(
        f'{at},{BEAT if red else -100},4,{sample_set},{index},{volume},{int(red)},0' for at, (sample_set, index, volume, red) in sorted(m.lines.items())
    )
    objects = '\n'.join(text for _, text in m.objects)
    return f'''osu file format v14

[General]
AudioFilename: audio.mp3
AudioLeadIn: 0
PreviewTime: -1
Countdown: 0
SampleSet: Drum
StackLeniency: 0
Mode: 0
LetterboxInBreaks: 0
WidescreenStoryboard: 0

[Editor]
DistanceSpacing: 1
BeatDivisor: 4
GridSize: 4
TimelineZoom: 1

[Metadata]
Title:How osu! plays hitsounds 2
TitleUnicode:How osu! plays hitsounds 2
Artist:Test tones
ArtistUnicode:Test tones
Creator:dawsu!
Version:Play with Auto
Source:
Tags:
BeatmapID:0
BeatmapSetID:-1

[Difficulty]
HPDrainRate:0
CircleSize:4
OverallDifficulty:0
ApproachRate:9
SliderMultiplier:0.4
SliderTickRate:1

[Events]
//Background and Video events
//Break Periods

[TimingPoints]
{lines}

[HitObjects]
{objects}
'''


def wav(samples, rate=RATE, width=2):
    out = io.BytesIO()
    with wave.open(out, 'wb') as file:
        file.setnchannels(1)
        file.setsampwidth(width)
        file.setframerate(rate)
        file.writeframes((samples * 32767).astype('<i2').tobytes() if width == 2 else (samples * 127 + 128).astype('u1').tobytes())
    return out.getvalue()


def tone(pitch, ms=TONE_MS, loud=0.25):
    t = np.arange(RATE * ms // 1000) / RATE
    edge = np.minimum(1, np.minimum(t, t[-1] - t) / 0.005)
    return loud * edge * np.sin(2 * np.pi * pitch * t)


def sound(name):
    if name == RISING:
        t = np.arange(int(RATE * RISE_S)) / RATE
        return wav(0.07 * np.sin(2 * np.pi * (RISE_FROM * t + RISE_PER_S / 2 * t * t)))
    if name in SMALL:
        size = SMALL[name] - 44
        data = wav(0.25 * np.sin(2 * np.pi * PITCH[name] * np.arange(size) / 8000), 8000, 1)
        assert len(data) == SMALL[name], (name, len(data))
        return data
    if 'sliderslide' in name or 'sliderwhistle' in name:
        # Whole waves, so the loop has no click.
        return wav(0.25 * np.sin(2 * np.pi * PITCH[name] * np.arange(RATE) / RATE))
    return wav(tone(PITCH[name], loud=0.12 if name in (START, END) else 0.25))


def convert(data, *options):
    ffmpeg = shutil.which('ffmpeg') or sys.exit('This needs ffmpeg.')
    return subprocess.run([ffmpeg, '-v', 'error', *options, 'pipe:1'], input=data, stdout=subprocess.PIPE, check=True).stdout


def files(m):
    out = {'Test tones - How osu! plays hitsounds 2 (dawsu!) [Play with Auto].osu': osu_text(m).replace('\n', '\r\n').encode()}
    seconds = m.now / 1000 + 5
    out['audio.mp3'] = convert(wav(np.zeros(int(RATE * seconds))), '-i', 'pipe:0', '-b:a', '128k', '-f', 'mp3')
    for name in [*PITCH, RISING]:
        end = name.rsplit('.', 1)[1]
        data = sound(name)
        out[name] = data if end == 'wav' else convert(data, '-i', 'pipe:0', '-f', end, *(['-c:a', 'libvorbis'] if end == 'ogg' else ['-b:a', '192k']))
    return out


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    path = out / 'dawsu-play-rules.osz'
    with zipfile.ZipFile(path, 'w', zipfile.ZIP_DEFLATED) as pack:
        for name, data in files(schedule()).items():
            pack.writestr(name, data)
    print(path)


if __name__ == '__main__':
    main()
