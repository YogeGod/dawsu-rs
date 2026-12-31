# How osu! plays hitsounds

A test map, a recorder and a script that measures how loud osu! plays each hitsound, how often one file can ring at once, and a few more rules. dawsu!'s preview follows these numbers.

Needs Python 3.13 with numpy, and ffmpeg. The recorder runs on Windows only.

## Make a recording

1. `python make_map.py OUT` writes `OUT/dawsu-play-rules.osz`. Open it in osu!.
2. `python record.py OUT/stable-1.wav` listens to every sound output of the PC. It keeps only the part from the map's first tone to its last, about 60 seconds.
3. Close music and chat. In osu!, turn off **Ignore beatmap hitsounds**, set the effect volume to 50% or more, and play the map with **Auto**.
4. Do steps 2 and 3 twice.

The same map works in osu!stable and osu!lazer. A video from OBS or another recorder works as well as step 2, when nothing else is playing.

## Measure it

`python measure.py stable-1.wav stable-2.mp4 --json stable.json` prints the rules and says whether both recordings agree. It refuses a recording with other sounds in it.

From the repository root, `python -B tests/tools/play-rules/test_play_rules.py` checks the script itself: a pretend game with known rules plays the map, and the script has to find those rules.

## How it works

Every sound of the map is a tone of its own pitch, so sounds that play together can be told apart. All numbers are compared with the hitnormal in the same recording, so the volume of the PC does not matter. For the ring limit, one file whose pitch keeps rising starts 12 times. Each start is at another pitch at any moment, so the script can count which ones still sound.
