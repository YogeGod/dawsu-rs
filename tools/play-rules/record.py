"""Records osu! while it plays the test map. Windows only.

    python record.py OUT.wav [--minutes 30]

Listens to every sound output of the PC, and keeps only the part from the map's first tone to its last.
"""
import argparse
import ctypes as c
import sys
import time
import uuid
from pathlib import Path

import numpy as np

from make_map import END, PITCH, START
from measure import loudness

# How much to keep before the first and after the last tone, in seconds.
AROUND = 0.5
LONGEST = 90


def write_wav(path, sound, rate):
    data = np.asarray(sound, '<f4').tobytes()
    channels = sound.shape[1]
    head = b'fmt ' + (16).to_bytes(4, 'little') + (3).to_bytes(2, 'little') + channels.to_bytes(2, 'little') + rate.to_bytes(4, 'little')
    head += (rate * channels * 4).to_bytes(4, 'little') + (channels * 4).to_bytes(2, 'little') + (32).to_bytes(2, 'little')
    Path(path).write_bytes(b'RIFF' + (4 + len(head) + 8 + len(data)).to_bytes(4, 'little') + b'WAVE' + head + b'data' + len(data).to_bytes(4, 'little') + data)


class Keeper:
    """Gets the sound of one output bit by bit, and answers with the map once its last tone came."""

    def __init__(self, rate):
        # `near` is the last half second at most, `kept` the map since its first tone.
        self.rate, self.near, self.kept, self.missing = rate, None, None, None

    def is_tone(self, part, name):
        """Whether these 100 ms are that tone and nothing else."""
        power = np.sqrt((part ** 2).mean(axis=0) * 2).max()
        return power > 1e-5 and loudness(part, self.rate, 0, 100, PITCH[name]).max() > 0.9 * power

    def add(self, new):
        """Looks at each 50 ms, with the 50 ms before it."""
        self.near = new if self.near is None else np.concatenate([self.near, new])
        around, step = round(AROUND * self.rate), self.rate // 20
        while len(self.near) >= around + step:
            part, fresh = self.near[around - step:around + step], self.near[around:around + step]
            if self.kept is not None:
                self.kept.append(fresh.copy())
            if self.missing is not None:
                self.missing -= step
                if self.missing <= 0:
                    return np.concatenate(self.kept)
            elif self.is_tone(part, START):
                if self.kept is None or len(self.kept) > 20:
                    print('The map has started. Recording.', flush=True)
                    self.kept = [self.near[:around + step].copy()]
            elif self.kept is not None and self.is_tone(part, END):
                self.missing = around
            if self.kept is not None and len(self.kept) > LONGEST * 20:
                self.kept = self.missing = None
                print('The map did not reach its end. Play it again.', flush=True)
            # What came before the map is forgotten here, and never kept.
            self.near = self.near[step:]
        return None


class Guid(c.Structure):
    _fields_ = [('bytes', c.c_ubyte * 16)]

    def __init__(self, text):
        super().__init__((c.c_ubyte * 16)(*uuid.UUID(text).bytes_le))


class Format(c.Structure):
    _pack_ = 1
    _layout_ = 'ms'
    _fields_ = [('tag', c.c_ushort), ('channels', c.c_ushort), ('rate', c.c_uint), ('per_second', c.c_uint), ('block', c.c_ushort), ('bits', c.c_ushort), ('more', c.c_ushort)]


def call(this, slot, *args):
    """Calls method number `slot` of a COM object."""
    table = c.cast(this, c.POINTER(c.POINTER(c.c_void_p))).contents
    kinds = [type(arg) if isinstance(arg, c._SimpleCData) else c.c_void_p for arg in args]
    result = c.WINFUNCTYPE(c.c_long, c.c_void_p, *kinds)(table[slot])(this, *args)
    if result < 0:
        raise OSError(f'Windows error {result & 0xffffffff:#x}')
    return result


def release(this):
    if this:
        table = c.cast(this, c.POINTER(c.POINTER(c.c_void_p))).contents
        c.WINFUNCTYPE(c.c_ulong, c.c_void_p)(table[2])(this)


class Output:
    """One sound output of the PC, listened to as it plays."""

    def __init__(self, device):
        self.client, self.capture = c.c_void_p(), c.c_void_p()
        call(device, 3, c.byref(Guid('1cb9ad4c-dbfa-4c32-b178-c2f568a703b2')), c.c_uint(23), c.c_void_p(), c.byref(self.client))
        kind = c.POINTER(Format)()
        call(self.client, 8, c.byref(kind))
        self.rate, self.channels = kind.contents.rate, kind.contents.channels
        if kind.contents.bits != 32:
            raise OSError('not a float output')
        loopback = 0x20000
        call(self.client, 3, c.c_int(0), c.c_uint(loopback), c.c_longlong(20_000_000), c.c_longlong(0), kind, c.c_void_p())
        c.windll.ole32.CoTaskMemFree(kind)
        call(self.client, 14, c.byref(Guid('c8adbd64-e71e-48a0-a4de-185c395cd317')), c.byref(self.capture))
        call(self.client, 10)
        self.keeper = Keeper(self.rate)

    def read(self):
        parts, waiting = [], c.c_uint()
        while call(self.capture, 5, c.byref(waiting)) >= 0 and waiting.value:
            data, frames, flags = c.c_void_p(), c.c_uint(), c.c_uint()
            call(self.capture, 3, c.byref(data), c.byref(frames), c.byref(flags), c.c_void_p(), c.c_void_p())
            count = frames.value * self.channels
            silent = flags.value & 2
            samples = np.zeros(count, '<f4') if silent else np.frombuffer(c.string_at(data, count * 4), '<f4')
            call(self.capture, 4, c.c_uint(frames.value))
            parts.append(samples.reshape(-1, self.channels)[:, :2])
        return np.concatenate(parts) if parts else None


def outputs():
    c.windll.ole32.CoInitializeEx(None, 0)
    listing, found, count = c.c_void_p(), c.c_void_p(), c.c_uint()
    maker = c.windll.ole32.CoCreateInstance
    if maker(c.byref(Guid('bcde0395-e52f-467c-8e3d-c4579291692e')), None, 23, c.byref(Guid('a95664d2-9614-4f35-a746-de8db63617e6')), c.byref(listing)):
        sys.exit('Windows does not say which sound outputs there are.')
    call(listing, 3, c.c_int(0), c.c_uint(1), c.byref(found))
    call(found, 3, c.byref(count))
    opened = []
    for number in range(count.value):
        device = c.c_void_p()
        call(found, 4, c.c_uint(number), c.byref(device))
        try:
            opened.append(Output(device))
        except OSError as why:
            print(f'Output {number + 1} cannot be recorded: {why}')
        release(device)
    release(found)
    release(listing)
    return opened


def main():
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument('out')
    options.add_argument('--minutes', type=float, default=30)
    chosen = options.parse_args()
    if sys.platform != 'win32':
        sys.exit('This records on Windows only.')
    listening = outputs()
    if not listening:
        sys.exit('No sound output to listen to.')
    print(f'Listening to {len(listening)} sound outputs. Play the map with Auto now.', flush=True)
    until = time.monotonic() + chosen.minutes * 60
    while time.monotonic() < until:
        for output in listening:
            new = output.read()
            done = output.keeper.add(new) if new is not None else None
            if done is not None:
                Path(chosen.out).parent.mkdir(parents=True, exist_ok=True)
                write_wav(chosen.out, done, output.rate)
                print(f'Done: {chosen.out}')
                return
        time.sleep(0.05)
    sys.exit('The map was not played in this time.')


if __name__ == '__main__':
    main()
