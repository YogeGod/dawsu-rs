"""A pretend osu! with known rules plays the map, and measure.py has to find exactly those rules.

    python -B tests/tools/play-rules/test_play_rules.py
"""
import contextlib
import functools
import io
import subprocess
import sys
from pathlib import Path
import unittest
from dataclasses import dataclass, field

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "tools" / "play-rules"))
import make_map
import measure

OUT_RATE = 48000
SETS = {1: 'normal', 2: 'soft', 3: 'drum'}


@dataclass
class Game:
    loud: dict = field(default_factory=lambda: {'hitnormal': 0.8, 'hitwhistle': 0.85, 'hitclap': 0.85, 'hitfinish': 1.0, 'slidertick': 0.7, 'sliderslide': 0.6, 'sliderwhistle': 0.5})
    lowest: float = 0.08
    ring: int = 8
    quietest_stops: bool = False
    file_names: bool = True
    side: float = 0.4
    late_hit: int = 5
    late_tick: int = 2
    ends: tuple = ('wav', 'mp3', 'ogg')
    no_set: int = 2
    smallest: int = 1024
    slide_follows: bool = True


def read_wave(data):
    """16-bit or 8-bit mono, as the map has them, at the rate of the recording."""
    rate, bits = int.from_bytes(data[24:28], 'little'), int.from_bytes(data[34:36], 'little')
    raw = data[44:]
    samples = np.frombuffer(raw, '<i2') / 32768 if bits == 16 else (np.frombuffer(raw, 'u1') - 128.0) / 128
    # Through its pitches, so none gets quieter on the way.
    count = len(samples) * OUT_RATE // rate
    pitches = np.fft.rfft(samples)
    kept = np.zeros(count // 2 + 1, complex)
    kept[:min(len(kept), len(pitches))] = pitches[:len(kept)]
    return np.fft.irfft(kept, count) * count / len(samples)


class Player:
    """Reads the .osu by itself, so a mistake in the map shows."""

    def __init__(self, files, game):
        self.files, self.game = files, game
        text = next(data for name, data in files.items() if name.endswith('.osu')).decode()
        body = {part.split(']')[0]: [line for line in part.split(']', 1)[1].splitlines() if line.strip()] for part in text.split('[') if ']' in part}
        # The creator's name and the difficulty have no brackets, so the split above is safe.
        self.lines = [[float(v) for v in line.split(',')] for line in body['TimingPoints']]
        self.objects = [line.split(',') for line in body['HitObjects']]
        self.starts = []

    def line(self, at):
        return [line for line in self.lines if line[0] <= at][-1]

    def find(self, sample_set, kind, index):
        stem = f"{SETS[sample_set]}-{kind}{index if index > 1 else ''}"
        for end in self.game.ends:
            if f'{stem}.{end}' in self.files:
                return f'{stem}.{end}'
        return None

    def play(self, name, kind, at, volume, x=256, until=None):
        if name is None or len(self.files[name]) < self.game.smallest:
            return
        gain = max(volume / 100, self.game.lowest) * self.game.loud[kind]
        self.starts.append([at, name, gain, (x / 512 - 0.5) * self.game.side, until])

    def hit(self, at, sound, own, x=256):
        line = self.line(at + self.game.late_hit)
        line_set = int(line[3]) or self.game.no_set
        normal_set, added_set, index, volume, name = own
        normal_set = normal_set or line_set
        index, volume = index or int(line[4]), volume or line[5]
        for bit, kind in [(0, 'hitnormal'), (2, 'hitwhistle'), (4, 'hitfinish'), (8, 'hitclap')]:
            if bit == 0 or sound & bit:
                file = name if bit == 0 and name and self.game.file_names else self.find((added_set or normal_set) if bit else normal_set, kind, index)
                self.play(file, kind, at, volume, x)

    def run(self):
        for parts in self.objects:
            x, at, sound = int(parts[0]), int(parts[2]), int(parts[4])
            if int(parts[3]) & 1:
                *numbers, name = parts[5].split(':')
                self.hit(at, sound, [*map(int, numbers), name], x)
                continue
            beats = round(float(parts[7]) / 40)
            end = at + beats * 500
            self.hit(at, sound, [0, 0, 0, 0, ''])
            self.hit(end, sound, [0, 0, 0, 0, ''])
            for tick in range(at + 500, end, 500):
                line = self.line(tick + self.game.late_tick)
                self.play(self.find(int(line[3]), 'slidertick', int(line[4])), 'slidertick', tick, line[5])
            changes = [at, *[int(line[0]) for line in self.lines if at < line[0] < end], end] if self.game.slide_follows else [at, end]
            for start, stop in zip(changes, changes[1:]):
                line = self.line(start)
                for kind in ['sliderslide', *(['sliderwhistle'] if sound & 2 else [])]:
                    self.play(self.find(int(line[3]), kind, int(line[4])), kind, start, line[5], until=stop)
        return self.mix()

    @staticmethod
    @functools.cache
    def sound(name):
        data = FILES[name]
        if not name.endswith('.wav'):
            data = subprocess.run(['ffmpeg', '-v', 'error', '-i', 'pipe:0', '-ac', '1', '-c:a', 'pcm_s16le', '-bitexact', '-map_metadata', '-1', '-f', 'wav', 'pipe:1'], input=data, stdout=subprocess.PIPE, check=True).stdout
        return read_wave(data)

    def mix(self, lead=1.234):
        sounds = {name: self.sound(name) for name in {start[1] for start in self.starts}}
        out = np.zeros((int((lead + 70) * OUT_RATE), 2))
        ringing = {}
        jobs = []
        for at, name, gain, side, until in sorted(self.starts, key=lambda start: start[0]):
            job = [at, name, gain, side, until if until is not None else at + len(sounds[name]) * 1000 / OUT_RATE]
            if until is None:
                still = [other for other in ringing.get(name, []) if other[4] > at]
                if len(still) >= self.game.ring:
                    stops = min(still, key=lambda other: other[2] if self.game.quietest_stops else other[0])
                    stops[4] = at
                    still.remove(stops)
                ringing[name] = [*still, job]
            jobs.append(job)
        for at, name, gain, side, until in jobs:
            samples = sounds[name]
            count = int((until - at) * OUT_RATE / 1000)
            part = np.resize(samples, count) if count > len(samples) else samples[:count]
            # A real game is a few ms late, and not always the same.
            first = int((lead + at / 1000 + 0.012 + 0.003 * np.sin(at)) * OUT_RATE)
            out[first:first + count, 0] += part * gain * min(1, 1 - side)
            out[first:first + count, 1] += part * gain * min(1, 1 + side)
        return out * 0.3


FILES = make_map.files(make_map.schedule())


def table(game, change=lambda sound: sound):
    return measure.measure(change(Player(FILES, game).run()), OUT_RATE)


class PlayRules(unittest.TestCase):
    def near(self, found, wanted):
        self.assertEqual(found.keys(), wanted.keys())
        for key, value in wanted.items():
            self.assertAlmostEqual(found[key], value, delta=0.012, msg=key)

    def check(self, game):
        found = table(game)
        normal = game.loud['hitnormal']
        names = {'normal': 'hitnormal', 'whistle': 'hitwhistle', 'finish': 'hitfinish', 'clap': 'hitclap', 'slider tick': 'slidertick', 'slide': 'sliderslide', 'slider whistle': 'sliderwhistle'}
        self.near(found['loudness of each type, hitnormal = 1'], {name: game.loud[kind] / normal for name, kind in names.items()})
        for where, volumes in [('object', make_map.VOLUMES), ('line', [100, 5, 1])]:
            for what in ['hitnormal', 'clap']:
                heard = found[f'volume on the {where}, {what}: % set -> % heard']
                self.assertEqual(list(heard), volumes)
                for volume in volumes:
                    self.assertAlmostEqual(heard[volume], max(volume, game.lowest * 100), delta=0.6, msg=(where, what, volume))
        still = list(range(13 - min(game.ring, 12), 13))
        quiet = [*range(1, game.ring), 12] if game.quietest_stops and game.ring < 12 else still
        self.assertEqual(found['of 12 hits, these still ring'], {'all as loud': still, 'each quieter than the last': quiet})
        first = make_map.NAMED if game.file_names else 'soft-hitnormal2.wav'
        self.assertEqual(found['circle with a file name plays'], {'alone': [first], 'with a clap': [first, 'soft-hitclap2.wav']})
        slide = game.loud['sliderslide'] / normal
        two, four = 'soft-sliderslide2.wav', 'soft-sliderslide4.wav'
        wanted = [(two, 1), (two, 0.5), (four, 1), (two, 1)] if game.slide_follows else [(two, 1)] * 4
        for (key, heard), (file, part) in zip(found['slide'].items(), wanted):
            self.near(heard, {file: slide * part})
        self.assertAlmostEqual(found['slider tick under a line at half volume'], 0.5, delta=0.01)
        for x, (left, right) in found['left and right, by x on the screen'].items():
            side = (x / 512 - 0.5) * game.side
            self.assertAlmostEqual(left, min(1, 1 - side), delta=0.012, msg=x)
            self.assertAlmostEqual(right, min(1, 1 + side), delta=0.012, msg=x)
        self.assertEqual(found['a line this many ms after a hit still counts'], list(range(game.late_hit + 1)))
        self.assertEqual(found['a line this many ms after a slider tick still counts'], list(range(game.late_tick + 1)))
        order = [end for end in game.ends if end != 'wav']
        self.assertEqual(found['same number, plays'], {'wav, ogg and mp3': [f'soft-hitclap6.{game.ends[0]}'], 'ogg and mp3': [f'soft-hitclap7.{order[0]}']})
        heard = found['line without a set plays']
        self.assertEqual(len(heard), 12)
        for key, files in heard.items():
            self.assertEqual(files, [f"{SETS[game.no_set]}-hitnormal{5 if 'number 5' in key else 2}.wav"], key)
        self.assertEqual(found['file of this many bytes plays'], {1000: 1000 >= game.smallest, 1100: 1100 >= game.smallest})
        return found

    def test_finds_the_rules_of_one_game(self):
        self.check(Game())

    def test_finds_the_rules_of_another_game(self):
        loud = dict.fromkeys(Game().loud, 1.0)
        self.check(Game(loud=loud, lowest=0.05, ring=2, quietest_stops=True, file_names=False, side=0.2, late_hit=3, late_tick=1, ends=('ogg', 'mp3', 'wav'), no_set=3, smallest=0, slide_follows=False))

    def test_a_game_without_a_limit(self):
        self.check(Game(ring=99, side=0))

    def test_two_recordings_of_one_game_agree_and_of_two_games_do_not(self):
        first = table(Game())
        self.assertEqual(measure.differences(first, table(Game(), lambda sound: sound[4000:] * 0.4)), [])
        told = measure.differences(first, table(Game(lowest=0.05, ring=7)))
        self.assertTrue(any('% heard / 1:' in line for line in told) and any('still ring' in line for line in told), told)

    def refuses(self, why, change, game=None):
        with self.assertRaises(SystemExit) as stop, contextlib.redirect_stdout(io.StringIO()):
            table(game or Game(), change)
        self.assertIn(why, str(stop.exception))

    def test_refuses_a_recording_it_cannot_trust(self):
        music = lambda sound: sound + 0.02 * np.sin(2 * np.pi * 900 * np.arange(len(sound)) / OUT_RATE)[:, None]
        self.refuses('Something else was playing', music)
        self.refuses('no start or end tone', np.zeros_like)
        self.refuses('times as long', lambda sound: np.concatenate([sound[:OUT_RATE * 20], sound[OUT_RATE * 21:]]))

    def test_refuses_a_recording_without_the_clap(self):
        no_clap = Game()
        no_clap.loud['hitclap'] = 0.0
        self.refuses('The clap of the map does not play', lambda sound: sound, no_clap)

    def test_reads_what_the_recorder_writes(self):
        import record
        sound = np.random.default_rng(1).uniform(-1, 1, (999, 2)).astype('<f4')
        from tempfile import TemporaryDirectory
        with TemporaryDirectory() as folder:
            record.write_wav(f'{folder}/a.wav', sound, 48000)
            back, rate = measure.read_sound(f'{folder}/a.wav')
        self.assertEqual(rate, 48000)
        self.assertTrue(np.array_equal(back, sound.astype(float)))

    def test_reads_whole_numbers_of_32_bits(self):
        from pathlib import Path
        from tempfile import TemporaryDirectory
        body = np.array([[0x40000000, -0x80000000]], '<i4').tobytes()
        shape = b'\1\0\2\0' + (48000).to_bytes(4, 'little') + (48000 * 8).to_bytes(4, 'little') + b'\x08\0\x20\0'
        data = b'WAVEfmt ' + len(shape).to_bytes(4, 'little') + shape + b'data' + len(body).to_bytes(4, 'little') + body
        with TemporaryDirectory() as folder:
            Path(f'{folder}/a.wav').write_bytes(b'RIFF' + len(data).to_bytes(4, 'little') + data)
            sound, _ = measure.read_sound(f'{folder}/a.wav')
        self.assertEqual(sound.tolist(), [[0.5, -1.0]])

    def test_reads_a_video_of_another_recorder(self):
        from pathlib import Path
        from tempfile import TemporaryDirectory
        import record
        whole = Player(FILES, Game()).run()
        with TemporaryDirectory() as folder:
            record.write_wav(f'{folder}/a.wav', whole, OUT_RATE)
            film = make_map.convert(b'', '-i', f'{folder}/a.wav', '-c:a', 'aac', '-b:a', '128k', '-f', 'matroska')
            Path(f'{folder}/a.mkv').write_bytes(film)
            found = measure.measure(*measure.read_sound(f'{folder}/a.mkv'))
        self.assertEqual(measure.differences(measure.measure(whole, OUT_RATE), found), [])

    def test_the_recorder_keeps_only_the_map(self):
        import record
        whole = Player(FILES, Game()).run().astype('<f4')
        loud = np.random.default_rng(2).normal(0, 0.05, (OUT_RATE * 4, 2)).astype('<f4')
        keeper = record.Keeper(OUT_RATE)
        done = None
        stream = np.concatenate([loud, whole, loud])
        for at in range(0, len(stream), 4800):
            done = keeper.add(stream[at:at + 4800])
            if done is not None:
                break
        self.assertIsNotNone(done, 'the end tone stops it')
        self.assertLess(len(done), OUT_RATE * 65)
        self.assertEqual(measure.differences(measure.measure(done, OUT_RATE), measure.measure(whole, OUT_RATE)), [])


if __name__ == '__main__':
    unittest.main()
