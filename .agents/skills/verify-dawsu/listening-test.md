# Listening test

For a change that can sound wrong while every test is green. GPT-6.3 Astra writes the test and judges it by ear, in a fresh session that did not build the change. Code that names or sorts sounds has its own answer key: [dawsu-sample-analysis](../../../crates/dawsu-sample-analysis/AGENTS.md).

## 1. Ask one question

One fault at one place: "Does the loop click where it starts again, at 4.0 s?". Split a wide question ("does playback still sound right?") into such questions.

What Astra heard of faults planted in dawsu!'s own playback (25 December 2026):

| Question | Effort | Found |
|---|---|---|
| Fault and second named | medium, xhigh | 14 of 14 |
| The same, very small faults | xhigh | 6 of 9 |
| "Is anything wrong?", with slowed repeats | xhigh | 14 of 20 |
| "Is anything wrong?", at normal speed | medium | 7 of 20 |

**Measure these, the ear missed them even when asked:** soft clicks, and treble missing above 11 kHz.

## 2. Make three clips

The same passage at the same loudness:

- `reference`: known to be right. The old code, the untouched sound, or a recording of osu!.
- `new`: the change.
- `broken`: the fault you ask about, put in on purpose, in the hit list or in the sound, as small as a mapper would still mind.

Write an ignored test beside the code that makes them: `#[ignore = "listening test: makes sound files, checks nothing"]`, with the question in its doc comment. It writes WAV files into the folder in `DAWSU_LISTEN`, outside the repo. Render what the mapper hears, as drum sounds over a song that the test makes itself:

- **Playback:** `dawsu_audio::RtBenchHarness` takes the same commands and runs the same `fill` as the sound card, without speakers. Ask it for 512 frames at a time.
- **A sound file dawsu! writes** (export, pack, mix, Sample Editor, Write into sounds): that file.
- **Only the running program shows it** (crackling under load, a sound driver, the delay of a MIDI pad): no clip. Name in the PR what the owner should try.

Done when a number shows that `broken` differs from `reference` at the right second.

## 3. Listen blind

A script copies the clips as A, B and C in random order and writes the key to a file without printing it. For each clip answer: fault yes, no or cannot tell, at which second, what you hear, how sure (0 to 1). Then shuffle again and do a second round, because a sure answer can be wrong. Open the keys after the last answer.

- Hear the three whole clips first, then cuts of 0.3 to 1 s around the place, A, B, C in a row, two or three times. Leave a short silence between them: a tight loop ticks by itself.
- **Clicks, gaps, doubled or late hits:** quarter speed, with the cut starting just before the sound.
- **Loudness:** normal speed, the clips in turns.
- **Left and right:** a stereo clip arrives without sides. Hear each side as its own mono clip.

In Codex, `exec` takes a clip with `audio("data:audio/wav;base64," + <base64 in one line>)`. Make it with `ffmpeg -v error -ss <second> -t <length> -i <file> <options> -f wav pipe:1`:

| For | Options |
|---|---|
| Normal speed | `-ac 1 -ar 24000` |
| Quarter speed | `-ac 1 -af "aresample=24000,asetrate=6000,aresample=24000"` |
| Left side, right side | `-af "pan=mono\|c0=c0" -ar 24000`, `-af "pan=mono\|c0=c1" -ar 24000` (without the backslash) |

A clip over about 1 MB of base64 does not arrive: 16 s in mono at 24 kHz, so 4 s of music at quarter speed. The only sign is `[omitted 1 audio items ...]`. Cut it shorter and listen again.

## 4. Judge

- **`broken` found in both rounds, by what you heard, and `new` clean:** passed.
- **`new` has a fault:** the test is red. After the fix, make new clips and listen again.
- **`broken` missed, or picked without hearing a fault:** your ear cannot judge this question. Say so and give the owner one plain thing to listen for.

## 5. Keep it

What a number can hold (a missing hit, a click, a level) becomes a normal test in the same PR, so nobody has to hear it again. Listen again only when that code changes.

## 6. Report in the PR

- **Heard** by GPT-6.3 Astra on `<sha>`: the question, whether `broken` was found, the verdict.
- **Only measured:** what no ear checked.
- **Not heard:** what the owner should try, with place and expected sound.
